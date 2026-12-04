use crate::{ObjectHeader, ObjectTail, ThinAccess, ThinPtr, TypeObject, Value};

/// A `T[]`.
///
/// The elements are in a separate storage object, so the address of the array
/// does not change when it grows.
#[repr(C, align(16))]
pub struct ArrayObject {
    pub header: ObjectHeader,
    pub len: u64,
    /// The element type.
    pub ty: ThinPtr<TypeObject>,
    /// The storage object, not its first element.
    pub ptr: ThinPtr<ArrayStorageObject>,
}
const _: () = assert!(::core::mem::size_of::<ArrayObject>() == 32);

#[derive(ThinAccess)]
#[repr(C, align(16))]
pub struct ArrayStorageObject {
    pub header: ObjectHeader,
    pub capacity: u64,
    /// Length is `capacity`.
    pub data: [Value],
}

// SAFETY: there is an element for all of the capacity, used or not.
#[expect(unsafe_code)]
unsafe impl ObjectTail for ArrayStorageObject {
    unsafe fn tail_len(prefix: &Self) -> u64 {
        prefix.capacity
    }
}
