package local.yooz.runtime;

import jakarta.servlet.Filter;
import jakarta.servlet.FilterRegistration;
import jakarta.servlet.RequestDispatcher;
import jakarta.servlet.Servlet;
import jakarta.servlet.ServletContext;
import jakarta.servlet.ServletException;
import jakarta.servlet.ServletRegistration;
import jakarta.servlet.SessionCookieConfig;
import jakarta.servlet.SessionTrackingMode;
import jakarta.servlet.descriptor.JspConfigDescriptor;
import java.io.InputStream;
import java.net.MalformedURLException;
import java.net.URL;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Collections;
import java.util.Enumeration;
import java.util.EventListener;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/** Limited ServletContext for one deployed WAR. */
public final class MinimalServletContext implements ServletContext {
    private final String contextPath;
    private final Path docBase;
    private final String name;
    private final ClassLoader classLoader;
    private final Map<String, String> initParameters;
    private final Map<String, Object> attributes = new ConcurrentHashMap<>();
    private final SessionCookieConfigImpl cookieConfig = new SessionCookieConfigImpl();
    private WarContainer container;
    private int sessionTimeout = 30;

    public MinimalServletContext(
            String contextPath,
            Path docBase,
            String name,
            ClassLoader classLoader,
            Map<String, String> initParameters) {
        this.contextPath = contextPath;
        this.docBase = docBase;
        this.name = name == null || name.isBlank() ? "yooz-war" : name;
        this.classLoader = classLoader;
        this.initParameters = initParameters;
    }

    void attach(WarContainer container, int sessionTimeout) {
        this.container = container;
        this.sessionTimeout = sessionTimeout;
    }

    @Override
    public String getContextPath() {
        return contextPath;
    }

    @Override
    public ServletContext getContext(String uripath) {
        return contextPath.equals(uripath) ? this : null;
    }

    @Override
    public int getMajorVersion() {
        return 6;
    }

    @Override
    public int getMinorVersion() {
        return 1;
    }

    @Override
    public int getEffectiveMajorVersion() {
        return 6;
    }

    @Override
    public int getEffectiveMinorVersion() {
        return 1;
    }

    @Override
    public String getMimeType(String file) {
        return MimeTypes.of(file);
    }

    @Override
    public Set<String> getResourcePaths(String path) {
        return Set.of();
    }

    @Override
    public URL getResource(String path) throws MalformedURLException {
        Path resolved = resolve(path);
        if (resolved == null || !Files.exists(resolved)) {
            return null;
        }
        return resolved.toUri().toURL();
    }

    @Override
    public InputStream getResourceAsStream(String path) {
        Path resolved = resolve(path);
        if (resolved == null || !Files.isRegularFile(resolved)) {
            return null;
        }
        try {
            return Files.newInputStream(resolved);
        } catch (Exception error) {
            return null;
        }
    }

    @Override
    public RequestDispatcher getRequestDispatcher(String path) {
        return container == null ? null : container.dispatcher(path);
    }

    @Override
    public RequestDispatcher getNamedDispatcher(String name) {
        return null;
    }

    @Override
    public void log(String msg) {
        System.out.println(msg);
    }

    @Override
    public void log(String message, Throwable throwable) {
        System.err.println(message);
        if (throwable != null) {
            throwable.printStackTrace(System.err);
        }
    }

    @Override
    public String getRealPath(String path) {
        Path resolved = resolve(path);
        return resolved == null ? null : resolved.toString();
    }

    @Override
    public String getServerInfo() {
        return "YOOZ-runtime/0.1";
    }

    @Override
    public String getInitParameter(String name) {
        return initParameters.get(name);
    }

    @Override
    public Enumeration<String> getInitParameterNames() {
        return Collections.enumeration(initParameters.keySet());
    }

