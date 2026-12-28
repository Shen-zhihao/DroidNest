package dev.droidnest.engine;

import com.github.unidbg.Emulator;
import com.github.unidbg.arm.backend.Backend;
import com.github.unidbg.file.linux.AndroidFileIO;
import com.github.unidbg.file.linux.BaseAndroidFileIO;
import com.github.unidbg.linux.file.RandomFileIO;
import com.github.unidbg.linux.thread.AndroidWaiter;
import com.github.unidbg.linux.ARM64SyscallHandler;
import com.github.unidbg.memory.SvcMemory;
import com.github.unidbg.linux.thread.FutexWaiter;
import com.github.unidbg.thread.ThreadContextSwitchException;
import com.sun.jna.Pointer;
import unicorn.Arm64Const;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.security.SecureRandom;
import java.util.LinkedHashMap;

// ARM64 Linux subset for the guest event loop. All descriptors are guest-only.
// A duplicated epoll descriptor shares the original interest list. There is
// no guest exec, so CLOEXEC descriptors never cross a process boundary.
final class GuestPoll extends ARM64SyscallHandler {
    GuestPoll(SvcMemory memory) { super(memory); }
    private static final int CLOEXEC = 0x80000, NONBLOCK = 0x800, EDGE = 0x80000000;

    private static final int EPOLLIN = 1, RDHUP = 0x2000;
    private static final int EVENTFD2 = 19, EPOLL_CREATE1 = 20, EPOLL_CTL = 21, EPOLL_PWAIT = 22;
    private static final int FCNTL = 25, F_DUPFD_CLOEXEC = 1030, SOCKET = 198, SOCK_DGRAM = 2;
    private static final int FUTEX_WAIT_BITSET_PRIVATE = 0x89;
    long relaySent;
    long relayReceived;
    private final long epoch = System.nanoTime();
    private final SecureRandom random = new SecureRandom();

    // Use system entropy for both Android libc's fallback and the Linux syscall.
    @Override
    protected AndroidFileIO createDriverFileIO(Emulator<?> cpu, int flags, String path) {
        if (path.equals("/dev/urandom") || path.equals("/dev/random")) {
            return new RandomFileIO(cpu, path) {
                protected void randBytes(byte[] bytes) { random.nextBytes(bytes); }
            };
        }
        return super.createDriverFileIO(cpu, flags, path);
    }

    @Override
    protected int getrandom(Pointer destination, int length, int flags) {
        if (length < 0 || (flags & ~3) != 0) return -22;
        if (length == 0) return 0;
        if (destination == null) return -14;
        byte[] bytes = new byte[Math.min(length, 65536)];
        random.nextBytes(bytes);
        destination.write(0, bytes, 0, bytes.length);
        return bytes.length;
    }

    // Rust parks threads with an absolute CLOCK_MONOTONIC timeout and an
    // all-bits mask. Reuse unidbg's FUTEX_WAKE and cooperative dispatcher.

    @Override
    protected int futex(Emulator<?> cpu) {
        var args = cpu.getContext();
        if (args.getIntArg(1) != FUTEX_WAIT_BITSET_PRIVATE) return super.futex(cpu);
        Pointer word = args.getPointerArg(0);
        int expected = args.getIntArg(2);
        Pointer deadline = args.getPointerArg(3);
        if (word == null || args.getIntArg(5) != -1) return -22;
        if (word.getInt(0) != expected) return -11;
        long seconds = deadline == null ? 0 : deadline.getLong(0);
        long nanos = deadline == null ? 0 : deadline.getLong(8);
        if (seconds < 0 || nanos < 0 || nanos >= 1_000_000_000L) return -22;
        long end = deadline == null || seconds > (Long.MAX_VALUE - nanos) / 1_000_000_000L
                ? Long.MAX_VALUE : seconds * 1_000_000_000L + nanos;
        if (end <= System.nanoTime() - epoch) return -110;
        var waiter = new FutexWaiter(word, expected) {
            public boolean canDispatch() {
                return super.canDispatch() || System.nanoTime() - epoch >= end;
            }
            protected void onContinueRunInternal(Emulator<?> guest) {
                guest.getBackend().reg_write(Arm64Const.UC_ARM64_REG_X0, super.canDispatch() ? 0L : -110L);
            }
        };
        cpu.getThreadDispatcher().getRunningTask().setWaiter(cpu, waiter);
        throw new ThreadContextSwitchException();
    }

