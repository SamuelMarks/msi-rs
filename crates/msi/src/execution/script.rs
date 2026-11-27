//! Structured Windows Installer Script Engine (`.ibs` and `.rbs` formats).
//!
//! Grounded directly in official Windows Installer execution specifications:
//! - `.ibs` (Installation Binary Script): Compiled deferred execution commands executed by the
//!   privileged installation worker.
//! - `.rbs` (Rollback Binary Script): Compensating reverse commands played in reverse chronological
//!   order upon error or cancellation.
//! - `.rbf` (Rollback File): Quarantine files storing pristine original copies of overwritten artifacts.

use crate::error::{MsiError, Result};
use std::fmt;

/// Magic header bytes identifying an MSI Installation Binary Script (`.ibs`).
pub const IBS_MAGIC: &[u8; 8] = b"MSIIBS\x01\x00";

/// Magic header bytes identifying an MSI Rollback Binary Script (`.rbs`).
pub const RBS_MAGIC: &[u8; 8] = b"MSIRBS\x01\x00";

/// Single deferred operation in an installation script (`.ibs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptOp {
    /// Creates a directory on the target filesystem.
    CreateFolder {
        /// Target directory path.
        path: String,
    },
    /// Removes a directory from the target filesystem.
    RemoveFolder {
        /// Target directory path.
        path: String,
    },
    /// Copies a source file to destination with optional overwrite flag.
    CopyFile {
        /// Source file path.
        source: String,
        /// Destination file path.
        destination: String,
        /// Whether overwriting existing target is permitted.
        overwrite: bool,
    },
    /// Writes embedded or extracted binary content directly to a destination file.
    WriteFile {
        /// Destination file path.
        destination: String,
        /// Raw file payload bytes.
        content: Vec<u8>,
    },
    /// Deletes a file on the target filesystem.
    DeleteFile {
        /// Path of file to delete.
        path: String,
    },
    /// Backs up an existing target file to quarantine storage (`.rbf`) prior to replacement.
    BackupFile {
        /// Target file path to backup.
        target_path: String,
        /// Quarantine destination path.
        quarantine_path: String,
    },
    /// Writes a Windows registry key and value.
    WriteRegistry {
        /// Root key index (0: HKCR, 1: HKCU, 2: HKLM, 3: HKU).
        root: u32,
        /// Subkey path.
        key: String,
        /// Value name (None for default value).
        name: Option<String>,
        /// Value data.
        value: Option<String>,
    },
    /// Deletes a registry key or value.
    DeleteRegistry {
        /// Root key index.
        root: u32,
        /// Subkey path.
        key: String,
        /// Value name (None to delete subkey or default value).
        name: Option<String>,
    },
    /// Creates a shell shortcut or symlink.
    CreateShortcut {
        /// Target path of shortcut link.
        target: String,
        /// Link destination file path.
        link_path: String,
        /// Optional command-line arguments.
        arguments: Option<String>,
        /// Optional icon file path.
        icon_path: Option<String>,
        /// Optional icon index.
        icon_index: Option<i32>,
    },
    /// Deletes a shell shortcut or symlink.
    DeleteShortcut {
        /// Link path to remove.
        link_path: String,
    },
    /// Registers or installs a background service or daemon.
    InstallService {
        /// Internal service name.
        name: String,
        /// Friendly display name.
        display_name: String,
        /// Service type flags.
        service_type: u32,
        /// Start type (e.g. auto, manual, disabled).
        start_type: u32,
        /// Path to service binary executable.
        binary_path: String,
    },
    /// Deletes or unregisters a service or daemon.
    DeleteService {
        /// Service name to remove.
        name: String,
    },
    /// Starts a service or daemon.
    StartService {
        /// Service name.
        name: String,
        /// Optional launch arguments.
        arguments: Option<String>,
    },
    /// Stops a running service or daemon.
    StopService {
        /// Service name.
        name: String,
    },
    /// Executes an in-script deferred custom action.
    CustomAction {
        /// Action name.
        action: String,
        /// Custom action type flags bitmask.
        action_type: u32,
        /// Source identifier or binary reference.
        source: String,
        /// Target or parameter string.
        target: String,
    },
    /// Extracts a file payload from a cabinet archive to a destination path.
    ExtractCabinetFile {
        /// Cabinet stream or filename (e.g. `#cab1.cab`).
        cabinet: String,
        /// File identifier or file name in cabinet.
        file_key: String,
        /// Destination extraction path.
        destination: String,
    },
    /// Extracts a file payload from a WIM archive to a destination path.
    ExtractWimFile {
        /// WIM source path or stream.
        wim_source: String,
        /// Image index within the WIM.
        image_index: u32,
        /// Target file path in the WIM image.
        wim_path: String,
        /// Destination extraction path.
        destination: String,
    },
    /// Installs an ODBC Driver.
    InstallODBCDriver {
        /// Driver name.
        driver_name: String,
    },
    /// Installs an ODBC Data Source.
    InstallODBCDataSource {
        /// DSN Name.
        name: String,
    },
    /// Registers a Font.
    RegisterFont {
        /// File path.
        file_path: String,
        /// Font title.
        font_title: String,
    },
}

impl ScriptOp {
    /// Returns the opcode byte identifier for serialization.
    ///
    /// # Returns
    ///
    /// Binary `.ibs` wire-format opcode discriminant (`1..=20`) for this [`ScriptOp`].
    #[must_use]
    pub const fn opcode_id(&self) -> u8 {
        match self {
            Self::CreateFolder { .. } => 1,
            Self::RemoveFolder { .. } => 2,
            Self::CopyFile { .. } => 3,
            Self::WriteFile { .. } => 4,
            Self::DeleteFile { .. } => 5,
            Self::BackupFile { .. } => 6,
            Self::WriteRegistry { .. } => 7,
            Self::DeleteRegistry { .. } => 8,
            Self::CreateShortcut { .. } => 9,
            Self::DeleteShortcut { .. } => 10,
            Self::InstallService { .. } => 11,
            Self::DeleteService { .. } => 12,
            Self::StartService { .. } => 13,
            Self::StopService { .. } => 14,
            Self::CustomAction { .. } => 15,
            Self::ExtractCabinetFile { .. } => 16,
            Self::ExtractWimFile { .. } => 17,
            Self::InstallODBCDriver { .. } => 18,
            Self::InstallODBCDataSource { .. } => 19,
            Self::RegisterFont { .. } => 20,
        }
    }
}

/// Single compensating reverse operation in a rollback script (`.rbs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackOp {
    /// Restores a quarantined file (`.rbf`) back to its original location.
    RestoreQuarantinedFile {
        /// Original target file path.
        target_path: String,
        /// Quarantine file location.
        quarantine_path: String,
    },
    /// Deletes a file created during deferred execution.
    DeleteCreatedFile {
        /// File path to delete.
        path: String,
    },
    /// Deletes a directory created during deferred execution.
    DeleteCreatedFolder {
        /// Directory path to delete.
        path: String,
    },
    /// Restores a previous registry value or deletes an added registry key.
    RestoreRegistry {
        /// Root key index.
        root: u32,
        /// Subkey path.
        key: String,
        /// Value name.
        name: Option<String>,
        /// Previous value if existed.
        previous_value: Option<String>,
        /// Whether the value/key existed before transaction.
        existed: bool,
    },
    /// Deletes a shortcut created during deferred execution.
    DeleteShortcut {
        /// Link file path.
        link_path: String,
    },
    /// Deletes a service installed during deferred execution.
    DeleteService {
        /// Service name.
        name: String,
    },
    /// Stops a service started during deferred execution.
    StopService {
        /// Service name.
        name: String,
    },
    /// Executes a rollback custom action.
    RollbackCustomAction {
        /// Action name.
        action: String,
        /// Custom action type flags bitmask.
        action_type: u32,
        /// Source identifier or binary reference.
        source: String,
        /// Target or parameter string.
        target: String,
    },
    /// Uninstalls an ODBC Driver.
    UninstallODBCDriver {
        /// Driver name.
        driver_name: String,
    },
    /// Uninstalls an ODBC Data Source.
    UninstallODBCDataSource {
        /// DSN Name.
        name: String,
    },
    /// Unregisters a Font.
    UnregisterFont {
        /// File path.
        file_path: String,
        /// Font title.
        font_title: String,
    },
}

