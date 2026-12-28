package dev.droidnest.engine;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.zip.ZipFile;

// The parent verifies the exact APK digest before launching this probe.
// No account, token, device code or control command is supplied.
public final class RelayControllerTest {
    private static final String OWNER = "app/airhand/android/core/Native";

    public static void main(String[] args) throws Exception {
        Path apk = Path.of(args[0]);
        boolean live = "live".equals(args[1]);
        String server = "127.0.0.1:" + args[1];
        String pin = "";
        if (live) {
            try (var zip = new ZipFile(apk.toFile())) {
                byte[] dex = zip.getInputStream(zip.getEntry("classes.dex")).readAllBytes();
                var strings = ByteBuffer.wrap(dex).order(ByteOrder.LITTLE_ENDIAN);
                // These adjacent const-string instructions in this exact release
                // supply the controller's default endpoint and certificate pin.
                server = literal(strings, 10892);
                pin = literal(strings, 10455);
                if (!server.matches("[A-Za-z0-9.-]+:4433") || !pin.matches("[a-fA-F0-9]{64}")) {
                    throw new AssertionError("unexpected controller constants");
                }
            }
        }
        try (var engine = new NativeEngine(apk)) {
            engine.load("airhand_android");
            engine.invoke(OWNER, "init", "(Ljava/lang/String;)V", new Object[]{"warn"});
            String config = "{\"name\":\"DroidNest-test\",\"server\":\"" + server
                    + "\",\"fingerprint\":\"" + pin + "\"}";
            long handle = (long) engine.invoke(OWNER, "ctlStart", "(Ljava/lang/String;)J", new Object[]{config});
            if (handle == 0) throw new AssertionError("no controller");
            var io = engine.guestPoll();
            boolean authRequired = false;
            try {
                for (int i = 0; i < 48; i++) {
                    String event = (String) engine.invoke(OWNER, "ctlPollEvent", "(JI)Ljava/lang/String;",
                            new Object[]{handle, 250});
                    if (!live && io.relayReceived > 0) break;
                    if (event == null || !event.contains("\"type\":\"server\"")) continue;
                    if (event.contains("\"state\":\"disconnected\"")) {
                        authRequired = event.contains("\"kind\":\"unauthorized\"");
                        break;
                    }
                    if (event.contains("\"state\":\"connected\"")) {
                        throw new AssertionError("unexpected unauthenticated admission");
                    }
                }
            } finally {
                engine.invoke(OWNER, "ctlStop", "(J)V", new Object[]{handle});
            }
            System.out.println("relay: sent=" + io.relaySent + " received=" + io.relayReceived
                    + " authenticationRequired=" + authRequired);
            if (io.relaySent == 0 || io.relayReceived == 0 || (live && !authRequired)) {
                throw new AssertionError("missing relay evidence");
            }
        }
    }

    static String literal(ByteBuffer dex, int index) {
        int offset = dex.getInt(dex.getInt(60) + 4 * index);
        return new String(dex.array(), offset + 1, dex.get(offset), StandardCharsets.US_ASCII);
    }
}
