package dev.droidnest.engine;

import android.app.Activity;
import android.app.Application;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewRootImpl;
import android.view.ViewTreeObserver;
import android.view.WindowManagerGlobal;
import org.robolectric.Robolectric;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.shadow.api.Shadow;
import org.robolectric.shadows.ShadowLooper;
import org.robolectric.util.ReflectionHelpers;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.net.JarURLConnection;
import java.net.URISyntaxException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.List;
import java.util.Objects;
import java.util.concurrent.TimeUnit;

final class FramePump {
    private static final int MAX_ACTIVITIES = 4;
    private final ArrayDeque<ActivityController<?>> stack = new ArrayDeque<>();
    private final Bitmap bitmap;
    private final Canvas canvas;

    FramePump(ActivityController<?> controller) {
        stack.push(controller);
        View root = controller.get().getWindow().getDecorView();
        int width = root.getWidth();
        int height = root.getHeight();
        if (width <= 0 || height <= 0 || width > 1600 || height > 2400) {
            throw new IllegalStateException("invalid frame dimensions");
        }
        bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        canvas = new Canvas(bitmap);
    }

    void close() {
        while (!stack.isEmpty()) {
            var controller = stack.pop();
            if (!controller.get().isDestroyed()) controller.close();
        }
    }

    private ActivityController<?> top() {
        if (stack.isEmpty()) throw new IllegalStateException("no active window");
        return stack.getFirst();
    }

    private static boolean closeIfFinished(ActivityController<?> controller) {
        if (controller.get().isDestroyed()) return true;
        if (!controller.get().isFinishing()) return false;
        controller.close();
        return true;
    }

    // Robolectric registers missing activities when building a controller.
    // Check the APK's declaration before loading or building anything.
    static Class<? extends Activity> resolveActivity(Application app, Intent intent) {
        var component = intent.getComponent();
        String pkg = app.getPackageName();
        if (component == null || !pkg.equals(component.getPackageName())
                || (intent.getPackage() != null && !pkg.equals(intent.getPackage()))
                || intent.getSelector() != null) return null;
        try {
            var info = app.getPackageManager().getActivityInfo(component, 0);
            String process = Objects.requireNonNullElse(app.getApplicationInfo().processName, pkg);
            if (!info.isEnabled() || !pkg.equals(info.packageName) || !component.getClassName().equals(info.name)
                    || (info.processName != null && !process.equals(info.processName))) return null;
            var loader = app.getClassLoader();
            var resource = loader.getResource(info.name.replace('.', '/') + ".class");
            if (resource == null || !(resource.openConnection() instanceof JarURLConnection jar)
                    || !Files.isSameFile(Path.of(jar.getJarFileURL().toURI()), Path.of("application.jar"))) {
                return null;
            }
            var type = Class.forName(info.name, false, loader);
            return Activity.class.isAssignableFrom(type) ? type.asSubclass(Activity.class) : null;
        } catch (PackageManager.NameNotFoundException ignored) {
            return null;
        } catch (ClassNotFoundException | IOException | URISyntaxException failure) {
            throw new IllegalStateException("declared Activity unavailable", failure);
        }
    }

    private void startActivities(WindowActivity shadow, Application app) {
        // The shadow records starts newest first. Snapshot before lifecycle callbacks
        // so launches made by a new Activity wait until the next frame boundary.
        var starts = new ArrayDeque<Intent>();
        for (Intent intent; (intent = shadow.getNextStartedActivity()) != null; ) {
            shadow.getNextStartedActivityForResult(); // Discard the parallel record.
            starts.push(new Intent(intent));
        }
        var active = top();
        for (Intent intent : starts) {
            var type = resolveActivity(app, intent);
            if (type == null) continue;
            // A start followed by finish replaces the caller, even at the limit.
            stack.removeIf(FramePump::closeIfFinished);
            if (stack.size() >= MAX_ACTIVITIES) break;
            if (stack.peek() == active) active.topActivityResumed(false).pause().stop();
            active = Robolectric.buildActivity(type, intent);
            stack.push(active);
            active.setup();
        }
    }

