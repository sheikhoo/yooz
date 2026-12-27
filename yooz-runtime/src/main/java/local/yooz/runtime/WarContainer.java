package local.yooz.runtime;

import com.sun.net.httpserver.HttpExchange;
import jakarta.servlet.DispatcherType;
import jakarta.servlet.Filter;
import jakarta.servlet.FilterConfig;
import jakarta.servlet.RequestDispatcher;
import jakarta.servlet.Servlet;
import jakarta.servlet.ServletConfig;
import jakarta.servlet.ServletContext;
import jakarta.servlet.ServletContextEvent;
import jakarta.servlet.ServletContextListener;
import jakarta.servlet.ServletException;
import jakarta.servlet.ServletRequestEvent;
import jakarta.servlet.ServletRequestListener;
import jakarta.servlet.http.HttpSessionListener;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Executor;

/** One WAR deployed inside an isolated runtime JVM. */
public final class WarContainer implements AutoCloseable {
    private static final ThreadLocal<ExchangeResponse> CURRENT_RESPONSE = new ThreadLocal<>();
    private final Path docBase;
    private final String contextPath;
    private final WebAppClassLoader classLoader;
    private final MinimalServletContext servletContext;
    private final Map<String, Servlet> servlets = new LinkedHashMap<>();
    private final Map<String, WebXml.ServletDef> servletDefs = new LinkedHashMap<>();
    private final Map<String, Filter> filters = new LinkedHashMap<>();
    private final Map<String, WebXml.FilterDef> filterDefs = new LinkedHashMap<>();
    private final List<WebXml.MappingDef> mappings = new ArrayList<>();
    private final List<WebXml.FilterMappingDef> filterMappings = new ArrayList<>();
    private final List<Object> listeners = new ArrayList<>();
    private final List<String> welcomeFiles;
    private final List<WebXml.ErrorPageDef> errorPages;
    private final List<WebXml.SecurityConstraintDef> securityConstraints;
    private final SessionManager sessions;
    private final Realm realm;
    private Executor executor = Runnable::run;

    private WarContainer(
            Path docBase,
            String contextPath,
            WebAppClassLoader classLoader,
            MinimalServletContext servletContext,
            List<String> welcomeFiles,
            List<WebXml.ErrorPageDef> errorPages,
            List<WebXml.SecurityConstraintDef> securityConstraints,
            SessionManager sessions,
            Realm realm) {
        this.docBase = docBase;
        this.contextPath = contextPath;
        this.classLoader = classLoader;
        this.servletContext = servletContext;
        this.welcomeFiles = welcomeFiles;
        this.errorPages = errorPages;
        this.securityConstraints = securityConstraints;
        this.sessions = sessions;
        this.realm = realm;
    }

