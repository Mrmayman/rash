mod utils;

use utils::run_code;

use crate::{
    Input, Ptr, ScratchBlock, ScratchObject,
    builder::{c_if, c_repeat, gt, set},
    effects::VarType,
};

mod cmp;
mod control;
mod math;

fn set_vars(input: Vec<Input>) -> Vec<ScratchBlock> {
    input
        .into_iter()
        .enumerate()
        .map(|(i, input)| set(Ptr(i), input))
        .collect()
}

#[test]
fn str_ops() {
    let memory = run_code(set_vars(vec![
        ScratchBlock::OpStrJoin("hello".into(), "world".into()).into(),
        ScratchBlock::OpStrJoin("hello".into(), 1.0.into()).into(),
        ScratchBlock::OpStrJoin(1.0.into(), "world".into()).into(),
        ScratchBlock::OpStrJoin(true.into(), 2.0.into()).into(),
        ScratchBlock::OpStrLen(true.into()).into(),
        ScratchBlock::OpStrLen("💀".into()).into(),
        ScratchBlock::OpStrLetterOf(2.0.into(), "hello".into()).into(),
        ScratchBlock::OpStrLetterOf(0.0.into(), "hello".into()).into(),
        ScratchBlock::OpStrLetterOf(1.0.into(), "💀".into()).into(),
        ScratchBlock::OpStrContains("Hello World".into(), "World".into()).into(),
        ScratchBlock::OpStrContains("Hello World".into(), "world".into()).into(),
        ScratchBlock::OpStrContains("Hello World".into(), "Hi".into()).into(),
        ScratchBlock::OpStrJoin("".into(), true.into()).into(), // real bug btw
        ScratchBlock::OpStrLetterOf(
            1.0.into(),
            ScratchBlock::OpStrJoin("💀".into(), "".into()).into(),
        )
        .into(),
        ScratchBlock::OpStrLetterOf((-1.0).into(), "hello".into()).into(),
        ScratchBlock::OpStrLetterOf((-1.0).into(), "💀".into()).into(),
        ScratchBlock::OpStrLetterOf(100.0.into(), "hello".into()).into(),
        ScratchBlock::OpStrLetterOf(100.0.into(), "💀".into()).into(),
    ]));

    assert_eq!(memory[4].get_type(), VarType::Number);

    assert_eq!(memory[0].convert_to_string(), "helloworld");
    assert_eq!(memory[1].convert_to_string(), "hello1");
    assert_eq!(memory[2].convert_to_string(), "1world");
    assert_eq!(memory[3].convert_to_string(), "true2");
    assert_eq!(memory[4].convert_to_number(), 4.0);

    // Skull emoji takes 2 chars in Scratch.
    assert_eq!(memory[5].convert_to_number(), 2.0);

    assert_eq!(memory[6].convert_to_string(), "e");
    assert_eq!(memory[7].convert_to_string(), "");

    // memory[8] isn't valid unicode. There is no way to test this.
    assert_eq!(memory[8].convert_to_string().chars().count(), 1);

    assert!(memory[9].convert_to_bool());
    assert!(memory[10].convert_to_bool());
    assert!(!memory[11].convert_to_bool());
    assert_eq!(memory[12].convert_to_string(), "true");
    assert_eq!(memory[13].convert_to_string().chars().count(), 1);
    assert_eq!(memory[14].convert_to_string(), "");
    assert_eq!(memory[15].convert_to_string(), "");
    assert_eq!(memory[16].convert_to_string(), "");
    assert_eq!(memory[17].convert_to_string(), "");
}

#[test]
fn pi() {
    let memory = run_code(crate::builder::program_pi());

    assert_eq!(memory[0].convert_to_number(), -3.1415916535897743);
    assert_eq!(memory[1].convert_to_number(), 2000001.0);
    assert_eq!(memory[2].convert_to_number(), 1000000.0);
}

#[test]
fn random() {
    let memory = run_code(vec![
        set(Ptr(0), ScratchBlock::OpRandom(0.0.into(), 100.0.into())),
        set(Ptr(1), ScratchBlock::OpRandom(1.0.into(), 2.5.into())),
        set(Ptr(2), ScratchBlock::OpRandom("1".into(), "2".into())),
        set(Ptr(3), ScratchBlock::OpRandom("1.0".into(), "2".into())),
        c_repeat(
            100_000.0,
            vec![set(
                Ptr(4),
                ScratchBlock::OpRandom(0.0.into(), 100.0.into()),
            )],
        ),
    ]);

    assert!(memory[0].convert_to_number() >= 0.0);
    assert!(memory[0].convert_to_number() <= 100.0);
    assert_eq!(memory[0].convert_to_number().fract(), 0.0);

    assert!(memory[1].convert_to_number() >= 1.0);
    assert!(memory[1].convert_to_number() <= 2.5);
    assert_ne!(memory[1].convert_to_number().fract(), 0.0);

    assert!(memory[2].convert_to_number() >= 1.0);
    assert!(memory[2].convert_to_number() <= 2.0);
    assert_eq!(memory[2].convert_to_number().fract(), 0.0);

    assert!(memory[3].convert_to_number() >= 1.0);
    assert!(memory[3].convert_to_number() <= 2.0);
    assert_ne!(memory[3].convert_to_number().fract(), 0.0);

    assert!(memory[4].convert_to_number() >= 0.0);
    assert!(memory[4].convert_to_number() <= 100.0);
    assert_eq!(memory[4].convert_to_number().fract(), 0.0);
}

