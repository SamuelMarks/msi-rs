//! Python exception definitions and exhaustive [`msi::MsiError`] conversions for `_msi`.

use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

create_exception!(
    _msi,
    MsiError,
    PyException,
    "Base exception for all `msi-rs` operations."
);
create_exception!(
    _msi,
    ValidationError,
    MsiError,
    "MSI or `WiX` schema, identifier, or parameter validation failure."
);
create_exception!(
    _msi,
    DatabaseError,
    MsiError,
    "MSI relational database, SQL, string pool, or CFB structural failure."
);
create_exception!(
    _msi,
    CabinetError,
    MsiError,
    "Cabinet (`.cab`) archive compression, decompression, or extraction failure."
);
create_exception!(
    _msi,
    IoError,
    MsiError,
    "Filesystem, stream, or Compound File Binary I/O failure."
);
create_exception!(
    _msi,
    WixError,
    MsiError,
    "`WiX` preprocessor, XML parser, compiler, or linker failure."
);

/// Python exception class target for exhaustive [`msi::MsiError`] classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PyExceptionKind {
    /// Maps to [`ValidationError`].
    Validation,
    /// Maps to [`IoError`].
    Io,
    /// Maps to [`CabinetError`].
    Cabinet,
    /// Maps to [`DatabaseError`].
    Database,
    /// Maps to [`WixError`].
    Wix,
    /// Maps to base [`MsiError`].
    Base,
}

