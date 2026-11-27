//! Unified workspace error model (`MsiError`) and typed result alias (`Result<T>`).
//!
//! All five workspace crates (`msi`, `msi-cli`, `msi-gui`, `msi-ffi`, and `msi-python`) use
//! [`MsiError`] as the single canonical error representation, deriving [`Display`],
//! [`std::error::Error`], and [`From`] via `derive_more` with strongly typed structured fields.

pub mod io_context;
pub mod win32_codes;

#[cfg(test)]
mod tests;

pub use io_context::IoContext;

use crate::cab::folder::CompressionType;
use crate::platform::paths::TargetOs;
use derive_more::{Display, Error, From};

/// Direction of a Cabinet archive compression or decompression operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum CodecDirection {
    /// Compressing raw payload bytes into Cabinet `CFDATA` blocks.
    #[display("compression")]
    Compress,
    /// Decompressing Cabinet `CFDATA` blocks into raw payload bytes.
    #[display("decompression")]
    Decompress,
}

/// Processing stage of `TrueType` / `OpenType` font parsing or host font registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum FontStage {
    /// Validating the font header length and `sfnt` magic signature.
    #[display("header parse")]
    HeaderParse,
    /// Scanning the `sfnt` table directory for required records.
    #[display("table directory")]
    TableDirectory,
    /// Extracting localized font title metadata from the `name` table.
    #[display("name table")]
    NameTable,
    /// Staging or registering the font file on the target host.
    #[display("install")]
    Install,
    /// Removing or unregistering the font file from the target host.
    #[display("uninstall")]
    Uninstall,
    /// Refreshing the platform font cache or broadcasting font table updates.
    #[display("cache update")]
    CacheUpdate,
}

/// Domain context for binary stream, record, or executable data integrity checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum IntegrityContext {
    /// Serializing in-memory MSI table rows into binary column streams.
    #[display("record serialization")]
    RecordSerialization,
    /// Deserializing binary column streams into in-memory MSI table rows.
    #[display("record deserialization")]
    RecordDeserialization,
    /// Parsing Portable Executable (`PE`), `ELF`, or `Mach-O` binary headers.
    #[display("PE image")]
    PeImage,
    /// Verifying Authenticode / PKCS#7 / X.509 cryptographic signatures.
    #[display("digital signature")]
    Signature,
    /// Validating embedded application or assembly XML manifests.
    #[display("manifest")]
    Manifest,
}

/// Single unified error enum across the entire `msi-rs` workspace.
#[derive(Debug, Display, Error, PartialEq, Eq, From)]
pub enum MsiError {
    /// An operating-system or stream I/O error occurred.
    #[display("I/O error: {_0}")]
    #[from(forward)]
    Io(IoContext),

    /// A caller-supplied parameter failed validation.
    #[display("Invalid argument '{argument}': {reason}")]
    InvalidArgument {
        /// Name of the rejected parameter or option.
        argument: String,
        /// Specific validation failure reason.
        reason: String,
    },

    /// A required MSI relational table is absent from the database.
    #[display("Missing required table: {name}")]
    MissingTable {
        /// Name of the missing MSI table.
        name: String,
    },

    /// A required source, payload, or package file was not found.
    #[display("File not found: {path}")]
    FileNotFound {
        /// Filesystem or archive path that could not be located.
        path: String,
    },

    /// A semantic MSI or `WiX` model validation rule was violated.
    #[display("Validation error on {element}: {reason}")]
    Validation {
        /// Target table, element, or identifier that failed validation.
        element: String,
        /// Detailed explanation of the violated invariant.
        reason: String,
    },

    /// Binary record, image, manifest, or cryptographic integrity verification failed.
    #[display("Data integrity error in {context}: {reason}")]
    DataIntegrity {
        /// Subsystem where integrity verification failed.
        context: IntegrityContext,
        /// Detailed explanation of the integrity violation.
        reason: String,
    },