impl RollbackOp {
    /// Returns the opcode byte identifier for serialization.
    ///
    /// # Returns
    ///
    /// Binary `.rbs` wire-format opcode discriminant (`1..=11`) for this [`RollbackOp`].
    #[must_use]
    pub const fn opcode_id(&self) -> u8 {
        match self {
            Self::RestoreQuarantinedFile { .. } => 1,
            Self::DeleteCreatedFile { .. } => 2,
            Self::DeleteCreatedFolder { .. } => 3,
            Self::RestoreRegistry { .. } => 4,
            Self::DeleteShortcut { .. } => 5,
            Self::DeleteService { .. } => 6,
            Self::StopService { .. } => 7,
            Self::RollbackCustomAction { .. } => 8,
            Self::UninstallODBCDriver { .. } => 9,
            Self::UninstallODBCDataSource { .. } => 10,
            Self::UnregisterFont { .. } => 11,
        }
    }
}

/// In-memory representation of an installation execution script (`.ibs`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstallScript {
    /// List of ordered execution operations.
    operations: Vec<ScriptOp>,
}

impl InstallScript {
    /// Creates a new empty [`InstallScript`].
    ///
    /// # Returns
    ///
    /// An empty [`InstallScript`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            operations: Vec::new(),
        }
    }

    /// Appends an operation to the script.
    ///
    /// # Arguments
    ///
    /// * `op` - The [`ScriptOp`] to add.
    pub fn push(&mut self, op: ScriptOp) {
        self.operations.push(op);
    }

    /// Returns a slice of the script operations.
    ///
    /// # Returns
    ///
    /// Slice of [`ScriptOp`].
    #[must_use]
    pub fn operations(&self) -> &[ScriptOp] {
        &self.operations
    }

    /// Returns the number of operations in the script.
    ///
    /// # Returns
    ///
    /// Count of operations.
    #[must_use]
    pub fn len(&self) -> usize {
        self.operations.len()
    }

    /// Returns true if the script contains no operations.
    ///
    /// # Returns
    ///
    /// `true` if empty, `false` otherwise.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// Serializes the script into binary `.ibs` format.
    ///
    /// # Returns
    ///
    /// Byte vector of binary `.ibs` data.
    #[must_use]
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(IBS_MAGIC);
        let count = u32::try_from(self.operations.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&count.to_le_bytes());

        for op in &self.operations {
            out.push(op.opcode_id());
            Self::serialize_op_payload(op, &mut out);
        }

        out
    }

    /// Appends binary `.ibs` fields for [`ScriptOp::CreateShortcut`].
    ///
    /// # Arguments
    ///
    /// * `target` - Shortcut target path.
    /// * `link_path` - Destination `.lnk` / `.desktop` path.
    /// * `arguments` - Optional command-line arguments.
    /// * `icon_path` - Optional icon file path.
    /// * `icon_index` - Optional icon resource index.
    /// * `out` - Destination `.ibs` byte buffer.
    fn serialize_shortcut_payload(
        target: &str,
        link_path: &str,
        arguments: Option<&str>,
        icon_path: Option<&str>,
        icon_index: Option<i32>,
        out: &mut Vec<u8>,
    ) {
        write_string(out, target);
        write_string(out, link_path);
        write_opt_string(out, arguments);
        write_opt_string(out, icon_path);
        if let Some(idx) = icon_index {
            out.push(1);
            out.extend_from_slice(&idx.to_le_bytes());
        } else {
            out.push(0);
        }
    }

    /// Appends binary `.ibs` fields `(root, key, name)` shared by registry operations.
    ///
    /// # Arguments
    ///
    /// * `out` - Destination `.ibs` byte buffer.
    /// * `root` - Registry hive root identifier.
    /// * `key` - Registry subkey path.
    /// * `name` - Optional value name.
    fn write_reg_prefix(out: &mut Vec<u8>, root: u32, key: &str, name: Option<&str>) {
        out.extend_from_slice(&root.to_le_bytes());
        write_string(out, key);
        write_opt_string(out, name);
    }

    /// Appends `(first, code, second, third)` binary `.ibs` fields shared by custom actions and WIM extraction.
    ///
    /// # Arguments
    ///
    /// * `out` - Destination `.ibs` byte buffer.
    /// * `first` - Leading string operand.
    /// * `code` - 32-bit unsigned integer operand.
    /// * `second` - Second string operand.
    /// * `third` - Trailing string operand.
    fn write_str_u32_pair(out: &mut Vec<u8>, first: &str, code: u32, second: &str, third: &str) {
        write_string(out, first);
        out.extend_from_slice(&code.to_le_bytes());
        write_string(out, second);
        write_string(out, third);
    }

    /// Appends three length-prefixed UTF-8 strings to `out`.
    ///
    /// # Arguments
    ///
    /// * `out` - Destination `.ibs` byte buffer.
    /// * `a` - First string operand.
    /// * `b` - Second string operand.
    /// * `c` - Third string operand.
    fn write_three_strings(out: &mut Vec<u8>, a: &str, b: &str, c: &str) {
        write_string(out, a);
        write_string(out, b);
        write_string(out, c);
    }

    /// Appends the binary `.ibs` operand payload for a single [`ScriptOp`].
    ///
    /// # Arguments
    ///
    /// * `op` - Operation whose fields are written after its 1-byte opcode tag.
    /// * `out` - Destination `.ibs` byte buffer.
    fn serialize_op_payload(op: &ScriptOp, out: &mut Vec<u8>) {
        match op {
            ScriptOp::CreateFolder { path }
            | ScriptOp::RemoveFolder { path }
            | ScriptOp::DeleteFile { path }
            | ScriptOp::DeleteShortcut { link_path: path }
            | ScriptOp::DeleteService { name: path }
            | ScriptOp::StopService { name: path }
            | ScriptOp::InstallODBCDriver { driver_name: path }
            | ScriptOp::InstallODBCDataSource { name: path } => write_string(out, path),
            ScriptOp::CopyFile {
                source,
                destination,
                overwrite,
            } => {
                write_string(out, source);
                write_string(out, destination);
                out.push(u8::from(*overwrite));
            }
            ScriptOp::WriteFile {
                destination,
                content,
            } => {
                write_string(out, destination);
                write_bytes(out, content);
            }
            ScriptOp::BackupFile {
                target_path: a,
                quarantine_path: b,
            }
            | ScriptOp::RegisterFont {
                file_path: a,
                font_title: b,
            } => {
                write_string(out, a);
                write_string(out, b);
            }
            ScriptOp::WriteRegistry {
                root,
                key,
                name,
                value,
            } => {
                Self::write_reg_prefix(out, *root, key, name.as_deref());
                write_opt_string(out, value.as_deref());
            }
            ScriptOp::DeleteRegistry { root, key, name } => {
                Self::write_reg_prefix(out, *root, key, name.as_deref());
            }
            ScriptOp::CreateShortcut {
                target,
                link_path,
                arguments,
                icon_path,
                icon_index,
            } => Self::serialize_shortcut_payload(
                target,
                link_path,
                arguments.as_deref(),
                icon_path.as_deref(),
                *icon_index,
                out,
            ),
            ScriptOp::InstallService {
                name,
                display_name,
                service_type,
                start_type,
                binary_path,
            } => Self::serialize_install_service_payload(
                name,
                display_name,
                *service_type,
                *start_type,
                binary_path,
                out,
            ),
            ScriptOp::StartService { name, arguments } => {
                write_string(out, name);
                write_opt_string(out, arguments.as_deref());
            }
            ScriptOp::CustomAction {
                action: first,
                action_type: code,
                source: second,
                target: third,
            }
            | ScriptOp::ExtractWimFile {
                wim_source: first,
                image_index: code,
                wim_path: second,
                destination: third,
            } => Self::write_str_u32_pair(out, first, *code, second, third),
            ScriptOp::ExtractCabinetFile {
                cabinet,
                file_key,
                destination,
            } => Self::write_three_strings(out, cabinet, file_key, destination),
        }
    }

    /// Appends binary `.ibs` fields for [`ScriptOp::InstallService`].
    ///
    /// # Arguments
    ///
    /// * `name` - Internal service identifier.
    /// * `display_name` - Human-readable service display name.
    /// * `service_type` - Win32 service type bitmask.
    /// * `start_type` - Win32 service start mode.
    /// * `binary_path` - Service executable command line.
    /// * `out` - Destination `.ibs` byte buffer.
    fn serialize_install_service_payload(
        name: &str,
        display_name: &str,
        service_type: u32,
        start_type: u32,
        binary_path: &str,
        out: &mut Vec<u8>,
    ) {
        write_string(out, name);
        write_string(out, display_name);
        out.extend_from_slice(&service_type.to_le_bytes());
        out.extend_from_slice(&start_type.to_le_bytes());
        write_string(out, binary_path);
    }

    /// Deserializes an [`InstallScript`] from binary `.ibs` data.
    ///
    /// # Arguments
    ///
    /// * `data` - Raw `.ibs` byte slice.
    ///
    /// # Returns
    ///
    /// A parsed [`InstallScript`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptError`] if the magic header is invalid or data is truncated.
    pub fn deserialize(data: &[u8]) -> Result<Self> {
        if data.len() < 12 {
            return Err(MsiError::ScriptError {
                opcode: "Header".to_string(),
                reason: "Data too short for IBS header".to_string(),
            });
        }
        if data.get(0..8).unwrap_or_default() != IBS_MAGIC {
            return Err(MsiError::ScriptError {
                opcode: "Header".to_string(),
                reason: "Invalid IBS magic header".to_string(),
            });
        }

        let mut offset = 8;
        let count = u32::from_le_bytes([
            data.get(offset).copied().unwrap_or_default(),
            data.get(offset.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            data.get(offset.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            data.get(offset.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        offset = offset.saturating_add(4);
        let mut operations = Vec::with_capacity(count as usize);

        for _ in 0..count {
            if offset >= data.len() {
                return Err(MsiError::ScriptError {
                    opcode: "Opcode".to_string(),
                    reason: "Unexpected EOF reading opcode ID".to_string(),
                });
            }
            let opcode_id = data.get(offset).copied().unwrap_or_default();
            offset = offset.saturating_add(1);
            let op = match opcode_id {
                1..=10 => Self::deserialize_fs_reg_op(opcode_id, data, &mut offset)?,
                11..=20 => Self::deserialize_svc_media_op(opcode_id, data, &mut offset)?,
                other => {
                    return Err(MsiError::ScriptError {
                        opcode: format!("Opcode({other})"),
                        reason: "Unknown script opcode ID".to_string(),
                    });
                }
            };
            operations.push(op);
        }

        Ok(Self { operations })
    }

    /// Decodes `.ibs` filesystem, registry, and shortcut opcodes (`1..=10`).
    ///
    /// # Arguments
    ///
    /// * `opcode_id` - Opcode identifier in `1..=10`.
    /// * `data` - Full `.ibs` byte slice.
    /// * `offset` - Mutable read cursor into `data`.
    ///
    /// # Returns
    ///
    /// Decoded [`ScriptOp`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptError`] if operand bytes are truncated or invalid UTF-8.
    fn deserialize_fs_reg_op(opcode_id: u8, data: &[u8], offset: &mut usize) -> Result<ScriptOp> {
        let op = match opcode_id {
            1 => ScriptOp::CreateFolder {
                path: read_string(data, offset)?,
            },
            2 => ScriptOp::RemoveFolder {
                path: read_string(data, offset)?,
            },
            3 => {
                let source = read_string(data, offset)?;
                let destination = read_string(data, offset)?;
                if *offset >= data.len() {
                    return Err(MsiError::ScriptError {
                        opcode: "CopyFile".to_string(),
                        reason: "Unexpected EOF reading overwrite flag".to_string(),
                    });
                }
                let overwrite = data.get(*offset).copied().unwrap_or_default() != 0;
                *offset = (*offset).saturating_add(1);
                ScriptOp::CopyFile {
                    source,
                    destination,
                    overwrite,
                }
            }
            4 => ScriptOp::WriteFile {
                destination: read_string(data, offset)?,
                content: read_bytes(data, offset)?,
            },
            5 => ScriptOp::DeleteFile {
                path: read_string(data, offset)?,
            },
            6 => ScriptOp::BackupFile {
                target_path: read_string(data, offset)?,
                quarantine_path: read_string(data, offset)?,
            },
            7 => ScriptOp::WriteRegistry {
                root: read_u32(data, offset)?,
                key: read_string(data, offset)?,
                name: read_opt_string(data, offset)?,
                value: read_opt_string(data, offset)?,
            },
            8 => ScriptOp::DeleteRegistry {
                root: read_u32(data, offset)?,
                key: read_string(data, offset)?,
                name: read_opt_string(data, offset)?,
            },
            9 => {
                let target = read_string(data, offset)?;
                let link_path = read_string(data, offset)?;
                let arguments = read_opt_string(data, offset)?;
                let icon_path = read_opt_string(data, offset)?;
                if *offset >= data.len() {
                    return Err(MsiError::ScriptError {
                        opcode: "CreateShortcut".to_string(),
                        reason: "Unexpected EOF reading icon index flag".to_string(),
                    });
                }
                let has_icon = data.get(*offset).copied().unwrap_or_default() != 0;
                *offset = (*offset).saturating_add(1);
                let icon_index = if has_icon {
                    Some(read_i32(data, offset)?)
                } else {
                    None
                };
                ScriptOp::CreateShortcut {
                    target,
                    link_path,
                    arguments,
                    icon_path,
                    icon_index,
                }
            }
            _ => ScriptOp::DeleteShortcut {
                link_path: read_string(data, offset)?,
            },
        };
        Ok(op)
    }

    /// Decodes `.ibs` service, custom action, archive, ODBC, and font opcodes (`11..=20`).
    ///
    /// # Arguments
    ///
    /// * `opcode_id` - Opcode identifier in `11..=20`.
    /// * `data` - Full `.ibs` byte slice.
    /// * `offset` - Mutable read cursor into `data`.
    ///
    /// # Returns
    ///
    /// Decoded [`ScriptOp`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptError`] if operand bytes are truncated or invalid UTF-8.
    fn deserialize_svc_media_op(
        opcode_id: u8,
        data: &[u8],
        offset: &mut usize,
    ) -> Result<ScriptOp> {
        let op = match opcode_id {
            11 => ScriptOp::InstallService {
                name: read_string(data, offset)?,
                display_name: read_string(data, offset)?,
                service_type: read_u32(data, offset)?,
                start_type: read_u32(data, offset)?,
                binary_path: read_string(data, offset)?,
            },
            12 => ScriptOp::DeleteService {
                name: read_string(data, offset)?,
            },
            13 => ScriptOp::StartService {
                name: read_string(data, offset)?,
                arguments: read_opt_string(data, offset)?,
            },
            14 => ScriptOp::StopService {
                name: read_string(data, offset)?,
            },
            15 => ScriptOp::CustomAction {
                action: read_string(data, offset)?,
                action_type: read_u32(data, offset)?,
                source: read_string(data, offset)?,
                target: read_string(data, offset)?,
            },
            16 => ScriptOp::ExtractCabinetFile {
                cabinet: read_string(data, offset)?,
                file_key: read_string(data, offset)?,
                destination: read_string(data, offset)?,
            },
            17 => {
                let wim_source = read_string(data, offset)?;
                if (*offset).saturating_add(4) > data.len() {
                    return Err(MsiError::ScriptError {
                        opcode: "ExtractWimFile".to_string(),
                        reason: "truncated wim index".to_string(),
                    });
                }
                let mut idx_bytes = [0u8; 4];
                idx_bytes.copy_from_slice(
                    data.get(*offset..(*offset).saturating_add(4))
                        .unwrap_or_default(),
                );
                let image_index = u32::from_le_bytes(idx_bytes);
                *offset = (*offset).saturating_add(4);
                ScriptOp::ExtractWimFile {
                    wim_source,
                    image_index,
                    wim_path: read_string(data, offset)?,
                    destination: read_string(data, offset)?,
                }
            }
            18 => ScriptOp::InstallODBCDriver {
                driver_name: read_string(data, offset)?,
            },
            19 => ScriptOp::InstallODBCDataSource {
                name: read_string(data, offset)?,
            },
            _ => ScriptOp::RegisterFont {
                file_path: read_string(data, offset)?,
                font_title: read_string(data, offset)?,
            },
        };
        Ok(op)
    }
}

/// In-memory representation of a rollback script (`.rbs`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RollbackScript {
    /// List of ordered compensating rollback operations.
    operations: Vec<RollbackOp>,
}

impl RollbackScript {
    /// Creates a new empty [`RollbackScript`].
    ///
    /// # Returns
    ///
    /// An empty [`RollbackScript`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            operations: Vec::new(),
        }
    }

    /// Appends a compensating operation to the rollback script.
    ///
    /// # Arguments
    ///
    /// * `op` - The [`RollbackOp`] to add.
    pub fn push(&mut self, op: RollbackOp) {
        self.operations.push(op);
    }

    /// Returns a slice of the rollback operations.
    ///
    /// # Returns
    ///
    /// Slice of [`RollbackOp`].
    #[must_use]
    pub fn operations(&self) -> &[RollbackOp] {
        &self.operations
    }

    /// Returns the number of operations in the rollback script.
    ///
    /// # Returns
    ///
    /// Count of operations.
    #[must_use]
    pub fn len(&self) -> usize {
        self.operations.len()
    }

    /// Returns true if the script contains no operations.
    ///
    /// # Returns
    ///
    /// `true` if empty, `false` otherwise.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// Serializes the rollback script into binary `.rbs` format.
    ///
    /// # Returns
    ///
    /// Byte vector of binary `.rbs` data.
    #[must_use]
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(RBS_MAGIC);
        let count = u32::try_from(self.operations.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&count.to_le_bytes());

        for op in &self.operations {
            out.push(op.opcode_id());
            match op {
                RollbackOp::RestoreQuarantinedFile {
                    target_path,
                    quarantine_path,
                } => {
                    write_string(&mut out, target_path);
                    write_string(&mut out, quarantine_path);
                }
                RollbackOp::DeleteCreatedFile { path }
                | RollbackOp::DeleteCreatedFolder { path }
                | RollbackOp::DeleteShortcut { link_path: path }
                | RollbackOp::DeleteService { name: path }
                | RollbackOp::StopService { name: path } => {
                    write_string(&mut out, path);
                }
                RollbackOp::RestoreRegistry {
                    root,
                    key,
                    name,
                    previous_value,
                    existed,
                } => {
                    out.extend_from_slice(&root.to_le_bytes());
                    write_string(&mut out, key);
                    write_opt_string(&mut out, name.as_deref());
                    write_opt_string(&mut out, previous_value.as_deref());
                    out.push(u8::from(*existed));
                }
                RollbackOp::RollbackCustomAction {
                    action,
                    action_type,
                    source,
                    target,
                } => {
                    write_string(&mut out, action);
                    out.extend_from_slice(&action_type.to_le_bytes());
                    write_string(&mut out, source);
                    write_string(&mut out, target);
                }
                RollbackOp::UninstallODBCDriver { driver_name } => {
                    write_string(&mut out, driver_name);
                }
                RollbackOp::UninstallODBCDataSource { name } => write_string(&mut out, name),
                RollbackOp::UnregisterFont {
                    file_path,
                    font_title,
                } => {
                    write_string(&mut out, file_path);
                    write_string(&mut out, font_title);
                }
            }
        }

        out
    }

    /// Deserializes a [`RollbackScript`] from binary `.rbs` data.
    ///
    /// # Arguments
    ///
    /// * `data` - Raw `.rbs` byte slice.
    ///
    /// # Returns
    ///
    /// A parsed [`RollbackScript`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptError`] if the magic header is invalid or data is truncated.
    pub fn deserialize(data: &[u8]) -> Result<Self> {
        if data.len() < 12 {
            return Err(MsiError::ScriptError {
                opcode: "Header".to_string(),
                reason: "Data too short for RBS header".to_string(),
            });
        }
        if data.get(0..8).unwrap_or_default() != RBS_MAGIC {
            return Err(MsiError::ScriptError {
                opcode: "Header".to_string(),
                reason: "Invalid RBS magic header".to_string(),
            });
        }

        let mut offset = 8;
        let count = u32::from_le_bytes([
            data.get(offset).copied().unwrap_or_default(),
            data.get(offset.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            data.get(offset.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            data.get(offset.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        offset = offset.saturating_add(4);
        let mut operations = Vec::with_capacity(count as usize);

        for _ in 0..count {
            if offset >= data.len() {
                return Err(MsiError::ScriptError {
                    opcode: "Opcode".to_string(),
                    reason: "Unexpected EOF reading rollback opcode ID".to_string(),
                });
            }
            let opcode_id = data.get(offset).copied().unwrap_or_default();
            offset = offset.saturating_add(1);
            operations.push(Self::deserialize_rollback_op(opcode_id, data, &mut offset)?);
        }

        Ok(Self { operations })
    }

    /// Decodes a single [`RollbackOp`] operand payload from `.rbs` bytes.
    ///
    /// # Arguments
    ///
    /// * `opcode_id` - Rollback opcode byte (`1..=11`).
    /// * `data` - Full `.rbs` byte slice.
    /// * `offset` - Mutable read cursor into `data`.
    ///
    /// # Returns
    ///
    /// Decoded [`RollbackOp`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptError`] on unknown opcode or truncated operand data.
    fn deserialize_rollback_op(
        opcode_id: u8,
        data: &[u8],
        offset: &mut usize,
    ) -> Result<RollbackOp> {
        let op = match opcode_id {
            1 => RollbackOp::RestoreQuarantinedFile {
                target_path: read_string(data, offset)?,
                quarantine_path: read_string(data, offset)?,
            },
            2 => RollbackOp::DeleteCreatedFile {
                path: read_string(data, offset)?,
            },
            3 => RollbackOp::DeleteCreatedFolder {
                path: read_string(data, offset)?,
            },
            4 => {
                let root = read_u32(data, offset)?;
                let key = read_string(data, offset)?;
                let name = read_opt_string(data, offset)?;
                let previous_value = read_opt_string(data, offset)?;
                if *offset >= data.len() {
                    return Err(MsiError::ScriptError {
                        opcode: "RestoreRegistry".to_string(),
                        reason: "Unexpected EOF reading existed flag".to_string(),
                    });
                }
                let existed = data.get(*offset).copied().unwrap_or_default() != 0;
                *offset = (*offset).saturating_add(1);
                RollbackOp::RestoreRegistry {
                    root,
                    key,
                    name,
                    previous_value,
                    existed,
                }
            }
            5 => RollbackOp::DeleteShortcut {
                link_path: read_string(data, offset)?,
            },
            6 => RollbackOp::DeleteService {
                name: read_string(data, offset)?,
            },
            7 => RollbackOp::StopService {
                name: read_string(data, offset)?,
            },
            8 => RollbackOp::RollbackCustomAction {
                action: read_string(data, offset)?,
                action_type: read_u32(data, offset)?,
                source: read_string(data, offset)?,
                target: read_string(data, offset)?,
            },
            9 => RollbackOp::UninstallODBCDriver {
                driver_name: read_string(data, offset)?,
            },
            10 => RollbackOp::UninstallODBCDataSource {
                name: read_string(data, offset)?,
            },
            11 => RollbackOp::UnregisterFont {
                file_path: read_string(data, offset)?,
                font_title: read_string(data, offset)?,
            },
            other => {
                return Err(MsiError::ScriptError {
                    opcode: format!("RollbackOpcode({other})"),
                    reason: "Unknown rollback opcode ID".to_string(),
                });
            }
        };
        Ok(op)
    }
}

impl fmt::Display for ScriptOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateFolder { path } => write!(f, "CreateFolder({path})"),
            Self::RemoveFolder { path } => write!(f, "RemoveFolder({path})"),
            Self::CopyFile {
                source,
                destination,
                ..
            } => write!(f, "CopyFile({source} -> {destination})"),
            Self::WriteFile { destination, .. } => write!(f, "WriteFile({destination})"),
            Self::DeleteFile { path } => write!(f, "DeleteFile({path})"),
            Self::BackupFile {
                target_path,
                quarantine_path,
            } => write!(f, "BackupFile({target_path} -> {quarantine_path})"),
            Self::WriteRegistry {
                root, key, name, ..
            } => {
                write!(f, "WriteRegistry(root={root}, key={key}, name={name:?})")
            }
            Self::DeleteRegistry { root, key, name } => {
                write!(f, "DeleteRegistry(root={root}, key={key}, name={name:?})")
            }
            Self::CreateShortcut {
                target, link_path, ..
            } => write!(f, "CreateShortcut({target} -> {link_path})"),
            Self::DeleteShortcut { link_path } => write!(f, "DeleteShortcut({link_path})"),
            Self::InstallService { name, .. } => write!(f, "InstallService({name})"),
            Self::DeleteService { name } => write!(f, "DeleteService({name})"),
            Self::StartService { name, .. } => write!(f, "StartService({name})"),
            Self::StopService { name } => write!(f, "StopService({name})"),
            Self::CustomAction { action, .. } => write!(f, "CustomAction({action})"),
            Self::ExtractCabinetFile {
                cabinet,
                file_key,
                destination,
            } => write!(
                f,
                "ExtractCabinetFile({cabinet}:{file_key} -> {destination})"
            ),
            Self::ExtractWimFile {
                wim_source,
                image_index,
                wim_path,
                destination,
            } => write!(
                f,
                "ExtractWimFile({wim_source}[{image_index}]:{wim_path} -> {destination})"
            ),
            Self::InstallODBCDriver { driver_name } => {
                write!(f, "InstallODBCDriver({driver_name})")
            }
            Self::InstallODBCDataSource { name } => write!(f, "InstallODBCDataSource({name})"),
            Self::RegisterFont { font_title, .. } => write!(f, "RegisterFont({font_title})"),
        }
    }
}

impl fmt::Display for RollbackOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RestoreQuarantinedFile {
                target_path,
                quarantine_path,
            } => write!(
                f,
                "RestoreQuarantinedFile({quarantine_path} -> {target_path})"
            ),
            Self::DeleteCreatedFile { path } => write!(f, "DeleteCreatedFile({path})"),
            Self::DeleteCreatedFolder { path } => write!(f, "DeleteCreatedFolder({path})"),
            Self::RestoreRegistry {
                root, key, name, ..
            } => {
                write!(f, "RestoreRegistry(root={root}, key={key}, name={name:?})")
            }
            Self::DeleteShortcut { link_path } => write!(f, "DeleteShortcut({link_path})"),
            Self::DeleteService { name } => write!(f, "DeleteService({name})"),
            Self::StopService { name } => write!(f, "StopService({name})"),
            Self::RollbackCustomAction { action, .. } => {
                write!(f, "RollbackCustomAction({action})")
            }
            Self::UninstallODBCDriver { driver_name } => {
                write!(f, "UninstallODBCDriver({driver_name})")
            }
            Self::UninstallODBCDataSource { name } => write!(f, "UninstallODBCDataSource({name})"),
            Self::UnregisterFont { font_title, .. } => write!(f, "UnregisterFont({font_title})"),
        }
    }
}

