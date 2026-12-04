use crate::ThinPtr;

/// For static packages, they all share a single `'static` `PackageArena`.
/// For dynamic packages, each has its own `PackageArena` which is cleaned up when its package is.
#[repr(C, align(16))]
pub struct PackageArena {
    /// Size of `data` in bytes
    size: u64,
    /// A function pointer to be called to clean up this package arena.
    /// `None` for the static package arena.
    ///
    /// # Safety
    ///
    /// Should only be called by the GC when no references remain to this
    cleanup: Option<unsafe fn(ThinPtr<PackageArena>)>,
    data: [u8],
}

impl PackageArena {
    /// Returns the list as a reference with the arena's lifetime if the list is in the arena.
    /// If the list is not from this arena (and is not empty), returns `None`.
    #[expect(unsafe_code)]
    pub fn list_to_ref<T>(&self, list: ArenaList<T>) -> Option<&[T]> {
        let list = list.as_ptr();
        if list.is_empty() {
            return Some(&[]);
        }
        // Addresses and not pointers: until the list is known to be in the
        // arena, there is no allocation that its end is known to be within.
        let arena = self.data.as_ptr_range();
        let list_start = list.cast::<u8>().addr();
        let list_size = ::core::mem::size_of::<T>().checked_mul(list.len())?;
        let list_end = list_start.checked_add(list_size)?;

        if arena.start.addr() <= list_start && list_end <= arena.end.addr() {
            // SAFETY: all of the list is in the arena, which holds its
            // elements for as long as it is borrowed.
            Some(unsafe { &*list })
        } else {
            None
        }
    }
}

/// A list that a [`PackageArena`] holds the elements of.
#[repr(C)]
pub struct ArenaList<T> {
    len: u64,
    ptr: Option<ThinPtr<[T]>>,
}
// Not derived: a derive would ask that `T` be `Copy`, and the list does not
// own its elements.
impl<T> Clone for ArenaList<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ArenaList<T> {}

impl<T> ArenaList<T> {
    pub const fn len(&self) -> u64 {
        self.len
    }
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// If empty, will return a nullptr with length metadata 0
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a list in memory has no more elements than a `usize` counts"
    )]
    pub const fn as_ptr(self) -> *const [T] {
        match self.ptr {
            Some(ptr) => {
                debug_assert!(self.len != 0);
                ::core::ptr::slice_from_raw_parts(ptr.addr().cast().as_ptr(), self.len as usize)
            }
            None => {
                debug_assert!(self.len == 0);
                ::core::ptr::slice_from_raw_parts(::core::ptr::null(), 0)
            }
        }
    }
}

// TODO: this is a terrible `O(n)` implementation that should be fixed
#[repr(transparent)]
pub struct ArenaMap<K, V>(ArenaList<(K, V)>);

// Rust tests: where a list is in memory cannot be observed from BAML.
#[cfg(test)]
mod tests {
    use std::{
        alloc::{Layout, alloc_zeroed, dealloc},
        mem,
        ptr::{self, NonNull},
    };

    use super::{ArenaList, PackageArena};
    use crate::ThinPtr;

    /// Aligned as an arena is, so that a pointer to a slice of these can be
    /// cast to a pointer to an arena.
    #[repr(align(16))]
    struct Start;

    /// An arena that holds four numbers, freed when dropped.
    struct Arena(NonNull<u8>);

    impl Arena {
        const NUMBERS: usize = 4;
        /// The size and the cleanup, then the numbers.
        const HEADER: usize = 16;
        const LAYOUT: Layout = match Layout::from_size_align(Self::HEADER + 8 * Self::NUMBERS, 16) {
            Ok(layout) => layout,
            Err(_) => unreachable!(),
        };

        #[expect(unsafe_code)]
        fn new() -> Self {
            // SAFETY: the layout has a non-zero size.
            let arena = Self(NonNull::new(unsafe { alloc_zeroed(Self::LAYOUT) }).unwrap());
            let wide = arena.wide();
            // SAFETY: the allocation is that of an arena of four numbers, and
            // nothing else refers to it yet.
            unsafe {
                (&raw mut (*wide).size).write(8 * Self::NUMBERS as u64);
                (&raw mut (*wide).cleanup).write(None);
                assert_eq!(Layout::for_value(&*wide), Self::LAYOUT);
                for index in 0..Self::NUMBERS {
                    arena.numbers().add(index).write(index as u64 + 1);
                }
            }
            arena
        }

        /// A cast from a slice keeps its length and not the type of its
        /// elements.
        fn wide(&self) -> *mut PackageArena {
            ptr::slice_from_raw_parts_mut(self.0.cast::<Start>().as_ptr(), 8 * Self::NUMBERS)
                as *mut PackageArena
        }

        #[expect(unsafe_code)]
        fn get(&self) -> &PackageArena {
            // SAFETY: written in `new`, and not written again.
            unsafe { &*self.wide() }
        }

        /// Where the first number is.
        #[expect(unsafe_code)]
        fn numbers(&self) -> *mut u64 {
            // SAFETY: the numbers follow the header.
            unsafe { self.0.add(Self::HEADER).cast::<u64>().as_ptr() }
        }
    }

    impl Drop for Arena {
        #[expect(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: allocated in `new` with this layout.
            unsafe { dealloc(self.0.as_ptr(), Self::LAYOUT) }
        }
    }

    #[expect(unsafe_code)]
    fn list(start: *mut u64, len: u64) -> ArenaList<u64> {
        // SAFETY: a `ThinPtr` is a transparent wrapper of the address.
        let start =
            unsafe { mem::transmute::<NonNull<u64>, ThinPtr<[u64]>>(NonNull::new(start).unwrap()) };
        ArenaList {
            len,
            ptr: Some(start),
        }
    }

    #[test]
    #[expect(unsafe_code)]
    fn a_list_is_in_an_arena_only_if_all_of_it_is() {
        let arena = Arena::new();
        let numbers = arena.numbers();
        let in_arena = |list| arena.get().list_to_ref(list);

        assert_eq!(in_arena(list(numbers, 4)), Some(&[1, 2, 3, 4][..]));
        // SAFETY: every address below is in the allocation or at its end.
        unsafe {
            assert_eq!(in_arena(list(numbers.add(2), 2)), Some(&[3, 4][..]));
            // Starts in the arena and runs past its end.
            assert_eq!(in_arena(list(numbers.add(2), 3)), None);
            // Starts where the arena ends.
            assert_eq!(in_arena(list(numbers.add(4), 1)), None);
            // Starts in the header of the arena.
            assert_eq!(in_arena(list(numbers.sub(1), 2)), None);
        }
        // So long that where it ends is not an address.
        assert_eq!(in_arena(list(numbers, u64::MAX)), None);
        let empty = ArenaList::<u64> { len: 0, ptr: None };
        assert_eq!(in_arena(empty), Some(&[][..]));
    }
}