    @Override
    protected boolean handleSyscall(Emulator<?> cpu, int number) {
        // Keep Android's Unix domain log socket. Internet datagrams can only
        // use the per-session broker. Never construct a host UDP socket here.
        if (number == SOCKET && (cpu.getContext().getIntArg(1) & 15) == SOCK_DGRAM
                && (cpu.getContext().getIntArg(0) == 2 || cpu.getContext().getIntArg(0) == 10)) {
            var ctx = cpu.getContext();
            long value = -1;
            if (Boolean.getBoolean("droidnest.relay")) {
                if (ctx.getIntArg(0) != 2) value = -97;
                else try {
                    value = addFileIO(new RelayDatagram());
                } catch (java.io.IOException error) {
                    value = -101;
                }
            }
            cpu.getBackend().reg_write(Arm64Const.UC_ARM64_REG_X0, value);
            return true;
        }
        // On ARM64, 200..212 are socket operations, 243 and 269 are
        // recvmmsg and sendmmsg. An unsupported operation fails closed.
        if ((number >= 200 && number <= 212) || number == 243 || number == 269
                || number == FCNTL || number == 29) {
            if (fdMap.get(cpu.getContext().getIntArg(0)) instanceof RelayDatagram relay) {
                long value;
                try {
                    value = relay.operation(number, cpu.getContext());
                    if (number == 211 && value > 0) relaySent++;
                    if (number == 243 && value > 0) relayReceived += value;
                    if (number == 212 && value > 0) relayReceived++;
                } catch (java.io.IOException error) {
                    relay.close();
                    value = -5;
                }
                cpu.getBackend().reg_write(Arm64Const.UC_ARM64_REG_X0, value);
                return true;
            }
        }
        if ((number < EVENTFD2 || number > EPOLL_PWAIT) && number != FCNTL) return super.handleSyscall(cpu, number);
        var args = cpu.getContext();
        int first = args.getIntArg(0), second = args.getIntArg(1);
        if (number == FCNTL && (second != F_DUPFD_CLOEXEC || !(fdMap.get(first) instanceof Poller))) {
            return super.handleSyscall(cpu, number);
        }
        int result = switch (number) {
            case FCNTL -> {
                int fd = args.getIntArg(2);
                if (fd < 0 || fd >= 1024) yield -22;
                while (fd < 1024 && fdMap.containsKey(fd)) fd++;
                if (fd == 1024) yield -24;
                fdMap.put(fd, fdMap.get(first));
                yield fd;
            }
            case EVENTFD2 -> (second & ~CLOEXEC) == NONBLOCK
                    ? addFileIO(new Counter(first)) : -22;
            case EPOLL_CREATE1 -> (first & ~CLOEXEC) == 0 ? addFileIO(new Poller()) : -22;
            case EPOLL_CTL -> fdMap.get(first) instanceof Poller poller ?
                    poller.control(second, args.getIntArg(2), args.getPointerArg(3)) : -9;
            case EPOLL_PWAIT -> fdMap.get(first) instanceof Poller poller ?
                    poller.waitForEvents(cpu, args.getPointerArg(1), args.getIntArg(2), args.getIntArg(3)) : -9;
            default -> throw new AssertionError();
        };
        cpu.getBackend().reg_write(Arm64Const.UC_ARM64_REG_X0, (long)result);
        return true;
    }

