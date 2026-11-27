//! Comprehensive unit tests for [`crate::MsiError`], context enums, `Display`, `Error::source`, and `From` conversions.

use super::{CodecDirection, FontStage, IntegrityContext, IoContext, MsiError};
use crate::cab::folder::CompressionType;
use crate::platform::paths::TargetOs;
use std::error::Error;
use std::ffi::CString;

/// Verifies `Display` formatting for [`CodecDirection`], [`FontStage`], and [`IntegrityContext`].
#[test]
fn test_context_enums_display() {
    assert_eq!(CodecDirection::Compress.to_string(), "compression");
    assert_eq!(CodecDirection::Decompress.to_string(), "decompression");

    assert_eq!(FontStage::HeaderParse.to_string(), "header parse");
    assert_eq!(FontStage::TableDirectory.to_string(), "table directory");
    assert_eq!(FontStage::NameTable.to_string(), "name table");
    assert_eq!(FontStage::Install.to_string(), "install");
    assert_eq!(FontStage::Uninstall.to_string(), "uninstall");
    assert_eq!(FontStage::CacheUpdate.to_string(), "cache update");

    assert_eq!(
        IntegrityContext::RecordSerialization.to_string(),
        "record serialization"
    );
    assert_eq!(
        IntegrityContext::RecordDeserialization.to_string(),
        "record deserialization"
    );
    assert_eq!(IntegrityContext::PeImage.to_string(), "PE image");
    assert_eq!(IntegrityContext::Signature.to_string(), "digital signature");
    assert_eq!(IntegrityContext::Manifest.to_string(), "manifest");
}

/// Verifies `From`, `Default`, and `std::error::Error::source` chaining on [`MsiError`].
#[test]
fn test_from_conversions_default_and_source() {
    let default_err = MsiError::default();
    assert_eq!(
        default_err,
        MsiError::Validation {
            element: String::new(),
            reason: String::new(),
        }
    );
    assert!(default_err.source().is_none());

    let io_err = MsiError::from(std::io::Error::other("disk failure"));
    assert_eq!(io_err.to_string(), "I/O error: disk failure");
    assert!(io_err.source().is_some());

    let ctx_err = MsiError::from(IoContext::from(std::io::Error::other("ctx failure")));
    assert_eq!(ctx_err.to_string(), "I/O error: ctx failure");

    let nul_res = CString::new("abc\0def");
    assert!(nul_res.is_err());
    if let Err(nul_err) = nul_res {
        let converted = MsiError::from(nul_err);
        assert!(matches!(converted, MsiError::InvalidArgument { .. }));
        assert!(converted.to_string().contains("cstring"));
    }

    let invalid_bytes = std::hint::black_box([0xFF_u8, 0xFE_u8]);
    let utf8_res = std::str::from_utf8(&invalid_bytes);
    assert!(utf8_res.is_err());
    if let Err(utf8_err) = utf8_res {
        let converted = MsiError::from(utf8_err);
        assert!(converted.source().is_some());
        assert!(converted.to_string().contains("utf8"));
    }

    let string_utf8_res = String::from_utf8(vec![0xFF]);
    assert!(string_utf8_res.is_err());
    if let Err(from_utf8_err) = string_utf8_res {
        let converted = MsiError::from(from_utf8_err);
        assert!(converted.source().is_some());
    }
}