    public static WarContainer start(Path explodedWar, String contextPath) {
        WebXml descriptor = WebXml.parse(explodedWar);
        List<WebXml.ServletDef> servletDefs = new ArrayList<>(descriptor.servlets);
        List<WebXml.MappingDef> mappings = new ArrayList<>(descriptor.servletMappings);
        List<WebXml.FilterDef> filterDefs = new ArrayList<>(descriptor.filters);
        List<WebXml.FilterMappingDef> filterMappings = new ArrayList<>(descriptor.filterMappings);
        List<String> listenerNames = new ArrayList<>(descriptor.listeners);
        if (!descriptor.metadataComplete) {
            mergeAnnotations(explodedWar, servletDefs, mappings, filterDefs, filterMappings, listenerNames);
        }
        WebAppClassLoader classLoader =
                new WebAppClassLoader(explodedWar, WarContainer.class.getClassLoader());
        MinimalServletContext context =
                new MinimalServletContext(
                        normalizeContext(contextPath),
                        explodedWar.toAbsolutePath().normalize(),
                        descriptor.displayName,
                        classLoader,
                        descriptor.contextParams);
        List<HttpSessionListener> sessionListeners = new ArrayList<>();
        SessionManager sessions =
                new SessionManager(context, descriptor.sessionTimeoutMinutes, sessionListeners);
        WarContainer container =
                new WarContainer(
                        explodedWar.toAbsolutePath().normalize(),
                        context.getContextPath(),
                        classLoader,
                        context,
                        descriptor.welcomeFiles.isEmpty() ? List.of("index.html") : descriptor.welcomeFiles,
                        descriptor.errorPages,
                        descriptor.securityConstraints,
                        sessions,
                        Realm.load(explodedWar));
        context.attach(container, descriptor.sessionTimeoutMinutes);
        container.mappings.addAll(mappings);
        container.filterMappings.addAll(filterMappings);
        for (WebXml.ServletDef definition : servletDefs) {
            container.servletDefs.put(definition.name(), definition);
        }
        for (WebXml.FilterDef definition : filterDefs) {
            container.filterDefs.put(definition.name(), definition);
        }
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        thread.setContextClassLoader(classLoader);
        try {
            for (String className : listenerNames) {
                Object listener = newInstance(className, classLoader);
                container.listeners.add(listener);
                if (listener instanceof HttpSessionListener sessionListener) {
                    sessionListeners.add(sessionListener);
                }
            }
            ServletContextEvent contextEvent = new ServletContextEvent(context);
            for (Object listener : container.listeners) {
                if (listener instanceof ServletContextListener contextListener) {
                    contextListener.contextInitialized(contextEvent);
                }
            }
            for (WebXml.FilterDef definition : filterDefs) {
                Object instance = newInstance(definition.className(), classLoader);
                if (!(instance instanceof Filter filter)) {
                    throw new RuntimeFailure(definition.className() + " is not a Filter");
                }
                filter.init(new SimpleFilterConfig(definition.name(), context, definition.initParams()));
                container.filters.put(definition.name(), filter);
            }
            List<WebXml.ServletDef> startup = new ArrayList<>(servletDefs);
            startup.sort((left, right) -> Integer.compare(order(left), order(right)));
            for (WebXml.ServletDef definition : startup) {
                if (definition.loadOnStartup() < 0 && !hasMapping(mappings, definition.name())) {
                    continue;
                }
                container.initServlet(definition);
            }
        } catch (RuntimeFailure error) {
            container.close();
            throw error;
        } catch (Exception error) {
            container.close();
            throw new RuntimeFailure("failed to start WAR container", error);
        } finally {
            thread.setContextClassLoader(previous);
        }
        return container;
    }

    void setExecutor(Executor executor) {
        this.executor = executor;
    }

    Executor executor() {
        return executor;
    }

    public Path docBase() {
        return docBase;
    }

    public String contextPath() {
        return contextPath;
    }

    public ServletContext servletContext() {
        return servletContext;
    }

    public ClassLoader classLoader() {
        return classLoader;
    }

    SessionManager sessions() {
        return sessions;
    }

    Realm realm() {
        return realm;
    }

    ExchangeResponse currentResponse() {
        return CURRENT_RESPONSE.get();
    }

    RequestDispatcher dispatcher(String path) {
        if (path == null || !path.startsWith("/")) {
            return null;
        }
        return new SimpleDispatchers.Forward(this, path);
    }

    public void handle(HttpExchange exchange) throws IOException {
        String path = exchange.getRequestURI().getPath();
        if (isProtected(path)) {
            write(exchange, 404, "not found");
            return;
        }
        Match match = match(path);
        if (match == null) {
            write(exchange, 404, "not found");
            return;
        }
        ExchangeRequest request =
                new ExchangeRequest(exchange, this, match.servletPath(), match.pathInfo());
        ExchangeResponse response = new ExchangeResponse(exchange);
        request.attachResponse(response);
        CURRENT_RESPONSE.set(response);
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        thread.setContextClassLoader(classLoader);
        try {
            fireRequestInitialized(request);
            if (!authorize(request, response, match.remainder())) {
                if (response.errorSent()) {
                    applyErrorPage(request, response, response.getStatus(), null);
                }
                return;
            }
            dispatchResolved(request, response, match);
            if (response.errorSent()) {
                applyErrorPage(request, response, response.getStatus(), null);
            }
        } catch (UnsupportedOperationException error) {
            if (!response.isCommitted()) {
                response.sendError(501, error.getMessage());
            }
        } catch (Exception error) {
            applyErrorPage(request, response, 500, error);
        } finally {
            if (request.createdSession() && request.currentSession() != null) {
                response.addSessionCookie(
                        request.currentSession().getId(), sessions.timeoutSeconds());
            }
            if (request.asyncContext() == null) {
                fireRequestDestroyed(request);
                response.finish();
            }
            thread.setContextClassLoader(previous);
            CURRENT_RESPONSE.remove();
        }
    }

