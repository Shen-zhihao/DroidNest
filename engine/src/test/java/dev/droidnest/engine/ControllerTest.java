package dev.droidnest.engine;

import java.lang.reflect.InvocationTargetException;
import java.nio.file.Path;
import java.security.KeyStore;
import java.security.KeyStoreException;

// Exercise error paths in the translated class. Never create a connection,
// issue a login request, or provide any credentials.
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
        type.getMethod("ctlStop", long.class).invoke(null, missing);
        if (GuestBridge.calls() != 4) throw new AssertionError("incorrect native call count");
        System.out.println("controller: invalid config rejected, notConnected, null event and stop");
        try {
            KeyStore.getInstance("AndroidKeyStore");
            System.out.println("credential store: provider found, key operations untested");
        } catch (KeyStoreException unavailable) {
            System.out.println("credential store: AndroidKeyStore provider unavailable");
        }
    }
}
