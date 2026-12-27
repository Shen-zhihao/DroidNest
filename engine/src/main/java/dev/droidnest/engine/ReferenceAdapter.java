package dev.droidnest.engine;

import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.commons.AnalyzerAdapter;
import org.objectweb.asm.tree.MethodNode;

// A register reused across branches can have a more general type in a JVM
// stack map. Refine it at the typed use, preserving argument order and width.
final class ReferenceAdapter extends AnalyzerAdapter {
    private final Type result;
    private final int scratch;

    static MethodVisitor wrap(String owner, int access, String name, String desc,
                              MethodVisitor output) {
        return new MethodNode(Opcodes.ASM9, access, name, desc, null, null) {
            @Override
            public void visitEnd() {
                accept(new ReferenceAdapter(owner, this, output));
            }
        };
    }

    private ReferenceAdapter(String owner, MethodNode method, MethodVisitor output) {
        super(Opcodes.ASM9, owner, method.access, method.name, method.desc, output);
        result = Type.getReturnType(method.desc);
        scratch = method.maxLocals;
    }

    private void refine(String receiver, Type... args) {
        if (stack == null) return;
        int slot = stack.size();
        for (Type arg : args) slot -= arg.getSize();
        int first = args.length;
        boolean checkReceiver = receiver != null && needsCast(stack.get(slot - 1), receiver);
        int cursor = slot;
        for (int i = 0; i < args.length; i++) {
            Type type = args[i];
            if ((type.getSort() == Type.OBJECT || type.getSort() == Type.ARRAY)
                    && needsCast(stack.get(cursor), type.getInternalName())) {
                first = i;
                break;
            }
            cursor += type.getSize();
        }
        if (!checkReceiver && first == args.length) return;
        int start = checkReceiver ? 0 : first + 1;
        int offset = stack.size() - slot;
        for (int i = args.length - 1; i >= start; i--) {
            offset -= args[i].getSize();
            mv.visitVarInsn(args[i].getOpcode(Opcodes.ISTORE), scratch + offset);
        }
        if (checkReceiver) mv.visitTypeInsn(Opcodes.CHECKCAST, receiver);
        for (int i = checkReceiver ? 0 : first; i < args.length; i++) {
            Type type = args[i];
            if (i >= start) mv.visitVarInsn(type.getOpcode(Opcodes.ILOAD), scratch + offset);
            else offset -= type.getSize();
            if ((type.getSort() == Type.OBJECT || type.getSort() == Type.ARRAY)
                    && needsCast(stack.get(slot + offset), type.getInternalName())) {
                mv.visitTypeInsn(Opcodes.CHECKCAST, type.getInternalName());
            }
            offset += type.getSize();
        }
    }

    private static boolean needsCast(Object actual, String target) {
        return "java/lang/Object".equals(actual)
                && !target.equals("java/lang/Object");
    }

    @Override
    public void visitMethodInsn(int opcode, String owner, String name, String desc, boolean itf) {
        String receiver = opcode == Opcodes.INVOKESTATIC || opcode == Opcodes.INVOKESPECIAL
                ? null : owner;
        refine(receiver, Type.getArgumentTypes(desc));
        super.visitMethodInsn(opcode, owner, name, desc, itf);
    }

    @Override
    public void visitFieldInsn(int opcode, String owner, String name, String desc) {
        if (opcode == Opcodes.GETFIELD) refine(owner);
        if (opcode == Opcodes.PUTFIELD) refine(owner, Type.getType(desc));
        if (opcode == Opcodes.PUTSTATIC) refine(null, Type.getType(desc));
        super.visitFieldInsn(opcode, owner, name, desc);
    }

    @Override
    public void visitInsn(int opcode) {
        if (opcode == Opcodes.ARETURN && stack != null && stack.getLast() instanceof String actual
                && !actual.equals(result.getInternalName()) && !result.getInternalName().equals("java/lang/Object")) {
            mv.visitTypeInsn(Opcodes.CHECKCAST, result.getInternalName());
        }
        super.visitInsn(opcode);
    }
}
