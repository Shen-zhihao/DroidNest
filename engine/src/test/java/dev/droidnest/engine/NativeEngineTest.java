package dev.droidnest.engine;

import java.nio.file.Path;

public final class NativeEngineTest {
    static final String OWNER = "app/airhand/android/core/Native";

    public static void main(String[] args) throws Exception {
        try (NativeEngine engine = new NativeEngine(Path.of(args[0]))) {
            try {
                engine.load("../missing");
                throw new AssertionError("invalid name accepted");
            } catch (UnsatisfiedLinkError expected) {
                if (engine.calls() != 0) throw new AssertionError("unexpected call");
            }
            engine.load("airhand_android");
            int before = engine.logWrites();
            engine.invoke(OWNER, "init", "(Ljava/lang/String;)V", new Object[]{"info,quinn=warn"});
            if (engine.calls() != 1 || engine.logWrites() <= before) {
                throw new AssertionError("init did not log and return");
            }
            Object version = engine.invoke(OWNER, "protocolVersion", "()I", new Object[0]);
            if (!Integer.valueOf(10).equals(version) || engine.calls() != 2) {
                throw new AssertionError("unexpected protocol version");
            }
            try {
                engine.invoke(OWNER, "missing", "()I", new Object[0]);
                throw new AssertionError("missing export accepted");
            } catch (UnsatisfiedLinkError expected) {
                if (engine.calls() != 2) throw new AssertionError("missing export counted");
            }
            System.out.println("native: init returned, log writes=" + engine.logWrites()
                    + ", protocolVersion=" + version + ", calls=" + engine.calls());
        }
    }
}
