//! Deterministic translation between [`crate::MsiError`] and C-ABI, Win32 `LSTATUS`, and COM `HRESULT` codes.

use super::MsiError;

/// C-ABI status code indicating success (`0`).
pub const MSI_SUCCESS: i32 = 0;

/// C-ABI status code indicating a required pointer parameter was NULL (`-1`).
pub const MSI_ERROR_NULL_POINTER: i32 = -1;

/// C-ABI status code indicating an invalid caller argument (`-2`).
pub const MSI_ERROR_INVALID_ARGUMENT: i32 = -2;

/// C-ABI status code indicating MSI or `WiX` semantic validation failure (`-3`).
pub const MSI_ERROR_VALIDATION: i32 = -3;

/// C-ABI status code indicating filesystem or stream I/O failure (`-4`).
pub const MSI_ERROR_IO: i32 = -4;

/// C-ABI status code indicating Cabinet compression, decompression, or container failure (`-5`).
pub const MSI_ERROR_CABINET: i32 = -5;

/// C-ABI status code indicating MSI relational database or catalog failure (`-6`).
pub const MSI_ERROR_DATABASE: i32 = -6;

/// C-ABI status code indicating `WiX` XML, preprocessor, compiler, or linker failure (`-7`).
pub const MSI_ERROR_WIX: i32 = -7;

/// C-ABI status code indicating caller output buffer capacity was insufficient (`-8`).
pub const MSI_ERROR_BUFFER_TOO_SMALL: i32 = -8;

/// C-ABI status code indicating an unhandled panic was caught at the boundary (`-99`).
pub const MSI_ERROR_PANIC: i32 = -99;

/// COM `HRESULT` generic failure (`0x80004005`).
pub const E_FAIL: i32 = -2_147_467_259;

/// COM `HRESULT` invalid argument (`0x80070057`).
pub const E_INVALIDARG: i32 = -2_147_024_809;

/// COM `HRESULT` structured-storage file/stream not found (`0x80030002`).
pub const STG_E_FILENOTFOUND: i32 = -2_147_287_038;

/// COM `HRESULT` structured-storage read fault (`0x8003001E`).
pub const STG_E_READFAULT: i32 = -2_147_287_010;

/// COM `HRESULT` operation not implemented (`0x80004001`).
pub const E_NOTIMPL: i32 = -2_147_467_263;

/// COM `HRESULT` invalid `ProgID` / class string (`0x800401F3`).
pub const CO_E_CLASSSTRING: i32 = -2_147_221_005;

/// Win32 `ERROR_SUCCESS` (`0`).
pub const WIN32_ERROR_SUCCESS: u32 = 0;

/// Win32 `ERROR_FILE_NOT_FOUND` (`2`).
pub const WIN32_ERROR_FILE_NOT_FOUND: u32 = 2;

/// Win32 `ERROR_INVALID_HANDLE` (`6`).
pub const WIN32_ERROR_INVALID_HANDLE: u32 = 6;

/// Win32 `ERROR_INVALID_DATA` (`13`).
pub const WIN32_ERROR_INVALID_DATA: u32 = 13;

/// Win32 `ERROR_NOT_SUPPORTED` (`50`).
pub const WIN32_ERROR_NOT_SUPPORTED: u32 = 50;

/// Win32 `ERROR_INVALID_PARAMETER` (`87`).
pub const WIN32_ERROR_INVALID_PARAMETER: u32 = 87;

/// Win32 `ERROR_OPEN_FAILED` (`110`).
pub const WIN32_ERROR_OPEN_FAILED: u32 = 110;

/// Win32 `ERROR_MORE_DATA` (`234`).
pub const WIN32_ERROR_MORE_DATA: u32 = 234;

/// Win32 `ERROR_INSTALL_SERVICE_FAILURE` (`1601`).
pub const WIN32_ERROR_INSTALL_SERVICE_FAILURE: u32 = 1601;

/// Win32 `ERROR_INSTALL_FAILURE` (`1603`).
pub const WIN32_ERROR_INSTALL_FAILURE: u32 = 1603;

/// Win32 `ERROR_INSTALL_TRANSFORM_FAILURE` (`1624`).
pub const WIN32_ERROR_INSTALL_TRANSFORM_FAILURE: u32 = 1624;

/// Win32 `ERROR_FUNCTION_FAILED` (`1627`).
pub const WIN32_ERROR_FUNCTION_FAILED: u32 = 1627;

