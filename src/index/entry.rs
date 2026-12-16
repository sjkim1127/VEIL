use std::ops::Range;

pub(crate) const KIND_NULL: u8 = 0;
pub(crate) const KIND_BOOL: u8 = 1;
pub(crate) const KIND_NUMBER: u8 = 2;
pub(crate) const KIND_STRING: u8 = 3;
pub(crate) const KIND_ARRAY: u8 = 4;
pub(crate) const KIND_OBJECT: u8 = 5;
pub(crate) const KIND_KEY: u8 = 6;

pub(crate) const FLAG_ESCAPED: u8 = 0b0000_0001;
pub(crate) const FLAG_TRUE: u8 = 0b0000_0010;

/// Node kind in the structural index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Null,
    Bool,
    Number,
    String,
    Array,
    Object,
    Key,
}

impl Kind {
    pub(crate) const fn to_byte(self) -> u8 {
        match self {
            Kind::Null => KIND_NULL,
            Kind::Bool => KIND_BOOL,
            Kind::Number => KIND_NUMBER,
            Kind::String => KIND_STRING,
            Kind::Array => KIND_ARRAY,
            Kind::Object => KIND_OBJECT,
            Kind::Key => KIND_KEY,
        }
    }

    pub(crate) const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            KIND_NULL => Some(Kind::Null),
            KIND_BOOL => Some(Kind::Bool),
            KIND_NUMBER => Some(Kind::Number),
            KIND_STRING => Some(Kind::String),
            KIND_ARRAY => Some(Kind::Array),
            KIND_OBJECT => Some(Kind::Object),
            KIND_KEY => Some(Kind::Key),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Bool => "bool",
            Kind::Number => "number",
            Kind::String => "string",
            Kind::Array => "array",
            Kind::Object => "object",
            Kind::Key => "key",
        }
    }
}

/// A 16-byte structural index entry.
///
/// `offset` and `len` delimit the token in the source buffer. `subtree_end` is
/// the exclusive entry index of the subtree, enabling O(1) subtree skipping.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    offset: u32,
    len: u32,
    subtree_end: u32,
    kind: u8,
    flags: u8,
    reserved: u16,
}

const _: () = assert!(std::mem::size_of::<Entry>() == 16);

impl Entry {
    pub(crate) const fn new(offset: u32, len: u32, subtree_end: u32, kind: u8, flags: u8) -> Self {
        Self {
            offset,
            len,
            subtree_end,
            kind,
            flags,
            reserved: 0,
        }
    }

    pub const fn offset(&self) -> usize {
        self.offset as usize
    }

    pub const fn len(&self) -> usize {
        self.len as usize
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn range(&self) -> Range<usize> {
        self.offset as usize..self.offset as usize + self.len as usize
    }

    pub const fn subtree_end(&self) -> usize {
        self.subtree_end as usize
    }

    pub fn kind(&self) -> Kind {
        Kind::from_byte(self.kind).expect("validated structural index entry")
    }

    pub(crate) const fn raw_kind(&self) -> u8 {
        self.kind
    }

    pub const fn flags(&self) -> u8 {
        self.flags
    }

    pub const fn is_escaped(&self) -> bool {
        self.flags & FLAG_ESCAPED != 0
    }

    pub const fn is_true(&self) -> bool {
        self.flags & FLAG_TRUE != 0
    }

    pub(crate) const fn reserved(&self) -> u16 {
        self.reserved
    }
}
