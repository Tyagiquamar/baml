mod array;
mod bigint;
mod cell;
mod class;
mod enums;
mod function;
mod future;
mod instance;
mod interface;
mod map;
mod package;
mod string;
mod tuple;
mod types;
mod uint8array;

pub use array::*;
pub use baml_heap2_types_macros::ThinAccess;
pub use bigint::*;
use bitflags::bitflags;
pub use cell::*;
pub use class::*;
pub use enums::*;
pub use function::*;
pub use future::*;
pub use instance::*;
pub use interface::*;
pub use map::*;
pub use package::*;
use ptr_meta::Pointee;
pub use string::*;
pub use tuple::*;
pub use types::*;
pub use uint8array::*;

use crate::ThinPtr;

#[derive(Pointee)]
#[repr(C, align(16))]
pub struct Object {
    pub header: ObjectHeader,
    _data: [u8],
}

#[repr(C)]
pub struct ObjectHeader {
    pub layout: ObjectLayout,
    pub flags: ObjectHeaderFlags,
}
const _: () = assert!(::core::mem::size_of::<ObjectHeader>() == 2);

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ObjectLayout {
    Tombstone = 0,
    Instance,
    RustInstance,
    Array,
    ArrayStorage,
    Map,
    MapEntries,
    MapIndex,
    String,
    SmolString,
    StringSlice,
    Type,
    RawFunction,
    RealizedFunction,
    Closure,
    BoundMethod,
    HostClosure,
    Cell,
    Future,
    BigInt,
    Bytes,
    Tuple,
    EnumVariant,
    Class,
    Enum,
    Interface,
    ImplRule,
    ImplRuleTable,
    Package,
}

bitflags! {
    #[derive(Clone, Copy)]
    pub struct ObjectHeaderFlags: u8 {
        const SLICE_MARK = 1 << 0;
    }
}

impl crate::Ref<'_, Object> {
    #[expect(unsafe_code)]
    pub const fn header(self) -> ObjectHeader {
        let addr: ::core::ptr::NonNull<ObjectHeader> = self.addr().cast();
        unsafe { addr.read() }
    }
}
impl crate::Mut<'_, Object> {
    #[expect(unsafe_code)]
    pub const fn header(&self) -> ObjectHeader {
        let addr: ::core::ptr::NonNull<ObjectHeader> = self.addr().cast();
        unsafe { addr.read() }
    }
}

/// Represents an object which is no longer present here.
/// It has either been dropped or has been moved by GC.
#[repr(C, align(16))]
pub struct TombstoneObject {
    pub header: ObjectHeader,
    /// If `None` then the object has been dropped and no references to it should still exist.
    /// Is only `Some` during GC
    pub forward: Option<ThinPtr<Object>>,
}
// Every layout is aligned to 16 bytes, so each is at least that long: there
// is room for a tombstone wherever there is an object.
const _: () = assert!(::core::mem::size_of::<TombstoneObject>() == 16);

/// Writes a freed tombstone over an object when dropped.
struct Entomb(::core::ptr::NonNull<TombstoneObject>);

impl Drop for Entomb {
    #[expect(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: whoever made this has the object to itself, and every
        // layout is aligned as a tombstone is and is no shorter than one.
        unsafe {
            self.0.write(TombstoneObject {
                header: ObjectHeader {
                    layout: ObjectLayout::Tombstone,
                    flags: ObjectHeaderFlags::empty(),
                },
                forward: None,
            });
        }
    }
}

/// How long the unsized tail of a layout is.
///
/// A pointer to an object is thin, so only the object says how many elements
/// follow its fields: in one of those fields, or for a callable in its
/// function.
///
/// # Safety
///
/// `tail_len` returns the number of elements in the tail of the object.
#[expect(unsafe_code)]
pub unsafe trait ObjectTail {
    /// `prefix` is the object with none of its tail: every other field of it
    /// can be read.
    ///
    /// # Safety
    ///
    /// If the length is read from another object, that object is allocated.
    unsafe fn tail_len(prefix: &Self) -> u64;
}

