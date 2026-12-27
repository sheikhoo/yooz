package local.yooz.runtime;

import jakarta.servlet.DispatcherType;
import jakarta.servlet.RequestDispatcher;
import jakarta.servlet.ServletException;
import jakarta.servlet.ServletRequest;
import jakarta.servlet.ServletResponse;
import java.io.IOException;

final class SimpleDispatchers {
    private SimpleDispatchers() {}

    record Forward(WarContainer container, String path) implements RequestDispatcher {
        @Override
        public void forward(ServletRequest request, ServletResponse response)
                throws ServletException, IOException {
            if (!(request instanceof ExchangeRequest exchangeRequest)
                    || !(response instanceof ExchangeResponse exchangeResponse)) {
                throw new ServletException("unsupported request type");
            }
            exchangeResponse.resetBuffer();
            exchangeRequest.setDispatcherType(DispatcherType.FORWARD);
            container.dispatchPath(exchangeRequest, exchangeResponse, path);
        }

        @Override
        public void include(ServletRequest request, ServletResponse response)
                throws ServletException, IOException {
            if (!(request instanceof ExchangeRequest exchangeRequest)
                    || !(response instanceof ExchangeResponse exchangeResponse)) {
                throw new ServletException("unsupported request type");
            }
            DispatcherType previous = exchangeRequest.getDispatcherType();
            exchangeRequest.setDispatcherType(DispatcherType.INCLUDE);
            container.dispatchPath(exchangeRequest, exchangeResponse, path);
            exchangeRequest.setDispatcherType(previous);
        }
    }
}
