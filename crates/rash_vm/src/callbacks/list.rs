use ecow::EcoString;

use crate::{ScratchObject, lists::ScratchList};

declare_module!(
    "list.rs", 10, clear_obj, clear_num, clear_bool, clear_str, push_obj, push_num, push_bool,
    push_str
);

pub unsafe extern "C" fn clear_obj(lst: *mut ScratchList<ScratchObject>) {
    unsafe { &mut *lst }.clear();
}

pub unsafe extern "C" fn clear_num(lst: *mut ScratchList<f64>) {
    unsafe { &mut *lst }.clear();
}

pub unsafe extern "C" fn clear_bool(lst: *mut ScratchList<bool>) {
    unsafe { &mut *lst }.clear();
}

pub unsafe extern "C" fn clear_str(lst: *mut ScratchList<EcoString>) {
    unsafe { &mut *lst }.clear();
}

pub unsafe extern "C" fn push_obj(lst: *mut ScratchList<ScratchObject>, i1: i64, i2: i64, i3: i64) {
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    unsafe { &mut *lst }.push(obj);
}

pub unsafe extern "C" fn push_num(lst: *mut ScratchList<f64>, i: f64) {
    unsafe { &mut *lst }.push(i);
}

pub unsafe extern "C" fn push_bool(lst: *mut ScratchList<bool>, i: i64) {
    unsafe { &mut *lst }.push(i == 1);
}

pub unsafe extern "C" fn push_str(lst: *mut ScratchList<EcoString>, s: *mut EcoString) {
    let s: EcoString = unsafe { s.read() };
    unsafe { &mut *lst }.push(s);
}
