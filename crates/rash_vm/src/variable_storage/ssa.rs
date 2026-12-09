use std::collections::{HashMap, HashSet};

use cranelift::{
    codegen::ir::{
        InstBuilder, MemFlagsData,
        types::{F64, I64},
    },
    frontend::FunctionBuilder,
};

use crate::{
    Ptr, ScratchObject,
    constant_set::ConstantMap,
    data_types::{ID_BOOL, ID_NUMBER, ID_STRING},
    effects::{Effects, SkipFlags, VarTypeChecked, VariableWrite},
    input_primitives::{CompObj, CompStr, ScratchValue},
    variable_storage::VariableSlot,
};

/// Stores variables as SSA values.
///
/// This avoids repeatedly loading and storing variable objects from memory
/// while generating code.
#[derive(Clone)]
pub struct SsaVarStore {
    // bool: Was written to
    variable_vals: HashMap<Ptr, (VariableSlot, bool)>,
}

impl SsaVarStore {
    /// Creates a [`VariableStorage`] for all variables referenced by `effects`.
    ///
    /// Every variable that is either read or written is loaded from `memory` into
    /// the local cache as a raw [`ReturnValue::Object`]. Later compilation passes
    /// may replace these cached values with more specific variants such as
    /// [`ReturnValue::Num`] or [`ReturnValue::Bool`].
    pub fn new(
        builder: &mut FunctionBuilder,
        effects: &Effects,
        constants: &mut ConstantMap,
        memory: &[ScratchObject],
        external_env: &dyn Fn(Ptr) -> VariableWrite,
    ) -> Self {
        let mut variable_vals = HashMap::new();

        let vars: HashSet<Ptr> = effects
            .reads
            .iter()
            .chain(effects.writes.keys())
            .copied()
            .collect();

        for var in vars {
            let external_env = external_env(var);
            let ptr = var.constant(constants, builder, memory);

            let val = match external_env.ty {
                VarTypeChecked::Number => {
                    let i2 = builder.ins().load(F64, MemFlagsData::new(), ptr, 8);
                    ScratchValue::Num(i2)
                }
                VarTypeChecked::Bool => {
                    let raw = builder.ins().load(I64, MemFlagsData::new(), ptr, 8);
                    let ff = constants.get_int(0xff, builder);
                    let val = builder.ins().band(raw, ff); // Fixes a UB issue (garbage data)
                    ScratchValue::Bool(val)
                }
                VarTypeChecked::String => {
                    let i2 = builder.ins().load(I64, MemFlagsData::new(), ptr, 8);
                    let i3 = builder.ins().load(I64, MemFlagsData::new(), ptr, 16);
                    ScratchValue::String(CompStr([i2, i3]))
                }
                VarTypeChecked::Object => {
                    let i1 = builder.ins().load(I64, MemFlagsData::new(), ptr, 0);
                    let i2 = builder.ins().load(I64, MemFlagsData::new(), ptr, 8);
                    let i3 = builder.ins().load(I64, MemFlagsData::new(), ptr, 16);

                    ScratchValue::Object(CompObj([i1, i2, i3]))
                }
            };

            variable_vals.insert(var, (VariableSlot::new(val, external_env.skip), false));
        }

        Self { variable_vals }
    }

    fn get_inner(&self, ptr: Ptr) -> VariableSlot {
        let val = self.variable_vals.get(&ptr);
        assert!(
            val.is_some(),
            "variable {ptr:?} should be valid!\nvariables: {:?}",
            self.variable_vals
        );
        val.unwrap().0
    }
}

impl super::VarStore for SsaVarStore {
    fn clone_box(&self) -> Box<dyn super::VarStore> {
        Box::new(self.clone())
    }

    fn uses_block_params(&self) -> bool {
        true
    }

    fn store(
        &mut self,
        ptr: Ptr,
        value: VariableSlot,
        _: &mut FunctionBuilder<'_>,
        _: &mut ConstantMap,
    ) {
        assert!(
            self.variable_vals.contains_key(&ptr),
            "variable {ptr:?} should be valid!\nvariables: {:?}",
            self.variable_vals
        );

        *self.variable_vals.get_mut(&ptr).unwrap() = (value, true);
    }

