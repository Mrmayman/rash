use cranelift::prelude::FunctionBuilder;
use ecow::EcoString;

use crate::{
    ScratchObject,
    constant_set::ConstantMap,
    effects::{Effects, SkipFlags, VariableWrite},
    input_primitives::{Ptr, RtStr, ScratchValue},
};

mod ssa;
pub use ssa::SsaVarStore;
mod generic;
pub use generic::GenericVarStore;

pub trait VarStore {
    fn clone_box(&self) -> Box<dyn VarStore>;

    fn get(
        &self,
        ptr: Ptr,
        builder: &mut FunctionBuilder<'_>,
        constants: &mut ConstantMap,
    ) -> VariableSlot;
    fn store(
        &mut self,
        ptr: Ptr,
        value: VariableSlot,
        builder: &mut FunctionBuilder<'_>,
        constants: &mut ConstantMap,
    );

    fn get_type(&self, ptr: Ptr) -> VariableWrite;
    fn extend(&mut self, info: Vec<(Ptr, VariableSlot)>);

    fn uses_block_params(&self) -> bool;

    fn save(
        &self,
        builder: &mut FunctionBuilder,
        constants: &mut ConstantMap,
        memory: &[ScratchObject],
        effects: &Effects,
    );

    fn reinit(
        &mut self,
        builder: &mut FunctionBuilder,
        constants: &mut ConstantMap,
        memory: &[ScratchObject],
        effects: &Effects,
    );

    fn store_f64(
        &mut self,
        ptr: Ptr,
        builder: &mut FunctionBuilder<'_>,
        num: f64,
        constants: &mut ConstantMap,
    ) {
        let v = constants.get_float(num, builder);
        self.store(
            ptr,
            VariableSlot::new(
                ScratchValue::Num(v),
                if !num.is_nan() {
                    SkipFlags::NAN
                } else {
                    SkipFlags::empty()
                },
            ),
            builder,
            constants,
        );
    }

    fn store_bool(
        &mut self,
        ptr: Ptr,
        builder: &mut FunctionBuilder<'_>,
        num: bool,
        constants: &mut ConstantMap,
    ) {
        let v = constants.get_int(i64::from(num), builder);
        self.store(
            ptr,
            VariableSlot::new(ScratchValue::Bool(v), SkipFlags::NAN),
            builder,
            constants,
        );
    }

    #[must_use]
    fn store_string(
        &mut self,
        ptr: Ptr,
        builder: &mut FunctionBuilder<'_>,
        string: &str,
        constants: &mut ConstantMap,
    ) -> EcoString {
        let arr: RtStr = unsafe { std::mem::transmute(EcoString::from(string)) };
        let s = arr.make_constant(builder, constants);

        self.store(
            ptr,
            VariableSlot {
                val: ScratchValue::String(s),
                skip: if string.is_ascii() {
                    SkipFlags::UTF16
                } else {
                    SkipFlags::empty()
                },
            },
            builder,
            constants,
        );

        // Safety: See `Compiler::clone_str` for more info
        unsafe { std::mem::transmute(arr) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VariableSlot {
    pub val: ScratchValue,
    pub skip: SkipFlags,
}

impl VariableSlot {
    pub fn new(val: ScratchValue, skip: SkipFlags) -> Self {
        Self { val, skip }
    }
}
