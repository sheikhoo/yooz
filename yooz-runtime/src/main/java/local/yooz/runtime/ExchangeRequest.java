package local.yooz.runtime;

import com.sun.net.httpserver.HttpExchange;
import jakarta.servlet.AsyncContext;
import jakarta.servlet.DispatcherType;
import jakarta.servlet.RequestDispatcher;
import jakarta.servlet.ServletConnection;
import jakarta.servlet.ServletContext;
import jakarta.servlet.ServletInputStream;
import jakarta.servlet.ServletRequest;
import jakarta.servlet.ServletResponse;
import jakarta.servlet.http.Cookie;
import jakarta.servlet.http.HttpServletMapping;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import jakarta.servlet.http.HttpSession;
import jakarta.servlet.http.HttpUpgradeHandler;
import jakarta.servlet.http.Part;
import jakarta.servlet.http.PushBuilder;
import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.net.InetSocketAddress;
import java.net.URLDecoder;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.security.Principal;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collection;
import java.util.Collections;
import java.util.Enumeration;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** HttpServletRequest adapter over a JDK HTTP exchange. */
public final class ExchangeRequest implements HttpServletRequest {
    static final int BODY_LIMIT = 16 * 1024 * 1024;
    private final HttpExchange exchange;
    private final WarContainer container;
    private ExchangeResponse response;
    private final ServletContext context;
    private final String contextPath;
    private String servletPath;
    private String pathInfo;
    private final Map<String, Object> attributes = new ConcurrentHashMap<>();
    private final Map<String, String[]> parameters = new LinkedHashMap<>();
    private Charset charset = StandardCharsets.UTF_8;
    private ServletInputStream inputStream;
    private BufferedReader reader;
    private byte[] body;
    private List<MultipartSupport.PartImpl> parts;
    private SessionImpl session;
    private boolean sessionFromCookie;
    private DispatcherType dispatcherType = DispatcherType.REQUEST;
    private AsyncContextImpl asyncContext;
    private boolean asyncSupported;
    private boolean formParsed;
    private Realm.User user;
    private String authType;

    public ExchangeRequest(
            HttpExchange exchange,
            WarContainer container,
            String servletPath,
            String pathInfo) {
        this.exchange = exchange;
        this.container = container;
        this.context = container.servletContext();
        this.contextPath = container.contextPath();
        this.servletPath = servletPath;
        this.pathInfo = pathInfo;
        mergeQuery(exchange.getRequestURI().getRawQuery());
        restoreSession();
        restoreBasic();
    }

    void applyMatch(String servletPath, String pathInfo) {
        this.servletPath = servletPath;
        this.pathInfo = pathInfo;
    }

    void attachResponse(ExchangeResponse response) {
        this.response = response;
    }

    ExchangeResponse response() {
        return response;
    }

    void setDispatcherType(DispatcherType dispatcherType) {
        this.dispatcherType = dispatcherType;
    }

    void setAsyncSupported(boolean asyncSupported) {
        this.asyncSupported = asyncSupported;
    }

    AsyncContextImpl asyncContext() {
        return asyncContext;
    }

    byte[] bodyBytes() {
        return body();
    }

    void setUser(Realm.User user, String authType) {
        this.user = user;
        this.authType = authType;
    }

    Realm.User user() {
        return user;
    }

    void prepareMultipart(WebXml.MultipartDef config) {
        if (config == null) {
            return;
        }
        String type = getContentType();
        if (type == null || !type.toLowerCase(Locale.ROOT).startsWith("multipart/form-data")) {
            return;
        }
        try {
            parts = MultipartSupport.parse(body(), type, config);
            for (MultipartSupport.PartImpl part : parts) {
                if (part.getSubmittedFileName() == null && part.getName() != null) {
                    addParameter(part.getName(), new String(part.data(), charset));
                }
            }
        } catch (IOException error) {
            throw new IllegalStateException("failed to parse multipart request", error);
        }
    }

    @Override
    public String getAuthType() {
        return authType;
    }

