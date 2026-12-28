package dev.droidnest.engine;

import com.github.unidbg.Emulator;
import com.github.unidbg.Module;
import com.github.unidbg.arm.Arm64Svc;
import com.github.unidbg.arm.backend.Backend;
import com.github.unidbg.arm.backend.CodeHook;
import com.github.unidbg.arm.backend.UnHook;
import com.github.unidbg.arm.backend.Unicorn2Factory;
import com.github.unidbg.file.FileSystem;
import com.github.unidbg.file.linux.AndroidFileIO;
import com.github.unidbg.file.linux.LinuxFileSystem;
import com.github.unidbg.linux.LinuxModule;
import com.github.unidbg.linux.android.AndroidARM64Emulator;
import com.github.unidbg.linux.android.AndroidResolver;
import com.github.unidbg.linux.android.LogCatHandler;
import com.github.unidbg.linux.android.dvm.CheckedCall;
import com.github.unidbg.linux.android.dvm.DvmClass;
import com.github.unidbg.linux.android.dvm.VM;

import java.io.File;
import java.io.IOException;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.zip.ZipFile;

public final class NativeEngine implements AutoCloseable {
    private final Path apk;
    private final Cpu cpu;
    private final VM vm;
    private Module module;
    private int calls;

    public NativeEngine(Path apk) {
        this.apk = apk;
        cpu = new Cpu();
        cpu.getSyscallHandler().setEnableThreadDispatcher(true);
        cpu.getMemory().setLibraryResolver(new AndroidResolver(23));
        vm = cpu.createDalvikVM();
        CheckedCall.installClassChecks(cpu);
        // The API 23 libc has no getifaddrs. Keep host interfaces private.
        var svc = cpu.getSvcMemory();
        cpu.getMemory().loadVirtualModule("libdroidnest_network.so", Map.of(
                "getifaddrs", svc.registerSvc(new Arm64Svc("getifaddrs") {
                    public long handle(Emulator<?> guest) {
                        guest.getMemory().setErrno(1); // EPERM
                        return -1;
                    }
                }),
                "freeifaddrs", svc.registerSvc(new Arm64Svc("freeifaddrs") {
                    public long handle(Emulator<?> guest) {
                        if (guest.getContext().getLongArg(0) != 0) {
                            throw new IllegalStateException("unknown interface list");
                        }
                        return 0;
                    }
                })));
    }

    public void load(String library) throws IOException {
        if (!library.matches("[A-Za-z0-9_]+") || module != null) {
            throw new UnsatisfiedLinkError(library);
        }
        String file = "lib" + library + ".so";
        try (ZipFile zip = new ZipFile(apk.toFile())) {
            var entry = zip.getEntry("lib/arm64-v8a/" + file);
            int limit = 16 * 1024 * 1024;
            if (entry == null || entry.getSize() > limit || entry.getCompressedSize() > limit) {
                throw new UnsatisfiedLinkError(file);
            }
            byte[] image = zip.getInputStream(entry).readNBytes(limit + 1);
            if (image.length != entry.getSize()) throw new IOException("invalid native image");
            var loaded = vm.loadLibrary(file, image, false);
            LinuxModule guest = (LinuxModule) loaded.getModule();
            for (Module libraryModule : cpu.getMemory().getLoadedModules()) {
                if (!((LinuxModule) libraryModule).getUnresolvedSymbol().isEmpty()) {
                    throw new UnsatisfiedLinkError("unresolved imports in " + libraryModule.name);
                }
            }
            loaded.callJNI_OnLoad(cpu);
            module = guest;
        }
    }

    static boolean supports(String descriptor) {
        return switch (descriptor) {
            case "()I", "(Ljava/lang/String;)V", "(Ljava/lang/String;)J",
                    "(Ljava/lang/String;)Ljava/lang/String;", "(JLjava/lang/String;)Ljava/lang/String;",
                    "(JI)Ljava/lang/String;", "(JII)[B", "(JII)V", "(J)V" -> true;
            default -> false;
        };
    }

    // The application may poll from a coroutine while the UI is active.
    // One CPU and one local-reference table serve this process.
    public synchronized Object invoke(String owner, String name, String descriptor, Object[] args) {
        if (module == null || !supports(descriptor)) throw new UnsatisfiedLinkError(name + descriptor);
        var parameters = org.objectweb.asm.Type.getArgumentTypes(descriptor);
        if (args.length != parameters.length) throw new IllegalArgumentException("wrong native arity");
        for (int index = 0; index < args.length; index++) {
            Object value = args[index];
            boolean valid = switch (parameters[index].getDescriptor()) {
                case "I" -> value instanceof Integer;
                case "J" -> value instanceof Long;
                case "Ljava/lang/String;" -> value == null || value instanceof String;
                default -> false;
            };
            if (!valid) throw new IllegalArgumentException("wrong native argument type");
        }
        DvmClass type = vm.resolveClass(owner);
        String signature = name + descriptor;
        long address;
        try {
            address = type.findNativeFunction(cpu, signature).peer;
        } catch (IllegalArgumentException error) {
            throw new UnsatisfiedLinkError(signature);
        }
        if (cpu.getMemory().findModuleByAddress(address) != module) {
            throw new UnsatisfiedLinkError(signature);
        }
        Entry entry = new Entry();
        cpu.getBackend().hook_add_new(entry, address, address, null);
        try {
            Object value = CheckedCall.invoke(cpu, type, signature, args);
            if (!entry.hit) throw new IllegalStateException("JNI entry was not reached");
            calls++;
            return value;
        } finally {
            entry.detach();
        }
    }

    GuestPoll guestPoll() { return (GuestPoll) cpu.getSyscallHandler(); }
    public int calls() { return calls; }
    public int logWrites() { return cpu.logWrites; }

    @Override
    public synchronized void close() throws IOException {
        module = null;
        cpu.close();
    }

    private static final class Entry implements CodeHook {
        private UnHook hook;
        private boolean hit;
        public void hook(Backend backend, long address, int size, Object user) { hit = true; }
        public void onAttach(UnHook hook) { this.hook = hook; }
        public void detach() { hook.unhook(); }
    }

    private static final class Cpu extends AndroidARM64Emulator {
        private int logWrites;

        Cpu() {
            super("droidnest", new File("guest"), List.of(new Unicorn2Factory(false)));
        }

        @Override
        protected GuestPoll createSyscallHandler(com.github.unidbg.memory.SvcMemory memory) {
            return new GuestPoll(memory);
        }

        @Override
        protected FileSystem<AndroidFileIO> createFileSystem(File root) {
            return new LinuxFileSystem(this, root) {
                @Override
                public LogCatHandler getLogCatHandler() {
                    return (type, level, tag, message) -> logWrites++;
                }
            };
        }
    }
}