    @Override
    public boolean setInitParameter(String name, String value) {
        return false;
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
    public void setAttribute(String name, Object object) {
        if (object == null) {
            attributes.remove(name);
        } else {
            attributes.put(name, object);
        }
    }

    @Override
    public void removeAttribute(String name) {
        attributes.remove(name);
    }

    @Override
    public String getServletContextName() {
        return name;
    }

    @Override
    public ServletRegistration.Dynamic addServlet(String servletName, String className) {
        throw Unsupported.feature("dynamic servlet registration");
    }

    @Override
    public ServletRegistration.Dynamic addServlet(String servletName, Servlet servlet) {
        throw Unsupported.feature("dynamic servlet registration");
    }

    @Override
    public ServletRegistration.Dynamic addServlet(
            String servletName, Class<? extends Servlet> servletClass) {
        throw Unsupported.feature("dynamic servlet registration");
    }

    @Override
    public ServletRegistration.Dynamic addJspFile(String servletName, String jspFile) {
        throw Unsupported.feature("JSP");
    }

    @Override
    public <T extends Servlet> T createServlet(Class<T> clazz) throws ServletException {
        throw Unsupported.feature("dynamic servlet registration");
    }

    @Override
    public ServletRegistration getServletRegistration(String servletName) {
        return null;
    }

    @Override
    public Map<String, ? extends ServletRegistration> getServletRegistrations() {
        return Map.of();
    }

    @Override
    public FilterRegistration.Dynamic addFilter(String filterName, String className) {
        throw Unsupported.feature("filters");
    }

    @Override
    public FilterRegistration.Dynamic addFilter(String filterName, Filter filter) {
        throw Unsupported.feature("filters");
    }

    @Override
    public FilterRegistration.Dynamic addFilter(String filterName, Class<? extends Filter> filterClass) {
        throw Unsupported.feature("filters");
    }

    @Override
    public <T extends Filter> T createFilter(Class<T> clazz) throws ServletException {
        throw Unsupported.feature("filters");
    }

    @Override
    public FilterRegistration getFilterRegistration(String filterName) {
        return null;
    }

    @Override
    public Map<String, ? extends FilterRegistration> getFilterRegistrations() {
        return Map.of();
    }

    @Override
    public SessionCookieConfig getSessionCookieConfig() {
        return cookieConfig;
    }

    @Override
    public void setSessionTrackingModes(Set<SessionTrackingMode> sessionTrackingModes) {
        if (sessionTrackingModes == null
                || sessionTrackingModes.size() != 1
                || !sessionTrackingModes.contains(SessionTrackingMode.COOKIE)) {
            throw Unsupported.feature("non-cookie session tracking");
        }
    }

    @Override
    public Set<SessionTrackingMode> getDefaultSessionTrackingModes() {
        return Set.of(SessionTrackingMode.COOKIE);
    }

    @Override
    public Set<SessionTrackingMode> getEffectiveSessionTrackingModes() {
        return Set.of(SessionTrackingMode.COOKIE);
    }

    @Override
    public void addListener(String className) {
        throw Unsupported.feature("listeners");
    }

    @Override
    public <T extends EventListener> void addListener(T t) {
        throw Unsupported.feature("listeners");
    }

    @Override
    public void addListener(Class<? extends EventListener> listenerClass) {
        throw Unsupported.feature("listeners");
    }

    @Override
    public <T extends EventListener> T createListener(Class<T> clazz) throws ServletException {
        throw Unsupported.feature("listeners");
    }

    @Override
    public JspConfigDescriptor getJspConfigDescriptor() {
        return null;
    }

    @Override
    public ClassLoader getClassLoader() {
        return classLoader;
    }

    @Override
    public void declareRoles(String... roleNames) {}

    @Override
    public String getVirtualServerName() {
        return "yooz";
    }

    @Override
    public int getSessionTimeout() {
        return sessionTimeout;
    }

    @Override
    public void setSessionTimeout(int sessionTimeout) {
        this.sessionTimeout = sessionTimeout;
    }

    @Override
    public String getRequestCharacterEncoding() {
        return "UTF-8";
    }

    @Override
    public void setRequestCharacterEncoding(String encoding) {}

    @Override
    public String getResponseCharacterEncoding() {
        return "UTF-8";
    }

    @Override
    public void setResponseCharacterEncoding(String encoding) {}

    private Path resolve(String path) {
        if (path == null || !path.startsWith("/")) {
            return null;
        }
        Path resolved = docBase.resolve(path.substring(1)).normalize();
        if (!resolved.startsWith(docBase)) {
            return null;
        }
        return resolved;
    }

    private static final class SessionCookieConfigImpl implements SessionCookieConfig {
        private String name = SessionManager.COOKIE;
        private String path = "/";
        private boolean httpOnly = true;
        private int maxAge = -1;

        @Override
        public void setName(String name) {
            this.name = name;
        }

        @Override
        public String getName() {
            return name;
        }

        @Override
        public void setDomain(String domain) {}

        @Override
        public String getDomain() {
            return null;
        }

        @Override
        public void setPath(String path) {
            this.path = path;
        }

        @Override
        public String getPath() {
            return path;
        }

        @Override
        public void setComment(String comment) {}

        @Override
        public String getComment() {
            return null;
        }

        @Override
        public void setHttpOnly(boolean httpOnly) {
            this.httpOnly = httpOnly;
        }

        @Override
        public boolean isHttpOnly() {
            return httpOnly;
        }

        @Override
        public void setSecure(boolean secure) {}

        @Override
        public boolean isSecure() {
            return false;
        }

        @Override
        public void setMaxAge(int maxAge) {
            this.maxAge = maxAge;
        }

        @Override
        public int getMaxAge() {
            return maxAge;
        }

        @Override
        public void setAttribute(String name, String value) {}

        @Override
        public String getAttribute(String name) {
            return null;
        }

        @Override
        public Map<String, String> getAttributes() {
            return Map.of();
        }
    }
}
