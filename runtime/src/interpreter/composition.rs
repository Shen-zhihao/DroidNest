// Only an installed content callback gets a Composer token.
pub(super) mod interaction;
mod remember;
use super::{Execution, InterpreterError, RegisterValue, execute_method, find_method, unsupported};
use crate::compose::{ComposeBridge, Container};
use crate::dex::{DexFile, DexMethod, DexMethodReference};
use crate::{BasicView, LayoutDimension, LayoutParams, RuntimeResources};
use remember::Scope;

use RegisterValue::{Composer, Instance, Int};
const COMPOSER: &str = "Landroidx/compose/runtime/Composer;";
const COMPOSE_VIEW: &str = "Landroidx/compose/ui/platform/ComposeView;";
const MODIFIER: &str = "Landroidx/compose/ui/Modifier;";
const POLICY: &str = "Landroidx/compose/ui/layout/MeasurePolicy;";
const COLUMN: &str = "Landroidx/compose/foundation/layout/ColumnKt;";
const ROW: &str = "Landroidx/compose/foundation/layout/RowKt;";
const VERTICAL: &str = "Landroidx/compose/foundation/layout/Arrangement$Vertical;";
const HORIZONTAL: &str = "Landroidx/compose/foundation/layout/Arrangement$Horizontal;";
const ALIGN_H: &str = "Landroidx/compose/ui/Alignment$Horizontal;";
const ALIGN_V: &str = "Landroidx/compose/ui/Alignment$Vertical;";
const NODE: &str = "Landroidx/compose/ui/node/ComposeUiNode$Companion;";
const UPDATER: &str = "Landroidx/compose/runtime/Updater;";
const FUNCTION0: &str = "Lkotlin/jvm/functions/Function0;";
const FUNCTION2: &str = "Lkotlin/jvm/functions/Function2;";
const FUNCTION3: &str = "Lkotlin/jvm/functions/Function3;";
const OBJECT: &str = "Ljava/lang/Object;";
const STRING: &str = "Ljava/lang/String;";
const TEXT_ARGS: &[&str] = &[
    STRING,
    MODIFIER,
    "J",
    "J",
    "Landroidx/compose/ui/text/font/FontStyle;",
    "Landroidx/compose/ui/text/font/FontWeight;",
    "Landroidx/compose/ui/text/font/FontFamily;",
    "J",
    "Landroidx/compose/ui/text/style/TextDecoration;",
    "Landroidx/compose/ui/text/style/TextAlign;",
    "J",
    "I",
    "Z",
    "I",
    "I",
    "Lkotlin/jvm/functions/Function1;",
    "Landroidx/compose/ui/text/TextStyle;",
    COMPOSER,
    "I",
    "I",
    "I",
];
const BUTTON_ARGS: &[&str] = &[
    FUNCTION0,
    MODIFIER,
    "Z",
    "Landroidx/compose/ui/graphics/Shape;",
    "Landroidx/compose/material3/ButtonColors;",
    "Landroidx/compose/material3/ButtonElevation;",
    "Landroidx/compose/foundation/BorderStroke;",
    "Landroidx/compose/foundation/layout/PaddingValues;",
    "Landroidx/compose/foundation/interaction/MutableInteractionSource;",
    FUNCTION3,
    COMPOSER,
    "I",
    "I",
];

fn dp(bits: i32) -> Result<u32, InterpreterError> {
    let value = f32::from_bits(bits as u32);
    if !value.is_finite() || value < 0.0 {
        return Err(InterpreterError::InvalidViewArgument);
    }
    Ok(value.round().min(4096.0) as u32)
}

fn spacing(args: &[RegisterValue]) -> Result<u32, InterpreterError> {
    match args.first() {
        Some(RegisterValue::Spacing(gap)) => Ok(*gap),
        Some(Instance { class_name, .. })
            if matches!(class_name.as_str(), VERTICAL | HORIZONTAL) =>
        {
            Ok(0)
        }
        _ => Err(InterpreterError::InvalidViewArgument),
    }
}

pub(super) fn compose_view(dex: &DexFile, name: &str) -> bool {
    name == COMPOSE_VIEW
        || (dex.is_subtype(name, "Landroid/view/ViewGroup;")
            && dex.find_class(name).is_some_and(|class| {
                class
                    .find_method("getShouldCreateCompositionOnAttachedToWindow")
                    .is_some()
                    && class.find_method("setContent").is_some()
            }))
}

