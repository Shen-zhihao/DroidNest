package dev.droidnest.engine;

import java.io.IOException;
import java.nio.file.Path;

// One process and one class loader per APK. Never pass the guest's library
// name or an APK path to a host native loader.
public final class GuestBridge {
    private static NativeEngine engine;

    private GuestBridge() {}

    static void open(Path apk) {
        if (engine != null) throw new IllegalStateException("duplicate session");
        engine = new NativeEngine(apk);
    }

    static void close() throws IOException {
        if (engine != null) {
            engine.close();
            engine = null;
        }
    }

    public static void load(String path) {
        throw new UnsatisfiedLinkError("guest file loading is unsupported");
    }

    public static void loadLibrary(String name) throws IOException {
        engine.load(name);
    }

    public static int integer(String owner, String name) {
        return (int) engine.invoke(owner, name, "()I", new Object[0]);
    }

    public static void stringToVoid(String owner, String name, String arg) {
        engine.invoke(owner, name, "(Ljava/lang/String;)V", new Object[]{arg});
    }

    public static UnsatisfiedLinkError unsupported(String owner, String name) {
        return new UnsatisfiedLinkError(owner + "." + name);
    }

    static int calls() { return engine.calls(); }
    static int logWrites() { return engine.logWrites(); }
}
