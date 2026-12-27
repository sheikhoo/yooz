package local.yooz.runtime;

import com.sun.net.httpserver.HttpExchange;
import jakarta.servlet.ServletOutputStream;
import jakarta.servlet.WriteListener;
import jakarta.servlet.http.Cookie;
import jakarta.servlet.http.HttpServletResponse;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.OutputStreamWriter;
import java.io.PrintWriter;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Locale;

/** HttpServletResponse adapter over a JDK HTTP exchange. */
public final class ExchangeResponse implements HttpServletResponse {
    private final HttpExchange exchange;
    private final ByteArrayOutputStream buffer = new ByteArrayOutputStream();
    private final List<Cookie> cookies = new ArrayList<>();
    private int status = 200;
    private String errorMessage;
    private Charset charset = StandardCharsets.UTF_8;
    private String contentType;
    private ServletOutputStream outputStream;
    private PrintWriter writer;
    private boolean finished;
    private boolean errorSent;

    public ExchangeResponse(HttpExchange exchange) {
        this.exchange = exchange;
    }

    boolean errorSent() {
        return errorSent;
    }

    String errorMessage() {
        return errorMessage;
    }

    @Override
    public void addCookie(Cookie cookie) {
        cookies.add(cookie);
        addHeader("Set-Cookie", cookieHeader(cookie));
    }

    void addSessionCookie(String id, int maxAge) {
        Cookie cookie = new Cookie(SessionManager.COOKIE, id);
        cookie.setPath("/");
        cookie.setHttpOnly(true);
        cookie.setMaxAge(maxAge);
        addCookie(cookie);
    }

    @Override
    public boolean containsHeader(String name) {
        return exchange.getResponseHeaders().containsKey(name);
    }

    @Override
    public String encodeURL(String url) {
        return url;
    }

    @Override
    public String encodeRedirectURL(String url) {
        return url;
    }

    @Override
    public void sendError(int sc, String msg) throws IOException {
        setStatus(sc);
        errorMessage = msg;
        errorSent = true;
        setContentType("text/plain;charset=UTF-8");
        getWriter().write(msg == null ? "" : msg);
    }

    @Override
    public void sendError(int sc) throws IOException {
        sendError(sc, "");
    }

    @Override
    public void sendRedirect(String location) throws IOException {
        sendRedirect(location, 302, true);
    }

    @Override
    public void sendRedirect(String location, int sc, boolean clearBuffer) throws IOException {
        if (clearBuffer) {
            buffer.reset();
        }
        setStatus(sc);
        setHeader("Location", location);
        finish();
    }

    @Override
    public void setDateHeader(String name, long date) {
        setHeader(name, Long.toString(date));
    }

    @Override
    public void addDateHeader(String name, long date) {
        addHeader(name, Long.toString(date));
    }

    @Override
    public void setHeader(String name, String value) {
        exchange.getResponseHeaders().set(name, value);
    }

    @Override
    public void addHeader(String name, String value) {
        exchange.getResponseHeaders().add(name, value);
    }

    @Override
    public void setIntHeader(String name, int value) {
        setHeader(name, Integer.toString(value));
    }

    @Override
    public void addIntHeader(String name, int value) {
        addHeader(name, Integer.toString(value));
    }

    @Override
    public void setStatus(int sc) {
        status = sc;
    }

    @Override
    public int getStatus() {
        return status;
    }

    @Override
    public String getHeader(String name) {
        return exchange.getResponseHeaders().getFirst(name);
    }

    @Override
    public Collection<String> getHeaders(String name) {
        Collection<String> values = exchange.getResponseHeaders().get(name);
        return values == null ? java.util.List.of() : values;
    }

    @Override
    public Collection<String> getHeaderNames() {
        return exchange.getResponseHeaders().keySet();
    }

    @Override
    public String getCharacterEncoding() {
        return charset.name();
    }

    @Override
    public String getContentType() {
        return contentType;
    }

    @Override
    public ServletOutputStream getOutputStream() {
        if (writer != null) {
            throw new IllegalStateException("getWriter() already called");
        }
        if (outputStream == null) {
            outputStream = new ExchangeOutputStream(buffer);
        }
        return outputStream;
    }

    @Override
    public PrintWriter getWriter() {
        if (outputStream != null) {
            throw new IllegalStateException("getOutputStream() already called");
        }
        if (writer == null) {
            writer = new PrintWriter(new OutputStreamWriter(buffer, charset));
        }
        return writer;
    }

    @Override
    public void setCharacterEncoding(String charset) {
        if (charset != null) {
            this.charset = Charset.forName(charset);
        }
    }

    @Override
    public void setContentLength(int len) {
        setContentLengthLong(len);
    }

    @Override
    public void setContentLengthLong(long len) {
        setHeader("Content-Length", Long.toString(len));
    }

    @Override
    public void setContentType(String type) {
        contentType = type;
        if (type != null) {
            setHeader("Content-Type", type);
        }
    }

    @Override
    public void setBufferSize(int size) {}

    @Override
    public int getBufferSize() {
        return buffer.size();
    }

    @Override
    public void flushBuffer() {
        if (writer != null) {
            writer.flush();
        }
    }

    @Override
    public void resetBuffer() {
        buffer.reset();
        errorSent = false;
        writer = null;
        outputStream = null;
    }

    @Override
    public boolean isCommitted() {
        return finished;
    }

    @Override
    public void reset() {
        if (finished) {
            throw new IllegalStateException("response already committed");
        }
        exchange.getResponseHeaders().clear();
        buffer.reset();
        status = 200;
        errorSent = false;
        cookies.clear();
        writer = null;
        outputStream = null;
    }

    @Override
    public void setLocale(Locale loc) {}

    @Override
    public Locale getLocale() {
        return Locale.getDefault();
    }

    @Override
    public void setTrailerFields(java.util.function.Supplier<java.util.Map<String, String>> supplier) {}

    @Override
    public java.util.function.Supplier<java.util.Map<String, String>> getTrailerFields() {
        return java.util.Map::of;
    }

    synchronized void finish() throws IOException {
        if (finished) {
            return;
        }
        if (writer != null) {
            writer.flush();
        }
        byte[] body = buffer.toByteArray();
        exchange.sendResponseHeaders(status, body.length);
        exchange.getResponseBody().write(body);
        finished = true;
        exchange.close();
    }

    private static String cookieHeader(Cookie cookie) {
        StringBuilder header = new StringBuilder();
        header.append(cookie.getName()).append('=').append(cookie.getValue() == null ? "" : cookie.getValue());
        if (cookie.getPath() != null) {
            header.append("; Path=").append(cookie.getPath());
        }
        if (cookie.getMaxAge() >= 0) {
            header.append("; Max-Age=").append(cookie.getMaxAge());
        }
        if (cookie.isHttpOnly()) {
            header.append("; HttpOnly");
        }
        if (cookie.getSecure()) {
            header.append("; Secure");
        }
        return header.toString();
    }

    private static final class ExchangeOutputStream extends ServletOutputStream {
        private final ByteArrayOutputStream output;

        private ExchangeOutputStream(ByteArrayOutputStream output) {
            this.output = output;
        }

        @Override
        public void write(int b) {
            output.write(b);
        }

        @Override
        public boolean isReady() {
            return true;
        }

        @Override
        public void setWriteListener(WriteListener writeListener) {
            throw Unsupported.feature("non-blocking I/O");
        }
    }
}
