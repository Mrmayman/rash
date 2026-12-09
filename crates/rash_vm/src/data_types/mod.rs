//! # Scratch Data Types
//! This module contains the data types used in the interpreter.
//! The data types are:
//! - Number: A 64 bit floating point number.
//! - String: A UTF-8 string.
//! - Bool: A boolean value.
//!
//! This module aims to accurately mirror the behaviour of
//! the Scratch programming language, both in terms of the
//! types themselves and the conversion behaviour between them.
//!
//! Side note: This module is probably the best documented part
//! of the entire project lol.

use std::cmp::Ordering;

use colored::Colorize;
use ecow::{EcoString, eco_format, string::ToEcoString};

use crate::effects::{SkipFlags, VarType};

#[cfg(test)]
mod tests;

// const _: () = {
//     let [a, b] = unsafe { std::mem::transmute::<EcoString, [u64; 2]>(EcoString::new()) };
//     assert!(a == 0 && b == 0, "empty string must be zero bytes");
// };

/// The enum variant data type used to represent dynamically typed
/// objects in the interpreter.
///
/// There are a few methods to convert between the different types,
/// that accurately mirror the behaviour of the Scratch programming language.
#[repr(C, u64)]
#[derive(PartialEq, Clone)]
pub enum ScratchObject {
    Number(f64),       // 0
    String(EcoString), // 1
    Bool(bool),        // 2
}

impl Default for ScratchObject {
    fn default() -> Self {
        ScratchObject::String(EcoString::new())
    }
}

impl From<f64> for ScratchObject {
    fn from(value: f64) -> Self {
        ScratchObject::Number(value)
    }
}

impl From<EcoString> for ScratchObject {
    fn from(value: EcoString) -> Self {
        ScratchObject::String(value)
    }
}

impl From<bool> for ScratchObject {
    fn from(value: bool) -> Self {
        ScratchObject::Bool(value)
    }
}

const _E: () = {
    assert!(std::mem::size_of::<ScratchObject>() == 24);
};

// Debugging code for checking if the objects are being dropped
// Lets you know when the object is being dropped by the JIT compiled code
// impl Drop for ScratchObject {
//     fn drop(&mut self) {
//         let bytes = unsafe { std::mem::transmute::<&Self, &crate::input_primitives::RtObj>(&self) };
//         println!(
//             "Dropping self: {self:?} (bytes: {:X} {:X} {:X} {:X})",
//             bytes[0] as i32 as i64, bytes[1], bytes[2], bytes[3]
//         );
//         if let ScratchObject::String(s) = self {
//             let mut n = String::new();
//             std::mem::swap(&mut n, s);
//             std::mem::forget(n);
//         }
//     }
// }

pub const ID_NUMBER: i64 = 0;
pub const ID_STRING: i64 = 1;
pub const ID_BOOL: i64 = 2;

impl std::fmt::Debug for ScratchObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{}", n.to_string().bright_green().bold()),
            Self::String(s) => write!(
                f,
                "{}{}{}",
                "\"".yellow(),
                s.bright_yellow().bold(),
                "\"".yellow()
            ),
            Self::Bool(b) => write!(f, "{}", b.to_string().cyan()),
        }
    }
}

impl ScratchObject {
    /// Checks if the `ScratchObject` is heap allocated.
    #[must_use]
    pub fn is_heap_allocated(&self) -> bool {
        matches!(self, ScratchObject::String(_))
    }

    /// Gets the data type of the `ScratchObject`.
    #[must_use]
    pub fn get_type(&self) -> VarType {
        match self {
            ScratchObject::Number(_) => VarType::Number,
            ScratchObject::String(_) => VarType::String,
            ScratchObject::Bool(_) => VarType::Bool,
        }
    }

    #[must_use]
    pub fn get_skip(&self) -> SkipFlags {
        let sn = if !self.convert_to_number().is_nan() {
            SkipFlags::NAN
        } else {
            SkipFlags::empty()
        };
        let su = if self.skip_utf16() {
            SkipFlags::UTF16
        } else {
            SkipFlags::empty()
        };
        su | sn
    }

