package local.yooz.runtime;

import jakarta.servlet.DispatcherType;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import javax.xml.XMLConstants;
import javax.xml.parsers.DocumentBuilderFactory;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.Node;
import org.w3c.dom.NodeList;

/** `web.xml` parser for the Phase 10 Servlet subset. */
public final class WebXml {
    public final String displayName;
    public final boolean metadataComplete;
    public final Map<String, String> contextParams;
    public final List<ServletDef> servlets;
    public final List<MappingDef> servletMappings;
    public final List<FilterDef> filters;
    public final List<FilterMappingDef> filterMappings;
    public final List<String> listeners;
    public final List<ErrorPageDef> errorPages;
    public final List<String> welcomeFiles;
    public final int sessionTimeoutMinutes;
    public final List<SecurityConstraintDef> securityConstraints;
    public final String authMethod;

    public WebXml(
            String displayName,
            boolean metadataComplete,
            Map<String, String> contextParams,
            List<ServletDef> servlets,
            List<MappingDef> servletMappings,
            List<FilterDef> filters,
            List<FilterMappingDef> filterMappings,
            List<String> listeners,
            List<ErrorPageDef> errorPages,
            List<String> welcomeFiles,
            int sessionTimeoutMinutes,
            List<SecurityConstraintDef> securityConstraints,
            String authMethod) {
        this.displayName = displayName;
        this.metadataComplete = metadataComplete;
        this.contextParams = Map.copyOf(contextParams);
        this.servlets = List.copyOf(servlets);
        this.servletMappings = List.copyOf(servletMappings);
        this.filters = List.copyOf(filters);
        this.filterMappings = List.copyOf(filterMappings);
        this.listeners = List.copyOf(listeners);
        this.errorPages = List.copyOf(errorPages);
        this.welcomeFiles = List.copyOf(welcomeFiles);
        this.sessionTimeoutMinutes = sessionTimeoutMinutes;
        this.securityConstraints = List.copyOf(securityConstraints);
        this.authMethod = authMethod;
    }

