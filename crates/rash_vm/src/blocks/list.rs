use cranelift::{
    codegen::{
        self,
        ir::types::{F64, I64},
    },
    frontend::FunctionBuilder,
};

use crate::{
    Input, ListId,
    callbacks::list,
    compiler::Compiler,
    effects::VarTypeChecked,
    input_primitives::{CompObj, CompStr},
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

        match ty.ty {
            VarTypeChecked::Number => {
                let i = i.get_number(self, builder);
                self.call_function(builder, list::PUSH_NUM, &[I64, F64], &[], &[ptr, i]);
            }
            VarTypeChecked::Bool => {
                let i = i.get_bool(self, builder);
                self.call_function(builder, list::PUSH_BOOL, &[I64, I64], &[], &[ptr, i]);
            }
            VarTypeChecked::String => {
                let i = i.get_string(self, builder);
                self.call_function(builder, list::PUSH_STR, &[I64, I64], &[], &[ptr, i]);
            }
            VarTypeChecked::Object => {
                let CompObj([a, b, c]) = i.get_object(self, builder);
                self.call_function(
                    builder,
                    list::PUSH_OBJ,
                    &[I64, I64, I64, I64],
                    &[],
                    &[ptr, a, b, c],
                );
            }
        };
    }

    pub fn list_as_value(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        l: crate::ListId,
    ) -> CompStr {
        let (ptr, ty) = self.lists.get(l, builder, &mut self.constants);
        self.call_function(
            builder,
            match ty.ty {
                VarTypeChecked::Number => list::AS_VALUE_NUM,
                VarTypeChecked::Bool => list::AS_VALUE_BOOL,
                VarTypeChecked::String => list::AS_VALUE_STR,
                VarTypeChecked::Object => list::AS_VALUE_OBJ,
            },
            &[I64, I64],
            &[],
            &[ptr, self.temp_slot4.0],
        );
        self.temp_slot_read_str(builder)
    }

    pub fn list_int_index_of(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        l: crate::ListId,
        i: &Input,
    ) -> codegen::ir::Value {
        let (ptr, ty) = self.lists.get(l, builder, &mut self.constants);
        let output = match ty.ty {
            VarTypeChecked::Number => {
                let i = i.get_number(self, builder);
                self.call_function(builder, list::INDEX_OF_NUM, &[I64, F64], &[I64], &[ptr, i])
            }
            VarTypeChecked::Bool => {
                let i = i.get_bool(self, builder);
                self.call_function(builder, list::INDEX_OF_BOOL, &[I64, I64], &[I64], &[ptr, i])
            }
            VarTypeChecked::String => {
                let i = i.get_string(self, builder);
                self.call_function(builder, list::INDEX_OF_STR, &[I64, I64], &[I64], &[ptr, i])
            }
            VarTypeChecked::Object => {
                let CompObj([a, b, c]) = i.get_object(self, builder);
                self.call_function(
                    builder,
                    list::INDEX_OF_OBJ,
                    &[I64, I64, I64, I64],
                    &[I64],
                    &[ptr, a, b, c],
                )
            }
        };
        builder.inst_results(output)[0]
    }
}
