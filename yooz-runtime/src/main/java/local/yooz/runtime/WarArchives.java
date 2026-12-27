package local.yooz.runtime;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.Enumeration;
import java.util.HashSet;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipException;
import java.util.zip.ZipFile;

/** Validates and extracts WAR archives without following zip-slip paths. */
public final class WarArchives {
    private static final int BUFFER_SIZE = 8192;

    private WarArchives() {}

    public static void validate(Path war) {
        validate(war, ExtractLimits.DEFAULTS);
    }

    public static void validate(Path war, ExtractLimits limits) {
        inspect(war, limits, null);
    }

    public static void extract(Path war, Path destination) {
        extract(war, destination, ExtractLimits.DEFAULTS);
    }

    public static void extract(Path war, Path destination, ExtractLimits limits) {
        try {
            inspect(war, limits, destination);
        } catch (RuntimeException error) {
            deleteRecursively(destination);
            throw error;
        }
    }

    private static void inspect(Path war, ExtractLimits limits, Path destination) {
        if (!Files.isRegularFile(war)) {
            throw new RuntimeFailure("WAR path is not a file");
        }
        String name = war.getFileName().toString().toLowerCase();
        if (!name.endsWith(".war")) {
            throw new RuntimeFailure("artifact must end with .war");
        }
        try {
            long compressed = Files.size(war);
            if (compressed > limits.maxCompressedBytes()) {
                throw new RuntimeFailure("WAR archive exceeds the compressed size limit");
            }
        } catch (IOException error) {
            throw new RuntimeFailure("WAR archive is not a valid ZIP file", error);
        }
        boolean created = false;
        FileSystem zipFs = null;
        try (ZipFile zip = new ZipFile(war.toFile())) {
            zipFs = openZipFileSystem(war);
            Set<String> unixSymlinks = unixSymlinkNames(war);
            Enumeration<? extends ZipEntry> entries = zip.entries();
            if (!entries.hasMoreElements()) {
                closeQuietly(zipFs);
                throw new RuntimeFailure("WAR archive contains no entries");
            }
            Path root = null;
            if (destination != null) {
                Files.createDirectories(destination);
                created = true;
                root = destination.toAbsolutePath().normalize();
            }
            boolean webInf = false;
            int count = 0;
            long total = 0;
            Set<String> seen = new HashSet<>();
            while (entries.hasMoreElements()) {
                ZipEntry entry = entries.nextElement();
                count++;
                if (count > limits.maxEntries()) {
                    throw new RuntimeFailure("WAR archive exceeds the entry count limit");
                }
                String entryName = normalize(entry.getName());
                if (entryName.isEmpty() || isUnsafe(entryName)) {
                    throw new RuntimeFailure("WAR archive contains a path traversal entry");
                }
                if (unixSymlinks.contains(entryName)
                        || (zipFs != null && isSymlink(zipFs, entryName))) {
                    throw new RuntimeFailure("WAR archive contains a symbolic link entry");
                }
                if (!seen.add(entryName)) {
                    throw new RuntimeFailure("WAR archive contains a duplicate entry");
                }
                if (entryName.equals("WEB-INF")
                        || entryName.equals("WEB-INF/")
                        || entryName.startsWith("WEB-INF/")) {
                    webInf = true;
                }
                if (entry.isDirectory() || entryName.endsWith("/")) {
                    if (root != null) {
                        Path target = resolveInside(root, entryName);
                        Files.createDirectories(target);
                    }
                    continue;
                }
                if (entry.getSize() > limits.maxEntryBytes()) {
                    throw new RuntimeFailure("WAR archive entry exceeds the size limit");
                }
                total += copyBounded(zip, entry, root, entryName, limits, total);
                if (total > limits.maxUncompressedBytes()) {
                    throw new RuntimeFailure("WAR archive exceeds the uncompressed size limit");
                }
            }
            if (!webInf) {
                throw new RuntimeFailure("WAR archive must contain WEB-INF");
            }
            if (zip.size() != seen.size()) {
                throw new RuntimeFailure("WAR archive contains a duplicate entry");
            }
        } catch (ZipException error) {
            if (created) {
                deleteRecursively(destination);
            }
            throw new RuntimeFailure("WAR archive is not a valid ZIP file", error);
        } catch (IOException error) {
            if (created) {
                deleteRecursively(destination);
            }
            throw new RuntimeFailure("failed to extract WAR archive", error);
        } catch (RuntimeException error) {
            if (error instanceof RuntimeFailure) {
                throw error;
            }
            if (created) {
                deleteRecursively(destination);
            }
            throw new RuntimeFailure("WAR archive is not a valid ZIP file", error);
        } catch (Exception error) {
            if (created) {
                deleteRecursively(destination);
            }
            throw new RuntimeFailure("WAR archive is not a valid ZIP file", error);
        } finally {
            closeQuietly(zipFs);
        }
    }

    private static long copyBounded(
            ZipFile zip,
            ZipEntry entry,
            Path root,
            String entryName,
            ExtractLimits limits,
            long totalBefore)
            throws IOException {
        long written = 0;
        byte[] buffer = new byte[BUFFER_SIZE];
        try (InputStream input = zip.getInputStream(entry)) {
            OutputStream output = null;
            try {
                if (root != null) {
                    Path target = resolveInside(root, entryName);
                    Files.createDirectories(target.getParent());
                    if (Files.exists(target) && Files.isSymbolicLink(target)) {
                        throw new RuntimeFailure("WAR archive contains a symbolic link entry");
                    }
                    output = Files.newOutputStream(target);
                }
                int read;
                while ((read = input.read(buffer)) != -1) {
                    written += read;
                    if (written > limits.maxEntryBytes()
                            || totalBefore + written > limits.maxUncompressedBytes()) {
                        throw new RuntimeFailure(
                                written > limits.maxEntryBytes()
                                        ? "WAR archive entry exceeds the size limit"
                                        : "WAR archive exceeds the uncompressed size limit");
                    }
                    if (output != null) {
                        output.write(buffer, 0, read);
                    }
                }
            } finally {
                if (output != null) {
                    output.close();
                }
            }
        }
        return written;
    }

