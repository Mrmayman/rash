use crate::lists::ScratchList;

pub struct ScratchListIter<'a, T: Clone + Default> {
    list: &'a ScratchList<T>,
    index: u32,
}

impl<'a, T: Clone + Default> Iterator for ScratchListIter<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.index >= self.list.len {
            return None;
        }

        let index = self.index;
        self.index += 1;

        // SAFETY:
        // - index < len.
        // - Slots 0..len are initialized.
        // - The immutable borrow of the list prevents mutation
        //   or deallocation while the iterator exists.
        Some(unsafe { &*self.list.buf.add(index as usize) })
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = (self.list.len - self.index) as usize;
        (remaining, Some(remaining))
    }
}

impl<T: Clone + Default> ExactSizeIterator for ScratchListIter<'_, T> {}

impl<T: Clone + Default> std::iter::FusedIterator for ScratchListIter<'_, T> {}

impl<T: Clone + Default> ScratchList<T> {
    #[inline]
    pub fn iter(&self) -> ScratchListIter<'_, T> {
        ScratchListIter {
            list: self,
            index: 0,
        }
    }
}

impl<'a, T: Clone + Default> IntoIterator for &'a ScratchList<T> {
    type Item = &'a T;
    type IntoIter = ScratchListIter<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
