package local.yooz.runtime;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class WarArchivesTest {
    @TempDir Path temp;

    @Test
    void rejectsZipSlipAndMissingWebInf() throws Exception {
        Path fixtures = fixtureDir();
        RuntimeFailure slip =
                assertThrows(
                        RuntimeFailure.class,
                        () -> WarArchives.validate(fixtures.resolve("zip-slip.war")));
        assertTrue(slip.getMessage().contains("path traversal"), slip.getMessage());
        RuntimeFailure missing =
                assertThrows(
                        RuntimeFailure.class,
                        () -> WarArchives.validate(fixtures.resolve("missing-webinf.war")));
        assertTrue(missing.getMessage().contains("WEB-INF"));
        RuntimeFailure bogus =
                assertThrows(
                        RuntimeFailure.class,
                        () -> WarArchives.validate(fixtures.resolve("not-a-zip.war")));
        assertTrue(bogus.getMessage().contains("ZIP") || bogus.getMessage().contains("WAR"));
    }

    @Test
    void extractsMinimalHello() throws Exception {
        Path war =
                fixtureDir()
                        .getParent()
                        .resolve("minimal-hello")
                        .resolve("target")
                        .resolve("minimal-hello.war");
        Path dest = temp.resolve("exploded");
        WarArchives.extract(war, dest);
        assertTrue(Files.isRegularFile(dest.resolve("WEB-INF").resolve("web.xml")));
    }

    @Test
    void rejectsOversizedCompressedArchive() throws Exception {
        Path war = writeWar("big-compressed.war", zip -> writeFile(zip, "WEB-INF/web.xml", "<web/>"));
        ExtractLimits limits = new ExtractLimits(8, 1024, 1024, 10);
        RuntimeFailure error =
                assertThrows(RuntimeFailure.class, () -> WarArchives.extract(war, temp.resolve("out"), limits));
        assertTrue(error.getMessage().contains("compressed"));
        assertFalse(Files.exists(temp.resolve("out")));
    }

    @Test
    void rejectsExcessiveUncompressedSizeFromStreamedBytes() throws Exception {
        Path war =
                writeWar(
                        "bomb.war",
                        zip -> {
                            writeFile(zip, "WEB-INF/web.xml", "<web/>");
                            writeFile(zip, "payload.bin", "0123456789abcdef");
                        });
        ExtractLimits limits = new ExtractLimits(1024 * 1024, 20, 20, 10);
        RuntimeFailure error =
                assertThrows(RuntimeFailure.class, () -> WarArchives.extract(war, temp.resolve("bomb"), limits));
        assertTrue(error.getMessage().contains("uncompressed") || error.getMessage().contains("entry"));
        assertFalse(Files.exists(temp.resolve("bomb")));
    }

    @Test
    void rejectsExcessiveEntryCount() throws Exception {
        Path war =
                writeWar(
                        "many.war",
                        zip -> {
                            writeFile(zip, "WEB-INF/web.xml", "<web/>");
                            writeFile(zip, "a.txt", "a");
                            writeFile(zip, "b.txt", "b");
                        });
        ExtractLimits limits = new ExtractLimits(1024 * 1024, 1024, 1024, 2);
        RuntimeFailure error =
                assertThrows(RuntimeFailure.class, () -> WarArchives.validate(war, limits));
        assertTrue(error.getMessage().contains("entry count"));
    }

    @Test
    void rejectsAbsoluteAndDrivePaths() throws Exception {
        Path absolute = writeWar("abs.war", zip -> {
            writeFile(zip, "WEB-INF/web.xml", "<web/>");
            writeFile(zip, "/tmp/evil.txt", "nope");
        });
        RuntimeFailure abs =
                assertThrows(RuntimeFailure.class, () -> WarArchives.validate(absolute));
        assertTrue(abs.getMessage().contains("path traversal"));

        Path drive = writeWar("drive.war", zip -> {
            writeFile(zip, "WEB-INF/web.xml", "<web/>");
            writeFile(zip, "C:/Windows/evil.txt", "nope");
        });
        RuntimeFailure driveError =
                assertThrows(RuntimeFailure.class, () -> WarArchives.validate(drive));
        assertTrue(driveError.getMessage().contains("path traversal"));
    }

    @Test
    void rejectsDuplicateEntries() throws Exception {
        Path war = temp.resolve("dup.war");
        Files.write(war, duplicateEntryWar());
        RuntimeFailure error = assertThrows(RuntimeFailure.class, () -> WarArchives.validate(war));
        assertTrue(error.getMessage().contains("duplicate"));
    }

    @Test
    void rejectsCorruptedZipAndCleansPartialExtract() throws Exception {
        Path war = temp.resolve("partial.war");
        try (ZipOutputStream zip = new ZipOutputStream(Files.newOutputStream(war))) {
            writeFile(zip, "WEB-INF/web.xml", "<web/>");
            writeFile(zip, "ok.txt", "ok");
        }
        Path dest = temp.resolve("partial-out");
        WarArchives.extract(war, dest);
        assertTrue(Files.isRegularFile(dest.resolve("ok.txt")));

        Path corrupt = temp.resolve("corrupt.war");
        byte[] bytes = Files.readAllBytes(war);
        Files.write(corrupt, java.util.Arrays.copyOf(bytes, Math.max(22, bytes.length / 2)));
        Path corruptDest = temp.resolve("corrupt-out");
        assertThrows(RuntimeFailure.class, () -> WarArchives.extract(corrupt, corruptDest));
        assertFalse(Files.exists(corruptDest));
    }

    @Test
    void rejectsUnixSymbolicLinkEntries() throws Exception {
        Path war = temp.resolve("symlink.war");
        Files.write(war, unixSymlinkWar());
        RuntimeFailure error = assertThrows(RuntimeFailure.class, () -> WarArchives.validate(war));
        assertTrue(error.getMessage().contains("symbolic link"), error.getMessage());
    }

    @Test
    void rejectsInvalidLimits() {
        assertThrows(RuntimeFailure.class, () -> new ExtractLimits(0, 10, 10, 10));
        assertThrows(RuntimeFailure.class, () -> new ExtractLimits(10, 5, 10, 10));
    }

    private Path writeWar(String name, ZipWriter writer) throws IOException {
        Path war = temp.resolve(name);
        try (ZipOutputStream zip = new ZipOutputStream(Files.newOutputStream(war))) {
            writer.write(zip);
        }
        return war;
    }

    private static void writeFile(ZipOutputStream zip, String name, String contents) throws IOException {
        zip.putNextEntry(new ZipEntry(name));
        zip.write(contents.getBytes(StandardCharsets.UTF_8));
        zip.closeEntry();
    }

    private static byte[] unixSymlinkWar() throws IOException {
        java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
        writeStored(bytes, "WEB-INF/web.xml", "<web/>".getBytes(StandardCharsets.UTF_8), true);
        writeUnixSymlink(bytes, "link.txt", "WEB-INF/web.xml");
        writeCentralDirectory(bytes);
        return bytes.toByteArray();
    }

    private static void writeUnixSymlink(
            java.io.ByteArrayOutputStream out, String name, String target) throws IOException {
        byte[] data = target.getBytes(StandardCharsets.UTF_8);
        int offset = out.size();
        byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
        int crc = crc32(data);
        writeInt(out, 0x04034b50);
        writeShort(out, 20);
        writeShort(out, 0);
        writeShort(out, 0);
        writeShort(out, 0);
        writeShort(out, 0);
        writeInt(out, crc);
        writeInt(out, data.length);
        writeInt(out, data.length);
        writeShort(out, nameBytes.length);
        writeShort(out, 0);
        out.write(nameBytes);
        out.write(data);
        CENTRAL.add(new Cen(name, crc, data.length, offset, true));
    }

    private static byte[] duplicateEntryWar() throws IOException {
        java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
        writeStored(bytes, "WEB-INF/web.xml", "<web/>".getBytes(StandardCharsets.UTF_8), true);
        writeStored(bytes, "dup.txt", "one".getBytes(StandardCharsets.UTF_8), false);
        writeStored(bytes, "dup.txt", "two".getBytes(StandardCharsets.UTF_8), false);
        writeCentralDirectory(bytes);
        return bytes.toByteArray();
    }

    private static final java.util.List<Cen> CENTRAL = new java.util.ArrayList<>();

    private record Cen(String name, int crc, int size, int offset, boolean symlink) {}

    private static void writeStored(
            java.io.ByteArrayOutputStream out, String name, byte[] data, boolean reset)
            throws IOException {
        if (reset) {
            CENTRAL.clear();
        }
        int offset = out.size();
        byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
        int crc = crc32(data);
        writeInt(out, 0x04034b50);
        writeShort(out, 20);
        writeShort(out, 0);
        writeShort(out, 0);
        writeShort(out, 0);
        writeShort(out, 0);
        writeInt(out, crc);
        writeInt(out, data.length);
        writeInt(out, data.length);
        writeShort(out, nameBytes.length);
        writeShort(out, 0);
        out.write(nameBytes);
        out.write(data);
        CENTRAL.add(new Cen(name, crc, data.length, offset, false));
    }

    private static void writeCentralDirectory(java.io.ByteArrayOutputStream out) throws IOException {
        int start = out.size();
        for (Cen entry : CENTRAL) {
            byte[] nameBytes = entry.name.getBytes(StandardCharsets.UTF_8);
            writeInt(out, 0x02014b50);
            writeShort(out, entry.symlink ? 0x0314 : 20);
            writeShort(out, 20);
            writeShort(out, 0);
            writeShort(out, 0);
            writeShort(out, 0);
            writeShort(out, 0);
            writeInt(out, entry.crc);
            writeInt(out, entry.size);
            writeInt(out, entry.size);
            writeShort(out, nameBytes.length);
            writeShort(out, 0);
            writeShort(out, 0);
            writeShort(out, 0);
            writeShort(out, 0);
            writeInt(out, entry.symlink ? 0xA1FF0000 : 0);
            writeInt(out, entry.offset);
            out.write(nameBytes);
        }
        int size = out.size() - start;
        writeInt(out, 0x06054b50);
        writeShort(out, 0);
        writeShort(out, 0);
        writeShort(out, CENTRAL.size());
        writeShort(out, CENTRAL.size());
        writeInt(out, size);
        writeInt(out, start);
        writeShort(out, 0);
    }

    private static int crc32(byte[] data) {
        java.util.zip.CRC32 crc = new java.util.zip.CRC32();
        crc.update(data);
        return (int) crc.getValue();
    }

    private static void writeInt(java.io.ByteArrayOutputStream out, int value) {
        out.write(value & 0xff);
        out.write((value >>> 8) & 0xff);
        out.write((value >>> 16) & 0xff);
        out.write((value >>> 24) & 0xff);
    }

    private static void writeShort(java.io.ByteArrayOutputStream out, int value) {
        out.write(value & 0xff);
        out.write((value >>> 8) & 0xff);
    }

    private static Path fixtureDir() {
        Path cwd = Path.of("").toAbsolutePath();
        Path direct = cwd.resolve("..").resolve("examples").resolve("war-fixtures").resolve("malformed");
        if (Files.isDirectory(direct)) {
            return direct.normalize();
        }
        return cwd.resolve("examples").resolve("war-fixtures").resolve("malformed");
    }

    @FunctionalInterface
    private interface ZipWriter {
        void write(ZipOutputStream zip) throws IOException;
    }
}
