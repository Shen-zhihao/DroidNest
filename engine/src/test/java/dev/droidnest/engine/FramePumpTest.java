package dev.droidnest.engine;

import android.app.Activity;
import org.robolectric.android.controller.ActivityController;

import android.graphics.Color;
import java.nio.file.Path;
import java.util.Arrays;

public final class FramePumpTest extends AndroidSession {
    public static void main(String[] args) {
        try {
            start(Path.of(args[0]), "app.airhand.android.AirhandApp",
                    "app.airhand.android.ui.MainActivity", FramePumpTest.class);
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    @Override
    protected void onActivity(FramePump pump) throws Exception {
        byte[] initial = pump.frame(3000);
        if (Color.blue(pump.pixel(90, 535)) - Color.red(pump.pixel(90, 535)) < 120) {
            throw new AssertionError("login control missing");
        }
        if (initial.length < 5000) throw new AssertionError("empty or splash frame");
        pump.tap(200, 535);
        byte[] after = pump.frame(500);
        int border = pump.pixel(24, 330);
        if (Color.red(border) <= Color.blue(border) + 100) {
            throw new AssertionError("validation state missing");
        }
        if (Arrays.equals(initial, after)) throw new AssertionError("no visible interaction");
        pump.tap(120, 335);
        pump.frame(120);
        pump.key("1");
        pump.key("3");
        pump.key("6");
        byte[] entered = pump.frame(250);
        if (!hasInk(pump, 39, 315, 80, 343) || hasInk(pump, 98, 315, 160, 343)) {
            throw new AssertionError("phone field did not replace the placeholder");
        }
        if (Arrays.equals(after, entered)) throw new AssertionError("no keyboard input");
        pump.tap(344, 40);
        pump.frame(450);
        if (!hasInk(pump, 275, 125, 345, 160)) throw new AssertionError("language popup missing");
        pump.key("escape");
        pump.frame(450);
        if (hasInk(pump, 275, 125, 345, 160)) throw new AssertionError("popup did not close");
        pump.tap(344, 40);
        pump.frame(450);
        pump.tap(300, 142);
        pump.frame(650);
        if (!hasInk(pump, 76, 200, 121, 230) || !hasInk(pump, 39, 310, 80, 340)) {
            throw new AssertionError("language change lost the new Activity or form state");
        }
        System.out.println("frames: login, validation, typing, menu, back and English recreation verified");
    }

    private static boolean hasInk(FramePump pump, int x, int y, int xmax, int ymax) {
        for (int row = y; row < ymax; row++) {
            for (int column = x; column < xmax; column++) {
                if (Color.red(pump.pixel(column, row)) < 130) return true;
            }
        }
        return false;
    }
}
