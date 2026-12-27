package local.yooz.runtime;

/** Safe startup or request failure inside the WAR runtime. */
public final class RuntimeFailure extends RuntimeException {
    public RuntimeFailure(String message) {
        super(message);
    }

    public RuntimeFailure(String message, Throwable cause) {
        super(message, cause);
    }
}