/// Win32 `ERROR_PATCH_TARGET_NOT_FOUND` (`1642`).
pub const WIN32_ERROR_PATCH_TARGET_NOT_FOUND: u32 = 1642;

/// Win32 `ERROR_PATCH_PACKAGE_REJECTED` (`1643`).
pub const WIN32_ERROR_PATCH_PACKAGE_REJECTED: u32 = 1643;

/// Win32 `ERROR_PATCH_NO_SEQUENCE` (`1648`).
pub const WIN32_ERROR_PATCH_NO_SEQUENCE: u32 = 1648;

impl MsiError {
    /// Returns `true` when `self` denotes a structural container, schema, or header format violation.
    ///
    /// # Returns
    ///
    /// `true` for CFB, Cabinet, WIM, schema, or path-traversal format errors; `false` otherwise.
    #[must_use]
    pub const fn is_data_format_error(&self) -> bool {
        matches!(
            self,
            Self::InvalidCfbSignature { .. }
                | Self::InvalidCfbClsid { .. }
                | Self::InvalidCfbMinorVersion { .. }
                | Self::InvalidCfbMajorVersion { .. }
                | Self::InvalidCfbByteOrder { .. }
                | Self::InvalidCfbSectorShift { .. }
                | Self::InvalidCfbMiniSectorShift { .. }
                | Self::InvalidCfbReserved { .. }
                | Self::InvalidCfbDirectorySectors { .. }
                | Self::InvalidCfbMiniStreamCutoff { .. }
                | Self::InvalidSector { .. }
                | Self::InvalidDirectoryEntry { .. }
                | Self::InvalidStreamName { .. }
                | Self::StreamSizeMismatch { .. }
                | Self::InvalidCabSignature { .. }
                | Self::InvalidCabVersion { .. }
                | Self::InvalidCabChecksum { .. }
                | Self::InvalidCabData { .. }
                | Self::InvalidColumnType { .. }
                | Self::InvalidStringPool { .. }
                | Self::StringPoolIndexOutOfBounds { .. }
                | Self::InvalidSummaryInfo { .. }
                | Self::RecordLengthMismatch { .. }
                | Self::InvalidWixObject { .. }
                | Self::TransactionStateMismatch { .. }
                | Self::InvalidArchitecture { .. }
                | Self::UnsupportedArchitecture { .. }
                | Self::ArchitectureMismatch { .. }
                | Self::InvalidBitness { .. }
                | Self::InvalidInstallerVersion { .. }
                | Self::InvalidSummaryTemplate { .. }
                | Self::InvalidStorageClsid { .. }
                | Self::WimInvalidMagic { .. }
                | Self::WimChecksumMismatch { .. }
                | Self::WimFormat { .. }
                | Self::PathTraversal { .. }
        )
    }

    /// Translates `self` into a C-ABI `MSI_ERROR_*` status integer.
    ///
    /// # Returns
    ///
    /// Negative `MSI_ERROR_*` status constant describing the failure category.
    #[must_use]
    pub const fn to_ffi_code(&self) -> i32 {
        match self {
            Self::FfiNullPointer { .. } => MSI_ERROR_NULL_POINTER,
            Self::FfiBufferTooSmall { .. } => MSI_ERROR_BUFFER_TOO_SMALL,
            Self::PanicBoundary { .. } => MSI_ERROR_PANIC,
            Self::Validation { .. } => MSI_ERROR_VALIDATION,
            Self::Io(_) => MSI_ERROR_IO,
            Self::CabinetCodec { .. }
            | Self::InvalidCabSignature { .. }
            | Self::InvalidCabVersion { .. }
            | Self::InvalidCabChecksum { .. }
            | Self::InvalidCabData { .. }
            | Self::InvalidMszipSignature { .. }
            | Self::DecompressedSizeMismatch { .. }
            | Self::InvalidCabinetFolderIndex { .. }
            | Self::CabinetDeduplicationConflict { .. }
            | Self::CabinetFileNotFound { .. } => MSI_ERROR_CABINET,
            Self::MissingTable { .. }
            | Self::RecordLengthMismatch { .. }
            | Self::InvalidStringPool { .. }
            | Self::StringPoolIndexOutOfBounds { .. }
            | Self::InvalidSummaryInfo { .. }
            | Self::InvalidColumnType { .. }
            | Self::MsidbOperationFailed { .. }
            | Self::VirtualTableError { .. } => MSI_ERROR_DATABASE,
            Self::Preprocessor { .. }
            | Self::XmlParse { .. }
            | Self::WixCompiler { .. }
            | Self::InvalidWixObject { .. }
            | Self::WixLinker { .. }
            | Self::IceValidation { .. }
            | Self::PatchXmlParse { .. }
            | Self::PatchCorruptCab { .. } => MSI_ERROR_WIX,
            _ => MSI_ERROR_INVALID_ARGUMENT,
        }
    }