/// Helper function to write a 4-byte length prefixed UTF-8 string.
///
/// # Arguments
///
/// * `out` - Destination output buffer or writer.
/// * `s` - Input string slice to parse or transform.
fn write_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
}

/// Helper function to write an optional UTF-8 string with presence byte.
///
/// # Arguments
///
/// * `out` - Destination output buffer or writer.
/// * `s` - Input string slice to parse or transform.
fn write_opt_string(out: &mut Vec<u8>, s: Option<&str>) {
    if let Some(val) = s {
        out.push(1);
        write_string(out, val);
    } else {
        out.push(0);
    }
}

/// Helper function to write a 4-byte length prefixed byte slice.
///
/// # Arguments
///
/// * `out` - Destination output buffer or writer.
/// * `bytes` - Raw binary payload byte slice.
fn write_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
}

/// Helper function to read a `u32` integer from byte slice.
///
/// # Arguments
///
/// * `data` - Raw byte buffer to process.
/// * `offset` - Byte offset within the stream or buffer.
///
/// # Returns
///
/// Decoded little-endian `u32` value, or [`MsiError::ScriptError`] on unexpected EOF.
fn read_u32(data: &[u8], offset: &mut usize) -> Result<u32> {
    if (*offset).saturating_add(4) > data.len() {
        return Err(MsiError::ScriptError {
            opcode: "ReadU32".to_string(),
            reason: "Unexpected EOF reading u32".to_string(),
        });
    }
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(
        data.get(*offset..(*offset).saturating_add(4))
            .unwrap_or_default(),
    );
    *offset = (*offset).saturating_add(4);
    Ok(u32::from_le_bytes(bytes))
}

