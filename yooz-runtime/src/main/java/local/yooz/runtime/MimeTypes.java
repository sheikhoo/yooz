package local.yooz.runtime;

final class MimeTypes {
    private MimeTypes() {}

    static String of(String file) {
        if (file == null) {
            return "application/octet-stream";
        }
        String lower = file.toLowerCase();
        if (lower.endsWith(".html") || lower.endsWith(".htm")) {
            return "text/html;charset=UTF-8";
        }
        if (lower.endsWith(".txt")) {
            return "text/plain;charset=UTF-8";
        }
        if (lower.endsWith(".css")) {
            return "text/css;charset=UTF-8";
        }
        if (lower.endsWith(".js")) {
            return "text/javascript;charset=UTF-8";
        }
        if (lower.endsWith(".json")) {
            return "application/json";
        }
        return "application/octet-stream";
    }
}
