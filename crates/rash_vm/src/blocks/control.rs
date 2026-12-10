use std::collections::{HashMap, HashSet};

use cranelift::{
    codegen::ir::{Block, BlockArg},
    prelude::{FunctionBuilder, InstBuilder, IntCC, Value, types::I64},
};

use crate::{
    callbacks,
    compiler::{Compiler, ScratchBlock},
    effects::{CheckEffects, Effects, VarTypeChecked, VariableWrite},
    input_primitives::{Input, Ptr, ScratchValue},
    variable_storage::VariableSlot,
};

#[derive(Clone, Debug)]
pub struct InlineJumpTarget {
    pub block: Block,
    pub params: Vec<(Ptr, VariableSlot)>,
    pub clobbers: Effects,
}

impl Compiler<'_> {
    pub fn control_stop_this_script(&mut self, builder: &mut FunctionBuilder<'_>) {
        if let Some(target) = self.inline_jump_stack.last() {
            // Inlined function / `with` block
            let target_block = target.block;
            let target_params = target.params.clone();
            let active_clobbers = (!self.clobber_stack.is_empty()).then(|| {
                let mut active = Effects::new();
                for (ptr, slot) in &target_params {
                    if self.clobber_stack.contains(ptr) {
                        let write = target
                            .clobbers
                            .writes
                            .get(ptr)
                            .copied()
                            .unwrap_or_else(|| VariableWrite::from(*slot));
                        active.writes.insert(*ptr, write);
                    }
                }
                active
            });

            if let Some(active) = active_clobbers {
                if !active.writes.is_empty() {
                    self.vars
                        .reinit(builder, &mut self.constants, self.memory, &active);
                }
            }

            let jump_params = self.generate_params(builder, &target_params);
            builder.ins().jump(target_block, &jump_params);
        } else {
            // Normal, non-inlined function
            for _ in 0..self.repeat_stack {
                self.call_stack_pop(builder);
            }
            self.save_vars(builder);
            let minus_one = self.constants.get_int(-1, builder);
            builder.ins().return_(&[minus_one]);
        }
        let new_block = builder.create_block();
        builder.switch_to_block(new_block);
    }

    pub fn control_repeat(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        input: &Input,
        blocks: &[ScratchBlock],
    ) {
        if let Input::Obj(obj) = input {
            let n = obj.convert_to_number();
            if (n.round() as i64) < 1 {
                return;
            }
            // repeat Infinity becomes forever
            // repeat -Infinity is skipped (above)
            if n.is_infinite() {
                self.control_forever(builder, blocks);
                return;
            }
        }

        // Note: f64::INFINITY gets converted to i64::MAX
        // which is basically infinite (matching Scratch)
        // since it'd take decades to finish looping that much.
        let loop_value = input.get_number_int_round(self, builder);

        self.control_repeat_inner(builder, blocks, loop_value, matches!(input, Input::Obj(_)));
    }

    fn control_repeat_inner(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        blocks: &[ScratchBlock],
        loop_value: Value,
        is_guaranteed_to_run: bool,
    ) {
        let effects = self.effects(&blocks);
        let zero = self.constants.get_int(0, builder);

        if !is_guaranteed_to_run && !effects.yields {
            if self.hoist_vars_out_of_body(builder, blocks, loop_value, &effects, zero) {
                return;
            }
        }

        let clobber = self.vars_to_avoid_clobbering(builder, &effects);
        let old_constants = self.constants.clone();
        let old_vars = self.vars.clone_box();
        let loop_block = builder.create_block();
        let end_block = builder.create_block();

        let final_params_loop = effects.create_params(builder, loop_block, &*self.vars);
        let mut loop_value_param = builder.append_block_param(loop_block, I64);
        let final_params_end = effects.create_params(builder, end_block, &*self.vars);

        let entry_params = self.generate_params(builder, &final_params_loop);
        let mut entry_params2 = entry_params.clone();
        entry_params2.push(loop_value.into());

        if is_guaranteed_to_run {
            builder.ins().jump(loop_block, &entry_params2);
        } else {
            let condition = builder
                .ins()
                .icmp(IntCC::SignedGreaterThan, loop_value, zero);
            builder.ins().brif(
                condition,
                loop_block,
                &entry_params2,
                end_block,
                &entry_params,
            );
        }

        builder.switch_to_block(loop_block);
        self.vars.extend(final_params_loop.clone());

        if effects.yields {
            self.constants.clear();
            self.repeat_stack += 1;
            self.call_stack_push(builder, loop_value_param);
        }
        for block in blocks {
            self.compile_block(block, builder);
        }
        if effects.yields {
            self.repeat_stack -= 1;
            loop_value_param = self.call_stack_pop(builder);
        }

        let loop_params = self.generate_params(builder, &final_params_loop);
        let mut loop_params2 = loop_params.clone();

        let one = self.constants.get_int(1, builder);
        let new_loop_value = builder.ins().isub(loop_value_param, one);
        loop_params2.push(new_loop_value.into());

        let zero = self.constants.get_int(0, builder);
        let condition = builder
            .ins()
            .icmp(IntCC::SignedGreaterThan, new_loop_value, zero);
        builder.ins().brif(
            condition,
            loop_block,
            &loop_params2,
            end_block,
            &loop_params,
        );

        builder.switch_to_block(end_block);
        self.vars = old_vars;
        self.vars.extend(final_params_end.clone());
        if effects.yields {
            self.constants.clear();
        } else {
            self.constants = old_constants;
        }

        self.clobber_stack
            .retain(|n| !clobber.writes.contains_key(n));
        let unknown = Effects::unknown();
        self.vars.reinit(
            builder,
            &mut self.constants,
            self.memory,
            if !self.vars.uses_block_params() && effects.is_unknown {
                &unknown
            } else {
                &clobber
            },
        );
    }

    fn hoist_vars_out_of_body(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        blocks: &[ScratchBlock],
        loop_value: Value,
        effects: &Effects,
        zero: Value,
    ) -> bool {
        let any_vars: HashSet<Ptr> = effects
            .preview_params(&*self.vars)
            .iter()
            .filter(|n| n.1.ty == VarTypeChecked::Object)
            .map(|n| n.0)
            .collect();
        let mut forbidden: HashSet<Ptr> = HashSet::new();
        let mut hoistable: HashMap<Ptr, VarTypeChecked> = HashMap::new();

        for block in blocks {
            if let ScratchBlock::VarSet(ptr, i) = block {
                let rhs_eff = self.effects(i);
                forbidden.extend(rhs_eff.reads.iter().copied());
                if any_vars.contains(ptr)
                    && !forbidden.contains(ptr)
                    && effects
                        .writes
                        .get(ptr)
                        .is_some_and(|w| w.ty != VarTypeChecked::Object)
                {
                    let expected = i
                        .expected_type(
                            &|v| self.vars.get_type(v),
                            &|n| self.get_local_type(n),
                            &|l| self.lists.get_type(l),
                            &|i| self.args_list[i].into(),
                        )
                        .ty;
                    if expected != VarTypeChecked::Object {
                        hoistable.entry(*ptr).or_insert(expected);
                        continue;
                    }
                }
                forbidden.insert(*ptr);
            } else {
                let eff = self.effects(block);
                forbidden.extend(eff.reads.iter().copied());
                forbidden.extend(eff.writes.keys().copied());
            }
        }
        if hoistable.is_empty() {
            return false;
        }

        let condition = builder
            .ins()
            .icmp(IntCC::SignedGreaterThan, loop_value, zero);
        let hoist_sets: Vec<_> = hoistable
            .into_iter()
            .map(|(ptr, ty)| ScratchBlock::VarSet(ptr, ty.default_value()))
            .collect();

        let mut inner_effects = self.effects(&hoist_sets.as_slice());
        inner_effects.sequence(effects, &|v| self.vars.get_type(v));

        self.control_if_inner(
            &condition,
            |_, _, n| *n,
            &inner_effects,
            builder,
            |compiler, builder| {
                for block in &hoist_sets {
                    compiler.compile_block(block, builder);
                }
                compiler.control_repeat_inner(builder, blocks, loop_value, true);
            },
        );
        true
    }

    pub fn control_forever(&mut self, builder: &mut FunctionBuilder<'_>, blocks: &[ScratchBlock]) {
        let loop_block = builder.create_block();
        let end_block = builder.create_block();

        let effects = self.effects(&blocks);
        let clobber = self.vars_to_avoid_clobbering(builder, &effects);

        let final_params = effects.create_params(builder, loop_block, &*self.vars);
        let entry_params = self.generate_params(builder, &final_params);

        builder.ins().jump(loop_block, &entry_params);
        builder.switch_to_block(loop_block);
        self.vars.extend(final_params.clone());

        if effects.yields {
            self.constants.clear();
        }

        for block in blocks {
            self.compile_block(block, builder);
        }
        let loop_params = self.generate_params(builder, &final_params);
        builder.ins().jump(loop_block, &loop_params);

        builder.switch_to_block(end_block);
        // Unreachable so no point reloading variables here,
        // just undo the bookkeeping.
        self.clobber_stack
            .retain(|n| !clobber.writes.contains_key(n));
    }

    fn effects(&mut self, t: &impl CheckEffects) -> Effects {
        t.effects(
            &self.custom_block_effects,
            &|v| self.vars.get_type(v),
            &|n| self.get_local_type(n),
            &mut |_| {}, // We don't care if it returns early
            &mut |_, _| {},
            &|i| self.args_list[i].into(),
            &|l| self.lists.get_type(l),
        )
    }

    fn effects_with_early_returns(&mut self, t: impl CheckEffects) -> Effects {
        let mut early_eff: Option<Effects> = None;
        let var_ty = &|v| self.vars.get_type(v);
        let mut effects = t.effects(
            &self.custom_block_effects,
            var_ty,
            &|n| self.get_local_type(n),
            &mut |e| {
                if let Some(early) = &mut early_eff {
                    early.merge(&e, var_ty);
                } else {
                    early_eff = Some(e);
                }
            },
            &mut |_, _| {},
            &|i| self.args_list[i].into(),
            &|l| self.lists.get_type(l),
        );
        if let Some(early_eff) = early_eff {
            effects.merge(&early_eff, var_ty);
        }
        effects
    }

    fn call_stack_pop(&mut self, builder: &mut FunctionBuilder<'_>) -> Value {
        let inst = self.call_function(
            builder,
            callbacks::repeat_stack::STACK_POP,
            &[I64],
            &[I64],
            &[self.jit_args.loop_stack_ptr],
        );
        builder.inst_results(inst)[0]
    }

    fn call_stack_push(&mut self, builder: &mut FunctionBuilder<'_>, incremented: Value) {
        self.call_function(
            builder,
            callbacks::repeat_stack::STACK_PUSH,
            &[I64, I64],
            &[],
            &[self.jit_args.loop_stack_ptr, incremented],
        );
    }

    pub fn control_if(
        &mut self,
        condition: &Input,
        builder: &mut FunctionBuilder<'_>,
        then: &[ScratchBlock],
    ) {
        let effects = self.effects(&then);
        self.control_if_inner(
            condition,
            |compiler, builder, n| n.get_bool(compiler, builder),
            &effects,
            builder,
            |compiler, builder| {
                for block in then {
                    compiler.compile_block(block, builder);
                }
            },
        );
    }

    fn control_if_inner<T>(
        &mut self,
        condition: &T,
        condition_get: impl Fn(&mut Compiler, &mut FunctionBuilder, &T) -> Value,
        effects: &Effects,
        builder: &mut FunctionBuilder<'_>,
        compile_then: impl FnOnce(&mut Compiler, &mut FunctionBuilder),
    ) {
        let inside_block = builder.create_block();
        let end_block = builder.create_block();
        let final_params = effects.create_params(builder, end_block, &*self.vars);

        // Before the code runs...
        let direct_params = self.generate_params(builder, &final_params);

        let condition = condition_get(self, builder, condition);
        builder
            .ins()
            .brif(condition, inside_block, &[], end_block, &direct_params);

        builder.switch_to_block(inside_block);
        let old_vars = self.vars.clone_box();
        let old_consts = self.constants.clone();
        compile_then(self, builder);

        // After the code runs...
        let end_params = self.generate_params(builder, &final_params);
        builder.ins().jump(end_block, &end_params);
        builder.switch_to_block(end_block);
        if effects.yields {
            self.constants.clear();
        } else {
            self.constants = old_consts;
        }

        if !self.vars.uses_block_params() && effects.is_unknown {
            self.vars.reinit(
                builder,
                &mut self.constants,
                self.memory,
                &Effects::unknown(),
            );
        } else {
            self.vars = old_vars;
            self.vars.extend(final_params);
        }
    }

    fn generate_params(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        final_params: &Vec<(Ptr, VariableSlot)>,
    ) -> Vec<BlockArg> {
        let mut direct_params = Vec::new();
        if !self.vars.uses_block_params() {
            return direct_params;
        }

        for (ptr, param) in final_params {
            let val = self.vars.get(*ptr, builder, &mut self.constants);
            match param.val {
                ScratchValue::Num(_) => {
                    let ScratchValue::Num(v) = val.val else {
                        panic!(
                            "Not a number? Some type checking went wrong ({ptr:?} val: {val:?})"
                        );
                    };
                    direct_params.push(v.into());
                }
                ScratchValue::Bool(_) => {
                    let ScratchValue::Bool(v) = val.val else {
                        panic!("Not a bool? Some type checking went wrong ({ptr:?} val: {val:?})");
                    };
                    direct_params.push(v.into());
                }
                ScratchValue::String(_) => {
                    let ScratchValue::String(s) = val.val else {
                        panic!(
                            "Not a string? Some type checking went wrong ({ptr:?} val: {val:?})"
                        );
                    };
                    let [i1, i2] = s.0;
                    direct_params.push(i1.into());
                    direct_params.push(i2.into());
                }
                ScratchValue::Object(_) => {
                    let [i1, i2, i3] = val.val.get_object(builder, &mut self.constants).0;
                    direct_params.push(i1.into());
                    direct_params.push(i2.into());
                    direct_params.push(i3.into());
                }
            }
        }
        direct_params
    }

    pub fn control_if_else(
        &mut self,
        condition: &Input,
        builder: &mut FunctionBuilder<'_>,

        then_blocks: &[ScratchBlock],
        else_blocks: &[ScratchBlock],
    ) {
        let effects = self
            .effects(&then_blocks)
            .or(&self.effects(&else_blocks), &|v| self.vars.get_type(v));

        let then_block = builder.create_block();
        let else_block = builder.create_block();
        let end_block = builder.create_block();

        let final_params = effects.create_params(builder, end_block, &*self.vars);

        let condition = condition.get_bool(self, builder);
        builder
            .ins()
            .brif(condition, then_block, &[], else_block, &[]);

        let old_consts = self.constants.clone();
        let old_vars = self.vars.clone_box();

        builder.switch_to_block(then_block);
        for block in then_blocks {
            self.compile_block(block, builder);
        }

        let then_params = self.generate_params(builder, &final_params);
        builder.ins().jump(end_block, &then_params);

        builder.switch_to_block(else_block);
        self.constants = old_consts.clone();
        self.vars = old_vars.clone_box();
        for block in else_blocks {
            self.compile_block(block, builder);
        }

        let else_params = self.generate_params(builder, &final_params);
        builder.ins().jump(end_block, &else_params);

        builder.switch_to_block(end_block);
        if effects.yields {
            self.constants.clear();
        } else {
            self.constants = old_consts;
        }
        if !self.vars.uses_block_params() && effects.is_unknown {
            self.vars.reinit(
                builder,
                &mut self.constants,
                self.memory,
                &Effects::unknown(),
            );
        } else {
            self.vars = old_vars;
            self.vars.extend(final_params);
        }
    }

    pub fn control_repeat_until(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        input: &Input,
        body: &[ScratchBlock],
    ) {
        let condition_block = builder.create_block();
        let loop_block = builder.create_block();
        let end_block = builder.create_block();

        let mut effects = self.effects(&body);
        // Also consider condition (evaluated every iteration)
        effects.sequence(&self.effects(input), &|v| self.vars.get_type(v));

        let clobber = self.vars_to_avoid_clobbering(builder, &effects);

        let final_params = effects.create_params(builder, condition_block, &*self.vars);

        let entry_params = self.generate_params(builder, &final_params);
        builder.ins().jump(condition_block, &entry_params);

        let old_vars = self.vars.clone_box();
        self.vars.extend(final_params.clone());
        builder.switch_to_block(condition_block);

        let condition = input.get_bool(self, builder);
        builder
            .ins()
            .brif(condition, end_block, &[], loop_block, &[]);

        builder.switch_to_block(loop_block);
        let old_constants = self.constants.clone();

        for block in body {
            self.compile_block(block, builder);
        }
        let loop_params = self.generate_params(builder, &final_params);
        builder.ins().jump(condition_block, &loop_params);

        builder.switch_to_block(end_block);
        self.vars = old_vars;
        self.vars.extend(final_params);
        self.constants = old_constants;

        // Reload everything that was only written indirectly inside the loop.
        self.clobber_stack
            .retain(|n| !clobber.writes.contains_key(n));
        let unknown = Effects::unknown();
        self.vars.reinit(
            builder,
            &mut self.constants,
            self.memory,
            if !self.vars.uses_block_params() && effects.is_unknown {
                &unknown
            } else {
                &clobber
            },
        );
    }

    /// An example is worth a thousand words:
    ///
    /// ```txt
    /// fn bar() {
    ///     x += 1;
    /// }
    ///
    /// fn foo() {
    ///     x = 0;
    ///     repeat 1000000 {
    ///         bar();
    ///     }
    ///     print(x);
    /// }
    /// ```
    ///
    /// The compiler knows that bar may change x (indirectly),
    /// and that foo cares about x's value.
    ///
    /// Naively, this means we have to make x's current value visible
    /// to bar and reload it after every call:
    ///
    /// ```txt
    /// x = 0;
    /// repeat 1000000 {
    ///     save_to_global_memory(x);
    ///     bar();
    ///     x = load_from_global_memory(x);
    /// }
    /// print(x)
    /// ```
    ///
    /// However, foo does not need to observe x's updated value until
    /// after the loop. We can therefore save x once before entering the
    /// loop and reload it once after:
    ///
    /// ```txt
    /// x = 0;
    /// save_to_global_memory(x);
    /// repeat 1000000 {
    ///     bar();
    /// }
    /// x = load_from_global_memory(x);
    /// print(x);
    /// ```
    ///
    /// This lets us avoid repeatedly saving and reloading variables whose
    /// values are only needed after the loop.
    fn vars_to_avoid_clobbering(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        effects: &Effects,
    ) -> Effects {
        let clobber: HashMap<Ptr, VariableWrite> = effects
            .writes
            .iter()
            // Only optimize *indirect* writes. If x is directly
            // accessed by `bar` within the loop body, we have to
            // keep it up-to-date for every iteration.
            .filter(|(ptr, write)| !write.direct && !effects.reads.contains(ptr))
            // Skip this optimization if we already applied it in a higher scope
            .filter(|(ptr, _)| !self.clobber_stack.contains(ptr))
            .map(|(ptr, write)| {
                (
                    *ptr,
                    VariableWrite {
                        direct: true,
                        ..*write
                    },
                )
            })
            .collect();

        self.clobber_stack.extend(clobber.keys().cloned());
        let clobber = Effects {
            writes: clobber,
            ..Effects::new()
        };
        self.vars
            .save(builder, &mut self.constants, self.memory, &clobber);

        if let Some(target) = self.inline_jump_stack.last_mut() {
            for (ptr, write) in &clobber.writes {
                target
                    .clobbers
                    .writes
                    .entry(*ptr)
                    .and_modify(|existing| *existing = existing.merge(*write))
                    .or_insert(*write);
            }
        }

        clobber
    }

    /// See [`ScratchBlock::LocalsWith`] for a brief overview.
    pub fn control_locals_with(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        locals: &[Input],
        blocks: &Vec<ScratchBlock>,
    ) {
        let early_returns = blocks.iter().any(|n| {
            let mut ret = false;
            n.walk(
                &mut |n| {
                    if let ScratchBlock::ControlStopThisScript = n {
                        ret = true;
                    }
                    true
                },
                false,
            );
            ret
        });

        let locals = locals
            .iter()
            .map(|n| {
                (
                    n.get_value(self, builder),
                    n.get_skip(
                        &mut |n| self.vars.get_type(n),
                        &|n| self.get_local_type(n),
                        &|n| self.lists.get_type(n),
                        &|i| self.args_list[i].into(),
                    ),
                )
            })
            .collect();

        // TODO: Implement move semantics so we don't clone this stuff

        self.locals_stack.push(locals);

        let end_state = early_returns.then(|| {
            let effects = self.effects_with_early_returns(blocks.as_slice());
            let end_block = builder.create_block();
            let final_params = effects.create_params(builder, end_block, &*self.vars);
            let old_consts = self.constants.clone();
            let old_vars = self.vars.clone_box();
            self.inline_jump_stack.push(InlineJumpTarget {
                block: end_block,
                params: final_params,
                clobbers: Effects::new(),
            });
            (effects, old_consts, old_vars)
        });

        for block in blocks {
            self.compile_block(block, builder);
        }

        if let Some((effects, old_consts, old_vars)) = end_state {
            let mut target = self
                .inline_jump_stack
                .pop()
                .expect("inline_jump_stack should have the target we just pushed");

            let end_params = self.generate_params(builder, &target.params);
            builder.ins().jump(target.block, &end_params);
            builder.switch_to_block(target.block);

            if effects.yields {
                self.constants.clear();
            } else {
                self.constants = old_consts;
            }
            self.vars = old_vars;

            // Only reinit indirect-only clobbers; variables in `target.params`
            // are already passed via block args (and may have direct writes
            // after the loop that weren't saved to memory).
            for (ptr, _) in &target.params {
                target.clobbers.writes.remove(ptr);
            }
            if !target.clobbers.writes.is_empty() {
                self.vars
                    .reinit(builder, &mut self.constants, self.memory, &target.clobbers);
            }

            self.vars.extend(target.params);
        }

        let stack = self
            .locals_stack
            .pop()
            .expect("stack should have an element, we just pushed earlier");

        for (v, _) in stack {
            v.drop_in_code(self, builder);
        }
    }
}