    /// Gets a number from a `ScratchObject` using implicit convertion.
    /// Supports `0x` hexadecimal and `0b` binary literal strings.
    ///
    /// # Examples
    /// ```
    /// # use rash_vm::ScratchObject;
    /// assert_eq!(ScratchObject::Number(2.0).convert_to_number(), 2.0);
    /// assert_eq!(ScratchObject::String("5".into()).convert_to_number(), 5.0);
    /// assert_eq!(ScratchObject::String("0x10".into()).convert_to_number(), 16.0);
    /// assert_eq!(ScratchObject::String("0b10".into()).convert_to_number(), 2.0);
    /// assert_eq!(ScratchObject::String("something".into()).convert_to_number(), 0.0);
    /// assert_eq!(ScratchObject::Bool(true).convert_to_number(), 1.0);
    /// ```
    #[inline]
    #[must_use]
    pub fn convert_to_number(&self) -> f64 {
        match self {
            ScratchObject::Number(number) => *number,
            ScratchObject::String(string) => string_to_number(string),
            ScratchObject::Bool(boolean) => {
                if *boolean {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn convert_to_number_with_decimal_check(&self) -> (f64, bool) {
        let decimal = match self {
            ScratchObject::Number(n) => n.fract() != 0.0,
            ScratchObject::String(s) => s.contains('.'),
            ScratchObject::Bool(_) => false,
        };
        (self.convert_to_number(), decimal)
    }

    /// Gets a bool from a `ScratchObject` using implicit convertion.
    ///
    /// # Rules
    /// - All non zero and NaN numbers are truthy.
    /// - All strings except for "false" and "0" are truthy.
    ///
    /// # Examples
    /// ```
    /// # use rash_vm::ScratchObject;
    /// assert_eq!(ScratchObject::Number(1.0).convert_to_bool(), true);
    /// assert_eq!(
    ///     ScratchObject::Number(std::f64::NAN).convert_to_bool(),
    ///     false
    /// );
    /// assert_eq!(ScratchObject::Number(0.0).convert_to_bool(), false);
    /// assert_eq!(ScratchObject::Number(-0.0).convert_to_bool(), true);
    /// assert_eq!(
    ///     ScratchObject::String("true".into()).convert_to_bool(),
    ///     true
    /// );
    /// assert_eq!(ScratchObject::String("something".into()).convert_to_bool(), true);
    /// assert_eq!(ScratchObject::String("false".into()).convert_to_bool(), false);
    /// assert_eq!(ScratchObject::String("0".into()).convert_to_bool(), false);
    /// assert_eq!(ScratchObject::String("0.0".into()).convert_to_bool(), true);
    /// assert_eq!(ScratchObject::String("".into()).convert_to_bool(), false);
    /// assert_eq!(ScratchObject::Bool(true).convert_to_bool(), true);
    /// assert_eq!(ScratchObject::Bool(false).convert_to_bool(), false);
    /// ```
    #[inline]
    #[must_use]
    pub fn convert_to_bool(&self) -> bool {
        match self {
            ScratchObject::Number(n) => !(n.is_nan() || (*n == 0.0 && n.is_sign_positive())),
            ScratchObject::String(s) => s != "0" && s.to_lowercase() != "false" && !s.is_empty(),
            ScratchObject::Bool(b) => *b,
        }
    }

    /// Converts a `ScratchObject` to a string.
    ///
    /// Not to be confused with any `Display` implementations
    /// as that is for pretty-printing whereas this is for conversion
    /// in the actual interpreter.
    ///
    /// # Examples
    /// ```
    /// # use rash_vm::ScratchObject;
    /// assert_eq!(ScratchObject::Number(0.0).convert_to_string(), "0");
    /// assert_eq!(ScratchObject::Number(6.9).convert_to_string(), "6.9");
    /// assert_eq!(ScratchObject::Number(2e22).convert_to_string(), "2e+22");
    /// assert_eq!(ScratchObject::Number(2e-22).convert_to_string(), "2e-22");
    /// assert_eq!(ScratchObject::Bool(true).convert_to_string(), "true");
    /// assert_eq!(ScratchObject::Bool(false).convert_to_string(), "false");
    /// ```
    #[inline]
    #[must_use]
    pub fn convert_to_string(&self) -> EcoString {
        match self {
            ScratchObject::Number(num) => number_to_string(*num),
            ScratchObject::String(s) => s.clone(),
            ScratchObject::Bool(true) => "true".into(),
            ScratchObject::Bool(false) => "false".into(),
        }
    }

    #[must_use]
    pub fn skip_utf16(&self) -> bool {
        if let ScratchObject::String(s) = self {
            s.is_ascii()
        } else {
            true
        }
    }
}

#[inline]
#[must_use]
pub fn number_to_string(num: f64) -> EcoString {
    // If number is bigger than this then represent as exponentials.
    const POSITIVE_EXPONENTIAL_THRESHOLD: f64 = 1e21;
    // If number is smaller than this then represent as exponentials.
    const NEGATIVE_EXPONENTIAL_THRESHOLD: f64 = 2e-6;

    if num == 0.0 {
        "0".into()
    } else if num.is_infinite() {
        if num.is_sign_positive() {
            "Infinity".into()
        } else {
            "-Infinity".into()
        }
    } else if num.abs() >= POSITIVE_EXPONENTIAL_THRESHOLD {
        // Number so big it is exponential
        // Eg: 1000000000000000000000 is 1e+21
        let formatted = eco_format!("{num:e}");
        if formatted.contains("e-") {
            formatted
        } else {
            // Rust formats it as 1e21, ignoring the plus
            // So we must add it ourselves to match Scratch
            formatted.replace("e", "e+")
        }
    } else if num.abs() < NEGATIVE_EXPONENTIAL_THRESHOLD {
        // Number so small it is exponential
        // Eg: 0.0000001 is 1e-7
        eco_format!("{num:e}")
    } else {
        num.to_eco_string()
    }
}

#[inline]
#[must_use]
pub fn string_to_number(string: &str) -> f64 {
    let s = string.parse().unwrap_or_else(|_| {
        // Couldn't parse the string normally, so it must be typed strangely.
        // Checking some edge cases.

        let lowercase = string.to_lowercase();
        let string = lowercase.trim();

        if string.starts_with("0x") {
            convert_base_literal(string, 16)
        } else if string.starts_with("0b") {
            convert_base_literal(string, 2)
        } else if string.starts_with("0o") {
            convert_base_literal(string, 8)
        } else {
            Default::default()
        }
    });
    if s.is_nan() { 0.0 } else { s }
}

/// Takes in string such as "0x10" or "0b10" and converts it to number.
///
/// Converts to a number based on the base. Hexadecimal is base 16, binary is base 2
fn convert_base_literal(string: &str, base: u32) -> f64 {
    let hex_number = string.get(2..).unwrap_or_default(); // Cuts off the "0x" or "0b"
    if hex_number.starts_with('+') || hex_number.starts_with('-') {
        return 0.0; // Real Scratch behaviour btw
    }
    f64::from(u32::from_str_radix(hex_number, base).unwrap_or_default())
}

/// - NaN == NaN
/// - NaN > any non-NaN
/// - any non-NaN < NaN
/// - other: follow normal IEE semantics
pub fn scratch_num_cmp(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.partial_cmp(&b).unwrap(),
    }
}

pub trait ScratchCmp {
    fn scratch_cmp(&self, other: &Self) -> Ordering;
}

impl ScratchCmp for ScratchObject {
    fn scratch_cmp(&self, other: &Self) -> Ordering {
        #[inline]
        fn makebool(b: bool) -> f64 {
            if b { 1.0 } else { 0.0 }
        }

        #[inline]
        fn check_str(a: &ScratchObject, cmp_str: &mut bool, n: &mut f64) {
            match a {
                ScratchObject::Number(num) => *n = *num,
                ScratchObject::String(s) => {
                    if s.is_empty() || s.trim().is_empty() {
                        *cmp_str = true;
                    }
                    if let Ok(p) = s.parse::<f64>() {
                        if p.is_nan() {
                            *cmp_str = true;
                        } else {
                            *n = p;
                        }
                    } else {
                        *cmp_str = true;
                    }
                }
                ScratchObject::Bool(b) => *n = f64::from(u8::from(*b)),
            }
        }

        let a = self;
        let b = other;

        match (a, b) {
            (ScratchObject::Number(a), ScratchObject::Number(b)) => {
                return scratch_num_cmp(*a, *b);
            }
            (ScratchObject::Number(a), ScratchObject::Bool(b)) => {
                return scratch_num_cmp(*a, makebool(*b));
            }
            (ScratchObject::Bool(b), ScratchObject::Number(a)) => {
                return scratch_num_cmp(makebool(*b), *a);
            }
            (ScratchObject::Bool(a), ScratchObject::Bool(b)) => return a.cmp(b),
            _ => {}
        }

        let mut cmp_str = false;
        let mut n1 = 0.0f64;
        let mut n2 = 0.0f64;

        // even if both are strings, we still have
        // to try comparing them as numbers
        check_str(a, &mut cmp_str, &mut n1);
        if !cmp_str {
            check_str(b, &mut cmp_str, &mut n2);
        }

        if cmp_str {
            let s1 = a.convert_to_string().to_lowercase();
            let s2 = b.convert_to_string().to_lowercase();
            return s1.cmp(&s2);
        }

        scratch_num_cmp(n1, n2)
    }
}

impl ScratchCmp for f64 {
    fn scratch_cmp(&self, other: &Self) -> Ordering {
        scratch_num_cmp(*self, *other)
    }
}

impl ScratchCmp for bool {
    fn scratch_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl ScratchCmp for EcoString {
    fn scratch_cmp(&self, other: &Self) -> Ordering {
        #[inline]
        fn check_str(s: &str, cmp_str: &mut bool, n: &mut f64) {
            if s.is_empty() || s.trim().is_empty() {
                *cmp_str = true;
            }
            if let Ok(p) = s.parse::<f64>() {
                if p.is_nan() {
                    *cmp_str = true;
                } else {
                    *n = p;
                }
            } else {
                *cmp_str = true;
            }
        }

        let a = self;
        let b = other;

        let mut cmp_str = false;
        let mut n1 = 0.0f64;
        let mut n2 = 0.0f64;

        // even if both are strings, we still have
        // to try comparing them as numbers
        check_str(a, &mut cmp_str, &mut n1);
        if !cmp_str {
            check_str(b, &mut cmp_str, &mut n2);
        }

        if cmp_str {
            let s1 = a.to_lowercase();
            let s2 = b.to_lowercase();
            return s1.cmp(&s2);
        }

        scratch_num_cmp(n1, n2)
    }
}
