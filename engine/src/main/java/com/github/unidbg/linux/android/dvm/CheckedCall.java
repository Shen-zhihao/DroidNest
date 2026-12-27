package com.github.unidbg.linux.android.dvm;

import com.github.unidbg.AndroidEmulator;
import com.github.unidbg.Emulator;
import com.github.unidbg.arm.Arm64Svc;
import unicorn.Arm64Const;

// Package access is intentional. The public wrappers clear pending exceptions
// along with local references before the caller can inspect the guest result.
public final class CheckedCall {
    private CheckedCall() {}

    // JNI function-table slot 11 is unimplemented in the upstream ARM64 VM.
    public static void installClassChecks(AndroidEmulator cpu) {
        BaseVM vm = (BaseVM) cpu.getDalvikVM();
        var check = cpu.getSvcMemory().registerSvc(new Arm64Svc("IsAssignableFrom") {
            public long handle(Emulator<?> guest) {
                DvmClass from = vm.classMap.get(guest.getContext().getIntArg(1));
                DvmClass to = vm.classMap.get(guest.getContext().getIntArg(2));
                if (from == null || to == null) throw new IllegalArgumentException("invalid JNI class");
                return from.isInstance(to) ? VM.JNI_TRUE : VM.JNI_FALSE;
            }
        });
        vm.getJNIEnv().getPointer(0).setPointer(11 * Long.BYTES, check);
    }

    public static Number invoke(AndroidEmulator cpu, DvmClass type, String method, Object[] args) {
        BaseVM vm = (BaseVM) cpu.getDalvikVM();
        try {
            Number result = DvmObject.callJniMethod(cpu, vm, type, type, method, args);
            long pc = cpu.getBackend().reg_read(Arm64Const.UC_ARM64_REG_PC).longValue();
            if (vm.throwable != null || pc != cpu.getReturnAddress() || result == null) {
                throw new IllegalStateException("JNI did not return normally: " + method
                        + " at 0x" + Long.toHexString(pc));
            }
            return result;
        } finally {
            vm.deleteLocalRefs();
        }
    }
}
