use std::collections::{HashMap, HashSet};

use cranelift::{
    codegen::ir::{
        Block, InstBuilder,
        types::{F64, I64},
    },
    frontend::FunctionBuilder,
};
use ecow::EcoString;

use crate::{
    Input, ListId, Ptr, ScratchBlock, ScratchObject,
    data_types::{ID_BOOL, ID_NUMBER, ID_STRING},
    input_primitives::{CompObj, CompStr, ScratchValue},
    runtime::CustomBlockId,
    variable_storage::{VarStore, VariableSlot},
};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq)]
pub struct CallSiteInfo {
    pub at_site: Effects,
    pub arguments: Vec<VariableWrite>,
}

impl CallSiteInfo {
    pub fn merge(&mut self, other: &Self, var_type: &dyn Fn(Ptr) -> VariableWrite) {
        self.at_site.merge(&other.at_site, var_type);

        // This assumes both have same no. of arguments.
        // If Scratch ever gets variadic arguments, something to look out for.
        for (slf, othr) in self.arguments.iter_mut().zip(other.arguments.iter()) {
            *slf = slf.merge(*othr);
        }
    }

    pub fn sequence(&mut self, effects: &Self, var_type: &dyn Fn(Ptr) -> VariableWrite) {
        self.at_site.sequence(&effects.at_site, var_type);
        self.arguments.clone_from(&effects.arguments);
    }
}

#[derive(PartialEq, Eq, Debug, Default, Clone, Copy)]
pub enum VarTypeChecked {
    Number,
    Bool,
    String,
    #[default]
    Object,
}

impl VarTypeChecked {
    pub fn get_id(self) -> Option<i64> {
        match self {
            Self::Number => Some(ID_NUMBER),
            Self::Bool => Some(ID_BOOL),
            Self::String => Some(ID_STRING),
            Self::Object => None,
        }
    }

    /// Intersects two types: equal types stay, otherwise `Object`.
    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        if self == other { self } else { Self::Object }
    }

    pub fn size_bytes(&self) -> usize {
        match self {
            VarTypeChecked::Number => size_of::<f64>(),
            VarTypeChecked::Bool => size_of::<i64>(),
            VarTypeChecked::String => size_of::<EcoString>(),
            VarTypeChecked::Object => size_of::<ScratchObject>(),
        }
    }

    pub fn default_value(&self) -> Input {
        match self {
            VarTypeChecked::Number => ScratchObject::Number(0.0),
            VarTypeChecked::Bool => ScratchObject::Bool(false),
            VarTypeChecked::String | VarTypeChecked::Object => {
                ScratchObject::String(EcoString::new())
            }
        }
        .into()
    }
}

impl From<VarType> for VarTypeChecked {
    fn from(value: VarType) -> Self {
        match value {
            VarType::Number => Self::Number,
            VarType::Bool => Self::Bool,
            VarType::String => Self::String,
        }
    }
}

impl From<Option<VarType>> for VarTypeChecked {
    fn from(value: Option<VarType>) -> Self {
        match value {
            Some(n) => n.into(),
            None => Self::Object,
        }
    }
}

