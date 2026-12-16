//! Opt-in auxiliary index: O(1) array access, O(1) average object lookup and
//! O(1) child counts for large containers. Built from a [`Document`](crate::Document)
//! on demand; the structural index itself is unchanged.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

use super::entry::{Entry, KIND_ARRAY, KIND_OBJECT};
use super::lookup;
use crate::error::Error;
use crate::string::decode_key;

/// Containers with fewer direct children than this are not tabulated; the
/// linear path is used for them.
pub const LOOKUP_THRESHOLD: usize = 16;

const EMPTY: u32 = u32::MAX;

/// Auxiliary lookup tables for one [`Document`](crate::Document).
///
/// A `Lookup` belongs to the document that built it. Using it with another
/// document is safe: the indexed methods detect the mismatch and fall back to
/// the linear path, so results always equal `get`/`at`/`count`.
///
/// Object keys are hashed with a per-`Lookup` random seed (SipHash), so key
/// sets crafted to collide cannot degrade the build to quadratic time.
#[derive(Debug, Default)]
pub struct Lookup {
    entry_count: usize,
    /// Identity of the source text (address, length) the tables were built for.
    source: (usize, usize),
    hasher: RandomState,
    /// Tabulated containers, sorted by entry index.
    containers: Vec<Container>,
}

#[derive(Debug)]
struct Container {
    entry: u32,
    count: u32,
    table: Table,
}

#[derive(Debug)]
enum Table {
    /// Entry index of every element.
    Array(Vec<u32>),
    /// Open-addressing slots holding the entry index of a key (`EMPTY` if free).
    Object(Vec<u32>),
}

/// Raw key bytes for an unescaped key token (quotes stripped).
fn raw_key<'a>(input: &'a str, entry: &Entry) -> &'a [u8] {
    let token = &input.as_bytes()[entry.offset()..entry.offset() + entry.len()];
    if token.first() == Some(&b'"') {
        &token[1..token.len() - 1]
    } else {
        token
    }
}

fn key_hash(hasher: &RandomState, input: &str, entry: &Entry) -> Result<u64, Error> {
    if entry.is_escaped() {
        Ok(hasher.hash_one(decode_key(input, entry.offset(), entry.len())?.as_bytes()))
    } else {
        Ok(hasher.hash_one(raw_key(input, entry)))
    }
}

fn key_matches(input: &str, entry: &Entry, key: &str) -> Result<bool, Error> {
    if entry.is_escaped() {
        Ok(decode_key(input, entry.offset(), entry.len())? == key)
    } else {
        Ok(raw_key(input, entry) == key.as_bytes())
    }
}

impl Lookup {
    pub(crate) fn build(input: &str, entries: &[Entry]) -> Self {
        let hasher = RandomState::new();
        let mut containers = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            let is_object = match entry.raw_kind() {
                KIND_OBJECT => true,
                KIND_ARRAY => false,
                _ => continue,
            };
            let Ok(count) = lookup::direct_count(entries, idx, is_object) else {
                continue;
            };
            if count < LOOKUP_THRESHOLD {
                continue;
            }
            // Direct children: elements, or keys (each followed by its value).
            let end = entry.subtree_end();
            let mut children = Vec::with_capacity(count);
            let mut i = idx + 1;
            while i < end {
                children.push(i as u32);
                i = entries[if is_object { i + 1 } else { i }].subtree_end();
            }
            let table = if is_object {
                let mut slots = vec![EMPTY; (count * 2).next_power_of_two()];
                let mask = slots.len() - 1;
                let mut ok = true;
                for &key_idx in &children {
                    let Ok(h) = key_hash(&hasher, input, &entries[key_idx as usize]) else {
                        ok = false;
                        break;
                    };
                    let mut slot = h as usize & mask;
                    while slots[slot] != EMPTY {
                        slot = (slot + 1) & mask;
                    }
                    slots[slot] = key_idx;
                }
                if !ok {
                    continue;
                }
                Table::Object(slots)
            } else {
                Table::Array(children)
            };
            containers.push(Container {
                entry: idx as u32,
                count: count as u32,
                table,
            });
        }
        Self {
            entry_count: entries.len(),
            source: (input.as_ptr() as usize, input.len()),
            hasher,
            containers,
        }
    }

    /// Heap bytes held by the lookup tables.
    pub fn heap_bytes(&self) -> usize {
        self.containers.capacity() * std::mem::size_of::<Container>()
            + self
                .containers
                .iter()
                .map(|c| match &c.table {
                    Table::Array(v) | Table::Object(v) => v.capacity() * 4,
                })
                .sum::<usize>()
    }

    /// True if this lookup was built for exactly this document.
    fn belongs_to(&self, input: &str, entries: &[Entry]) -> bool {
        self.entry_count == entries.len() && self.source == (input.as_ptr() as usize, input.len())
    }

    fn container(&self, entry_idx: usize) -> Option<&Container> {
        self.containers
            .binary_search_by_key(&(entry_idx as u32), |c| c.entry)
            .ok()
            .map(|i| &self.containers[i])
    }

    pub(crate) fn find_key(
        &self,
        input: &str,
        entries: &[Entry],
        object_idx: usize,
        key: &str,
    ) -> Result<Option<usize>, Error> {
        let table = self
            .belongs_to(input, entries)
            .then(|| self.container(object_idx))
            .flatten();
        let Some(Container {
            table: Table::Object(slots),
            ..
        }) = table
        else {
            return lookup::find_key(input, entries, object_idx, key);
        };
        let mask = slots.len() - 1;
        let mut slot = self.hasher.hash_one(key.as_bytes()) as usize & mask;
        loop {
            let key_idx = slots[slot];
            if key_idx == EMPTY {
                return Ok(None);
            }
            if key_matches(input, &entries[key_idx as usize], key)? {
                return Ok(Some(key_idx as usize + 1));
            }
            slot = (slot + 1) & mask;
        }
    }

    pub(crate) fn array_nth(
        &self,
        input: &str,
        entries: &[Entry],
        array_idx: usize,
        n: usize,
    ) -> Result<Option<usize>, Error> {
        let table = self
            .belongs_to(input, entries)
            .then(|| self.container(array_idx))
            .flatten();
        match table {
            Some(Container {
                table: Table::Array(children),
                ..
            }) => Ok(children.get(n).map(|&i| i as usize)),
            _ => lookup::array_nth(entries, array_idx, n),
        }
    }

    pub(crate) fn count(
        &self,
        input: &str,
        entries: &[Entry],
        container_idx: usize,
        is_object: bool,
    ) -> Result<usize, Error> {
        let table = self
            .belongs_to(input, entries)
            .then(|| self.container(container_idx))
            .flatten();
        match table {
            Some(c) => Ok(c.count as usize),
            None => lookup::direct_count(entries, container_idx, is_object),
        }
    }
}
