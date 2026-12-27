package local.yooz.runtime;

import jakarta.servlet.ReadListener;
import jakarta.servlet.ServletInputStream;
import java.io.IOException;
import java.io.InputStream;

final class ExchangeInputStream extends ServletInputStream {
    private final InputStream input;
    private boolean finished;

    ExchangeInputStream(InputStream input) {
        this.input = input;
    }

    @Override
    public int read() throws IOException {
        int value = input.read();
        if (value < 0) {
            finished = true;
        }
        return value;
    }

    @Override
    public boolean isFinished() {
        return finished;
    }

    @Override
    public boolean isReady() {
        return true;
    }

    @Override
    public void setReadListener(ReadListener readListener) {
        throw Unsupported.feature("async servlet");
    }
}
