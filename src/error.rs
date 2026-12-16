use std::fmt;

/// Machine-readable error category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    UnexpectedEof,
    UnexpectedByte,
    InvalidUtf8,
    InvalidString,
    InvalidEscape,
    InvalidUnicodeEscape,
    InvalidNumber,
    InvalidIdentifier,
    DuplicateKey,
    TrailingData,
    LimitExceeded,
    KeyNotFound,
    IndexOutOfBounds,
    TypeMismatch,
    NumberConversion,
    InvalidIndex,
    Json,
    InvalidPath,
}

/// A structured VEIL error. Every error has a kind, an optional byte offset
/// into the input document and a short static description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    offset: Option<usize>,
    detail: &'static str,
}

impl Error {
    pub(crate) const fn at(kind: ErrorKind, offset: usize, detail: &'static str) -> Self {
        Self {
            kind,
            offset: Some(offset),
            detail,
        }
    }

    pub(crate) const fn kind_only(kind: ErrorKind, detail: &'static str) -> Self {
        Self {
            kind,
            offset: None,
            detail,
        }
    }

    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub const fn offset(&self) -> Option<usize> {
        self.offset
    }

    pub const fn detail(&self) -> &'static str {
        self.detail
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.offset {
            Some(offset) => write!(f, "{} at byte {}", self.detail, offset),
            None => f.write_str(self.detail),
        }
    }
}

impl std::error::Error for Error {}
