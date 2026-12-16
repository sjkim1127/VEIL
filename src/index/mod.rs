//! Structural index types and lookup helpers.

pub mod entry;
pub(crate) mod lookup;
pub mod lookup_table;

pub use entry::{Entry, Kind};

use crate::error::{Error, ErrorKind};
use entry::{KIND_ARRAY, KIND_KEY, KIND_OBJECT};

/// Validates structural index invariants against `input`.
pub(crate) fn validate(input: &str, entries: &[Entry]) -> Result<(), Error> {
    let Some(root) = entries.first() else {
        return Err(Error::kind_only(ErrorKind::InvalidIndex, "empty index"));
    };
    if root.raw_kind() == KIND_KEY {
        return Err(Error::kind_only(
            ErrorKind::InvalidIndex,
            "root cannot be a key",
        ));
    }
    if root.subtree_end() != entries.len() {
        return Err(Error::kind_only(
            ErrorKind::InvalidIndex,
            "root subtree does not span index",
        ));
    }
    for (i, entry) in entries.iter().enumerate() {
        if entry.reserved() != 0 {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "reserved field is not zero",
            ));
        }
        if entry.kind().to_byte() != entry.raw_kind() {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "invalid entry kind",
            ));
        }
        let start = entry.offset();
        let end = start
            .checked_add(entry.len())
            .ok_or_else(|| Error::kind_only(ErrorKind::InvalidIndex, "entry range overflow"))?;
        if end > input.len() || !input.is_char_boundary(start) || !input.is_char_boundary(end) {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "entry range is out of bounds",
            ));
        }
        let subtree_end = entry.subtree_end();
        if subtree_end <= i || subtree_end > entries.len() {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "entry subtree is out of bounds",
            ));
        }
        match entry.raw_kind() {
            KIND_OBJECT => {
                let mut child = i + 1;
                while child < subtree_end {
                    if entries[child].raw_kind() != KIND_KEY {
                        return Err(Error::kind_only(
                            ErrorKind::InvalidIndex,
                            "object child must start with a key",
                        ));
                    }
                    let value_idx = child + 1;
                    if value_idx >= subtree_end {
                        return Err(Error::kind_only(
                            ErrorKind::InvalidIndex,
                            "key without value",
                        ));
                    }
                    let next = entries[value_idx].subtree_end();
                    if next <= value_idx || next > subtree_end {
                        return Err(Error::kind_only(
                            ErrorKind::InvalidIndex,
                            "invalid object member span",
                        ));
                    }
                    child = next;
                }
                if child != subtree_end {
                    return Err(Error::kind_only(
                        ErrorKind::InvalidIndex,
                        "object members do not fill subtree",
                    ));
                }
            }
            KIND_ARRAY => {
                let mut child = i + 1;
                while child < subtree_end {
                    let next = entries[child].subtree_end();
                    if next <= child || next > subtree_end {
                        return Err(Error::kind_only(
                            ErrorKind::InvalidIndex,
                            "invalid array element span",
                        ));
                    }
                    child = next;
                }
                if child != subtree_end {
                    return Err(Error::kind_only(
                        ErrorKind::InvalidIndex,
                        "array elements do not fill subtree",
                    ));
                }
            }
            _ => {
                if subtree_end != i + 1 {
                    return Err(Error::kind_only(
                        ErrorKind::InvalidIndex,
                        "scalar or key must have a single-entry subtree",
                    ));
                }
            }
        }
    }
    Ok(())
}