    void dispatchAsync(ExchangeRequest request, String path) {
        ExchangeResponse response = request.response();
        if (response == null) {
            return;
        }
        CURRENT_RESPONSE.set(response);
        request.setDispatcherType(DispatcherType.ASYNC);
        try {
            dispatchPath(request, response, path);
        } catch (Exception error) {
            try {
                applyErrorPage(request, response, 500, error);
            } catch (IOException ignored) {
                // Best-effort error handling during async dispatch.
            }
        } finally {
            try {
                fireRequestDestroyed(request);
                response.finish();
            } catch (IOException ignored) {
                // Exchange already closed.
            }
            CURRENT_RESPONSE.remove();
        }
    }

    void finish(ExchangeRequest request) throws IOException {
        ExchangeResponse response = request.response();
        if (response != null) {
            fireRequestDestroyed(request);
            response.finish();
        }
    }

    void dispatchPath(ExchangeRequest request, ExchangeResponse response, String path)
            throws IOException, ServletException {
        String full = path.startsWith("/") ? path : "/" + path;
        if (!contextPath.isEmpty() && !full.startsWith(contextPath)) {
            full = contextPath + full;
        }
        Match match = match(full);
        if (match == null) {
            response.sendError(404);
            return;
        }
        request.applyMatch(match.servletPath(), match.pathInfo());
        dispatchResolved(request, response, match);
    }

    public Match match(String requestPath) {
        String path = requestPath == null ? "/" : requestPath;
        if (!contextPath.isEmpty() && !path.equals(contextPath) && !path.startsWith(contextPath + "/")) {
            return null;
        }
        String remainder = contextPath.isEmpty() ? path : path.substring(contextPath.length());
        if (remainder.isEmpty()) {
            remainder = "/";
        }
        remainder = welcome(remainder);
        WebXml.MappingDef best = bestMapping(remainder);
        if (best == null) {
            return new Match(null, remainder, null, remainder, null);
        }
        String servletPath;
        String pathInfo = null;
        if (best.pattern().equals("/")) {
            servletPath = remainder;
        } else if (best.pattern().endsWith("/*")) {
            servletPath = best.pattern().substring(0, best.pattern().length() - 2);
            pathInfo = remainder.substring(Math.min(remainder.length(), servletPath.length()));
            if (pathInfo.isEmpty()) {
                pathInfo = null;
            }
        } else if (best.pattern().startsWith("*.")) {
            servletPath = remainder;
        } else {
            servletPath = remainder;
        }
        return new Match(
                servlets.get(best.servletName()),
                remainder,
                pathInfo,
                servletPath,
                best.servletName());
    }

    public boolean isProtected(String path) {
        String normalized = path == null ? "/" : path.replace('\\', '/');
        String remainder = normalized;
        if (!contextPath.isEmpty() && normalized.startsWith(contextPath)) {
            remainder = normalized.substring(contextPath.length());
        }
        if (remainder.isEmpty()) {
            remainder = "/";
        }
        String lower = remainder.toLowerCase();
        return lower.equals("/web-inf")
                || lower.startsWith("/web-inf/")
                || lower.equals("/meta-inf")
                || lower.startsWith("/meta-inf/");
    }

    public Path staticFile(String remainder) {
        if (remainder == null || remainder.contains("..")) {
            return null;
        }
        String relative = remainder.startsWith("/") ? remainder.substring(1) : remainder;
        if (relative.isEmpty()) {
            return welcomeFile("/");
        }
        Path resolved = docBase.resolve(relative).normalize();
        if (!resolved.startsWith(docBase) || !Files.isRegularFile(resolved)) {
            return null;
        }
        return resolved;
    }

