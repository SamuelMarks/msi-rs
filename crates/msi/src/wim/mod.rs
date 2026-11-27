//! Windows Imaging Format (WIM) Engine.
//!
//! Provides header, lookup table, XML manifest, binary `SECURITY_DESCRIPTOR`, directory
//! tree, and chunk decompression (`XPRESS`, `XPRESS Huffman`, `LZX`, `LZMS`) support for
//! `.wim` and `.esd` archives without external dependencies.

pub mod header;
pub mod lookup;
pub mod lzms;
pub mod lzx;
pub mod metadata;
pub mod reader;
pub mod security;
pub mod types;
pub mod xml;
pub mod xpress;

pub use reader::WimReader;
