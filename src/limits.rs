/// Resource limits applied while parsing.
///
/// Offsets in [`crate::Entry`] are 32-bit, so documents larger than `u32::MAX`
/// bytes are rejected by the core parser regardless of `max_document_bytes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Maximum input size in bytes. Default: `u32::MAX`.
    pub max_document_bytes: usize,
    /// Maximum container nesting depth. Default: 128.
    pub max_depth: usize,
    /// Maximum number of structural index entries. Default: 16,777,216.
    pub max_entries: usize,
    /// Maximum raw size of a single string or key token. Default: 64 MiB.
    pub max_string_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_document_bytes: u32::MAX as usize,
            max_depth: 128,
            max_entries: 16_777_216,
            max_string_bytes: 64 * 1024 * 1024,
        }
    }
}
