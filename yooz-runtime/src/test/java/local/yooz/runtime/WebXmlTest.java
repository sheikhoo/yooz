package local.yooz.runtime;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class WebXmlTest {
    @TempDir Path temp;

    @Test
    void parsesMinimalHello() throws Exception {
        Path war =
                fixtureRoot()
                        .resolve("minimal-hello")
                        .resolve("target")
                        .resolve("minimal-hello.war");
        Path dest = temp.resolve("hello");
        WarArchives.extract(war, dest);
        WebXml xml = WebXml.parse(dest);
        assertEquals(1, xml.servlets.size());
        assertEquals("/hello", xml.servletMappings.get(0).pattern());
        assertTrue(xml.metadataComplete);
    }

    @Test
    void parsesAnnotatedDescriptorWithoutMappings() throws Exception {
        Path war =
                fixtureRoot()
                        .resolve("annotated-hello")
                        .resolve("target")
                        .resolve("annotated-hello.war");
        Path dest = temp.resolve("annotated");
        WarArchives.extract(war, dest);
        WebXml xml = WebXml.parse(dest);
        assertTrue(xml.servlets.isEmpty());
        assertFalse(xml.metadataComplete);
    }

    private static Path fixtureRoot() {
        Path cwd = Path.of("").toAbsolutePath();
        Path direct = cwd.resolve("..").resolve("examples").resolve("war-fixtures");
        if (Files.isDirectory(direct)) {
            return direct.normalize();
        }
        return cwd.resolve("examples").resolve("war-fixtures");
    }
}