    @Override
    public Cookie[] getCookies() {
        String header = getHeader("Cookie");
        if (header == null || header.isBlank()) {
            return new Cookie[0];
        }
        List<Cookie> cookies = new ArrayList<>();
        for (String piece : header.split(";")) {
            String trimmed = piece.trim();
            int split = trimmed.indexOf('=');
            if (split <= 0) {
                continue;
            }
            cookies.add(new Cookie(trimmed.substring(0, split).trim(), trimmed.substring(split + 1).trim()));
        }
        return cookies.toArray(Cookie[]::new);
    }

    @Override
    public long getDateHeader(String name) {
        return -1;
    }

    @Override
    public String getHeader(String name) {
        return exchange.getRequestHeaders().getFirst(name);
    }

    @Override
    public Enumeration<String> getHeaders(String name) {
        List<String> values = exchange.getRequestHeaders().get(name);
        return Collections.enumeration(values == null ? List.of() : values);
    }

    @Override
    public Enumeration<String> getHeaderNames() {
        return Collections.enumeration(exchange.getRequestHeaders().keySet());
    }

    @Override
    public int getIntHeader(String name) {
        String value = getHeader(name);
        return value == null ? -1 : Integer.parseInt(value);
    }

    @Override
    public HttpServletMapping getHttpServletMapping() {
        return null;
    }

    @Override
    public String getMethod() {
        return exchange.getRequestMethod();
    }

    @Override
    public String getPathInfo() {
        return pathInfo;
    }

    @Override
    public String getPathTranslated() {
        return pathInfo == null ? null : context.getRealPath(pathInfo);
    }

    @Override
    public String getContextPath() {
        return contextPath;
    }

    @Override
    public String getQueryString() {
        return exchange.getRequestURI().getRawQuery();
    }

    @Override
    public String getRemoteUser() {
        return user == null ? null : user.name();
    }

    @Override
    public boolean isUserInRole(String role) {
        return user != null && user.inRole(role);
    }

    @Override
    public Principal getUserPrincipal() {
        return user == null ? null : user::name;
    }

    @Override
    public String getRequestedSessionId() {
        Cookie[] cookies = getCookies();
        for (Cookie cookie : cookies) {
            if (SessionManager.COOKIE.equals(cookie.getName())) {
                return cookie.getValue();
            }
        }
        return null;
    }

    @Override
    public String getRequestURI() {
        return exchange.getRequestURI().getPath();
    }

    @Override
    public StringBuffer getRequestURL() {
        String host = getHeader("Host");
        if (host == null) {
            host = "127.0.0.1";
        }
        return new StringBuffer(getScheme() + "://" + host + getRequestURI());
    }

    @Override
    public String getServletPath() {
        return servletPath;
    }

    @Override
    public HttpSession getSession(boolean create) {
        if (session != null) {
            return session;
        }
        String requested = getRequestedSessionId();
        session = container.sessions().get(requested);
        if (session != null) {
            return session;
        }
        if (!create) {
            return null;
        }
        session = container.sessions().create();
        sessionFromCookie = true;
        return session;
    }

    @Override
    public HttpSession getSession() {
        return getSession(true);
    }

    SessionImpl currentSession() {
        return session;
    }

    boolean createdSession() {
        return session != null && sessionFromCookie;
    }

    @Override
    public String changeSessionId() {
        HttpSession current = getSession(false);
        if (!(current instanceof SessionImpl impl)) {
            throw new IllegalStateException("no session");
        }
        return container.sessions().changeId(impl);
    }

    @Override
    public boolean isRequestedSessionIdValid() {
        return container.sessions().get(getRequestedSessionId()) != null;
    }

    @Override
    public boolean isRequestedSessionIdFromCookie() {
        return getRequestedSessionId() != null;
    }

    @Override
    public boolean isRequestedSessionIdFromURL() {
        return false;
    }

    @Override
    public boolean authenticate(HttpServletResponse response) {
        throw Unsupported.feature("programmatic authentication");
    }

    @Override
    public void login(String username, String password) throws jakarta.servlet.ServletException {
        Realm.User authenticated = container.realm().authenticate(username, password);
        if (authenticated == null) {
            throw new jakarta.servlet.ServletException("login failed");
        }
        setUser(authenticated, "BASIC");
    }

    @Override
    public void logout() {
        setUser(null, null);
    }

