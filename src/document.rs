use std::borrow::Cow;

use crate::encoder::{self, Encoding};
use crate::error::{Error, ErrorKind};
use crate::index::lookup_table::Lookup;
use crate::index::{self, lookup, Entry, Kind};
use crate::limits::Limits;
use crate::number::{self, Number};
use crate::parser;
use crate::string;
use crate::value::Value;

/// A validated VEIL document borrowing its source buffer and owning a
/// compact 16-byte-per-entry structural index.
#[derive(Debug)]
pub struct Document<'a> {
    input: &'a str,
    entries: Vec<Entry>,
}

impl<'a> Document<'a> {
    /// Parses and validates a document with default limits.
    pub fn parse(source: &'a str) -> Result<Self, Error> {
        Self::parse_with_limits(source, Limits::default())
    }

    pub fn parse_with_limits(source: &'a str, limits: Limits) -> Result<Self, Error> {
        let entries = parser::parse(source, limits)?;
        Ok(Self {
            input: source,
            entries,
        })
    }

    /// Parses a document from raw bytes, validating UTF-8 first.
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, Error> {
        Self::from_bytes_with_limits(bytes, Limits::default())
    }

    pub fn from_bytes_with_limits(bytes: &'a [u8], limits: Limits) -> Result<Self, Error> {
        if bytes.len() > limits.max_document_bytes || bytes.len() > u32::MAX as usize {
            return Err(Error::kind_only(
                ErrorKind::LimitExceeded,
                "document exceeds maximum byte size",
            ));
        }
        let source = std::str::from_utf8(bytes).map_err(|err| {
            Error::at(
                ErrorKind::InvalidUtf8,
                err.valid_up_to(),
                "input is not valid UTF-8",
            )
        })?;
        Self::parse_with_limits(source, limits)
    }

    pub fn root(&self) -> ValueRef<'_, 'a> {
        ValueRef::new(self, 0)
    }

    pub fn source(&self) -> &'a str {
        self.input
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Builds the opt-in [`Lookup`] tables for O(1) array access, O(1) average
    /// object lookup and O(1) counts on large containers. The returned value
    /// belongs to this document; used with another one, the indexed methods
    /// fall back to the linear path.
    pub fn build_lookup(&self) -> Lookup {
        Lookup::build(self.input, &self.entries)
    }

    /// Verifies structural index invariants against the source.
    pub fn validate(&self) -> Result<(), Error> {
        index::validate(self.input, &self.entries)
    }

    /// Materializes the document into an owned value tree.
    pub fn to_owned(&self) -> Value {
        self.root().to_owned()
    }

    /// Encodes the document in the requested mode.
    pub fn encode(&self, mode: Encoding) -> String {
        encoder::encode_document(self, mode)
    }
}

/// Validates a VEIL source string with default limits.
pub fn validate(source: &str) -> Result<(), Error> {
    Document::parse(source).map(|_| ())
}

/// A borrowed, index-addressed view of one value in a [`Document`].
#[derive(Debug, Clone, Copy)]
pub struct ValueRef<'d, 'a> {
    doc: &'d Document<'a>,
    idx: usize,
}

impl<'d, 'a> ValueRef<'d, 'a> {
    pub(crate) fn new(doc: &'d Document<'a>, idx: usize) -> Self {
        Self { doc, idx }
    }

