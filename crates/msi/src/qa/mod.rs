//! Quality Assurance, Fuzz Testing & Multi-Platform Integration Suite.
//!
//! Provides deterministic fuzz testing harnesses across container formats, decompression
//! codecs, cryptographic signature verifiers, registry hives, and SQL/condition parsers
//! (`fuzz`), virtualized block/UEFI/QEMU harnesses (`emulation`), and multi-OS install,
//! upgrade, repair, and uninstall lifecycle verification (`integration`).

pub mod emulation;
pub mod fuzz;
pub mod integration;

pub use emulation::{MockBlockDevice, MockUefiNvram, QemuTestRunner};
pub use fuzz::{
    fuzz_cab_decompress, fuzz_cab_quantum, fuzz_cfbf_parse, fuzz_condition_eval, fuzz_offline_hive,
    fuzz_signature_verify, fuzz_sql_query_parse, fuzz_squid_guid, fuzz_wim_parse_and_decompress,
};
pub use integration::MultiPlatformMatrixTest;
