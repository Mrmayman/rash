use cranelift::{
    codegen::{
        self,
        ir::types::{F64, I64},
    },
    frontend::FunctionBuilder,
};

use crate::{
    Input, ListId, callbacks::list, compiler::Compiler, effects::VarTypeChecked,
    input_primitives::CompObj,
};

impl<'a> Compiler<'a> {
    pub fn list_clear(&mut self, builder: &mut FunctionBuilder<'_>, l: ListId) {
        let (ptr, ty) = self.lists.get(l, builder, &mut self.constants);
        self.call_function(
            builder,
            match ty.ty {
                VarTypeChecked::Number => list::CLEAR_NUM,
                VarTypeChecked::Bool => list::CLEAR_BOOL,
                VarTypeChecked::String => list::CLEAR_STR,
                VarTypeChecked::Object => list::CLEAR_OBJ,
            },
            &[I64],
            &[],
            &[ptr],
        );
    }

    pub fn list_push(&mut self, builder: &mut FunctionBuilder<'_>, l: ListId, i: &Input) {
        let (ptr, ty) = self.lists.get(l, builder, &mut self.constants);

        let (func, args_ty, args): (
            codegen::ir::UserExternalName,
            &[codegen::ir::Type],
            &[codegen::ir::Value],
        ) = match ty.ty {
            VarTypeChecked::Number => {
                let i = i.get_number(self, builder);
                (list::PUSH_NUM, &[I64, F64], &[ptr, i])
            }
            VarTypeChecked::Bool => {
                let i = i.get_bool(self, builder);
                (list::PUSH_BOOL, &[I64, I64], &[ptr, i])
            }
            VarTypeChecked::String => {
                let i = i.get_string(self, builder);
                (list::PUSH_STR, &[I64, I64], &[ptr, i])
            }
            VarTypeChecked::Object => {
                let CompObj([a, b, c]) = i.get_object(self, builder);
                (list::PUSH_OBJ, &[I64, I64, I64, I64], &[ptr, a, b, c])
            }
        };
        self.call_function(builder, func, args_ty, &[], args);
    }
}