impl From<VarTypeChecked> for Option<VarType> {
    fn from(val: VarTypeChecked) -> Self {
        Some(match val {
            VarTypeChecked::Number => VarType::Number,
            VarTypeChecked::Bool => VarType::Bool,
            VarTypeChecked::String => VarType::String,
            VarTypeChecked::Object => return None,
        })
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum VarType {
    Number,
    Bool,
    String,
}

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct SkipFlags: u8 {
        const NAN = 1;
        const UTF16 = 1 << 1;
    }
}

impl SkipFlags {
    pub fn new(skip_nan: bool, skip_utf16: bool) -> Self {
        let mut flags = SkipFlags::empty();
        if skip_nan {
            flags |= SkipFlags::NAN;
        }
        if skip_utf16 {
            flags |= SkipFlags::UTF16;
        }
        flags
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariableWrite {
    pub ty: VarTypeChecked,
    pub skip: SkipFlags,
    pub direct: bool,
}

impl Default for VariableWrite {
    fn default() -> Self {
        Self::new(VarTypeChecked::Object, SkipFlags::empty())
    }
}

impl VariableWrite {
    pub fn new(ty: VarTypeChecked, skip: SkipFlags) -> Self {
        Self {
            ty,
            skip,
            direct: true,
        }
    }

    pub fn new_no_skip(ty: VarTypeChecked) -> Self {
        Self::new(ty, SkipFlags::empty())
    }

    pub fn new_from_object(obj: &ScratchObject) -> Self {
        Self::new(obj.get_type().into(), obj.get_skip())
    }

    pub fn merge(self, other: Self) -> Self {
        if self.ty == other.ty {
            Self {
                ty: self.ty,
                skip: self.skip & other.skip,
                direct: self.direct || other.direct,
            }
        } else {
            Self::default()
        }
    }
}

impl From<VariableWrite> for VarTypeChecked {
    fn from(val: VariableWrite) -> Self {
        val.ty
    }
}

impl From<VariableWrite> for Option<VarType> {
    fn from(val: VariableWrite) -> Self {
        val.ty.into()
    }
}

impl From<VariableSlot> for VariableWrite {
    fn from(val: VariableSlot) -> Self {
        let ty = match val.val {
            ScratchValue::Num(_) => VarTypeChecked::Number,
            ScratchValue::Bool(_) => VarTypeChecked::Bool,
            ScratchValue::String(_) => VarTypeChecked::String,
            ScratchValue::Object(_) => VarTypeChecked::Object,
        };
        Self {
            ty,
            skip: val.skip,
            direct: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Effects {
    pub reads: HashSet<Ptr>,
    pub writes: HashMap<Ptr, VariableWrite>,
    /// Every variable write seen while building these effects, merged by
    /// type. Unlike `writes`, earlier writes survive being overwritten, so a
    /// variable's global type can be inferred.
    pub all_writes: HashMap<Ptr, VariableWrite>,

    pub list_reads: HashSet<ListId>,
    /// Types of the items written to each list
    pub list_writes: HashMap<ListId, VariableWrite>,
    /// Writes that add no new item types, such as `list.clear()`
    pub list_untyped_writes: HashSet<ListId>,

    pub is_unknown: bool,
    pub yields: bool,

    pub may_not_happen: bool,
}

impl PartialEq for Effects {
    fn eq(&self, other: &Self) -> bool {
        if self.is_unknown && other.is_unknown {
            return true;
        }
        self.yields == other.yields
            && self.is_unknown == other.is_unknown
            && self.may_not_happen == other.may_not_happen
            && self.reads == other.reads
            && self.writes == other.writes
            && self.all_writes == other.all_writes
            && self.list_reads == other.list_reads
            && self.list_writes == other.list_writes
            && self.list_untyped_writes == other.list_untyped_writes
    }
}

impl Effects {
    pub fn new() -> Self {
        Effects {
            reads: HashSet::new(),
            writes: HashMap::new(),
            all_writes: HashMap::new(),
            list_reads: HashSet::new(),
            list_writes: HashMap::new(),
            list_untyped_writes: HashSet::new(),
            is_unknown: false,
            yields: false,
            may_not_happen: false,
        }
    }

    /// An [`Effects`] that represents that *anything* could happen.
    ///
    /// For example, if you do a screen refresh, the variables could change to
    /// *anything* during that time (impossible to analyze),
    /// so we use `unknown` to represent that.
    pub fn unknown() -> Self {
        Effects {
            is_unknown: true,
            ..Self::new()
        }
    }

    pub fn that_yields() -> Self {
        Effects {
            yields: true,
            ..Self::unknown()
        }
    }

    pub fn with_write(ptr: Ptr, ty: VariableWrite) -> Self {
        let mut effects = Effects::new();
        effects.writes = HashMap::from([(ptr, ty)]);
        effects.all_writes = HashMap::from([(ptr, ty)]);
        effects
    }

    pub fn with_read(ptr: Ptr) -> Self {
        let mut effects = Effects::new();
        effects.reads = HashSet::from([ptr]);
        effects
    }

    pub fn with_list_write(list: ListId, ty: VariableWrite) -> Self {
        let mut effects = Effects::new();
        effects.list_writes = HashMap::from([(list, ty)]);
        effects
    }

    pub fn with_list_read(list: ListId) -> Self {
        let mut effects = Effects::new();
        effects.list_reads = HashSet::from([list]);
        effects
    }

    pub fn with_list_untyped_write(list: ListId) -> Self {
        let mut effects = Effects::new();
        effects.list_untyped_writes = HashSet::from([list]);
        effects
    }

    pub fn sequence(&mut self, other: &Effects, var_type: &dyn Fn(Ptr) -> VariableWrite) {
        if other.may_not_happen {
            self.merge(other, var_type);
            return;
        }

        self.union_common(other);

        for (ptr, new_write) in &other.writes {
            let write = if self
                .writes
                .get(ptr)
                .is_some_and(|old| old.direct && !new_write.direct)
            {
                let mut w = *new_write;
                w.direct = true; // Can't downgrade a write so upgrade it back
                w
            } else {
                *new_write
            };
            self.writes.insert(*ptr, write);
        }
    }

    pub fn then(mut self, other: &Effects, var_type: &dyn Fn(Ptr) -> VariableWrite) -> Self {
        self.sequence(other, var_type);
        self
    }

    /// Combines everything that works the same way in `sequence` and `merge`.
    fn union_common(&mut self, other: &Effects) {
        if other.is_unknown {
            self.is_unknown = true;
        }
        if other.yields {
            self.yields = true;
        }

        self.reads.extend(other.reads.iter().copied());
        self.list_reads.extend(other.list_reads.iter().copied());
        self.list_untyped_writes
            .extend(other.list_untyped_writes.iter().copied());

        // Like list writes: accumulate types instead of replacing them.
        for (ptr, new_write) in &other.all_writes {
            self.all_writes
                .entry(*ptr)
                .and_modify(|old| *old = old.merge(*new_write))
                .or_insert(*new_write);
        }

        // A list write doesn't replace the previous type, so only divergent
        // writes downgrade to `Object`.
        for (list, new_write) in &other.list_writes {
            self.list_writes
                .entry(*list)
                .and_modify(|old| *old = old.merge(*new_write))
                .or_insert(*new_write);
        }
    }

    pub fn merge(&mut self, other: &Effects, var_type: &dyn Fn(Ptr) -> VariableWrite) {
        self.union_common(other);

        // There are two scenarios we may be dealing with
        //
        //  1) other.may_not_happen:
        //
        //     [PreviousState(var_type)]
        //           │
        //           ▼
        //        [self]
        //        │    │
        //        │  [other]
        //        │    │
        //        ▼    ▼
        //     ┌──────────────┐
        //     │    Result    │
        //     └──────────────┘
        //
        //  2) !other.may_not_happen:
        //
        //     [PreviousState(var_type)]
        //        │        │
        //        ▼        ▼
        //      [self]  [other]
        //        │        │
        //        ▼        ▼
        //     ┌──────────────┐
        //     │    Result    │
        //     └──────────────┘

        // 1. Process keys that exist in BOTH branches
        for (ptr, ty) in &mut self.writes {
            if let Some(other_ty) = other.writes.get(ptr) {
                *ty = ty.merge(*other_ty);
            } else if !other.may_not_happen {
                // Written in `self`, but missing in guaranteed `other` path
                *ty = ty.merge(var_type(*ptr));
            }
        }

        // 2. Process keys that exist ONLY in `other`
        for (ptr, var) in &other.writes {
            if !self.writes.contains_key(ptr) {
                let old_var = var_type(*ptr);
                self.writes.insert(*ptr, var.merge(old_var));
            }
        }
    }

    pub fn or(mut self, other: &Effects, var_type: &dyn Fn(Ptr) -> VariableWrite) -> Self {
        self.merge(other, var_type);
        self
    }

    pub fn is_fully_direct(&self) -> bool {
        !self.writes.values().any(|ty| !ty.direct)
    }

    pub fn create_params(
        &self,
        builder: &mut FunctionBuilder,
        block: Block,
        vars: &dyn VarStore,
    ) -> Vec<(Ptr, VariableSlot)> {
        let mut param_values = Vec::new();

        let izero = (!vars.uses_block_params()).then(|| builder.ins().iconst(I64, 0));
        let fzero = (!vars.uses_block_params()).then(|| builder.ins().f64const(0.0));

        for (ptr, ty) in &self.writes {
            let original = vars.get_type(*ptr);
            if !ty.direct {
                continue;
            }

            let skip = ty.skip & original.skip;
            let ty = if original.ty == ty.ty {
                VariableWrite {
                    ty: ty.ty,
                    skip,
                    direct: original.direct,
                }
            } else {
                // Downgrade if it diverges
                VariableWrite::default()
            };

            match ty.ty {
                VarTypeChecked::Number => {
                    let value = fzero.unwrap_or_else(|| builder.append_block_param(block, F64));
                    param_values.push((*ptr, VariableSlot::new(ScratchValue::Num(value), skip)));
                }
                VarTypeChecked::Bool => {
                    let value = izero.unwrap_or_else(|| builder.append_block_param(block, I64));
                    param_values.push((*ptr, VariableSlot::new(ScratchValue::Bool(value), skip)));
                }
                VarTypeChecked::String => {
                    let string = [
                        izero.unwrap_or_else(|| builder.append_block_param(block, I64)),
                        izero.unwrap_or_else(|| builder.append_block_param(block, I64)),
                    ];
                    param_values.push((
                        *ptr,
                        VariableSlot::new(ScratchValue::String(CompStr(string)), skip),
                    ));
                }
                VarTypeChecked::Object => {
                    let obj = [
                        izero.unwrap_or_else(|| builder.append_block_param(block, I64)),
                        izero.unwrap_or_else(|| builder.append_block_param(block, I64)),
                        izero.unwrap_or_else(|| builder.append_block_param(block, I64)),
                    ];
                    param_values.push((
                        *ptr,
                        VariableSlot::new(ScratchValue::Object(CompObj(obj)), skip),
                    ));
                }
            }
        }

        param_values
    }

    pub fn preview_params(&self, vars: &dyn VarStore) -> Vec<(Ptr, VariableWrite)> {
        let mut param_values = Vec::new();

        for (ptr, ty) in &self.writes {
            let original = vars.get_type(*ptr);
            if !ty.direct {
                continue;
            }

            let skip = ty.skip & original.skip;
            let ty = if original.ty == ty.ty {
                VariableWrite {
                    ty: ty.ty,
                    skip,
                    direct: original.direct,
                }
            } else {
                // Downgrade if it diverges
                VariableWrite::default()
            };
            param_values.push((*ptr, ty));
        }

        param_values
    }

    pub fn set_direct(&mut self, direct: bool) {
        for w in self.writes.values_mut() {
            w.direct = direct;
        }
    }
}

pub trait CheckEffects {
    fn effects(
        &self,
        block_eff: &impl Fn(CustomBlockId) -> Effects,
        var_ty: &dyn Fn(Ptr) -> VariableWrite,
        local_ty: &dyn Fn(usize) -> VariableWrite,
        throw_early_ret: &mut dyn FnMut(Effects),
        throw_call_func: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
        args_list: &dyn Fn(usize) -> VariableWrite,
        list_ty: &dyn Fn(ListId) -> VariableWrite,
    ) -> Effects;
}

impl CheckEffects for ScratchBlock {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects,
        v: &dyn Fn(Ptr) -> VariableWrite,
        lc: &dyn Fn(usize) -> VariableWrite,
        e: &mut dyn FnMut(Effects),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
        args: &dyn Fn(usize) -> VariableWrite,
        li: &dyn Fn(ListId) -> VariableWrite,
    ) -> Effects {
        match self {
            ScratchBlock::VarSet(ptr, input) => input.effects(c, v, lc, e, f, args, li).then(
                &Effects::with_write(*ptr, input.expected_type(&v, &lc, &li, &args)),
                v,
            ),
            ScratchBlock::VarChange(ptr, input) => {
                let increment = Effects::with_write(
                    *ptr,
                    VariableWrite::new(VarTypeChecked::Number, SkipFlags::NAN),
                );
                input.effects(c, v, lc, e, f, args, li).then(&increment, v)
            }
            ScratchBlock::VarRead(ptr) => Effects::with_read(*ptr),
            ScratchBlock::MotionGoToXY(a, b)
            | ScratchBlock::OpAdd(a, b)
            | ScratchBlock::OpSub(a, b)
            | ScratchBlock::OpMul(a, b)
            | ScratchBlock::OpDiv(a, b)
            | ScratchBlock::OpStrJoin(a, b)
            | ScratchBlock::OpMod(a, b)
            | ScratchBlock::OpRandom(a, b)
            | ScratchBlock::OpStrLetterOf(a, b)
            | ScratchBlock::OpStrContains(a, b)
            | ScratchBlock::OpAnd(a, b)
            | ScratchBlock::OpCmp(a, b, _)
            | ScratchBlock::OpOr(a, b) => a
                .effects(c, v, lc, e, f, args, li)
                .then(&b.effects(c, v, lc, e, f, args, li), v),

            ScratchBlock::MotionChangeX(input)
            | ScratchBlock::MotionChangeY(input)
            | ScratchBlock::MotionSetX(input)
            | ScratchBlock::MotionSetY(input)
            | ScratchBlock::MotionMoveSteps(input)
            | ScratchBlock::MotionSetDirection(input)
            | ScratchBlock::MotionTurnCcw(input)
            | ScratchBlock::MotionTurnCw(input)
            | ScratchBlock::LogPrint(input)
            | ScratchBlock::OpRound(input)
            | ScratchBlock::OpStrLen(input)
            | ScratchBlock::OpNot(input)
            | ScratchBlock::OpFloor(input)
            | ScratchBlock::OpCeil(input)
            | ScratchBlock::OpAbs(input)
            | ScratchBlock::OpSqrt(input)
            | ScratchBlock::OpLn(input)
            | ScratchBlock::OpLog(input)
            | ScratchBlock::OpExp(input)
            | ScratchBlock::OpExp10(input)
            | ScratchBlock::OpSin(input)
            | ScratchBlock::OpCos(input)
            | ScratchBlock::OpTan(input)
            | ScratchBlock::OpAsin(input)
            | ScratchBlock::OpAcos(input)
            | ScratchBlock::OpAtan(input) => input.effects(c, v, lc, e, f, args, li),

            ScratchBlock::ControlRepeatUntil(input, blocks)
            | ScratchBlock::ControlRepeat(input, blocks)
            | ScratchBlock::ControlIf(input, blocks) => {
                let mut final_effects = input
                    .effects(c, v, lc, e, f, args, li)
                    .then(&blocks.effects(c, v, lc, e, f, args, li), v);
                // Setting input.effects to may_not_happen is fine,
                // since input would be read-only and this only affects writes
                final_effects.may_not_happen = true;
                final_effects
            }
            ScratchBlock::LocalsWith(inputs, blocks) => {
                let mut input_effects: Option<Effects> = None;
                for i in inputs {
                    let e = i.effects(c, v, lc, e, f, args, li);
                    if let Some(eff) = &mut input_effects {
                        eff.sequence(&e, v);
                    } else {
                        input_effects = Some(e);
                    }
                }

                input_effects.unwrap_or(Effects::new()).then(
                    &blocks.effects(
                        c,
                        v,
                        &|loc| {
                            inputs
                                .get(loc)
                                .map(|n| n.expected_type(&v, &lc, &li, &args))
                                .unwrap_or_default()
                        },
                        e,
                        f,
                        args,
                        li,
                    ),
                    v,
                )
            }
            ScratchBlock::ControlForever(blocks) => {
                // It's guaranteed to run at least once
                blocks.effects(c, v, lc, e, f, args, li)
            }
            ScratchBlock::ControlIfElse(input, b1, b2) => {
                let b1 = b1.effects(c, v, lc, e, f, args, li);
                let b2 = b2.effects(c, v, lc, e, f, args, li);
                input
                    .effects(c, v, lc, e, f, args, li)
                    .then(&b1.or(&b2, v), v)
            }

            ScratchBlock::ControlStopThisScript => {
                // Propagate early-return upwards
                e(Effects::new());
                Effects::new()
            }

            ScratchBlock::FunctionCallNoScreenRefresh(id, call_args) => {
                let call_site = CallSiteInfo {
                    at_site: Effects::new(),
                    arguments: call_args
                        .iter()
                        .map(|arg| arg.expected_type(&v, &lc, &li, &args))
                        .collect(),
                };
                f(*id, call_site);
                let mut code_eff = c(*id);
                code_eff.set_direct(false);
                call_args
                    .effects(c, v, lc, e, f, args, li)
                    .then(&code_eff, v)
            }
            // Screen refresh blocks could yield
            ScratchBlock::FunctionCallScreenRefresh(id, call_args) => {
                let call_site = CallSiteInfo {
                    at_site: Effects::new(),
                    arguments: call_args
                        .iter()
                        .map(|arg| arg.expected_type(&v, &lc, &li, &args))
                        .collect(),
                };
                f(*id, call_site);
                call_args
                    .effects(c, v, lc, e, f, args, li)
                    .then(&Effects::that_yields(), v)
            }
            ScratchBlock::ScreenRefresh => Effects::that_yields(),
            ScratchBlock::ControlWaitUntil(i) => i
                .effects(c, v, lc, e, f, args, li)
                .then(&Effects::that_yields(), v),

            ScratchBlock::ListClear(list) => Effects::with_list_untyped_write(*list),
            ScratchBlock::ListPush(list, i) => {
                Effects::with_list_write(*list, i.expected_type(&v, &lc, &li, &args))
            }
            ScratchBlock::ListAsValue(list) | ScratchBlock::ListLength(list) => {
                Effects::with_list_read(*list)
            }
            ScratchBlock::ListContains(list, input)
            | ScratchBlock::ListIndexOf(list, input)
            | ScratchBlock::ListRead(list, input) => input
                .effects(c, v, lc, e, f, args, li)
                .then(&Effects::with_list_read(*list), v),

            ScratchBlock::FunctionGetArg(_)
            | ScratchBlock::LooksSetShown(_)
            | ScratchBlock::MotionGetX
            | ScratchBlock::MotionGetY
            | ScratchBlock::SensingMouseX
            | ScratchBlock::SensingMouseY
            | ScratchBlock::MotionSetRotationStyle(_)
            | ScratchBlock::MotionGetDirection
            | ScratchBlock::LocalsGet(_)
            | ScratchBlock::SensingMouseDown
            | ScratchBlock::SensingDaysSince2000 => Effects::new(),
        }
    }
}

impl<T: CheckEffects> CheckEffects for Vec<T> {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects,
        v: &dyn Fn(Ptr) -> VariableWrite,
        l: &dyn Fn(usize) -> VariableWrite,
        e: &mut dyn FnMut(Effects),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
        args: &dyn Fn(usize) -> VariableWrite,
        li: &dyn Fn(ListId) -> VariableWrite,
    ) -> Effects {
        self.as_slice().effects(c, v, l, e, f, args, li)
    }
}

impl<T: CheckEffects> CheckEffects for &[T] {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects,
        v: &dyn Fn(Ptr) -> VariableWrite,
        l: &dyn Fn(usize) -> VariableWrite,
        e: &mut dyn FnMut(Effects),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
        args: &dyn Fn(usize) -> VariableWrite,
        li: &dyn Fn(ListId) -> VariableWrite,
    ) -> Effects {
        let mut effects = Effects::new();
        for item in *self {
            let e2 = effects.clone();
            let var_ty = &|var| {
                // Check if variable has been written to within this scope.
                // If not (unwrap_or_else), check globally outside of the scope.
                e2.writes.get(&var).copied().unwrap_or_else(|| v(var))
            };
            let other = item.effects(
                c,
                var_ty,
                l,
                &mut |thrown_effect| {
                    // If a function returns early, the thrown effect is propagated.
                    e(effects.clone().then(&thrown_effect, var_ty));
                },
                &mut |id, thrown| {
                    f(
                        id,
                        CallSiteInfo {
                            at_site: effects.clone().then(&thrown.at_site, var_ty),
                            arguments: thrown.arguments,
                        },
                    );
                },
                args,
                li,
            );
            effects.sequence(&other, var_ty);
        }
        debug_assert!(
            !effects.may_not_happen,
            "Effects of a block list should not be may_not_happen"
        );
        effects
    }
}

impl CheckEffects for Input {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects,
        v: &dyn Fn(Ptr) -> VariableWrite,
        l: &dyn Fn(usize) -> VariableWrite,
        e: &mut dyn FnMut(Effects),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
        args: &dyn Fn(usize) -> VariableWrite,
        li: &dyn Fn(ListId) -> VariableWrite,
    ) -> Effects {
        match self {
            Input::Block(block) => block.effects(c, v, l, e, f, args, li),
            Input::Obj(_) => Effects::new(),
        }
    }
}

impl CheckEffects for &Input {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects,
        v: &dyn Fn(Ptr) -> VariableWrite,
        l: &dyn Fn(usize) -> VariableWrite,
        e: &mut dyn FnMut(Effects),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
        args: &dyn Fn(usize) -> VariableWrite,
        li: &dyn Fn(ListId) -> VariableWrite,
    ) -> Effects {
        match self {
            Input::Block(block) => block.effects(c, v, l, e, f, args, li),
            Input::Obj(_) => Effects::new(),
        }
    }
}

pub fn analyze(
    code: &impl CheckEffects,
    block_eff: &impl Fn(CustomBlockId) -> Effects,
    var_ty: &dyn Fn(Ptr) -> VariableWrite,
    throw_call_func: &mut dyn FnMut(CustomBlockId, CallSiteInfo),
    args: &dyn Fn(usize) -> VariableWrite,
    list_ty: &dyn Fn(ListId) -> VariableWrite,
) -> Effects {
    let mut other_eff: Option<Effects> = None;
    let mut effects = code.effects(
        block_eff,
        var_ty,
        &|_| VariableWrite::default(),
        &mut |e| {
            if let Some(other) = &mut other_eff {
                other.merge(&e, var_ty);
            } else {
                other_eff = Some(e);
            }
        },
        throw_call_func,
        args,
        list_ty,
    );
    if let Some(other_eff) = other_eff {
        effects.merge(&other_eff, var_ty);
    }
    effects
}