    /// Physical layout column count mismatch during table serialization or deserialization.
    #[display(
        "Physical layout mismatch for table '{table}': expected {expected_cols} columns, actual {actual_cols}"
    )]
    PhysicalLayoutMismatch {
        /// Name of the MSI table.
        table: String,
        /// Expected column count from table schema.
        expected_cols: usize,
        /// Actual column count encountered in record or stream.
        actual_cols: usize,
    },

    /// Table columns could not be ordered into a valid physical layout.
    #[display("Physical layout error: {reason}")]
    PhysicalLayoutError {
        /// Reason physical column ordering failed.
        reason: String,
    },

    /// Biased integer encoding or decoding overflowed column width bounds.
    #[display("Integer encoding error for column '{column}' with value {value}: {reason}")]
    IntegerEncodingError {
        /// Name of the MSI column.
        column: String,
        /// Numeric value that could not be encoded.
        value: i64,
        /// Bounds violation detail.
        reason: String,
    },

    /// CFB base-64 MSI stream name encoding or decoding failed.
    #[display("Stream name encoding error for '{name}': {reason}")]
    StreamNameEncodingError {
        /// Raw stream or table name.
        name: String,
        /// Reason encoding or decoding failed.
        reason: String,
    },

    /// Cabinet codec compression or decompression failed.
    #[display("Cabinet {codec} {direction} failed: {reason}")]
    CabinetCodec {
        /// Cabinet compression algorithm (`NONE`, `MSZIP`, `Quantum`, `LZX`).
        codec: CompressionType,
        /// Whether the failure occurred during compression or decompression.
        direction: CodecDirection,
        /// Detailed codec diagnostic message.
        reason: String,
    },

    /// An unsupported format feature or specification option was requested.
    #[display("Unsupported feature: {name}")]
    Unsupported {
        /// Name of the unsupported feature or option.
        name: String,
    },

    /// MSI SQL lexer, parser, or query planner/executor failure.
    #[display("SQL query error: {message}")]
    Sql {
        /// Diagnostic SQL syntax or execution error message.
        message: String,
    },

    /// CFB header magic signature did not match `D0 CF 11 E0 A1 B1 1A E1`.
    #[display("Invalid CFB header signature: {found:02X?}")]
    InvalidCfbSignature {
        /// Eight-byte header signature encountered.
        found: [u8; 8],
    },

    /// CFB header CLSID was non-zero.
    #[display("Invalid CFB header CLSID: {found:02X?}")]
    InvalidCfbClsid {
        /// Sixteen-byte header CLSID encountered.
        found: [u8; 16],
    },

    /// CFB minor version differed from `0x003E`.
    #[display("Invalid CFB minor version: 0x{found:04X}")]
    InvalidCfbMinorVersion {
        /// Raw 16-bit minor version encountered.
        found: u16,
    },

    /// CFB major version was neither `3` (`0x0003`) nor `4` (`0x0004`).
    #[display("Invalid CFB major version: 0x{found:04X}")]
    InvalidCfbMajorVersion {
        /// Raw 16-bit major version encountered.
        found: u16,
    },

    /// CFB byte-order marker differed from little-endian `0xFFFE`.
    #[display("Invalid CFB byte order marker: 0x{found:04X}")]
    InvalidCfbByteOrder {
        /// Raw 16-bit byte-order marker encountered.
        found: u16,
    },

    /// CFB sector shift did not match major version (`9` for v3, `12` for v4).
    #[display("Invalid CFB sector shift {shift} for major version {major_version}")]
    InvalidCfbSectorShift {
        /// CFB major version (`3` or `4`).
        major_version: u16,
        /// Sector shift power-of-two exponent encountered.
        shift: u16,
    },

    /// CFB mini-sector shift differed from `6` (`64`-byte mini-sectors).
    #[display("Invalid CFB mini sector shift: 0x{shift:04X}")]
    InvalidCfbMiniSectorShift {
        /// Mini-sector shift encountered.
        shift: u16,
    },

    /// CFB 6-byte reserved header region contained non-zero bytes.
    #[display("Invalid CFB header reserved bytes: {found:02X?}")]
    InvalidCfbReserved {
        /// Six reserved bytes encountered.
        found: [u8; 6],
    },

    /// CFB v3 header specified a non-zero directory sector count.
    #[display("Invalid CFB directory sector count {count} for major version {major_version}")]
    InvalidCfbDirectorySectors {
        /// CFB major version.
        major_version: u16,
        /// Directory sector count recorded in header.
        count: u32,
    },

    /// CFB mini-stream cutoff size differed from `4096` bytes.
    #[display("Invalid CFB mini stream cutoff size: {cutoff}")]
    InvalidCfbMiniStreamCutoff {
        /// Mini-stream cutoff size encountered.
        cutoff: u32,
    },

    /// A CFB FAT, `MiniFAT`, or DIFAT sector index was out of range or reserved.
    #[display("Invalid sector index 0x{sector:08X}: {reason}")]
    InvalidSector {
        /// Offending 32-bit sector index.
        sector: u32,
        /// Explanation of why the sector index is invalid.
        reason: String,
    },

    /// A cycle was detected while following a CFB FAT or `MiniFAT` chain.
    #[display("Cycle detected in CFB sector chain starting at sector 0x{sector:08X}")]
    SectorChainCycle {
        /// Starting sector index of the cyclic chain.
        sector: u32,
    },

    /// A 128-byte CFB directory entry failed structural validation.
    #[display("Invalid directory entry at index {index}: {reason}")]
    InvalidDirectoryEntry {
        /// Zero-based directory stream entry ID.
        index: u32,
        /// Structural defect description.
        reason: String,
    },

    /// A named stream was not found inside the CFB container.
    #[display("Stream '{name}' was not found in container")]
    StreamNotFound {
        /// Decoded or raw stream name requested.
        name: String,
    },

    /// Two sibling entries in the same CFB storage shared a case-insensitive name.
    #[display("Duplicate directory entry name '{name}'")]
    DuplicateDirectoryEntry {
        /// Duplicated entry name.
        name: String,
    },

    /// Byte-level structural corruption was encountered in a CFB container.
    #[display("CFB corruption at byte offset {offset}: {reason}")]
    CfbCorrupted {
        /// Container byte offset where corruption was detected.
        offset: u64,
        /// Diagnostic description of the corruption.
        reason: String,
    },

    /// A CFB directory entry name violated length or character rules.
    #[display("Invalid stream name '{name}': {reason}")]
    InvalidStreamName {
        /// Offending stream or storage name.
        name: String,
        /// Specific naming rule violated.
        reason: String,
    },

    /// Stream byte count read differed from the directory entry's declared length.
    #[display("Stream size mismatch: expected {expected} bytes, got {actual} bytes")]
    StreamSizeMismatch {
        /// Declared stream byte length.
        expected: u64,
        /// Actual byte length read.
        actual: u64,
    },

    /// Cabinet header signature differed from `MSCF` (`4D 53 43 46`).
    #[display("Invalid Cabinet signature: {found:02X?}")]
    InvalidCabSignature {
        /// Four-byte header signature encountered.
        found: [u8; 4],
    },

    /// Cabinet format version differed from `1.3`.
    #[display("Unsupported Cabinet version {major}.{minor}")]
    InvalidCabVersion {
        /// Cabinet major version byte.
        major: u8,
        /// Cabinet minor version byte.
        minor: u8,
    },

    /// Cabinet `CFDATA` XOR checksum verification failed.
    #[display("Cabinet checksum mismatch: expected 0x{expected:08X}, actual 0x{actual:08X}")]
    InvalidCabChecksum {
        /// Checksum stored in `CFDATA` header.
        expected: u32,
        /// Checksum computed over block bytes.
        actual: u32,
    },

    /// Malformed or truncated `CFHEADER`, `CFFOLDER`, `CFFILE`, or `CFDATA` structure.
    #[display("Invalid Cabinet data: {reason}")]
    InvalidCabData {
        /// Diagnostic description of the malformed Cabinet structure.
        reason: String,
    },

    /// MSZIP `CFDATA` block lacked the required `CK` (`0x43, 0x4B`) signature.
    #[display("Invalid MSZIP signature: expected {expected:02X?}, actual {actual:02X?}")]
    InvalidMszipSignature {
        /// Expected two-byte MSZIP signature (`*b"CK"`).
        expected: [u8; 2],
        /// Actual two-byte header encountered.
        actual: [u8; 2],
    },

    /// Uncompressed byte count produced by a Cabinet codec differed from `cbUncomp`.
    #[display("Decompressed size mismatch: expected {expected}, actual {actual}")]
    DecompressedSizeMismatch {
        /// Expected uncompressed byte count.
        expected: usize,
        /// Actual uncompressed byte count produced.
        actual: usize,
    },

    /// A `CFFILE` entry referenced a `CFFOLDER` index outside the folder table.
    #[display("Invalid cabinet folder index: {index} (max {max})")]
    InvalidCabinetFolderIndex {
        /// Folder index referenced by `CFFILE`.
        index: u16,
        /// Highest valid zero-based folder index.
        max: u16,
    },

    /// Duplicate archive entry path with conflicting payload content during Cabinet packing.
    #[display("Cabinet deduplication conflict for '{path}': {reason}")]
    CabinetDeduplicationConflict {
        /// Conflicting archive entry path.
        path: String,
        /// Conflict explanation.
        reason: String,
    },

    /// A requested file entry was absent from the Cabinet directory.
    #[display("File '{name}' was not found in Cabinet archive")]
    CabinetFileNotFound {
        /// Requested Cabinet file entry name.
        name: String,
    },

    /// Raw 16-bit `_Columns.Type` bitmask did not map to a valid MSI column type.
    #[display("Invalid MSI column type bitmask: 0x{raw:04X}")]
    InvalidColumnType {
        /// Raw 16-bit column type descriptor.
        raw: u16,
    },

    /// `_StringPool` or `_StringData` binary streams were truncated or inconsistent.
    #[display("Invalid MSI string pool: {reason}")]
    InvalidStringPool {
        /// String pool corruption detail.
        reason: String,
    },

    /// A table cell referenced a non-existent 1-based string pool ID.
    #[display("String pool index {index} out of bounds (max {max})")]
    StringPoolIndexOutOfBounds {
        /// Referenced string pool ID.
        index: u32,
        /// Highest allocated string pool ID.
        max: u32,
    },

    /// OLE `\x05SummaryInformation` stream failed property-set parsing.
    #[display("Invalid Summary Information stream: {reason}")]
    InvalidSummaryInfo {
        /// Property-set corruption or truncation detail.
        reason: String,
    },

    /// Serialized row width or field count differed from the table's column catalog.
    #[display("Record length mismatch: expected {expected}, actual {actual}")]
    RecordLengthMismatch {
        /// Expected byte width or column count.
        expected: usize,
        /// Actual byte width or column count.
        actual: usize,
    },

    /// `WiX` preprocessor (`<?define?>`, `<?if?>`, `$(var.*)`) evaluation failed.
    #[display("WiX preprocessor error at {line}:{column}: {message}")]
    Preprocessor {
        /// 1-based source line number.
        line: usize,
        /// 1-based source column number.
        column: usize,
        /// Preprocessor diagnostic message.
        message: String,
    },

    /// `WiX` XML document failed lexical or structural XML parsing.
    #[display("WiX XML parse error at {line}:{column}: {message}")]
    XmlParse {
        /// 1-based XML line number.
        line: usize,
        /// 1-based XML column number.
        column: usize,
        /// XML parser diagnostic message.
        message: String,
    },

    /// `WiX` compiler (`candle`) failed translating XML elements to intermediate sections.
    #[display("WiX compiler error in element '{element}': {message}")]
    WixCompiler {
        /// Enclosing or offending XML element tag.
        element: String,
        /// Compiler diagnostic message.
        message: String,
    },

    /// Intermediate `.wixobj` or `.wixlib` JSON/archive failed schema deserialization.
    #[display("Invalid WiX intermediate object file: {reason}")]
    InvalidWixObject {
        /// Deserialization or structural failure reason.
        reason: String,
    },

    /// `WiX` linker (`light`) failed resolving symbols or binding media.
    #[display("WiX linker error: {message}")]
    WixLinker {
        /// Linker diagnostic message.
        message: String,
    },

    /// `WiX` extension (`Util`, `UI`, `NetFx`, `Bal`, `Firewall`, `IIs`, `Sql`) evaluation failed.
    #[display("WiX extension error in '{extension}': {message}")]
    WixExtension {
        /// Extension namespace or identifier.
        extension: String,
        /// Extension diagnostic message.
        message: String,
    },

    /// `WiX` extension custom XML element failed attribute parsing.
    #[display("WiX extension XML parse error in '{extension}': {reason}")]
    ExtensionXmlParse {
        /// Extension namespace or identifier.
        extension: String,
        /// Attribute or schema parse failure detail.
        reason: String,
    },

    /// Linker failed harvesting, hashing, or packing a file payload.
    #[display("Linker payload error for '{payload_id}': {reason}")]
    LinkerPayloadError {
        /// File or payload identifier.
        payload_id: String,
        /// Payload failure reason.
        reason: String,
    },

    /// Custom action table definition could not be bridged to an execution handler.
    #[display("Custom action bridge error for '{action}': {reason}")]
    CustomActionBridgeError {
        /// Custom action identifier.
        action: String,
        /// Bridge configuration failure detail.
        reason: String,
    },

    /// Internal Consistency Evaluator (`ICE`) rule reported an error-severity violation.
    #[display("ICE validation failure [{ice}]: {message}")]
    IceValidation {
        /// ICE rule code (e.g., `"ICE03"`, `"ICE80"`).
        ice: String,
        /// Violation diagnostic message.
        message: String,
    },

    /// Standard or custom installation action returned a failure exit code.
    #[display("Action '{action}' failed with return code {return_code}: {message}")]
    ExecutionFailed {
        /// Action or script step identifier.
        action: String,
        /// MSI/Win32 return status (e.g., `1603`).
        return_code: u32,
        /// Diagnostic failure description.
        message: String,
    },

    /// Reverse-chronological rollback script unwinding encountered an error.
    #[display("Rollback failed during action '{action}': {reason}")]
    RollbackFailed {
        /// Rollback opcode or action name.
        action: String,
        /// Rollback failure detail.
        reason: String,
    },

    /// An operation was invoked in an incompatible installation transaction phase.
    #[display("Transaction state mismatch: expected '{expected}', found '{actual}'")]
    TransactionStateMismatch {
        /// Required transaction phase(s).
        expected: String,
        /// Current transaction phase.
        actual: String,
    },

    /// Target volume lacked sufficient free bytes for component costing.
    #[display(
        "Insufficient disk space on volume '{volume}': required {required_bytes} bytes, available {available_bytes} bytes"
    )]
    DiskCostExceeded {
        /// Mount point or drive root.
        volume: String,
        /// Required byte count.
        required_bytes: u64,
        /// Available byte count on target volume.
        available_bytes: u64,
    },

    /// Custom action DLL, executable, or script invocation failed.
    #[display("Custom action '{action}' failed: {reason}")]
    CustomActionFailed {
        /// Custom action name.
        action: String,
        /// Failure detail.
        reason: String,
    },

    /// Binary `.ibs`/`.rbs` installation script serialization or execution failed.
    #[display("Script processing error on opcode '{opcode}': {reason}")]
    ScriptError {
        /// Opcode name or numeric tag.
        opcode: String,
        /// Failure detail.
        reason: String,
    },

    /// MSI `Dialog` / `Control` / `ControlEvent` evaluation failed.
    #[display("UI error in dialog '{dialog}' control '{control}': {reason}")]
    UiError {
        /// Dialog identifier.
        dialog: String,
        /// Control identifier.
        control: String,
        /// Failure detail.
        reason: String,
    },

    /// Native or software UI control rendering failed.
    #[display("UI render error in {component}: {reason}")]
    UiRender {
        /// UI subsystem or control class name.
        component: &'static str,
        /// Rendering failure detail.
        reason: String,
    },

    /// Desktop GUI runtime initialization or windowing failed.
    #[display("GUI runtime error: {reason}")]
    GuiRuntime {
        /// Diagnostic runtime failure reason.
        reason: String,
    },

    /// Embedded `JScript` or `VBScript` lexer, parser, or interpreter failed.
    #[display("Script runtime error at line {line}, col {col}: {message}")]
    ScriptRuntimeError {
        /// 1-based script line number.
        line: usize,
        /// 1-based script column number.
        col: usize,
        /// Interpreter diagnostic message.
        message: String,
    },

    /// Privileged worker IPC framing, HMAC authentication, or transport failed.
    #[display("Worker IPC error: {reason}")]
    WorkerIpcError {
        /// Transport or protocol diagnostic message.
        reason: String,
    },

    /// Out-of-process custom action IPC channel failed.
    #[display("IPC error on {channel}: {reason}")]
    Ipc {
        /// Logical IPC channel or pipe identifier.
        channel: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// Bare-metal boot harness or VM test recipe execution failed.
    #[display("Boot harness error for recipe '{recipe}': {reason}")]
    BootHarnessError {
        /// Boot harness recipe identifier.
        recipe: String,
        /// Failure detail.
        reason: String,
    },

    /// Framebuffer or serial console initialization failed.
    #[display("Console initialization error on device '{device}': {reason}")]
    ConsoleInitError {
        /// Console device path or identifier.
        device: String,
        /// Failure detail.
        reason: String,
    },

    /// Unified Kernel Image (`UKI`) PE/EFI stub assembly failed.
    #[display("UKI packaging error: {reason}")]
    UkiPackageError {
        /// Failure detail.
        reason: String,
    },

    /// Block device discovery, sizing, or I/O failed.
    #[display("Block device error on '{path}': {reason}")]
    BlockDeviceError {
        /// Block device node path.
        path: String,
        /// Failure detail.
        reason: String,
    },

    /// GPT/MBR partition table layout or commit failed.
    #[display("Partition error: {reason}")]
    PartitionError {
        /// Failure detail.
        reason: String,
    },

    /// Volume filesystem formatting (`FAT32`, `NTFS`, `ext4`) failed.
    #[display("Filesystem formatting error for '{fs_type}': {reason}")]
    FileSystemFormatError {
        /// Target filesystem type name.
        fs_type: String,
        /// Failure detail.
        reason: String,
    },

    /// Offline target sysroot mount or path confinement failed.
    #[display("Sysroot mount error at '{path}': {reason}")]
    SysrootMountError {
        /// Target sysroot directory path.
        path: String,
        /// Failure detail.
        reason: String,
    },

    /// Offline Windows `regf` binary registry hive parsing or serialization failed.
    #[display("Registry hive error on '{hive}': {reason}")]
    RegistryHiveError {
        /// Hive name or file path.
        hive: String,
        /// Structural or serialization failure detail.
        reason: String,
    },

    /// Registry store read, write, or key traversal failed.
    #[display("Registry error at '{key}': {reason}")]
    Registry {
        /// Registry key path.
        key: String,
        /// Failure detail.
        reason: String,
    },

    /// File ACL, SID, or POSIX mode translation/application failed.
    #[display("Permissions error on '{target}': {reason}")]
    Permissions {
        /// File, directory, or registry object path.
        target: String,
        /// Permission or security descriptor failure detail.
        reason: String,
    },

    /// Windows `DriverStore` INF validation or staging failed.
    #[display("Driver servicing error for INF '{inf}': {reason}")]
    DriverServicingError {
        /// Driver `.inf` filename or path.
        inf: String,
        /// Servicing failure detail.
        reason: String,
    },

    /// UEFI/BCD/GRUB bootloader installation or entry configuration failed.
    #[display("Bootloader error for target '{target}': {reason}")]
    BootloaderError {
        /// Bootloader target path or firmware identifier.
        target: String,
        /// Failure detail.
        reason: String,
    },

    /// Unattended OS installation answer file (`unattend.xml` / cloud-init) failed.
    #[display("Unattend configuration error: {reason}")]
    UnattendError {
        /// Failure detail.
        reason: String,
    },

    /// Host operating system or CPU architecture cannot execute the requested operation.
    #[display("Unsupported platform '{platform}': {reason}")]
    UnsupportedPlatform {
        /// Platform or architecture identifier.
        platform: String,
        /// Technical explanation of why the platform is unsupported.
        reason: String,
    },

    /// An MSI feature has no valid mapping on the target operating system.
    #[display("Feature '{feature}' is unsupported on target OS {target_os:?}: {reason}")]
    UnsupportedPlatformFeature {
        /// MSI feature or standard action name.
        feature: String,
        /// Target operating system enum.
        target_os: TargetOs,
        /// Technical reason why the feature is inapplicable.
        reason: String,
    },

    /// Network interface or DNS/static-IP provisioning failed.
    #[display("Network configuration error: {reason}")]
    NetworkConfigError {
        /// Failure detail.
        reason: String,
    },

    /// User account or group provisioning failed during bare-metal setup.
    #[display("User provisioning error: {reason}")]
    UserProvisioningError {
        /// Failure detail.
        reason: String,
    },

    /// Local user or group management (`WixUtilExtension`) failed.
    #[display("User management error for '{account}': {reason}")]
    UserManagement {
        /// Target username or group name.
        account: String,
        /// Failure detail.
        reason: String,
    },

    /// Bootable ISO / live installation media assembly failed.
    #[display("Live media error: {reason}")]
    LiveMediaError {
        /// Failure detail.
        reason: String,
    },

    /// `WiX` Burn bootstrapper bundle compilation or execution failed.
    #[display("Burn bundle error: {reason}")]
    BurnBundleError {
        /// Failure detail.
        reason: String,
    },

    /// Multi-package `MsiEmbeddedChainer` transaction coordination failed.
    #[display("Chainer error in {stage}: {reason}")]
    Chainer {
        /// Chainer execution stage.
        stage: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// `WixSqlExtension` database or SQL script provisioning failed.
    #[display("SQL provisioning error ({engine}): {reason}")]
    SqlProvisioning {
        /// Target database engine or driver identifier.
        engine: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// System service installation, start/stop control, or deletion failed.
    #[display("Service configuration error for '{service}': {reason}")]
    ServiceConfiguration {
        /// Service name.
        service: String,
        /// Failure detail.
        reason: String,
    },

    /// Platform supervisor daemon (`systemd`, `launchd`, `SMF`, `rc.d`) operation failed.
    #[display("{daemon} daemon error: {reason}")]
    Daemon {
        /// Supervisor subsystem name.
        daemon: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// Host environment, profile, or `.ini` configuration mapping failed.
    #[display("System configuration error in {component}: {reason}")]
    SystemConfiguration {
        /// Configuration subsystem (`env`, `ini`, `profile`, `ldconfig`).
        component: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// ODBC driver or DSN registration failed.
    #[display("ODBC configuration error for '{driver}': {reason}")]
    OdbcConfig {
        /// Driver or DSN name.
        driver: String,
        /// Failure detail.
        reason: String,
    },

    /// Font header parsing or host font registration failed.
    #[display("Font registration error during {stage}: {reason}")]
    FontRegistration {
        /// Font processing stage where failure occurred.
        stage: FontStage,
        /// Failure detail.
        reason: String,
    },

    /// COM/RPC client-server communication with the installer service failed.
    #[display("COM/RPC error in {operation}: {reason}")]
    ComRpc {
        /// RPC method or transport operation.
        operation: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// Privileged MSI server execution failed.
    #[display("MSI server error in {operation}: {reason}")]
    MsiServer {
        /// Server operation name.
        operation: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// `.NET` GAC or `MsiAssembly` manifest processing failed.
    #[display("Assembly error for '{assembly}': {reason}")]
    Assembly {
        /// Assembly display name or manifest path.
        assembly: String,
        /// Failure detail.
        reason: String,
    },

    /// Windows Side-by-Side (`WinSxS`) assembly staging or manifest fusion failed.
    #[display("WinSxS error for '{assembly}': {reason}")]
    SxS {
        /// Side-by-side assembly identity.
        assembly: String,
        /// Failure detail.
        reason: String,
    },

    /// `IDispatch` COM automation method resolution or invocation failed.
    #[display("IDispatch bridge error on '{member}': {reason}")]
    DispatchBridge {
        /// Automation member name or DISPID description.
        member: String,
        /// Failure detail.
        reason: String,
    },

    /// `ActiveX` / COM `CreateObject` instantiation failed.
    #[display("ActiveX error for '{prog_id}': {reason}")]
    ActiveX {
        /// Requested COM `ProgID` or `CLSID`.
        prog_id: String,
        /// Failure detail.
        reason: String,
    },

    /// Binary `MSDelta` / `PA19` / `PA30` patch stream decoding failed.
    #[display("Delta decode error at byte {offset}: {reason}")]
    DeltaDecode {
        /// Byte offset in the delta stream where decoding failed.
        offset: usize,
        /// Failure detail.
        reason: String,
    },

    /// Direct action execution across the session dispatcher failed.
    #[display("Action '{action}' execution error: {reason}")]
    ActionExecution {
        /// Action name.
        action: String,
        /// Failure detail.
        reason: String,
    },

    /// `AppSearch` (`RegLocator`, `IniLocator`, `DrLocator`, `CompLocator`) failed.
    #[display("Component locator '{locator}' error: {reason}")]
    Locator {
        /// Locator signature or identifier.
        locator: String,
        /// Failure detail.
        reason: String,
    },

    /// Merge module (`.msm`) or `MsiDatabaseMerge` table merge failed with conflicts.
    #[display("Database merge error on table '{table}': {reason}")]
    DatabaseMerge {
        /// Table where merge conflict or schema mismatch occurred.
        table: String,
        /// Failure detail.
        reason: String,
    },

    /// IDT text archive export (`MsiDatabaseExport`) failed.
    #[display("Database export error on table '{table}': {reason}")]
    DatabaseExport {
        /// Table name being exported.
        table: String,
        /// Failure detail.
        reason: String,
    },

    /// `SourceList` media or network URL management failed.
    #[display("Source list error for '{media}': {reason}")]
    SourceList {
        /// Source path, URL, or disk identifier.
        media: String,
        /// Failure detail.
        reason: String,
    },

    /// Product advertisement script generation or registration failed.
    #[display("Advertisement error in {context}: {reason}")]
    Advertisement {
        /// Advertisement subsystem (`script`, `registry`, `shortcut`, `icon`).
        context: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// Transform (`MST`) application conflicted with target database metadata or rows.
    #[display("Transform conflict: {reason}")]
    TransformConflict {
        /// Conflict description.
        reason: String,
    },

    /// Transform (`MST`) container or `_TransformView` table was malformed.
    #[display("Invalid transform: {reason}")]
    InvalidTransform {
        /// Malformed transform detail.
        reason: String,
    },

    /// Patch (`.msp` / `.wixmsp`) XML metadata parsing failed.
    #[display("Patch XML parse error: {reason}")]
    PatchXmlParse {
        /// XML failure detail.
        reason: String,
    },

    /// Embedded patch Cabinet stream inside an `.msp` package was corrupt.
    #[display("Patch CAB corrupted: {reason}")]
    PatchCorruptCab {
        /// Corruption detail.
        reason: String,
    },

    /// Patch (`.msp`) applicability check, sequencing, or delta application failed.
    #[display("Patch application error in {stage}: {reason}")]
    PatchApplication {
        /// Patch pipeline stage (`metadata`, `sequence`, `transform`, `delta`).
        stage: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// Patch was superseded by a newer patch already present in the patch family.
    #[display("Patch '{patch_code}' superseded: {reason}")]
    PatchSuperseded {
        /// Superseded patch GUID string.
        patch_code: String,
        /// Supersession detail.
        reason: String,
    },

    /// Target product version or `ProductCode` did not match the patch baseline.
    #[display("Wrong patch baseline (expected '{expected}'): {reason}")]
    WrongPatchBaseline {
        /// Expected baseline product or version description.
        expected: String,
        /// Mismatch detail.
        reason: String,
    },

    /// `MsiPatchSequence` table contained invalid or cyclic sequence numbers.
    #[display("Invalid patch sequence '{sequence_id}': {reason}")]
    InvalidPatchSequence {
        /// Patch family or sequence identifier.
        sequence_id: String,
        /// Sequence failure detail.
        reason: String,
    },

    /// External UI or log sink callback returned an error.
    #[display("Logging callback error ({sink}): {reason}")]
    LoggingCallback {
        /// Sink category (`external_ui`, `file_log`, `event_log`).
        sink: &'static str,
        /// Failure detail.
        reason: String,
    },

    /// COM `Class`, `ProgId`, `TypeLib`, or `AppId` registration failed.
    #[display("COM registration error for '{target}': {reason}")]
    ComRegistration {
        /// CLSID, `ProgID`, or module identifier.
        target: String,
        /// Failure detail.
        reason: String,
    },

    /// IIS `WebSite`, `WebAppPool`, or `WebVirtualDir` configuration failed.
    #[display("IIS configuration error for '{target}': {reason}")]
    IisConfiguration {
        /// IIS pool or site identifier.
        target: String,
        /// Failure detail.
        reason: String,
    },

    /// Host firewall rule provisioning (`WixFirewallExtension`) failed.
    #[display("Firewall configuration error for '{rule}': {reason}")]
    FirewallConfig {
        /// Firewall rule name.
        rule: String,
        /// Failure detail.
        reason: String,
    },

    /// Authenticode / X.509 digital signature parsing or verification failed.
    #[display("Signature verification error on '{target}': {reason}")]
    SignatureVerification {
        /// Signed file or stream identifier.
        target: String,
        /// Cryptographic or ASN.1 failure detail.
        reason: String,
    },

    /// Unrecognized CPU architecture identifier string.
    #[display("Invalid architecture '{name}'")]
    InvalidArchitecture {
        /// Unrecognized architecture token.
        name: String,
    },

    /// Recognized but unsupported target CPU architecture.
    #[display("Unsupported target architecture '{raw}'")]
    UnsupportedArchitecture {
        /// Raw architecture identifier.
        raw: String,
    },

    /// Package, merge module, component, and binary payload architectures conflicted.
    #[display("Architecture mismatch in {context}: expected '{expected}', found '{actual}'")]
    ArchitectureMismatch {
        /// Expected architecture or bitness.
        expected: String,
        /// Encountered architecture or bitness.
        actual: String,
        /// Validation context where mismatch occurred.
        context: String,
    },

    /// Invalid `Win64` / `Bitness` attribute value on an element.
    #[display("Invalid bitness value '{value}' on element '{element}'")]
    InvalidBitness {
        /// Element tag or API parameter name.
        element: String,
        /// Offending attribute string.
        value: String,
    },

    /// `PID_PAGECOUNT` installer version was below the minimum required for the target architecture.
    #[display(
        "Invalid installer version {version} for architecture '{architecture}' (minimum required: {minimum_required})"
    )]
    InvalidInstallerVersion {
        /// Configured installer version (`PID_PAGECOUNT`).
        version: i32,
        /// Package architecture string.
        architecture: String,
        /// Minimum required installer version.
        minimum_required: i32,
    },

    /// `PID_TEMPLATE` summary string (`<platform>;<langIds>`) was malformed.
    #[display("Invalid SummaryInformation template string '{template}': {reason}")]
    InvalidSummaryTemplate {
        /// Raw `PID_TEMPLATE` value.
        template: String,
        /// Parse failure detail.
        reason: String,
    },

    /// Root storage CLSID string was not a valid canonical GUID.
    #[display("Invalid storage CLSID '{clsid}'")]
    InvalidStorageClsid {
        /// Malformed CLSID string.
        clsid: String,
    },

    /// WIM header lacked the 8-byte `MSWIM\0\0\0` signature.
    #[display("Invalid WIM magic signature: {magic:?}")]
    WimInvalidMagic {
        /// Eight-byte header magic encountered.
        magic: [u8; 8],
    },

    /// Extracted WIM resource SHA-1 digest differed from its lookup-table entry.
    #[display("WIM checksum mismatch: expected {expected}, actual {actual}")]
    WimChecksumMismatch {
        /// Expected 40-hex-character SHA-1 digest.
        expected: String,
        /// Computed 40-hex-character SHA-1 digest.
        actual: String,
    },

    /// WIM chunk decompression (`XPRESS`, `LZX`, `LZMS`) failed.
    #[display("WIM decompression error in algorithm '{algorithm}': {reason}")]
    WimDecompressionError {
        /// WIM codec name.
        algorithm: String,
        /// Decompression failure detail.
        reason: String,
    },

    /// UTF-16LE WIM XML manifest failed parsing.
    #[display("WIM XML parse error: {reason}")]
    WimXmlParseError {
        /// XML failure detail.
        reason: String,
    },

    /// Binary WIM header, lookup table, security block, or directory entry was truncated or invalid.
    #[display("WIM format error in {context}: {reason}")]
    WimFormat {
        /// WIM binary structure name.
        context: &'static str,
        /// Truncation or bounds failure detail.
        reason: String,
    },

    /// A `LaunchCondition` row evaluated to `false` during installation startup.
    #[display("Launch condition failed: {description}")]
    LaunchConditionFailed {
        /// Boolean condition expression that evaluated to `false`.
        condition: String,
        /// Localized failure message from `LaunchCondition.Description`.
        description: String,
    },

    /// Out-of-process `/Embedding` custom action wire protocol failed.
    #[display("Custom Action Server protocol error: {detail}")]
    CustomActionServerProtocol {
        /// Wire protocol failure detail.
        detail: String,
    },

    /// Self-registration (`/y` `DllRegisterServer` or `/z` `DllUnregisterServer`) failed.
    #[display("Module registration '{action}' failed for '{module}': {reason}")]
    ModuleRegistrationFailed {
        /// Shared library path.
        module: String,
        /// Exported registration symbol name.
        action: String,
        /// Loader or symbol invocation failure detail.
        reason: String,
    },

    /// SDK `msidb` table/stream/storage import or export failed.
    #[display("msidb operation '{operation}' failed on '{target}': {reason}")]
    MsidbOperationFailed {
        /// Operation kind (`import`, `export`, `stream`, `storage`, `merge`, `transform`).
        operation: String,
        /// Target table, stream, storage, or archive path.
        target: String,
        /// Failure detail.
        reason: String,
    },

    /// Invalid SQL mutation or query against virtual `_Streams` or `_Storages` tables.
    #[display("Virtual table '{table}' error: {reason}")]
    VirtualTableError {
        /// Virtual table name (`_Streams` or `_Storages`).
        table: String,
        /// Failure detail.
        reason: String,
    },

    /// Archive or driver-store relative path attempted directory traversal (`..`, absolute root, drive prefix, or symlink escape).
    #[display("Unsafe relative path '{entry}': {reason}")]
    PathTraversal {
        /// Rejected raw path string.
        entry: String,
        /// Security violation detail.
        reason: String,
    },

    /// Command-line tool usage, flag parsing, or file invocation failed.
    #[display("{tool}: {reason}")]
    CliUsage {
        /// CLI binary or subcommand name.
        tool: &'static str,
        /// Usage or execution diagnostic message.
        reason: String,
    },

    /// Required raw pointer passed across the C/Win32/COM FFI boundary was NULL.
    #[display("FFI parameter '{parameter}' must not be null")]
    FfiNullPointer {
        /// Name of the null C pointer parameter.
        parameter: &'static str,
    },

    /// C string passed across the FFI boundary contained invalid UTF-8 bytes.
    #[display("FFI parameter '{parameter}' is not valid UTF-8: {source}")]
    FfiUtf8 {
        /// Name of the invalid C string parameter.
        parameter: &'static str,
        /// Underlying UTF-8 validation error.
        source: std::str::Utf8Error,
    },

    /// Caller-provided FFI output buffer lacked capacity for the serialized payload.
    #[display("FFI output buffer too small: required {required} bytes, provided {provided} bytes")]
    FfiBufferTooSmall {
        /// Minimum required buffer capacity in bytes or code units.
        required: usize,
        /// Caller-supplied buffer capacity.
        provided: usize,
    },

    /// Raw `MSIHANDLE` integer did not refer to a live handle of the expected kind.
    #[display("Invalid MSI handle {handle} (expected {expected_kind})")]
    InvalidHandle {
        /// Raw 32-bit handle identifier.
        handle: u32,
        /// Expected handle resource kind (`database`, `view`, `record`, `install`, `summary_info`).
        expected_kind: &'static str,
    },

    /// An unexpected panic was caught at an FFI or worker isolation boundary.
    #[display("Panic intercepted at boundary: {message}")]
    PanicBoundary {
        /// Extracted panic message.
        message: String,
    },
}

impl Default for MsiError {
    fn default() -> Self {
        Self::Validation {
            element: String::new(),
            reason: String::new(),
        }
    }
}

impl From<std::ffi::NulError> for MsiError {
    fn from(err: std::ffi::NulError) -> Self {
        Self::InvalidArgument {
            argument: "cstring".to_string(),
            reason: err.to_string(),
        }
    }
}

impl From<std::str::Utf8Error> for MsiError {
    fn from(source: std::str::Utf8Error) -> Self {
        Self::FfiUtf8 {
            parameter: "utf8",
            source,
        }
    }
}

impl From<std::string::FromUtf8Error> for MsiError {
    fn from(err: std::string::FromUtf8Error) -> Self {
        Self::FfiUtf8 {
            parameter: "utf8",
            source: err.utf8_error(),
        }
    }
}

/// Workspace-wide result alias parameterized over [`MsiError`].
pub type Result<T> = std::result::Result<T, MsiError>;

/// Verifies that `condition` holds, returning [`MsiError::Validation`] with caller source location when `false`.
///
/// # Arguments
///
/// * `condition` - Boolean predicate expected to evaluate to `true`.
/// * `detail` - Diagnostic description of the invariant being checked.
///
/// # Returns
///
/// `Ok(())` when `condition` is `true`.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing the caller file, line number, and `detail` when `condition` is `false`.
#[track_caller]
pub fn ensure(condition: bool, detail: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        let loc = std::panic::Location::caller();
        Err(MsiError::Validation {
            element: format!("{}:{}", loc.file(), loc.line()),
            reason: detail.to_string(),
        })
    }
}

/// Verifies that `left == right`, returning [`MsiError::Validation`] with caller source location on mismatch.
///
/// # Arguments
///
/// * `left` - Left-hand value under equality comparison.
/// * `right` - Expected right-hand value under equality comparison.
///
/// # Returns
///
/// `Ok(())` when `left == right`.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] if `left != right`.
#[track_caller]
pub fn ensure_eq<L, R>(left: &L, right: &R) -> Result<()>
where
    L: PartialEq<R> + std::fmt::Debug + ?Sized,
    R: std::fmt::Debug + ?Sized,
{
    ensure(left == right, "equality check failed")
}

/// Verifies that `left != right`, returning [`MsiError::Validation`] with caller source location when equal.
///
/// # Arguments
///
/// * `left` - Left-hand value under inequality comparison.
/// * `right` - Right-hand value expected to differ from `left`.
///
/// # Returns
///
/// `Ok(())` when `left != right`.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] if `left == right`.
#[track_caller]
pub fn ensure_ne<L, R>(left: &L, right: &R) -> Result<()>
where
    L: PartialEq<R> + std::fmt::Debug + ?Sized,
    R: std::fmt::Debug + ?Sized,
{
    ensure(left != right, "inequality check failed")
}

/// Verifies that `condition` holds, returning [`MsiError::Validation`] formatted from `detail` when `false`.
///
/// # Arguments
///
/// * `condition` - Boolean predicate expected to evaluate to `true`.
/// * `detail` - Lazy [`std::fmt::Arguments`] diagnostic formatted only when `condition` is `false`.
///
/// # Returns
///
/// `Ok(())` when `condition` is `true`.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing the caller file, line number, and formatted `detail` when `condition` is `false`.
#[track_caller]
pub fn ensure_fmt(condition: bool, detail: std::fmt::Arguments<'_>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        let loc = std::panic::Location::caller();
        Err(MsiError::Validation {
            element: format!("{}:{}", loc.file(), loc.line()),
            reason: detail.to_string(),
        })
    }
}

/// Borrows an element or subslice from `slice` by `index`, returning [`MsiError::Validation`] on out-of-bounds access.
///
/// # Arguments
///
/// * `slice` - Contiguous slice to index into.
/// * `index` - Element index or range implementing [`std::slice::SliceIndex`].
///
/// # Returns
///
/// Shared reference to the indexed element or subslice.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing caller file, line number, and slice length when `index` is out of bounds.
#[track_caller]
pub fn slice_get<T, I>(slice: &[T], index: I) -> Result<&I::Output>
where
    I: std::slice::SliceIndex<[T]>,
{
    let loc = std::panic::Location::caller();
    slice.get(index).ok_or_else(|| MsiError::Validation {
        element: format!("{}:{}", loc.file(), loc.line()),
        reason: format!("slice index out of bounds (len={})", slice.len()),
    })
}

/// Mutably borrows an element or subslice from `slice` by `index`, returning [`MsiError::Validation`] on out-of-bounds access.
///
/// # Arguments
///
/// * `slice` - Mutable contiguous slice to index into.
/// * `index` - Element index or range implementing [`std::slice::SliceIndex`].
///
/// # Returns
///
/// Exclusive reference to the indexed element or subslice.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing caller file, line number, and slice length when `index` is out of bounds.
#[track_caller]
pub fn slice_get_mut<T, I>(slice: &mut [T], index: I) -> Result<&mut I::Output>
where
    I: std::slice::SliceIndex<[T]>,
{
    let loc = std::panic::Location::caller();
    let len = slice.len();
    slice.get_mut(index).ok_or_else(|| MsiError::Validation {
        element: format!("{}:{}", loc.file(), loc.line()),
        reason: format!("mutable slice index out of bounds (len={len})"),
    })
}

/// Borrows a UTF-8 substring from `text` by byte `index`, returning [`MsiError::Validation`] if out of bounds or not on a character boundary.
///
/// # Arguments
///
/// * `text` - UTF-8 string slice to index into.
/// * `index` - Byte range implementing [`std::slice::SliceIndex`] for `str`.
///
/// # Returns
///
/// Shared `&str` reference to the requested UTF-8 substring.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing caller file, line number, and byte length when `index` is out of bounds or splits a UTF-8 codepoint.
#[track_caller]
pub fn str_slice<I>(text: &str, index: I) -> Result<&I::Output>
where
    I: std::slice::SliceIndex<str>,
{
    let loc = std::panic::Location::caller();
    text.get(index).ok_or_else(|| MsiError::Validation {
        element: format!("{}:{}", loc.file(), loc.line()),
        reason: format!("UTF-8 string slice out of bounds (len={})", text.len()),
    })
}

/// Writes `value` into `slice` at `index` when `index < slice.as_mut().len()`, ignoring out-of-bounds indices without panicking.
///
/// # Arguments
///
/// * `slice` - Mutable destination container (`[T]`, `Vec<T>`, `[T; N]`, or `&mut [T]`).
/// * `index` - Zero-based target element index.
/// * `value` - Element value to store at `index`.
pub fn slice_set<T>(slice: &mut [T], index: usize, value: T) {
    if let Some(slot) = slice.get_mut(index) {
        *slot = value;
    }
}

/// Applies `mutate` to `slice[index]` when `index < slice.len()`, ignoring out-of-bounds indices without panicking.
///
/// # Arguments
///
/// * `slice` - Mutable target slice.
/// * `index` - Zero-based element index.
/// * `mutate` - Closure invoked with `&mut T` when `index` is within bounds.
pub fn slice_with_mut<T, F>(slice: &mut [T], index: usize, mutate: F)
where
    F: FnOnce(&mut T),
{
    if let Some(slot) = slice.get_mut(index) {
        mutate(slot);
    }
}

/// Copies `src` into `dst` at `range` when `range` is within bounds and matches `src.len()`.
///
/// # Arguments
///
/// * `dst` - Mutable destination slice.
/// * `range` - Subslice range within `dst`.
/// * `src` - Source slice of [`Copy`] elements.
pub fn slice_copy<T, I>(dst: &mut [T], range: I, src: &[T])
where
    T: Copy,
    I: std::slice::SliceIndex<[T], Output = [T]>,
{
    if let Some(sub) = dst.get_mut(range) {
        if sub.len() == src.len() {
            sub.copy_from_slice(src);
        }
    }
}

/// Fills `dst` at `range` with clones of `value` when `range` is within bounds.
///
/// # Arguments
///
/// * `dst` - Mutable destination slice.
/// * `range` - Subslice range within `dst`.
/// * `value` - Value cloned into every element of `dst[range]`.
pub fn slice_fill<T, I>(dst: &mut [T], range: I, value: T)
where
    T: Clone,
    I: std::slice::SliceIndex<[T], Output = [T]>,
{
    if let Some(sub) = dst.get_mut(range) {
        sub.fill(value);
    }
}

/// Reads a little-endian `u16` at `offset` from `bytes`, returning `0` if fewer than 2 bytes remain.
///
/// # Arguments
///
/// * `bytes` - Source byte slice.
/// * `offset` - Starting byte offset.
///
/// # Returns
///
/// Decoded `u16`, or `0` if `offset..offset + 2` is out of bounds.
#[must_use]
pub fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    bytes
        .get(offset..offset.saturating_add(2))
        .and_then(|s| <[u8; 2]>::try_from(s).ok())
        .map_or(0, u16::from_le_bytes)
}

/// Reads a little-endian `u32` at `offset` from `bytes`, returning `0` if fewer than 4 bytes remain.
///
/// # Arguments
///
/// * `bytes` - Source byte slice.
/// * `offset` - Starting byte offset.
///
/// # Returns
///
/// Decoded `u32`, or `0` if `offset..offset + 4` is out of bounds.
#[must_use]
pub fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    bytes
        .get(offset..offset.saturating_add(4))
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map_or(0, u32::from_le_bytes)
}

/// Reads a little-endian `i32` at `offset` from `bytes`, returning `0` if fewer than 4 bytes remain.
///
/// # Arguments
///
/// * `bytes` - Source byte slice.
/// * `offset` - Starting byte offset.
///
/// # Returns
///
/// Decoded `i32`, or `0` if `offset..offset + 4` is out of bounds.
#[must_use]
pub fn read_i32_le(bytes: &[u8], offset: usize) -> i32 {
    bytes
        .get(offset..offset.saturating_add(4))
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map_or(0, i32::from_le_bytes)
}

/// Reads a little-endian `u64` at `offset` from `bytes`, returning `0` if fewer than 8 bytes remain.
///
/// # Arguments
///
/// * `bytes` - Source byte slice.
/// * `offset` - Starting byte offset.
///
/// # Returns
///
/// Decoded `u64`, or `0` if `offset..offset + 8` is out of bounds.
#[must_use]
pub fn read_u64_le(bytes: &[u8], offset: usize) -> u64 {
    bytes
        .get(offset..offset.saturating_add(8))
        .and_then(|s| <[u8; 8]>::try_from(s).ok())
        .map_or(0, u64::from_le_bytes)
}

/// Reads a big-endian `u32` at `offset` from `bytes`, returning `0` if fewer than 4 bytes remain.
///
/// # Arguments
///
/// * `bytes` - Source byte slice.
/// * `offset` - Starting byte offset.
///
/// # Returns
///
/// Decoded big-endian `u32`, or `0` if `offset..offset + 4` is out of bounds.
#[must_use]
pub fn read_u32_be(bytes: &[u8], offset: usize) -> u32 {
    bytes
        .get(offset..offset.saturating_add(4))
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map_or(0, u32::from_be_bytes)
}

/// Looks up `key` in a [`std::collections::HashMap`], returning [`MsiError::Validation`] if absent.
///
/// # Arguments
///
/// * `map` - Map to query.
/// * `key` - Borrowed lookup key.
///
/// # Returns
///
/// Shared reference to the value stored under `key`.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing caller location and missing key when `key` is absent.
#[track_caller]
pub fn map_get<'a, K, V, Q, S>(
    map: &'a std::collections::HashMap<K, V, S>,
    key: &Q,
) -> Result<&'a V>
where
    K: std::borrow::Borrow<Q> + Eq + std::hash::Hash,
    Q: Eq + std::hash::Hash + std::fmt::Debug + ?Sized,
    S: std::hash::BuildHasher,
{
    let loc = std::panic::Location::caller();
    map.get(key).ok_or_else(|| MsiError::Validation {
        element: format!("{}:{}", loc.file(), loc.line()),
        reason: format!("missing map key {key:?}"),
    })
}

/// Looks up `key` in a [`std::collections::BTreeMap`], returning [`MsiError::Validation`] if absent.
///
/// # Arguments
///
/// * `map` - Ordered map to query.
/// * `key` - Borrowed lookup key.
///
/// # Returns
///
/// Shared reference to the value stored under `key`.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] containing caller location and missing key when `key` is absent.
#[track_caller]
pub fn btree_get<'a, K, V, Q>(map: &'a std::collections::BTreeMap<K, V>, key: &Q) -> Result<&'a V>
where
    K: std::borrow::Borrow<Q> + Ord,
    Q: Ord + std::fmt::Debug + ?Sized,
{
    let loc = std::panic::Location::caller();
    map.get(key).ok_or_else(|| MsiError::Validation {
        element: format!("{}:{}", loc.file(), loc.line()),
        reason: format!("missing btree key {key:?}"),
    })
}