    /// Translates `self` into a COM `HRESULT` code.
    ///
    /// # Returns
    ///
    /// Standard COM `HRESULT` or MSI patch/transform error code.
    #[must_use]
    pub const fn to_hresult(&self) -> i32 {
        if self.is_data_format_error() {
            return E_INVALIDARG;
        }
        match self {
            Self::Io(_) | Self::PatchCorruptCab { .. } => STG_E_READFAULT,
            Self::MissingTable { .. }
            | Self::FileNotFound { .. }
            | Self::StreamNotFound { .. }
            | Self::CabinetFileNotFound { .. } => STG_E_FILENOTFOUND,
            Self::Unsupported { .. }
            | Self::UnsupportedPlatform { .. }
            | Self::UnsupportedPlatformFeature { .. } => E_NOTIMPL,
            Self::ComRpc { .. } | Self::DispatchBridge { .. } | Self::ActiveX { .. } => {
                CO_E_CLASSSTRING
            }
            Self::TransformConflict { .. } | Self::InvalidTransform { .. } => 1624,
            Self::PatchSuperseded { .. } => 1648,
            Self::WrongPatchBaseline { .. } => 1642,
            Self::InvalidPatchSequence { .. } => 1643,
            Self::InvalidArgument { .. }
            | Self::FfiNullPointer { .. }
            | Self::FfiUtf8 { .. }
            | Self::FfiBufferTooSmall { .. }
            | Self::InvalidHandle { .. } => E_INVALIDARG,
            _ => E_FAIL,
        }
    }

