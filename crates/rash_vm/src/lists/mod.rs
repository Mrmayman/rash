use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
use std::mem;
use std::num::NonZero;
use std::ptr;

use ecow::EcoString;

use crate::ScratchObject;
use crate::data_types::{ScratchCmp, number_to_string};

mod iter;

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
    ptr: usize,
    len: u32,
    cap: u32,
}

impl ScratchListDummy {
    pub fn from_list<T: ListElement>(list: &ScratchList<T>) -> Self {
        Self {
            ptr: list.buf as usize,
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

/// A `Vec<T>` except:
/// - 1-indexed
/// - Grows by doubling capacity, and starts at capacity 1
/// - Doesn't store garbage data: every slot in `0..cap` is always initialized
///   (so branchless bitmask-based bounds checking is safe)
/// - Out of bounds accesses are ignored or produce default values
/// - Scratch-like equality semantics
/// - Is `repr(C)` so it can be used in JIT code
///
/// # Invariants
///
/// - `buf` always valid and `cap >= 1`.
/// - Slots `0..len` contain valid `T` values.
/// - Slots `len..cap` contain valid "empty" `T` values (from `FEmpty`).
/// - `len <= cap`.
#[repr(C)]
pub struct ScratchList<T: ListElement> {
    buf: *mut T,
    len: u32,
    cap: NonZero<u32>,
}

impl<T: ListElement /*+ std::fmt::Debug*/> Clone for ScratchList<T> {
    fn clone(&self) -> Self {
        let cap = self.cap;
        let buf = Self::alloc_buf(cap);

        unsafe {
            for i in 0..cap.get() as usize {
                let obj = &*self.buf.add(i);
                buf.add(i).write(obj.clone());
            }
        }

        Self {
            buf,
            len: self.len,
            cap,
        }
    }
}

impl<T: ListElement> ScratchList<T> {
    pub fn new() -> Self {
        let buf = Self::alloc_buf(NonZero::new(1).unwrap());
        unsafe { buf.write(T::default()) };
        Self {
            buf,
            len: 0,
            cap: NonZero::new(1).unwrap(),
        }
    }

    pub fn ptr(&mut self) -> *mut T {
        self.buf
    }

    #[inline]
    pub fn len(&self) -> u32 {
        self.len
    }

    #[inline]
    pub fn cap(&self) -> u32 {
        self.cap.get()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn alloc_buf(cap: NonZero<u32>) -> *mut T {
        if mem::size_of::<T>() == 0 {
            return ptr::dangling_mut();
        }
        let layout = Layout::array::<T>(cap.get() as usize).expect("ScratchList capacity overflow");
        let ptr = unsafe { alloc(layout) } as *mut T;
        if ptr.is_null() {
            handle_alloc_error(layout)
        } else {
            ptr
        }
    }

    fn dealloc_buf(buf: *mut T, cap: NonZero<u32>) {
        if mem::size_of::<T>() == 0 {
            return;
        }
        let layout = Layout::array::<T>(cap.get() as usize).expect("ScratchList capacity overflow");
        unsafe { dealloc(buf as *mut u8, layout) };
    }

    /// Grow to twice the current capacity (or 1 if currently empty).
    fn grow(&mut self) {
        let new_cap = self
            .cap
            .checked_mul(NonZero::new(2).unwrap())
            .expect("ScratchList capacity overflow");
        let new_buf = Self::alloc_buf(new_cap);
        let old_cap = self.cap.get() as usize;

        // Move existing values into new buffer.
        unsafe {
            ptr::copy_nonoverlapping(self.buf, new_buf, old_cap);
        }
        // Fill remaining slots with `empty()`.
        unsafe {
            for i in old_cap..new_cap.get() as usize {
                ptr::write(new_buf.add(i), T::default());
            }
        }
        Self::dealloc_buf(self.buf, self.cap);

        self.buf = new_buf;
        self.cap = new_cap;
    }

    /// Appends `value` to the end of the list, growing it if necessary.
    pub fn push(&mut self, value: T) {
        if self.len == self.cap.get() {
            self.grow();
        }
        unsafe {
            let slot = self.buf.add(self.len as usize);
            ptr::drop_in_place(slot); // Drop the "empty"
            ptr::write(slot, value);
        }
        self.len += 1;
    }

    /// Removes the element at `one_idx`, shifting all elements after it to the
    /// left. (1-indexed)
    ///
    /// If out of bounds, this does nothing.
    pub fn delete(&mut self, one_idx: usize) {
        if one_idx == 0 {
            return;
        }
        let idx = one_idx - 1;
        if idx >= self.len as usize {
            return;
        }
        let base = self.buf;
        let len = self.len as usize;
        unsafe {
            let empty = T::default();
            ptr::drop_in_place(base.add(idx));
            let remaining = len - idx - 1;
            if remaining > 0 {
                ptr::copy(base.add(idx + 1), base.add(idx), remaining);
            }
            ptr::write(base.add(len - 1), empty);
        }
        self.len -= 1;
    }

    /// Inserts `value` at `one_idx`, shifting all elements after it to the
    /// right. (1-indexed)
    ///
    /// If out of bounds, this does nothing.
    pub fn insert(&mut self, one_idx: usize, value: T) {
        if one_idx == 0 {
            return;
        }
        let idx = one_idx - 1;
        if idx > self.len as usize {
            return;
        }
        if self.len == self.cap.get() {
            self.grow();
        }
        let base = self.buf;
        let len = self.len as usize;
        unsafe {
            ptr::drop_in_place(base.add(len)); // Drop the "empty" at the end
            let tail = len - idx;
            if tail > 0 {
                ptr::copy(base.add(idx), base.add(idx + 1), tail);
            }
            ptr::write(base.add(idx), value);
        }
        self.len += 1;
    }

    /// Replaces the element at `one_idx` with `value`, if it exists.
    /// (1-indexed)
    ///
    /// If out of bounds, this does nothing.
    pub fn replace(&mut self, one_idx: usize, value: T) {
        // TODO: invent a fast path for this too
        // as it's a common operation
        #[deprecated]
        const _E: () = ();
        _E;

        if one_idx == 0 {
            return;
        }
        let idx = one_idx - 1;
        if idx >= self.len as usize {
            return;
        }
        let base = self.buf;
        unsafe {
            ptr::drop_in_place(base.add(idx));
            ptr::write(base.add(idx), value);
        }
    }

    /// Clears the list (does not deallocate memory).
    pub fn clear(&mut self) {
        let base = self.buf;
        unsafe {
            for i in 0..self.len as usize {
                let empty = T::default();
                ptr::drop_in_place(base.add(i));
                ptr::write(base.add(i), empty);
            }
        }
        self.len = 0;
    }

    pub fn get(&self, one_idx: usize) -> T {
        let zero_idx = one_idx.wrapping_sub(1);
        // Safety: it's non-zero
        let mask = unsafe { (self.cap.get() as usize).unchecked_sub(1) };
        let sanitized_idx = zero_idx & mask;
        let within_bounds = sanitized_idx == zero_idx;

        let live: &T = unsafe { &*self.buf.add(sanitized_idx) };
        let selected: &T = if within_bounds { live } else { &T::default() };
        selected.clone()
    }

    /// Reserves space for at least `n` additional elements,
    /// doubling capacity until enough space is available.
    pub fn reserve(&mut self, n: usize) {
        let required = (self.len as usize)
            .checked_add(n)
            .expect("ScratchList capacity overflow");

        while (self.cap.get() as usize) < required {
            self.grow();
        }
    }
}

impl<T: ListElement + ScratchCmp> ScratchList<T> {
    /// Finds the 1-indexed position of the first element equal to `value`
    /// (using the provided comparison function), or 0 if not found.
    pub fn index_of(&self, target: &T) -> usize {
        let base = self.buf;
        for i in 0..self.len as usize {
            let elem = unsafe { &*base.add(i) }; // Safety: 0..len always in bounds
            if elem.scratch_cmp(target) == std::cmp::Ordering::Equal {
                return i + 1;
            }
        }
        0
    }
}

impl<T: ListElement> Drop for ScratchList<T> {
    fn drop(&mut self) {
        let base = self.buf;
        for i in 0..self.cap.get() as usize {
            unsafe {
                ptr::drop_in_place(base.add(i));
            }
        }
        Self::dealloc_buf(base, self.cap);
    }
}

impl<T: ListElement> FromIterator<T> for ScratchList<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut list = Self::new();
        let iter = iter.into_iter();
        list.reserve(iter.size_hint().0);
        for value in iter {
            list.push(value);
        }
        list
    }
}

impl<T: ListElement + std::fmt::Debug> std::fmt::Debug for ScratchList<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}