// R8 may rename both the Kotlin function interface and its virtual method.
// Resolve its unique erased SAM, never an arbitrary method named "m".
fn erased_target<'a>(
    dex: &'a DexFile,
    receiver: &str,
    interface: &str,
    arity: usize,
) -> Option<&'a DexMethod> {
    if !dex.is_subtype(receiver, interface) {
        return None;
    }
    if matches!(interface, FUNCTION0 | FUNCTION2 | FUNCTION3) {
        let signature = DexMethodReference {
            declaring_class: interface.into(),
            name: "invoke".into(),
            parameter_types: vec![OBJECT.into(); arity],
            return_type: OBJECT.into(),
        };
        return find_method(dex, receiver, &signature, false);
    }
    let interface_class = dex.find_class(interface)?;
    if interface_class.access_flags & 0x200 == 0 {
        return None;
    }
    let mut candidates = interface_class
        .methods
        .iter()
        .filter(|m| m.access_flags & 0x408 == 0x400)
        .filter_map(|m| dex.method_reference(m.method_index))
        .filter(|m| {
            m.return_type == OBJECT
                && m.parameter_types.len() == arity
                && m.parameter_types.iter().all(|p| p == OBJECT)
        });
    let signature = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    find_method(dex, receiver, signature, false)
}

struct ContentCall<'a> {
    dex: &'a DexFile,
    resources: Option<&'a RuntimeResources>,
    depth: u8,
}

impl ContentCall<'_> {
    fn invoke(
        &self,
        state: &mut Execution,
        receiver: &RegisterValue,
        interface: &str,
        kind: Option<Container>,
    ) -> Result<(), InterpreterError> {
        let Instance { class_name, .. } = receiver else {
            return Err(InterpreterError::InvalidViewArgument);
        };
        let mut args = vec![receiver.clone()];
        if let Some(container) = kind {
            let scope = match container {
                Container::Column => "Landroidx/compose/foundation/layout/ColumnScope;",
                Container::Row | Container::Button(_) => {
                    "Landroidx/compose/foundation/layout/RowScope;"
                }
            };
            args.push(state.allocate(scope));
        }
        let arity = args.len() + 1;
        args.push(Composer);
        args.push(RegisterValue::BoxedInt(0));
        let method = erased_target(self.dex, class_name, interface, arity)
            .ok_or(InterpreterError::InvalidViewArgument)?;
        if !matches!(interface, FUNCTION2 | FUNCTION3) {
            state.restart = RestartBinding::from_forwarder(self.dex, method, interface);
        }
        // The caller's groups cannot be popped and replaced by a callback.
        let scope = Scope::Content(method.method_index);
        state.interactions.slots.enter(state.site, scope)?;
        let site = state.site;
        if kind.is_some() && !state.tree.start(kind) {
            return Err(InterpreterError::ExecutionLimit);
        }
        let before = state.tree.depth();
        execute_method(
            self.dex,
            method,
            self.depth + 1,
            &args,
            self.resources,
            state,
        )?;
        state.site = site;
        if state.interactions.slots.leave()? != scope
            || state.tree.depth() != before
            || (kind.is_some() && !state.tree.close(kind))
        {
            return Err(InterpreterError::InvalidViewArgument);
        }
        Ok(())
    }
}

pub(super) fn install(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
    depth: u8,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    is_static: bool,
) -> Result<(), InterpreterError> {
    if state.composing || reference.return_type != "V" {
        return Err(InterpreterError::InvalidViewArgument);
    }
    let params = &reference.parameter_types;
    let (host, callback, interface) = match args {
        [Instance { class_name, id }, callback]
            if !is_static
                && class_name == &reference.declaring_class
                && compose_view(dex, class_name)
                && params.len() == 1
                && (class_name != COMPOSE_VIEW || params[0] == FUNCTION2) =>
        {
            (Some(*id), callback, params[0].as_str())
        }
        [Instance { .. }, _, callback] | [Instance { .. }, _, callback, Int(_), Int(0)]
            if is_static
                && reference.declaring_class
                    == "Landroidx/activity/compose/ComponentActivityKt;"
                && params.get(2).is_some_and(|p| p == FUNCTION2) =>
        {
            (None, callback, FUNCTION2)
        }
        _ => return Err(InterpreterError::InvalidViewArgument),
    };
    if let Some(id) = host {
        state.objects[id].callback = Some((callback.clone(), interface.into()));
        if state.attached != Some(id) {
            return Ok(());
        }
        return attach(dex, resources, state, depth, id);
    }
    state.attached = None;
    state.interactions.clear_content();
    render(dex, resources, state, depth, callback, interface)
}

