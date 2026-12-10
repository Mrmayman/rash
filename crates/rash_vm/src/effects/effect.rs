use std::collections::{HashMap, HashSet};

use cranelift::{
    codegen::ir::{
        Block, InstBuilder,
        types::{F64, I64},
    },
    frontend::FunctionBuilder,
};

use crate::{
    ListId, Ptr, ScratchObject,
    effects::{TypeLattice, VarType, VarTypeChecked},
    input_primitives::{CompObj, CompStr, ScratchValue},
    variable_storage::{VarStore, VariableSlot},
};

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
pub struct VariableWrite<T: TypeLattice = VarTypeChecked> {
    pub ty: T,
    pub skip: SkipFlags,
    pub direct: bool,
}

impl<T: TypeLattice> Default for VariableWrite<T> {
    fn default() -> Self {
        Self::new(T::OBJECT, SkipFlags::empty())
    }
}

impl<T: TypeLattice> VariableWrite<T> {
    pub fn new(ty: T, skip: SkipFlags) -> Self {
        Self {
            ty,
            skip,
            direct: true,
        }
    }

    pub fn new_no_skip(ty: T) -> Self {
        Self::new(ty, SkipFlags::empty())
    }

    pub fn unknown() -> Self {
        Self {
            ty: T::UNKNOWN,
            skip: if T::UNKNOWN.is_unknown() {
                SkipFlags::all()
            } else {
                SkipFlags::empty()
            },
            direct: true,
        }
    }

    pub fn new_from_object(obj: &ScratchObject) -> Self {
        Self::new(T::from_var_type(Some(obj.get_type())), obj.get_skip())
    }

    pub fn merge(self, other: Self) -> Self {
        let direct = self.direct || other.direct;
        if self.ty == other.ty {
            Self {
                ty: self.ty,
                skip: self.skip & other.skip,
                direct,
            }
        } else if self.ty.is_unknown() {
            Self { direct, ..other }
        } else if other.ty.is_unknown() {
            Self { direct, ..self }
        } else {
            Self {
                ty: T::OBJECT,
                skip: SkipFlags::empty(),
                direct,
            }
        }
    }

    /// Combines a globally sound invariant (`self`) with a call-site write (`site`).
    /// Never lets an `Object` in `site` shadow a concrete scalar type in `self`.
    #[must_use]
    pub fn refine(self, site: Self) -> Self {
        if site.ty.is_unknown() {
            self
        } else if self.ty == site.ty {
            Self {
                ty: self.ty,
                skip: self.skip | site.skip,
                direct: self.direct,
            }
        } else if self.ty == T::OBJECT || self.ty.is_unknown() {
            Self {
                direct: self.direct,
                ..site
            }
        } else {
            self
        }
    }

    pub fn freeze(self) -> VariableWrite<VarTypeChecked> {
        if self.ty.is_unknown() {
            VariableWrite {
                ty: VarTypeChecked::Object,
                skip: SkipFlags::empty(),
                direct: self.direct,
            }
        } else {
            VariableWrite {
                ty: self.ty.freeze(),
                skip: self.skip,
                direct: self.direct,
            }
        }
    }
}

impl From<VariableWrite<VarTypeChecked>> for VarTypeChecked {
    fn from(val: VariableWrite<VarTypeChecked>) -> Self {
        val.ty
    }
}

impl From<VariableWrite<VarTypeChecked>> for Option<VarType> {
    fn from(val: VariableWrite<VarTypeChecked>) -> Self {
        val.ty.into()
    }
}

impl From<VariableSlot> for VariableWrite<VarTypeChecked> {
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

#[derive(Clone, Debug, PartialEq)]
pub struct Effects<T: TypeLattice = VarTypeChecked> {
    pub reads: HashSet<Ptr>,
    pub writes: HashMap<Ptr, VariableWrite<T>>,
    /// Every variable write seen while building these effects, merged by
    /// type. Unlike `writes`, earlier writes survive being overwritten, so a
    /// variable's global type can be inferred.
    pub all_writes: HashMap<Ptr, VariableWrite<T>>,

    pub list_reads: HashSet<ListId>,
    /// Types of the items written to each list
    pub list_writes: HashMap<ListId, VariableWrite<T>>,
    /// Writes that add no new item types, such as `list.clear()`
    pub list_untyped_writes: HashSet<ListId>,

    pub is_unknown: bool,
    pub yields: bool,

    pub may_not_happen: bool,
}

impl<T: TypeLattice> Effects<T> {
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

    pub fn with_write(ptr: Ptr, ty: VariableWrite<T>) -> Self {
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

    pub fn with_list_write(list: ListId, ty: VariableWrite<T>) -> Self {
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

    pub fn sequence(&mut self, other: &Effects<T>, var_type: &dyn Fn(Ptr) -> VariableWrite<T>) {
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

    pub fn then(mut self, other: &Effects<T>, var_type: &dyn Fn(Ptr) -> VariableWrite<T>) -> Self {
        self.sequence(other, var_type);
        self
    }

    /// Combines everything that works the same way in `sequence` and `merge`.
    fn union_common(&mut self, other: &Effects<T>) {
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

    pub fn merge(&mut self, other: &Effects<T>, var_type: &dyn Fn(Ptr) -> VariableWrite<T>) {
        self.union_common(other);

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

    pub fn or(mut self, other: &Effects<T>, var_type: &dyn Fn(Ptr) -> VariableWrite<T>) -> Self {
        self.merge(other, var_type);
        self
    }

    pub fn is_fully_direct(&self) -> bool {
        !self.writes.values().any(|ty| !ty.direct)
    }

    pub fn set_direct(&mut self, direct: bool) {
        for w in self.writes.values_mut() {
            w.direct = direct;
        }
    }

    pub fn freeze(self) -> Effects<VarTypeChecked> {
        Effects {
            reads: self.reads,
            writes: self
                .writes
                .into_iter()
                .map(|(k, v)| (k, v.freeze()))
                .collect(),
            all_writes: self
                .all_writes
                .into_iter()
                .map(|(k, v)| (k, v.freeze()))
                .collect(),
            list_reads: self.list_reads,
            list_writes: self
                .list_writes
                .into_iter()
                .map(|(k, v)| (k, v.freeze()))
                .collect(),
            list_untyped_writes: self.list_untyped_writes,
            is_unknown: self.is_unknown,
            yields: self.yields,
            may_not_happen: self.may_not_happen,
        }
    }
}

impl Effects<VarTypeChecked> {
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
}