    @Override
    public void close() {
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        thread.setContextClassLoader(classLoader);
        try {
            for (Servlet servlet : new ArrayList<>(servlets.values())) {
                servlet.destroy();
            }
            servlets.clear();
            for (Filter filter : new ArrayList<>(filters.values())) {
                filter.destroy();
            }
            filters.clear();
            sessions.destroyAll();
            ServletContextEvent event = new ServletContextEvent(servletContext);
            for (int i = listeners.size() - 1; i >= 0; i--) {
                if (listeners.get(i) instanceof ServletContextListener listener) {
                    listener.contextDestroyed(event);
                }
            }
            listeners.clear();
        } finally {
            thread.setContextClassLoader(previous);
            try {
                classLoader.close();
            } catch (Exception ignored) {
                // Best-effort classloader close during undeploy.
            }
        }
    }

    private void dispatchResolved(ExchangeRequest request, ExchangeResponse response, Match match)
            throws IOException, ServletException {
        if (match.servlet() == null) {
            serveStatic(request, response, match.remainder());
            return;
        }
        WebXml.ServletDef definition = servletDefs.get(match.servletName());
        if (definition != null) {
            request.prepareMultipart(definition.multipart());
        }
        List<Filter> chain = matchingFilters(match, request.getDispatcherType());
        boolean async = definition != null && definition.asyncSupported();
        for (Filter filter : chain) {
            WebXml.FilterDef filterDef = filterDef(filter);
            async = async && filterDef != null && filterDef.asyncSupported();
        }
        request.setAsyncSupported(async);
        if (!servlets.containsKey(match.servletName())) {
            try {
                initServlet(definition);
            } catch (Exception error) {
                throw new ServletException("failed to start servlet", error);
            }
        }
        new ApplicationFilterChain(chain, match.servlet()).doFilter(request, response);
    }

    private void serveStatic(ExchangeRequest request, ExchangeResponse response, String remainder)
            throws IOException {
        Path file = staticFile(remainder);
        if (file == null) {
            response.sendError(404, "not found");
            applyErrorPage(request, response, 404, null);
            return;
        }
        byte[] body = Files.readAllBytes(file);
        response.setContentType(MimeTypes.of(file.getFileName().toString()));
        response.getOutputStream().write(body);
    }

    private boolean authorize(ExchangeRequest request, ExchangeResponse response, String remainder)
            throws IOException {
        for (WebXml.SecurityConstraintDef constraint : securityConstraints) {
            if (!constraintMatches(constraint, remainder, request.getMethod())) {
                continue;
            }
            if ("CONFIDENTIAL".equalsIgnoreCase(constraint.transportGuarantee()) && !request.isSecure()) {
                response.sendError(403, "confidential transport required");
                return false;
            }
            if (constraint.denyAll()) {
                response.sendError(403, "forbidden");
                return false;
            }
            if (constraint.roles().isEmpty()) {
                continue;
            }
            if (request.user() == null) {
                response.setHeader("WWW-Authenticate", "Basic realm=\"yooz\"");
                response.sendError(401, "unauthorized");
                return false;
            }
            boolean allowed = constraint.roles().contains("*");
            for (String role : constraint.roles()) {
                allowed = allowed || request.isUserInRole(role);
            }
            if (!allowed) {
                response.sendError(403, "forbidden");
                return false;
            }
        }
        return true;
    }