    public static WebXml parse(Path explodedWar) {
        Path descriptor = explodedWar.resolve("WEB-INF").resolve("web.xml");
        if (!Files.isRegularFile(descriptor)) {
            return empty();
        }
        try (InputStream input = Files.newInputStream(descriptor)) {
            DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
            factory.setNamespaceAware(true);
            factory.setFeature(XMLConstants.FEATURE_SECURE_PROCESSING, true);
            factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
            factory.setExpandEntityReferences(false);
            Document document = factory.newDocumentBuilder().parse(input);
            Element root = document.getDocumentElement();
            rejectUnsupported(root);
            String metadata = root.getAttribute("metadata-complete");
            boolean metadataComplete = "true".equalsIgnoreCase(metadata);
            Map<String, String> contextParams = new LinkedHashMap<>();
            for (Element param : children(root, "context-param")) {
                contextParams.put(required(param, "param-name"), text(param, "param-value"));
            }
            Map<String, ServletDef> servlets = new LinkedHashMap<>();
            for (Element servlet : children(root, "servlet")) {
                String name = required(servlet, "servlet-name");
                String className = text(servlet, "servlet-class");
                if (className == null || className.isBlank()) {
                    throw new RuntimeFailure("servlet-class is required for servlet '" + name + "'");
                }
                servlets.put(
                        name,
                        new ServletDef(
                                name,
                                className.trim(),
                                initParams(servlet),
                                intValue(text(servlet, "load-on-startup"), -1),
                                bool(text(servlet, "async-supported")),
                                multipart(first(servlet, "multipart-config"))));
            }
            List<MappingDef> mappings = new ArrayList<>();
            for (Element mapping : children(root, "servlet-mapping")) {
                String name = required(mapping, "servlet-name");
                if (!servlets.containsKey(name)) {
                    throw new RuntimeFailure("servlet-mapping references unknown servlet '" + name + "'");
                }
                for (Element pattern : children(mapping, "url-pattern")) {
                    mappings.add(new MappingDef(name, requiredText(pattern)));
                }
            }
            Map<String, FilterDef> filters = new LinkedHashMap<>();
            for (Element filter : children(root, "filter")) {
                String name = required(filter, "filter-name");
                filters.put(
                        name,
                        new FilterDef(
                                name,
                                required(filter, "filter-class"),
                                initParams(filter),
                                bool(text(filter, "async-supported"))));
            }
            List<FilterMappingDef> filterMappings = new ArrayList<>();
            for (Element mapping : children(root, "filter-mapping")) {
                String name = required(mapping, "filter-name");
                if (!filters.containsKey(name)) {
                    throw new RuntimeFailure("filter-mapping references unknown filter '" + name + "'");
                }
                List<String> patterns = texts(mapping, "url-pattern");
                List<String> servletNames = texts(mapping, "servlet-name");
                filterMappings.add(
                        new FilterMappingDef(name, patterns, servletNames, dispatchers(mapping)));
            }
            List<String> listeners = new ArrayList<>();
            for (Element listener : children(root, "listener")) {
                listeners.add(required(listener, "listener-class"));
            }
            List<ErrorPageDef> errorPages = new ArrayList<>();
            for (Element page : children(root, "error-page")) {
                String location = required(page, "location");
                String code = text(page, "error-code");
                String exception = text(page, "exception-type");
                errorPages.add(
                        new ErrorPageDef(
                                code == null ? null : Integer.parseInt(code), exception, location));
            }
            List<String> welcomeFiles = new ArrayList<>();
            Element welcome = first(root, "welcome-file-list");
            if (welcome != null) {
                welcomeFiles.addAll(texts(welcome, "welcome-file"));
            }
            int sessionTimeout = 30;
            Element session = first(root, "session-config");
            if (session != null && text(session, "session-timeout") != null) {
                sessionTimeout = Integer.parseInt(text(session, "session-timeout"));
            }
            List<SecurityConstraintDef> constraints = new ArrayList<>();
            for (Element constraint : children(root, "security-constraint")) {
                List<String> patterns = new ArrayList<>();
                List<String> methods = new ArrayList<>();
                for (Element collection : children(constraint, "web-resource-collection")) {
                    patterns.addAll(texts(collection, "url-pattern"));
                    methods.addAll(texts(collection, "http-method"));
                }
                Element auth = first(constraint, "auth-constraint");
                List<String> roles = auth == null ? List.of() : texts(auth, "role-name");
                boolean denyAll = auth != null && roles.isEmpty();
                Element userData = first(constraint, "user-data-constraint");
                String transport =
                        userData == null ? "NONE" : text(userData, "transport-guarantee");
                constraints.add(
                        new SecurityConstraintDef(
                                patterns,
                                methods,
                                roles,
                                denyAll,
                                transport == null ? "NONE" : transport));
            }
            String authMethod = null;
            Element login = first(root, "login-config");
            if (login != null) {
                authMethod = text(login, "auth-method");
                if (authMethod != null
                        && !"BASIC".equalsIgnoreCase(authMethod)
                        && !"basic".equalsIgnoreCase(authMethod)) {
                    throw new RuntimeFailure(authMethod + " authentication is not supported");
                }
            }
            return new WebXml(
                    text(root, "display-name"),
                    metadataComplete,
                    contextParams,
                    new ArrayList<>(servlets.values()),
                    mappings,
                    new ArrayList<>(filters.values()),
                    filterMappings,
                    listeners,
                    errorPages,
                    welcomeFiles,
                    sessionTimeout,
                    constraints,
                    authMethod);
        } catch (RuntimeFailure error) {
            throw error;
        } catch (Exception error) {
            throw new RuntimeFailure("failed to parse WEB-INF/web.xml", error);
        }
    }

    public static WebXml empty() {
        return new WebXml(
                null,
                false,
                Map.of(),
                List.of(),
                List.of(),
                List.of(),
                List.of(),
                List.of(),
                List.of(),
                List.of(),
                30,
                List.of(),
                null);
    }

