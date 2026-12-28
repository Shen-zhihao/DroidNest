package dev.droidnest.engine;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.graphics.SurfaceTexture;
import android.view.Surface;
import android.view.TextureView;
import org.robolectric.annotation.Implementation;
import org.robolectric.annotation.Implements;
import org.robolectric.annotation.RealObject;
import org.robolectric.shadow.api.Shadow;
import org.robolectric.shadows.ShadowSurface;
import org.robolectric.shadows.ShadowSurfaceTexture;
import org.robolectric.shadows.ShadowTextureView;

// The worker draws on a software Canvas. There is no Android RenderThread to
// allocate a TextureLayer or notify the app when a decoded frame is visible.
@Implements(TextureView.class)
public final class VideoTexture extends ShadowTextureView {
    @RealObject private TextureView view;
    private SurfaceTexture texture;
    private Frame visible;

    record Frame(Bitmap bitmap, long timeNs) {}

    @Implements(Surface.class)
    public static final class Output extends ShadowSurface {}

    @Implements(SurfaceTexture.class)
    public static final class Stream extends ShadowSurfaceTexture {
        volatile Frame next;
        private volatile TextureView owner;
        void publish(Frame frame) {
            next = frame;
            TextureView target = owner;
            if (target != null) target.postInvalidate();
        }
        long timestamp;
        @Implementation protected long getTimestamp() { return timestamp; }
    }

    @Implementation protected boolean isAvailable() { return texture != null; }
    @Implementation protected SurfaceTexture getSurfaceTexture() { return texture; }

    @Implementation
    protected void draw(Canvas canvas) {
        int width = view.getWidth(), height = view.getHeight();
        var listener = view.getSurfaceTextureListener();
        if (width == 0 || height == 0 || listener == null) return;
        if (texture == null) {
            texture = new SurfaceTexture(false);
            texture.setDefaultBufferSize(width, height);
            ((Stream) Shadow.extract(texture)).owner = view;
            listener.onSurfaceTextureAvailable(texture, width, height);
        }
        Stream stream = Shadow.extract(texture);
        Frame current = stream.next;
        if (current == null) return;
        canvas.save();
        canvas.concat(view.getTransform(null));
        canvas.drawBitmap(current.bitmap(), null, new Rect(0, 0, width, height), null);
        canvas.restore();
        if (visible != current) {
            visible = current;
            stream.timestamp = current.timeNs();
            listener.onSurfaceTextureUpdated(texture);
        }
    }

    @Implementation
    protected void onDetachedFromWindowInternal() {
        var listener = view.getSurfaceTextureListener();
        if (texture != null) {
            ((Stream) Shadow.extract(texture)).owner = null;
            if (listener == null || listener.onSurfaceTextureDestroyed(texture)) texture.release();
            texture = null;
            visible = null;
        }
        Shadow.directlyOn(view, TextureView.class, "onDetachedFromWindowInternal");
    }
}