/// Verifies `Display` formatting for core validation, layout, and SQL [`MsiError`] variants.
#[test]
fn test_display_core_and_layout_variants() {
    let cases = [
        (
            MsiError::InvalidArgument {
                argument: "name".to_string(),
                reason: "empty".to_string(),
            },
            "Invalid argument 'name': empty",
        ),
        (
            MsiError::MissingTable {
                name: "Property".to_string(),
            },
            "Missing required table: Property",
        ),
        (
            MsiError::FileNotFound {
                path: "setup.cab".to_string(),
            },
            "File not found: setup.cab",
        ),
        (
            MsiError::Validation {
                element: "Product".to_string(),
                reason: "invalid code".to_string(),
            },
            "Validation error on Product: invalid code",
        ),
        (
            MsiError::DataIntegrity {
                context: IntegrityContext::RecordSerialization,
                reason: "overflow".to_string(),
            },
            "Data integrity error in record serialization: overflow",
        ),
        (
            MsiError::PhysicalLayoutMismatch {
                table: "File".to_string(),
                expected_cols: 8,
                actual_cols: 7,
            },
            "Physical layout mismatch for table 'File': expected 8 columns, actual 7",
        ),
        (
            MsiError::PhysicalLayoutError {
                reason: "bad width".to_string(),
            },
            "Physical layout error: bad width",
        ),
        (
            MsiError::IntegerEncodingError {
                column: "Sequence".to_string(),
                value: 99_999,
                reason: "out of range".to_string(),
            },
            "Integer encoding error for column 'Sequence' with value 99999: out of range",
        ),
        (
            MsiError::StreamNameEncodingError {
                name: "bad*name".to_string(),
                reason: "illegal char".to_string(),
            },
            "Stream name encoding error for 'bad*name': illegal char",
        ),
        (
            MsiError::CabinetCodec {
                codec: CompressionType::Mszip,
                direction: CodecDirection::Compress,
                reason: "deflate error".to_string(),
            },
            "Cabinet MSZIP compression failed: deflate error",
        ),
        (
            MsiError::Unsupported {
                name: "Quantum".to_string(),
            },
            "Unsupported feature: Quantum",
        ),
        (
            MsiError::Sql {
                message: "unexpected EOF".to_string(),
            },
            "SQL query error: unexpected EOF",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for CFB compound document header [`MsiError`] variants.
#[test]
fn test_display_cfb_header_variants() {
    let cases = [
        (
            MsiError::InvalidCfbSignature { found: [0; 8] },
            "Invalid CFB header signature: [00, 00, 00, 00, 00, 00, 00, 00]",
        ),
        (
            MsiError::InvalidCfbClsid { found: [1; 16] },
            "Invalid CFB header CLSID: [01, 01, 01, 01, 01, 01, 01, 01, 01, 01, 01, 01, 01, 01, 01, 01]",
        ),
        (
            MsiError::InvalidCfbMinorVersion { found: 0x0012 },
            "Invalid CFB minor version: 0x0012",
        ),
        (
            MsiError::InvalidCfbMajorVersion { found: 0x0002 },
            "Invalid CFB major version: 0x0002",
        ),
        (
            MsiError::InvalidCfbByteOrder { found: 0xFEFF },
            "Invalid CFB byte order marker: 0xFEFF",
        ),
        (
            MsiError::InvalidCfbSectorShift {
                major_version: 3,
                shift: 12,
            },
            "Invalid CFB sector shift 12 for major version 3",
        ),
        (
            MsiError::InvalidCfbMiniSectorShift { shift: 7 },
            "Invalid CFB mini sector shift: 0x0007",
        ),
        (
            MsiError::InvalidCfbReserved { found: [2; 6] },
            "Invalid CFB header reserved bytes: [02, 02, 02, 02, 02, 02]",
        ),
        (
            MsiError::InvalidCfbDirectorySectors {
                major_version: 3,
                count: 4,
            },
            "Invalid CFB directory sector count 4 for major version 3",
        ),
        (
            MsiError::InvalidCfbMiniStreamCutoff { cutoff: 2048 },
            "Invalid CFB mini stream cutoff size: 2048",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for CFB sector, directory, and stream [`MsiError`] variants.
#[test]
fn test_display_cfb_sector_and_stream_variants() {
    let cases = [
        (
            MsiError::InvalidSector {
                sector: 0x10,
                reason: "unallocated".to_string(),
            },
            "Invalid sector index 0x00000010: unallocated",
        ),
        (
            MsiError::SectorChainCycle { sector: 0x05 },
            "Cycle detected in CFB sector chain starting at sector 0x00000005",
        ),
        (
            MsiError::InvalidDirectoryEntry {
                index: 3,
                reason: "unknown type".to_string(),
            },
            "Invalid directory entry at index 3: unknown type",
        ),
        (
            MsiError::StreamNotFound {
                name: "_Tables".to_string(),
            },
            "Stream '_Tables' was not found in container",
        ),
        (
            MsiError::DuplicateDirectoryEntry {
                name: "File".to_string(),
            },
            "Duplicate directory entry name 'File'",
        ),
        (
            MsiError::CfbCorrupted {
                offset: 512,
                reason: "short read".to_string(),
            },
            "CFB corruption at byte offset 512: short read",
        ),
        (
            MsiError::InvalidStreamName {
                name: "a:b".to_string(),
                reason: "colon".to_string(),
            },
            "Invalid stream name 'a:b': colon",
        ),
        (
            MsiError::StreamSizeMismatch {
                expected: 100,
                actual: 50,
            },
            "Stream size mismatch: expected 100 bytes, got 50 bytes",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for Cabinet and binary database [`MsiError`] variants.
#[test]
fn test_display_cabinet_and_database_variants() {
    let cases = [
        (
            MsiError::InvalidCabSignature {
                found: [1, 2, 3, 4],
            },
            "Invalid Cabinet signature: [01, 02, 03, 04]",
        ),
        (
            MsiError::InvalidCabVersion { major: 1, minor: 2 },
            "Unsupported Cabinet version 1.2",
        ),
        (
            MsiError::InvalidCabChecksum {
                expected: 0xAABB,
                actual: 0xCCDD,
            },
            "Cabinet checksum mismatch: expected 0x0000AABB, actual 0x0000CCDD",
        ),
        (
            MsiError::InvalidCabData {
                reason: "short header".to_string(),
            },
            "Invalid Cabinet data: short header",
        ),
        (
            MsiError::InvalidMszipSignature {
                expected: *b"CK",
                actual: [0, 0],
            },
            "Invalid MSZIP signature: expected [43, 4B], actual [00, 00]",
        ),
        (
            MsiError::DecompressedSizeMismatch {
                expected: 32,
                actual: 16,
            },
            "Decompressed size mismatch: expected 32, actual 16",
        ),
        (
            MsiError::InvalidCabinetFolderIndex { index: 4, max: 1 },
            "Invalid cabinet folder index: 4 (max 1)",
        ),
        (
            MsiError::CabinetDeduplicationConflict {
                path: "app.exe".to_string(),
                reason: "hash differs".to_string(),
            },
            "Cabinet deduplication conflict for 'app.exe': hash differs",
        ),
        (
            MsiError::CabinetFileNotFound {
                name: "readme.txt".to_string(),
            },
            "File 'readme.txt' was not found in Cabinet archive",
        ),
        (
            MsiError::InvalidColumnType { raw: 0x00FF },
            "Invalid MSI column type bitmask: 0x00FF",
        ),
        (
            MsiError::InvalidStringPool {
                reason: "truncated".to_string(),
            },
            "Invalid MSI string pool: truncated",
        ),
        (
            MsiError::StringPoolIndexOutOfBounds { index: 10, max: 3 },
            "String pool index 10 out of bounds (max 3)",
        ),
        (
            MsiError::InvalidSummaryInfo {
                reason: "bad magic".to_string(),
            },
            "Invalid Summary Information stream: bad magic",
        ),
        (
            MsiError::RecordLengthMismatch {
                expected: 5,
                actual: 3,
            },
            "Record length mismatch: expected 5, actual 3",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for `WiX` compiler, linker, and ICE [`MsiError`] variants.
#[test]
fn test_display_wix_variants() {
    let cases = [
        (
            MsiError::Preprocessor {
                line: 2,
                column: 5,
                message: "undefined var".to_string(),
            },
            "WiX preprocessor error at 2:5: undefined var",
        ),
        (
            MsiError::XmlParse {
                line: 4,
                column: 1,
                message: "unclosed tag".to_string(),
            },
            "WiX XML parse error at 4:1: unclosed tag",
        ),
        (
            MsiError::WixCompiler {
                element: "Component".to_string(),
                message: "missing Guid".to_string(),
            },
            "WiX compiler error in element 'Component': missing Guid",
        ),
        (
            MsiError::InvalidWixObject {
                reason: "corrupt json".to_string(),
            },
            "Invalid WiX intermediate object file: corrupt json",
        ),
        (
            MsiError::WixLinker {
                message: "unresolved ref".to_string(),
            },
            "WiX linker error: unresolved ref",
        ),
        (
            MsiError::WixExtension {
                extension: "WixUtilExtension".to_string(),
                message: "invalid attr".to_string(),
            },
            "WiX extension error in 'WixUtilExtension': invalid attr",
        ),
        (
            MsiError::ExtensionXmlParse {
                extension: "WixIIsExtension".to_string(),
                reason: "missing port".to_string(),
            },
            "WiX extension XML parse error in 'WixIIsExtension': missing port",
        ),
        (
            MsiError::LinkerPayloadError {
                payload_id: "F_App".to_string(),
                reason: "io err".to_string(),
            },
            "Linker payload error for 'F_App': io err",
        ),
        (
            MsiError::CustomActionBridgeError {
                action: "CA_Init".to_string(),
                reason: "unknown type".to_string(),
            },
            "Custom action bridge error for 'CA_Init': unknown type",
        ),
        (
            MsiError::IceValidation {
                ice: "ICE03".to_string(),
                message: "invalid identifier".to_string(),
            },
            "ICE validation failure [ICE03]: invalid identifier",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for transaction execution, UI, and IPC [`MsiError`] variants.
#[test]
fn test_display_execution_and_ui_variants() {
    let cases = [
        (
            MsiError::ExecutionFailed {
                action: "InstallFiles".to_string(),
                return_code: 1603,
                message: "permission denied".to_string(),
            },
            "Action 'InstallFiles' failed with return code 1603: permission denied",
        ),
        (
            MsiError::RollbackFailed {
                action: "WriteRegistryValues".to_string(),
                reason: "locked".to_string(),
            },
            "Rollback failed during action 'WriteRegistryValues': locked",
        ),
        (
            MsiError::TransactionStateMismatch {
                expected: "Active".to_string(),
                actual: "Idle".to_string(),
            },
            "Transaction state mismatch: expected 'Active', found 'Idle'",
        ),
        (
            MsiError::DiskCostExceeded {
                volume: "/".to_string(),
                required_bytes: 1024,
                available_bytes: 512,
            },
            "Insufficient disk space on volume '/': required 1024 bytes, available 512 bytes",
        ),
        (
            MsiError::CustomActionFailed {
                action: "CA_Run".to_string(),
                reason: "exit 1".to_string(),
            },
            "Custom action 'CA_Run' failed: exit 1",
        ),
        (
            MsiError::ScriptError {
                opcode: "FileCopy".to_string(),
                reason: "corrupt".to_string(),
            },
            "Script processing error on opcode 'FileCopy': corrupt",
        ),
        (
            MsiError::UiError {
                dialog: "WelcomeDlg".to_string(),
                control: "Next".to_string(),
                reason: "missing target".to_string(),
            },
            "UI error in dialog 'WelcomeDlg' control 'Next': missing target",
        ),
        (
            MsiError::UiRender {
                component: "PushButton",
                reason: "zero bounds".to_string(),
            },
            "UI render error in PushButton: zero bounds",
        ),
        (
            MsiError::GuiRuntime {
                reason: "no display".to_string(),
            },
            "GUI runtime error: no display",
        ),
        (
            MsiError::ScriptRuntimeError {
                line: 10,
                col: 3,
                message: "TypeError".to_string(),
            },
            "Script runtime error at line 10, col 3: TypeError",
        ),
        (
            MsiError::WorkerIpcError {
                reason: "bad hmac".to_string(),
            },
            "Worker IPC error: bad hmac",
        ),
        (
            MsiError::Ipc {
                channel: "custom_action",
                reason: "closed".to_string(),
            },
            "IPC error on custom_action: closed",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for bare-metal boot, disk, and sysroot [`MsiError`] variants.
#[test]
fn test_display_bare_metal_variants() {
    let cases = [
        (
            MsiError::BootHarnessError {
                recipe: "uefi-x64".to_string(),
                reason: "qemu missing".to_string(),
            },
            "Boot harness error for recipe 'uefi-x64': qemu missing",
        ),
        (
            MsiError::ConsoleInitError {
                device: "/dev/tty0".to_string(),
                reason: "busy".to_string(),
            },
            "Console initialization error on device '/dev/tty0': busy",
        ),
        (
            MsiError::UkiPackageError {
                reason: "missing stub".to_string(),
            },
            "UKI packaging error: missing stub",
        ),
        (
            MsiError::BlockDeviceError {
                path: "/dev/nvme0n1".to_string(),
                reason: "read-only".to_string(),
            },
            "Block device error on '/dev/nvme0n1': read-only",
        ),
        (
            MsiError::PartitionError {
                reason: "gpt overlap".to_string(),
            },
            "Partition error: gpt overlap",
        ),
        (
            MsiError::FileSystemFormatError {
                fs_type: "FAT32".to_string(),
                reason: "too small".to_string(),
            },
            "Filesystem formatting error for 'FAT32': too small",
        ),
        (
            MsiError::SysrootMountError {
                path: "/mnt/target".to_string(),
                reason: "not mounted".to_string(),
            },
            "Sysroot mount error at '/mnt/target': not mounted",
        ),
        (
            MsiError::BootloaderError {
                target: "ESP".to_string(),
                reason: "full".to_string(),
            },
            "Bootloader error for target 'ESP': full",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for registry, permissions, driver, and target OS [`MsiError`] variants.
#[test]
fn test_display_registry_and_platform_variants() {
    let cases = [
        (
            MsiError::RegistryHiveError {
                hive: "SOFTWARE".to_string(),
                reason: "bad checksum".to_string(),
            },
            "Registry hive error on 'SOFTWARE': bad checksum",
        ),
        (
            MsiError::Registry {
                key: "HKLM\\Software".to_string(),
                reason: "not found".to_string(),
            },
            "Registry error at 'HKLM\\Software': not found",
        ),
        (
            MsiError::Permissions {
                target: "/etc/app".to_string(),
                reason: "invalid sid".to_string(),
            },
            "Permissions error on '/etc/app': invalid sid",
        ),
        (
            MsiError::DriverServicingError {
                inf: "net.inf".to_string(),
                reason: "missing cat".to_string(),
            },
            "Driver servicing error for INF 'net.inf': missing cat",
        ),
        (
            MsiError::UnattendError {
                reason: "invalid xml".to_string(),
            },
            "Unattend configuration error: invalid xml",
        ),
        (
            MsiError::UnsupportedPlatform {
                platform: "plan9".to_string(),
                reason: "no provider".to_string(),
            },
            "Unsupported platform 'plan9': no provider",
        ),
        (
            MsiError::UnsupportedPlatformFeature {
                feature: "WinSxS".to_string(),
                target_os: TargetOs::MacOs,
                reason: "Windows-only".to_string(),
            },
            "Feature 'WinSxS' is unsupported on target OS MacOs: Windows-only",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for system service, provisioning, and host config [`MsiError`] variants.
#[test]
fn test_display_service_and_host_config_variants() {
    let cases = [
        (
            MsiError::NetworkConfigError {
                reason: "bad cidr".to_string(),
            },
            "Network configuration error: bad cidr",
        ),
        (
            MsiError::UserProvisioningError {
                reason: "uid collision".to_string(),
            },
            "User provisioning error: uid collision",
        ),
        (
            MsiError::UserManagement {
                account: "svc_app".to_string(),
                reason: "group missing".to_string(),
            },
            "User management error for 'svc_app': group missing",
        ),
        (
            MsiError::LiveMediaError {
                reason: "xorriso failed".to_string(),
            },
            "Live media error: xorriso failed",
        ),
        (
            MsiError::BurnBundleError {
                reason: "chain empty".to_string(),
            },
            "Burn bundle error: chain empty",
        ),
        (
            MsiError::Chainer {
                stage: "execute",
                reason: "child failed".to_string(),
            },
            "Chainer error in execute: child failed",
        ),
        (
            MsiError::SqlProvisioning {
                engine: "sqlite",
                reason: "syntax".to_string(),
            },
            "SQL provisioning error (sqlite): syntax",
        ),
        (
            MsiError::ServiceConfiguration {
                service: "AppSvc".to_string(),
                reason: "timeout".to_string(),
            },
            "Service configuration error for 'AppSvc': timeout",
        ),
        (
            MsiError::Daemon {
                daemon: "systemd",
                reason: "unit invalid".to_string(),
            },
            "systemd daemon error: unit invalid",
        ),
        (
            MsiError::SystemConfiguration {
                component: "profile",
                reason: "unterminated quote".to_string(),
            },
            "System configuration error in profile: unterminated quote",
        ),
        (
            MsiError::OdbcConfig {
                driver: "PostgreSQL".to_string(),
                reason: "missing lib".to_string(),
            },
            "ODBC configuration error for 'PostgreSQL': missing lib",
        ),
        (
            MsiError::FontRegistration {
                stage: FontStage::HeaderParse,
                reason: "bad magic".to_string(),
            },
            "Font registration error during header parse: bad magic",
        ),
        (
            MsiError::IisConfiguration {
                target: "DefaultAppPool".to_string(),
                reason: "invalid name".to_string(),
            },
            "IIS configuration error for 'DefaultAppPool': invalid name",
        ),
        (
            MsiError::FirewallConfig {
                rule: "AllowHttp".to_string(),
                reason: "port 0".to_string(),
            },
            "Firewall configuration error for 'AllowHttp': port 0",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for COM, assembly, delta, and database merge [`MsiError`] variants.
#[test]
fn test_display_com_assembly_and_merge_variants() {
    let cases = [
        (
            MsiError::ComRpc {
                operation: "connect",
                reason: "refused".to_string(),
            },
            "COM/RPC error in connect: refused",
        ),
        (
            MsiError::MsiServer {
                operation: "apply",
                reason: "aborted".to_string(),
            },
            "MSI server error in apply: aborted",
        ),
        (
            MsiError::Assembly {
                assembly: "MyLib".to_string(),
                reason: "missing token".to_string(),
            },
            "Assembly error for 'MyLib': missing token",
        ),
        (
            MsiError::SxS {
                assembly: "VC90".to_string(),
                reason: "manifest".to_string(),
            },
            "WinSxS error for 'VC90': manifest",
        ),
        (
            MsiError::DispatchBridge {
                member: "InstallProduct".to_string(),
                reason: "type mismatch".to_string(),
            },
            "IDispatch bridge error on 'InstallProduct': type mismatch",
        ),
        (
            MsiError::ActiveX {
                prog_id: "WScript.Shell".to_string(),
                reason: "not registered".to_string(),
            },
            "ActiveX error for 'WScript.Shell': not registered",
        ),
        (
            MsiError::DeltaDecode {
                offset: 12,
                reason: "bad header".to_string(),
            },
            "Delta decode error at byte 12: bad header",
        ),
        (
            MsiError::ActionExecution {
                action: "CostFinalize".to_string(),
                reason: "missing dir".to_string(),
            },
            "Action 'CostFinalize' execution error: missing dir",
        ),
        (
            MsiError::Locator {
                locator: "RegLoc1".to_string(),
                reason: "bad root".to_string(),
            },
            "Component locator 'RegLoc1' error: bad root",
        ),
        (
            MsiError::DatabaseMerge {
                table: "Feature".to_string(),
                reason: "pk collision".to_string(),
            },
            "Database merge error on table 'Feature': pk collision",
        ),
        (
            MsiError::DatabaseExport {
                table: "Property".to_string(),
                reason: "read-only".to_string(),
            },
            "Database export error on table 'Property': read-only",
        ),
        (
            MsiError::SourceList {
                media: "disk1.cab".to_string(),
                reason: "unreachable".to_string(),
            },
            "Source list error for 'disk1.cab': unreachable",
        ),
        (
            MsiError::Advertisement {
                context: "script",
                reason: "bad header".to_string(),
            },
            "Advertisement error in script: bad header",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for transform, patch, logging, and signature [`MsiError`] variants.
#[test]
fn test_display_patch_and_signature_variants() {
    let cases = [
        (
            MsiError::TransformConflict {
                reason: "product mismatch".to_string(),
            },
            "Transform conflict: product mismatch",
        ),
        (
            MsiError::InvalidTransform {
                reason: "missing stream".to_string(),
            },
            "Invalid transform: missing stream",
        ),
        (
            MsiError::PatchXmlParse {
                reason: "invalid root".to_string(),
            },
            "Patch XML parse error: invalid root",
        ),
        (
            MsiError::PatchCorruptCab {
                reason: "truncated".to_string(),
            },
            "Patch CAB corrupted: truncated",
        ),
        (
            MsiError::PatchApplication {
                stage: "transform",
                reason: "conflict".to_string(),
            },
            "Patch application error in transform: conflict",
        ),
        (
            MsiError::PatchSuperseded {
                patch_code: "{11111111-1111-1111-1111-111111111111}".to_string(),
                reason: "older".to_string(),
            },
            "Patch '{11111111-1111-1111-1111-111111111111}' superseded: older",
        ),
        (
            MsiError::WrongPatchBaseline {
                expected: "1.0.0".to_string(),
                reason: "2.0.0".to_string(),
            },
            "Wrong patch baseline (expected '1.0.0'): 2.0.0",
        ),
        (
            MsiError::InvalidPatchSequence {
                sequence_id: "Seq1".to_string(),
                reason: "invalid version".to_string(),
            },
            "Invalid patch sequence 'Seq1': invalid version",
        ),
        (
            MsiError::LoggingCallback {
                sink: "external_ui",
                reason: "fault".to_string(),
            },
            "Logging callback error (external_ui): fault",
        ),
        (
            MsiError::ComRegistration {
                target: "foo.dll".to_string(),
                reason: "missing clsid".to_string(),
            },
            "COM registration error for 'foo.dll': missing clsid",
        ),
        (
            MsiError::SignatureVerification {
                target: "app.msi".to_string(),
                reason: "digest mismatch".to_string(),
            },
            "Signature verification error on 'app.msi': digest mismatch",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for architecture, summary template, and WIM [`MsiError`] variants.
#[test]
fn test_display_architecture_and_wim_variants() {
    let cases = [
        (
            MsiError::InvalidArchitecture {
                name: "sparc".to_string(),
            },
            "Invalid architecture 'sparc'",
        ),
        (
            MsiError::UnsupportedArchitecture {
                raw: "ia64".to_string(),
            },
            "Unsupported target architecture 'ia64'",
        ),
        (
            MsiError::ArchitectureMismatch {
                expected: "x64".to_string(),
                actual: "x86".to_string(),
                context: "Component".to_string(),
            },
            "Architecture mismatch in Component: expected 'x64', found 'x86'",
        ),
        (
            MsiError::InvalidBitness {
                element: "Component".to_string(),
                value: "invalid".to_string(),
            },
            "Invalid bitness value 'invalid' on element 'Component'",
        ),
        (
            MsiError::InvalidInstallerVersion {
                version: 100,
                architecture: "x64".to_string(),
                minimum_required: 200,
            },
            "Invalid installer version 100 for architecture 'x64' (minimum required: 200)",
        ),
        (
            MsiError::InvalidSummaryTemplate {
                template: "bad".to_string(),
                reason: "missing semicolon".to_string(),
            },
            "Invalid SummaryInformation template string 'bad': missing semicolon",
        ),
        (
            MsiError::InvalidStorageClsid {
                clsid: "not-a-guid".to_string(),
            },
            "Invalid storage CLSID 'not-a-guid'",
        ),
        (
            MsiError::WimInvalidMagic {
                magic: [1, 2, 3, 4, 5, 6, 7, 8],
            },
            "Invalid WIM magic signature: [1, 2, 3, 4, 5, 6, 7, 8]",
        ),
        (
            MsiError::WimChecksumMismatch {
                expected: "aa".to_string(),
                actual: "bb".to_string(),
            },
            "WIM checksum mismatch: expected aa, actual bb",
        ),
        (
            MsiError::WimDecompressionError {
                algorithm: "XPRESS".to_string(),
                reason: "truncated".to_string(),
            },
            "WIM decompression error in algorithm 'XPRESS': truncated",
        ),
        (
            MsiError::WimXmlParseError {
                reason: "bad utf16".to_string(),
            },
            "WIM XML parse error: bad utf16",
        ),
        (
            MsiError::WimFormat {
                context: "DirectoryEntry",
                reason: "short".to_string(),
            },
            "WIM format error in DirectoryEntry: short",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies `Display` formatting for launch conditions, virtual tables, path traversal, CLI, and FFI [`MsiError`] variants.
#[test]
fn test_display_cli_and_ffi_boundary_variants() {
    let cases = [
        (
            MsiError::LaunchConditionFailed {
                condition: "Privileged".to_string(),
                description: "Admin required".to_string(),
            },
            "Launch condition failed: Admin required",
        ),
        (
            MsiError::CustomActionServerProtocol {
                detail: "eof".to_string(),
            },
            "Custom Action Server protocol error: eof",
        ),
        (
            MsiError::ModuleRegistrationFailed {
                module: "a.dll".to_string(),
                action: "DllRegisterServer".to_string(),
                reason: "failed".to_string(),
            },
            "Module registration 'DllRegisterServer' failed for 'a.dll': failed",
        ),
        (
            MsiError::MsidbOperationFailed {
                operation: "export".to_string(),
                target: "File".to_string(),
                reason: "io".to_string(),
            },
            "msidb operation 'export' failed on 'File': io",
        ),
        (
            MsiError::VirtualTableError {
                table: "_Streams".to_string(),
                reason: "invalid col".to_string(),
            },
            "Virtual table '_Streams' error: invalid col",
        ),
        (
            MsiError::PathTraversal {
                entry: "../secret".to_string(),
                reason: "parent segment".to_string(),
            },
            "Unsafe relative path '../secret': parent segment",
        ),
        (
            MsiError::CliUsage {
                tool: "dark",
                reason: "missing input".to_string(),
            },
            "dark: missing input",
        ),
        (
            MsiError::FfiNullPointer {
                parameter: "out_pkg",
            },
            "FFI parameter 'out_pkg' must not be null",
        ),
        (
            MsiError::FfiBufferTooSmall {
                required: 32,
                provided: 8,
            },
            "FFI output buffer too small: required 32 bytes, provided 8 bytes",
        ),
        (
            MsiError::InvalidHandle {
                handle: 42,
                expected_kind: "database",
            },
            "Invalid MSI handle 42 (expected database)",
        ),
        (
            MsiError::PanicBoundary {
                message: "unexpected panic".to_string(),
            },
            "Panic intercepted at boundary: unexpected panic",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}

/// Verifies both passing and failing branches of [`crate::error::ensure`], [`crate::error::ensure_eq`], and [`crate::error::ensure_ne`].
#[test]
fn test_ensure_helpers_all_branches() {
    use crate::error::{ensure, ensure_eq, ensure_ne};

    assert_eq!(ensure(true, "must pass"), Ok(()));
    let fail = ensure(false, "expected failure");
    assert!(matches!(
        fail,
        Err(MsiError::Validation { ref reason, .. }) if reason == "expected failure"
    ));

    assert_eq!(ensure_eq("alpha", "alpha"), Ok(()));
    assert!(matches!(
        ensure_eq("alpha", "beta"),
        Err(MsiError::Validation { .. })
    ));

    assert_eq!(ensure_ne(&10_i32, &20_i32), Ok(()));
    assert!(matches!(
        ensure_ne(&10_i32, &10_i32),
        Err(MsiError::Validation { .. })
    ));

    assert_eq!(
        (|| -> crate::Result<()> {
            crate::check!(true);
            Ok(())
        })(),
        Ok(())
    );
    assert!((|| -> crate::Result<()> {
        crate::check!(false);
        Ok(())
    })()
    .is_err());
    assert_eq!(
        (|| -> crate::Result<()> {
            crate::check!(true, "detail {}", 1);
            Ok(())
        })(),
        Ok(())
    );
    assert!(matches!(
        (|| -> crate::Result<()> {
            crate::check!(false, "detail {}", 42);
            Ok(())
        })(),
        Err(MsiError::Validation { ref reason, .. }) if reason == "detail 42"
    ));

    assert_eq!(
        (|| -> crate::Result<()> {
            crate::check_eq!(String::from("x"), "x");
            Ok(())
        })(),
        Ok(())
    );
    assert!((|| -> crate::Result<()> {
        crate::check_eq!(1_u32, 2_u32);
        Ok(())
    })()
    .is_err());
    assert_eq!(
        (|| -> crate::Result<()> {
            crate::check_eq!(5_u32, 5_u32, "eq msg");
            Ok(())
        })(),
        Ok(())
    );
    assert!((|| -> crate::Result<()> {
        crate::check_eq!(5_u32, 6_u32, "eq {}", 6);
        Ok(())
    })()
    .is_err());

    assert_eq!(
        (|| -> crate::Result<()> {
            crate::check_ne!(1_u32, 2_u32);
            Ok(())
        })(),
        Ok(())
    );
    assert!((|| -> crate::Result<()> {
        crate::check_ne!(1_u32, 1_u32);
        Ok(())
    })()
    .is_err());
    assert_eq!(
        (|| -> crate::Result<()> {
            crate::check_ne!(1_u32, 2_u32, "ne msg");
            Ok(())
        })(),
        Ok(())
    );
    assert!((|| -> crate::Result<()> {
        crate::check_ne!(1_u32, 1_u32, "ne {}", 1);
        Ok(())
    })()
    .is_err());
}

/// Verifies bounds-checked slice, string, endian-read, and map lookup helpers in [`crate::error`].
#[test]
fn test_slice_and_map_helpers_all_branches() {
    let mut nums = [10_u32, 20_u32, 30_u32];
    assert_eq!(crate::error::slice_get(&nums, 1), Ok(&20_u32));
    assert_eq!(
        crate::error::slice_get(&nums, 0..2),
        Ok(&[10_u32, 20_u32][..])
    );
    assert!(crate::error::slice_get(&nums, 5).is_err());

    if let Ok(slot) = crate::error::slice_get_mut(&mut nums, 2) {
        *slot = 99;
    }
    assert_eq!(nums, [10_u32, 20_u32, 99_u32]);
    assert!(crate::error::slice_get_mut(&mut nums, 9).is_err());

    assert_eq!(crate::error::str_slice("hello", 1..4), Ok("ell"));
    assert!(crate::error::str_slice("hello", 1..99).is_err());
    assert!(crate::error::str_slice("é", 0..1).is_err());

    crate::error::slice_set(&mut nums, 0, 77);
    crate::error::slice_set(&mut nums, 99, 88);
    assert_eq!(nums[0], 77);

    let bump = |v: &mut u32| *v = v.saturating_add(1);
    crate::error::slice_with_mut(&mut nums, 0, bump);
    crate::error::slice_with_mut(&mut nums, 99, bump);
    assert_eq!(nums[0], 78);

    crate::error::slice_copy(&mut nums, 1..3, &[55, 66]);
    crate::error::slice_copy(&mut nums, 1..3, &[1]);
    crate::error::slice_copy(&mut nums, 2..9, &[1, 2]);
    assert_eq!(nums, [78, 55, 66]);

    crate::error::slice_fill(&mut nums, 0..2, 11);
    crate::error::slice_fill(&mut nums, 0..9, 22);
    assert_eq!(nums, [11, 11, 66]);

    let mut hm = std::collections::HashMap::new();
    hm.insert("k".to_string(), 42_u32);
    assert_eq!(crate::error::map_get(&hm, "k"), Ok(&42_u32));
    assert!(crate::error::map_get(&hm, "missing").is_err());

    let mut bm = std::collections::BTreeMap::new();
    bm.insert("k".to_string(), 7_u32);
    assert_eq!(crate::error::btree_get(&bm, "k"), Ok(&7_u32));
    assert!(crate::error::btree_get(&bm, "missing").is_err());

    assert_eq!(
        crate::database::FieldValue::default(),
        crate::database::FieldValue::Null
    );
    assert_eq!(
        crate::wix::wixobj::SectionType::default(),
        crate::wix::wixobj::SectionType::Fragment
    );
    assert_eq!(crate::wix::wixobj::Symbol::default().id, "");
    assert_eq!(crate::wix::wixobj::Reference::default().id, "");
    assert_eq!(crate::wix::wixobj::IntermediateTable::default().name, "");
    assert_eq!(
        crate::wix::wixobj::IntermediateSection::default()
            .tables
            .len(),
        0
    );

    let sample = [1_u8, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(crate::error::read_u16_le(&sample, 0), 0x0201);
    assert_eq!(crate::error::read_u16_le(&sample, 8), 0);
    assert_eq!(crate::error::read_u32_le(&sample, 0), 0x0403_0201);
    assert_eq!(crate::error::read_u32_le(&sample, 7), 0);
    assert_eq!(crate::error::read_i32_le(&sample, 0), 0x0403_0201);
    assert_eq!(crate::error::read_i32_le(&sample, 7), 0);
    assert_eq!(crate::error::read_u64_le(&sample, 0), 0x0807_0605_0403_0201);
    assert_eq!(crate::error::read_u64_le(&sample, 2), 0);
    assert_eq!(crate::error::read_u32_be(&sample, 0), 0x0102_0304);
    assert_eq!(crate::error::read_u32_be(&sample, 7), 0);
}
