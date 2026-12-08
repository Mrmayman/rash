use ecow::EcoString;

use crate::{
    ScratchObject,
    callbacks::op::random_int_upto,
    data_types::{ScratchCmp, string_to_number},
    lists::{ListElement, ScratchList, ScratchListDummy},
};

declare_module!(
    "list.rs",
    10,
    clear_obj,
    clear_num,
    clear_bool,
    clear_str,
    push_obj,
    push_num,
    push_bool,
    push_str,
    as_value_obj,
    as_value_num,
    as_value_bool,
    as_value_str,
    index_of_obj,
    index_of_num,
    index_of_bool,
    index_of_str,
    normalize_index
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

pub unsafe extern "C" fn as_value_obj(lst: *const ScratchList<ScratchObject>, out: *mut EcoString) {
    as_value(lst, out, false);
}
pub unsafe extern "C" fn as_value_num(lst: *const ScratchList<f64>, out: *mut EcoString) {
    as_value(lst, out, false);
}
pub extern "C" fn as_value_bool(lst: *const ScratchList<bool>, out: *mut EcoString) {
    as_value(lst, out, true);
}
pub extern "C" fn as_value_str(lst: *const ScratchList<EcoString>, out: *mut EcoString) {
    as_value(lst, out, false);
}

fn as_value<T: ListElement>(lst: *const ScratchList<T>, out: *mut EcoString, always_join: bool) {
    let lst = unsafe { &*lst };

    let strings: Vec<EcoString> = lst.iter().map(ListElement::to_scratch_string).collect();
    let join_space = always_join || strings.iter().any(|s| s.len() != 1);

    let mut result = EcoString::new();
    for (i, item) in strings.iter().enumerate() {
        if i > 0 && join_space {
            result.push(' ');
        }

        result.push_str(item);
    }

    unsafe {
        out.write(result);
    }
}

pub extern "C" fn index_of_obj(
    lst: *const ScratchList<ScratchObject>,
    i1: i64,
    i2: i64,
    i3: i64,
) -> i64 {
    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    list_index_of(lst, &obj)
}
pub extern "C" fn index_of_num(lst: *const ScratchList<f64>, i: f64) -> i64 {
    list_index_of(lst, &i)
}
pub extern "C" fn index_of_bool(lst: *const ScratchList<bool>, i: i64) -> i64 {
    list_index_of(lst, &(i == 1))
}
pub extern "C" fn index_of_str(lst: *const ScratchList<EcoString>, s: *const EcoString) -> i64 {
    let s: EcoString = unsafe { s.read() };
    list_index_of(lst, &s)
}

fn list_index_of<T: ListElement + ScratchCmp>(lst: *const ScratchList<T>, i: &T) -> i64 {
    let lst = unsafe { &*lst };
    lst.iter()
        .position(|x| x.scratch_cmp(i).is_eq())
        .map(|index| (index + 1) as i64)
        .unwrap_or_default()
}

pub extern "C" fn normalize_index(lst: *const ScratchListDummy, i1: i64, i2: i64, i3: i64) -> i64 {
    let lst = unsafe { &*lst };
    let len = lst.len as i64;

    let obj: ScratchObject = unsafe { std::mem::transmute([i1, i2, i3]) };
    match obj {
        ScratchObject::Number(n) => n as i64,
        ScratchObject::Bool(b) => i64::from(b),
        ScratchObject::String(s) if s == "last" => len,
        ScratchObject::String(s) if s == "random" || s == "any" => random_int_upto(len),
        ScratchObject::String(s) => string_to_number(&s) as i64,
    }
}