    private void applyErrorPage(
            ExchangeRequest request, ExchangeResponse response, int status, Exception error)
            throws IOException {
        WebXml.ErrorPageDef page = findErrorPage(status, error);
        if (page == null) {
            if (!response.isCommitted() && !response.errorSent()) {
                response.sendError(status, error == null ? "" : "servlet failed");
            }
            return;
        }
        request.setAttribute(RequestDispatcher.ERROR_STATUS_CODE, status);
        request.setAttribute(RequestDispatcher.ERROR_REQUEST_URI, request.getRequestURI());
        request.setAttribute(RequestDispatcher.ERROR_MESSAGE, error == null ? "" : error.getMessage());
        if (error != null) {
            request.setAttribute(RequestDispatcher.ERROR_EXCEPTION, error);
            request.setAttribute(RequestDispatcher.ERROR_EXCEPTION_TYPE, error.getClass());
        }
        request.setDispatcherType(DispatcherType.ERROR);
        response.resetBuffer();
        response.setStatus(status);
        try {
            dispatchPath(request, response, page.location());
        } catch (ServletException dispatchError) {
            response.sendError(500, "error page failed");
        }
    }

    private WebXml.ErrorPageDef findErrorPage(int status, Exception error) {
        if (error != null) {
            for (WebXml.ErrorPageDef page : errorPages) {
                if (page.exceptionType() != null
                        && error.getClass().getName().equals(page.exceptionType())) {
                    return page;
                }
            }
        }
        for (WebXml.ErrorPageDef page : errorPages) {
            if (page.errorCode() != null && page.errorCode() == status) {
                return page;
            }
        }
        return null;
    }

    private List<Filter> matchingFilters(Match match, DispatcherType type) {
        List<Filter> chain = new ArrayList<>();
        for (WebXml.FilterMappingDef mapping : filterMappings) {
            if (!mapping.dispatchers().contains(type)) {
                continue;
            }
            boolean matches = mapping.servletNames().contains(match.servletName());
            for (String pattern : mapping.urlPatterns()) {
                matches = matches || matches(pattern, match.remainder());
            }
            if (matches) {
                Filter filter = filters.get(mapping.filterName());
                if (filter != null) {
                    chain.add(filter);
                }
            }
        }
        return chain;
    }

    private WebXml.FilterDef filterDef(Filter filter) {
        for (Map.Entry<String, Filter> entry : filters.entrySet()) {
            if (entry.getValue() == filter) {
                return filterDefs.get(entry.getKey());
            }
        }
        return null;
    }

    private void initServlet(WebXml.ServletDef definition) throws Exception {
        if (definition == null || servlets.containsKey(definition.name())) {
            return;
        }
        Class<?> type = Class.forName(definition.className(), true, classLoader);
        Object instance = type.getDeclaredConstructor().newInstance();
        if (!(instance instanceof Servlet servlet)) {
            throw new RuntimeFailure(definition.className() + " is not a Servlet");
        }
        servlet.init(new SimpleServletConfig(definition.name(), servletContext, definition.initParams()));
        servlets.put(definition.name(), servlet);
    }

    private void fireRequestInitialized(ExchangeRequest request) {
        ServletRequestEvent event = new ServletRequestEvent(servletContext, request);
        for (Object listener : listeners) {
            if (listener instanceof ServletRequestListener requestListener) {
                requestListener.requestInitialized(event);
            }
        }
    }

    private void fireRequestDestroyed(ExchangeRequest request) {
        ServletRequestEvent event = new ServletRequestEvent(servletContext, request);
        for (int i = listeners.size() - 1; i >= 0; i--) {
            if (listeners.get(i) instanceof ServletRequestListener requestListener) {
                requestListener.requestDestroyed(event);
            }
        }
    }

    private String welcome(String remainder) {
        if (!remainder.endsWith("/") && staticFileExists(remainder)) {
            return remainder;
        }
        if (!remainder.endsWith("/") && matchExactOrPrefix(remainder)) {
            return remainder;
        }
        Path directory = remainder.equals("/") ? docBase : docBase.resolve(remainder.substring(1));
        if (!remainder.endsWith("/") && !Files.isDirectory(directory)) {
            return remainder;
        }
        for (String welcome : welcomeFiles) {
            String candidate = remainder.endsWith("/") ? remainder + welcome : remainder + "/" + welcome;
            if (staticFileExists(candidate) || bestMapping(candidate) != null) {
                return candidate;
            }
        }
        return remainder;
    }

