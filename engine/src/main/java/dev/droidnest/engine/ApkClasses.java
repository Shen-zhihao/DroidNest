package dev.droidnest.engine;

import com.googlecode.d2j.Method;
import com.googlecode.d2j.dex.Dex2jar;
import com.googlecode.d2j.dex.DexExceptionHandler;
import com.googlecode.d2j.node.DexMethodNode;
import com.googlecode.d2j.reader.DexFileReader;
import com.googlecode.d2j.visitors.DexClassVisitor;
import com.googlecode.d2j.visitors.DexFileVisitor;
import com.googlecode.d2j.visitors.DexMethodVisitor;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.commons.GeneratorAdapter;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;

public final class ApkClasses implements DexExceptionHandler {
    private static final String BRIDGE = "dev/droidnest/engine/GuestBridge";
    private final Set<String> interfaces = new HashSet<>();
    private final Map<String, Set<String>> expected = new HashMap<>();

    @Override
    public void handleFileException(Exception cause) {
        throw new IllegalStateException("DEX conversion failed", cause);
    }

    @Override
    public void handleMethodTranslateException(Method method, DexMethodNode node,
                                               MethodVisitor visitor, Exception cause) {
        throw new IllegalStateException("DEX method failed: " + method, cause);
    }

    public static void main(String[] args) throws Exception {
        new ApkClasses().convert(Path.of(args[0]), Path.of("application.jar"));
    }

    void convert(Path source, Path output) throws Exception {
        Dex2jar converter = Dex2jar.from(source.toFile()).dontSanitizeNames(true).computeFrames(true)
                .withExceptionHandler(this);
        converter.getReader().accept(new DexFileVisitor() {
            public DexClassVisitor visit(int flags, String type, String parent, String[] interfaces) {
                String owner = type.substring(1, type.length() - 1);
                if ((flags & Opcodes.ACC_INTERFACE) != 0) ApkClasses.this.interfaces.add(owner);
                Set<String> methods = new HashSet<>();
                if (expected.putIfAbsent(owner, methods) != null) {
                    throw new IllegalStateException("duplicate DEX class");
                }
                return new DexClassVisitor() {
                    public DexMethodVisitor visitMethod(int flags, Method method) {
                        methods.add(method.getName() + method.getDesc());
                        return null;
                    }
                };
            }
        }, DexFileReader.SKIP_CODE | DexFileReader.SKIP_DEBUG);
        int classes = expected.size();
        int methods = expected.values().stream().mapToInt(Set::size).sum();
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        Dex2jar.from(new ConstructorAdapter(converter.getReader())).dontSanitizeNames(true).computeFrames(true)
                .withExceptionHandler(this).doTranslate(bytes);
        var input = new DataInputStream(new ByteArrayInputStream(bytes.toByteArray()));
        try (var jar = new JarOutputStream(Files.newOutputStream(output))) {
            while (input.available() > 0) {
                String name = new String(input.readNBytes(input.readInt()), StandardCharsets.UTF_8);
                byte[] code = input.readNBytes(input.readInt());
                ClassReader reader = new ClassReader(code);
                Set<String> signatures = expected.remove(name);
                if (signatures == null || !reader.getClassName().equals(name) || name.startsWith("/")
                        || name.contains("..") || name.startsWith("dev/droidnest/engine/")) {
                    throw new IllegalStateException("unexpected converted class " + name);
                }
                jar.putNextEntry(new JarEntry(name + ".class"));
                jar.write(link(reader, signatures));
                jar.closeEntry();
                if (!signatures.isEmpty()) {
                    throw new IllegalStateException("missing methods in " + name + ": " + signatures);
                }
            }
        }
        if (classes == 0 || !expected.isEmpty()) {
            throw new IllegalStateException("missing DEX classes: " + expected.size());
        }
        System.out.println("dex: " + classes + " classes, " + methods + " methods");
    }

    // Bind static native methods at the JVM boundary. Unsupported calls throw
    // when reached, without forcing unrelated native methods to execute.
    private byte[] link(ClassReader reader, Set<String> signatures) {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        reader.accept(new ClassVisitor(Opcodes.ASM9, writer) {
            @Override
            public MethodVisitor visitMethod(int flags, String name, String desc, String signature,
                                             String[] exceptions) {
                signatures.remove(name + desc);
                MethodVisitor target = super.visitMethod(flags & ~Opcodes.ACC_NATIVE,
                        name, desc, signature, exceptions);
                if ((flags & Opcodes.ACC_NATIVE) != 0) {
                    target.visitCode();
                    target.visitLdcInsn(reader.getClassName());
                    target.visitLdcInsn(name);
                    if ((flags & Opcodes.ACC_STATIC) != 0 && NativeEngine.supports(desc)) {
                        var method = new GeneratorAdapter(target, flags, name, desc);
                        method.push(desc);
                        method.loadArgArray();
                        method.visitMethodInsn(Opcodes.INVOKESTATIC, BRIDGE, "invoke",
                                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;", false);
                        var result = Type.getReturnType(desc);
                        if (result == Type.VOID_TYPE) method.pop();
                        else method.unbox(result);
                        method.returnValue();
                    } else {
                        target.visitMethodInsn(Opcodes.INVOKESTATIC, BRIDGE, "unsupported",
                                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/UnsatisfiedLinkError;", false);
                        target.visitInsn(Opcodes.ATHROW);
                    }
                    target.visitMaxs(0, 0);
                    target.visitEnd();
                    return null;
                }
                return new MethodVisitor(Opcodes.ASM9,
                        ReferenceAdapter.wrap(reader.getClassName(), flags, name, desc, target)) {
                    @Override
                    public void visitMethodInsn(int opcode, String owner, String method,
                                                String descriptor, boolean isInterface) {
                        if (owner.equals("java/lang/System") && opcode == Opcodes.INVOKESTATIC
                                && (method.equals("loadLibrary") || method.equals("load"))) {
                            owner = BRIDGE;
                        }
                        super.visitMethodInsn(opcode, owner, method, descriptor,
                                isInterface || interfaces.contains(owner));
                    }
                };
            }
        }, ClassReader.EXPAND_FRAMES);
        return writer.toByteArray();
    }
}
