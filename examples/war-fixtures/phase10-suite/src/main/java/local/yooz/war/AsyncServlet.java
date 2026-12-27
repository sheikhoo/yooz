package local.yooz.war;

import jakarta.servlet.AsyncContext;
import jakarta.servlet.http.HttpServlet;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import java.io.IOException;

public final class AsyncServlet extends HttpServlet {
    @Override
    protected void doGet(HttpServletRequest request, HttpServletResponse response) {
        AsyncContext context = request.startAsync();
        context.start(
                () -> {
                    try {
                        response.setContentType("text/plain;charset=UTF-8");
                        response.getWriter().write("async-ok");
                    } catch (IOException ignored) {
                        // Test fixture reports failure through an empty body.
                    } finally {
                        context.complete();
                    }
                });
    }
}
