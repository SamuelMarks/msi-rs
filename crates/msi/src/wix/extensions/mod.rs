#![deny(clippy::unwrap_used)]
#![deny(missing_docs)]

//! Dynamic `WiX` Extension Architecture.
//!
//! This module defines the plugin system for `msi-rs` to support `WiX` extensions like
//! `WixUtilExtension`, `WixUIExtension`, and custom third-party extensions.
//!
//! # Architecture
//!
//! A `WiX` extension is a backend module capable of participating in multiple phases of
//! the MSI generation pipeline:
//!
//! 1. **Namespace Resolution**: Each extension registers one or more XML namespaces
//!    that it supports (e.g., `http://schemas.microsoft.com/wix/UtilExtension`).
//! 2. **Compiler Injection**: During compilation (Candle phase), extensions parse custom
//!    XML elements in their namespace and translate them into intermediate `WixObject`
//!    tables, symbols, or sections.
//! 3. **Linker Injection**: During linking (Light phase), extensions can inject pre-built
//!    Custom Actions (CAs), mutate the database tables directly (e.g., generating `CustomAction`
//!    and `InstallExecuteSequence` entries based on intermediate tables), and resolve
//!    extension-specific variables.
//!
//! This architecture replaces hardcoded table generation with an extensible registry.

use crate::error::Result;
use crate::wix::linker::LinkedDatabase;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;
use std::sync::Arc;

pub mod bal;
pub mod util;

pub mod complus;
pub mod firewall;
pub mod http;
pub mod iis;
pub mod netfx;
pub mod sql;

pub mod dependency;

pub mod ca;

/// Trait defining the lifecycle and hooks for a dynamic `WiX` extension.
///
/// Extensions should implement this trait to integrate custom schemas and backend
/// custom actions into the `msi-rs` compiler and linker pipelines.
pub trait WixExtension: Send + Sync {
    /// Gets the unique string identifier for this extension (e.g., `"WixUtilExtension"`).
    ///
    /// # Returns
    ///
    /// Extension identifier string slice.
    fn id(&self) -> &'static str;