#[test]
fn negative_zero_is_truthy() {
    // Real bug btw
    let memory = run_code(vec![
        set(Ptr(0), -0.0),
        c_if(Ptr(0), vec![set(Ptr(1), 1.0)]),
        // Also verify the literal path
        c_if(-0.0, vec![set(Ptr(2), 1.0)]),
    ]);
    assert_eq!(memory[1].convert_to_number(), 1.0);
    assert_eq!(memory[2].convert_to_number(), 1.0);
}

#[test]
fn bool_ops() {
    fn check_and(memory: &[ScratchObject], offset: usize) {
        assert!(memory[offset + 0].convert_to_bool());
        assert!(!memory[offset + 1].convert_to_bool());
        assert!(!memory[offset + 2].convert_to_bool());
        assert!(!memory[offset + 3].convert_to_bool());
    }

    fn check_or(memory: &[ScratchObject], offset: usize) {
        assert!(memory[offset + 0].convert_to_bool());
        assert!(memory[offset + 1].convert_to_bool());
        assert!(memory[offset + 2].convert_to_bool());
        assert!(!memory[offset + 3].convert_to_bool());
    }

    // Testing multiple data types as this caused a real bug earlier
    let memory = run_code(set_vars(vec![
        // Bools
        ScratchBlock::OpAnd(true.into(), true.into()).into(),
        ScratchBlock::OpAnd(true.into(), false.into()).into(),
        ScratchBlock::OpAnd(false.into(), true.into()).into(),
        ScratchBlock::OpAnd(false.into(), false.into()).into(),
        ScratchBlock::OpOr(true.into(), true.into()).into(),
        ScratchBlock::OpOr(true.into(), false.into()).into(),
        ScratchBlock::OpOr(false.into(), true.into()).into(),
        ScratchBlock::OpOr(false.into(), false.into()).into(),
        ScratchBlock::OpNot(true.into()).into(),
        ScratchBlock::OpNot(false.into()).into(),
        // Numbers
        ScratchBlock::OpNot(1.0.into()).into(),
        ScratchBlock::OpNot(0.0.into()).into(),
        ScratchBlock::OpAnd(1.0.into(), 1.0.into()).into(),
        ScratchBlock::OpAnd(1.0.into(), 0.0.into()).into(),
        ScratchBlock::OpAnd(0.0.into(), 1.0.into()).into(),
        ScratchBlock::OpAnd(0.0.into(), 0.0.into()).into(),
        ScratchBlock::OpOr(1.0.into(), 1.0.into()).into(),
        ScratchBlock::OpOr(1.0.into(), 0.0.into()).into(),
        ScratchBlock::OpOr(0.0.into(), 1.0.into()).into(),
        ScratchBlock::OpOr(0.0.into(), 0.0.into()).into(),
        // Strings
        ScratchBlock::OpAnd("true".into(), "true".into()).into(),
        ScratchBlock::OpAnd("true".into(), "false".into()).into(),
        ScratchBlock::OpAnd("false".into(), "true".into()).into(),
        ScratchBlock::OpAnd("false".into(), "false".into()).into(),
        ScratchBlock::OpOr("true".into(), "true".into()).into(),
        ScratchBlock::OpOr("true".into(), "false".into()).into(),
        ScratchBlock::OpOr("false".into(), "true".into()).into(),
        ScratchBlock::OpOr("false".into(), "false".into()).into(),
        ScratchBlock::OpNot("true".into()).into(),
        ScratchBlock::OpNot("false".into()).into(),
    ]));

    check_and(&memory, 0);
    check_or(&memory, 4);

    assert!(!memory[8].convert_to_bool());
    assert!(memory[9].convert_to_bool());
    assert!(!memory[10].convert_to_bool());
    assert!(memory[11].convert_to_bool());

    check_and(&memory, 12);
    check_or(&memory, 16);
    check_and(&memory, 20);
    check_or(&memory, 24);

    assert!(!memory[28].convert_to_bool());
    assert!(memory[29].convert_to_bool());
}

#[test]
fn bool_return() {
    let memory = run_code(vec![set(
        Ptr(0),
        ScratchBlock::OpAnd(gt(3.0, 2.0).into(), false.into()),
    )]);
    assert_eq!(memory[0].convert_to_number(), 0.0);
}

#[test]
fn inline_args() {
    let memory = run_code(vec![ScratchBlock::InlinedFunction(
        vec![4.0.into()],
        vec![
            set(Ptr(0), ScratchBlock::InlinedFunctionGetArg(0)),
            ScratchBlock::InlinedFunction(
                vec![3.0.into(), "2".into(), true.into()],
                vec![
                    set(Ptr(1), ScratchBlock::InlinedFunctionGetArg(0)),
                    set(Ptr(2), ScratchBlock::InlinedFunctionGetArg(1)),
                    set(Ptr(3), ScratchBlock::InlinedFunctionGetArg(2)),
                    set(Ptr(4), ScratchBlock::InlinedFunctionGetArg(1)),
                    ScratchBlock::InlinedFunction(
                        vec![5.0.into()],
                        vec![set(Ptr(5), ScratchBlock::InlinedFunctionGetArg(0))],
                    ),
                ],
            ),
        ],
    )]);

    assert_eq!(memory[0], ScratchObject::Number(4.0));
    assert_eq!(memory[1], ScratchObject::Number(3.0));
    assert_eq!(memory[2], ScratchObject::String("2".into()));
    assert_eq!(memory[3], ScratchObject::Bool(true));
    assert_eq!(memory[4], ScratchObject::String("2".into()));
    assert_eq!(memory[5], ScratchObject::Number(5.0));
}