pub(super) fn attach(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
    depth: u8,
    id: usize,
) -> Result<(), InterpreterError> {
    if state.composing {
        return Err(InterpreterError::InvalidViewArgument);
    }
    state.interactions.clear_content();
    state.attached = Some(id);
    state.root_view = None;
    if let Some((callback, interface)) = state.objects[id].callback.clone() {
        render(dex, resources, state, depth, &callback, &interface)?;
    }
    Ok(())
}

fn render(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
    depth: u8,
    callback: &RegisterValue,
    interface: &str,
) -> Result<(), InterpreterError> {
    state.interactions.begin_frame();
    state.composing = true;
    ContentCall {
        dex,
        resources,
        depth,
    }
    .invoke(state, callback, interface, None)?;
    let tree = std::mem::take(&mut state.tree)
        .finish()
        .ok_or(InterpreterError::ViewMissing)?;
    state.widgets.root = None;
    state.root_view = Some(tree);
    state.interactions.slots.finish()?;
    state.interactions.installed(callback, interface);
    state.restart = None;
    state.pending_slot = None;
    state.composing = false;
    Ok(())
}

pub(super) fn invoke(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
    depth: u8,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    opcode: u8,
) -> Result<Option<RegisterValue>, InterpreterError> {
    let owner = reference.declaring_class.as_str();
    let name = reference.name.as_str();
    let result = reference.return_type.as_str();
    let params = reference.parameter_types.as_slice();
    let is_static = matches!(
        opcode,
        super::OP_INVOKE_STATIC | super::OP_INVOKE_STATIC_RANGE
    );
    if let Some(handled) = interaction::invoke(dex, state, reference, args, is_static) {
        return handled;
    }
    let invalid = || unsupported(reference, opcode);
    if is_static
        && owner == "Landroidx/compose/runtime/internal/ComposableLambdaKt;"
        && name == "composableLambdaInstance"
        && params == ["I", "Z", OBJECT]
        && result == "Landroidx/compose/runtime/internal/ComposableLambda;"
        && let [Int(_), Int(_), callback @ Instance { .. }] = args
    {
        return Ok(Some(callback.clone()));
    }
    if !state.composing {
        return Err(invalid());
    }
    if owner == COMPOSER
        && matches!(
            name,
            "startRestartGroup" | "endRestartGroup" | "changed" | "changedInstance"
        )
    {
        return group_call(dex, state, reference, args, opcode);
    }
    let content = ContentCall {
        dex,
        resources,
        depth,
    };
    if is_static && result == "V" {
        if params == TEXT_ARGS || params == [STRING, COMPOSER, "I"] {
            let slot = if params == TEXT_ARGS { 21 } else { 1 };
            if let Some(RegisterValue::String(text)) = args.first()
                && matches!(args.get(slot), Some(Composer))
                && let Some(view) = ComposeBridge::direct_text_call(
                    owner,
                    true,
                    result,
                    params,
                    name,
                    Some(text),
                    true,
                )
                && state.tree.emit(view)
            {
                return Ok(None);
            }
            return Err(invalid());
        }
        let container = match (owner, name) {
            (COLUMN, "Column")
                if params == [MODIFIER, VERTICAL, ALIGN_H, FUNCTION3, COMPOSER, "I", "I"] =>
            {
                Some(Container::Column)
            }
            (ROW, "Row")
                if params == [MODIFIER, HORIZONTAL, ALIGN_V, FUNCTION3, COMPOSER, "I", "I"] =>
            {
                Some(Container::Row)
            }
            ("Landroidx/compose/material3/ButtonKt;", "Button")
                if params == BUTTON_ARGS && matches!(args.first(), Some(Instance { .. })) =>
            {
                Some(Container::Button(state.interactions.register(dex, args)))
            }
            _ => None,
        };
        if let Some(kind) = container {
            let [.., callback, Composer, Int(_), Int(_)] = args else {
                return Err(invalid());
            };
            content.invoke(state, callback, FUNCTION3, Some(kind))?;
            return Ok(None);
        }
    }

    // The Kotlin plugin inlines Column and Row. Follow the policy value through
    // move-result and Updater.set, rather than guessing from debug strings.
    let value = match (owner, name, is_static, result, args) {
        ("Landroidx/compose/ui/unit/Dp;", "constructor-impl", true, "F", [Int(bits)])
            if params == ["F"] =>
        {
            Int(*bits)
        }
        (
            "Landroidx/compose/foundation/layout/Arrangement;",
            "spacedBy-0680j_4",
            false,
            "Landroidx/compose/foundation/layout/Arrangement$HorizontalOrVertical;",
            [_, Int(bits)],
        ) if params == ["F"] => RegisterValue::Spacing(dp(*bits)?),
        (
            "Landroidx/compose/foundation/layout/PaddingKt;",
            "padding-3ABfNKs",
            true,
            MODIFIER,
            [base, Int(bits)],
        )
        | (
            "Landroidx/compose/foundation/layout/SizeKt;",
            "width-3ABfNKs" | "height-3ABfNKs" | "size-3ABfNKs",
            true,
            MODIFIER,
            [base, Int(bits)],
        ) if params == [MODIFIER, "F"] => {
            let value = dp(*bits)?;
            let mut applied = match base {
                Instance { class_name, .. }
                    if class_name == "Landroidx/compose/ui/Modifier$Companion;" =>
                {
                    LayoutParams {
                        width: LayoutDimension::WrapContent,
                        height: LayoutDimension::WrapContent,
                        padding: 0,
                    }
                }
                RegisterValue::Modifier(m) => m.clone(),
                _ => return Err(invalid()),
            };
            if name.starts_with("padding-") {
                applied.padding = (applied.padding + value).min(4096);
            } else {
                if !name.starts_with("height-") {
                    applied.width = LayoutDimension::Dp { value };
                }
                if !name.starts_with("width-") {
                    applied.height = LayoutDimension::Dp { value };
                }
            }
            RegisterValue::Modifier(applied)
        }
        (
            "Landroidx/compose/foundation/layout/SpacerKt;",
            "Spacer",
            true,
            "V",
            [RegisterValue::Modifier(m), Composer, Int(_)],
        ) if params == [MODIFIER, COMPOSER, "I"] && m.padding == 0 => {
            let size = |d: &LayoutDimension| match d {
                LayoutDimension::Dp { value } => *value,
                _ => 0,
            };
            if !state.tree.emit(BasicView::Spacer {
                width: size(&m.width),
                height: size(&m.height),
            }) {
                return Err(invalid());
            }
            return Ok(None);
        }
        (NODE, "getSetModifier", false, FUNCTION2, [_]) => RegisterValue::SetModifier,
        (
            UPDATER,
            "set-impl",
            true,
            "V",
            [
                Composer,
                RegisterValue::Modifier(m),
                RegisterValue::SetModifier,
            ],
        ) if state.tree.set_modifier(m.clone()) => return Ok(None),
        (
            UPDATER,
            "set-impl",
            true,
            "V",
            [
                Composer,
                Instance { class_name, .. },
                RegisterValue::SetModifier,
            ],
        ) if class_name == "Landroidx/compose/ui/Modifier$Companion;" => return Ok(None),
        (COLUMN, "columnMeasurePolicy", true, POLICY, [_, _, Composer, Int(_)])
            if params == [VERTICAL, ALIGN_H, COMPOSER, "I"] =>
        {
            RegisterValue::Policy(Container::Column, spacing(args)?)
        }
        (ROW, "rowMeasurePolicy", true, POLICY, [_, _, Composer, Int(_)])
            if params == [HORIZONTAL, ALIGN_V, COMPOSER, "I"] =>
        {
            RegisterValue::Policy(Container::Row, spacing(args)?)
        }
        (COMPOSER, "getSkipping", false, "Z", [Composer]) => Int(0),
        (COMPOSER, "getInserting", false, "Z", [Composer]) => Int(1),
        (COMPOSER, "getApplier", false, "Landroidx/compose/runtime/Applier;", [Composer])
        | (
            COMPOSER,
            "getCurrentCompositionLocalMap",
            false,
            "Landroidx/compose/runtime/CompositionLocalMap;",
            [Composer],
        ) => state.allocate(result),
        (COMPOSER, "startReusableNode", false, "V", [Composer]) if state.tree.start(None) => {
            state.interactions.slots.enter(state.site, Scope::Node)?;
            return Ok(None);
        }
        (COMPOSER, "createNode", false, "V", [Composer, RegisterValue::Constructor])
            if state.tree.create() =>
        {
            return Ok(None);
        }
        (COMPOSER, "endNode", false, "V", [Composer]) => {
            if state.interactions.slots.leave()? != Scope::Node || !state.tree.close(None) {
                return Err(invalid());
            }
            return Ok(None);
        }
        (COMPOSER, "rememberedValue", false, OBJECT, [Composer]) if params.is_empty() => {
            state.interactions.slots.read(state.site)?
        }
        ("Landroidx/compose/runtime/Composer$Companion;", "getEmpty", false, OBJECT, [_]) => {
            RegisterValue::EmptySlot
        }
        (
            COMPOSER,
            "startReplaceGroup" | "startReplaceableGroup",
            false,
            "V",
            [Composer, Int(key)],
        ) if params == ["I"] => {
            state
                .interactions
                .slots
                .enter(state.site, Scope::Replace(*key))?;
            return Ok(None);
        }
        (COMPOSER, "endReplaceGroup" | "endReplaceableGroup", false, "V", [Composer]) => {
            if !matches!(state.interactions.slots.leave()?, Scope::Replace(_)) {
                return Err(invalid());
            }
            return Ok(None);
        }
        (COMPOSER, "updateRememberedValue", false, "V", [Composer, value])
            if params == [OBJECT] =>
        {
            state.interactions.slots.update(value)?;
            return Ok(None);
        }
        (COMPOSER, "apply", false, "V", [Composer, _, RegisterValue::Property]) => {
            return Ok(None);
        }
        (NODE, "getConstructor", false, FUNCTION0, [_]) => RegisterValue::Constructor,
        (NODE, "getSetMeasurePolicy", false, FUNCTION2, [_]) => RegisterValue::SetPolicy,
        (
            NODE,
            "getSetCompositeKeyHash" | "getSetResolvedCompositionLocals",
            false,
            FUNCTION2,
            [_],
        ) => RegisterValue::Property,
        (UPDATER, "constructor-impl", true, COMPOSER, [Composer]) => Composer,
        (
            UPDATER,
            "set-impl",
            true,
            "V",
            [
                Composer,
                RegisterValue::Policy(kind, gap),
                RegisterValue::SetPolicy,
            ],
        ) if state.tree.set_policy(*kind, *gap) => return Ok(None),
        (UPDATER, "set-impl", true, "V", [Composer, _, RegisterValue::Property]) => {
            return Ok(None);
        }
        ("Landroidx/compose/runtime/ComposerKt;", "isTraceInProgress", true, "Z", []) => Int(0),
        (
            "Landroidx/compose/runtime/ComposerKt;",
            "sourceInformation",
            true,
            "V",
            [Composer, _],
        )
        | (
            "Landroidx/compose/runtime/ComposerKt;",
            "sourceInformationMarkerStart",
            true,
            "V",
            [Composer, Int(_), _],
        )
        | (
            "Landroidx/compose/runtime/ComposerKt;",
            "sourceInformationMarkerEnd",
            true,
            "V",
            [Composer],
        ) => return Ok(None),
        (
            "Landroidx/compose/runtime/ComposablesKt;",
            "getCurrentCompositeKeyHash",
            true,
            "I",
            [Composer, Int(_)],
        ) => Int(0),
        (
            "Landroidx/compose/ui/ComposedModifierKt;",
            "materializeModifier",
            true,
            MODIFIER,
            [Composer, modifier],
        ) => modifier.clone(),
        (
            "Landroidx/compose/foundation/layout/Arrangement;",
            "getStart",
            false,
            HORIZONTAL,
            [_],
        )
        | ("Landroidx/compose/foundation/layout/Arrangement;", "getTop", false, VERTICAL, [_])
        | ("Landroidx/compose/ui/Alignment$Companion;", "getStart", false, ALIGN_H, [_])
        | ("Landroidx/compose/ui/Alignment$Companion;", "getTop", false, ALIGN_V, [_]) => {
            state.allocate(result)
        }
        _ => return Err(invalid()),
    };
    Ok(Some(value))
}

