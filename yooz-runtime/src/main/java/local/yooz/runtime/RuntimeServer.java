package local.yooz.runtime;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.ThreadFactory;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/** Loopback HTTP/1.1 bridge for one WAR container. */
public final class RuntimeServer implements AutoCloseable {
    private final HttpServer server;
    private final ThreadPoolExecutor executor;
    private final WarContainer container;
    private final byte[] token;

    public RuntimeServer(WarContainer container, String bind, int port, String token)
            throws IOException {
        this.container = container;
        this.token = token.getBytes(StandardCharsets.UTF_8);
        this.server = HttpServer.create(new InetSocketAddress(bind, port), 0);
        this.executor =
                new ThreadPoolExecutor(
                        4,
                        16,
                        30,
                        TimeUnit.SECONDS,
                        new ArrayBlockingQueue<>(64),
                        new NamedFactory(),
                        new ThreadPoolExecutor.AbortPolicy());
        this.server.setExecutor(executor);
        container.setExecutor(executor);
        this.server.createContext("/", this::handle);
        this.server.start();
    }

    public int port() {
        return server.getAddress().getPort();
    }

    ThreadPoolExecutor executor() {
        return executor;
    }

    private void handle(HttpExchange exchange) throws IOException {
        try {
            if (!authorized(exchange)) {
                write(exchange, 401, "unauthorized");
                return;
            }
            String path = exchange.getRequestURI().getPath();
            if ("/__yooz/health".equals(path)) {
                write(exchange, 200, "ok");
                return;
            }
            container.handle(exchange);
        } catch (RuntimeException error) {
            if (!exchange.getResponseHeaders().containsKey("Content-Type")) {
                write(exchange, 500, "runtime error");
            } else {
                exchange.close();
            }
        }
    }

    private boolean authorized(HttpExchange exchange) {
        String protocol = exchange.getRequestHeaders().getFirst("X-YOOZ-Runtime-Protocol");
        String presented = exchange.getRequestHeaders().getFirst("X-YOOZ-Runtime-Token");
        if (!"1".equals(protocol) || presented == null) {
            return false;
        }
        return MessageDigest.isEqual(token, presented.getBytes(StandardCharsets.UTF_8));
    }

    private static void write(HttpExchange exchange, int status, String body) throws IOException {
        byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
        exchange.getResponseHeaders().set("Content-Type", "text/plain;charset=UTF-8");
        exchange.sendResponseHeaders(status, bytes.length);
        exchange.getResponseBody().write(bytes);
        exchange.close();
    }

    @Override
    public void close() {
        server.stop(0);
        executor.shutdownNow();
        try {
            executor.awaitTermination(5, TimeUnit.SECONDS);
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
        }
    }

    private static final class NamedFactory implements ThreadFactory {
        private final AtomicInteger ids = new AtomicInteger();

        @Override
        public Thread newThread(Runnable runnable) {
            Thread thread = new Thread(runnable, "yooz-runtime-worker-" + ids.incrementAndGet());
            thread.setDaemon(true);
            return thread;
        }
    }
}
