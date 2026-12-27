package local.yooz.runtime;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.CountDownLatch;

/** Isolated WAR runtime process entry point. */
public final class YoozRuntime {
    private YoozRuntime() {}

    public static void main(String[] args) throws Exception {
        Map<String, String> options = parse(args);
        String token = System.getenv("YOOZ_RUNTIME_TOKEN");
        if (token == null || token.isBlank()) {
            throw new RuntimeFailure("YOOZ_RUNTIME_TOKEN is required");
        }
        Path war = Path.of(required(options, "war"));
        Path extractDir = Path.of(required(options, "extract-dir"));
        Path readyFile = Path.of(required(options, "ready-file"));
        String bind = options.getOrDefault("bind", "127.0.0.1");
        if (!bind.equals("127.0.0.1") && !bind.equals("::1")) {
            throw new RuntimeFailure("runtime bind must be loopback");
        }
        int port = Integer.parseInt(options.getOrDefault("port", "0"));
        String contextPath = options.getOrDefault("context-path", "/");
        ExtractLimits limits =
                new ExtractLimits(
                        parseLong(options, "max-compressed-bytes", ExtractLimits.DEFAULTS.maxCompressedBytes()),
                        parseLong(
                                options,
                                "max-uncompressed-bytes",
                                ExtractLimits.DEFAULTS.maxUncompressedBytes()),
                        parseLong(options, "max-entry-bytes", ExtractLimits.DEFAULTS.maxEntryBytes()),
                        parseInt(options, "max-entries", ExtractLimits.DEFAULTS.maxEntries()));

        WarArchives.extract(war, extractDir, limits);
        WarContainer container = WarContainer.start(extractDir, contextPath);
        RuntimeServer server = new RuntimeServer(container, bind, port, token);
        Files.writeString(
                readyFile,
                Integer.toString(server.port()),
                StandardCharsets.UTF_8);
        System.out.println("yooz-runtime ready port=" + server.port());

        CountDownLatch stop = new CountDownLatch(1);
        Runtime.getRuntime()
                .addShutdownHook(
                        new Thread(
                                () -> {
                                    server.close();
                                    container.close();
                                    stop.countDown();
                                }));
        stop.await();
    }

    private static Map<String, String> parse(String[] args) {
        Map<String, String> options = new HashMap<>();
        for (int i = 0; i < args.length; i++) {
            String arg = args[i];
            if (!arg.startsWith("--") || i + 1 >= args.length) {
                throw new RuntimeFailure("invalid runtime argument");
            }
            options.put(arg.substring(2), args[++i]);
        }
        return options;
    }

    private static String required(Map<String, String> options, String name) {
        String value = options.get(name);
        if (value == null || value.isBlank()) {
            throw new RuntimeFailure("--" + name + " is required");
        }
        return value;
    }

    private static long parseLong(Map<String, String> options, String name, long fallback) {
        String value = options.get(name);
        if (value == null || value.isBlank()) {
            return fallback;
        }
        try {
            return Long.parseLong(value);
        } catch (NumberFormatException error) {
            throw new RuntimeFailure("--" + name + " must be an integer", error);
        }
    }

    private static int parseInt(Map<String, String> options, String name, int fallback) {
        String value = options.get(name);
        if (value == null || value.isBlank()) {
            return fallback;
        }
        try {
            return Integer.parseInt(value);
        } catch (NumberFormatException error) {
            throw new RuntimeFailure("--" + name + " must be an integer", error);
        }
    }
}