    /// Gets the XML namespace URIs supported by this extension.
    ///
    /// # Returns
    ///
    /// A list of supported namespace URIs.
    fn supported_namespaces(&self) -> &[&'static str];

    /// Hook invoked during the compiler phase (Candle) when an XML element belonging
    /// to this extension's namespace is encountered.
    ///
    /// The extension should process the `node` and emit rows into intermediate tables,
    /// or emit new symbols/references into the `IntermediateSection` structure.
    ///
    /// # Arguments
    ///
    /// * `node` - The XML node belonging to the extension's namespace.
    /// * `parent_id` - The optional ID of the parent element (e.g., Component Id).
    /// * `section` - The intermediate section being built.
    /// * `tables` - The intermediate tables for the current section.
    ///
    /// # Returns
    ///
    /// Result indicating success or compilation failure.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if processing the XML node fails or schema validation fails.
    fn compile_node(
        &self,
        node: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()>;

    /// Hook invoked during the linker phase (Light) before finalizing the MSI database.
    ///
    /// Extensions typically use this phase to:
    /// - Read intermediate tables (e.g., `_util:User`) from the database.
    /// - Inject custom action binaries into the `Binary` table.
    /// - Schedule custom actions in the `InstallExecuteSequence` table.
    /// - Mutate standard MSI tables (like `Property` or `Component`).
    ///
    /// # Arguments
    ///
    /// * `db` - The MSI database being linked.
    ///
    /// # Returns
    ///
    /// Result indicating success or linker failure.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if database mutations or table injection fail.
    fn link_database(&self, db: &mut LinkedDatabase) -> Result<()>;
}

use std::fmt;

/// A registry managing active `WiX` extensions.
#[derive(Default, Clone)]
pub struct ExtensionRegistry {
    /// Maps an extension ID to the registered extension instance.
    extensions: HashMap<String, Arc<dyn WixExtension>>,
    /// Maps a namespace URI to the corresponding extension ID.
    namespaces: HashMap<String, String>,
}

impl fmt::Debug for ExtensionRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtensionRegistry")
            .field("namespaces", &self.namespaces)
            .field("extensions", &self.extensions.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ExtensionRegistry {
    /// Creates a new, empty extension registry.
    ///
    /// # Returns
    ///
    /// A new `ExtensionRegistry` instance.
    #[must_use]
    pub fn new() -> Self {
        Self {
            extensions: HashMap::new(),
            namespaces: HashMap::new(),
        }
    }

    /// Creates an [`ExtensionRegistry`] pre-populated with all native built-in `WiX` extensions.
    ///
    /// # Returns
    ///
    /// An [`ExtensionRegistry`] containing standard extensions:
    /// - `WixUtilExtension`
    /// - `WixFirewallExtension`
    /// - `WixBalExtension`
    /// - `WixNetFxExtension`
    /// - `WixHttpExtension`
    /// - `WixIIsExtension`
    /// - `WixSqlExtension`
    /// - `WixComPlusExtension`
    /// - `WixDependencyExtension`
    #[must_use]
    pub fn with_builtin_extensions() -> Self {
        let mut reg = Self::new();
        reg.register(Arc::new(util::UtilExtension::new()));
        reg.register(Arc::new(firewall::FirewallExtension::new()));
        reg.register(Arc::new(bal::BalExtension::new()));
        reg.register(Arc::new(netfx::NetFxExtension::new()));
        reg.register(Arc::new(http::HttpExtension::new()));
        reg.register(Arc::new(iis::IisExtension::new()));
        reg.register(Arc::new(sql::SqlExtension::new()));
        reg.register(Arc::new(complus::ComPlusExtension::new()));
        reg.register(Arc::new(dependency::DependencyExtension::new()));
        reg
    }

    /// Registers a new `WiX` extension.
    ///
    /// # Arguments
    ///
    /// * `extension` - The extension instance to register.
    pub fn register(&mut self, extension: Arc<dyn WixExtension>) {
        let id = extension.id().to_string();
        for &ns in extension.supported_namespaces() {
            self.namespaces.insert(ns.to_string(), id.clone());
        }
        self.extensions.insert(id, extension);
    }

    /// Gets an extension by its namespace URI.
    ///
    /// # Arguments
    ///
    /// * `namespace_uri` - The XML namespace URI to look up.
    ///
    /// # Returns
    ///
    /// An `Option` containing the matching `WixExtension` if found.
    #[must_use]
    pub fn get_by_namespace(&self, namespace_uri: &str) -> Option<Arc<dyn WixExtension>> {
        self.namespaces
            .get(namespace_uri)
            .and_then(|id| self.extensions.get(id))
            .cloned()
    }

    /// Gets an extension by its unique identifier.
    ///
    /// # Arguments
    ///
    /// * `id` - The extension identifier (e.g., `"WixUtilExtension"`).
    ///
    /// # Returns
    ///
    /// An `Option` containing the matching `WixExtension` if found.
    #[must_use]
    pub fn get_by_id(&self, id: &str) -> Option<Arc<dyn WixExtension>> {
        self.extensions.get(id).cloned()
    }

    /// Returns an iterator over all registered extensions.
    ///
    /// # Returns
    ///
    /// An iterator yielding `Arc<dyn WixExtension>`.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn WixExtension>> {
        self.extensions.values()
    }
}

/// Exported MSI custom action entry points populated in synthesized extension PE DLLs.
const STUB_DLL_EXPORTS: &[&str] = &[
    "CAQuietExec",
    "CAQuietExec64",
    "WixExecFirewallExceptionsInstall",
    "WixExecFirewallExceptionsRollback",
    "WixExecFirewallExceptionsUninstall",
    "WixQuietExec",
    "WixQuietExec64",
    "WixSchedFirewallExceptionsInstall",
    "WixSchedFirewallExceptionsUninstall",
    "WixUtilExecUsers",
];

/// Writes the `.text` code stubs and `IMAGE_EXPORT_DIRECTORY` into `pe[0x200..0x400]`, returning export directory byte size.
#[allow(
    clippy::cast_possible_truncation,
    reason = "Bounded 1024-byte PE buffer offsets and export counts fit within u16 and u32"
)]
fn write_stub_pe_text_and_exports(pe: &mut [u8], machine: u16) -> u32 {
    let (dll_main, ca_entry): ([u8; 8], [u8; 8]) = if machine == 0x014C {
        (
            [0xB8, 0x01, 0x00, 0x00, 0x00, 0xC2, 0x0C, 0x00],
            [0x31, 0xC0, 0xC2, 0x04, 0x00, 0x90, 0x90, 0x90],
        )
    } else if machine == 0xAA64 {
        (
            [0x20, 0x00, 0x80, 0x52, 0xC0, 0x03, 0x5F, 0xD6],
            [0x00, 0x00, 0x80, 0x52, 0xC0, 0x03, 0x5F, 0xD6],
        )
    } else {
        (
            [0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3, 0x90, 0x90],
            [0x31, 0xC0, 0xC3, 0x90, 0x90, 0x90, 0x90, 0x90],
        )
    };
    crate::error::slice_copy(pe, 0x200..0x208, &dll_main);
    crate::error::slice_copy(pe, 0x210..0x218, &ca_entry);

    let count = STUB_DLL_EXPORTS.len();
    let funcs_off = 0x248_usize;
    let names_off = funcs_off.saturating_add(count.saturating_mul(4));
    let ords_off = names_off.saturating_add(count.saturating_mul(4));
    let mut str_off = ords_off.saturating_add(count.saturating_mul(2));

    let dll_name = b"wixca.dll\0";
    let dll_name_rva = (str_off.saturating_sub(0x200).saturating_add(0x1000)) as u32;
    crate::error::slice_copy(
        pe,
        str_off..str_off.saturating_add(dll_name.len()),
        dll_name,
    );
    str_off = str_off.saturating_add(dll_name.len());

    crate::error::slice_copy(pe, 0x22C..0x230, &dll_name_rva.to_le_bytes());
    crate::error::slice_copy(pe, 0x230..0x234, &1_u32.to_le_bytes());
    crate::error::slice_copy(pe, 0x234..0x238, &(count as u32).to_le_bytes());
    crate::error::slice_copy(pe, 0x238..0x23C, &(count as u32).to_le_bytes());
    crate::error::slice_copy(
        pe,
        0x23C..0x240,
        &((funcs_off.saturating_sub(0x200).saturating_add(0x1000)) as u32).to_le_bytes(),
    );
    crate::error::slice_copy(
        pe,
        0x240..0x244,
        &((names_off.saturating_sub(0x200).saturating_add(0x1000)) as u32).to_le_bytes(),
    );
    crate::error::slice_copy(
        pe,
        0x244..0x248,
        &((ords_off.saturating_sub(0x200).saturating_add(0x1000)) as u32).to_le_bytes(),
    );

    for (idx, &sym) in STUB_DLL_EXPORTS.iter().enumerate() {
        let f_pos = funcs_off.saturating_add(idx.saturating_mul(4));
        let n_pos = names_off.saturating_add(idx.saturating_mul(4));
        let o_pos = ords_off.saturating_add(idx.saturating_mul(2));
        let name_rva = (str_off.saturating_sub(0x200).saturating_add(0x1000)) as u32;
        crate::error::slice_copy(
            pe,
            f_pos..f_pos.saturating_add(4),
            &0x1010_u32.to_le_bytes(),
        );
        crate::error::slice_copy(pe, n_pos..n_pos.saturating_add(4), &name_rva.to_le_bytes());
        crate::error::slice_copy(
            pe,
            o_pos..o_pos.saturating_add(2),
            &(idx as u16).to_le_bytes(),
        );
        crate::error::slice_copy(
            pe,
            str_off..str_off.saturating_add(sym.len()),
            sym.as_bytes(),
        );
        str_off = str_off.saturating_add(sym.len()).saturating_add(1);
    }

    str_off.saturating_sub(0x220) as u32
}

