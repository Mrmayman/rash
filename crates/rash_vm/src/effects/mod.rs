use std::collections::HashMap;

use crate::{Input, ListId, Ptr, ScratchBlock, runtime::CustomBlockId};

mod effect;
#[cfg(test)]
mod tests;
mod vartypes;
pub use effect::{Effects, SkipFlags, VariableWrite};
pub use vartypes::{CallSiteInfo, TypeLattice, VarType, VarTypeChecked, VarTypeMaybe};

pub trait CheckEffects<T: TypeLattice = VarTypeChecked> {
    fn effects(
        &self,
        block_eff: &impl Fn(CustomBlockId) -> Effects<T>,
        var_ty: &dyn Fn(Ptr) -> VariableWrite<T>,
        local_ty: &dyn Fn(usize) -> VariableWrite<T>,
        throw_early_ret: &mut dyn FnMut(Effects<T>),
        throw_call_func: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
        args_list: &dyn Fn(usize) -> VariableWrite<T>,
        list_ty: &dyn Fn(ListId) -> VariableWrite<T>,
    ) -> Effects<T>;
}

/// Computes the fixpoint effects of a loop body so that reads occurring before
/// writes in the loop observe values written on prior iterations.
#[allow(clippy::too_many_arguments)]
fn analyze_loop_effects<T: TypeLattice>(
    input: Option<&Input>,
    blocks: &[ScratchBlock],
    c: &impl Fn(CustomBlockId) -> Effects<T>,
    outer_v: &dyn Fn(Ptr) -> VariableWrite<T>,
    lc: &dyn Fn(usize) -> VariableWrite<T>,
    e: &mut dyn FnMut(Effects<T>),
    f: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
    args: &dyn Fn(usize) -> VariableWrite<T>,
    li: &dyn Fn(ListId) -> VariableWrite<T>,
) -> Effects<T> {
    let mut loop_vars: HashMap<Ptr, VariableWrite<T>> = HashMap::new();
    let mut early_rets: Vec<Effects<T>> = Vec::new();
    let mut call_sites: Vec<(CustomBlockId, CallSiteInfo<T>)> = Vec::new();
    let mut final_effects;

    loop {
        early_rets.clear();
        call_sites.clear();

        let loop_v = |ptr: Ptr| loop_vars.get(&ptr).copied().unwrap_or_else(|| outer_v(ptr));

        let input_eff = input
            .map(|i| {
                i.effects(
                    c,
                    &loop_v,
                    lc,
                    &mut |ret| early_rets.push(ret),
                    &mut |id, cs| call_sites.push((id, cs)),
                    args,
                    li,
                )
            })
            .unwrap_or_else(Effects::new);

        let body_eff = blocks.effects(
            c,
            &loop_v,
            lc,
            &mut |ret| early_rets.push(ret),
            &mut |id, cs| call_sites.push((id, cs)),
            args,
            li,
        );

        final_effects = input_eff.then(&body_eff, &loop_v);

        let mut widened = false;
        for (ptr, write) in &final_effects.writes {
            let prev = loop_vars
                .get(&ptr)
                .copied()
                .unwrap_or_else(|| outer_v(*ptr));
            let merged = prev.merge(*write);
            if merged != prev {
                loop_vars.insert(*ptr, merged);
                widened = true;
            }
        }

        if !widened {
            break;
        }
    }

    for ret in early_rets {
        e(ret);
    }
    for (id, cs) in call_sites {
        f(id, cs);
    }

    final_effects
}