/// Exhaustively matches an [`msi::MsiError`] reference to its [`PyExceptionKind`] without any `_` wildcard arm.
macro_rules! exhaustive_py_exception_kind {
    ($err:expr) => {{
        use msi::MsiError as E;
        match $err {
            E::Validation { .. }
            | E::InvalidArgument { .. }
            | E::InvalidArchitecture { .. }
            | E::UnsupportedArchitecture { .. }
            | E::ArchitectureMismatch { .. }
            | E::InvalidBitness { .. }
            | E::InvalidInstallerVersion { .. }
            | E::InvalidSummaryTemplate { .. }
            | E::InvalidStorageClsid { .. }
            | E::PathTraversal { .. }
            | E::DataIntegrity { .. }
            | E::FfiNullPointer { .. }
            | E::FfiUtf8 { .. }
            | E::FfiBufferTooSmall { .. }
            | E::InvalidHandle { .. } => PyExceptionKind::Validation,

            E::Io(_) | E::FileNotFound { .. } => PyExceptionKind::Io,

            E::CabinetCodec { .. }
            | E::InvalidCabSignature { .. }
            | E::InvalidCabVersion { .. }
            | E::InvalidCabChecksum { .. }
            | E::InvalidCabData { .. }
            | E::InvalidMszipSignature { .. }
            | E::DecompressedSizeMismatch { .. }
            | E::InvalidCabinetFolderIndex { .. }
            | E::CabinetDeduplicationConflict { .. }
            | E::CabinetFileNotFound { .. } => PyExceptionKind::Cabinet,

            E::MissingTable { .. }
            | E::PhysicalLayoutMismatch { .. }
            | E::PhysicalLayoutError { .. }
            | E::IntegerEncodingError { .. }
            | E::StreamNameEncodingError { .. }
            | E::Sql { .. }
            | E::InvalidCfbSignature { .. }
            | E::InvalidCfbClsid { .. }
            | E::InvalidCfbMinorVersion { .. }
            | E::InvalidCfbMajorVersion { .. }
            | E::InvalidCfbByteOrder { .. }
            | E::InvalidCfbSectorShift { .. }
            | E::InvalidCfbMiniSectorShift { .. }
            | E::InvalidCfbReserved { .. }
            | E::InvalidCfbDirectorySectors { .. }
            | E::InvalidCfbMiniStreamCutoff { .. }
            | E::InvalidSector { .. }
            | E::SectorChainCycle { .. }
            | E::InvalidDirectoryEntry { .. }
            | E::StreamNotFound { .. }
            | E::DuplicateDirectoryEntry { .. }
            | E::CfbCorrupted { .. }
            | E::InvalidStreamName { .. }
            | E::StreamSizeMismatch { .. }
            | E::InvalidColumnType { .. }
            | E::InvalidStringPool { .. }
            | E::StringPoolIndexOutOfBounds { .. }
            | E::InvalidSummaryInfo { .. }
            | E::RecordLengthMismatch { .. }
            | E::DatabaseMerge { .. }
            | E::DatabaseExport { .. }
            | E::TransformConflict { .. }
            | E::InvalidTransform { .. }
            | E::MsidbOperationFailed { .. }
            | E::VirtualTableError { .. } => PyExceptionKind::Database,

            E::Preprocessor { .. }
            | E::XmlParse { .. }
            | E::WixCompiler { .. }
            | E::InvalidWixObject { .. }
            | E::WixLinker { .. }
            | E::WixExtension { .. }
            | E::ExtensionXmlParse { .. }
            | E::LinkerPayloadError { .. }
            | E::IceValidation { .. }
            | E::BurnBundleError { .. }
            | E::PatchXmlParse { .. }
            | E::PatchCorruptCab { .. } => PyExceptionKind::Wix,

            E::Unsupported { .. }
            | E::CustomActionBridgeError { .. }
            | E::ExecutionFailed { .. }
            | E::RollbackFailed { .. }
            | E::TransactionStateMismatch { .. }
            | E::DiskCostExceeded { .. }
            | E::CustomActionFailed { .. }
            | E::ScriptError { .. }
            | E::UiError { .. }
            | E::UiRender { .. }
            | E::GuiRuntime { .. }
            | E::ScriptRuntimeError { .. }
            | E::WorkerIpcError { .. }
            | E::Ipc { .. }
            | E::BootHarnessError { .. }
            | E::ConsoleInitError { .. }
            | E::UkiPackageError { .. }
            | E::BlockDeviceError { .. }
            | E::PartitionError { .. }
            | E::FileSystemFormatError { .. }
            | E::SysrootMountError { .. }
            | E::RegistryHiveError { .. }
            | E::Registry { .. }
            | E::Permissions { .. }
            | E::DriverServicingError { .. }
            | E::BootloaderError { .. }
            | E::UnattendError { .. }
            | E::UnsupportedPlatform { .. }
            | E::UnsupportedPlatformFeature { .. }
            | E::NetworkConfigError { .. }
            | E::UserProvisioningError { .. }
            | E::UserManagement { .. }
            | E::LiveMediaError { .. }
            | E::Chainer { .. }
            | E::SqlProvisioning { .. }
            | E::ServiceConfiguration { .. }
            | E::Daemon { .. }
            | E::SystemConfiguration { .. }
            | E::OdbcConfig { .. }
            | E::FontRegistration { .. }
            | E::ComRpc { .. }
            | E::MsiServer { .. }
            | E::Assembly { .. }
            | E::SxS { .. }
            | E::DispatchBridge { .. }
            | E::ActiveX { .. }
            | E::DeltaDecode { .. }
            | E::ActionExecution { .. }
            | E::Locator { .. }
            | E::SourceList { .. }
            | E::Advertisement { .. }
            | E::PatchApplication { .. }
            | E::PatchSuperseded { .. }
            | E::WrongPatchBaseline { .. }
            | E::InvalidPatchSequence { .. }
            | E::LoggingCallback { .. }
            | E::ComRegistration { .. }
            | E::IisConfiguration { .. }
            | E::FirewallConfig { .. }
            | E::SignatureVerification { .. }
            | E::WimInvalidMagic { .. }
            | E::WimChecksumMismatch { .. }
            | E::WimDecompressionError { .. }
            | E::WimXmlParseError { .. }
            | E::WimFormat { .. }
            | E::LaunchConditionFailed { .. }
            | E::CustomActionServerProtocol { .. }
            | E::ModuleRegistrationFailed { .. }
            | E::CliUsage { .. }
            | E::PanicBoundary { .. } => PyExceptionKind::Base,
        }
    }};
}

/// Exhaustively classifies every [`msi::MsiError`] variant into a [`PyExceptionKind`].
///
/// Deliberately omits any `_ =>` wildcard arm so adding a new variant to [`msi::MsiError`]
/// forces an explicit compile-time Python exception classification decision.
///
/// # Arguments
///
/// * `err` - Workspace error to classify.
///
/// # Returns
///
/// Target [`PyExceptionKind`] for Python exception construction.
const fn classify_error(err: &msi::MsiError) -> PyExceptionKind {
    exhaustive_py_exception_kind!(err)
}

/// Converts an internal [`msi::MsiError`] reference into a typed [`PyErr`].
///
/// # Arguments
///
/// * `err` - Internal workspace error reference.
///
/// # Returns
///
/// Python exception instance carrying `err.to_string()`.
#[must_use]
pub fn to_py_err(err: &msi::MsiError) -> PyErr {
    let message = err.to_string();
    match classify_error(err) {
        PyExceptionKind::Validation => ValidationError::new_err(message),
        PyExceptionKind::Io => IoError::new_err(message),
        PyExceptionKind::Cabinet => CabinetError::new_err(message),
        PyExceptionKind::Database => DatabaseError::new_err(message),
        PyExceptionKind::Wix => WixError::new_err(message),
        PyExceptionKind::Base => MsiError::new_err(message),
    }
}