    private void updateWindows() {
        Activity current = top().get();
        WindowActivity shadow = Shadow.extract(current);
        if (shadow.peekNextStartedActivity() != null) startActivities(shadow, current.getApplication());
        if (top().get() == current && shadow.recreateRequested()
                && !current.isFinishing() && !current.isDestroyed()) {
            var saved = new Bundle();
            top().pause().stop().saveInstanceState(saved).destroy();
            stack.pop();
            stack.push(Robolectric.buildActivity(current.getClass(), current.getIntent()));
            top().setup(saved);
            ShadowLooper.idleMainLooper(100, TimeUnit.MILLISECONDS);
        }
        var active = top();
        stack.removeIf(FramePump::closeIfFinished);
        while (top() != active) {
            active = top();
            active.restart().resume().visible().topActivityResumed(true);
            if (closeIfFinished(active)) stack.pop();
        }
    }

    byte[] frame(int elapsed) {
        top(); // A zero-duration snapshot also requires a live window.
        for (int remaining = elapsed; remaining > 0; remaining -= 100) {
            ShadowLooper.idleMainLooper(Math.min(100, remaining), TimeUnit.MILLISECONDS);
            updateWindows();
            View root = top().get().getWindow().getDecorView();
            bitmap.eraseColor(Color.TRANSPARENT);
            for (View window : windows()) {
                int[] origin = new int[2];
                window.getLocationOnScreen(origin);
                canvas.save();
                canvas.translate(origin[0], origin[1]);
                window.draw(canvas);
                canvas.restore();
            }
            // Software canvas drawing does not notify Android's render thread.
            // Dispatch registered callbacks only after the pixels are committed.
            List<Runnable> callbacks = ReflectionHelpers.callInstanceMethod(
                    ViewTreeObserver.class, root.getViewTreeObserver(), "captureFrameCommitCallbacks");
            if (callbacks != null) callbacks.forEach(root::post);
        }
        var out = new ByteArrayOutputStream();
        if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, out) || out.size() > 655_360) {
            throw new IllegalStateException("invalid PNG frame");
        }
        return out.toByteArray();
    }

    private List<View> windows() {
        return WindowManagerGlobal.getInstance().getRootViews(top().get().getActivityToken()).stream()
                .map(ViewRootImpl::getView).filter(View::isShown).toList();
    }

    private View target() {
        var windows = windows();
        return windows.isEmpty() ? top().get().getWindow().getDecorView() : windows.getLast();
    }

    // Only the pinned phone build uses this worker. Its cold login page has
    // a wide blue action below the fields. Neither a logo nor a blank bitmap
    // is sufficient evidence to publish the first frame.
    boolean hasLoginControls() {
        int count = 0;
        for (int x = 40; x < 360; x += 4) {
            int pixel = bitmap.getPixel(x, 535);
            if (Color.blue(pixel) - Color.red(pixel) > 120) count++;
        }
        int paper = bitmap.getPixel(15, 110);
        return count > 60 && Color.red(paper) > 200;
    }

    int pixel(int x, int y) {
        return bitmap.getPixel(x, y);
    }

    void key(String key) {
        int code = switch (key) {
            case "escape" -> KeyEvent.KEYCODE_BACK;
            case "backspace" -> KeyEvent.KEYCODE_DEL;
            case "enter" -> KeyEvent.KEYCODE_ENTER;
            case "tab" -> KeyEvent.KEYCODE_TAB;
            default -> KeyEvent.KEYCODE_UNKNOWN;
        };
        var view = target();
        if (code != KeyEvent.KEYCODE_UNKNOWN) {
            view.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, code));
            view.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, code));
        } else {
            var keys = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD)
                    .getEvents(key.toCharArray());
            if (keys == null) throw new IllegalArgumentException("unsupported key");
            for (KeyEvent event : keys) view.dispatchKeyEvent(event);
        }
    }

    void tap(float x, float y) {
        if (x < 0 || y < 0 || x >= bitmap.getWidth() || y >= bitmap.getHeight()) {
            throw new IllegalArgumentException("tap outside surface");
        }
        long down = SystemClock.uptimeMillis();
        touch(down, MotionEvent.ACTION_DOWN, x, y);
        ShadowLooper.idleMainLooper(60, TimeUnit.MILLISECONDS);
        touch(down, MotionEvent.ACTION_UP, x, y);
    }

    private void touch(long down, int action, float x, float y) {
        MotionEvent event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0);
        event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
        try {
            View window = target();
            int[] origin = new int[2];
            window.getLocationOnScreen(origin);
            event.offsetLocation(-origin[0], -origin[1]);
            Activity activity = top().get();
            if (window == activity.getWindow().getDecorView()) activity.dispatchTouchEvent(event);
            else window.dispatchTouchEvent(event);
        } finally {
            event.recycle();
        }
    }
}
