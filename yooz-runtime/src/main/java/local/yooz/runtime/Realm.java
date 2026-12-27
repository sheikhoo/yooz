package local.yooz.runtime;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;

/** Limited Phase 10 BASIC realm loaded from WEB-INF/yooz-realm.properties. */
final class Realm {
    private final Map<String, User> users;

    private Realm(Map<String, User> users) {
        this.users = users;
    }

    static Realm load(Path explodedWar) {
        Path file = explodedWar.resolve("WEB-INF").resolve("yooz-realm.properties");
        Map<String, User> users = new LinkedHashMap<>();
        if (!Files.isRegularFile(file)) {
            return new Realm(users);
        }
        try {
            for (String line : Files.readAllLines(file, StandardCharsets.UTF_8)) {
                String trimmed = line.trim();
                if (trimmed.isEmpty() || trimmed.startsWith("#")) {
                    continue;
                }
                int split = trimmed.indexOf('=');
                if (split <= 0) {
                    throw new RuntimeFailure("invalid realm entry");
                }
                String name = trimmed.substring(0, split).trim();
                String rest = trimmed.substring(split + 1);
                int comma = rest.indexOf(',');
                String password = comma < 0 ? rest : rest.substring(0, comma);
                Set<String> roles = new LinkedHashSet<>();
                if (comma >= 0) {
                    for (String role : rest.substring(comma + 1).split(",")) {
                        if (!role.isBlank()) {
                            roles.add(role.trim());
                        }
                    }
                }
                users.put(name, new User(name, password.getBytes(StandardCharsets.UTF_8), roles));
            }
        } catch (IOException error) {
            throw new RuntimeFailure("failed to read realm file", error);
        }
        return new Realm(users);
    }

    User authenticate(String username, String password) {
        User user = users.get(username);
        if (user == null || password == null) {
            return null;
        }
        byte[] presented = password.getBytes(StandardCharsets.UTF_8);
        if (presented.length != user.password.length) {
            MessageDigest.isEqual(user.password, user.password);
            return null;
        }
        return MessageDigest.isEqual(user.password, presented) ? user : null;
    }

    record User(String name, byte[] password, Set<String> roles) {
        boolean inRole(String role) {
            return roles.contains("*") || roles.contains(role);
        }

        @Override
        public String toString() {
            return "User[" + name + "]";
        }

        @Override
        public boolean equals(Object other) {
            return other instanceof User user && name.equals(user.name);
        }

        @Override
        public int hashCode() {
            return name.hashCode();
        }

        void wipe() {
            Arrays.fill(password, (byte) 0);
        }
    }
}