    private static final class Counter extends BaseAndroidFileIO {
        long count;
        long version;
        Counter(int value) { super(NONBLOCK); count = Integer.toUnsignedLong(value); }
        public void close() { }
        public int read(Backend backend, Pointer buffer, int length) {
            if (length < 8) return -22;
            if (buffer == null) return -14;
            if (count == 0) return -11;
            buffer.setLong(0, count);
            count = 0;
            return 8;
        }
        public int write(byte[] data) {
            if (data.length != 8) return -22;
            long value = ByteBuffer.wrap(data).order(ByteOrder.LITTLE_ENDIAN).getLong();
            if (value == -1) return -22;
            if (Long.compareUnsigned(value, -2L - count) > 0) return -11;
            count += value;
            version++;
            return 8;
        }
    }

    private static final class Watch {
        final AndroidFileIO file;
        final int flags;
        final long data;
        long observed = -1;
        int delivered;
        Watch(AndroidFileIO file, Pointer event) {
            this.file = file;
            flags = event.getInt(0);
            data = event.getLong(8);
        }

        int events(boolean consume) {
            int ready;
            long version;
            if (file instanceof Counter counter) {
                ready = counter.count == 0 ? 0 : EPOLLIN;
                version = counter.version;
            } else {
                var relay = (RelayDatagram) file;
                ready = relay.ready();
                version = relay.receiveVersion;
            }
            ready &= flags | 8;
            if ((flags & EDGE) == 0) return ready;
            delivered &= ready;
            if (version != observed) delivered &= ~EPOLLIN;
            int changed = ready & ~delivered;
            if (consume) {
                delivered = ready;
                observed = version;
            }
            return changed;
        }
    }

    private final class Poller extends BaseAndroidFileIO {
        private final LinkedHashMap<Integer, Watch> watches = new LinkedHashMap<>();
        Poller() { super(0); }
        public void close() { }
        int control(int op, int fd, Pointer event) {
            if (!fdMap.containsKey(fd)) return -9;
            var file = fdMap.get(fd);
            if (!(file instanceof Counter) && !(file instanceof RelayDatagram)) return -95;
            Watch old = watches.get(fd);
            boolean exists = old != null && old.file == file;
            if (op == 1 && exists) return -17;
            if (op == 2 || op == 3) {
                if (!exists) return -2;
                if (op == 2) {
                    watches.remove(fd);
                    return 0;
                }
            } else if (op != 1) return -22;
            if (event == null) return -14;
            Watch next = new Watch(file, event);
            int supported = EDGE | RDHUP | EPOLLIN | (file instanceof RelayDatagram ? 4 : 0);
            if ((next.flags & ~supported) != 0) return -95;
            watches.put(fd, next);
            return 0;
        }
        int waitForEvents(Emulator<?> cpu, Pointer events, int limit, int timeout) {
            int count = poll(events, limit);
            if (count != 0 || timeout == 0) return count;
            long start = System.nanoTime();
            var waiter = new AndroidWaiter() {
                public boolean canDispatch() {
                    return (timeout >= 0 && System.nanoTime() - start >= timeout * 1_000_000L)
                            || ready();
                }
                public void onContinueRun(Emulator<?> guest) {
                    guest.getBackend().reg_write(Arm64Const.UC_ARM64_REG_X0, (long)poll(events, limit));
                }
            };
            cpu.getThreadDispatcher().getRunningTask().setWaiter(cpu, waiter);
            throw new ThreadContextSwitchException();
        }
        private boolean ready() {
            for (var entry : watches.entrySet()) {
                Watch watch = entry.getValue();
                if (fdMap.get(entry.getKey()) == watch.file && watch.events(false) != 0) return true;
            }
            return false;
        }

        int poll(Pointer events, int limit) {
            if (limit <= 0) return -22;
            if (events == null) return -14;
            int n = 0;
            for (var entry : watches.entrySet()) {
                Watch watch = entry.getValue();
                if (fdMap.get(entry.getKey()) != watch.file) continue;
                int ready = watch.events(true);
                if (ready == 0) continue;
                // AArch64 aligns epoll_data_t to eight bytes.
                events.setInt(n * 16L, ready);
                events.setLong(n * 16L + 8, watch.data);
                if (++n == limit) break;
            }
            return n;
        }
    }
}