    private Path welcomeFile(String remainder) {
        String resolved = welcome(remainder.endsWith("/") ? remainder : remainder + "/");
        return staticFile(resolved.equals("/") ? "/index.html" : resolved);
    }

    private boolean staticFileExists(String remainder) {
        if (remainder.contains("..")) {
            return false;
        }
        String relative = remainder.startsWith("/") ? remainder.substring(1) : remainder;
        Path resolved = docBase.resolve(relative).normalize();
        return resolved.startsWith(docBase) && Files.isRegularFile(resolved);
    }

    private boolean matchExactOrPrefix(String remainder) {
        return bestMapping(remainder) != null;
    }

    private WebXml.MappingDef bestMapping(String remainder) {
        WebXml.MappingDef exact = null;
        WebXml.MappingDef prefix = null;
        WebXml.MappingDef extension = null;
        WebXml.MappingDef fallback = null;
        for (WebXml.MappingDef mapping : mappings) {
            String pattern = mapping.pattern();
            if (pattern.equals(remainder)) {
                exact = mapping;
            } else if (pattern.endsWith("/*")) {
                String base = pattern.substring(0, pattern.length() - 2);
                if ((remainder.equals(base) || remainder.startsWith(base + "/"))
                        && (prefix == null || pattern.length() > prefix.pattern().length())) {
                    prefix = mapping;
                }
            } else if (pattern.startsWith("*.")) {
                String ext = pattern.substring(1);
                if (remainder.endsWith(ext)) {
                    extension = mapping;
                }
            } else if (pattern.equals("/")) {
                fallback = mapping;
            }
        }
        if (exact != null) {
            return exact;
        }
        if (prefix != null) {
            return prefix;
        }
        if (extension != null) {
            return extension;
        }
        return fallback;
    }

    private static boolean matches(String pattern, String path) {
        if (pattern.equals(path) || pattern.equals("/*") || pattern.equals("/")) {
            return true;
        }
        if (pattern.endsWith("/*")) {
            String prefix = pattern.substring(0, pattern.length() - 2);
            return path.equals(prefix) || path.startsWith(prefix + "/");
        }
        if (pattern.startsWith("*.")) {
            return path.endsWith(pattern.substring(1));
        }
        return false;
    }

    private static boolean constraintMatches(
            WebXml.SecurityConstraintDef constraint, String path, String method) {
        boolean pathMatch = constraint.urlPatterns().isEmpty();
        for (String pattern : constraint.urlPatterns()) {
            pathMatch = pathMatch || matches(pattern, path);
        }
        if (!pathMatch) {
            return false;
        }
        return constraint.methods().isEmpty() || constraint.methods().contains(method);
    }

