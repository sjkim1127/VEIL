//! VEIL: Vectorized Encoding with Indexed Layout.
//!
//! VEIL is a human-readable, zero-copy-oriented text document format with a
//! compact structural index. The core crate validates documents in one pass,
//! stores one 16-byte index entry per value/key, and exposes borrowed access
//! without materializing an owned tree.
//!
//! ```
//! use veil_format::Document;
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let source = r#"
//!     {
//!         name = "VEIL"
//!         version = 1
//!         active = true
//!     }
//!     "#;
//!
//!     let doc = Document::parse(source)?;
//!     let name = doc.root().get("name")?.as_str()?;
//!     assert_eq!(name, "VEIL");
//!     Ok(())
//! }
//! ```

mod parser;
mod scanner;
mod string;

pub mod document;
pub mod encoder;
pub mod error;
pub mod index;
pub mod json;
pub mod limits;
mod number;
pub mod value;

pub use document::{validate, Document, ValueRef};
pub use encoder::Encoding;
pub use error::{Error, ErrorKind};
pub use index::lookup_table::Lookup;
pub use index::{Entry, Kind};
pub use limits::Limits;
pub use number::Number;
pub use string::is_identifier;
pub use value::Value;
