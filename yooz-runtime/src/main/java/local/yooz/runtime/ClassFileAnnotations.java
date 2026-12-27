package local.yooz.runtime;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Reads type-level runtime annotations from a Java class file without loading it. */
final class ClassFileAnnotations {
    private ClassFileAnnotations() {}

    static ParsedClass parse(byte[] bytes) {
        ByteBuffer buffer = ByteBuffer.wrap(bytes);
        if (buffer.getInt() != 0xCAFEBABE) {
            throw new RuntimeFailure("class file is invalid");
        }
        buffer.getShort();
        buffer.getShort();
        Object[] pool = readPool(buffer);
        buffer.getShort();
        int thisClass = Short.toUnsignedInt(buffer.getShort());
        buffer.getShort();
        int interfaces = Short.toUnsignedInt(buffer.getShort());
        buffer.position(buffer.position() + interfaces * 2);
        skipMembers(buffer);
        skipMembers(buffer);
        Map<String, Map<String, Object>> annotations = new LinkedHashMap<>();
        int attributes = Short.toUnsignedInt(buffer.getShort());
        for (int i = 0; i < attributes; i++) {
            String name = utf8(pool, Short.toUnsignedInt(buffer.getShort()));
            int length = buffer.getInt();
            int end = buffer.position() + length;
            if ("RuntimeVisibleAnnotations".equals(name)) {
                int count = Short.toUnsignedInt(buffer.getShort());
                for (int a = 0; a < count; a++) {
                    readAnnotation(buffer, pool, annotations);
                }
            }
            buffer.position(end);
        }
        return new ParsedClass(className(pool, thisClass), annotations);
    }

    private static Object[] readPool(ByteBuffer buffer) {
        int count = Short.toUnsignedInt(buffer.getShort());
        Object[] pool = new Object[count];
        for (int i = 1; i < count; i++) {
            int tag = Byte.toUnsignedInt(buffer.get());
            switch (tag) {
                case 1 -> {
                    int length = Short.toUnsignedInt(buffer.getShort());
                    byte[] utf = new byte[length];
                    buffer.get(utf);
                    pool[i] = new String(utf, StandardCharsets.UTF_8);
                }
                case 3, 4 -> pool[i] = buffer.getInt();
                case 5, 6 -> {
                    pool[i] = buffer.getLong();
                    i++;
                }
                case 7, 8, 16, 19, 20 -> pool[i] = Short.toUnsignedInt(buffer.getShort());
                case 9, 10, 11, 12, 17, 18 -> {
                    buffer.getShort();
                    buffer.getShort();
                }
                case 15 -> {
                    buffer.get();
                    buffer.getShort();
                }
                default -> throw new RuntimeFailure("unsupported class-file constant " + tag);
            }
        }
        return pool;
    }

    private static void skipMembers(ByteBuffer buffer) {
        int count = Short.toUnsignedInt(buffer.getShort());
        for (int i = 0; i < count; i++) {
            buffer.getShort();
            buffer.getShort();
            buffer.getShort();
            int attributes = Short.toUnsignedInt(buffer.getShort());
            for (int a = 0; a < attributes; a++) {
                buffer.getShort();
                int length = buffer.getInt();
                buffer.position(buffer.position() + length);
            }
        }
    }

    private static void readAnnotation(
            ByteBuffer buffer, Object[] pool, Map<String, Map<String, Object>> annotations) {
        String type = descriptorToName(utf8(pool, Short.toUnsignedInt(buffer.getShort())));
        int pairs = Short.toUnsignedInt(buffer.getShort());
        Map<String, Object> values = new LinkedHashMap<>();
        for (int i = 0; i < pairs; i++) {
            String name = utf8(pool, Short.toUnsignedInt(buffer.getShort()));
            values.put(name, readValue(buffer, pool));
        }
        annotations.put(type, values);
    }

    private static Object readValue(ByteBuffer buffer, Object[] pool) {
        char tag = (char) Byte.toUnsignedInt(buffer.get());
        return switch (tag) {
            case 'B', 'C', 'I', 'S', 'Z', 'D', 'F', 'J' -> readConst(buffer, pool);
            case 's' -> utf8(pool, Short.toUnsignedInt(buffer.getShort()));
            case 'e' -> {
                buffer.getShort();
                yield utf8(pool, Short.toUnsignedInt(buffer.getShort()));
            }
            case 'c' -> utf8(pool, Short.toUnsignedInt(buffer.getShort()));
            case '@' -> {
                Map<String, Map<String, Object>> nested = new LinkedHashMap<>();
                readAnnotation(buffer, pool, nested);
                yield nested.values().iterator().next();
            }
            case '[' -> {
                int count = Short.toUnsignedInt(buffer.getShort());
                List<Object> values = new ArrayList<>(count);
                for (int i = 0; i < count; i++) {
                    values.add(readValue(buffer, pool));
                }
                yield values;
            }
            default -> throw new RuntimeFailure("unsupported annotation value " + tag);
        };
    }

    private static Object readConst(ByteBuffer buffer, Object[] pool) {
        return pool[Short.toUnsignedInt(buffer.getShort())];
    }

    private static String className(Object[] pool, int classIndex) {
        Object entry = pool[classIndex];
        if (!(entry instanceof Integer utfIndex)) {
            throw new RuntimeFailure("class file is missing this_class");
        }
        return utf8(pool, utfIndex).replace('/', '.');
    }

    private static String utf8(Object[] pool, int index) {
        Object value = pool[index];
        if (!(value instanceof String text)) {
            throw new RuntimeFailure("class file constant is not UTF-8");
        }
        return text;
    }

    private static String descriptorToName(String descriptor) {
        if (descriptor.startsWith("L") && descriptor.endsWith(";")) {
            return descriptor.substring(1, descriptor.length() - 1).replace('/', '.');
        }
        return descriptor.replace('/', '.');
    }

    record ParsedClass(String className, Map<String, Map<String, Object>> annotations) {}
}