impl<T: TypeLattice> CheckEffects<T> for ScratchBlock {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects<T>,
        v: &dyn Fn(Ptr) -> VariableWrite<T>,
        lc: &dyn Fn(usize) -> VariableWrite<T>,
        e: &mut dyn FnMut(Effects<T>),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
        args: &dyn Fn(usize) -> VariableWrite<T>,
        li: &dyn Fn(ListId) -> VariableWrite<T>,
    ) -> Effects<T> {
        match self {
            ScratchBlock::VarSet(ptr, input) => input.effects(c, v, lc, e, f, args, li).then(
                &Effects::with_write(*ptr, input.expected_type(&v, &lc, &li, &args)),
                v,
            ),
            ScratchBlock::VarChange(ptr, input) => {
                let increment =
                    Effects::with_write(*ptr, VariableWrite::new(T::NUMBER, SkipFlags::NAN));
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

            ScratchBlock::ControlIf(input, blocks) => {
                let mut final_effects = input
                    .effects(c, v, lc, e, f, args, li)
                    .then(&blocks.effects(c, v, lc, e, f, args, li), v);
                final_effects.may_not_happen = true;
                final_effects
            }
            ScratchBlock::ControlRepeat(input, blocks) => {
                let mut final_effects = input.effects(c, v, lc, e, f, args, li).then(
                    &analyze_loop_effects(None, blocks, c, v, lc, e, f, args, li),
                    v,
                );
                final_effects.may_not_happen = true;
                final_effects
            }
            ScratchBlock::ControlRepeatUntil(input, blocks) => {
                let mut final_effects =
                    analyze_loop_effects(Some(input), blocks, c, v, lc, e, f, args, li);
                final_effects.may_not_happen = true;
                final_effects
            }
            ScratchBlock::LocalsWith(inputs, blocks) => {
                let mut input_effects: Option<Effects<T>> = None;
                for i in inputs {
                    let e = i.effects(c, v, lc, e, f, args, li);
                    if let Some(eff) = &mut input_effects {
                        eff.sequence(&e, v);
                    } else {
                        input_effects = Some(e);
                    }
                }

                input_effects.unwrap_or_else(Effects::new).then(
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
                // Guaranteed to run at least once
                analyze_loop_effects(None, blocks, c, v, lc, e, f, args, li)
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
                let mut code_eff = c(*id);
                let tail = if code_eff.yields || code_eff.is_unknown {
                    Effects::that_yields()
                } else {
                    code_eff.set_direct(false);
                    code_eff
                };
                call_args.effects(c, v, lc, e, f, args, li).then(&tail, v)
            }
            ScratchBlock::ScreenRefresh => Effects::that_yields(),
            ScratchBlock::ControlWaitUntil(i) => i
                .effects(c, v, lc, e, f, args, li)
                .then(&Effects::that_yields(), v),

            ScratchBlock::ListClear(list) => Effects::with_list_untyped_write(*list),
            ScratchBlock::ListPush(list, i) => i.effects(c, v, lc, e, f, args, li).then(
                &Effects::with_list_write(*list, i.expected_type(&v, &lc, &li, &args)),
                v,
            ),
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

impl<T: TypeLattice, U: CheckEffects<T>> CheckEffects<T> for Vec<U> {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects<T>,
        v: &dyn Fn(Ptr) -> VariableWrite<T>,
        l: &dyn Fn(usize) -> VariableWrite<T>,
        e: &mut dyn FnMut(Effects<T>),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
        args: &dyn Fn(usize) -> VariableWrite<T>,
        li: &dyn Fn(ListId) -> VariableWrite<T>,
    ) -> Effects<T> {
        self.as_slice().effects(c, v, l, e, f, args, li)
    }
}

impl<T: TypeLattice, U: CheckEffects<T>> CheckEffects<T> for &[U] {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects<T>,
        v: &dyn Fn(Ptr) -> VariableWrite<T>,
        l: &dyn Fn(usize) -> VariableWrite<T>,
        e: &mut dyn FnMut(Effects<T>),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
        args: &dyn Fn(usize) -> VariableWrite<T>,
        li: &dyn Fn(ListId) -> VariableWrite<T>,
    ) -> Effects<T> {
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

impl<T: TypeLattice> CheckEffects<T> for Input {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects<T>,
        v: &dyn Fn(Ptr) -> VariableWrite<T>,
        l: &dyn Fn(usize) -> VariableWrite<T>,
        e: &mut dyn FnMut(Effects<T>),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
        args: &dyn Fn(usize) -> VariableWrite<T>,
        li: &dyn Fn(ListId) -> VariableWrite<T>,
    ) -> Effects<T> {
        match self {
            Input::Block(block) => block.effects(c, v, l, e, f, args, li),
            Input::Obj(_) => Effects::new(),
        }
    }
}

impl<T: TypeLattice> CheckEffects<T> for &Input {
    fn effects(
        &self,
        c: &impl Fn(CustomBlockId) -> Effects<T>,
        v: &dyn Fn(Ptr) -> VariableWrite<T>,
        l: &dyn Fn(usize) -> VariableWrite<T>,
        e: &mut dyn FnMut(Effects<T>),
        f: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
        args: &dyn Fn(usize) -> VariableWrite<T>,
        li: &dyn Fn(ListId) -> VariableWrite<T>,
    ) -> Effects<T> {
        match self {
            Input::Block(block) => block.effects(c, v, l, e, f, args, li),
            Input::Obj(_) => Effects::new(),
        }
    }
}

pub fn analyze<T: TypeLattice>(
    code: &impl CheckEffects<T>,
    block_eff: &impl Fn(CustomBlockId) -> Effects<T>,
    var_ty: &dyn Fn(Ptr) -> VariableWrite<T>,
    throw_call_func: &mut dyn FnMut(CustomBlockId, CallSiteInfo<T>),
    args: &dyn Fn(usize) -> VariableWrite<T>,
    list_ty: &dyn Fn(ListId) -> VariableWrite<T>,
) -> Effects<T> {
    let mut other_eff: Option<Effects<T>> = None;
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