// Some optimized builds still expose the ComposeView contract but rename
// Composer. Bind only the restart protocol proven by the erased Function2
// forwarder. All indices belong to this DEX and this composition.
pub(super) struct RestartBinding {
    owner: String,
    start: String,
    end: String,
    changed: String,
    scope: String,
}

impl RestartBinding {
    fn from_forwarder(dex: &DexFile, method: &DexMethod, interface: &str) -> Option<Self> {
        let code = method.code.as_ref()?;
        let words = &code.instructions;
        // cast composer, unbox changed flags, load the key, start the group,
        // track the scope, check change, ... forward to Function2, end group.
        let [
            cast,
            ty,
            number_cast,
            number,
            unbox,
            _,
            _,
            unboxed,
            load,
            _,
            start_op,
            start_id,
            _,
            track_op,
            track_id,
            _,
            changed_op,
            changed_id,
            _,
            ..,
        ] = words.as_slice()
        else {
            return None;
        };
        if code.ins_size != 3
            || *cast as u8 != 0x1f
            || cast >> 8 != code.registers_size.checked_sub(2)?
            || *number_cast as u8 != 0x1f
            || dex.type_descriptor_at(u32::from(*number))? != "Ljava/lang/Number;"
            || *unbox as u8 != 0x6e
            || *unboxed as u8 != 0x0a
            || *load as u8 != 0x52
            || [*start_op, *track_op, *changed_op]
                .iter()
                .any(|word| *word != 0x206e)
        {
            return None;
        }
        let owner = dex.type_descriptor_at(u32::from(*ty))?;
        let start = dex.method_reference(u32::from(*start_id))?;
        let changed = dex.method_reference(u32::from(*changed_id))?;
        let track = dex.method_reference(u32::from(*track_id))?;
        if start.declaring_class != owner
            || start.return_type != owner
            || start.parameter_types != ["I"]
            || changed.declaring_class != owner
            || changed.parameter_types != [OBJECT]
            || changed.return_type != "Z"
            || track.declaring_class != method.declaring_class
            || track.parameter_types != [owner]
            || track.return_type != "V"
        {
            return None;
        }
        let [
            ..,
            forward_op,
            forward_id,
            _,
            result,
            end_op,
            end_id,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
        ] = words.as_slice()
        else {
            return None;
        };
        let forward = dex.method_reference(u32::from(*forward_id))?;
        let end = dex.method_reference(u32::from(*end_id))?;
        if *forward_op != 0x3072
            || *result as u8 != 0x0c
            || *end_op != 0x106e
            || forward.declaring_class != interface
            || forward.name != method.name
            || forward.parameter_types != [OBJECT, OBJECT]
            || end.declaring_class != owner
            || !end.return_type.starts_with('L')
            || !end.parameter_types.is_empty()
        {
            return None;
        }
        let tracking = find_method(dex, &track.declaring_class, track, false)?
            .code
            .as_ref()?;
        let [flag, _, branch, _, scope_op, scope_id, ..] = tracking.instructions.as_slice() else {
            return None;
        };
        let scope = dex.method_reference(u32::from(*scope_id))?;
        if *flag as u8 != 0x55
            || *branch as u8 != 0x38
            || *scope_op != 0x106e
            || scope.declaring_class != owner
            || !scope.parameter_types.is_empty()
            || scope.return_type != end.return_type
        {
            return None;
        }
        Some(Self {
            owner: owner.into(),
            start: start.name.clone(),
            end: end.name.clone(),
            changed: changed.name.clone(),
            scope: scope.name.clone(),
        })
    }
}

