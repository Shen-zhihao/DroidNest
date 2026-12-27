package dev.droidnest.engine;

import java.io.IOException;
import java.nio.file.Path;

// One process and one class loader per APK. Never pass the guest's library
// name or an APK path to a host native loader.
public final class GuestBridge {
    private static NativeEngine engine;
    private static boolean loggedInitialization;

    private GuestBridge() {}

    static synchronized void open(Path apk) {
        if (engine != null) throw new IllegalStateException("duplicate session");
        loggedInitialization = false;
        engine = new NativeEngine(apk);
    }

    static synchronized void close() throws IOException {
        if (engine != null) {
            engine.close();
            engine = null;
        }
    }

    public static void load(String path) {
        throw new UnsatisfiedLinkError("guest file loading is unsupported");
    }

    public static synchronized void loadLibrary(String name) throws IOException {
        if (engine == null) throw new IllegalStateException("closed guest");
        engine.load(name);
    }

    public static synchronized Object invoke(String owner, String name, String descriptor, Object[] args) {
        if (engine == null) throw new IllegalStateException("closed guest");
        int before = engine.logWrites();
        Object result = engine.invoke(owner, name, descriptor, args);
        if (engine.logWrites() > before && name.equals("init") && descriptor.equals("(Ljava/lang/String;)V")
                && owner.equals("app/airhand/android/core/Native")) {
            loggedInitialization = StackWalker.getInstance().walk(frames -> frames.anyMatch(frame ->
                    frame.getClassName().equals(System.getProperty("droidnest.application")) &&
                    frame.getMethodName().equals("onCreate")));
        }
        return result;
    }

    public static UnsatisfiedLinkError unsupported(String owner, String name) {
        return new UnsatisfiedLinkError(owner + "." + name);
    }

    static boolean loggedInitialization() { return loggedInitialization; }
    static int calls() { return engine.calls(); }
    static int logWrites() { return engine.logWrites(); }
}
