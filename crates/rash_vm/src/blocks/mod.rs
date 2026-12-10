use cranelift::{
    codegen::ir::{Inst, UserExternalName, condcodes::FloatCC},
    prelude::{FunctionBuilder, InstBuilder, Type, Value},
};

use crate::compiler::Compiler;

mod control;
mod custom_block;
mod list;
mod op;
mod var;
pub use control::InlineJumpTarget;

impl Compiler<'_> {
    pub fn call_function(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        name: UserExternalName,
        params: &[Type],
        returns: &[Type],
        arguments: &[Value],
    ) -> Inst {
        let func = self
            .func_store
            .get_function(self.call_conv, builder, name, params, returns);
        builder.ins().call(func, arguments)
    }

    pub fn wrap_direction(&mut self, builder: &mut FunctionBuilder<'_>, direction: Value) -> Value {
        let c180 = builder.ins().f32const(180.0);
        let c360 = builder.ins().f32const(360.0);
        let inv_360 = builder.ins().f32const(1.0 / 360.0);
        let zero = builder.ins().f32const(0.0);

        // Wrap angle into (-180, 180]: direction - 360 * ceil((direction - 180) / 360)
        let shifted = builder.ins().fsub(direction, c180);
        let cycles = builder.ins().fmul(shifted, inv_360);
        let rounded = builder.ins().ceil(cycles);
        let offset = builder.ins().fmul(rounded, c360);
        let wrapped = builder.ins().fsub(direction, offset);

        // Sanitize ±inf / NaN inputs to 0.0
        let is_nan = builder.ins().fcmp(FloatCC::Unordered, wrapped, wrapped);
        builder.ins().select(is_nan, zero, wrapped)
    }
}
