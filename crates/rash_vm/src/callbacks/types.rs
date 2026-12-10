use ecow::EcoString;

use crate::data_types::{ScratchObject, string_to_number};

declare_module!(
    "types.rs",
    6,
    to_bool,
    to_number,
    to_number_from_string,
    to_number_with_decimal_check,
    to_string,
    to_string_from_num,
    to_string_from_bool,
    drop_obj,
    drop_str,
    clone_obj,
    clone_str
);

/// Converts a `ScratchObject` to a boolean as `i64`.
///
/// The object is passed as three `i64`s for a predictable layout in JIT
/// code, so it can be `std::mem::transmute`d back.
pub unsafe extern "C" fn to_bool(i1: i64, i2: i64, i3: i64) -> i64 {
    let i1 = i64::from(i1 as i32);
    debug_assert!(i1 < 4);
    debug_assert!(i1 >= 0);
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    i64::from(obj.convert_to_bool())
}

/// Converts a `ScratchObject` to a number: strings are parsed, booleans
/// become 1/0. Same three-`i64` object layout as [`to_bool`].
pub unsafe extern "C" fn to_number(i1: i64, i2: i64, i3: i64) -> f64 {
    let i1 = i64::from(i1 as i32);
    debug_assert!(i1 < 4);
    debug_assert!(i1 >= 0);
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    obj.convert_to_number()
}

pub unsafe extern "C" fn to_number_from_string(i1: i64, i2: i64) -> f64 {
    let s: EcoString = unsafe { std::mem::transmute([i1, i2]) };
    string_to_number(&s)
}

pub struct DecimalCheck {
    _number: f64,
    _decimal: i64,
}

/// Like [`to_number`], but also reports whether the value has a decimal
/// part, written to `out`. Mainly used by the `OpRandom` block.
pub unsafe extern "C" fn to_number_with_decimal_check(
    i1: i64,
    i2: i64,
    i3: i64,
    out: *mut DecimalCheck,
) {
    let i1 = i64::from(i1 as i32);
    debug_assert!(i1 < 4);
    debug_assert!(i1 >= 0);
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    let (n, d) = obj.convert_to_number_with_decimal_check();
    unsafe {
        out.write(DecimalCheck {
            _number: n,
            _decimal: i64::from(d),
        });
    }
}

/// Converts a `ScratchObject` to a string, written to `out`.
/// Same three-`i64` object layout as [`to_bool`].
pub unsafe extern "C" fn to_string(i1: i64, i2: i64, i3: i64, out: *mut EcoString) {
    let i1 = i64::from(i1 as i32);
    debug_assert!(i1 < 4);
    debug_assert!(i1 >= 0);
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    let string = obj.convert_to_string();
    unsafe {
        out.write(string);
    }
}

pub unsafe extern "C" fn to_string_from_num(i1: f64, out: *mut EcoString) {
    let obj = ScratchObject::Number(i1);
    let string = obj.convert_to_string();
    unsafe { out.write(string) }
}

pub unsafe extern "C" fn to_string_from_bool(i1: i64, out: *mut EcoString) {
    let obj = ScratchObject::Bool(i1 != 0);
    let string = obj.convert_to_string();
    unsafe { out.write(string) }
}

/// Frees a `ScratchObject` (releases heap-allocated strings).
/// Called when a variable is overwritten with a new value.
pub unsafe extern "C" fn drop_obj(i1: i64, i2: i64, i3: i64) {
    let _: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    // Dropped
}

pub unsafe extern "C" fn drop_str(i1: i64, i2: i64) {
    let _: EcoString = unsafe { std::mem::transmute([i1, i2]) };
    // Dropped
}

pub unsafe extern "C" fn clone_obj(i1: i64, i2: i64, i3: i64, out: *mut ScratchObject) {
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    let new_obj = obj.clone();
    std::mem::forget(obj);
    unsafe { out.write(new_obj) };
}

pub unsafe extern "C" fn clone_str(i2: i64, i3: i64, out: *mut EcoString) {
    let obj: EcoString = unsafe { std::mem::transmute([i2, i3]) };
    let new_obj = obj.clone();
    std::mem::forget(obj);
    unsafe { out.write(new_obj) };
}
