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
            try {
                engine.invoke(OWNER, "ctlStart", "(Ljava/lang/String;)J", new Object[]{"{}"});
                throw new AssertionError("invalid configuration returned normally");
            } catch (IllegalArgumentException expected) {
                if (engine.calls() != 2) throw new AssertionError("guest exception counted");
            }
            long missing = (1L << 35) + 37;
            Object result = engine.invoke(OWNER, "ctlCall", "(JLjava/lang/String;)Ljava/lang/String;",
                    new Object[]{missing, "{}"});
            if (!"{\"err\":{\"kind\":\"notConnected\"}}".equals(result)) {
                throw new AssertionError("lost guest error result");
            }
            Object event = engine.invoke(OWNER, "ctlPollEvent", "(JI)Ljava/lang/String;",
                    new Object[]{missing, 0});
            if (event != null) throw new AssertionError("invalid handle produced an event");
            engine.invoke(OWNER, "ctlStop", "(J)V", new Object[]{missing});
            if (engine.calls() != 5) throw new AssertionError("missing controller invocation");
            System.out.println("native: init returned, log writes=" + engine.logWrites()
                    + ", protocolVersion=" + version + ", calls=" + engine.calls());
        }
    }
}
