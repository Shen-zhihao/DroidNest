package dev.droidnest.engine;

import java.nio.file.Path;

public final class AndroidSessionTest {
    public static void main(String[] args) throws Exception {
        try {
            String status = AndroidSession.start(Path.of(args[0]), "app.airhand.android.AirhandApp",
                    "app.airhand.android.ui.MainActivity");
            String expected = "app.airhand.android.AirhandApp providers=2 guestCalls=1 logWrites=1"
                    + " label=来控鸭·测试服 activity=app.airhand.android.ui.MainActivity";
            if (!expected.equals(status)) throw new AssertionError("unexpected startup: " + status);
            System.out.println(status);
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }
}
