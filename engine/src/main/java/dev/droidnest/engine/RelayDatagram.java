package dev.droidnest.engine;

import com.github.unidbg.arm.context.RegisterContext;
import com.github.unidbg.file.linux.BaseAndroidFileIO;
import com.sun.jna.Pointer;
import java.io.IOException;
import java.net.UnixDomainSocketAddress;
import java.nio.ByteBuffer;
import java.nio.channels.SocketChannel;
import java.nio.file.Path;
import java.util.concurrent.locks.LockSupport;

// An ARM64 guest descriptor for one connected broker socket. Targets are
// checked locally too, but there is no destination field on the wire.
final class RelayDatagram extends BaseAndroidFileIO {
    static final int MAX_PACKET = 65507;
    private final SocketChannel channel;
    private final byte[] peer = new byte[16];
    private final byte[] local = new byte[16];
    private boolean bound;
    private boolean packetInfo;
    private final ByteBuffer incoming = ByteBuffer.allocate(MAX_PACKET + 2).limit(2);
    private final ByteBuffer outgoing = ByteBuffer.allocate(MAX_PACKET + 2).limit(0);
    private boolean available;
    private boolean failed;
    private int flags = 2;
    long receiveVersion;
    private static int addressPort(byte[] address) {
        return Byte.toUnsignedInt(address[2]) * 256 + Byte.toUnsignedInt(address[3]);
    }

    RelayDatagram() throws IOException {
        super(0x800);
        channel = SocketChannel.open(UnixDomainSocketAddress.of(
                Path.of(System.getProperty("java.io.tmpdir"), "dn-relay.sock")));
        try {
            channel.configureBlocking(false);
            var header = ByteBuffer.allocate(8);
            long deadline = System.nanoTime() + 3_000_000_000L;
            while (header.hasRemaining()) {
                int n = channel.read(header);
                if (n < 0 || System.nanoTime() >= deadline) throw new IOException("relay unavailable");
                if (n == 0) LockSupport.parkNanos(1_000_000);
            }
            header.flip();
            local[0] = peer[0] = 2;
            header.get(peer, 4, 4).get(peer, 2, 2).get(local, 2, 2);
            if (addressPort(peer) == 0 || addressPort(local) == 0) throw new IOException("invalid relay");
        } catch (IOException | RuntimeException failure) {
            channel.close();
            throw failure;
        }
    }

    @Override
    public void close() {
        failed = true;
        try {
            channel.close();
        } catch (IOException error) {
            throw new java.io.UncheckedIOException(error);
        }
    }

    int operation(int syscall, RegisterContext args) throws IOException {
        switch (syscall) {
            case 25:
                if (args.getIntArg(1) == 3) return flags;
                if (args.getIntArg(1) == 4) {
                    flags = 2 | (args.getIntArg(2) & 0x800);
                    return 0;
                }
                return -22;
            case 200: {
                Pointer address = args.getPointerArg(1);
                if (bound || address == null || args.getIntArg(2) < 16 || address.getShort(0) != 2) return -22;
                if (address.getShort(2) != 0 || address.getInt(4) != 0) return -99;
                bound = true;
                return 0;
            }
            case 204: {
                Pointer address = args.getPointerArg(1), len = args.getPointerArg(2);
                if (address == null || len == null || len.getInt(0) < 16) return -22;
                address.write(0, local, 0, 16);
                len.setInt(0, 16);
                return 0;
            }
            case 208: { if (args.getIntArg(1) != 0 || args.getIntArg(2) != 8) return -92;
                if (args.getPointerArg(3) == null || args.getIntArg(4) != 4) return -22;
                packetInfo = args.getPointerArg(3).getInt(0) != 0; return 0;
            }
            case 209: return -92;
            case 211: return sendMessage(args.getPointerArg(1), args.getIntArg(2));
            case 212: return receiveMessage(args.getPointerArg(1), args.getIntArg(2));
            case 243: {
                Pointer first = args.getPointerArg(1);
                int count = args.getIntArg(2);
                if (first == null || count <= 0 || count > 1024) return -22;
                for (int i = 0; i < count; i++) {
                    Pointer message = first.share(64L * i);
                    int n = receiveMessage(message, args.getIntArg(3));
                    if (n < 0) return i == 0 ? n : i;
                    message.setInt(56, n);
                }
                return count;
            }
            default: return -95;
        }
    }

    // Linux AArch64 msghdr: name, iov and control start at 0, 16 and 32.
    // The pinned controller submits one contiguous buffer per packet.
    int sendMessage(Pointer msg, int flags) throws IOException {
        if (msg == null || !bound) return -22;
        if ((flags & ~(0x40 | 0x4000)) != 0 || msg.getLong(24) != 1) return -95;
        Pointer dest = msg.getPointer(0), iov = msg.getPointer(16);
        if (dest == null || iov == null || msg.getInt(8) < 16) return -22;
        for (int i = 0; i < 8; i++) if (dest.getByte(i) != peer[i]) return -1;
        long length = iov.getLong(8);
        if (length <= 0 || length > MAX_PACKET) return -90;
        Pointer data = iov.getPointer(0);
        if (data == null) return -14;
        if ((ready() & 4) == 0) return failed ? -5 : -11;
        outgoing.clear().putShort((short) length).put(data.getByteArray(0, (int) length)).flip();
        channel.write(outgoing);
        return (int) length;
    }

    int receiveMessage(Pointer msg, int flags) {
        if (msg == null || !bound) return -22;
        if ((flags & ~(0x40 | 0x10000)) != 0 || msg.getLong(24) != 1) return -95;
        if ((ready() & 1) == 0) return failed ? -5 : -11;
        Pointer from = msg.getPointer(0), iov = msg.getPointer(16);
        if (iov == null || iov.getPointer(0) == null || iov.getLong(8) < 0) return -14;
        if (from != null) {
            if (msg.getInt(8) < 16) return -22;
            from.write(0, peer, 0, 16);
            msg.setInt(8, 16);
        }
        int total = incoming.limit() - 2;
        int length = (int) Math.min(iov.getLong(8), total);
        int resultFlags = length < total ? 0x20 : 0;
        Pointer control = msg.getPointer(32);
        if (packetInfo && control != null && msg.getLong(40) >= 32) {
            control.clear(32);
            control.setLong(0, 28);
            control.setInt(12, 8); // IP_PKTINFO, wildcard virtual interface
            msg.setLong(40, 32);
        } else {
            if (packetInfo) resultFlags |= 8;
            msg.setLong(40, 0);
        }
        msg.setInt(48, resultFlags);
        iov.getPointer(0).write(0, incoming.array(), 2, length);
        incoming.clear().limit(2);
        available = false;
        return length;
    }

    int ready() {
        if (failed) return 8;
        try {
            if (outgoing.hasRemaining()) channel.write(outgoing);
            if (!available) {
                if (channel.read(incoming) < 0) throw new IOException("relay closed");
                if (!incoming.hasRemaining() && incoming.limit() == 2) {
                    int length = Short.toUnsignedInt(incoming.getShort(0));
                    if (length < 1 || length > MAX_PACKET) throw new IOException("invalid packet length");
                    incoming.limit(2 + length);
                    if (channel.read(incoming) < 0) throw new IOException("relay closed");
                }
                available = !incoming.hasRemaining();
                if (available) receiveVersion++;
            }
            return (available ? 1 : 0) | (outgoing.hasRemaining() ? 0 : 4);
        } catch (IOException failure) {
            close();
            return 8;
        }
    }
}