/// Registers all `_msi` exception classes onto the target Python module.
///
/// # Arguments
///
/// * `m` - Bound Python module receiving the exception type attributes.
///
/// # Errors
///
/// Returns [`PyErr`] if setting any module attribute fails.
///
/// # Returns
///
/// `Ok(())` when all six exception types are registered.
pub fn register_exceptions(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("MsiError", py.get_type::<MsiError>())?;
    m.add("ValidationError", py.get_type::<ValidationError>())?;
    m.add("DatabaseError", py.get_type::<DatabaseError>())?;
    m.add("CabinetError", py.get_type::<CabinetError>())?;
    m.add("IoError", py.get_type::<IoError>())?;
    m.add("WixError", py.get_type::<WixError>())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyo3::types::PyDict;

    /// Verifies `register_exceptions` on a valid or failing module creation result.
    ///
    /// # Arguments
    ///
    /// * `res` - Result from `PyModule::new` or `PyModule::import`.
    ///
    /// # Returns
    ///
    /// `true` if `res` was `Ok` and all exception classes were registered, `false` otherwise.
    fn check_register_exceptions(res: PyResult<Bound<'_, PyModule>>) -> bool {
        res.is_ok_and(|m| {
            assert!(register_exceptions(&m).is_ok());
            assert!(matches!(m.hasattr("MsiError"), Ok(true)));
            assert!(matches!(m.hasattr("ValidationError"), Ok(true)));
            assert!(matches!(m.hasattr("DatabaseError"), Ok(true)));
            assert!(matches!(m.hasattr("CabinetError"), Ok(true)));
            assert!(matches!(m.hasattr("IoError"), Ok(true)));
            assert!(matches!(m.hasattr("WixError"), Ok(true)));
            true
        })
    }

    /// Tests conversion from [`msi::MsiError`] variants to Python exceptions and exception registration.
    #[test]
    fn test_to_py_err() {
        Python::initialize();
        Python::attach(|py| {
            let val_err = msi::MsiError::PathTraversal {
                entry: "../evil".to_string(),
                reason: "traversal".to_string(),
            };
            assert!(to_py_err(&val_err).is_instance_of::<ValidationError>(py));

            let io_err =
                msi::MsiError::from(std::io::Error::new(std::io::ErrorKind::NotFound, "missing"));
            assert!(to_py_err(&io_err).is_instance_of::<IoError>(py));

            let cab_sig = msi::MsiError::InvalidCabSignature {
                found: [1, 2, 3, 4],
            };
            assert!(to_py_err(&cab_sig).is_instance_of::<CabinetError>(py));

            let db_err = msi::MsiError::MissingTable {
                name: "Directory".to_string(),
            };
            assert!(to_py_err(&db_err).is_instance_of::<DatabaseError>(py));

            let wix_err = msi::MsiError::WixCompiler {
                element: "Product".to_string(),
                message: "compiler failed".to_string(),
            };
            assert!(to_py_err(&wix_err).is_instance_of::<WixError>(py));

            let other_err = msi::MsiError::CustomActionFailed {
                action: "Act".to_string(),
                reason: "fail".to_string(),
            };
            assert!(to_py_err(&other_err).is_instance_of::<MsiError>(py));

            assert!(check_register_exceptions(PyModule::new(py, "test_mod")));
            assert!(!check_register_exceptions(PyModule::import(
                py,
                "nonexistent_module_xyz"
            )));

            let locals = PyDict::new(py);
            assert!(py
                .run(
                    c"
import types
class FailingMod(types.ModuleType):
    def __init__(self, fail_attr):
        super().__init__('failing_mod')
        object.__setattr__(self, '_fail_attr', fail_attr)
    def __setattr__(self, name, value):
        if name == object.__getattribute__(self, '_fail_attr'):
            raise RuntimeError(f'reject {name}')
        super().__setattr__(name, value)
",
                    None,
                    Some(&locals),
                )
                .is_ok());
            assert!(py
                .eval(c"FailingMod", None, Some(&locals))
                .is_ok_and(|cls| {
                    for attr in [
                        "MsiError",
                        "ValidationError",
                        "DatabaseError",
                        "CabinetError",
                        "IoError",
                        "WixError",
                    ] {
                        let inst = cls
                            .call1((attr,))
                            .and_then(|o| o.cast_into::<PyModule>().map_err(PyErr::from));
                        assert!(inst.is_ok_and(|m| register_exceptions(&m).is_err()));
                    }
                    true
                }));
        });
    }
}