// SAFETY: a sized layout has no tail.
#[expect(unsafe_code)]
unsafe impl<T> ObjectTail for T {
    unsafe fn tail_len(_prefix: &Self) -> u64 {
        0
    }
}

/// Where a `T` lands when it follows one byte, which is the alignment of `T`.
/// `align_of` cannot be asked, because most layouts are unsized.
#[repr(C)]
struct AlignProbe<T: ?Sized> {
    _byte: u8,
    object: T,
}

/// Room for an [`AlignProbe`] to point into.
#[repr(C, align(64))]
struct AlignScratch([u8; 128]);

/// The alignment of `T`.
///
/// # Safety
///
/// `probe` points at an [`AlignScratch`], and `T` is aligned to no more than
/// the size of one.
#[expect(unsafe_code)]
const unsafe fn align_of_pointee<T: ?Sized>(probe: *const AlignProbe<T>) -> usize {
    // SAFETY: only the address of the field is taken, and by the caller's
    // contract it is inside the scratch.
    unsafe {
        (&raw const (*probe).object)
            .cast::<u8>()
            .offset_from_unsigned(probe.cast::<u8>())
    }
}

/// The alignment of a layout, sized or not.
macro_rules! align_of_object {
    ($object:ty) => {
        // A constant, so that a layout aligned past the scratch stops the
        // build where it would otherwise be read out of bounds.
        const {
            let scratch = AlignScratch([0; 128]);
            #[allow(
                clippy::ptr_as_ptr,
                reason = "`cast` takes only sized types, and most layouts are not"
            )]
            let probe = ::core::ptr::slice_from_raw_parts(&raw const scratch, 0)
                as *const AlignProbe<$object>;
            // SAFETY: the probe points at the scratch.
            unsafe { align_of_pointee(probe) }
        }
    };
}

/// Asserts, for every layout an [`ObjectHeader`] can name, what lets an
/// [`Object`] be read as the struct of that layout: the struct is aligned as
/// an `Object` is and has a correctly positioned header.
macro_rules! object_layouts {
    ($($variant:ident => $object:ty),+ $(,)?) => {
        // Every layout is listed: there is no catch-all arm.
        const _: fn(&ObjectLayout) = |layout| match layout {
            $(ObjectLayout::$variant => {})+
        };
        $(
            #[expect(unsafe_code)]
            const _: () = assert!(align_of_object!($object) == align_of_object!(Object));
            const _: () = assert!(::core::mem::offset_of!($object, header) == 0);
            const _: fn(&$object) -> &ObjectHeader = |object| &object.header;

            impl crate::Ref<'_, $object> {
                #[expect(unsafe_code)]
                pub const fn header(self) -> ObjectHeader {
                    let addr: ::core::ptr::NonNull<ObjectHeader> = self.addr().cast();
                    unsafe { addr.read() }
                }
            }
            impl crate::Mut<'_, $object> {
                #[expect(unsafe_code)]
                pub const fn header(&self) -> ObjectHeader {
                    let addr: ::core::ptr::NonNull<ObjectHeader> = self.addr().cast();
                    unsafe { addr.read() }
                }
            }
        )+
        impl crate::Mut<'_, Object> {
            /// Releases any resources held by this object and replaces it with a freed [`TombstoneObject`].
            ///
            /// # Safety
            ///
            /// - The caller must guarantee that no other references exist that might access its data during this call.
            /// - If the object owns something and the length of its tail is read from another object (see [`ObjectTail`]), that object is allocated.
            #[expect(unsafe_code)]
            #[expect(
                clippy::ptr_as_ptr,
                reason = "`cast` takes only sized types, and most layouts are not"
            )]
            pub unsafe fn entomb(self) {
                let header = self.header();
                let start: ::core::ptr::NonNull<TombstoneObject> = self.addr().cast();
                // Dropped once the destructors have run, and also if one of
                // them panics: an object left as it was would be released a
                // second time.
                let _tombstone = Entomb(start);
                match header.layout {
                    $(
                        ObjectLayout::$variant => {
                            // A layout that owns nothing has no destructor to
                            // run, so its length is not worked out: that of a
                            // callable is read from its function, which may
                            // be gone by now.
                            if const { ::core::mem::needs_drop::<$object>() } {
                                // A cast from a slice keeps its length and
                                // not the type of its elements.
                                let start = start.as_ptr();
                                let prefix =
                                    ::core::ptr::slice_from_raw_parts_mut(start, 0) as *mut $object;
                                // SAFETY: the fields before the tail are those
                                // of a live object, and by the caller's
                                // contract whatever says its length is
                                // allocated.
                                let len = unsafe { <$object as ObjectTail>::tail_len(&*prefix) };
                                let len = usize::try_from(len).unwrap_or_else(|_| {
                                    unreachable!("the tail of an object is in memory")
                                });
                                let object =
                                    ::core::ptr::slice_from_raw_parts_mut(start, len) as *mut $object;
                                // SAFETY: the pointer is to the whole object,
                                // which nothing else is using and which is a
                                // tombstone from here on.
                                unsafe { ::core::ptr::drop_in_place(object) };
                            }
                        }
                    )+
                }
            }
        }
    };
}