    /// Translates `self` into a Win32 `LSTATUS` / `UINT` installer error code.
    ///
    /// # Returns
    ///
    /// Standard Win32 `ERROR_*` status code.
    #[must_use]
    pub const fn to_win32_lstatus(&self) -> u32 {
        if self.is_data_format_error() {
            return WIN32_ERROR_INVALID_DATA;
        }
        match self {
            Self::Io(_) => WIN32_ERROR_OPEN_FAILED,
            Self::InvalidArgument { .. } | Self::FfiNullPointer { .. } | Self::FfiUtf8 { .. } => {
                WIN32_ERROR_INVALID_PARAMETER
            }
            Self::FfiBufferTooSmall { .. } => WIN32_ERROR_MORE_DATA,
            Self::InvalidHandle { .. } => WIN32_ERROR_INVALID_HANDLE,
            Self::MissingTable { .. }
            | Self::FileNotFound { .. }
            | Self::StreamNotFound { .. }
            | Self::CabinetFileNotFound { .. } => WIN32_ERROR_FILE_NOT_FOUND,
            Self::Unsupported { .. }
            | Self::UnsupportedPlatform { .. }
            | Self::UnsupportedPlatformFeature { .. } => WIN32_ERROR_NOT_SUPPORTED,
            Self::TransformConflict { .. } | Self::InvalidTransform { .. } => {
                WIN32_ERROR_INSTALL_TRANSFORM_FAILURE
            }
            Self::PatchSuperseded { .. } => WIN32_ERROR_PATCH_NO_SEQUENCE,
            Self::WrongPatchBaseline { .. } => WIN32_ERROR_PATCH_TARGET_NOT_FOUND,
            Self::InvalidPatchSequence { .. } => WIN32_ERROR_PATCH_PACKAGE_REJECTED,
            Self::PatchXmlParse { .. }
            | Self::PatchCorruptCab { .. }
            | Self::PhysicalLayoutMismatch { .. }
            | Self::IntegerEncodingError { .. }
            | Self::StreamNameEncodingError { .. }
            | Self::CabinetCodec { .. } => WIN32_ERROR_INVALID_DATA,
            Self::CustomActionServerProtocol { .. }
            | Self::MsiServer { .. }
            | Self::WorkerIpcError { .. } => WIN32_ERROR_INSTALL_SERVICE_FAILURE,
            Self::MsidbOperationFailed { .. }
            | Self::VirtualTableError { .. }
            | Self::ModuleRegistrationFailed { .. }
            | Self::DatabaseExport { .. }
            | Self::DatabaseMerge { .. } => WIN32_ERROR_FUNCTION_FAILED,
            _ => WIN32_ERROR_INSTALL_FAILURE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab::folder::CompressionType;
    use crate::error::CodecDirection;
    use crate::platform::paths::TargetOs;

    /// Verifies C-ABI `to_ffi_code` classification for boundary, validation, I/O, and cabinet errors.
    #[test]
    fn test_to_ffi_code_boundary_and_cabinet() {
        assert_eq!(
            MsiError::FfiNullPointer { parameter: "out" }.to_ffi_code(),
            MSI_ERROR_NULL_POINTER
        );
        assert_eq!(
            MsiError::FfiBufferTooSmall {
                required: 16,
                provided: 4,
            }
            .to_ffi_code(),
            MSI_ERROR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            MsiError::PanicBoundary {
                message: "boom".to_string(),
            }
            .to_ffi_code(),
            MSI_ERROR_PANIC
        );
        assert_eq!(
            MsiError::Validation {
                element: "Product".to_string(),
                reason: "missing".to_string(),
            }
            .to_ffi_code(),
            MSI_ERROR_VALIDATION
        );
        assert_eq!(
            MsiError::from(std::io::Error::other("disk")).to_ffi_code(),
            MSI_ERROR_IO
        );

        let cab_variants = [
            MsiError::CabinetCodec {
                codec: CompressionType::Mszip,
                direction: CodecDirection::Compress,
                reason: "deflate".to_string(),
            },
            MsiError::InvalidCabSignature { found: [0; 4] },
            MsiError::InvalidCabVersion { major: 2, minor: 0 },
            MsiError::InvalidCabChecksum {
                expected: 1,
                actual: 2,
            },
            MsiError::InvalidCabData {
                reason: "bad".to_string(),
            },
            MsiError::InvalidMszipSignature {
                expected: *b"CK",
                actual: [0, 0],
            },
            MsiError::DecompressedSizeMismatch {
                expected: 10,
                actual: 5,
            },
            MsiError::InvalidCabinetFolderIndex { index: 2, max: 1 },
            MsiError::CabinetDeduplicationConflict {
                path: "a".to_string(),
                reason: "b".to_string(),
            },
            MsiError::CabinetFileNotFound {
                name: "f".to_string(),
            },
        ];
        for err in &cab_variants {
            assert_eq!(err.to_ffi_code(), MSI_ERROR_CABINET);
        }
    }

    /// Verifies C-ABI `to_ffi_code` classification for database, `WiX`, and argument errors.
    #[test]
    fn test_to_ffi_code_database_and_wix() {
        let db_variants = [
            MsiError::MissingTable {
                name: "File".to_string(),
            },
            MsiError::RecordLengthMismatch {
                expected: 4,
                actual: 2,
            },
            MsiError::InvalidStringPool {
                reason: "pool".to_string(),
            },
            MsiError::StringPoolIndexOutOfBounds { index: 5, max: 2 },
            MsiError::InvalidSummaryInfo {
                reason: "sum".to_string(),
            },
            MsiError::InvalidColumnType { raw: 0xFFFF },
            MsiError::MsidbOperationFailed {
                operation: "export".to_string(),
                target: "File".to_string(),
                reason: "missing".to_string(),
            },
            MsiError::VirtualTableError {
                table: "_Streams".to_string(),
                reason: "readonly".to_string(),
            },
        ];
        for err in &db_variants {
            assert_eq!(err.to_ffi_code(), MSI_ERROR_DATABASE);
        }

        let wix_variants = [
            MsiError::Preprocessor {
                line: 1,
                column: 1,
                message: "undef".to_string(),
            },
            MsiError::XmlParse {
                line: 1,
                column: 1,
                message: "eof".to_string(),
            },
            MsiError::WixCompiler {
                element: "File".to_string(),
                message: "src".to_string(),
            },
            MsiError::InvalidWixObject {
                reason: "json".to_string(),
            },
            MsiError::WixLinker {
                message: "sym".to_string(),
            },
            MsiError::IceValidation {
                ice: "ICE03".to_string(),
                message: "bad".to_string(),
            },
            MsiError::PatchXmlParse {
                reason: "xml".to_string(),
            },
            MsiError::PatchCorruptCab {
                reason: "cab".to_string(),
            },
        ];
        for err in &wix_variants {
            assert_eq!(err.to_ffi_code(), MSI_ERROR_WIX);
        }

        assert_eq!(
            MsiError::InvalidArgument {
                argument: "x".to_string(),
                reason: "empty".to_string(),
            }
            .to_ffi_code(),
            MSI_ERROR_INVALID_ARGUMENT
        );
    }

    /// Verifies `is_data_format_error` mappings for CFB and Cabinet structural format variants.
    #[test]
    fn test_data_format_error_mappings_cfb_and_cab() {
        let format_variants = [
            MsiError::InvalidCfbSignature { found: [0; 8] },
            MsiError::InvalidCfbClsid { found: [1; 16] },
            MsiError::InvalidCfbMinorVersion { found: 1 },
            MsiError::InvalidCfbMajorVersion { found: 2 },
            MsiError::InvalidCfbByteOrder { found: 0 },
            MsiError::InvalidCfbSectorShift {
                major_version: 3,
                shift: 12,
            },
            MsiError::InvalidCfbMiniSectorShift { shift: 8 },
            MsiError::InvalidCfbReserved { found: [1; 6] },
            MsiError::InvalidCfbDirectorySectors {
                major_version: 3,
                count: 1,
            },
            MsiError::InvalidCfbMiniStreamCutoff { cutoff: 1024 },
            MsiError::InvalidSector {
                sector: 99,
                reason: "oob".to_string(),
            },
            MsiError::InvalidDirectoryEntry {
                index: 0,
                reason: "type".to_string(),
            },
            MsiError::InvalidStreamName {
                name: "a/b".to_string(),
                reason: "slash".to_string(),
            },
            MsiError::StreamSizeMismatch {
                expected: 8,
                actual: 4,
            },
            MsiError::InvalidCabSignature { found: [0; 4] },
            MsiError::InvalidCabVersion { major: 1, minor: 0 },
            MsiError::InvalidCabChecksum {
                expected: 1,
                actual: 0,
            },
            MsiError::InvalidCabData {
                reason: "short".to_string(),
            },
        ];

        for err in &format_variants {
            assert!(err.is_data_format_error());
            assert_eq!(err.to_hresult(), E_INVALIDARG);
            assert_eq!(err.to_win32_lstatus(), WIN32_ERROR_INVALID_DATA);
        }
    }

    /// Verifies `is_data_format_error` mappings for database, architecture, WIM, and path format variants.
    #[test]
    fn test_data_format_error_mappings_db_arch_and_wim() {
        let format_variants = [
            MsiError::InvalidColumnType { raw: 0 },
            MsiError::InvalidStringPool {
                reason: "bad".to_string(),
            },
            MsiError::StringPoolIndexOutOfBounds { index: 9, max: 1 },
            MsiError::InvalidSummaryInfo {
                reason: "hdr".to_string(),
            },
            MsiError::RecordLengthMismatch {
                expected: 2,
                actual: 1,
            },
            MsiError::InvalidWixObject {
                reason: "ver".to_string(),
            },
            MsiError::TransactionStateMismatch {
                expected: "Idle".to_string(),
                actual: "Committed".to_string(),
            },
            MsiError::InvalidArchitecture {
                name: "mips".to_string(),
            },
            MsiError::UnsupportedArchitecture {
                raw: "ia64".to_string(),
            },
            MsiError::ArchitectureMismatch {
                expected: "x64".to_string(),
                actual: "x86".to_string(),
                context: "pkg".to_string(),
            },
            MsiError::InvalidBitness {
                element: "Component".to_string(),
                value: "maybe".to_string(),
            },
            MsiError::InvalidInstallerVersion {
                version: 100,
                architecture: "x64".to_string(),
                minimum_required: 200,
            },
            MsiError::InvalidSummaryTemplate {
                template: "bad".to_string(),
                reason: "semi".to_string(),
            },
            MsiError::InvalidStorageClsid {
                clsid: "bad".to_string(),
            },
            MsiError::WimInvalidMagic { magic: [0; 8] },
            MsiError::WimChecksumMismatch {
                expected: "aa".to_string(),
                actual: "bb".to_string(),
            },
            MsiError::WimFormat {
                context: "Header",
                reason: "trunc".to_string(),
            },
            MsiError::PathTraversal {
                entry: "../x".to_string(),
                reason: "parent".to_string(),
            },
        ];

        for err in &format_variants {
            assert!(err.is_data_format_error());
            assert_eq!(err.to_hresult(), E_INVALIDARG);
            assert_eq!(err.to_win32_lstatus(), WIN32_ERROR_INVALID_DATA);
        }
    }

    /// Verifies `to_hresult` and `to_win32_lstatus` for I/O, not-found, unsupported, COM, and patch variants.
    #[test]
    fn test_hresult_and_win32_storage_com_and_patch() {
        let io_err = MsiError::from(std::io::Error::other("io"));
        assert!(!io_err.is_data_format_error());
        assert_eq!(io_err.to_hresult(), STG_E_READFAULT);
        assert_eq!(io_err.to_win32_lstatus(), WIN32_ERROR_OPEN_FAILED);

        let corrupt_cab = MsiError::PatchCorruptCab {
            reason: "crc".to_string(),
        };
        assert_eq!(corrupt_cab.to_hresult(), STG_E_READFAULT);
        assert_eq!(corrupt_cab.to_win32_lstatus(), WIN32_ERROR_INVALID_DATA);

        for not_found in [
            MsiError::MissingTable {
                name: "T".to_string(),
            },
            MsiError::FileNotFound {
                path: "p".to_string(),
            },
            MsiError::StreamNotFound {
                name: "s".to_string(),
            },
            MsiError::CabinetFileNotFound {
                name: "c".to_string(),
            },
        ] {
            assert_eq!(not_found.to_hresult(), STG_E_FILENOTFOUND);
            assert_eq!(not_found.to_win32_lstatus(), WIN32_ERROR_FILE_NOT_FOUND);
        }

        for unsup in [
            MsiError::Unsupported {
                name: "x".to_string(),
            },
            MsiError::UnsupportedPlatform {
                platform: "dos".to_string(),
                reason: "legacy".to_string(),
            },
            MsiError::UnsupportedPlatformFeature {
                feature: "IIS".to_string(),
                target_os: TargetOs::Linux,
                reason: "win-only".to_string(),
            },
        ] {
            assert_eq!(unsup.to_hresult(), E_NOTIMPL);
            assert_eq!(unsup.to_win32_lstatus(), WIN32_ERROR_NOT_SUPPORTED);
        }

        for com_err in [
            MsiError::ComRpc {
                operation: "bind",
                reason: "pipe".to_string(),
            },
            MsiError::DispatchBridge {
                member: "OpenPackage".to_string(),
                reason: "args".to_string(),
            },
            MsiError::ActiveX {
                prog_id: "Scripting.FileSystemObject".to_string(),
                reason: "clsid".to_string(),
            },
        ] {
            assert_eq!(com_err.to_hresult(), CO_E_CLASSSTRING);
            assert_eq!(com_err.to_win32_lstatus(), WIN32_ERROR_INSTALL_FAILURE);
        }

        for mst_err in [
            MsiError::TransformConflict {
                reason: "product".to_string(),
            },
            MsiError::InvalidTransform {
                reason: "header".to_string(),
            },
        ] {
            assert_eq!(mst_err.to_hresult(), 1624);
            assert_eq!(
                mst_err.to_win32_lstatus(),
                WIN32_ERROR_INSTALL_TRANSFORM_FAILURE
            );
        }

        let sup = MsiError::PatchSuperseded {
            patch_code: "{00000000-0000-0000-0000-000000000001}".to_string(),
            reason: "newer".to_string(),
        };
        assert_eq!(sup.to_hresult(), 1648);
        assert_eq!(sup.to_win32_lstatus(), WIN32_ERROR_PATCH_NO_SEQUENCE);

        let base = MsiError::WrongPatchBaseline {
            expected: "1.0.0".to_string(),
            reason: "found 2.0.0".to_string(),
        };
        assert_eq!(base.to_hresult(), 1642);
        assert_eq!(base.to_win32_lstatus(), WIN32_ERROR_PATCH_TARGET_NOT_FOUND);

        let seq = MsiError::InvalidPatchSequence {
            sequence_id: "FamA".to_string(),
            reason: "cycle".to_string(),
        };
        assert_eq!(seq.to_hresult(), 1643);
        assert_eq!(seq.to_win32_lstatus(), WIN32_ERROR_PATCH_PACKAGE_REJECTED);
    }

    /// Verifies `to_hresult` and `to_win32_lstatus` for FFI parameter, handle, and invalid-data variants.
    #[test]
    fn test_hresult_and_win32_ffi_and_invalid_data() {
        for sample in [*b"A", [0xFF_u8]] {
            if let Err(utf8_err) = std::str::from_utf8(std::hint::black_box(&sample)) {
                for arg_err in [
                    MsiError::InvalidArgument {
                        argument: "a".to_string(),
                        reason: "b".to_string(),
                    },
                    MsiError::FfiNullPointer { parameter: "p" },
                    MsiError::FfiUtf8 {
                        parameter: "s",
                        source: utf8_err,
                    },
                ] {
                    assert_eq!(arg_err.to_hresult(), E_INVALIDARG);
                    assert_eq!(arg_err.to_win32_lstatus(), WIN32_ERROR_INVALID_PARAMETER);
                }
            }
        }

        let small_buf = MsiError::FfiBufferTooSmall {
            required: 64,
            provided: 8,
        };
        assert_eq!(small_buf.to_hresult(), E_INVALIDARG);
        assert_eq!(small_buf.to_win32_lstatus(), WIN32_ERROR_MORE_DATA);

        let bad_handle = MsiError::InvalidHandle {
            handle: 99,
            expected_kind: "record",
        };
        assert_eq!(bad_handle.to_hresult(), E_INVALIDARG);
        assert_eq!(bad_handle.to_win32_lstatus(), WIN32_ERROR_INVALID_HANDLE);

        for invalid_data in [
            MsiError::PatchXmlParse {
                reason: "xml".to_string(),
            },
            MsiError::PhysicalLayoutMismatch {
                table: "File".to_string(),
                expected_cols: 8,
                actual_cols: 7,
            },
            MsiError::IntegerEncodingError {
                column: "Attributes".to_string(),
                value: 999_999,
                reason: "overflow".to_string(),
            },
            MsiError::StreamNameEncodingError {
                name: "bad".to_string(),
                reason: "len".to_string(),
            },
            MsiError::CabinetCodec {
                codec: CompressionType::Mszip,
                direction: CodecDirection::Decompress,
                reason: "corrupt".to_string(),
            },
        ] {
            assert_eq!(invalid_data.to_hresult(), E_FAIL);
            assert_eq!(invalid_data.to_win32_lstatus(), WIN32_ERROR_INVALID_DATA);
        }
    }

    /// Verifies `to_hresult` and `to_win32_lstatus` for service, database operation, and install failure variants.
    #[test]
    fn test_hresult_and_win32_service_and_execution() {
        for svc_err in [
            MsiError::CustomActionServerProtocol {
                detail: "eof".to_string(),
            },
            MsiError::MsiServer {
                operation: "commit",
                reason: "denied".to_string(),
            },
            MsiError::WorkerIpcError {
                reason: "hmac".to_string(),
            },
        ] {
            assert_eq!(svc_err.to_hresult(), E_FAIL);
            assert_eq!(
                svc_err.to_win32_lstatus(),
                WIN32_ERROR_INSTALL_SERVICE_FAILURE
            );
        }

        for fn_err in [
            MsiError::MsidbOperationFailed {
                operation: "import".to_string(),
                target: "File.idt".to_string(),
                reason: "bad".to_string(),
            },
            MsiError::VirtualTableError {
                table: "_Storages".to_string(),
                reason: "unsupported".to_string(),
            },
            MsiError::ModuleRegistrationFailed {
                module: "x.dll".to_string(),
                action: "DllRegisterServer".to_string(),
                reason: "sym".to_string(),
            },
            MsiError::DatabaseExport {
                table: "File".to_string(),
                reason: "dir".to_string(),
            },
            MsiError::DatabaseMerge {
                table: "Component".to_string(),
                reason: "conflict".to_string(),
            },
        ] {
            assert_eq!(fn_err.to_hresult(), E_FAIL);
            assert_eq!(fn_err.to_win32_lstatus(), WIN32_ERROR_FUNCTION_FAILED);
        }

        let install_fail = MsiError::ExecutionFailed {
            action: "InstallFiles".to_string(),
            return_code: 1603,
            message: "disk full".to_string(),
        };
        assert_eq!(install_fail.to_hresult(), E_FAIL);
        assert_eq!(install_fail.to_win32_lstatus(), WIN32_ERROR_INSTALL_FAILURE);
    }
}
