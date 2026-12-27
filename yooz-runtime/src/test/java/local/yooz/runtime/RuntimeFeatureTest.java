package local.yooz.runtime;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Base64;
import java.util.UUID;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class RuntimeFeatureTest {
    @TempDir Path temp;

    @Test
    void annotatedHelloRuns() throws Exception {
        try (Harness harness = Harness.start("annotated-hello")) {
            HttpResponse<String> response = harness.get("/hello");
            assertEquals(200, response.statusCode(), response.body());
            assertTrue(response.body().contains("hello-from-annotated-war"), response.body());
        }
    }

    @Test
    void staticWelcomeFileIsServed() throws Exception {
        try (Harness harness = Harness.start("static-files")) {
            HttpResponse<String> response = harness.get("/");
            assertEquals(200, response.statusCode(), response.body());
            assertTrue(response.body().contains("static-from-war"), response.body());
        }
    }

    @Test
    void phase10FeaturesWork() throws Exception {
        try (Harness harness = Harness.start("phase10-suite")) {
            assertEquals("phase10-welcome", harness.get("/").body().trim());
            assertEquals("filter-yes", harness.get("/filter").body().trim());
            assertEquals("phase10-listener", harness.get("/listener").body().trim());
            assertEquals("annotated-suite", harness.get("/annotated").body().trim());

            HttpResponse<String> first = harness.get("/session");
            assertEquals("session-1", first.body().trim());
            String cookie = first.headers().firstValue("Set-Cookie").orElseThrow();
            assertTrue(cookie.contains("JSESSIONID="), cookie);
            HttpResponse<String> second =
                    harness.send(
                            HttpRequest.newBuilder(harness.uri("/session"))
                                    .header("Cookie", cookie.split(";", 2)[0])
                                    .GET()
                                    .build());
            assertEquals("session-2", second.body().trim());

            HttpResponse<String> missing = harness.get("/does-not-exist");
            assertEquals(404, missing.statusCode());
            assertTrue(missing.body().contains("phase10-missing"), missing.body());

            HttpResponse<String> crash = harness.get("/crash");
            assertTrue(crash.body().contains("caught-boom"), crash.body());

            String boundary = "yoozboundary";
            String multipart =
                    "--"
                            + boundary
                            + "\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n"
                            + "Content-Type: text/plain\r\n\r\nhello-part\r\n--"
                            + boundary
                            + "--\r\n";
            HttpResponse<String> upload =
                    harness.send(
                            HttpRequest.newBuilder(harness.uri("/upload"))
                                    .header("Content-Type", "multipart/form-data; boundary=" + boundary)
                                    .POST(HttpRequest.BodyPublishers.ofString(multipart))
                                    .build());
            assertEquals(200, upload.statusCode(), upload.body());
            assertEquals("upload-hello-part", upload.body().trim());

            HttpResponse<String> async = harness.get("/async");
            assertEquals(200, async.statusCode(), async.body());
            assertEquals("async-ok", async.body().trim());

            HttpResponse<String> unauthorized = harness.get("/secure");
            assertEquals(401, unauthorized.statusCode());
            String basic =
                    "Basic "
                            + Base64.getEncoder()
                                    .encodeToString("alice:secret-pass".getBytes(StandardCharsets.UTF_8));
            HttpResponse<String> authorized =
                    harness.send(
                            HttpRequest.newBuilder(harness.uri("/secure"))
                                    .header("Authorization", basic)
                                    .GET()
                                    .build());
            assertEquals(200, authorized.statusCode(), authorized.body());
            assertEquals("secure-alice", authorized.body().trim());
        }
    }

    @Test
    void cleanShutdownReleasesWorkerThreads() throws Exception {
        Harness harness = Harness.start("minimal-hello");
        assertEquals(200, harness.get("/hello").statusCode());
        harness.close();
        long leftover =
                Thread.getAllStackTraces().keySet().stream()
                        .filter(thread -> thread.getName().startsWith("yooz-runtime-worker-"))
                        .filter(Thread::isAlive)
                        .count();
        assertEquals(0, leftover);
    }

    private static Path fixtureWar(String name) {
        Path cwd = Path.of("").toAbsolutePath();
        Path direct =
                cwd.resolve("..")
                        .resolve("examples")
                        .resolve("war-fixtures")
                        .resolve(name)
                        .resolve("target")
                        .resolve(name + ".war");
        if (Files.isRegularFile(direct)) {
            return direct.normalize();
        }
        return cwd.resolve("examples")
                .resolve("war-fixtures")
                .resolve(name)
                .resolve("target")
                .resolve(name + ".war");
    }

    private static final class Harness implements AutoCloseable {
        private final WarContainer container;
        private final RuntimeServer server;
        private final String token;
        private final HttpClient client = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(5)).build();

        private Harness(WarContainer container, RuntimeServer server, String token) {
            this.container = container;
            this.server = server;
            this.token = token;
        }

        static Harness start(String fixture) throws Exception {
            Path war = fixtureWar(fixture);
            Path extract = Files.createTempDirectory("yooz-runtime-" + fixture + "-");
            WarArchives.extract(war, extract);
            WarContainer container = WarContainer.start(extract, "/");
            String token = UUID.randomUUID().toString();
            RuntimeServer server = new RuntimeServer(container, "127.0.0.1", 0, token);
            return new Harness(container, server, token);
        }

        URI uri(String path) {
            return URI.create("http://127.0.0.1:" + server.port() + path);
        }

        HttpResponse<String> get(String path) throws Exception {
            return send(HttpRequest.newBuilder(uri(path)).GET().build());
        }

        HttpResponse<String> send(HttpRequest request) throws Exception {
            HttpRequest authed =
                    HttpRequest.newBuilder(request, (name, value) -> true)
                            .header("X-YOOZ-Runtime-Protocol", "1")
                            .header("X-YOOZ-Runtime-Token", token)
                            .build();
            return client.send(authed, HttpResponse.BodyHandlers.ofString());
        }

        @Override
        public void close() {
            server.close();
            container.close();
        }
    }
}
