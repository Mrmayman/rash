use std::cmp::Ordering;

use crate::{compiler::ScratchBlock, input_primitives::Input};

fn pad(indent: usize) -> String {
    " ".repeat(indent * 4)
}

fn body(blocks: &[ScratchBlock], indent: usize) -> String {
    let mut out = String::new();
    for block in blocks {
        out.push_str(&block.format(indent + 1));
        out.push('\n');
    }
    out
}

impl ScratchBlock {
    #[must_use]
    pub fn format(&self, indent: usize) -> String {
        let out = match self {
            ScratchBlock::VarSet(ptr, input) => format!("{ptr:?} = {}", input.format(0)),
            ScratchBlock::VarChange(ptr, input) => format!("{ptr:?} += {}", input.format(0)),
            ScratchBlock::VarRead(ptr) => format!("{ptr:?}"),
            ScratchBlock::ListClear(ptr) => format!("{ptr:?}.clear()"),
            ScratchBlock::ListPush(ptr, input) => format!("{ptr:?}.push({})", input.format(0)),
            ScratchBlock::ListAsValue(ptr) => format!("{ptr:?}.as_value()"),
            ScratchBlock::ListLength(ptr) => format!("{ptr:?}.len()"),
            ScratchBlock::ListContains(ptr, input) => {
                format!("{ptr:?}.contains({})", input.format(0))
            }
            ScratchBlock::ListIndexOf(ptr, input) => {
                format!("{ptr:?}.index_of({})", input.format(0))
            }
            ScratchBlock::ListRead(ptr, input) => format!("{ptr:?}[{}]", input.format(0)),
            ScratchBlock::MotionSetRotationStyle(style) => {
                format!("motion.set_rotation_style({})", style.to_scratch_str())
            }
            ScratchBlock::InlinedFunctionGetArg(n) => format!("l{n}"),
            ScratchBlock::ControlWaitUntil(i) => func_call_inner("wait_until", &[i]),
            ScratchBlock::OpAdd(input, input1) => op_inner("+", input, input1),
            ScratchBlock::OpSub(input, input1) => op_inner("-", input, input1),
            ScratchBlock::OpMul(input, input1) => op_inner("*", input, input1),
            ScratchBlock::OpDiv(input, input1) => op_inner("/", input, input1),
            ScratchBlock::SensingDaysSince2000 => "days_since_2000()".to_owned(),
            ScratchBlock::SensingMouseDown => "is_mouse_down()".to_owned(),
            ScratchBlock::SensingMouseX => "mouse_x()".to_owned(),
            ScratchBlock::SensingMouseY => "mouse_y()".to_owned(),
            ScratchBlock::OpRound(input) => func_call_inner("round", &[input]),
            ScratchBlock::OpStrJoin(input, input1) => func_call_inner("str.join", &[input, input1]),
            ScratchBlock::OpMod(input, input1) => op_inner("mod", input, input1),
            ScratchBlock::OpStrLen(input) => func_call_inner("str.length", &[input]),
            ScratchBlock::OpAnd(input, input1) => op_inner("and", input, input1),
            ScratchBlock::OpNot(input) => func_call_inner("not!", &[input]),
            ScratchBlock::OpOr(input, input1) => op_inner("or", input, input1),
            ScratchBlock::OpFloor(input) => func_call_inner("floor", &[input]),
            ScratchBlock::OpCeil(input) => func_call_inner("ceil", &[input]),
            ScratchBlock::OpAbs(input) => func_call_inner("abs", &[input]),
            ScratchBlock::OpSqrt(input) => func_call_inner("sqrt", &[input]),
            ScratchBlock::OpSin(input) => func_call_inner("sin", &[input]),
            ScratchBlock::OpCos(input) => func_call_inner("cos", &[input]),
            ScratchBlock::OpTan(input) => func_call_inner("tan", &[input]),
            ScratchBlock::OpAsin(input) => func_call_inner("asin", &[input]),
            ScratchBlock::OpAcos(input) => func_call_inner("acos", &[input]),
            ScratchBlock::OpAtan(input) => func_call_inner("atan", &[input]),
            ScratchBlock::OpLn(input) => func_call_inner("ln", &[input]),
            ScratchBlock::OpLog(input) => func_call_inner("log", &[input]),
            ScratchBlock::OpExp(input) => func_call_inner("e^", &[input]),
            ScratchBlock::OpExp10(input) => func_call_inner("10^", &[input]),
            ScratchBlock::OpCmp(input, input1, ord) => {
                let op = match ord {
                    Ordering::Greater => ">",
                    Ordering::Less => "<",
                    Ordering::Equal => "==",
                };
                op_inner(op, input, input1)
            }
            ScratchBlock::OpRandom(input, input1) => func_call_inner("random", &[input, input1]),
            ScratchBlock::OpStrLetterOf(input, input1) => {
                func_call_inner("str.letter_of", &[input, input1])
            }
            ScratchBlock::OpStrContains(input, input1) => {
                func_call_inner("str.contains", &[input, input1])
            }
            ScratchBlock::LogPrint(input) => func_call_inner("print", &[input]),
            ScratchBlock::ControlIf(cond, blocks) => format!(
                "if {} {{\n{}{}}}",
                cond.format(0),
                body(blocks, indent),
                pad(indent),
            ),
            ScratchBlock::ControlIfElse(cond, then_, else_) => format!(
                "if {} {{\n{}{}}} else {{\n{}{}}}",
                cond.format(0),
                body(then_, indent),
                pad(indent),
                body(else_, indent),
                pad(indent),
            ),
            ScratchBlock::InlinedFunction(args, blocks) => {
                if args.is_empty() {
                    format!("def () {{\n{}{}}}", body(blocks, indent), pad(indent))
                } else {
                    let declare = args
                        .iter()
                        .enumerate()
                        .map(|(i, n)| format!("l{i} = {}", n.format(0)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!(
                        "def ({declare}) {{\n{}{}}}",
                        body(blocks, indent),
                        pad(indent)
                    )
                }
            }
            ScratchBlock::ControlRepeat(times, blocks) => format!(
                "repeat {} {{\n{}{}}}",
                times.format(0),
                body(blocks, indent),
                pad(indent),
            ),
            ScratchBlock::ControlForever(blocks) => {
                format!("forever {{\n{}{}}}", body(blocks, indent), pad(indent))
            }
            ScratchBlock::ControlRepeatUntil(cond, blocks) => format!(
                "repeat until {} {{\n{}{}}}",
                cond.format(0),
                body(blocks, indent),
                pad(indent),
            ),
            ScratchBlock::ControlStopThisScript => "return".to_owned(),
            ScratchBlock::FunctionCallNoScreenRefresh(id, args) => format_call(id.0, args, false),
            ScratchBlock::FunctionCallScreenRefresh(id, args) => format_call(id.0, args, true),
            ScratchBlock::FunctionGetArg(idx) => {
                format!("get_arg({idx})")
            }
            ScratchBlock::ScreenRefresh => "yield".to_owned(),
            ScratchBlock::MotionGoToXY(input, input1) => {
                func_call_inner("motion.go_to_xy", &[input, input1])
            }
            ScratchBlock::MotionChangeX(input) => format!("motion.x += {}", input.format(0)),
            ScratchBlock::MotionChangeY(input) => format!("motion.y += {}", input.format(0)),
            ScratchBlock::MotionSetX(input) => format!("motion.x = {}", input.format(0)),
            ScratchBlock::MotionSetY(input) => format!("motion.y = {}", input.format(0)),
            ScratchBlock::MotionGetX => "motion.x".to_owned(),
            ScratchBlock::MotionGetY => "motion.y".to_owned(),
            ScratchBlock::LooksSetShown(show) => if *show {
                "looks.show()"
            } else {
                "looks.hide()"
            }
            .to_owned(),
            ScratchBlock::MotionGetDirection => "motion.direction".to_owned(),
            ScratchBlock::MotionSetDirection(input) => {
                format!("motion.direction = {}", input.format(0))
            }
            ScratchBlock::MotionTurnCw(input) => {
                format!("motion.direction += {}", input.format(0))
            }
            ScratchBlock::MotionTurnCcw(input) => {
                format!("motion.direction -= {}", input.format(0))
            }
            ScratchBlock::MotionMoveSteps(input) => {
                format!("motion.move_steps({})", input.format(0))
            }
        };

        format!("{}{out}", " ".repeat(indent * 4))
    }
}

fn format_call(id: usize, args: &[Input], await_: bool) -> String {
    let args_list = args
        .iter()
        .map(|n| n.format(0))
        .collect::<Vec<_>>()
        .join(", ");
    let await_str = if await_ { ".await" } else { "" };

    format!("call ({id})({args_list}){await_str}")
}

fn func_call_inner(name: &str, inputs: &[&Input]) -> String {
    let mut name = format!("{name}(");
    let len = inputs.len();
    for (i, input) in inputs.iter().enumerate() {
        name.push_str(&input.format(0));
        if i < len - 1 {
            name.push_str(", ");
        }
    }
    name.push(')');
    name
}

fn op_inner(name: &str, a: &Input, b: &Input) -> String {
    format!("({} {name} {})", a.format(0), b.format(0))
}
