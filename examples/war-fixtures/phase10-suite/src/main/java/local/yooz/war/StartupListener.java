package local.yooz.war;

import jakarta.servlet.ServletContextEvent;
import jakarta.servlet.ServletContextListener;

public final class StartupListener implements ServletContextListener {
    @Override
    public void contextInitialized(ServletContextEvent event) {
        event.getServletContext().setAttribute("started", "phase10-listener");
    }
}
