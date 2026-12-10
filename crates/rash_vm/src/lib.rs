//! The JIT compiler for Scratch projects. You can manually hook this up
//! to a renderer, or run it headlessly.
//!
//! ```
//! # use rash_vm::{ProjectBuilder, ScratchBlock, Script, SpriteBuilder, SpriteId, RunState};
//! # use std::collections::HashMap;
//!
//! let mut sprite = SpriteBuilder::new();
//! sprite.add_script(
//!     Script::new_green_flag(vec![
//!         ScratchBlock::LogPrint("Hello World".into()),
//!     ]),
//! );
//! // You can also add custom blocks...
//!
//! let mut builder = ProjectBuilder::new();
//! builder.add_sprite(sprite);
//!
//! let mut vm = builder.build();
//! // Make sure `memory` lives as long as `vm`
//!
//! let mut state = RunState::default(); // No graphics operations
//! while !vm.update(&mut state) {}
//! ```

macro_rules! env_config {
    ($name:ident) => {
        pub fn $name() -> bool {
            fn check() -> bool {
                std::env::var(format!("RASH_{}", stringify!($name)).to_uppercase())
                    .is_ok_and(|n| n == "1" || n.eq_ignore_ascii_case("true"))
            }

            static CHECKED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(check);
            *CHECKED
        }
    };
}

/// Runtime configuration controlled by env vars
///
/// Naming: fast_nan -> `RASH_FAST_NAN`
///
/// Set these to 1 or `true` to enable
pub mod config {
    env_config!(fast_nan);
    env_config!(fast_division);
    env_config!(skip_inline);

    env_config!(print_blocks);
    env_config!(print_ir);
    env_config!(profile_frame);
}

mod analysis_passes;
mod blocks;
mod callbacks;
mod compile_fn;
mod compiler;
mod constant_set;
pub mod data_types;
mod effects;
pub mod error;
mod gapvec;
mod input_primitives;
mod jit_func;
mod lists;
pub mod runtime;
mod variable_storage;

#[cfg(test)]
mod tests;

pub use callbacks::print_function_addresses;
pub use compiler::ScratchBlock;
pub use data_types::ScratchObject;
pub use input_primitives::{Input, ListId, Ptr};
pub use rash_core::*;
pub use runtime::{ProjectBuilder, Runtime, Script, SpriteBuilder};

pub fn print_memory(vm: &Runtime) {
    let memory = vm.get_memory();
    println!("\n==== VARS (ptr: 0x{:x}) ====", memory.as_ptr() as usize);

    // Only print the changed values that aren't zero.
    let print_until_idx = memory
        .iter()
        .enumerate()
        .rev()
        .find(|(_, n)| !matches!(**n, ScratchObject::Number(0.0)))
        .map(|(i, _)| i);
    if let Some(print_until_idx) = print_until_idx {
        for (i, obj) in memory.iter().enumerate().take(print_until_idx + 1) {
            println!("var{i}: {obj:?}");
        }
    }
    println!("...: {:?}", ScratchObject::Number(0.0));

    println!("\n==== LISTS ====");
    for id in 0..vm.num_lists() {
        println!("list{id}: {:?}", vm.get_list(ListId(id)));
    }
}

pub fn print_hex<T>(value: &T) {
    let bytes =
        unsafe { std::slice::from_raw_parts(value as *const T as *const u8, size_of::<T>()) };

    for byte in bytes {
        print!("{:02x} ", byte);
    }

    println!();
}

pub mod builder {
    use crate::{Input, Ptr, ScratchBlock};

    #[must_use]
    pub fn program_pi() -> Vec<ScratchBlock> {
        const PI: Ptr = Ptr(0);
        const D: Ptr = Ptr(1);
        const I: Ptr = Ptr(2);

        vec![
            set(PI, 0.0),
            set(D, 1.0),
            set(I, 0.0),
            c_repeat(
                1_000_000.0,
                vec![
                    // PI += ((8 * (I % 2)) - 4) / D
                    change(PI, fdiv(fsub(fmul(8.0, fmod(I, 2.0)), 4.0), D)),
                    change(D, 2.0),
                    change(I, 1.0),
                ],
            ),
        ]
    }

    #[must_use]
    pub fn c_if(input: impl Into<Input>, then: Vec<ScratchBlock>) -> ScratchBlock {
        ScratchBlock::ControlIf(input.into(), then)
    }

    #[must_use]
    pub fn c_if_else(
        input: impl Into<Input>,
        then: Vec<ScratchBlock>,
        else_: Vec<ScratchBlock>,
    ) -> ScratchBlock {
        ScratchBlock::ControlIfElse(input.into(), then, else_)
    }

    #[must_use]
    pub fn c_repeat(times: impl Into<Input>, blocks: Vec<ScratchBlock>) -> ScratchBlock {
        ScratchBlock::ControlRepeat(times.into(), blocks)
    }

    #[must_use]
    pub fn set(ptr: Ptr, input: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::VarSet(ptr, input.into())
    }

    #[must_use]
    pub fn change(ptr: Ptr, value: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::VarChange(ptr, value.into())
    }

    #[must_use]
    pub fn fadd(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpAdd(a.into(), b.into())
    }

    #[must_use]
    pub fn fsub(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpSub(a.into(), b.into())
    }

    #[must_use]
    pub fn fmul(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpMul(a.into(), b.into())
    }

    #[must_use]
    pub fn fdiv(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpDiv(a.into(), b.into())
    }

    #[must_use]
    pub fn fmod(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpMod(a.into(), b.into())
    }

    #[must_use]
    pub fn equal(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpCmp(a.into(), b.into(), std::cmp::Ordering::Equal)
    }

    #[must_use]
    pub fn gt(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpCmp(a.into(), b.into(), std::cmp::Ordering::Greater)
    }

    #[must_use]
    pub fn lt(a: impl Into<Input>, b: impl Into<Input>) -> ScratchBlock {
        ScratchBlock::OpCmp(a.into(), b.into(), std::cmp::Ordering::Less)
    }
}