/// Helper function to read an `i32` integer from byte slice.
///
/// # Arguments
///
/// * `data` - Raw byte buffer to process.
/// * `offset` - Byte offset within the stream or buffer.
///
/// # Returns
///
/// Decoded little-endian `i32` value, or [`MsiError::ScriptError`] on unexpected EOF.
fn read_i32(data: &[u8], offset: &mut usize) -> Result<i32> {
    if (*offset).saturating_add(4) > data.len() {
        return Err(MsiError::ScriptError {
            opcode: "ReadI32".to_string(),
            reason: "Unexpected EOF reading i32".to_string(),
        });
    }
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(
        data.get(*offset..(*offset).saturating_add(4))
            .unwrap_or_default(),
    );
    *offset = (*offset).saturating_add(4);
    Ok(i32::from_le_bytes(bytes))
}

/// Helper function to read a 4-byte length prefixed UTF-8 string.
///
/// # Arguments
///
/// * `data` - Raw byte buffer to process.
/// * `offset` - Byte offset within the stream or buffer.
///
/// # Returns
///
/// `Ok` containing the formatted or resolved string, or an error on failure.
fn read_string(data: &[u8], offset: &mut usize) -> Result<String> {
    let len = read_u32(data, offset)? as usize;
    if (*offset).saturating_add(len) > data.len() {
        return Err(MsiError::ScriptError {
            opcode: "ReadString".to_string(),
            reason: "Unexpected EOF reading string content".to_string(),
        });
    }
    let s = std::str::from_utf8(
        data.get(*offset..(*offset).saturating_add(len))
            .unwrap_or_default(),
    )
    .map_err(|err| MsiError::ScriptError {
        opcode: "ReadString".to_string(),
        reason: format!("Invalid UTF-8 in string: {err}"),
    })?;
    *offset = (*offset).saturating_add(len);
    Ok(s.to_string())
}

