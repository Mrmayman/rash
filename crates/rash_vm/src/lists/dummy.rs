use std::{mem, num::NonZero};

use ecow::EcoString;

use crate::{ScratchObject, data_types::number_to_string, lists::ScratchList};

const _A: () = {
    assert!(mem::size_of::<ScratchListDummy>() == mem::size_of::<ScratchList<ScratchObject>>());
    assert!(mem::size_of::<ScratchListDummy>() == mem::size_of::<ScratchList<f64>>());
    assert!(mem::size_of::<ScratchListDummy>() == mem::size_of::<ScratchList<bool>>());
    assert!(mem::size_of::<ScratchListDummy>() == mem::size_of::<ScratchList<EcoString>>());
};

/// An element type a [`ScratchList`] can be specialized to.
///
/// The typed list helpers are generic over this trait, so a layout-
/// incompatible type (for example `String` instead of `EcoString`) is a
/// compile error instead of silent memory corruption.
pub trait ListElement: Clone + Default {
    fn from_object(obj: &ScratchObject) -> Self;
    fn to_object(&self) -> ScratchObject;
    fn to_scratch_string(&self) -> EcoString;
}

impl ListElement for f64 {
    fn from_object(obj: &ScratchObject) -> Self {
        obj.convert_to_number()
    }

    fn to_object(&self) -> ScratchObject {
        ScratchObject::Number(*self)
    }

    fn to_scratch_string(&self) -> EcoString {
        number_to_string(*self)
    }
}

impl ListElement for bool {
    fn from_object(obj: &ScratchObject) -> Self {
        obj.convert_to_bool()
    }

    fn to_object(&self) -> ScratchObject {
        ScratchObject::Bool(*self)
    }

    fn to_scratch_string(&self) -> EcoString {
        if *self { "true".into() } else { "false".into() }
    }
}

impl ListElement for EcoString {
    fn from_object(obj: &ScratchObject) -> Self {
        obj.convert_to_string()
    }

    fn to_object(&self) -> ScratchObject {
        ScratchObject::String(self.clone())
    }

    fn to_scratch_string(&self) -> EcoString {
        self.clone()
    }
}

impl ListElement for ScratchObject {
    fn from_object(obj: &ScratchObject) -> Self {
        obj.clone()
    }

    fn to_object(&self) -> ScratchObject {
        self.clone()
    }

    fn to_scratch_string(&self) -> EcoString {
        self.convert_to_string()
    }
}

#[repr(C)]
pub struct ScratchListDummy {
    pub ptr: *const u8,
    pub len: u32,
    pub cap: u32,
}

impl ScratchListDummy {
    pub fn from_list<T: ListElement>(list: &ScratchList<T>) -> Self {
        Self {
            ptr: list.buf.cast(),
            len: list.len,
            cap: list.cap.get(),
        }
    }

    /// Builds a type-erased list of `T` from initial SB3 objects.
    pub fn from_objects<T: ListElement>(items: &[ScratchObject]) -> Self {
        let list: ScratchList<T> = items.iter().map(T::from_object).collect();
        let dummy = Self::from_list(&list);
        mem::forget(list);
        dummy
    }

    /// Reinterprets this list as `ScratchList<T>` and clones its items.
    ///
    /// # Safety
    /// The list must actually have been allocated with element type `T`.
    pub unsafe fn to_objects<T: ListElement>(&self) -> ScratchList<ScratchObject> {
        let list = self as *const Self as *const ScratchList<T>;
        let list = unsafe { &*list };
        list.into_iter().map(T::to_object).collect()
    }

    /// Drops the list's elements and frees its buffer.
    ///
    /// # Safety
    /// The buffer must have been allocated as `ScratchList<T>` and must not
    /// be used afterwards.
    pub unsafe fn dealloc<T: ListElement>(&self) {
        let list = ScratchList::<T> {
            buf: self.ptr as *mut T,
            len: self.len,
            cap: NonZero::new(self.cap).unwrap(),
        };
        drop(list);
    }

    pub unsafe fn clone_unsafe(&self) -> Self {
        Self {
            ptr: self.ptr,
            len: self.len,
            cap: self.cap,
        }
    }
}
