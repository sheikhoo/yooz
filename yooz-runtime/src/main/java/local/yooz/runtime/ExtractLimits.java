package local.yooz.runtime;

/** Bounded WAR extraction limits. Values are enforced from streamed bytes. */
public record ExtractLimits(
        long maxCompressedBytes,
        long maxUncompressedBytes,
        long maxEntryBytes,
        int maxEntries) {
    public static final ExtractLimits DEFAULTS =
            new ExtractLimits(64L * 1024 * 1024, 256L * 1024 * 1024, 64L * 1024 * 1024, 10_000);

    public ExtractLimits {
        if (maxCompressedBytes < 1
                || maxUncompressedBytes < 1
                || maxEntryBytes < 1
                || maxEntries < 1) {
            throw new RuntimeFailure("extraction limits must be positive");
        }
        if (maxEntryBytes > maxUncompressedBytes) {
            throw new RuntimeFailure("max entry size cannot exceed the total uncompressed limit");
        }
    }
}