/// Synthesizes a minimal valid 1024-byte loadable Win32 PE DLL (`MZ` + `PE\0\0` with `DllMain` and export directory)
/// for a specific COFF `Machine` code (`0x014C` x86, `0x8664` x64, `0xAA64` ARM64).
///
/// # Arguments
///
/// * `machine` - COFF `IMAGE_FILE_HEADER.Machine` identifier.
///
/// # Returns
///
/// A 1024-byte vector containing a valid loadable PE DLL image for `machine`.
#[must_use]
pub fn minimal_stub_pe_dll_for_machine(machine: u16) -> Vec<u8> {
    let is_pe32_plus = machine != 0x014C;
    let opt_hdr_size: u16 = if is_pe32_plus { 0x00F0 } else { 0x00E0 };
    let file_chars: u16 = if is_pe32_plus { 0x2022 } else { 0x2102 };
    let opt_magic: u16 = if is_pe32_plus { 0x020B } else { 0x010B };
    let mut pe = vec![0_u8; 1024];

    let export_size = write_stub_pe_text_and_exports(&mut pe, machine);

    crate::error::slice_set(&mut pe, 0, b'M');
    crate::error::slice_set(&mut pe, 1, b'Z');
    crate::error::slice_copy(&mut pe, 0x3C..0x40, &0x80_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0x80..0x84, b"PE\0\0");
    crate::error::slice_copy(&mut pe, 0x84..0x86, &machine.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0x86..0x88, &1_u16.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0x94..0x96, &opt_hdr_size.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0x96..0x98, &file_chars.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0x98..0x9A, &opt_magic.to_le_bytes());
    crate::error::slice_set(&mut pe, 0x9A, 14);
    crate::error::slice_copy(&mut pe, 0x9C..0xA0, &0x0200_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xA8..0xAC, &0x1000_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xAC..0xB0, &0x1000_u32.to_le_bytes());
    if is_pe32_plus {
        crate::error::slice_copy(
            &mut pe,
            0xB0..0xB8,
            &0x0000_0001_8000_0000_u64.to_le_bytes(),
        );
    } else {
        crate::error::slice_copy(&mut pe, 0xB0..0xB4, &0x1000_u32.to_le_bytes());
        crate::error::slice_copy(&mut pe, 0xB4..0xB8, &0x1000_0000_u32.to_le_bytes());
    }
    crate::error::slice_copy(&mut pe, 0xB8..0xBC, &0x1000_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xBC..0xC0, &0x0200_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xC0..0xC2, &6_u16.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xC8..0xCA, &6_u16.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xD0..0xD4, &0x2000_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xD4..0xD8, &0x0200_u32.to_le_bytes());
    crate::error::slice_copy(&mut pe, 0xDC..0xDE, &2_u16.to_le_bytes());

    let (num_rva_off, sec_hdr_off) = if is_pe32_plus {
        (0x104_usize, 0x188_usize)
    } else {
        (0xF4_usize, 0x178_usize)
    };
    crate::error::slice_copy(
        &mut pe,
        num_rva_off..num_rva_off.saturating_add(4),
        &16_u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        &mut pe,
        num_rva_off.saturating_add(4)..num_rva_off.saturating_add(8),
        &0x1020_u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        &mut pe,
        num_rva_off.saturating_add(8)..num_rva_off.saturating_add(12),
        &export_size.to_le_bytes(),
    );

    crate::error::slice_copy(
        &mut pe,
        sec_hdr_off..sec_hdr_off.saturating_add(8),
        b".text\0\0\0",
    );
    crate::error::slice_copy(
        &mut pe,
        sec_hdr_off.saturating_add(8)..sec_hdr_off.saturating_add(12),
        &0x0200_u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        &mut pe,
        sec_hdr_off.saturating_add(12)..sec_hdr_off.saturating_add(16),
        &0x1000_u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        &mut pe,
        sec_hdr_off.saturating_add(16)..sec_hdr_off.saturating_add(20),
        &0x0200_u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        &mut pe,
        sec_hdr_off.saturating_add(20)..sec_hdr_off.saturating_add(24),
        &0x0200_u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        &mut pe,
        sec_hdr_off.saturating_add(36)..sec_hdr_off.saturating_add(40),
        &0x6000_0020_u32.to_le_bytes(),
    );
    pe
}