    fn get_type(&self, ptr: Ptr) -> VariableWrite {
        self.get_inner(ptr).into()
    }

    fn extend(&mut self, info: Vec<(Ptr, VariableSlot)>) {
        for (ptr, slot) in info {
            self.variable_vals
                .entry(ptr)
                .and_modify(|n| *n = (slot, true))
                .or_insert_with(|| (slot, true));
        }
    }

    fn get(&self, ptr: Ptr, _: &mut FunctionBuilder<'_>, _: &mut ConstantMap) -> VariableSlot {
        self.get_inner(ptr)
    }

    fn save(
        &self,
        builder: &mut FunctionBuilder,
        constants: &mut ConstantMap,
        memory: &[ScratchObject],
        effects: &Effects,
    ) {
        for (ptr, (val, modified)) in self.variable_vals.iter().filter(|n| {
            effects.is_unknown
                || effects.reads.contains(n.0)
                || effects.writes.get(n.0).is_some_and(|n| n.direct)
        }) {
            if !modified {
                continue;
            }
            let ptr = ptr.constant(constants, builder, memory);

            match &val.val {
                ScratchValue::Num(value) => {
                    let id = constants.get_int(ID_NUMBER, builder);
                    builder.ins().store(MemFlagsData::new(), id, ptr, 0);
                    builder.ins().store(MemFlagsData::new(), *value, ptr, 8);
                }
                ScratchValue::Bool(value) => {
                    let id = constants.get_int(ID_BOOL, builder);
                    builder.ins().store(MemFlagsData::new(), id, ptr, 0);
                    builder.ins().store(MemFlagsData::new(), *value, ptr, 8);
                }
                ScratchValue::String(vals) => {
                    let id = constants.get_int(ID_STRING, builder);
                    builder.ins().store(MemFlagsData::new(), id, ptr, 0);

                    for (i, val) in vals.0.iter().enumerate() {
                        builder
                            .ins()
                            .store(MemFlagsData::new(), *val, ptr, ((i + 1) * 8) as i32);
                    }
                }
                ScratchValue::Object(vals) => {
                    for (i, val) in vals.0.iter().enumerate() {
                        builder
                            .ins()
                            .store(MemFlagsData::new(), *val, ptr, (i * 8) as i32);
                    }
                }
            }
        }
    }

    fn reinit(
        &mut self,
        builder: &mut FunctionBuilder,
        constants: &mut ConstantMap,
        memory: &[ScratchObject],
        effects: &Effects,
    ) {
        for (var, (val, _)) in &mut self.variable_vals {
            let ptr = var.constant(constants, builder, memory);
            let write = effects.writes.get(var).copied();

            if effects.is_unknown || write.is_some_and(|n| n.ty == VarTypeChecked::Object) {
                let i1 = builder.ins().load(I64, MemFlagsData::new(), ptr, 0);
                let i2 = builder.ins().load(I64, MemFlagsData::new(), ptr, 8);
                let i3 = builder.ins().load(I64, MemFlagsData::new(), ptr, 16);

                *val = VariableSlot::new(
                    ScratchValue::Object(CompObj([i1, i2, i3])),
                    SkipFlags::empty(),
                );
                continue;
            }
            let Some(write) = write else { continue };
            match write.ty {
                VarTypeChecked::Number => {
                    let i2 = builder.ins().load(F64, MemFlagsData::new(), ptr, 8);
                    *val = VariableSlot::new(ScratchValue::Num(i2), write.skip);
                }
                VarTypeChecked::Bool => {
                    let raw = builder.ins().load(I64, MemFlagsData::new(), ptr, 8);
                    let ff = constants.get_int(0xff, builder);
                    let i2 = builder.ins().band(raw, ff); // Fixes a UB issue (garbage data)
                    *val = VariableSlot::new(ScratchValue::Bool(i2), write.skip);
                }
                VarTypeChecked::String => {
                    let i2 = builder.ins().load(I64, MemFlagsData::new(), ptr, 8);
                    let i3 = builder.ins().load(I64, MemFlagsData::new(), ptr, 16);
                    *val = VariableSlot::new(ScratchValue::String(CompStr([i2, i3])), write.skip);
                }
                VarTypeChecked::Object => unreachable!(),
            }
        }
    }
}
