use crate::{ObjectHeader, ObjectTail, ThinAccess, ThinPtr, TypeObject, Value};

/// A `map<K, V>`: a table in insertion order.
///
/// The records are in an entries object. Past 8 entries an index object says
/// which record a hash is in; up to 8 are searched by comparing every hash.
#[repr(C, align(16))]
pub struct MapObject {
    pub header: ObjectHeader,
    pub key_ty: ThinPtr<TypeObject>,
    pub value_ty: ThinPtr<TypeObject>,
    /// How many keys the map has.
    pub len: u32,
    /// How many records are used, deleted ones included.
    pub used: u32,
    pub entries: ThinPtr<MapEntriesObject>,
    /// `None` while the entries are few enough to search without one.
    pub index: Option<ThinPtr<MapIndexObject>>,
    /// The slot count of the index, less one.
    pub mask: u32,
    /// How many times the set of keys has changed.
    pub epoch: u32,
}
const _: () = assert!(::core::mem::size_of::<MapObject>() == 64);

#[derive(ThinAccess)]
#[repr(C, align(16))]
pub struct MapEntriesObject {
    pub header: ObjectHeader,
    pub capacity: u64,
    /// Length is `capacity`, in insertion order. A record never used, or
    /// deleted, is all zero.
    ///
    /// The hashes are not here: `capacity` `u32`s follow the records, so that
    /// a small map's probe compares all eight at once.
    pub records: [MapRecord],
}

// SAFETY: there is a record for all of the capacity, used or not. The hashes
// after the records are not part of the tail.
#[expect(unsafe_code)]
unsafe impl ObjectTail for MapEntriesObject {
    unsafe fn tail_len(prefix: &Self) -> u64 {
        prefix.capacity
    }
}

/// The key is a whole [`Value`], so the collector scans entries with no map
/// in hand.
#[repr(C, align(16))]
pub struct MapRecord {
    pub key: Value,
    pub value: Value,
}
const _: () = assert!(::core::mem::size_of::<MapRecord>() == 32);

#[derive(ThinAccess)]
#[repr(C, align(16))]
pub struct MapIndexObject {
    pub header: ObjectHeader,
    /// Twice the capacity of the entries.
    pub slot_count: u64,
    /// Length is `slot_count`. A slot is the hash of a record in the low half
    /// and the record's number plus one in the high half.
    pub slots: [u64],
}

// SAFETY: the tail is the slots.
#[expect(unsafe_code)]
unsafe impl ObjectTail for MapIndexObject {
    unsafe fn tail_len(prefix: &Self) -> u64 {
        prefix.slot_count
    }
}