pub(super) fn group_call(
    dex: &DexFile,
    state: &mut Execution,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    opcode: u8,
) -> Result<Option<RegisterValue>, InterpreterError> {
    let owner = reference.declaring_class.as_str();
    let name = reference.name.as_str();
    let params = reference.parameter_types.as_slice();
    let result = reference.return_type.as_str();
    let binding = state.restart.as_ref().filter(|b| b.owner == owner);
    let named = owner == COMPOSER;
    let invalid = || unsupported(reference, opcode);
    if !state.composing || !(named || binding.is_some()) {
        return Err(invalid());
    }
    if (named && name == "startRestartGroup" || binding.is_some_and(|b| b.start == name))
        && params == ["I"]
        && result == owner
        && let [Composer, Int(key)] = args
    {
        state
            .interactions
            .slots
            .enter(state.site, Scope::Restart(*key))?;
        return Ok(Some(Composer));
    }
    if (named && name == "endRestartGroup" || binding.is_some_and(|b| b.end == name))
        && params.is_empty()
        && result.starts_with('L')
    {
        if !matches!(state.interactions.slots.leave()?, Scope::Restart(_)) {
            return Err(invalid());
        }
        return Ok(Some(Int(0)));
    }
    if binding.is_some_and(|b| b.scope == name) && params.is_empty() && result.starts_with('L') {
        // No tracked recomposition scopes exist on a single initial pass.
        return Ok(Some(Int(0)));
    }
    if binding.is_some()
        && let Some(code) = find_method(dex, owner, reference, false).and_then(|m| m.code.as_ref())
    {
        let words = &code.instructions;
        // The optimized changed(Object) and changedInstance/changed(Boolean)
        // overloads share the same slot reader and writer. Require the pair
        // referenced by the validated forwarder before treating a call as changed.
        if result == "Z"
            && (params == [OBJECT] || params == ["Z"])
            && let Some(binding) = binding
            && let Some(changed) = dex
                .find_class(owner)
                .and_then(|class| {
                    class.methods.iter().find(|m| {
                        m.name == binding.changed
                            && dex.method_reference(m.method_index).is_some_and(|r| {
                                r.parameter_types == [OBJECT] && r.return_type == "Z"
                            })
                    })
                })
                .and_then(|m| m.code.as_ref())
            && let [
                0x106e,
                read,
                _,
                0x000c,
                0x2071,
                _,
                _,
                0x000a,
                _,
                _,
                0x206e,
                write,
                ..,
            ] = changed.instructions.as_slice()
            && words.first() == Some(&0x106e)
            && words.get(1) == Some(read)
        {
            let store_pc = if params == ["Z"] {
                words.len().saturating_sub(5)
            } else {
                6
            };
            if words.get(store_pc) == Some(&0x206e)
                && words.get(store_pc + 1) == Some(write)
                && words
                    .get(store_pc + 3)
                    .is_some_and(|word| word >> 12 == 1 && *word as u8 == 0x12)
            {
                return Ok(Some(Int(1)));
            }
        }
        // The empty sentinel is loaded from a real static field in the slot
        // reader. Tie the paired write to the caller and exact method index.
        if result == OBJECT
            && params.is_empty()
            && let [inserting, _, empty, field, branch, ..] = words.as_slice()
            && *inserting as u8 == 0x55
            && *empty as u8 == 0x62
            && *branch as u8 == 0x38
            && let Some(caller) = dex.method_reference(state.site.index)
            && let Some(factory) = find_method(dex, &caller.declaring_class, caller, true)
                .and_then(|m| m.code.as_ref())
            && let Some(
                [
                    read,
                    _,
                    _,
                    moved,
                    sget,
                    other,
                    _,
                    cond,
                    _,
                    new,
                    _,
                    constructor,
                    _,
                    _,
                    update,
                    write,
                    _,
                ],
            ) = factory.instructions.get(state.site.pc..state.site.pc + 17)
            && *read == 0x106e
            && *moved as u8 == 0x0c
            && *sget as u8 == 0x62
            && other == field
            && *cond as u8 == 0x33
            && *new as u8 == 0x22
            && *constructor == 0x4070
            && *update == 0x206e
            && dex.method_reference(u32::from(*write)).is_some_and(|r| {
                r.declaring_class == owner && r.return_type == "V" && r.parameter_types == [OBJECT]
            })
        {
            state
                .statics
                .insert(u32::from(*field), RegisterValue::EmptySlot);
            state.pending_slot = Some(u32::from(*write));
            return Ok(Some(RegisterValue::EmptySlot));
        }
        if state
            .pending_slot
            .is_some_and(|idx| dex.method_reference(idx) == Some(reference))
            && matches!(args, [Composer, Instance { .. }])
        {
            state.pending_slot = None;
            return Ok(None);
        }
    }
    if named && result == "Z" && params.len() == 1 {
        let ty = params[0].as_str();
        let key = match (name, ty, args) {
            ("changed" | "changedInstance", OBJECT, [Composer, key]) => key,
            ("changed", "I" | "Z" | "S" | "C" | "B" | "F", [Composer, key @ Int(_)]) => key,
            (
                "changed",
                "J" | "D",
                [
                    Composer,
                    key @ RegisterValue::Wide(_),
                    RegisterValue::WideHigh,
                ],
            ) => key,
            _ => return Err(invalid()),
        };
        return Ok(Some(Int(i32::from(
            state.interactions.slots.changed(state.site, ty, key)?,
        ))));
    }
    if binding.is_some_and(|b| b.changed == name) && result == "Z" && params.len() == 1 {
        return Ok(Some(Int(1)));
    }
    Err(invalid())
}

