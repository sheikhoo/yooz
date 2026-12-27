package local.yooz.runtime;

import jakarta.servlet.ServletContext;
import jakarta.servlet.http.HttpSession;
import jakarta.servlet.http.HttpSessionEvent;
import jakarta.servlet.http.HttpSessionListener;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Bounded in-memory HTTP sessions for one WAR. */
final class SessionManager {
    static final String COOKIE = "JSESSIONID";
    private static final int MAX_SESSIONS = 10_000;
    private final ConcurrentHashMap<String, SessionImpl> sessions = new ConcurrentHashMap<>();
    private final SecureRandom random = new SecureRandom();
    private final int timeoutSeconds;
    private final ServletContext context;
    private final List<HttpSessionListener> listeners;

    SessionManager(ServletContext context, int timeoutMinutes, List<HttpSessionListener> listeners) {
        this.context = context;
        this.timeoutSeconds = timeoutMinutes <= 0 ? 30 * 60 : timeoutMinutes * 60;
        this.listeners = List.copyOf(listeners);
    }

    SessionImpl get(String id) {
        expire();
        if (id == null) {
            return null;
        }
        SessionImpl session = sessions.get(id);
        if (session == null || session.expired(timeoutSeconds)) {
            if (session != null) {
                invalidate(session);
            }
            return null;
        }
        session.touch();
        return session;
    }

    SessionImpl create() {
        expire();
        if (sessions.size() >= MAX_SESSIONS) {
            throw new IllegalStateException("session limit reached");
        }
        byte[] bytes = new byte[16];
        random.nextBytes(bytes);
        SessionImpl session = new SessionImpl(HexFormat.of().formatHex(bytes), context, this);
        sessions.put(session.getId(), session);
        HttpSessionEvent event = new HttpSessionEvent(session);
        for (HttpSessionListener listener : listeners) {
            listener.sessionCreated(event);
        }
        return session;
    }

    String changeId(SessionImpl session) {
        sessions.remove(session.getId());
        byte[] bytes = new byte[16];
        random.nextBytes(bytes);
        String id = HexFormat.of().formatHex(bytes);
        session.replaceId(id);
        sessions.put(id, session);
        return id;
    }

    void invalidate(SessionImpl session) {
        if (sessions.remove(session.getId(), session)) {
            HttpSessionEvent event = new HttpSessionEvent(session);
            for (HttpSessionListener listener : listeners) {
                listener.sessionDestroyed(event);
            }
            session.markInvalid();
        }
    }

    void destroyAll() {
        for (SessionImpl session : new ArrayList<>(sessions.values())) {
            invalidate(session);
        }
    }

    int timeoutSeconds() {
        return timeoutSeconds;
    }

    private void expire() {
        for (SessionImpl session : sessions.values()) {
            if (session.expired(timeoutSeconds)) {
                invalidate(session);
            }
        }
    }
}