object_layouts! {
    Tombstone => TombstoneObject,
    Instance => InstanceObject,
    RustInstance => RustInstanceObject,
    Array => ArrayObject,
    ArrayStorage => ArrayStorageObject,
    Map => MapObject,
    MapEntries => MapEntriesObject,
    MapIndex => MapIndexObject,
    String => StringObject,
    SmolString => SmolStringObject,
    StringSlice => StringSliceObject,
    Type => TypeObject,
    RawFunction => RawFunctionObject,
    RealizedFunction => RealizedFunctionObject,
    Closure => ClosureObject,
    BoundMethod => BoundMethodObject,
    HostClosure => HostClosureObject,
    Cell => CellObject,
    Future => FutureObject,
    BigInt => BigIntObject,
    Bytes => BytesObject,
    Tuple => TupleObject,
    EnumVariant => EnumVariantObject,
    Class => ClassObject,
    Enum => EnumObject,
    Interface => InterfaceObject,
    ImplRule => ImplRuleObject,
    ImplRuleTable => ImplRuleTableObject,
    Package => PackageObject,
}

// Rust tests: what an object releases, and what is left where it was, cannot
// be observed from BAML. That a resource is released exactly once is checked
// by running them under Miri, which fails on a leak and on a second release.
#[cfg(test)]
mod tests {
    use std::{
        alloc::{Layout, alloc_zeroed, dealloc},
        mem,
        ptr::{self, NonNull},
        sync::RwLock,
    };

    use super::*;
    use crate::{ThinArc, Value};

    /// Zeroed memory to build an object in, freed when dropped.
    struct Room(NonNull<u8>);

    impl Room {
        const LAYOUT: Layout = match Layout::from_size_align(256, 16) {
            Ok(layout) => layout,
            Err(_) => unreachable!(),
        };

        #[expect(unsafe_code)]
        fn new() -> Self {
            // SAFETY: the layout has a non-zero size.
            Self(NonNull::new(unsafe { alloc_zeroed(Self::LAYOUT) }).unwrap())
        }

        /// Where the object goes. A pointer to a wide layout is made by a
        /// cast from a slice at this address, which keeps the length of the
        /// slice and not the type of its elements.
        fn start(&self) -> *mut TombstoneObject {
            self.0.cast::<TombstoneObject>().as_ptr()
        }

        #[expect(unsafe_code)]
        fn object(&self) -> ThinPtr<Object> {
            // SAFETY: a `ThinPtr` is a transparent wrapper of the address.
            unsafe { mem::transmute::<NonNull<u8>, ThinPtr<Object>>(self.0) }
        }

        /// Whether a freed tombstone is where the object was.
        #[expect(unsafe_code)]
        fn is_freed_tombstone(&self) -> bool {
            // SAFETY: a tombstone was written, or the test fails on what
            // this reads.
            let tombstone = unsafe { self.0.cast::<TombstoneObject>().as_ref() };
            tombstone.header.layout == ObjectLayout::Tombstone && tombstone.forward.is_none()
        }
    }

