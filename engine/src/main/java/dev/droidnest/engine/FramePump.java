package dev.droidnest.engine;

import android.app.Activity;
import org.robolectric.android.controller.ActivityController;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.KeyCharacterMap;
import android.view.WindowManagerGlobal;
import java.util.List;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewTreeObserver;
import org.robolectric.util.ReflectionHelpers;
import org.robolectric.shadows.ShadowLooper;

import java.io.ByteArrayOutputStream;
import java.util.concurrent.TimeUnit;

final class FramePump {
    private ActivityController<? extends Activity> controller;
    private View root;
    private final Bitmap bitmap;
    private final Canvas canvas;

    FramePump(ActivityController<? extends Activity> controller) {
        this.controller = controller;
        root = controller.get().getWindow().getDecorView();
        int width = root.getWidth();
        int height = root.getHeight();
        if (width <= 0 || height <= 0 || width > 1600 || height > 2400) {
            throw new IllegalStateException("invalid frame dimensions");
        }
        bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        canvas = new Canvas(bitmap);
    }

    void close() {
        if (!controller.get().isDestroyed()) controller.pause().stop().destroy();
    }

    byte[] frame(int elapsed) {
        for (int remaining = elapsed; remaining > 0; remaining -= 100) {
            ShadowLooper.idleMainLooper(Math.min(100, remaining), TimeUnit.MILLISECONDS);
            WindowActivity shadow = org.robolectric.shadow.api.Shadow.extract(controller.get());
            if (shadow.recreateRequested()) {
                Activity current = controller.get();
                var saved = new android.os.Bundle();
                controller.pause().stop().saveInstanceState(saved).destroy();
                controller = org.robolectric.Robolectric.buildActivity(current.getClass(), current.getIntent());
                controller.setup(saved);
                root = controller.get().getWindow().getDecorView();
                ShadowLooper.idleMainLooper(100, TimeUnit.MILLISECONDS);
            }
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
            java.util.List<Runnable> callbacks = ReflectionHelpers.callInstanceMethod(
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
        return WindowManagerGlobal.getInstance().getWindowViews().stream()
                .filter(View::isShown).toList();
    }

    private View target() {
        var windows = windows();
        return windows.isEmpty() ? root : windows.getLast();
    }

    // Only the pinned phone build uses this worker. Its cold login page has
    // a wide blue action below the fields. Neither a logo nor a blank bitmap
    // is sufficient evidence to publish the first frame.
    boolean hasLoginControls() {
        int count = 0;
        for (int x = 40; x < 360; x += 4) {
            int pixel = bitmap.getPixel(x, 535);
            if (android.graphics.Color.blue(pixel) - android.graphics.Color.red(pixel) > 120) count++;
        }
        int paper = bitmap.getPixel(15, 110);
        return count > 60 && android.graphics.Color.red(paper) > 200;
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
            if (window == root) controller.get().dispatchTouchEvent(event);
            else window.dispatchTouchEvent(event);
        } finally {
            event.recycle();
        }
    }
}
