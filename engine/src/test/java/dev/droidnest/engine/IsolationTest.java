package dev.droidnest.engine;

import java.io.IOException;
import java.net.ServerSocket;
import java.nio.file.Files;
import java.nio.file.Path;

public final class IsolationTest {
    interface Action {
        void run() throws IOException;
    }

    private static void denied(Action action) throws IOException {
        try {
            action.run();
        } catch (IOException expected) {
            if (expected.getMessage().contains("permitted") || expected.getMessage().contains("denied")) {
                return;
            }
            throw expected;
        }
        throw new AssertionError("operation unexpectedly permitted");
    }

    public static void main(String[] args) throws Exception {
        if (args[0].equals("wait")) {
            Thread.sleep(30_000);
            return;
        }
        Path secret = Path.of(args[0]);
        Files.writeString(Path.of("output"), "permitted");
        denied(() -> Files.readString(secret));
        denied(() -> Files.writeString(secret, "overwritten"));
        denied(() -> new ProcessBuilder("/usr/bin/true").start());
        denied(() -> new ServerSocket(0).close());
        System.out.println("isolated");
    }
}
