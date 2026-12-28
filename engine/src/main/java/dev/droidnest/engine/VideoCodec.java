package dev.droidnest.engine;

import android.graphics.Bitmap;
import android.media.MediaCodec;
import android.media.MediaCrypto;
import android.media.MediaFormat;
import android.view.Surface;
import java.nio.ByteBuffer;
import java.util.HashMap;
import org.jcodec.codecs.h264.H264Decoder;
import org.jcodec.codecs.h264.H264Utils;
import org.jcodec.common.model.ColorSpace;
import org.jcodec.common.model.Picture;
import org.jcodec.scale.ColorUtil;
import org.robolectric.annotation.Implementation;
import org.robolectric.annotation.Implements;
import org.robolectric.shadow.api.Shadow;
import org.robolectric.shadows.ShadowMediaCodec;
import org.robolectric.shadows.ShadowSurface;

@Implements(MediaCodec.class)
public final class VideoCodec extends ShadowMediaCodec {
    private VideoTexture.Stream output;
    private final HashMap<Integer, VideoTexture.Frame> frames = new HashMap<>();
    private H264Decoder decoder;
    private Picture buffer;
    private ByteBuffer configuration;
    private boolean configured;
    private Picture rgb;
    private int[] pixels;

    // Keep the framework's input ownership and callback scheduling. Only
    // decoded, released output buffers may reach the software texture.
    static void install() {
        addDecoder("video/avc", new CodecConfig(2 * 1024 * 1024, 1, (input, output) -> {}));
    }

    @Implementation
    @Override
    protected void native_configure(String[] keys, Object[] values, Surface surface, MediaCrypto crypto,
            Object descrambler, int flags) {
        if (surface != null) {
            var format = new MediaFormat();
            for (int i = 0; i < keys.length; i++) {
                if (values[i] instanceof Integer value) format.setInteger(keys[i], value);
                if (values[i] instanceof String value) format.setString(keys[i], value);
                if (values[i] instanceof ByteBuffer value) format.setByteBuffer(keys[i], value);
            }
            if (!"video/avc".equals(format.getString("mime")) || crypto != null || flags != 0) {
                throw new UnsupportedOperationException("unsupported surface codec");
            }
            ShadowSurface target = Shadow.extract(surface);
            if (target.getSurfaceTexture() == null) throw new IllegalArgumentException("missing video texture");
            output = Shadow.extract(target.getSurfaceTexture());
            int width = format.getInteger("width"), height = format.getInteger("height");
            if (width <= 0 || height <= 0 || width > 2048 || height > 2048 || width * height > 1920 * 1088) {
                throw new IllegalArgumentException("unsupported AVC dimensions");
            }
            buffer = Picture.create((width + 15) & ~15, (height + 15) & ~15, ColorSpace.YUV420);
            configuration = ByteBuffer.allocate(65536);
            for (String key : new String[]{"csd-0", "csd-1"}) {
                if (format.containsKey(key)) configuration.put(format.getByteBuffer(key).duplicate());
            }
            configuration.flip();
            decoder = new H264Decoder();
        }
        super.native_configure(keys, values, surface, crypto, descrambler, flags);
    }

    @Implementation
    @Override
    protected void native_queueInputBuffer(int index, int offset, int size, long micros, int flags) {
        if (output != null && size > 0) {
            var bytes = getBuffer(true, index).duplicate().clear().slice(offset, size);
            var packet = ByteBuffer.allocate(configuration.remaining() + size);
            packet.put(configuration).put(bytes).flip();
            for (var nal : H264Utils.splitFrame(packet.duplicate())) {
                if (nal.hasRemaining() && (nal.get() & 31) == 7) {
                    var sps = H264Utils.readSPS(nal);
                    if (sps.picWidthInMbsMinus1 != buffer.getWidth() / 16 - 1
                            || sps.picHeightInMapUnitsMinus1 != buffer.getHeight() / 16 - 1
                            || !sps.frameMbsOnlyFlag || sps.numRefFrames > 16
                            || sps.bitDepthLumaMinus8 != 0 || sps.bitDepthChromaMinus8 != 0
                            || (sps.chromaFormatIdc != ColorSpace.YUV420 && sps.chromaFormatIdc != ColorSpace.YUV420J)) {
                        throw new IllegalArgumentException("unsupported AVC sequence");
                    }
                    configured = true;
                }
            }
            if (!configured) throw new IllegalArgumentException("missing AVC sequence");
            var decoded = decoder.decodeFrame(packet, buffer.getData());
            if (decoded == null) throw new IllegalArgumentException("missing decoded AVC picture");
            var crop = decoded.getCrop();
            if (crop != null && (crop.getX() < 0 || crop.getY() < 0
                    || crop.getWidth() <= 0 || crop.getHeight() <= 0
                    || crop.getX() > buffer.getWidth() - crop.getWidth()
                    || crop.getY() > buffer.getHeight() - crop.getHeight())) {
                throw new IllegalArgumentException("invalid AVC crop");
            }
            Picture source = decoded.cropped();
            int w = source.getWidth(), h = source.getHeight();
            if (rgb == null || rgb.getWidth() != w || rgb.getHeight() != h) {
                rgb = Picture.create(w, h, ColorSpace.RGB);
                pixels = new int[w * h];
            }
            ColorUtil.getTransform(source.getColor(), ColorSpace.RGB).transform(source, rgb);
            byte[] data = rgb.getPlaneData(0);
            for (int i = 0, j = 0; i < pixels.length; i++) {
                pixels[i] = 0xff000000 | ((data[j++] + 128) << 16) | ((data[j++] + 128) << 8) | (data[j++] + 128);
            }
            var bitmap = Bitmap.createBitmap(pixels, w, h, Bitmap.Config.ARGB_8888);
            frames.put(index, new VideoTexture.Frame(bitmap, micros * 1000));
        }
        super.native_queueInputBuffer(index, offset, size, micros, flags);
    }

    @Implementation
    @Override
    protected void releaseOutputBuffer(int index, boolean render) {
        var frame = frames.remove(index);
        super.releaseOutputBuffer(index, render);
        if (render && frame != null) output.publish(frame);
    }

    @Implementation
    @Override
    protected void releaseOutputBuffer(int index, long nanos) {
        if (output == null) super.releaseOutputBuffer(index, nanos);
        else releaseOutputBuffer(index, true);
    }
}
