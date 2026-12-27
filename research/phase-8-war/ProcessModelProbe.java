import java.io.IOException;
import java.lang.management.ManagementFactory;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Phase 8 research probe for WAR process-model measurements.
 * This is not a Servlet container and is not production runtime code.
 */
public final class ProcessModelProbe {
    private static final int PAYLOAD_BYTES = 8 * 1024 * 1024;

    private ProcessModelProbe() {}

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            throw new IllegalArgumentException("usage: isolated <id> | shared <count>");
        }
        String readyPath = System.getProperty("yooz.probe.ready");
        long holdMs = Long.parseLong(System.getProperty("yooz.probe.holdMs", "10000"));
        if ("isolated".equals(args[0])) {
            byte[] payload = allocate(args[1]);
            markReady(readyPath, ManagementFactory.getRuntimeMXBean().getName());
            hold(payload, holdMs);
            return;
        }
        if ("shared".equals(args[0])) {
            int count = Integer.parseInt(args[1]);
            List<URLClassLoader> loaders = new ArrayList<>();
            List<byte[]> payloads = new ArrayList<>();
            for (int i = 0; i < count; i++) {
                URLClassLoader loader = new URLClassLoader(new URL[0], ProcessModelProbe.class.getClassLoader());
                loaders.add(loader);
                payloads.add(allocate("shared-" + i));
            }
            markReady(readyPath, ManagementFactory.getRuntimeMXBean().getName());
            hold(payloads.get(0), holdMs);
            for (URLClassLoader loader : loaders) {
                loader.close();
            }
            return;
        }
        throw new IllegalArgumentException("unknown mode " + args[0]);
    }

    private static byte[] allocate(String label) {
        byte[] payload = new byte[PAYLOAD_BYTES];
        payload[0] = (byte) label.length();
        return payload;
    }

    private static void markReady(String readyPath, String name) throws IOException {
        if (readyPath == null || readyPath.isBlank()) {
            throw new IllegalStateException("yooz.probe.ready is required");
        }
        Files.writeString(Path.of(readyPath), name, StandardCharsets.UTF_8);
    }

    private static void hold(byte[] payload, long holdMs) throws InterruptedException {
        Thread.sleep(holdMs);
        if (payload[0] == 0) {
            throw new IllegalStateException("payload was discarded");
        }
    }
}
