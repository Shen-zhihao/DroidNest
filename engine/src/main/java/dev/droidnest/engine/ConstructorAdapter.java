package dev.droidnest.engine;

import com.googlecode.d2j.Method;
import com.googlecode.d2j.node.DexClassNode;
import com.googlecode.d2j.node.DexMethodNode;
import com.googlecode.d2j.node.insn.ConstStmtNode;
import com.googlecode.d2j.node.insn.DexStmtNode;
import com.googlecode.d2j.node.DexFileNode;
import com.googlecode.d2j.node.insn.MethodStmtNode;
import com.googlecode.d2j.node.insn.TypeStmtNode;
import com.googlecode.d2j.node.insn.Stmt2RNode;
import com.googlecode.d2j.reader.BaseDexFileReader;
import com.googlecode.d2j.reader.DexFileReader;
import com.googlecode.d2j.reader.Op;
import com.googlecode.d2j.visitors.DexFileVisitor;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;

// R8 may allocate a subclass and invoke a superclass constructor directly.
// JVM NEW must be paired with a constructor of the exact allocated class.
final class ConstructorAdapter implements BaseDexFileReader {
    private final DexFileNode dex = new DexFileNode();
    private final Map<String, DexClassNode> types = new HashMap<>();

    ConstructorAdapter(BaseDexFileReader source) {
        source.accept(dex, DexFileReader.SKIP_DEBUG | DexFileReader.DONT_SANITIZE_NAMES);
        for (var type : dex.clzs) types.put(type.className, type);
        for (var type : dex.clzs) {
            if (type.methods == null) continue;
            for (var method : List.copyOf(type.methods)) {
                if (method.codeNode == null) continue;
                boolean marker = false;
                var receivers = new java.util.HashSet<Integer>();
                if (method.method.getName().equals("<init>")) {
                    receivers.add(method.codeNode.totalRegister - 1 - Arrays.stream(
                            method.method.getParameterTypes()).mapToInt(ConstructorAdapter::width).sum());
                }
                var allocated = new HashMap<Integer, TypeStmtNode>();
                var code = method.codeNode.stmts.listIterator();
                while (code.hasNext()) {
                    var operation = code.next();
                    if (operation instanceof TypeStmtNode instance && instance.op == Op.NEW_INSTANCE) {
                        allocated.put(instance.a, instance);
                    } else if (operation instanceof Stmt2RNode move && (move.op == Op.MOVE_OBJECT
                            || move.op == Op.MOVE_OBJECT_FROM16 || move.op == Op.MOVE_OBJECT_16)) {
                        if (receivers.contains(move.b)) receivers.add(move.a);
                        else receivers.remove(move.a);
                        var sourceInstance = allocated.get(move.b);
                        if (sourceInstance == null) allocated.remove(move.a);
                        else allocated.put(move.a, sourceInstance);
                    }
                    if (operation instanceof MethodStmtNode call && call.method.getName().equals("<init>")) {
                        var allocatedType = allocated.remove(call.args[0]);
                        String owner;
                        if (allocatedType == null) {
                            if (!receivers.contains(call.args[0])) continue;
                            if (call.method.getOwner().equals(type.className)) continue;
                            owner = type.superClass;
                        } else {
                            allocated.values().removeIf(value -> value == allocatedType);
                            owner = allocatedType.type;
                        }
                        if (!owner.equals(call.method.getOwner())) {
                            Method target = constructor(owner, call.method);
                            int[] args = Arrays.copyOf(call.args, call.args.length + 1);
                            args[call.args.length] = method.codeNode.totalRegister;
                            code.set(new MethodStmtNode(call.op, args, target));
                            marker = true;
                        }
                    }
                }
                if (marker) addMarker(method);
            }
        }
    }

    private static int width(String arg) {
        return arg.equals("J") || arg.equals("D") ? 2 : 1;
    }

    // Give generated constructors a distinct descriptor. R8 may retain a
    // different constructor with the same signature and observable effects.
    private final Map<Method, Method> added = new HashMap<>();

    private Method constructor(String owner, Method original) {
        if (owner.equals(original.getOwner())) return original;
        DexClassNode type = types.get(owner);
        if (type == null) throw new IllegalStateException("unknown superclass " + owner);
        String[] arguments = original.getParameterTypes();
        String[] marked = Arrays.copyOf(arguments, arguments.length + 1);
        marked[arguments.length] = "Ljava/lang/Void;";
        Method target = new Method(owner, "<init>", marked, "V");
        Method previous = added.putIfAbsent(target, original);
        if (previous != null) {
            if (!previous.equals(original)) throw new IllegalStateException("ambiguous " + target);
            return target;
        }
        if (type.methods != null && type.methods.stream().anyMatch(m -> m.method.equals(target))) {
            throw new IllegalStateException("conflicting " + target);
        }
        Method parent = constructor(type.superClass, original);
        int words = 1 + Arrays.stream(marked).mapToInt(ConstructorAdapter::width).sum();
        var method = type.visitMethod(0x11001, target); // public synthetic constructor
        var code = method.visitCode();
        code.visitRegister(words);
        int forwarded = parent.equals(original) ? words - 1 : words;
        code.visitMethodStmt(Op.INVOKE_DIRECT_RANGE, IntStream.range(0, forwarded).toArray(), parent);
        code.visitStmt0R(Op.RETURN_VOID);
        code.visitEnd();
        method.visitEnd();
        return target;
    }

    // Incoming arguments occupy the last registers. Slide them back into
    // their original slots before using the extra word as a null marker.
    private void addMarker(DexMethodNode method) {
        var args = new ArrayList<>(List.of(method.method.getParameterTypes()));
        if ((method.access & 8) == 0) args.add(0, method.method.getOwner());
        var prefix = new ArrayList<DexStmtNode>();
        int last = method.codeNode.totalRegister++;
        int index = last - args.stream().mapToInt(ConstructorAdapter::width).sum();
        for (String arg : args) {
            Op move = switch (arg.charAt(0)) {
                case 'L', '[' -> Op.MOVE_OBJECT_16;
                case 'J', 'D' -> Op.MOVE_WIDE_16;
                default -> Op.MOVE_16;
            };
            prefix.add(new Stmt2RNode(move, index, index + 1));
            index += width(arg);
        }
        prefix.add(new ConstStmtNode(Op.CONST_4, last, 0));
        method.codeNode.stmts.addAll(0, prefix);
    }

    public int getDexVersion() { return dex.dexVersion; }
    public List<String> getClassNames() { return List.copyOf(types.keySet()); }
    public void accept(DexFileVisitor target) { accept(target, 0); }
    public void accept(DexFileVisitor target, int config) {
        target.visitDexFileVersion(dex.dexVersion);
        dex.accept(target);
    }
    public void accept(DexFileVisitor target, int index, int config) {
        dex.clzs.get(index).accept(target);
    }
}
