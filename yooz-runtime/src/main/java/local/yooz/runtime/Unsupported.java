package local.yooz.runtime;

/** Helpers for features that this runtime still rejects clearly. */
public final class Unsupported {
    private Unsupported() {}

    public static UnsupportedOperationException feature(String name) {
        return new UnsupportedOperationException(name + " is not supported in this runtime");
    }
}
