use std::mem::offset_of;

use cranelift::{
    codegen::ir::{
        InstBuilder, MemFlagsData, Value,
        condcodes::IntCC,
        types::{F64, I32, I64},
    },
    frontend::FunctionBuilder,
};

use crate::{
    Input, ListId, ScratchObject,
    callbacks::{list, op},
    compiler::Compiler,
    effects::VarTypeChecked,
    input_primitives::{CompObj, CompStr, ScratchValue},
    lists::ScratchListDummy,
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
    ) -> Value {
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

    pub fn list_int_read(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        l: ListId,
        index_int: Value,
    ) -> ScratchValue {
        // Indices are 1-based. Worked example:
        //
        // l = [a, b, c, d, e]
        // internally:
        // l = [a, b, c, d, e, _, _, _] (capacity = 8; power of two)
        //
        // x = item 2 of l
        let one = self.constants.get_int(1, builder);
        // One indexed, so transform into 2 - 1 = 1
        let zero_idx = builder.ins().isub(index_int, one);

        let (list_ptr, list_ty) = self.lists.get(l, builder, &mut self.constants);
        // cap (capacity) = 8 = 0b1000
        let cap = builder.ins().load(
            I32,
            MemFlagsData::new(),
            list_ptr,
            offset_of!(ScratchListDummy, cap) as i32,
        );
        let cap = builder.ins().uextend(I64, cap);
        // mask = cap - 1 = 7 = 0b0111
        let mask = builder.ins().isub(cap, one);
        // sanitized_idx = 1 & 7 = 1
        let sanitized_idx = builder.ins().band(zero_idx, mask);
        // sanitized_idx (1) == 1 -> true
        let within_bounds = builder.ins().icmp(IntCC::Equal, sanitized_idx, zero_idx);

        let buf_ptr = builder.ins().load(
            I64,
            MemFlagsData::new(),
            list_ptr,
            offset_of!(ScratchListDummy, ptr) as i32,
        );
        let elem_size = self
            .constants
            .get_int(list_ty.ty.size_bytes() as i64, builder);
        let elem_offset = builder.ins().imul(sanitized_idx, elem_size);
        let real_elem_ptr = builder.ins().iadd(buf_ptr, elem_offset);

        // If index is out of bounds, we return a pointer to
        // the last element in the list (which is always zeroed).
        // Our list always leaves one element free at end of buffer.

        // l[7] = 8th element = _ (zeroed, safe)
        let last_idx = builder.ins().imul(mask, elem_size);
        let fallback_ptr = builder.ins().iadd(buf_ptr, last_idx);

        let ptr = builder
            .ins()
            .select(within_bounds, real_elem_ptr, fallback_ptr);
        read_from_list(list_ty.ty, builder, ptr).clone_in_code(self, builder)
    }

    pub fn list_read_generic(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        l: ListId,
        index: &Input,
    ) -> ScratchValue {
        let (list_ptr, _) = self.lists.get(l, builder, &mut self.constants);
        let expected = index.expected_type(
            &|n| self.vars.get_type(n),
            &|n| self.get_inlined_arg_type(n),
            &|n| self.lists.get_type(n),
            &|i| self.args_list[i].into(),
        );

        let index = if let VarTypeChecked::String | VarTypeChecked::Object = expected.ty {
            if let Input::Obj(ScratchObject::String(s)) = index
                && (s == "random" || s == "any")
            {
                // Compile-time "random"/"any"
                let len = builder.ins().load(
                    I32,
                    MemFlagsData::new(),
                    list_ptr,
                    offset_of!(ScratchListDummy, len) as i32,
                );
                let len = builder.ins().uextend(I64, len);
                let res = self.call_function(builder, op::RANDOM_INT_UPTO, &[I64], &[I64], &[len]);
                builder.inst_results(res)[0]
            } else if let Input::Obj(ScratchObject::String(s)) = index
                && s == "last"
            {
                // Compile-time "last"
                let len = builder.ins().load(
                    I32,
                    MemFlagsData::new(),
                    list_ptr,
                    offset_of!(ScratchListDummy, len) as i32,
                );
                builder.ins().uextend(I64, len)
            } else {
                // Runtime "last"/"random"/"any"
                let CompObj([i1, i2, i3]) = index.get_object(self, builder);
                let res = self.call_function(
                    builder,
                    list::NORMALIZE_INDEX,
                    &[I64, I64, I64, I64],
                    &[I64],
                    &[list_ptr, i1, i2, i3],
                );
                builder.inst_results(res)[0]
            }
        } else {
            // Raw number index
            index.get_number_int_floor(self, builder)
        };
        self.list_int_read(builder, l, index)
    }
}

fn read_from_list(
    list_ty: VarTypeChecked,
    builder: &mut FunctionBuilder<'_>,
    buf_ptr: Value,
) -> ScratchValue {
    let mut load = |ty, off| builder.ins().load(ty, MemFlagsData::new(), buf_ptr, off);
    match list_ty {
        VarTypeChecked::Number => ScratchValue::Num(load(F64, 0)),
        VarTypeChecked::Bool => ScratchValue::Bool(load(I64, 0)),
        VarTypeChecked::String => ScratchValue::String(CompStr([load(I64, 0), load(I64, 8)])),
        VarTypeChecked::Object => {
            ScratchValue::Object(CompObj([load(I64, 0), load(I64, 8), load(I64, 16)]))
        }
    }
}
