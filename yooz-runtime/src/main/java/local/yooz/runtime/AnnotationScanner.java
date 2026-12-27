package local.yooz.runtime;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.List;
import java.util.Map;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;

/** Scans WAR classes for Servlet annotations without initializing application classes. */
final class AnnotationScanner {
    static final String WEB_SERVLET = "jakarta.servlet.annotation.WebServlet";
    static final String WEB_FILTER = "jakarta.servlet.annotation.WebFilter";
    static final String WEB_LISTENER = "jakarta.servlet.annotation.WebListener";
    static final String MULTIPART = "jakarta.servlet.annotation.MultipartConfig";

    private AnnotationScanner() {}

    static List<ClassFileAnnotations.ParsedClass> scan(Path explodedWar) {
        List<ClassFileAnnotations.ParsedClass> found = new ArrayList<>();
        Path classes = explodedWar.resolve("WEB-INF").resolve("classes");
        if (Files.isDirectory(classes)) {
            scanDirectory(classes, classes, found);
        }
        Path lib = explodedWar.resolve("WEB-INF").resolve("lib");
        if (Files.isDirectory(lib)) {
            try (DirectoryStream<Path> stream = Files.newDirectoryStream(lib, "*.jar")) {
                for (Path jar : stream) {
                    scanJar(jar, found);
                }
            } catch (IOException error) {
                throw new RuntimeFailure("failed to scan WEB-INF/lib", error);
            }
        }
        return found;
    }

    private static void scanDirectory(
            Path root, Path current, List<ClassFileAnnotations.ParsedClass> found) {
        try (DirectoryStream<Path> stream = Files.newDirectoryStream(current)) {
            for (Path child : stream) {
                if (Files.isDirectory(child)) {
                    scanDirectory(root, child, found);
                } else if (child.getFileName().toString().endsWith(".class")
                        && !child.getFileName().toString().contains("$")) {
                    found.add(ClassFileAnnotations.parse(Files.readAllBytes(child)));
                }
            }
        } catch (IOException error) {
            throw new RuntimeFailure("failed to scan WEB-INF/classes", error);
        }
    }

    private static void scanJar(Path jar, List<ClassFileAnnotations.ParsedClass> found) {
        try (JarFile file = new JarFile(jar.toFile())) {
            Enumeration<JarEntry> entries = file.entries();
            while (entries.hasMoreElements()) {
                JarEntry entry = entries.nextElement();
                String name = entry.getName();
                if (entry.isDirectory() || !name.endsWith(".class") || name.contains("$")) {
                    continue;
                }
                try (InputStream input = file.getInputStream(entry)) {
                    found.add(ClassFileAnnotations.parse(input.readAllBytes()));
                }
            }
        } catch (IOException error) {
            throw new RuntimeFailure("failed to scan " + jar.getFileName(), error);
        }
    }

    static List<String> strings(Map<String, Object> values, String primary, String fallback) {
        Object raw = values.get(primary);
        if (raw == null) {
            raw = values.get(fallback);
        }
        if (raw == null) {
            return List.of();
        }
        if (raw instanceof List<?> list) {
            List<String> result = new ArrayList<>();
            for (Object item : list) {
                result.add(String.valueOf(item));
            }
            return result;
        }
        return List.of(String.valueOf(raw));
    }

    static String string(Map<String, Object> values, String name, String fallback) {
        Object raw = values.get(name);
        return raw == null ? fallback : String.valueOf(raw);
    }

    static boolean bool(Map<String, Object> values, String name) {
        Object raw = values.get(name);
        if (raw instanceof Integer number) {
            return number != 0;
        }
        return Boolean.TRUE.equals(raw);
    }

    static long number(Map<String, Object> values, String name, long fallback) {
        Object raw = values.get(name);
        if (raw instanceof Number value) {
            return value.longValue();
        }
        return fallback;
    }
}
