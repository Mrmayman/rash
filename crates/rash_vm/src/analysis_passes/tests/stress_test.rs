use crate::{
    Input, ListId, ScratchBlock, Script,
    builder::{c_if, set},
    effects::{CheckEffects, Effects, SkipFlags, VarTypeChecked, VariableWrite},
};

use super::{A, B, X, Y, Z, assert_writes, call, custom_block, project};

#[test]
fn loop_carried_read_before_write_propagates_to_object() {
    // Iteration 1: x=1, y=1, z=0, then x="hello"
    // Iteration 2: y="hello"
    // Iteration 3: z="hello"
    let mut builder = project(vec![custom_block(
        A,
        vec![
            set(X, 1.0),
            ScratchBlock::ControlRepeat(
                10.0.into(),
                vec![
                    set(Z, Input::from(Y)),
                    set(Y, Input::from(X)),
                    set(X, "hello"),
                ],
            ),
        ],
    )]);

    let analysis = builder.analyze();

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Object);
    assert_eq!(analysis.var_types[&Y].ty, VarTypeChecked::Object);
    assert_eq!(analysis.var_types[&Z].ty, VarTypeChecked::Object);
}

#[test]
fn uninitialized_var_written_conditionally_with_string_is_object() {
    // X is absent from original_values -> runtime initial value is Number(0.0).
    // Conditional String write must merge with Number(0.0) -> Object, never String.
    let mut builder = project(vec![custom_block(
        A,
        vec![c_if(true, vec![set(X, "hello")])],
    )]);

    let analysis = builder.analyze();

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Object);
    assert_writes(
        &analysis.custom_blocks[&A].effects,
        &[(X, VarTypeChecked::Object)],
    );
}

#[test]
fn empty_list_read_without_pushes_downgrades_reader_to_object() {
    // Reading an empty list returns "" at runtime, not Number(0.0).
    const L: ListId = ListId(0);
    let mut builder = project(vec![custom_block(
        A,
        vec![set(X, ScratchBlock::ListRead(L, 1.0.into()))],
    )]);

    let analysis = builder.analyze();

    assert_eq!(analysis.list_types[&L].ty, VarTypeChecked::Object);
    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Object);
}

#[test]
fn copy_chain_with_yielding_caller_preserves_number() {
    // Mirrors the Mandelbrot inner loop: X is Number, Y = X, Z = Y, Z = Z + 1,
    // called after a ScreenRefresh (at_site.is_unknown == true).
    let mut builder = project(vec![
        Script::new_green_flag(vec![ScratchBlock::ScreenRefresh, call(A)]),
        custom_block(
            A,
            vec![
                set(Y, Input::from(X)),
                set(Z, Input::from(Y)),
                set(Z, ScratchBlock::OpAdd(Input::from(Z), 1.0.into())),
            ],
        ),
    ]);

    let analysis = builder.analyze_with(false);

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Number);
    assert_eq!(analysis.var_types[&Y].ty, VarTypeChecked::Number);
    assert_eq!(analysis.var_types[&Z].ty, VarTypeChecked::Number);
    assert_writes(
        &analysis.custom_blocks[&A].effects,
        &[(Y, VarTypeChecked::Number), (Z, VarTypeChecked::Number)],
    );
}

#[test]
fn multi_hop_arg_forwarding_infers_and_widens_correctly() {
    // GreenFlag -> A(1.0) -> B(arg0) -> X = arg0
    let mut builder = project(vec![
        Script::new_green_flag(vec![ScratchBlock::FunctionCallNoScreenRefresh(
            A,
            vec![1.0.into()],
        )]),
        Script::new_custom_block(
            vec![ScratchBlock::FunctionCallNoScreenRefresh(
                B,
                vec![ScratchBlock::FunctionGetArg(0).into()],
            )],
            1,
            A,
            false,
        ),
        Script::new_custom_block(vec![set(X, ScratchBlock::FunctionGetArg(0))], 1, B, false),
    ]);

    let analysis = builder.analyze_with(false);
    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Number);

    // Now add a second call passing a Bool -> must widen B's arg and X to Object.
    let mut builder2 = project(vec![
        Script::new_green_flag(vec![
            ScratchBlock::FunctionCallNoScreenRefresh(A, vec![1.0.into()]),
            ScratchBlock::FunctionCallNoScreenRefresh(A, vec![true.into()]),
        ]),
        Script::new_custom_block(
            vec![ScratchBlock::FunctionCallNoScreenRefresh(
                B,
                vec![ScratchBlock::FunctionGetArg(0).into()],
            )],
            1,
            A,
            false,
        ),
        Script::new_custom_block(vec![set(X, ScratchBlock::FunctionGetArg(0))], 1, B, false),
    ]);

    let analysis2 = builder2.analyze_with(false);
    assert_eq!(analysis2.var_types[&X].ty, VarTypeChecked::Object);
}

#[test]
fn global_refine_never_widens_number_to_object() {
    let global = VariableWrite::new(VarTypeChecked::Number, SkipFlags::NAN);
    let site_obj = VariableWrite::default();
    assert_eq!(global.refine(site_obj).ty, VarTypeChecked::Number);

    let site_num_no_nan = VariableWrite::new_no_skip(VarTypeChecked::Number);
    assert_eq!(global.refine(site_num_no_nan).skip, SkipFlags::NAN);

    let global_no_nan = VariableWrite::new_no_skip(VarTypeChecked::Number);
    let site_nan = VariableWrite::new(VarTypeChecked::Number, SkipFlags::NAN);
    assert_eq!(global_no_nan.refine(site_nan).skip, SkipFlags::NAN);
}

#[test]
fn list_push_records_input_reads() {
    const L: ListId = ListId(0);
    let block = ScratchBlock::ListPush(L, Input::from(X));
    let eff: Effects = block.effects(
        &|_| Effects::new(),
        &|_| VariableWrite::default(),
        &|_| VariableWrite::default(),
        &mut |_| {},
        &mut |_, _| {},
        &|_| VariableWrite::default(),
        &|_| VariableWrite::default(),
    );

    assert!(eff.reads.contains(&X));
    assert!(eff.list_writes.contains_key(&L));
}

#[test]
fn large_callee_called_many_times_from_one_script_is_not_inlined() {
    // > 256 AST nodes / 3 = ~90 blocks, called 4 times in one script.
    let big_body: Vec<ScratchBlock> = (0..100).map(|_| set(X, 1.0)).collect();
    let mut builder = project(vec![
        Script::new_green_flag(vec![call(A), call(A), call(A), call(A)]),
        custom_block(A, big_body),
    ]);

    let analysis = builder.analyze();

    // Since A was NOT inlined, A still has call_site info (inlining would remove all calls).
    assert!(!analysis.custom_blocks[&A].call_site.at_site.is_unknown);
}
