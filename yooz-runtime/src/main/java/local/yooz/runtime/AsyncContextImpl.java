package local.yooz.runtime;

import jakarta.servlet.AsyncContext;
import jakarta.servlet.AsyncEvent;
import jakarta.servlet.AsyncListener;
import jakarta.servlet.ServletContext;
import jakarta.servlet.ServletException;
import jakarta.servlet.ServletRequest;
import jakarta.servlet.ServletResponse;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;

final class AsyncContextImpl implements AsyncContext {
    private static final ScheduledExecutorService TIMER =
            Executors.newSingleThreadScheduledExecutor(
                    runnable -> {
                        Thread thread = new Thread(runnable, "yooz-runtime-async");
                        thread.setDaemon(true);
                        return thread;
                    });
    private final ExchangeRequest original;
    private final ServletRequest request;
    private final ServletResponse response;
    private final WarContainer container;
    private final List<AsyncListener> listeners = new ArrayList<>();
    private long timeout = 30_000;
    private boolean started = true;
    private boolean completed;
    private ScheduledFuture<?> timer;

    AsyncContextImpl(
            ExchangeRequest original,
            ServletRequest request,
            ServletResponse response,
            WarContainer container) {
        this.original = original;
        this.request = request;
        this.response = response;
        this.container = container;
        schedule();
    }

    boolean started() {
        return started && !completed;
    }

    @Override
    public ServletRequest getRequest() {
        return request;
    }

    @Override
    public ServletResponse getResponse() {
        return response;
    }

    @Override
    public boolean hasOriginalRequestAndResponse() {
        return request == original;
    }

    @Override
    public void dispatch() {
        dispatch(original.getRequestURI());
    }

    @Override
    public void dispatch(String path) {
        dispatch(original.getServletContext(), path);
    }

    @Override
    public void dispatch(ServletContext context, String path) {
        started = false;
        cancel();
        container.dispatchAsync(original, path);
    }

    @Override
    public void complete() {
        if (completed) {
            return;
        }
        completed = true;
        started = false;
        cancel();
        AsyncEvent event = new AsyncEvent(this, request, response);
        for (AsyncListener listener : listeners) {
            try {
                listener.onComplete(event);
            } catch (IOException ignored) {
                // Listener failures must not keep the exchange open.
            }
        }
        try {
            container.finish(original);
        } catch (IOException ignored) {
            // Best-effort close after async completion.
        }
    }

    @Override
    public void start(Runnable run) {
        container.executor().execute(
                () -> {
                    Thread thread = Thread.currentThread();
                    ClassLoader previous = thread.getContextClassLoader();
                    thread.setContextClassLoader(container.classLoader());
                    try {
                        run.run();
                    } finally {
                        thread.setContextClassLoader(previous);
                    }
                });
    }

    @Override
    public void addListener(AsyncListener listener) {
        listeners.add(listener);
    }

    @Override
    public void addListener(AsyncListener listener, ServletRequest req, ServletResponse res) {
        listeners.add(listener);
    }

    @Override
    public <T extends AsyncListener> T createListener(Class<T> clazz) throws ServletException {
        try {
            return clazz.getDeclaredConstructor().newInstance();
        } catch (Exception error) {
            throw new ServletException(error);
        }
    }

    @Override
    public void setTimeout(long timeout) {
        this.timeout = timeout;
        schedule();
    }

    @Override
    public long getTimeout() {
        return timeout;
    }

    private void schedule() {
        cancel();
        if (timeout <= 0) {
            return;
        }
        timer =
                TIMER.schedule(
                        () -> {
                            AsyncEvent event = new AsyncEvent(this, request, response);
                            for (AsyncListener listener : listeners) {
                                try {
                                    listener.onTimeout(event);
                                } catch (IOException ignored) {
                                    // Continue timeout handling.
                                }
                            }
                            if (!completed) {
                                complete();
                            }
                        },
                        timeout,
                        TimeUnit.MILLISECONDS);
    }

    private void cancel() {
        if (timer != null) {
            timer.cancel(false);
        }
    }
}