    @Override
    public Collection<Part> getParts() {
        if (parts == null) {
            throw new IllegalStateException("multipart configuration is missing");
        }
        return List.copyOf(parts);
    }

    @Override
    public Part getPart(String name) {
        for (Part part : getParts()) {
            if (name.equals(part.getName())) {
                return part;
            }
        }
        return null;
    }

    @Override
    public <T extends HttpUpgradeHandler> T upgrade(Class<T> handlerClass) {
        throw Unsupported.feature("HTTP upgrade");
    }

    @Override
    public Object getAttribute(String name) {
        return attributes.get(name);
    }

    @Override
    public Enumeration<String> getAttributeNames() {
        return Collections.enumeration(attributes.keySet());
    }

    @Override
    public String getCharacterEncoding() {
        return charset.name();
    }

    @Override
    public void setCharacterEncoding(String env) {
        if (env != null) {
            charset = Charset.forName(env);
        }
    }

    @Override
    public int getContentLength() {
        long length = getContentLengthLong();
        return length > Integer.MAX_VALUE ? -1 : (int) length;
    }

    @Override
    public long getContentLengthLong() {
        String value = getHeader("Content-Length");
        if (value == null) {
            return body == null ? -1 : body.length;
        }
        try {
            return Long.parseLong(value);
        } catch (NumberFormatException error) {
            return -1;
        }
    }

    @Override
    public String getContentType() {
        return getHeader("Content-Type");
    }

    @Override
    public ServletInputStream getInputStream() {
        if (reader != null) {
            throw new IllegalStateException("getReader() already called");
        }
        if (inputStream == null) {
            inputStream = new ExchangeInputStream(new ByteArrayInputStream(body()));
        }
        return inputStream;
    }

    @Override
    public String getParameter(String name) {
        parseForm();
        String[] values = parameters.get(name);
        return values == null || values.length == 0 ? null : values[0];
    }

    @Override
    public Enumeration<String> getParameterNames() {
        parseForm();
        return Collections.enumeration(parameters.keySet());
    }

    @Override
    public String[] getParameterValues(String name) {
        parseForm();
        return parameters.get(name);
    }

    @Override
    public Map<String, String[]> getParameterMap() {
        parseForm();
        return Collections.unmodifiableMap(parameters);
    }

    @Override
    public String getProtocol() {
        return exchange.getProtocol();
    }

    @Override
    public String getScheme() {
        String forwarded = getHeader("X-Forwarded-Proto");
        return forwarded == null || forwarded.isBlank() ? "http" : forwarded;
    }

    @Override
    public String getServerName() {
        String host = getHeader("Host");
        if (host == null) {
            return "127.0.0.1";
        }
        int colon = host.indexOf(':');
        return colon < 0 ? host : host.substring(0, colon);
    }

    @Override
    public int getServerPort() {
        return exchange.getLocalAddress().getPort();
    }

    @Override
    public BufferedReader getReader() {
        if (inputStream != null) {
            throw new IllegalStateException("getInputStream() already called");
        }
        if (reader == null) {
            reader = new BufferedReader(new InputStreamReader(new ByteArrayInputStream(body()), charset));
        }
        return reader;
    }

    @Override
    public String getRemoteAddr() {
        InetSocketAddress remote = exchange.getRemoteAddress();
        return remote.getAddress().getHostAddress();
    }

    @Override
    public String getRemoteHost() {
        return getRemoteAddr();
    }

    @Override
    public void setAttribute(String name, Object o) {
        if (o == null) {
            attributes.remove(name);
        } else {
            attributes.put(name, o);
        }
    }

    @Override
    public void removeAttribute(String name) {
        attributes.remove(name);
    }

    @Override
    public Locale getLocale() {
        return Locale.getDefault();
    }

    @Override
    public Enumeration<Locale> getLocales() {
        return Collections.enumeration(List.of(getLocale()));
    }

    @Override
    public boolean isSecure() {
        return "https".equalsIgnoreCase(getScheme());
    }

    @Override
    public RequestDispatcher getRequestDispatcher(String path) {
        return container.dispatcher(path);
    }

    @Override
    public int getRemotePort() {
        return exchange.getRemoteAddress().getPort();
    }

    @Override
    public String getLocalName() {
        return exchange.getLocalAddress().getHostString();
    }

