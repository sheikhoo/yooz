package local.yooz.runtime;

import jakarta.servlet.http.Part;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/** Bounded multipart/form-data parser. */
final class MultipartSupport {
    private MultipartSupport() {}

    static List<PartImpl> parse(byte[] body, String contentType, WebXml.MultipartDef config)
            throws IOException {
        String boundary = boundary(contentType);
        if (boundary == null) {
            throw new IllegalStateException("multipart boundary is missing");
        }
        long maxRequest = config.maxRequestSize() < 0 ? 1_048_576 : config.maxRequestSize();
        long maxFile = config.maxFileSize() < 0 ? 1_048_576 : config.maxFileSize();
        if (body.length > maxRequest) {
            throw new IllegalStateException("multipart request exceeds maxRequestSize");
        }
        byte[] marker = ("--" + boundary).getBytes(StandardCharsets.ISO_8859_1);
        List<PartImpl> parts = new ArrayList<>();
        int index = indexOf(body, marker, 0);
        while (index >= 0) {
            int start = index + marker.length;
            if (start + 1 < body.length && body[start] == '-' && body[start + 1] == '-') {
                break;
            }
            if (start + 1 < body.length && body[start] == '\r' && body[start + 1] == '\n') {
                start += 2;
            }
            int next = indexOf(body, marker, start);
            if (next < 0) {
                break;
            }
            int end = next;
            if (end >= 2 && body[end - 2] == '\r' && body[end - 1] == '\n') {
                end -= 2;
            }
            parts.add(parsePart(body, start, end, maxFile));
            index = next;
        }
        return parts;
    }

    static String boundary(String contentType) {
        if (contentType == null) {
            return null;
        }
        for (String piece : contentType.split(";")) {
            String trimmed = piece.trim();
            if (trimmed.toLowerCase(Locale.ROOT).startsWith("boundary=")) {
                String value = trimmed.substring("boundary=".length()).trim();
                if (value.startsWith("\"") && value.endsWith("\"") && value.length() >= 2) {
                    value = value.substring(1, value.length() - 1);
                }
                return value;
            }
        }
        return null;
    }

    private static PartImpl parsePart(byte[] body, int start, int end, long maxFile)
            throws IOException {
        int headerEnd = indexOf(body, new byte[] {'\r', '\n', '\r', '\n'}, start);
        if (headerEnd < 0 || headerEnd > end) {
            throw new IOException("multipart part is missing headers");
        }
        String headers = new String(body, start, headerEnd - start, StandardCharsets.ISO_8859_1);
        int dataStart = headerEnd + 4;
        byte[] data = new byte[Math.max(0, end - dataStart)];
        System.arraycopy(body, dataStart, data, 0, data.length);
        if (data.length > maxFile) {
            throw new IllegalStateException("multipart file exceeds maxFileSize");
        }
        Map<String, String> headerMap = new LinkedHashMap<>();
        String disposition = "";
        String contentType = "application/octet-stream";
        for (String line : headers.split("\r\n")) {
            int colon = line.indexOf(':');
            if (colon <= 0) {
                continue;
            }
            String name = line.substring(0, colon).trim();
            String value = line.substring(colon + 1).trim();
            headerMap.put(name, value);
            if (name.equalsIgnoreCase("Content-Disposition")) {
                disposition = value;
            }
            if (name.equalsIgnoreCase("Content-Type")) {
                contentType = value;
            }
        }
        String field = token(disposition, "name");
        String filename = token(disposition, "filename");
        return new PartImpl(field, filename, contentType, data, headerMap);
    }

    private static String token(String header, String key) {
        for (String piece : header.split(";")) {
            String trimmed = piece.trim();
            if (trimmed.toLowerCase(Locale.ROOT).startsWith(key + "=")) {
                String value = trimmed.substring(key.length() + 1).trim();
                if (value.startsWith("\"") && value.endsWith("\"") && value.length() >= 2) {
                    return value.substring(1, value.length() - 1);
                }
                return value;
            }
        }
        return null;
    }

    private static int indexOf(byte[] data, byte[] needle, int from) {
        outer:
        for (int i = from; i <= data.length - needle.length; i++) {
            for (int j = 0; j < needle.length; j++) {
                if (data[i + j] != needle[j]) {
                    continue outer;
                }
            }
            return i;
        }
        return -1;
    }

    static final class PartImpl implements Part {
        private final String name;
        private final String filename;
        private final String contentType;
        private final byte[] data;
        private final Map<String, String> headers;

        PartImpl(
                String name,
                String filename,
                String contentType,
                byte[] data,
                Map<String, String> headers) {
            this.name = name;
            this.filename = filename;
            this.contentType = contentType;
            this.data = data;
            this.headers = headers;
        }

        @Override
        public InputStream getInputStream() {
            return new ByteArrayInputStream(data);
        }

        @Override
        public String getContentType() {
            return contentType;
        }

        @Override
        public String getName() {
            return name;
        }

        @Override
        public String getSubmittedFileName() {
            return filename;
        }

        @Override
        public long getSize() {
            return data.length;
        }

        @Override
        public void write(String fileName) throws IOException {
            Files.write(Path.of(fileName), data);
        }

        @Override
        public void delete() {}

        @Override
        public String getHeader(String name) {
            return headers.get(name);
        }

        @Override
        public Collection<String> getHeaders(String name) {
            String value = headers.get(name);
            return value == null ? List.of() : List.of(value);
        }

        @Override
        public Collection<String> getHeaderNames() {
            return headers.keySet();
        }

        byte[] data() {
            return data;
        }
    }
}
