use super::entry::{Entry, KIND_KEY};
use crate::error::{Error, ErrorKind};
use crate::string::decode_key;

pub(crate) fn find_key(
    input: &str,
    entries: &[Entry],
    object_idx: usize,
    key: &str,
) -> Result<Option<usize>, Error> {
    let end = entries[object_idx].subtree_end();
    let mut i = object_idx + 1;
    while i < end {
        if entries[i].raw_kind() != KIND_KEY {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "expected key entry",
            ));
        }
        let value_idx = i + 1;
        if value_idx >= end {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "key without value",
            ));
        }
        let key_entry = &entries[i];
        let decoded = decode_key(input, key_entry.offset(), key_entry.len())?;
        if decoded.as_ref() == key {
            return Ok(Some(value_idx));
        }
        i = entries[value_idx].subtree_end();
    }
    Ok(None)
}

pub(crate) fn array_nth(
    entries: &[Entry],
    array_idx: usize,
    n: usize,
) -> Result<Option<usize>, Error> {
    let end = entries[array_idx].subtree_end();
    let mut i = array_idx + 1;
    let mut count = 0;
    while i < end {
        if count == n {
            return Ok(Some(i));
        }
        count += 1;
        i = entries[i].subtree_end();
    }
    if i != end {
        return Err(Error::kind_only(
            ErrorKind::InvalidIndex,
            "invalid child span",
        ));
    }
    Ok(None)
}

pub(crate) fn direct_count(
    entries: &[Entry],
    container_idx: usize,
    is_object: bool,
) -> Result<usize, Error> {
    let end = entries[container_idx].subtree_end();
    let mut i = container_idx + 1;
    let mut count = 0;
    while i < end {
        let next = if is_object {
            let value_idx = i + 1;
            if value_idx >= end {
                return Err(Error::kind_only(
                    ErrorKind::InvalidIndex,
                    "key without value",
                ));
            }
            entries[value_idx].subtree_end()
        } else {
            entries[i].subtree_end()
        };
        if next <= i || next > end {
            return Err(Error::kind_only(
                ErrorKind::InvalidIndex,
                "invalid child span",
            ));
        }
        i = next;
        count += 1;
    }
    Ok(count)
}
