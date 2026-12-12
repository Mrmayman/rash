use cranelift::prelude::{FunctionBuilder, InstBuilder};

use crate::{
    ScratchBlock,
    compiler::Compiler,
    data_types::ScratchObject,
    effects::SkipFlags,
    input_primitives::{Input, Ptr, ScratchValue},
    variable_storage::VariableSlot,
};

impl Compiler<'_> {
    pub fn var_read(&mut self, builder: &mut FunctionBuilder<'_>, ptr: Ptr) -> ScratchValue {
        let val = self.vars.get(ptr, builder, &mut self.constants).val;
        if self.move_optimize == ptr {
            val
        } else {
            val.clone_in_code(self, builder)
        }
    }

    pub fn var_set(&mut self, obj: &Input, builder: &mut FunctionBuilder<'_>, ptr: Ptr) {
        match obj {
            Input::Obj(obj) => {
                self.vars
                    .get(ptr, builder, &mut self.constants)
                    .val
                    .drop_in_code(self, builder);
                match obj {
                    ScratchObject::Number(num) => {
                        self.vars.store_f64(ptr, builder, *num, &mut self.constants);
                    }
                    ScratchObject::Bool(num) => {
                        self.vars
                            .store_bool(ptr, builder, *num, &mut self.constants);
                    }
                    ScratchObject::String(string) => {
                        let to_drop =
                            self.vars
                                .store_string(ptr, builder, string, &mut self.constants);
                        self.static_strings.push(to_drop);
                    }
                }
            }
            Input::Block(block) => {
                // See docs of `self.move_optimize` for more info
                let mut count = 0;
                block.walk(
                    &mut |b| {
                        if let ScratchBlock::VarRead(p) = b
                            && *p == ptr
                        {
                            count += 1;
                        }
                        true
                    },
                    true,
                );
                if count == 1 {
                    self.move_optimize = ptr;
                }

                let val = self.compile_block(block, builder)
                    .expect("blocks inside other blocks (like an add operator in a set var block) should return something!");

                self.move_optimize = Ptr(usize::MAX);

                if count != 1 {
                    self.vars
                        .get(ptr, builder, &mut self.constants)
                        .val
                        .drop_in_code(self, builder);
                }
                self.vars.store(
                    ptr,
                    VariableSlot::new(
                        val,
                        block
                            .return_type(
                                &mut |n| self.vars.get_type(n),
                                &|n| self.get_inlined_arg_type(n),
                                &|n| self.lists.get_type(n),
                                &|i| crate::effects::VariableWrite::from(self.args_list[i]),
                            )
                            .map(|n| n.skip)
                            .unwrap_or(SkipFlags::empty()),
                    ),
                    builder,
                    &mut self.constants,
                );
            }
        }
    }

    pub fn var_change(&mut self, input: &Input, builder: &mut FunctionBuilder<'_>, ptr: Ptr) {
        let input = input.get_number(self, builder);
        let old_value = self.vars.get(ptr, builder, &mut self.constants).val;

        let old_num = old_value.get_number(self, builder);
        let new_num = builder.ins().fadd(old_num, input);

        old_value.drop_in_code(self, builder);

        self.vars.store(
            ptr,
            VariableSlot::new(ScratchValue::Num(new_num), SkipFlags::NAN),
            builder,
            &mut self.constants,
        );
    }
}