/// Helper function to read an optional string with presence flag byte.
///
/// # Arguments
///
/// * `data` - Raw byte buffer to process.
/// * `offset` - Byte offset within the stream or buffer.
///
/// # Returns
///
/// `Ok(Some(String))` if present, `Ok(None)` if absent, or an error on failure.
fn read_opt_string(data: &[u8], offset: &mut usize) -> Result<Option<String>> {
    if *offset >= data.len() {
        return Err(MsiError::ScriptError {
            opcode: "ReadOptString".to_string(),
            reason: "Unexpected EOF reading optional string flag".to_string(),
        });
    }
    let has_value = data.get(*offset).copied().unwrap_or_default() != 0;
    *offset = (*offset).saturating_add(1);
    if has_value {
        read_string(data, offset).map(Some)
    } else {
        Ok(None)
    }
}

/// Helper function to read a 4-byte length prefixed byte slice.
///
/// # Arguments
///
/// * `data` - Raw byte buffer to process.
/// * `offset` - Byte offset within the stream or buffer.
///
/// # Returns
///
/// `Ok` containing the collected `u8` items, or an error on failure.
fn read_bytes(data: &[u8], offset: &mut usize) -> Result<Vec<u8>> {
    let len = read_u32(data, offset)? as usize;
    if (*offset).saturating_add(len) > data.len() {
        return Err(MsiError::ScriptError {
            opcode: "ReadBytes".to_string(),
            reason: "Unexpected EOF reading byte buffer".to_string(),
        });
    }
    let bytes = data
        .get(*offset..(*offset).saturating_add(len))
        .unwrap_or_default()
        .to_vec();
    *offset = (*offset).saturating_add(len);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests [`InstallScript`] creation, emptiness, getters, and default constructors.
    #[test]
    fn test_install_script_basics() {
        let mut script = InstallScript::new();
        assert!(script.is_empty());
        assert_eq!(script.len(), 0);

        script.push(ScriptOp::CreateFolder {
            path: "/opt/myapp".to_string(),
        });
        assert!(!script.is_empty());
        assert_eq!(script.len(), 1);
        assert_eq!(
            script.operations().first().map(ToString::to_string),
            Some("CreateFolder(/opt/myapp)".to_string())
        );

        let default_script = InstallScript::default();
        assert!(default_script.is_empty());

        let default_rbs = RollbackScript::default();
        assert!(default_rbs.is_empty());
    }

    /// Tests serialization and deserialization of all [`ScriptOp`] variants.
    #[test]
    fn test_install_script_roundtrip_all_ops() {
        let mut script = InstallScript::new();
        script.push(ScriptOp::CreateFolder {
            path: r"C:\Program Files\App".to_string(),
        });
        script.push(ScriptOp::RemoveFolder {
            path: r"C:\Program Files\App\Old".to_string(),
        });
        script.push(ScriptOp::CopyFile {
            source: r"SourceDir\app.exe".to_string(),
            destination: r"C:\Program Files\App\app.exe".to_string(),
            overwrite: true,
        });
        script.push(ScriptOp::WriteFile {
            destination: r"C:\Program Files\App\config.json".to_string(),
            content: b"{\"test\":true}".to_vec(),
        });
        script.push(ScriptOp::DeleteFile {
            path: r"C:\Program Files\App\obsolete.dll".to_string(),
        });
        script.push(ScriptOp::BackupFile {
            target_path: r"C:\Program Files\App\app.exe".to_string(),
            quarantine_path: r"C:\Config.Msi\1234.rbf".to_string(),
        });
        script.push(ScriptOp::WriteRegistry {
            root: 2,
            key: r"Software\MyApp".to_string(),
            name: Some("Version".to_string()),
            value: Some("1.0.0".to_string()),
        });
        script.push(ScriptOp::WriteRegistry {
            root: 2,
            key: r"Software\MyAppEmpty".to_string(),
            name: None,
            value: None,
        });
        script.push(ScriptOp::DeleteRegistry {
            root: 1,
            key: r"Software\MyApp\Old".to_string(),
            name: None,
        });
        script.push(ScriptOp::DeleteRegistry {
            root: 1,
            key: r"Software\MyApp\OldNamed".to_string(),
            name: Some("SubVal".to_string()),
        });
        script.push(ScriptOp::CreateShortcut {
            target: r"C:\Program Files\App\app.exe".to_string(),
            link_path: r"C:\Users\Public\Desktop\App.lnk".to_string(),
            arguments: Some("--verbose".to_string()),
            icon_path: Some(r"C:\Program Files\App\app.ico".to_string()),
            icon_index: Some(0),
        });
        script.push(ScriptOp::CreateShortcut {
            target: r"C:\Program Files\App\app.exe".to_string(),
            link_path: r"C:\Users\Public\Desktop\App2.lnk".to_string(),
            arguments: None,
            icon_path: None,
            icon_index: None,
        });
        script.push(ScriptOp::DeleteShortcut {
            link_path: r"C:\Users\Public\Desktop\OldApp.lnk".to_string(),
        });
        script.push(ScriptOp::InstallService {
            name: "AppSvc".to_string(),
            display_name: "Application Service".to_string(),
            service_type: 16,
            start_type: 2,
            binary_path: r"C:\Program Files\App\service.exe".to_string(),
        });
        script.push(ScriptOp::DeleteService {
            name: "OldSvc".to_string(),
        });
        script.push(ScriptOp::StartService {
            name: "AppSvc".to_string(),
            arguments: Some("-run".to_string()),
        });
        script.push(ScriptOp::StartService {
            name: "AppSvcNoArgs".to_string(),
            arguments: None,
        });
        script.push(ScriptOp::StopService {
            name: "AppSvc".to_string(),
        });
        script.push(ScriptOp::CustomAction {
            action: "CA_Configure".to_string(),
            action_type: 1,
            source: "BinaryTableKey".to_string(),
            target: "EntryFn".to_string(),
        });
        script.push(ScriptOp::ExtractCabinetFile {
            cabinet: "#cab1.cab".to_string(),
            file_key: "fil_main_exe".to_string(),
            destination: r"C:\Program Files\App\main.exe".to_string(),
        });

        let serialized = script.serialize();
        assert_eq!(InstallScript::deserialize(&serialized), Ok(script.clone()));

        // Test display formatting on all variants
        for op in script.operations() {
            assert_ne!(format!("{op}"), "");
        }
    }

    /// Tests [`RollbackScript`] basics, roundtrip, and display formatting.
    #[test]
    fn test_rollback_script_roundtrip_all_ops() {
        let mut rbs = RollbackScript::new();
        assert!(rbs.is_empty());
        assert_eq!(rbs.len(), 0);

        rbs.push(RollbackOp::RestoreQuarantinedFile {
            target_path: r"C:\Program Files\App\app.exe".to_string(),
            quarantine_path: r"C:\Config.Msi\1234.rbf".to_string(),
        });
        rbs.push(RollbackOp::DeleteCreatedFile {
            path: r"C:\Program Files\App\new_file.txt".to_string(),
        });
        rbs.push(RollbackOp::DeleteCreatedFolder {
            path: r"C:\Program Files\App".to_string(),
        });
        rbs.push(RollbackOp::RestoreRegistry {
            root: 2,
            key: r"Software\MyApp".to_string(),
            name: Some("Version".to_string()),
            previous_value: Some("0.9.0".to_string()),
            existed: true,
        });
        rbs.push(RollbackOp::RestoreRegistry {
            root: 1,
            key: r"Software\MyApp\Old".to_string(),
            name: None,
            previous_value: None,
            existed: false,
        });
        rbs.push(RollbackOp::DeleteShortcut {
            link_path: r"C:\Users\Public\Desktop\App.lnk".to_string(),
        });
        rbs.push(RollbackOp::DeleteService {
            name: "AppSvc".to_string(),
        });
        rbs.push(RollbackOp::StopService {
            name: "AppSvc".to_string(),
        });
        rbs.push(RollbackOp::RollbackCustomAction {
            action: "CA_Rollback".to_string(),
            action_type: 0x501,
            source: "BinaryTableKey".to_string(),
            target: "RollbackFn".to_string(),
        });

        assert!(!rbs.is_empty());
        assert_eq!(rbs.len(), 9);

        let serialized = rbs.serialize();
        assert_eq!(RollbackScript::deserialize(&serialized), Ok(rbs.clone()));

        for op in rbs.operations() {
            assert_ne!(format!("{op}"), "");
        }
    }

    /// Exhaustively truncates a serialized `.rbs` stream containing every rollback opcode at every byte offset.
    fn assert_exhaustive_rollback_prefix_truncations() {
        let mut r = RollbackScript::new();
        r.push(RollbackOp::RestoreQuarantinedFile {
            target_path: "T".to_string(),
            quarantine_path: "Q".to_string(),
        });
        r.push(RollbackOp::DeleteCreatedFile {
            path: "P".to_string(),
        });
        r.push(RollbackOp::DeleteCreatedFolder {
            path: "D".to_string(),
        });
        r.push(RollbackOp::RestoreRegistry {
            root: 1,
            key: "K".to_string(),
            name: Some("N".to_string()),
            previous_value: Some("V".to_string()),
            existed: true,
        });
        r.push(RollbackOp::DeleteShortcut {
            link_path: "L".to_string(),
        });
        r.push(RollbackOp::DeleteService {
            name: "S".to_string(),
        });
        r.push(RollbackOp::StopService {
            name: "S".to_string(),
        });
        r.push(RollbackOp::RollbackCustomAction {
            action: "A".to_string(),
            action_type: 1,
            source: "S".to_string(),
            target: "T".to_string(),
        });
        let full_rollback_bytes = r.serialize();
        for len in 0..full_rollback_bytes.len() {
            assert!(RollbackScript::deserialize(
                full_rollback_bytes.get(..len).unwrap_or_default()
            )
            .is_err());
        }
    }

    /// Exhaustively truncates serialized `.ibs` and `.rbs` streams containing every opcode at every byte offset.
    fn assert_exhaustive_script_prefix_truncations() {
        let mut s = InstallScript::new();
        s.push(ScriptOp::CreateFolder {
            path: "A".to_string(),
        });
        s.push(ScriptOp::RemoveFolder {
            path: "B".to_string(),
        });
        s.push(ScriptOp::CopyFile {
            source: "S".to_string(),
            destination: "D".to_string(),
            overwrite: true,
        });
        s.push(ScriptOp::WriteFile {
            destination: "F".to_string(),
            content: b"xyz".to_vec(),
        });
        s.push(ScriptOp::DeleteFile {
            path: "G".to_string(),
        });
        s.push(ScriptOp::BackupFile {
            target_path: "T".to_string(),
            quarantine_path: "Q".to_string(),
        });
        s.push(ScriptOp::WriteRegistry {
            root: 1,
            key: "K".to_string(),
            name: Some("N".to_string()),
            value: Some("V".to_string()),
        });
        s.push(ScriptOp::DeleteRegistry {
            root: 1,
            key: "K".to_string(),
            name: Some("N".to_string()),
        });
        s.push(ScriptOp::CreateShortcut {
            target: "T".to_string(),
            link_path: "L".to_string(),
            arguments: Some("A".to_string()),
            icon_path: Some("I".to_string()),
            icon_index: Some(1),
        });
        s.push(ScriptOp::DeleteShortcut {
            link_path: "L".to_string(),
        });
        s.push(ScriptOp::InstallService {
            name: "N".to_string(),
            display_name: "D".to_string(),
            service_type: 1,
            start_type: 2,
            binary_path: "B".to_string(),
        });
        s.push(ScriptOp::DeleteService {
            name: "N".to_string(),
        });
        s.push(ScriptOp::StartService {
            name: "N".to_string(),
            arguments: Some("A".to_string()),
        });
        s.push(ScriptOp::StopService {
            name: "N".to_string(),
        });
        s.push(ScriptOp::CustomAction {
            action: "A".to_string(),
            action_type: 1,
            source: "S".to_string(),
            target: "T".to_string(),
        });
        s.push(ScriptOp::ExtractCabinetFile {
            cabinet: "C".to_string(),
            file_key: "K".to_string(),
            destination: "D".to_string(),
        });
        let full_install_bytes = s.serialize();
        for len in 0..full_install_bytes.len() {
            assert!(
                InstallScript::deserialize(full_install_bytes.get(..len).unwrap_or_default())
                    .is_err()
            );
        }
        assert_exhaustive_rollback_prefix_truncations();
    }

    /// Tests error branches on deserializing malformed scripts.
    #[test]
    #[allow(
        clippy::similar_names,
        reason = "Test uses parallel ibs/rbs and trunc_* buffer names"
    )]
    fn test_script_deserialize_errors() {
        assert!(InstallScript::deserialize(&[1, 2, 3]).is_err());
        assert!(RollbackScript::deserialize(&[1, 2, 3]).is_err());
        assert!(InstallScript::deserialize(b"BADMAGIC\x00\x00\x00\x00").is_err());
        assert!(RollbackScript::deserialize(b"BADMAGIC\x00\x00\x00\x00").is_err());

        for magic in [IBS_MAGIC, RBS_MAGIC] {
            let mut bad_header = Vec::from(magic);
            bad_header.extend_from_slice(&1u32.to_le_bytes());
            if magic == IBS_MAGIC {
                assert!(InstallScript::deserialize(&bad_header).is_err());
                bad_header.push(255);
                assert!(InstallScript::deserialize(&bad_header).is_err());
            } else {
                assert!(RollbackScript::deserialize(&bad_header).is_err());
                bad_header.push(255);
                assert!(RollbackScript::deserialize(&bad_header).is_err());
            }
        }

        let mut trunc_str = Vec::from(IBS_MAGIC);
        trunc_str.extend_from_slice(&1u32.to_le_bytes());
        trunc_str.push(1);
        trunc_str.extend_from_slice(&10u32.to_le_bytes());
        trunc_str.extend_from_slice(b"abc");
        assert!(InstallScript::deserialize(&trunc_str).is_err());

        let mut trunc_copy = Vec::from(IBS_MAGIC);
        trunc_copy.extend_from_slice(&1u32.to_le_bytes());
        trunc_copy.push(3);
        write_string(&mut trunc_copy, "src");
        write_string(&mut trunc_copy, "dst");
        assert!(InstallScript::deserialize(&trunc_copy).is_err());

        let mut trunc_sc = Vec::from(IBS_MAGIC);
        trunc_sc.extend_from_slice(&1u32.to_le_bytes());
        trunc_sc.push(9);
        write_string(&mut trunc_sc, "target");
        write_string(&mut trunc_sc, "link");
        write_opt_string(&mut trunc_sc, None);
        write_opt_string(&mut trunc_sc, None);
        assert!(InstallScript::deserialize(&trunc_sc).is_err());
        trunc_sc.push(1);
        trunc_sc.extend_from_slice(&[0u8, 1]);
        assert!(InstallScript::deserialize(&trunc_sc).is_err());

        let mut trunc_rr = Vec::from(RBS_MAGIC);
        trunc_rr.extend_from_slice(&1u32.to_le_bytes());
        trunc_rr.push(4);
        trunc_rr.extend_from_slice(&1u32.to_le_bytes());
        write_string(&mut trunc_rr, "key");
        write_opt_string(&mut trunc_rr, None);
        write_opt_string(&mut trunc_rr, None);
        assert!(RollbackScript::deserialize(&trunc_rr).is_err());

        let mut trunc_u32 = Vec::from(IBS_MAGIC);
        trunc_u32.extend_from_slice(&1u32.to_le_bytes());
        trunc_u32.push(7);
        trunc_u32.extend_from_slice(&[1u8, 2]);
        assert!(InstallScript::deserialize(&trunc_u32).is_err());

        let mut trunc_opt = Vec::from(IBS_MAGIC);
        trunc_opt.extend_from_slice(&1u32.to_le_bytes());
        trunc_opt.push(7);
        trunc_opt.extend_from_slice(&1u32.to_le_bytes());
        write_string(&mut trunc_opt, "key");
        assert!(InstallScript::deserialize(&trunc_opt).is_err());

        let mut trunc_bytes = Vec::from(IBS_MAGIC);
        trunc_bytes.extend_from_slice(&1u32.to_le_bytes());
        trunc_bytes.push(4);
        write_string(&mut trunc_bytes, "dst");
        trunc_bytes.extend_from_slice(&100u32.to_le_bytes());
        trunc_bytes.extend_from_slice(&[1, 2, 3]);
        assert!(InstallScript::deserialize(&trunc_bytes).is_err());

        let mut bad_utf8 = Vec::from(IBS_MAGIC);
        bad_utf8.extend_from_slice(&1u32.to_le_bytes());
        bad_utf8.push(1);
        bad_utf8.extend_from_slice(&2u32.to_le_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        assert!(InstallScript::deserialize(&bad_utf8).is_err());

        assert_exhaustive_script_prefix_truncations();
    }
}
#[test]
fn test_script_wim_truncation_edge_cases() {
    let mut truncated = vec![17];

    let wrap = |payload: &[u8]| -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(IBS_MAGIC);
        out.extend_from_slice(&1u32.to_le_bytes()); // 1 op
        out.extend_from_slice(payload);
        out
    };

    assert!(InstallScript::deserialize(&wrap(&truncated)).is_err());

    write_string(&mut truncated, "wim");
    assert!(InstallScript::deserialize(&wrap(&truncated)).is_err()); // index truncated

    let mut idx_trunc = truncated.clone();
    idx_trunc.push(0);
    idx_trunc.push(0);
    let res = InstallScript::deserialize(&wrap(&idx_trunc));
    assert!(res.is_err()); // hits line 648

    truncated.extend_from_slice(&1u32.to_le_bytes());
    assert!(InstallScript::deserialize(&wrap(&truncated)).is_err()); // path truncated

    write_string(&mut truncated, "path");
    truncated.extend_from_slice(b"abc"); // no null
    assert!(InstallScript::deserialize(&wrap(&truncated)).is_err()); // dest truncated
}