/// Synthesizes a minimal valid 1024-byte loadable x64 Win32 PE DLL (`MZ` + `PE\0\0` with `DllMain` and export directory).
///
/// Used when embedding synthetic extension custom action binaries (`WixFirewallCA`, `WixUtilCA`, `Wix4UtilCA_*`).
///
/// # Returns
///
/// A 1024-byte vector containing a valid loadable x64 PE DLL image.
#[must_use]
pub fn minimal_stub_pe_dll() -> Vec<u8> {
    minimal_stub_pe_dll_for_machine(0x8664)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mock extension used for validating registry behavior.
    struct MockExtension;

    impl WixExtension for MockExtension {
        fn id(&self) -> &'static str {
            "MockExtension"
        }

        fn supported_namespaces(&self) -> &[&'static str] {
            &["http://example.com/mock1", "http://example.com/mock2"]
        }

        fn compile_node(
            &self,
            _node: &XmlNode,
            _parent_id: Option<&str>,
            _section: &mut IntermediateSection,
            _tables: &mut HashMap<String, IntermediateTable>,
        ) -> Result<()> {
            Ok(())
        }

        fn link_database(&self, _db: &mut LinkedDatabase) -> Result<()> {
            Ok(())
        }
    }

    /// Tests `ExtensionRegistry` registration, lookups, iteration, cloning, default constructor, and debug formatting.
    #[test]
    fn test_extension_registry() {
        let mut registry = ExtensionRegistry::new();
        ExtensionRegistry::default();
        let mock: Arc<dyn WixExtension> = Arc::new(MockExtension);
        registry.register(Arc::clone(&mock));

        let cloned_registry = registry.clone();
        assert_eq!(
            cloned_registry.get_by_id("MockExtension").map(|e| e.id()),
            Some("MockExtension")
        );

        assert_eq!(
            registry.get_by_id("MockExtension").map(|e| e.id()),
            Some("MockExtension")
        );
        assert_eq!(
            registry
                .get_by_namespace("http://example.com/mock1")
                .map(|e| e.id()),
            Some("MockExtension")
        );
        assert_eq!(
            registry
                .get_by_namespace("http://example.com/mock2")
                .map(|e| e.id()),
            Some("MockExtension")
        );
        assert!(registry
            .get_by_namespace("http://example.com/missing")
            .is_none());

        let all_exts: Vec<_> = registry.iter().collect();
        assert_eq!(all_exts.len(), 1);
        assert_eq!(all_exts.first().map(|e| e.id()), Some("MockExtension"));

        // Verify trait methods on MockExtension
        let xml_node = XmlNode {
            tag: "test".to_string(),
            ..Default::default()
        };
        let mut section = IntermediateSection::new(
            crate::wix::wixobj::SectionType::Product,
            Some("P1".to_string()),
        );
        let mut tables = HashMap::new();
        mock.compile_node(&xml_node, None, &mut section, &mut tables)
            .unwrap_or_default();
        let mut db = LinkedDatabase::new().unwrap_or_default();
        mock.link_database(&mut db).unwrap_or_default();

        // Verify Debug representation
        let reg_dbg = format!("{registry:?}");
        assert!(reg_dbg.contains("MockExtension"));
    }

    /// Tests that `with_builtin_extensions` registers all expected standard extensions.
    #[test]
    fn test_builtin_extensions() {
        let registry = ExtensionRegistry::with_builtin_extensions();
        assert!(registry.get_by_id("WixUtilExtension").is_some());
        assert!(registry.get_by_id("WixFirewallExtension").is_some());
        assert!(registry.get_by_id("WixBalExtension").is_some());
        assert!(registry.get_by_id("WixNetFxExtension").is_some());
        assert!(registry.get_by_id("WixHttpExtension").is_some());
        assert!(registry.get_by_id("WixIisExtension").is_some());
        assert!(registry.get_by_id("WixSqlExtension").is_some());
        assert!(registry.get_by_id("WixComPlusExtension").is_some());
        assert!(registry.get_by_id("WixDependencyExtension").is_some());
    }
}
