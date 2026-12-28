package dev.droidnest.engine;

import java.lang.reflect.InvocationTargetException;
import java.nio.file.Path;
import org.json.JSONObject;

// Exercise the original APK offline. Identity material stays in this worker.
public final class ControllerTest extends AndroidSession {
    public static void main(String[] args) {
        try {
            start(Path.of(args[0]), "app.airhand.android.AirhandApp",
                    "app.airhand.android.ui.MainActivity", ControllerTest.class);
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    @Override
    protected void onActivity(FramePump pump) throws Exception {
        var type = Class.forName("app.airhand.android.core.Native");
        int before = GuestBridge.calls();
        String identity = verifyIdentity(type);
        try {
            type.getMethod("ctlStart", String.class).invoke(null, "{}");
            throw new AssertionError("invalid control configuration accepted");
        } catch (InvocationTargetException failure) {
            if (!(failure.getCause() instanceof IllegalArgumentException)) throw failure;
        }
        long missing = (1L << 35) + 37;
        var result = type.getMethod("ctlCall", long.class, String.class).invoke(null, missing, "{}");
        if (!"{\"err\":{\"kind\":\"notConnected\"}}".equals(result)) {
            throw new AssertionError("missing controller response");
        }
        var event = type.getMethod("ctlPollEvent", long.class, int.class).invoke(null, missing, 0);
        if (event != null) throw new AssertionError("unexpected event");
        var poll = type.getMethod("ctlPollSession", long.class, int.class, int.class);
        if (poll.getReturnType() != byte[].class || poll.invoke(null, missing, 7, 0) != null) {
            throw new AssertionError("unexpected session data");
        }
        type.getMethod("ctlAck", long.class, int.class, int.class).invoke(null, missing, 7, -1);
        type.getMethod("ctlStop", long.class).invoke(null, missing);
        if (GuestBridge.calls() - before != 8) throw new AssertionError("incorrect native call count");
        long first = verifyOfflineLoop(type, identity);
        long second = verifyOfflineLoop(type, identity);
        if (first == second) throw new AssertionError("controller handle reused");
        System.out.println("controller: identity, start, connecting, disconnected, poll, ack and stop");
    }

    private static String verifyIdentity(Class<?> type) throws Exception {
        var prepare = type.getMethod("ctlPrepareIdentity", String.class);
        var generated = new JSONObject((String) prepare.invoke(null, (Object) null)).getJSONObject("ok");
        String identity = generated.getString("identity");
        String publicKey = generated.getString("publicKey");
        var existing = new JSONObject((String) prepare.invoke(null, identity)).getJSONObject("ok");
        if (!identity.matches("[0-9a-f]{64}") || !publicKey.matches("[0-9a-f]{64}")
                || !existing.has("identity") || !existing.isNull("identity")
                || !publicKey.equals(existing.getString("publicKey"))) {
            throw new AssertionError("identity round trip failed");
        }
        var rejected = new JSONObject((String) prepare.invoke(null, "invalid"));
        if (!"invalidIdentity".equals(rejected.getJSONObject("err").getString("kind"))) {
            throw new AssertionError("invalid identity accepted");
        }
        return identity;
    }

    private static long verifyOfflineLoop(Class<?> type, String identity) throws Exception {
        String config = new JSONObject().put("server", "127.0.0.1:21897")
                .put("identity", identity).toString();
        long handle = (long) type.getMethod("ctlStart", String.class).invoke(null, config);
        if (handle == 0) throw new AssertionError("no controller handle");
        var events = type.getMethod("ctlPollEvent", long.class, int.class);
        var call = type.getMethod("ctlCall", long.class, String.class);
        String stopped = "{\"err\":{\"kind\":\"notConnected\"}}";
        try {
            if (stopped.equals(call.invoke(null, handle, "{}"))) {
                throw new AssertionError("controller handle inactive before stop");
            }
            boolean connecting = false;
            boolean disconnected = false;
            for (int i = 0; i < 8 && !disconnected; i++) {
                var message = (String) events.invoke(null, handle, 250);
                if (message == null) continue;
                var event = new JSONObject(message);
                if (!"server".equals(event.optString("type"))) throw new AssertionError("unexpected event");
                switch (event.getJSONObject("state").getString("state")) {
                    case "connecting" -> connecting = true;
                    case "disconnected" -> disconnected = true;
                    default -> throw new AssertionError("unexpected relay state");
                }
            }
            if (!connecting || !disconnected) throw new AssertionError("missing offline transition");
            if (type.getMethod("ctlPollSession", long.class, int.class, int.class)
                    .invoke(null, handle, 42, 0) != null) throw new AssertionError("unexpected media");
            type.getMethod("ctlAck", long.class, int.class, int.class).invoke(null, handle, 42, 1);
        } finally {
            type.getMethod("ctlStop", long.class).invoke(null, handle);
        }
        if (events.invoke(null, handle, 0) != null || !stopped.equals(call.invoke(null, handle, "{}"))) {
            throw new AssertionError("controller still active after stop");
        }
        return handle;
    }
}