    private static void mergeAnnotations(
            Path explodedWar,
            List<WebXml.ServletDef> servlets,
            List<WebXml.MappingDef> mappings,
            List<WebXml.FilterDef> filters,
            List<WebXml.FilterMappingDef> filterMappings,
            List<String> listeners) {
        for (ClassFileAnnotations.ParsedClass parsed : AnnotationScanner.scan(explodedWar)) {
            Map<String, Object> servlet = parsed.annotations().get(AnnotationScanner.WEB_SERVLET);
            if (servlet != null && servlets.stream().noneMatch(def -> def.className().equals(parsed.className()))) {
                String name = AnnotationScanner.string(servlet, "name", parsed.className());
                List<String> patterns =
                        AnnotationScanner.strings(servlet, "urlPatterns", "value");
                WebXml.MultipartDef multipart = multipart(parsed.annotations().get(AnnotationScanner.MULTIPART));
                servlets.add(
                        new WebXml.ServletDef(
                                name,
                                parsed.className(),
                                Map.of(),
                                -1,
                                AnnotationScanner.bool(servlet, "asyncSupported"),
                                multipart));
                for (String pattern : patterns) {
                    mappings.add(new WebXml.MappingDef(name, pattern));
                }
            } else if (parsed.annotations().containsKey(AnnotationScanner.MULTIPART)) {
                for (int i = 0; i < servlets.size(); i++) {
                    WebXml.ServletDef current = servlets.get(i);
                    if (current.className().equals(parsed.className()) && current.multipart() == null) {
                        servlets.set(
                                i,
                                new WebXml.ServletDef(
                                        current.name(),
                                        current.className(),
                                        current.initParams(),
                                        current.loadOnStartup(),
                                        current.asyncSupported(),
                                        multipart(parsed.annotations().get(AnnotationScanner.MULTIPART))));
                    }
                }
            }
            Map<String, Object> filter = parsed.annotations().get(AnnotationScanner.WEB_FILTER);
            if (filter != null && filters.stream().noneMatch(def -> def.className().equals(parsed.className()))) {
                String name = AnnotationScanner.string(filter, "filterName", parsed.className());
                filters.add(
                        new WebXml.FilterDef(
                                name,
                                parsed.className(),
                                Map.of(),
                                AnnotationScanner.bool(filter, "asyncSupported")));
                filterMappings.add(
                        new WebXml.FilterMappingDef(
                                name,
                                AnnotationScanner.strings(filter, "urlPatterns", "value"),
                                AnnotationScanner.strings(filter, "servletNames", "servletNames"),
                                java.util.EnumSet.of(DispatcherType.REQUEST)));
            }
            if (parsed.annotations().containsKey(AnnotationScanner.WEB_LISTENER)
                    && !listeners.contains(parsed.className())) {
                listeners.add(parsed.className());
            }
        }
    }

    private static WebXml.MultipartDef multipart(Map<String, Object> values) {
        if (values == null) {
            return null;
        }
        return new WebXml.MultipartDef(
                AnnotationScanner.string(values, "location", null),
                AnnotationScanner.number(values, "maxFileSize", -1),
                AnnotationScanner.number(values, "maxRequestSize", -1),
                (int) AnnotationScanner.number(values, "fileSizeThreshold", 0));
    }

    private static Object newInstance(String className, ClassLoader classLoader) throws Exception {
        return Class.forName(className, true, classLoader).getDeclaredConstructor().newInstance();
    }

    private static boolean hasMapping(List<WebXml.MappingDef> mappings, String name) {
        return mappings.stream().anyMatch(mapping -> mapping.servletName().equals(name));
    }

    private static int order(WebXml.ServletDef definition) {
        return definition.loadOnStartup() < 0 ? Integer.MAX_VALUE : definition.loadOnStartup();
    }

    static String normalizeContext(String contextPath) {
        if (contextPath == null || contextPath.isBlank() || contextPath.equals("/")) {
            return "";
        }
        String value = contextPath.startsWith("/") ? contextPath : "/" + contextPath;
        return value.endsWith("/") ? value.substring(0, value.length() - 1) : value;
    }

    private static void write(HttpExchange exchange, int status, String body) throws IOException {
        byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
        exchange.getResponseHeaders().set("Content-Type", "text/plain;charset=UTF-8");
        exchange.sendResponseHeaders(status, bytes.length);
        exchange.getResponseBody().write(bytes);
        exchange.close();
    }

    public record Match(
            Servlet servlet, String remainder, String pathInfo, String servletPath, String servletName) {}

    private record SimpleServletConfig(String name, ServletContext context, Map<String, String> init)
            implements ServletConfig {
        @Override
        public String getServletName() {
            return name;
        }

        @Override
        public ServletContext getServletContext() {
            return context;
        }

        @Override
        public String getInitParameter(String name) {
            return init.get(name);
        }

        @Override
        public Enumeration<String> getInitParameterNames() {
            return java.util.Collections.enumeration(init.keySet());
        }
    }

    private record SimpleFilterConfig(String name, ServletContext context, Map<String, String> init)
            implements FilterConfig {
        @Override
        public String getFilterName() {
            return name;
        }

        @Override
        public ServletContext getServletContext() {
            return context;
        }

        @Override
        public String getInitParameter(String name) {
            return init.get(name);
        }

        @Override
        public Enumeration<String> getInitParameterNames() {
            return java.util.Collections.enumeration(init.keySet());
        }
    }
}
