package local.yooz.runtime;

import jakarta.servlet.ServletContext;
import jakarta.servlet.http.HttpSession;
import java.util.Collections;
import java.util.Enumeration;
import java.util.concurrent.ConcurrentHashMap;

final class SessionImpl implements HttpSession {
    private String id;
    private final ServletContext context;
    private final SessionManager manager;
    private final long created = System.currentTimeMillis();
    private volatile long accessed = created;
    private volatile boolean valid = true;
    private volatile boolean isNew = true;
    private final ConcurrentHashMap<String, Object> attributes = new ConcurrentHashMap<>();

    SessionImpl(String id, ServletContext context, SessionManager manager) {
        this.id = id;
        this.context = context;
        this.manager = manager;
    }

    void touch() {
        accessed = System.currentTimeMillis();
        isNew = false;
    }

    void replaceId(String id) {
        this.id = id;
    }

    void markInvalid() {
        valid = false;
        attributes.clear();
    }

    boolean expired(int timeoutSeconds) {
        return timeoutSeconds > 0
                && System.currentTimeMillis() - accessed > timeoutSeconds * 1000L;
    }

    @Override
    public long getCreationTime() {
        check();
        return created;
    }

    @Override
    public String getId() {
        return id;
    }

    @Override
    public long getLastAccessedTime() {
        check();
        return accessed;
    }

    @Override
    public ServletContext getServletContext() {
        return context;
    }

    @Override
    public void setMaxInactiveInterval(int interval) {
        check();
    }

    @Override
    public int getMaxInactiveInterval() {
        return manager.timeoutSeconds();
    }

    @Override
    public Object getAttribute(String name) {
        check();
        return attributes.get(name);
    }

    @Override
    public Enumeration<String> getAttributeNames() {
        check();
        return Collections.enumeration(attributes.keySet());
    }

    @Override
    public void setAttribute(String name, Object value) {
        check();
        if (value == null) {
            attributes.remove(name);
        } else {
            attributes.put(name, value);
        }
    }

    @Override
    public void removeAttribute(String name) {
        check();
        attributes.remove(name);
    }

    @Override
    public void invalidate() {
        check();
        manager.invalidate(this);
    }

    @Override
    public boolean isNew() {
        check();
        return isNew;
    }

    private void check() {
        if (!valid) {
            throw new IllegalStateException("session is invalid");
        }
    }
}
