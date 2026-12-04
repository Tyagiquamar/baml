use bitflags::bitflags;

use crate::{Object, ThinPtr, TruncatedTypeTag};

/// Unsynchronized access.
/// Accessors may either have a single mutable reference or any number of immutable references.
#[derive(Clone, Copy)]
#[repr(C, align(16))]
pub struct Value {
    pub header: ValueHeader,
    pub payload: ValuePayload,
}
const _: () = assert!(::core::mem::size_of::<Value>() == 16);
const _: () = assert!(::core::mem::align_of::<Value>() == 16);

#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct ValueHeader {
    type_tag: TruncatedTypeTag,
    payload: [u8; 3],
    flags: ValueHeaderFlags,
}
const _: () = assert!(::core::mem::size_of::<ValueHeader>() == 8);
/// All eight bytes are initialized in every [`Value`], whatever it holds, so
/// that a payload can be stored and loaded as one word.
#[derive(Clone, Copy)]
pub union ValuePayload {
    pub null: (),
    pub omitted: (),
    pub int: i64,
    pub float: f64,
    pub boolean: bool,
    pub ptr: ThinPtr<Object>,
}
const _: () = assert!(::core::mem::size_of::<ValuePayload>() == 8);

bitflags! {
    #[derive(Clone, Copy)]
    pub struct ValueHeaderFlags: u8 {
        const IS_PANIC = 1 << 6;
        const BUSY = 1 << 7;
    }
}

impl Value {
    /// The header word of a slot that a worker holds: only the
    /// [`BUSY`](ValueHeaderFlags::BUSY) flag.
    pub(crate) const BUSY_WORD: u64 = {
        let mut header = [0; 8];
        header[::core::mem::offset_of!(ValueHeader, flags)] = ValueHeaderFlags::BUSY.bits();
        u64::from_ne_bytes(header)
    };

    /// The header word, then the payload word.
    #[expect(unsafe_code)]
    pub(crate) const fn to_words(self) -> [u64; 2] {
        // SAFETY: a value is sixteen initialized bytes with no padding.
        unsafe { ::core::mem::transmute::<Self, [u64; 2]>(self) }
    }

    /// # Safety
    ///
    /// The words are those [`Self::to_words`] gave for one value.
    #[expect(unsafe_code)]
    pub(crate) const unsafe fn from_words(words: [u64; 2]) -> Self {
        // SAFETY: every bit pattern is a header and a payload; that the two
        // belong together is the caller's contract.
        unsafe { ::core::mem::transmute::<[u64; 2], Self>(words) }
    }
}
