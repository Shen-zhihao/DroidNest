package dev.droidnest.engine;

import android.app.Activity;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.graphics.Color;
import androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry;
import androidx.test.runner.lifecycle.Stage;
import org.robolectric.shadow.api.Shadow;
import org.robolectric.shadows.ShadowPackageManager;

import java.nio.file.Path;
import java.util.Arrays;

import static org.junit.Assert.*;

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
        verifyPopup(pump);
        pump.tap(344, 40);
        pump.frame(450);
        pump.tap(300, 142);
        pump.frame(650);
        if (!hasInk(pump, 76, 200, 121, 230) || !hasInk(pump, 39, 310, 80, 340)) {
            throw new AssertionError("language change lost the new Activity or form state");
        }
        System.out.println("frames: login, validation, typing, menu, back and English recreation verified");
        verifyTargets(pump);
        verifyNavigation(pump);
        verifyStack(pump);
        System.out.println("frames: Activity targets, extras, Back, stack limit and shutdown verified");
    }

    private static Activity foreground() {
        var resumed = ActivityLifecycleMonitorRegistry.getInstance().getActivitiesInStage(Stage.RESUMED);
        assertEquals("expected one resumed Activity", 1, resumed.size());
        return resumed.iterator().next();
    }

    private static void verifyPopup(FramePump pump) {
        Activity owner = foreground();
        pump.tap(344, 40);
        pump.frame(450);
        assertTrue("language popup missing", hasInk(pump, 275, 125, 345, 160));
        pump.key("escape");
        pump.frame(450);
        assertSame(owner, foreground());
        assertFalse("popup did not close", hasInk(pump, 275, 125, 345, 160));
    }

    private static void verifyTargets(FramePump pump) throws Exception {
        Activity login = foreground();
        // Resolve the real session class without initializing or launching it.
        String session = "app.airhand.android.ui.session.SessionActivity";
        assertEquals(session, FramePump.resolveActivity(login.getApplication(),
                new Intent().setClassName(login, session)).getName());
        login.startActivity(new Intent(Intent.ACTION_MAIN).setPackage(login.getPackageName()));
        login.startActivity(new Intent().setClassName("other.app", login.getClass().getName()));
        login.startActivity(new Intent(login, login.getClass()).setPackage("other.app"));
        var framework = new Intent(login, Activity.class);
        login.startActivity(framework);
        login.startActivity(new Intent(login, Service.class));
        pump.frame(500);
        assertSame(login, foreground());

        var manager = login.getPackageManager();
        ShadowPackageManager packages = Shadow.extract(manager);
        // A synthetic registration by Robolectric is not an APK declaration.
        packages.addActivityIfNotPresent(framework.getComponent());
        try {
            assertNull(FramePump.resolveActivity(login.getApplication(), framework));
        } finally {
            packages.removeActivity(framework.getComponent());
        }
        var original = manager.getActivityInfo(login.getComponentName(), 0);
        var isolated = new ActivityInfo(original);
        isolated.processName = login.getPackageName() + ":other";
        try {
            packages.addOrUpdateActivity(isolated);
            assertNull(FramePump.resolveActivity(login.getApplication(), new Intent(login, login.getClass())));
        } finally {
            packages.addOrUpdateActivity(original);
        }
    }

    private static void verifyNavigation(FramePump pump) {
        // Only launch copies of the login screen.
        Activity login = foreground();
        login.startActivity(new Intent(login, login.getClass()).putExtra("probe", 42));
        pump.frame(1500);
        Activity child = foreground();
        assertNotSame(login, child);
        assertEquals(42, child.getIntent().getIntExtra("probe", 0));
        assertEquals(Stage.STOPPED, ActivityLifecycleMonitorRegistry.getInstance().getLifecycleStageOf(login));
        assertTrue("child login missing", pump.hasLoginControls());
        verifyPopup(pump);
        child.recreate();
        pump.frame(650);
        Activity replacement = foreground();
        assertTrue(child.isDestroyed());
        assertEquals(42, replacement.getIntent().getIntExtra("probe", 0));
        pump.key("escape");
        pump.frame(500);
        assertTrue(replacement.isDestroyed());
        assertSame(login, foreground());
        assertTrue("parent window missing", pump.hasLoginControls());
        assertTrue("form state lost on Back", hasInk(pump, 39, 310, 80, 340));
        assertFalse("placeholder reappeared on Back", hasInk(pump, 98, 315, 160, 343));
    }

    private static void verifyStack(FramePump pump) {
        Activity login = foreground();
        for (int i = 1; i <= 4; i++) {
            login.startActivity(new Intent(login, login.getClass()).putExtra("probe", i));
        }
        pump.frame(500);
        Activity top = foreground();
        assertEquals(3, top.getIntent().getIntExtra("probe", 0));
        top.startActivity(new Intent(top, top.getClass()));
        top.finish();
        pump.frame(500);
        assertTrue(top.isDestroyed());
        assertFalse(foreground().getIntent().hasExtra("probe"));
        login.finish();
        pump.frame(100);
        assertTrue("finished background window retained", login.isDestroyed());
        pump.close();
        var monitor = ActivityLifecycleMonitorRegistry.getInstance();
        assertTrue(monitor.getActivitiesInStage(Stage.RESUMED).isEmpty());
        assertTrue(monitor.getActivitiesInStage(Stage.STOPPED).isEmpty());
        assertThrows(IllegalStateException.class, () -> pump.frame(100));
        assertThrows(IllegalStateException.class, () -> pump.frame(0));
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