    impl Drop for Room {
        #[expect(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: allocated in `new` with this layout.
            unsafe { dealloc(self.0.as_ptr(), Self::LAYOUT) }
        }
    }

    fn header(layout: ObjectLayout) -> ObjectHeader {
        ObjectHeader {
            layout,
            flags: ObjectHeaderFlags::empty(),
        }
    }

    /// A pointer that is never followed.
    #[expect(unsafe_code)]
    fn nowhere<T: ?Sized>() -> ThinPtr<T> {
        // SAFETY: a `ThinPtr` is a transparent wrapper of the address.
        unsafe { mem::transmute::<NonNull<TombstoneObject>, ThinPtr<T>>(NonNull::dangling()) }
    }

    #[test]
    #[expect(unsafe_code)]
    fn entomb_releases_what_a_sized_object_owns() {
        let room = Room::new();
        let bytes = ThinArc::<[u8]>::from(&[1, 2, 3][..]);
        // SAFETY: the room is larger than the object and aligned for it.
        unsafe {
            room.start().cast::<BytesObject>().write(BytesObject {
                header: header(ObjectLayout::Bytes),
                len: 3,
                text: Some(bytes.clone()),
            });
        }

        // SAFETY: an object was written, and nothing else refers to it.
        unsafe { room.object().as_mut().entomb() };
        assert!(room.is_freed_tombstone());
        // The reference the object had is gone, and this one is not.
        assert_eq!(&*bytes, [1, 2, 3]);

        // A tombstone owns nothing, so nothing is released a second time.
        // SAFETY: as above.
        unsafe { room.object().as_mut().entomb() };
        assert!(room.is_freed_tombstone());
        assert_eq!(&*bytes, [1, 2, 3]);
    }

    #[test]
    #[expect(unsafe_code)]
    fn entomb_releases_what_the_tail_of_an_object_owns() {
        const METHODS: u32 = 3;
        let room = Room::new();
        let interface =
            ptr::slice_from_raw_parts_mut(room.start(), METHODS as usize) as *mut InterfaceObject;
        // SAFETY: the room is larger than an interface of three methods and
        // aligned for it. Every field that zero is not a value of is written.
        unsafe {
            (&raw mut (*interface).header).write(header(ObjectLayout::Interface));
            (&raw mut (*interface).name).write(SharedStr::from("Shape"));
            (&raw mut (*interface).package).write(nowhere());
            (&raw mut (*interface).namespace_path).write(Some(SharedStr::from("geometry")));
            (&raw mut (*interface).method_count).write(METHODS);
            (&raw mut (*interface).dynamic_rules).write(RwLock::new(None));
            let methods = (&raw mut (*interface).methods).cast::<InterfaceMethod>();
            for (index, name) in ["area", "perimeter", "scale"].into_iter().enumerate() {
                methods.add(index).write(InterfaceMethod {
                    name: SharedStr::from(name),
                    default_fn: None,
                });
            }
        }

        // SAFETY: an object was written, and nothing else refers to it.
        unsafe { room.object().as_mut().entomb() };
        assert!(room.is_freed_tombstone());
    }

    #[test]
    #[expect(unsafe_code)]
    fn a_callable_is_entombed_without_its_function() {
        let room = Room::new();
        let closure = ptr::slice_from_raw_parts_mut(room.start(), 0) as *mut ClosureObject;
        // SAFETY: the room is larger than a closure with no captures and
        // aligned for it. Zero is a call layout.
        unsafe {
            (&raw mut (*closure).header).write(header(ObjectLayout::Closure));
            (&raw mut (*closure).entry).write(mem::transmute::<NonNull<u8>, EntryPoint>(
                NonNull::dangling(),
            ));
            // The function is gone: reading the length of the captures from
            // it would be a read of memory that is not allocated.
            (&raw mut (*closure).function).write(nowhere());
        }

        // SAFETY: an object was written, nothing else refers to it, and a
        // closure owns nothing.
        unsafe { room.object().as_mut().entomb() };
        assert!(room.is_freed_tombstone());
    }

    #[test]
    #[expect(unsafe_code)]
    fn an_unsized_layout_is_read_and_its_tail_written_through_accessors() {
        const SLOTS: usize = 3;
        let room = Room::new();
        let instance = ptr::slice_from_raw_parts_mut(room.start(), SLOTS) as *mut InstanceObject;
        // SAFETY: the room is larger than an instance of three slots and
        // aligned for it. Zero is a type tag.
        unsafe {
            (&raw mut (*instance).header).write(header(ObjectLayout::Instance));
            (&raw mut (*instance).type_args).write(1);
            (&raw mut (*instance).fields).write(2);
            (&raw mut (*instance).class).write(nowhere());
            let slots = (&raw mut (*instance).slots).cast::<Value>();
            for index in 0..SLOTS {
                let word = index as u64;
                slots
                    .add(index)
                    .write(Value::from_words([word, word + 100]));
            }
        }

        // SAFETY: an instance was written, and nothing else refers to it.
        let mut instance = unsafe { room.object().cast::<InstanceObject>().as_mut() };
        let read = instance.as_ref();
        assert!(read.header().layout == ObjectLayout::Instance);
        assert_eq!((*read.type_args(), *read.fields()), (1, 2));
        assert!(*read.class() == nowhere());
        let slots = read.slots();
        assert_eq!(slots.len(), SLOTS);
        assert_eq!(slots[2].to_words(), [2, 102]);

        // SAFETY: the words are those of an immediate.
        instance.slots_mut()[1] = unsafe { Value::from_words([7, 8]) };
        assert_eq!(instance.as_ref().slots()[1].to_words(), [7, 8]);
        assert_eq!(instance.as_ref().slots()[0].to_words(), [0, 100]);
    }

    #[test]
    #[expect(unsafe_code)]
    fn the_tail_of_a_callable_is_as_long_as_its_function_says() {
        const CAPTURES: u32 = 2;
        let function_room = Room::new();
        let function = function_room.start().cast::<RawFunctionObject>();
        // SAFETY: the room is larger than a function and aligned for it.
        // Zero is a call layout, no namespace, no documentation and no
        // parameters.
        unsafe {
            (&raw mut (*function).header).write(header(ObjectLayout::RawFunction));
            (&raw mut (*function).entry).write(mem::transmute::<NonNull<u8>, EntryPoint>(
                NonNull::dangling(),
            ));
            (&raw mut (*function).identity).write(FunctionIdentity::Init);
            (&raw mut (*function).owner).write(nowhere());
            (&raw mut (*function).capture_count).write(CAPTURES);
        }
        // SAFETY: a function was written, and nothing writes it from here.
        let function = unsafe { function_room.object().cast::<RawFunctionObject>() };
        // A sized layout is read through `Deref`.
        // SAFETY: as above.
        assert_eq!(unsafe { function.as_ref() }.capture_count, CAPTURES);

        let room = Room::new();
        let closure =
            ptr::slice_from_raw_parts_mut(room.start(), CAPTURES as usize) as *mut ClosureObject;
        // SAFETY: the room is larger than a closure of two captures and
        // aligned for it. Nothing reads what a capture points at.
        unsafe {
            (&raw mut (*closure).header).write(header(ObjectLayout::Closure));
            (&raw mut (*closure).entry).write(mem::transmute::<NonNull<u8>, EntryPoint>(
                NonNull::dangling(),
            ));
            (&raw mut (*closure).function).write(function);
        }

        // SAFETY: a closure was written, and nothing writes it from here.
        let closure = unsafe { room.object().cast::<ClosureObject>().as_ref() };
        assert!(*closure.function() == function);
        assert_eq!(closure.captures().len(), CAPTURES as usize);
    }

    #[test]
    #[expect(unsafe_code)]
    fn a_sized_layout_is_written_through_deref() {
        let room = Room::new();
        // SAFETY: the room is larger than an array and aligned for it.
        unsafe {
            room.start().cast::<ArrayObject>().write(ArrayObject {
                header: header(ObjectLayout::Array),
                len: 1,
                ty: nowhere(),
                ptr: nowhere(),
            });
        }

        // SAFETY: an array was written, and nothing else refers to it.
        let mut array = unsafe { room.object().cast::<ArrayObject>().as_mut() };
        array.len += 4;
        assert_eq!(array.as_ref().len, 5);
    }
}
