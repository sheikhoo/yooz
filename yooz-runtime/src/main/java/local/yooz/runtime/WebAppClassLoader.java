package local.yooz.runtime;

import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Child-first classloader for one exploded WAR. */
public final class WebAppClassLoader extends URLClassLoader {
    public WebAppClassLoader(Path explodedWar, ClassLoader parent) {
        super(urls(explodedWar), parent);
    }

    @Override
    protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
        synchronized (getClassLoadingLock(name)) {
            Class<?> loaded = findLoadedClass(name);
            if (loaded != null) {
                return loaded;
            }
            if (parentFirst(name)) {
                return super.loadClass(name, resolve);
            }
            try {
                Class<?> found = findClass(name);
                if (resolve) {
                    resolveClass(found);
                }
                return found;
            } catch (ClassNotFoundException ignored) {
                return super.loadClass(name, resolve);
            }
        }
    }

    private static boolean parentFirst(String name) {
        return name.startsWith("java.")
                || name.startsWith("javax.")
                || name.startsWith("jdk.")
                || name.startsWith("jakarta.")
                || name.startsWith("sun.")
                || name.startsWith("local.yooz.runtime.");
    }

    private static URL[] urls(Path explodedWar) {
        try {
            List<URL> urls = new ArrayList<>();
            Path classes = explodedWar.resolve("WEB-INF").resolve("classes");
            if (Files.isDirectory(classes)) {
                urls.add(classes.toUri().toURL());
            }
            Path lib = explodedWar.resolve("WEB-INF").resolve("lib");
            if (Files.isDirectory(lib)) {
                try (DirectoryStream<Path> stream = Files.newDirectoryStream(lib, "*.jar")) {
                    for (Path jar : stream) {
                        urls.add(jar.toUri().toURL());
                    }
                }
            }
            return urls.toArray(URL[]::new);
        } catch (IOException error) {
            throw new RuntimeFailure("failed to build web application classloader", error);
        }
    }
}