// A snapshot state getter reads a record, asks SnapshotKt for the current
// version and returns its value. On the initial pass only the record actually
// installed by the constructor is available. Do not invent missing fields.
pub(super) fn initial_value(
    dex: &DexFile,
    state: &Execution,
    owner: &str,
    id: usize,
    reference: &DexMethodReference,
) -> Option<RegisterValue> {
    let class = dex.find_class(owner)?;
    let setter = class.find_method("setValue")?;
    let setter = dex.method_reference(setter.method_index)?;
    if setter.parameter_types != [OBJECT] || setter.return_type != "V" {
        return None;
    }
    let code = find_method(dex, owner, reference, false)?.code.as_ref()?;
    let [
        0x1054,
        record,
        0x2071,
        read,
        0x0010,
        0x000c,
        0x001f,
        ty,
        0x0054,
        value,
        0x0011,
    ] = code.instructions.as_slice()
    else {
        return None;
    };
    let read = dex.method_reference(u32::from(*read))?;
    let record_type = dex.type_descriptor_at(u32::from(*ty))?;
    if read.parameter_types.len() != 2
        || read.return_type != read.parameter_types[0]
        || !dex.is_subtype(record_type, &read.return_type)
        || !dex.is_subtype(owner, &read.parameter_types[1])
    {
        return None;
    }
    let Instance {
        class_name,
        id: record_id,
    } = state.objects[id].fields.get(&u32::from(*record))?
    else {
        return None;
    };
    if class_name != record_type
        || dex.field_reference(u32::from(*value))?.declaring_class != record_type
    {
        return None;
    }
    state.objects[*record_id]
        .fields
        .get(&u32::from(*value))
        .cloned()
}