/// Evaluates a boolean invariant inside a [`Result`]-returning function, returning [`MsiError::Validation`] on failure.
#[macro_export]
macro_rules! check {
    ($cond:expr $(,)?) => {
        $crate::error::ensure($cond, stringify!($cond))?
    };
    ($cond:expr, $($arg:tt)+) => {
        $crate::error::ensure_fmt($cond, format_args!($($arg)+))?
    };
}

/// Evaluates `left == right` inside a [`Result`]-returning function, returning [`MsiError::Validation`] on mismatch.
#[macro_export]
macro_rules! check_eq {
    ($left:expr, $right:expr $(,)?) => {
        match (&($left), &($right)) {
            (left_val, right_val) => $crate::error::ensure(
                *left_val == *right_val,
                concat!(stringify!($left), " == ", stringify!($right)),
            )?,
        }
    };
    ($left:expr, $right:expr, $($arg:tt)+) => {
        match (&($left), &($right)) {
            (left_val, right_val) => {
                $crate::error::ensure_fmt(*left_val == *right_val, format_args!($($arg)+))?
            }
        }
    };
}

/// Evaluates `left != right` inside a [`Result`]-returning function, returning [`MsiError::Validation`] when equal.
#[macro_export]
macro_rules! check_ne {
    ($left:expr, $right:expr $(,)?) => {
        match (&($left), &($right)) {
            (left_val, right_val) => $crate::error::ensure(
                *left_val != *right_val,
                concat!(stringify!($left), " != ", stringify!($right)),
            )?,
        }
    };
    ($left:expr, $right:expr, $($arg:tt)+) => {
        match (&($left), &($right)) {
            (left_val, right_val) => {
                $crate::error::ensure_fmt(*left_val != *right_val, format_args!($($arg)+))?
            }
        }
    };
}
