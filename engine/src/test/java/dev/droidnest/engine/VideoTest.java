package dev.droidnest.engine;

import android.graphics.Color;
import android.graphics.SurfaceTexture;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.os.Handler;
import android.os.Looper;
import android.view.Surface;
import android.view.TextureView;
import android.view.ViewGroup;
import android.view.WindowManagerGlobal;
import java.nio.ByteBuffer;
import java.nio.file.Path;
import java.util.Arrays;
import org.jcodec.codecs.h264.H264Encoder;
import org.jcodec.common.model.ColorSpace;
import org.jcodec.common.model.Picture;

public final class VideoTest extends AndroidSession {
    private Surface surface;
    private int updates;
    private int queued;
    private int released;
    private final H264Encoder encoder = H264Encoder.createH264Encoder();

    public static void main(String[] args) {
        try {
            start(Path.of(args[0]), "app.airhand.android.AirhandApp",
                    "app.airhand.android.ui.MainActivity", VideoTest.class);
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    @Override
    protected void onActivity(FramePump pump) throws Exception {
        pump.frame(1800);
        var root = (ViewGroup) WindowManagerGlobal.getInstance().getWindowViews().getFirst();
        var video = new TextureView(root.getContext());
        video.setSurfaceTextureListener(new TextureView.SurfaceTextureListener() {
            public void onSurfaceTextureAvailable(SurfaceTexture texture, int w, int h) {
                surface = new Surface(texture);
            }
            public boolean onSurfaceTextureDestroyed(SurfaceTexture texture) { return true; }
            public void onSurfaceTextureSizeChanged(SurfaceTexture texture, int w, int h) {}
            public void onSurfaceTextureUpdated(SurfaceTexture texture) { updates++; }
        });
        root.addView(video, new ViewGroup.LayoutParams(128, 128));
        pump.frame(300);
        if (surface == null || !surface.isValid()) throw new AssertionError("no video output surface");
        MediaCodec decoder = MediaCodec.createDecoderByType("video/avc");
        try {
            decoder.setCallback(new MediaCodec.Callback() {
                // javac ignores the synthetic accessor in the instrumented API 35 callback.
                public Object $$robo$getData() { return org.robolectric.util.ReflectionHelpers.getField(this, "__robo_data__"); }
                public void onInputBufferAvailable(MediaCodec codec, int i) {
                    if (queued == 2) return;
                    Picture picture = Picture.create(64, 64, ColorSpace.YUV420J);
                    if (queued == 0) {
                        Arrays.fill(picture.getPlaneData(0), (byte) -96);
                    } else {
                        Arrays.fill(picture.getPlaneData(1), (byte) -70);
                        Arrays.fill(picture.getPlaneData(2), (byte) 85);
                    }
                    ByteBuffer packet = encoder.encodeFrame(picture, ByteBuffer.allocate(65536)).getData();
                    int size = packet.remaining();
                    codec.getInputBuffer(i).put(packet);
                    codec.queueInputBuffer(i, 0, size, ++queued * 33333L, queued == 1 ? 1 : 0);
                }
                public void onOutputBufferAvailable(MediaCodec codec, int i, MediaCodec.BufferInfo info) {
                    if (released++ == 0) codec.releaseOutputBuffer(i, false);
                    else codec.releaseOutputBuffer(i, System.nanoTime());
                }
                public void onError(MediaCodec codec, MediaCodec.CodecException error) { throw error; }
                public void onOutputFormatChanged(MediaCodec codec, MediaFormat format) {}
            }, new Handler(Looper.getMainLooper()));
            decoder.configure(MediaFormat.createVideoFormat("video/avc", 64, 64), surface, null, 0);
            decoder.start();
            pump.frame(500);
            int pixel = pump.pixel(63, 68);
            if (released != 2 || updates != 1 || Color.red(pixel) < 190
                    || Color.blue(pixel) > 75 || Color.green(pixel) > 120
                    || video.getSurfaceTexture().getTimestamp() != 66666000L) {
                throw new AssertionError("missing decoded frame: " + released + " / " + updates);
            }
            decoder.stop();
        } finally {
            decoder.release();
            surface.release();
            root.removeView(video);
        }
        System.out.println("video: AVC frames, async release, texture timestamp and pixels verified");
    }
}