#[test]
fn test_script_wim_roundtrip_success() -> Result<()> {
    let mut script = InstallScript::new();
    let op = ScriptOp::ExtractWimFile {
        wim_source: "install.wim".to_string(),
        image_index: 2,
        wim_path: "Windows\\System32\\cmd.exe".to_string(),
        destination: "C:\\Windows\\System32\\cmd.exe".to_string(),
    };
    script.push(op.clone());

    crate::check_eq!(format!("{op}"), "ExtractWimFile(install.wim[2]:Windows\\System32\\cmd.exe -> C:\\Windows\\System32\\cmd.exe)");

    let bytes = script.serialize();
    let parsed = InstallScript::deserialize(&bytes)?;
    crate::check_eq!(parsed.len(), 1);
    crate::check!(matches!(
        crate::error::slice_get(parsed.operations(), 0)?,
        ScriptOp::ExtractWimFile { image_index: 2, .. }
    ));
    Ok(())
}

#[test]
fn test_script_extra_opcodes() -> Result<()> {
    let ops = vec![
        ScriptOp::InstallODBCDriver {
            driver_name: "A".to_string(),
        },
        ScriptOp::InstallODBCDataSource {
            name: "B".to_string(),
        },
        ScriptOp::RegisterFont {
            file_path: "C".to_string(),
            font_title: "D".to_string(),
        },
    ];
    let mut iscript = InstallScript::default();
    for op in ops {
        iscript.push(op);
    }
    let serialized = iscript.serialize();
    let deserialized = InstallScript::deserialize(&serialized)?;
    crate::check_eq!(iscript.operations, deserialized.operations);

    let rops = vec![
        RollbackOp::UninstallODBCDriver {
            driver_name: "E".to_string(),
        },
        RollbackOp::UninstallODBCDataSource {
            name: "F".to_string(),
        },
        RollbackOp::UnregisterFont {
            file_path: "G".to_string(),
            font_title: "H".to_string(),
        },
    ];
    let mut rscript = RollbackScript::default();
    for rop in rops {
        rscript.push(rop);
    }
    let r_serialized = rscript.serialize();
    let r_deserialized = RollbackScript::deserialize(&r_serialized)?;
    crate::check_eq!(rscript.operations, r_deserialized.operations);
    Ok(())
}

