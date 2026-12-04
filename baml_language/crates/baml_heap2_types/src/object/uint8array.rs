use crate::{ObjectHeader, ThinArc};

/// Mutable but not resizable
#[repr(C, align(16))]
pub struct BytesObject {
    pub header: ObjectHeader,
    pub len: u64,
    pub text: Option<ThinArc<[u8]>>,
}