    fn entry(&self) -> &'d Entry {
        &self.doc.entries[self.idx]
    }

    pub fn kind(&self) -> Kind {
        self.entry().kind()
    }

    /// Raw source token for this value, including quotes for strings.
    pub fn raw(&self) -> &'a str {
        let e = self.entry();
        &self.doc.input[e.offset()..e.offset() + e.len()]
    }

    pub fn as_bool(&self) -> Result<bool, Error> {
        let e = self.entry();
        if e.kind() != Kind::Bool {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected boolean",
            ));
        }
        Ok(e.is_true())
    }

    /// Returns a borrowed slice when the string has no escapes, otherwise a
    /// decoded owned string.
    pub fn as_str(&self) -> Result<Cow<'a, str>, Error> {
        let e = self.entry();
        if e.kind() != Kind::String {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected string",
            ));
        }
        string::decode_token(self.doc.input, e.offset(), e.len())
    }

    pub fn as_i64(&self) -> Result<i64, Error> {
        let e = self.entry();
        if e.kind() != Kind::Number {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected number",
            ));
        }
        number::parse_i64_raw(self.raw())
    }

    pub fn as_f64(&self) -> Result<f64, Error> {
        let e = self.entry();
        if e.kind() != Kind::Number {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected number",
            ));
        }
        number::parse_f64_raw(self.raw())
    }

    pub fn as_number(&self) -> Result<Number, Error> {
        let e = self.entry();
        if e.kind() != Kind::Number {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected number",
            ));
        }
        Ok(Number::from_validated(self.raw()))
    }

    pub fn is_null(&self) -> bool {
        self.entry().kind() == Kind::Null
    }

    /// Looks up an object member by decoded key. Linear in the number of
    /// members; see [`ValueRef::get_indexed`] for the opt-in O(1) variant.
    pub fn get(&self, key: &str) -> Result<ValueRef<'d, 'a>, Error> {
        self.get_via(|doc, idx| lookup::find_key(doc.input, &doc.entries, idx, key))
    }

    /// Like [`ValueRef::get`], using a [`Lookup`] built from the same document.
    pub fn get_indexed(&self, lookup: &Lookup, key: &str) -> Result<ValueRef<'d, 'a>, Error> {
        self.get_via(|doc, idx| lookup.find_key(doc.input, &doc.entries, idx, key))
    }

    fn get_via(
        &self,
        find: impl FnOnce(&Document<'a>, usize) -> Result<Option<usize>, Error>,
    ) -> Result<ValueRef<'d, 'a>, Error> {
        let e = self.entry();
        if e.kind() != Kind::Object {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected object",
            ));
        }
        match find(self.doc, self.idx)? {
            Some(idx) => Ok(ValueRef::new(self.doc, idx)),
            None => Err(Error::at(
                ErrorKind::KeyNotFound,
                e.offset(),
                "key not found",
            )),
        }
    }

    /// Returns the n-th array element.
    pub fn at(&self, index: usize) -> Result<ValueRef<'d, 'a>, Error> {
        self.at_via(|doc, idx| lookup::array_nth(&doc.entries, idx, index))
    }

    /// Like [`ValueRef::at`], using a [`Lookup`] built from the same document.
    pub fn at_indexed(&self, lookup: &Lookup, index: usize) -> Result<ValueRef<'d, 'a>, Error> {
        self.at_via(|doc, idx| lookup.array_nth(doc.input, &doc.entries, idx, index))
    }

    fn at_via(
        &self,
        nth: impl FnOnce(&Document<'a>, usize) -> Result<Option<usize>, Error>,
    ) -> Result<ValueRef<'d, 'a>, Error> {
        let e = self.entry();
        if e.kind() != Kind::Array {
            return Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected array",
            ));
        }
        match nth(self.doc, self.idx)? {
            Some(idx) => Ok(ValueRef::new(self.doc, idx)),
            None => Err(Error::at(
                ErrorKind::IndexOutOfBounds,
                e.offset(),
                "array index out of bounds",
            )),
        }
    }

    /// Number of direct members/elements of an object or array.
    pub fn count(&self) -> Result<usize, Error> {
        self.count_via(|doc, idx, is_object| lookup::direct_count(&doc.entries, idx, is_object))
    }

    /// Like [`ValueRef::count`], using a [`Lookup`] built from the same document.
    pub fn count_indexed(&self, lookup: &Lookup) -> Result<usize, Error> {
        self.count_via(|doc, idx, is_object| lookup.count(doc.input, &doc.entries, idx, is_object))
    }

    fn count_via(
        &self,
        count: impl FnOnce(&Document<'a>, usize, bool) -> Result<usize, Error>,
    ) -> Result<usize, Error> {
        let e = self.entry();
        match e.kind() {
            Kind::Object => count(self.doc, self.idx, true),
            Kind::Array => count(self.doc, self.idx, false),
            _ => Err(Error::at(
                ErrorKind::TypeMismatch,
                e.offset(),
                "expected object or array",
            )),
        }
    }

    /// Materializes this value (and its subtree) into an owned value.
    pub fn to_owned(&self) -> Value {
        match self.entry().kind() {
            Kind::Null => Value::Null,
            Kind::Bool => Value::Bool(self.entry().is_true()),
            Kind::Number => Value::Number(Number::from_validated(self.raw())),
            Kind::String => Value::String(self.as_str().expect("validated string").into_owned()),
            Kind::Array => {
                let end = self.entry().subtree_end();
                let mut items = Vec::new();
                let mut i = self.idx + 1;
                while i < end {
                    items.push(ValueRef::new(self.doc, i).to_owned());
                    i = self.doc.entries[i].subtree_end();
                }
                Value::Array(items)
            }
            Kind::Object => {
                let end = self.entry().subtree_end();
                let mut members = Vec::new();
                let mut i = self.idx + 1;
                while i < end {
                    let key_entry = &self.doc.entries[i];
                    let key =
                        string::decode_key(self.doc.input, key_entry.offset(), key_entry.len())
                            .expect("validated key")
                            .into_owned();
                    let value_idx = i + 1;
                    let value = ValueRef::new(self.doc, value_idx).to_owned();
                    members.push((key, value));
                    i = self.doc.entries[value_idx].subtree_end();
                }
                Value::Object(members)
            }
            Kind::Key => unreachable!("keys are not exposed as values"),
        }
    }

    pub fn encode(&self, mode: Encoding) -> String {
        encoder::encode_value_ref(self.doc, self.idx, mode)
    }
}

impl<'d, 'a> std::fmt::Display for ValueRef<'d, 'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.raw())
    }
}