// Recognize the View -> generateSequence -> mapNotNull -> firstOrNull
// lookup by its actual calls and final cast, including optimized builds.
pub(super) fn is_view_tree_lookup(dex: &DexFile, code: &super::DexCode, owner: &str) -> bool {
    let w = &code.instructions;
    if w.len() != 24
        || code.ins_size != 1
        || code.registers_size != 2
        || w[0] != 0x001a
        || w[2] != 0x2071
        || w[5] != 0x0062
        || w[7] != 0x2071
        || w[10] != 0x010c
        || w[11] != 0x0062
        || w[13] != 0x2071
        || w[16] != 0x010c
        || w[17] != 0x1071
        || w[20] != 0x010c
        || w[21] != 0x011f
        || w[23] != 0x0111
    {
        return false;
    }
    let method = |pc: usize| dex.method_reference(u32::from(w[pc + 1]));
    let (Some(start), Some(map), Some(first)) = (method(7), method(13), method(17)) else {
        return false;
    };
    dex.type_descriptor_at(u32::from(w[22])) == Some(owner)
        && start.declaring_class == map.declaring_class
        && start.declaring_class == first.declaring_class
        && start.parameter_types.len() == 2
        && start.parameter_types[0] == OBJECT
        && map.parameter_types
            == [
                start.return_type.as_str(),
                start.parameter_types[1].as_str(),
            ]
        && first.parameter_types == [map.return_type.as_str()]
        && first.return_type == OBJECT
}