    private static Path resolveInside(Path root, String entryName) {
        Path target = root.resolve(entryName).normalize();
        if (!target.startsWith(root)) {
            throw new RuntimeFailure("WAR archive contains a path traversal entry");
        }
        return target;
    }

    static String normalize(String name) {
        return name.replace('\\', '/');
    }

    static boolean isUnsafe(String name) {
        if (name.startsWith("/") || name.startsWith("//") || name.startsWith("\\")) {
            return true;
        }
        if (name.length() >= 2 && name.charAt(1) == ':') {
            return true;
        }
        if (name.indexOf('\0') >= 0) {
            return true;
        }
        for (String part : name.split("/")) {
            if (part.equals("..")) {
                return true;
            }
        }
        return false;
    }

    static boolean isSymlink(FileSystem zipFs, String entryName) {
        try {
            return Files.isSymbolicLink(zipFs.getPath("/" + entryName));
        } catch (RuntimeException error) {
            throw new RuntimeFailure("WAR archive contains a path traversal entry");
        }
    }

    static Set<String> unixSymlinkNames(Path war) {
        Set<String> names = new HashSet<>();
        try (java.io.RandomAccessFile file = new java.io.RandomAccessFile(war.toFile(), "r")) {
            long size = file.length();
            if (size < 22) {
                return names;
            }
            int tailLen = (int) Math.min(size, 22 + 65535);
            byte[] tail = new byte[tailLen];
            file.seek(size - tailLen);
            file.readFully(tail);
            int eocd = findEocd(tail);
            if (eocd < 0) {
                return names;
            }
            int entries = u16(tail, eocd + 10);
            long cenOffset = u32(tail, eocd + 16) & 0xffffffffL;
            long cenSize = u32(tail, eocd + 12) & 0xffffffffL;
            if (cenOffset < 0 || cenSize < 0 || cenOffset + cenSize > size || cenSize > 16 * 1024 * 1024) {
                return names;
            }
            byte[] cen = new byte[(int) cenSize];
            file.seek(cenOffset);
            file.readFully(cen);
            int offset = 0;
            for (int i = 0; i < entries && offset + 46 <= cen.length; i++) {
                if (u32(cen, offset) != 0x02014b50) {
                    break;
                }
                int madeBy = u16(cen, offset + 4);
                int nameLen = u16(cen, offset + 28);
                int extraLen = u16(cen, offset + 30);
                int commentLen = u16(cen, offset + 32);
                int external = u32(cen, offset + 38);
                int nameStart = offset + 46;
                if (nameStart + nameLen > cen.length) {
                    break;
                }
                String name =
                        normalize(
                                new String(
                                        cen,
                                        nameStart,
                                        nameLen,
                                        java.nio.charset.StandardCharsets.UTF_8));
                int unixMode = (external >>> 16) & 0xffff;
                if ((madeBy >>> 8) == 3 && (unixMode & 0xf000) == 0xa000) {
                    names.add(name);
                }
                offset = nameStart + nameLen + extraLen + commentLen;
            }
        } catch (IOException ignored) {
            return names;
        }
        return names;
    }

    private static int findEocd(byte[] data) {
        int min = Math.max(0, data.length - 22 - 65535);
        for (int i = data.length - 22; i >= min; i--) {
            if (u32(data, i) == 0x06054b50) {
                return i;
            }
        }
        return -1;
    }

    private static int u16(byte[] data, int offset) {
        return (data[offset] & 0xff) | ((data[offset + 1] & 0xff) << 8);
    }

    private static int u32(byte[] data, int offset) {
        return (data[offset] & 0xff)
                | ((data[offset + 1] & 0xff) << 8)
                | ((data[offset + 2] & 0xff) << 16)
                | ((data[offset + 3] & 0xff) << 24);
    }

    private static FileSystem openZipFileSystem(Path war) {
        try {
            return FileSystems.newFileSystem(war);
        } catch (Exception error) {
            return null;
        }
    }

    private static void closeQuietly(FileSystem zipFs) {
        if (zipFs == null) {
            return;
        }
        try {
            zipFs.close();
        } catch (IOException ignored) {
            // The ZipFile close remains authoritative.
        }
    }

    static void deleteRecursively(Path root) {
        if (root == null || !Files.exists(root)) {
            return;
        }
        try {
            Files.walkFileTree(
                    root,
                    new SimpleFileVisitor<>() {
                        @Override
                        public FileVisitResult visitFile(Path file, BasicFileAttributes attrs)
                                throws IOException {
                            Files.deleteIfExists(file);
                            return FileVisitResult.CONTINUE;
                        }

                        @Override
                        public FileVisitResult postVisitDirectory(Path dir, IOException error)
                                throws IOException {
                            Files.deleteIfExists(dir);
                            return FileVisitResult.CONTINUE;
                        }
                    });
        } catch (IOException ignored) {
            // Best-effort cleanup after a failed extract.
        }
    }
}