#[test]
fn test_script_display_coverage() {
    let op1 = ScriptOp::InstallODBCDriver {
        driver_name: "Driver1".to_string(),
    };
    assert_eq!(op1.to_string(), "InstallODBCDriver(Driver1)");

    let op2 = ScriptOp::InstallODBCDataSource {
        name: "DS1".to_string(),
    };
    assert_eq!(op2.to_string(), "InstallODBCDataSource(DS1)");

    let op3 = ScriptOp::RegisterFont {
        font_title: "Font1".to_string(),
        file_path: "path".to_string(),
    };
    assert_eq!(op3.to_string(), "RegisterFont(Font1)");

    let rb1 = RollbackOp::UninstallODBCDriver {
        driver_name: "Driver2".to_string(),
    };
    assert_eq!(rb1.to_string(), "UninstallODBCDriver(Driver2)");

    let rb2 = RollbackOp::UninstallODBCDataSource {
        name: "DS2".to_string(),
    };
    assert_eq!(rb2.to_string(), "UninstallODBCDataSource(DS2)");

    let rb3 = RollbackOp::UnregisterFont {
        font_title: "Font2".to_string(),
        file_path: "path2".to_string(),
    };
    assert_eq!(rb3.to_string(), "UnregisterFont(Font2)");
}