    private static void rejectUnsupported(Element root) {
        String[] unsupported = {"jsp-config", "distributable"};
        for (String name : unsupported) {
            if (!children(root, name).isEmpty() || first(root, name) != null) {
                throw new RuntimeFailure(name + " is not supported in this runtime");
            }
        }
    }

    private static MultipartDef multipart(Element element) {
        if (element == null) {
            return null;
        }
        return new MultipartDef(
                text(element, "location"),
                longValue(text(element, "max-file-size"), -1),
                longValue(text(element, "max-request-size"), -1),
                intValue(text(element, "file-size-threshold"), 0));
    }

    private static Map<String, String> initParams(Element parent) {
        Map<String, String> params = new LinkedHashMap<>();
        for (Element param : children(parent, "init-param")) {
            params.put(required(param, "param-name"), text(param, "param-value"));
        }
        return params;
    }

    private static EnumSet<DispatcherType> dispatchers(Element mapping) {
        List<String> names = texts(mapping, "dispatcher");
        if (names.isEmpty()) {
            return EnumSet.of(DispatcherType.REQUEST);
        }
        EnumSet<DispatcherType> types = EnumSet.noneOf(DispatcherType.class);
        for (String name : names) {
            types.add(DispatcherType.valueOf(name));
        }
        return types;
    }

    static List<Element> children(Element parent, String localName) {
        List<Element> found = new ArrayList<>();
        NodeList nodes = parent.getChildNodes();
        for (int i = 0; i < nodes.getLength(); i++) {
            Node node = nodes.item(i);
            if (node instanceof Element element && localName.equals(localName(element))) {
                found.add(element);
            }
        }
        return found;
    }

    private static Element first(Element parent, String localName) {
        List<Element> found = children(parent, localName);
        return found.isEmpty() ? null : found.get(0);
    }

    private static String localName(Element element) {
        return element.getLocalName() == null ? element.getTagName() : element.getLocalName();
    }

    static String text(Element parent, String localName) {
        List<Element> found = children(parent, localName);
        if (found.isEmpty() || found.get(0).getTextContent() == null) {
            return null;
        }
        return found.get(0).getTextContent().trim();
    }

    private static List<String> texts(Element parent, String localName) {
        List<String> values = new ArrayList<>();
        for (Element child : children(parent, localName)) {
            values.add(requiredText(child));
        }
        return values;
    }

    private static String required(Element parent, String localName) {
        String value = text(parent, localName);
        if (value == null || value.isBlank()) {
            throw new RuntimeFailure(localName + " is required");
        }
        return value;
    }

    private static String requiredText(Element element) {
        String value = element.getTextContent() == null ? "" : element.getTextContent().trim();
        if (value.isEmpty()) {
            throw new RuntimeFailure(localName(element) + " must not be empty");
        }
        return value;
    }

    private static boolean bool(String value) {
        return "true".equalsIgnoreCase(value);
    }

    private static int intValue(String value, int fallback) {
        return value == null || value.isBlank() ? fallback : Integer.parseInt(value);
    }

    private static long longValue(String value, long fallback) {
        return value == null || value.isBlank() ? fallback : Long.parseLong(value);
    }

    public record ServletDef(
            String name,
            String className,
            Map<String, String> initParams,
            int loadOnStartup,
            boolean asyncSupported,
            MultipartDef multipart) {}

    public record MappingDef(String servletName, String pattern) {}

    public record FilterDef(
            String name, String className, Map<String, String> initParams, boolean asyncSupported) {}

    public record FilterMappingDef(
            String filterName,
            List<String> urlPatterns,
            List<String> servletNames,
            EnumSet<DispatcherType> dispatchers) {}

    public record ErrorPageDef(Integer errorCode, String exceptionType, String location) {}

    public record MultipartDef(
            String location, long maxFileSize, long maxRequestSize, int fileSizeThreshold) {}

    public record SecurityConstraintDef(
            List<String> urlPatterns,
            List<String> methods,
            List<String> roles,
            boolean denyAll,
            String transportGuarantee) {}
}