    @Override
    public String getLocalAddr() {
        return exchange.getLocalAddress().getAddress().getHostAddress();
    }

    @Override
    public int getLocalPort() {
        return exchange.getLocalAddress().getPort();
    }

    @Override
    public ServletContext getServletContext() {
        return context;
    }

    @Override
    public AsyncContext startAsync() {
        return startAsync(this, response);
    }

    @Override
    public AsyncContext startAsync(ServletRequest servletRequest, ServletResponse servletResponse) {
        if (!asyncSupported) {
            throw new IllegalStateException("async is not supported for this request");
        }
        asyncContext = new AsyncContextImpl(this, servletRequest, servletResponse, container);
        return asyncContext;
    }

    @Override
    public boolean isAsyncStarted() {
        return asyncContext != null && asyncContext.started();
    }

    @Override
    public boolean isAsyncSupported() {
        return asyncSupported;
    }

    @Override
    public AsyncContext getAsyncContext() {
        if (asyncContext == null) {
            throw new IllegalStateException("async has not been started");
        }
        return asyncContext;
    }

    @Override
    public DispatcherType getDispatcherType() {
        return dispatcherType;
    }

    @Override
    public String getRequestId() {
        String value = getHeader("X-Request-Id");
        return value == null ? "" : value;
    }

    @Override
    public String getProtocolRequestId() {
        return "";
    }

    @Override
    public ServletConnection getServletConnection() {
        return null;
    }

    @Override
    public PushBuilder newPushBuilder() {
        return null;
    }

    @Override
    public Map<String, String> getTrailerFields() {
        return Map.of();
    }

    @Override
    public boolean isTrailerFieldsReady() {
        return true;
    }

    private void restoreSession() {
        String requested = getRequestedSessionId();
        session = container.sessions().get(requested);
        sessionFromCookie = session != null;
    }

    private void restoreBasic() {
        String header = getHeader("Authorization");
        if (header == null || !header.regionMatches(true, 0, "Basic ", 0, 6)) {
            return;
        }
        try {
            String decoded =
                    new String(Base64.getDecoder().decode(header.substring(6).trim()), StandardCharsets.UTF_8);
            int split = decoded.indexOf(':');
            if (split < 0) {
                return;
            }
            Realm.User authenticated =
                    container.realm().authenticate(decoded.substring(0, split), decoded.substring(split + 1));
            if (authenticated != null) {
                setUser(authenticated, "BASIC");
            }
        } catch (IllegalArgumentException ignored) {
            // Malformed BASIC credentials are treated as unauthenticated.
        }
    }

    private void parseForm() {
        String type = getContentType();
        if (formParsed
                || type == null
                || !type.toLowerCase(Locale.ROOT).startsWith("application/x-www-form-urlencoded")) {
            return;
        }
        mergeQuery(new String(body(), charset));
        formParsed = true;
    }

    private void mergeQuery(String query) {
        if (query == null || query.isBlank()) {
            return;
        }
        for (String pair : query.split("&")) {
            if (pair.isEmpty()) {
                continue;
            }
            int split = pair.indexOf('=');
            String name = split < 0 ? pair : pair.substring(0, split);
            String value = split < 0 ? "" : pair.substring(split + 1);
            addParameter(decode(name), decode(value));
        }
    }

    private void addParameter(String name, String value) {
        String[] existing = parameters.get(name);
        if (existing == null) {
            parameters.put(name, new String[] {value});
            return;
        }
        String[] next = new String[existing.length + 1];
        System.arraycopy(existing, 0, next, 0, existing.length);
        next[existing.length] = value;
        parameters.put(name, next);
    }

    private byte[] body() {
        if (body != null) {
            return body;
        }
        try (InputStream input = exchange.getRequestBody()) {
            body = input.readNBytes(BODY_LIMIT + 1);
        } catch (IOException error) {
            throw new IllegalStateException("failed to read request body", error);
        }
        if (body.length > BODY_LIMIT) {
            throw new IllegalStateException("request body exceeds runtime limit");
        }
        return body;
    }

    private static String decode(String value) {
        return URLDecoder.decode(value, StandardCharsets.UTF_8);
    }
}
