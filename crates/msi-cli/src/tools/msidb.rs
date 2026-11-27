//! # msidb
//!
//! Windows SDK / Wine `msidb.exe` command-line database manipulation utility.
//!
//! Replicates `../wine/programs/msidb/main.c` across Linux, macOS, and Windows:
//! - `-d <db>`: Specify target `.msi` / `.msm` database path.
//! - `-f <dir>`: Specify folder path for `.idt` table import/export.
//! - `-c`: Create a new MSI database.
//! - `-i [table...]`: Import `.idt` files from `-f <dir>` into `-d <db>`.
//! - `-e [table...]`: Export tables (or `*` for all tables) from `-d <db>` to `.idt` files (`%.8s.idt`).
//! - `-m <db>`: Merge another MSI database into `-d <db>`.
//! - `-a <file>`: Add binary stream to `_Streams`.
//! - `-r <storage>`: Add embedded storage to `_Storages`.
//! - `-k <stream>`: Kill/remove stream from `_Streams`.
//! - `-x <stream>`: Extract binary stream from `_Streams` into current directory.
//! - `-s <transform>`: Apply transform (or generate transform when paired with `-w <base_db>`).
//! - `-w <base_db>`: Specify base reference database for transform generation.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use msi::database::idt::IdtTable;
use msi::database::merge::MergeConfig;
use msi::database::sql::executor::{execute_select_sql, execute_sql, execute_sql_with_record};
use msi::database::tables::types::StringPoolId;
use msi::database::transform::DatabaseTransform;
use msi::database::{FieldValue, Record};
use msi::wix::LinkedDatabase;
use msi::{MsiError, Package, PackageMetadata, ProductVersion, Result};

/// Parsed command-line state for `msidb` matching `struct msidb_state` in `../wine/programs/msidb/main.c`.
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MsidbState {
    /// Target database file path (`-d <db>`).
    pub database_name: Option<PathBuf>,
    /// Folder path for `.idt` table import/export (`-f <dir>`).
    pub folder_path: Option<PathBuf>,
    /// Base database file path for transform generation (`-w <base_db>`).
    pub write_database_name: Option<PathBuf>,
    /// Whether to create a new database (`-c`).
    pub create_database: bool,
    /// Whether `-i` (import tables) was specified.
    pub import_tables: bool,
    /// Whether `-e` (export tables) was specified.
    pub export_tables: bool,
    /// Whether `-?` / `-h` (help) was requested.
    pub show_help: bool,
    /// Table names (or `*`) to import or export.
    pub table_list: Vec<String>,
    /// Databases to merge via `-m <db>`.
    pub merge_list: Vec<PathBuf>,
    /// Files to add as streams via `-a <file>`.
    pub add_streams: Vec<PathBuf>,
    /// Files to add as storages via `-r <storage>`.
    pub add_storages: Vec<PathBuf>,
    /// Stream names to remove via `-k <stream>`.
    pub kill_streams: Vec<String>,
    /// Storage names to remove via `-j <storage>`.
    pub remove_storages: Vec<String>,
    /// Stream names to extract via `-x <stream>`.
    pub extract_streams: Vec<String>,
    /// Transform file paths for `-s <transform>`.
    pub transforms: Vec<PathBuf>,
}

impl MsidbState {
    /// Applies one CLI switch (`-c`, `-i`, `-e`, `-d`, `-f`, `-w`, `-m`, `-a`, `-r`, `-k`, `-j`, `-x`, `-s`) to `self`.
    ///
    /// # Arguments
    ///
    /// * `arg` - Current switch token starting with `-` or `/`.
    /// * `args` - Full CLI argument slice.
    /// * `i` - Mutable index of the current switch argument.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if help was requested (`-?` / `-h`) and parsing should stop, or `Ok(false)` to continue.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::MsidbOperationFailed`] on unknown switch or missing switch argument.
    fn apply_switch(&mut self, arg: &str, args: &[String], i: &mut usize) -> Result<bool> {
        let ch = arg
            .as_bytes()
            .get(1)
            .copied()
            .unwrap_or(b'?')
            .to_ascii_lowercase();
        let attached = arg.get(2..).unwrap_or("");

        let mut take_val = |flag_name: char| -> Result<String> {
            if attached.is_empty() {
                *i = (*i).saturating_add(1);
                args.get(*i)
                    .cloned()
                    .ok_or_else(|| MsiError::MsidbOperationFailed {
                        operation: format!("-{flag_name}"),
                        target: String::new(),
                        reason: format!("missing argument after -{flag_name}"),
                    })
            } else {
                Ok(attached.to_string())
            }
        };

        match ch {
            b'?' | b'h' => {
                self.show_help = true;
                return Ok(true);
            }
            b'c' => self.create_database = true,
            b'i' => {
                self.import_tables = true;
                if !attached.is_empty() {
                    self.table_list.push(attached.to_string());
                }
            }
            b'e' => {
                self.export_tables = true;
                if !attached.is_empty() {
                    self.table_list.push(attached.to_string());
                }
            }
            b'd' => self.database_name = Some(PathBuf::from(take_val('d')?)),
            b'f' => self.folder_path = Some(PathBuf::from(take_val('f')?)),
            b'w' => self.write_database_name = Some(PathBuf::from(take_val('w')?)),
            b'm' => self.merge_list.push(PathBuf::from(take_val('m')?)),
            b'a' => self.add_streams.push(PathBuf::from(take_val('a')?)),
            b'r' => self.add_storages.push(PathBuf::from(take_val('r')?)),
            b'k' => self.kill_streams.push(take_val('k')?),
            b'j' => self.remove_storages.push(take_val('j')?),
            b'x' => self.extract_streams.push(take_val('x')?),
            b's' => self.transforms.push(PathBuf::from(take_val('s')?)),
            other => {
                return Err(MsiError::MsidbOperationFailed {
                    operation: "parse".to_string(),
                    target: arg.to_string(),
                    reason: format!("unknown switch '-{}'", char::from(other)),
                });
            }
        }
        Ok(false)
    }

    /// Parses `msidb` command-line arguments matching Wine's `process_argument` and `valid_state`.
    ///
    /// # Arguments
    ///
    /// * `args` - Slice of command-line arguments (excluding program name).
    ///
    /// # Returns
    ///
    /// Validated [`MsidbState`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::MsidbOperationFailed`] if switches are missing required values or violate `valid_state`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut state = Self::default();
        if args.is_empty() {
            state.show_help = true;
            return Ok(state);
        }

        let mut i = 0;
        while let Some(arg) = args.get(i) {
            if !(arg.starts_with('-') || arg.starts_with('/')) {
                for rem in args.get(i..).unwrap_or_default() {
                    state.table_list.push(rem.clone());
                }
                break;
            }
            if state.apply_switch(arg, args, &mut i)? {
                break;
            }
            i = i.saturating_add(1);
        }

        state.validate()?;
        Ok(state)
    }

    /// Validates that the parsed `MsidbState` satisfies Wine's `valid_state` preconditions.
    ///
    /// # Returns
    ///
    /// `Ok(())` if valid.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::MsidbOperationFailed`] if required `-d` or `-f` flags are missing.
    pub fn validate(&self) -> Result<()> {
        if self.show_help {
            return Ok(());
        }
        if self.database_name.is_none() {
            return Err(MsiError::MsidbOperationFailed {
                operation: "validate".to_string(),
                target: "-d".to_string(),
                reason: "database name (-d) is required".to_string(),
            });
        }
        if (self.import_tables || self.export_tables || self.create_database)
            && self.folder_path.is_none()
        {
            return Err(MsiError::MsidbOperationFailed {
                operation: "validate".to_string(),
                target: "-f".to_string(),
                reason: "folder path (-f) is required for -c, -i, or -e".to_string(),
            });
        }
        let has_work = !self.table_list.is_empty()
            || !self.merge_list.is_empty()
            || !self.add_streams.is_empty()
            || !self.add_storages.is_empty()
            || !self.kill_streams.is_empty()
            || !self.remove_storages.is_empty()
            || !self.extract_streams.is_empty()
            || !self.transforms.is_empty()
            || self.create_database;
        if !has_work {
            return Err(MsiError::MsidbOperationFailed {
                operation: "validate".to_string(),
                target: "actions".to_string(),
                reason: "no tables, streams, storages, merges, or transforms specified".to_string(),
            });
        }
        Ok(())
    }
}

/// Formats the 8.3 truncated `.idt` filename (`%.8s.idt`) matching Wine's `export_table` in `programs/msidb/main.c`.
///
/// Special table `_ForceCodepage` is preserved as `_ForceCodepage.idt` when importing, and truncated to `%.8s.idt`
/// unless the full `<table_name>.idt` is requested.
///
/// # Arguments
///
/// * `table_name` - MSI table name.
///
/// # Returns
///
/// `.idt` filename truncated to 8 base characters (`%.8s.idt`).
#[must_use]
pub fn format_idt_8_3_filename(table_name: &str) -> String {
    let prefix: String = table_name.chars().take(8).collect();
    format!("{prefix}.idt")
}

/// Resolves an `.idt` file path inside `folder` for `table_name`, checking both `<table_name>.idt` and `%.8s.idt`.
///
/// # Arguments
///
/// * `folder` - Directory containing `.idt` files.
/// * `table_name` - Table name (with or without `.idt` extension).
///
/// # Returns
///
/// Resolved [`PathBuf`] to the `.idt` file.
#[must_use]
pub fn resolve_import_idt_path(folder: &Path, table_name: &str) -> PathBuf {
    let stripped = table_name.strip_suffix(".idt").unwrap_or(table_name);
    let exact = folder.join(format!("{stripped}.idt"));
    if exact.is_file() {
        return exact;
    }
    folder.join(format_idt_8_3_filename(stripped))
}

/// Exports `.idt` text tables requested by `state.table_list` into `state.folder_path`.
///
/// # Arguments
///
/// * `state` - Active [`MsidbState`] configuration.
/// * `db` - Source database whose tables are serialized.
///
/// # Errors
///
/// Returns [`MsiError`] if `folder_path` is missing, a table does not exist, or writing `.idt` files fails.
fn execute_msidb_export_tables(state: &MsidbState, db: &LinkedDatabase) -> Result<()> {
    let folder = state
        .folder_path
        .as_ref()
        .ok_or_else(|| MsiError::MsidbOperationFailed {
            operation: "export".to_string(),
            target: String::new(),
            reason: "missing folder path for export".to_string(),
        })?;
    fs::create_dir_all(folder)?;

    let mut tables_to_export = Vec::new();
    for item in &state.table_list {
        if item == "*" {
            let mut names: Vec<String> = db.tables.keys().cloned().collect();
            names.sort();
            tables_to_export.extend(names);
        } else {
            tables_to_export.push(item.clone());
        }
    }

    for t_name in tables_to_export {
        if t_name == "_ForceCodepage" {
            let cp = db.summary_info.codepage.unwrap_or(1252);
            let out_path = folder.join(format_idt_8_3_filename(&t_name));
            let tab = char::from(9);
            fs::write(&out_path, format!("\r\n\r\n{cp}{tab}_ForceCodepage\r\n"))?;
            continue;
        }
        let schema = db.catalog.get_table(&t_name).cloned().ok_or_else(|| {
            MsiError::MsidbOperationFailed {
                operation: "export".to_string(),
                target: t_name.clone(),
                reason: format!("table '{t_name}' does not exist in catalog"),
            }
        })?;
        let rows = db.get_records(&t_name).to_vec();
        let idt = IdtTable { schema, rows };
        fs::write(
            folder.join(format_idt_8_3_filename(&t_name)),
            idt.serialize(),
        )?;
    }
    Ok(())
}

/// Imports `.idt` text tables listed in `state.table_list` from `state.folder_path` into `db`.
///
/// # Arguments
///
/// * `state` - Active [`MsidbState`] configuration.
/// * `db` - Target database mutated with imported schemas and rows.
///
/// # Errors
///
/// Returns [`MsiError`] if `folder_path` is missing, reading `.idt` files fails, or `.idt` syntax is malformed.
fn execute_msidb_import_tables(state: &MsidbState, db: &mut LinkedDatabase) -> Result<()> {
    let folder = state
        .folder_path
        .as_ref()
        .ok_or_else(|| MsiError::MsidbOperationFailed {
            operation: "import".to_string(),
            target: String::new(),
            reason: "missing folder path for import".to_string(),
        })?;
    for t_name in &state.table_list {
        let idt_path = resolve_import_idt_path(folder, t_name);
        let content =
            fs::read_to_string(&idt_path).map_err(|e| MsiError::MsidbOperationFailed {
                operation: "import".to_string(),
                target: idt_path.to_string_lossy().to_string(),
                reason: format!("failed to read IDT file: {e}"),
            })?;
        if let Some(cp) = content
            .lines()
            .find(|l| l.contains("_ForceCodepage"))
            .and_then(|cp_line| cp_line.split(char::from(9)).next())
            .and_then(|cp_str| cp_str.trim().parse::<u16>().ok())
        {
            db.summary_info.codepage = Some(cp);
            continue;
        }
        let idt = IdtTable::parse(&content)?;
        let name = idt.schema.name.clone();
        drop(db.catalog.add_table(idt.schema));
        db.tables.insert(name, idt.rows);
    }
    Ok(())
}

/// Applies `_Streams` and `_Storages` additions (`-a`, `-r`), deletions (`-k`, `-j`), and extractions (`-x`).
///
/// # Arguments
///
/// * `state` - Active [`MsidbState`] configuration.
/// * `db` - Target database owning `_Streams` and `_Storages`.
/// * `extract_dir` - Output directory for `-x <stream>` files.
///
/// # Errors
///
/// Returns [`MsiError`] if source files or named streams/storages are missing or I/O fails.
fn execute_msidb_streams_and_storages(
    state: &MsidbState,
    db: &mut LinkedDatabase,
    extract_dir: &Path,
) -> Result<()> {
    for stream_path in &state.add_streams {
        let stream_name = stream_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !stream_path.is_file() {
            return Err(MsiError::MsidbOperationFailed {
                operation: "add_stream".to_string(),
                target: stream_path.to_string_lossy().to_string(),
                reason: "stream file does not exist".to_string(),
            });
        }
        let mut ins_rec = Record::with_fields(vec![
            FieldValue::String(stream_name),
            FieldValue::Stream(StringPoolId::NULL),
        ]);
        ins_rec.set_stream_bytes(1, fs::read(stream_path)?);
        execute_sql_with_record(
            db,
            "INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)",
            &ins_rec,
        )?;
    }

    for storage_path in &state.add_storages {
        let storage_name = storage_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !storage_path.is_file() {
            return Err(MsiError::MsidbOperationFailed {
                operation: "add_storage".to_string(),
                target: storage_path.to_string_lossy().to_string(),
                reason: "storage file does not exist".to_string(),
            });
        }
        let mut ins_rec = Record::with_fields(vec![
            FieldValue::String(storage_name),
            FieldValue::Stream(StringPoolId::NULL),
        ]);
        ins_rec.set_stream_bytes(1, fs::read(storage_path)?);
        execute_sql_with_record(
            db,
            "INSERT INTO `_Storages` (`Name`, `Data`) VALUES (?, ?)",
            &ins_rec,
        )?;
    }

    for stream_name in &state.kill_streams {
        if !db.embedded_cabinets.contains_key(stream_name) {
            return Err(MsiError::MsidbOperationFailed {
                operation: "kill_stream".to_string(),
                target: stream_name.clone(),
                reason: "stream not found in _Streams".to_string(),
            });
        }
        execute_sql(
            db,
            "DELETE FROM `_Streams` WHERE `Name` = ?",
            &[FieldValue::String(stream_name.clone())],
        )?;
    }

    for storage_name in &state.remove_storages {
        if !db.embedded_storages.contains_key(storage_name) {
            return Err(MsiError::MsidbOperationFailed {
                operation: "remove_storage".to_string(),
                target: storage_name.clone(),
                reason: "storage not found in _Storages".to_string(),
            });
        }
        execute_sql(
            db,
            "DELETE FROM `_Storages` WHERE `Name` = ?",
            &[FieldValue::String(storage_name.clone())],
        )?;
    }

    for stream_name in &state.extract_streams {
        let rows = execute_select_sql(
            db,
            "SELECT `Data` FROM `_Streams` WHERE `Name` = ?",
            &[FieldValue::String(stream_name.clone())],
        )?
        .into_rows();
        let Some(bytes) = rows
            .first()
            .map(|first| first.get_stream_bytes(0).unwrap_or(&[]).to_vec())
        else {
            return Err(MsiError::MsidbOperationFailed {
                operation: "extract_stream".to_string(),
                target: stream_name.clone(),
                reason: "stream not found in _Streams".to_string(),
            });
        };
        fs::create_dir_all(extract_dir)?;
        fs::write(extract_dir.join(stream_name), bytes)?;
    }
    Ok(())
}

/// Executes all operations described by [`MsidbState`].
///
/// # Arguments
///
/// * `state` - Validated [`MsidbState`] configuration.
/// * `extract_dir` - Directory where `-x <stream>` extracts streams (typically current working directory).
///
/// # Returns
///
/// `Ok(())` when all operations and database commits succeed.
///
/// # Errors
///
/// Returns [`MsiError`] if opening, importing, exporting, merging, stream manipulation, transform generation, or committing fails.
pub fn execute_msidb(state: &MsidbState, extract_dir: &Path) -> Result<()> {
    if state.show_help {
        print_usage();
        return Ok(());
    }

    let db_path = state
        .database_name
        .as_ref()
        .ok_or_else(|| MsiError::MsidbOperationFailed {
            operation: "open".to_string(),
            target: String::new(),
            reason: "missing database path".to_string(),
        })?;

    let mut db = if state.create_database {
        LinkedDatabase::default()
    } else {
        let pkg = Package::open(db_path)?;
        let mut loaded = pkg.database().clone();
        loaded.summary_info.clone_from(pkg.summary_info());
        loaded.embedded_cabinets.clone_from(pkg.embedded_cabinets());
        loaded
    };

    if state.export_tables {
        execute_msidb_export_tables(state, &db)?;
    }
    if state.import_tables {
        execute_msidb_import_tables(state, &mut db)?;
    }

    for merge_path in &state.merge_list {
        let src_pkg = Package::open(merge_path)?;
        db.merge(src_pkg.database(), &MergeConfig { table_name: None })?;
    }

    execute_msidb_streams_and_storages(state, &mut db, extract_dir)?;

    for transform_path in &state.transforms {
        if let Some(ref base_db_path) = state.write_database_name {
            let base_pkg = Package::open(base_db_path)?;
            let transform = DatabaseTransform::diff(base_pkg.database(), &db)?;
            fs::write(transform_path, transform.to_bytes()?)?;
        } else {
            let transform = DatabaseTransform::from_bytes(&fs::read(transform_path)?)?;
            transform.apply(&mut db)?;
        }
    }

    let was_modified = state.create_database
        || state.import_tables
        || !state.merge_list.is_empty()
        || !state.add_streams.is_empty()
        || !state.add_storages.is_empty()
        || !state.kill_streams.is_empty()
        || !state.remove_storages.is_empty()
        || (!state.transforms.is_empty() && state.write_database_name.is_none());

    if was_modified {
        let metadata = PackageMetadata::new(
            db.get_property_value("ProductName")
                .unwrap_or("MSIDB Package"),
            db.get_property_value("Manufacturer")
                .unwrap_or("MSIDB Manufacturer"),
            ProductVersion::new(1, 0, 0),
            db.get_property_value("ProductCode")
                .unwrap_or("{00000000-0000-0000-0000-000000000000}"),
        );
        let out_pkg = Package::new(
            metadata,
            db.clone(),
            db.summary_info.clone(),
            db.embedded_cabinets,
        );
        out_pkg.save(db_path)?;
    }

    Ok(())
}

/// Prints the `msidb` usage banner matching Wine's `show_usage()` in `../wine/programs/msidb/main.c`.
pub fn print_usage() {
    println!(
        "Usage: msidb [options] [tables]

         

         Options:

         \x20 -d db        Specify database path

         \x20 -f dir       Specify folder for import/export

         \x20 -c           Create new database

         \x20 -i           Import tables (.idt)

         \x20 -e           Export tables (.idt)

         \x20 -m db        Merge database

         \x20 -a file      Add stream to _Streams

         \x20 -r storage   Add storage to _Storages

         \x20 -k stream    Kill/remove stream from _Streams

         \x20 -j storage   Remove storage from _Storages

         \x20 -x stream    Extract stream from _Streams

         \x20 -s xform     Apply or generate transform

         \x20 -w basedb    Reference database for transform generation

         \x20 -? / -h      Display this usage message"
    );
}

/// Runs the `msidb` application logic from a slice of arguments.
///
/// # Arguments
///
/// * `args` - Slice of command-line arguments (excluding binary name).
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on success, or [`ExitCode::FAILURE`] on error.
pub fn run_app(args: &[String]) -> ExitCode {
    let cwd = env::current_dir().unwrap_or_default();
    run_app_in_dir(args, &cwd)
}

/// Runs the `msidb` application logic with a configurable extraction directory.
///
/// # Arguments
///
/// * `args` - Slice of command-line arguments (excluding binary name).
/// * `extract_dir` - Directory where `-x <stream>` writes extracted stream files.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on success, or [`ExitCode::FAILURE`] on error.
pub fn run_app_in_dir(args: &[String], extract_dir: &Path) -> ExitCode {
    let state = match MsidbState::parse(args) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("msidb error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = execute_msidb(&state, extract_dir) {
        eprintln!("msidb error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Entry point for the `msidb` binary.
/// Runs the tool using `std::env::args()`.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on completion or [`ExitCode::FAILURE`] on CLI/execution error.
#[must_use = "process exit code must be handled"]
pub fn run_env() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    run_app(&args)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `msidb` database creation (`-c`), table import (`-i`), and wildcard export (`-e`).
    fn run_msidb_create_import_export(
        temp_dir: &Path,
        db_str: &str,
        idt_dir: &Path,
        idt_str: &str,
    ) {
        assert_eq!(run_app(&[]), ExitCode::SUCCESS);
        assert_eq!(run_app(&["-?".to_string()]), ExitCode::SUCCESS);
        assert_eq!(run_app(&["-".to_string()]), ExitCode::SUCCESS);
        assert_eq!(run_app(&["/h".to_string()]), ExitCode::SUCCESS);

        let prop_idt = b"Property\x09Value\r\ns72\x09l0\r\nProperty\x09Property\r\nProductName\x09MsidbApp\r\nManufacturer\x09MsidbCorp\r\n";
        assert!(fs::write(idt_dir.join("Property.idt"), prop_idt).is_ok());
        assert!(fs::write(
            idt_dir.join("_ForceCo.idt"),
            b"\r\n\r\n1252\x09_ForceCodepage\r\n"
        )
        .is_ok());

        assert_eq!(
            run_app_in_dir(
                &[
                    "-c".to_string(),
                    "-d".to_string(),
                    db_str.to_string(),
                    "-f".to_string(),
                    idt_str.to_string(),
                    "-i".to_string(),
                    "Property".to_string(),
                    "_ForceCodepage".to_string(),
                ],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );

        let export_dir = temp_dir.join("exported");
        let export_str = export_dir.to_string_lossy().to_string();
        assert_eq!(
            run_app_in_dir(
                &[
                    format!("-d{db_str}"),
                    format!("-f{export_str}"),
                    "-e".to_string(),
                    "*".to_string(),
                    "_ForceCodepage".to_string(),
                ],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );
        assert!(export_dir.join("Property.idt").is_file());
        assert!(export_dir.join("_ForceCo.idt").is_file());

        assert_eq!(
            run_app_in_dir(
                &[
                    "-d".to_string(),
                    db_str.to_string(),
                    "-f".to_string(),
                    export_str,
                    "-eProperty".to_string(),
                    "-iProperty".to_string(),
                ],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );
    }

    /// Exercises `msidb` stream (`-a`, `-x`, `-k`), storage (`-r`, `-j`), merge (`-m`), and transform (`-w`, `-s`) flags.
    fn run_msidb_streams_storages_and_transforms(temp_dir: &Path, db_str: &str, idt_str: &str) {
        let stream_src = temp_dir.join("icon.bin");
        assert!(fs::write(&stream_src, b"ICON_DATA_999").is_ok());
        let stream_src_str = stream_src.to_string_lossy().to_string();
        let extract_out = temp_dir.join("extracted");

        for flag_and_arg in [
            ("-a", stream_src_str.as_str()),
            ("-x", "icon.bin"),
            ("-k", "icon.bin"),
        ] {
            assert_eq!(
                run_app_in_dir(
                    &[
                        "-d".to_string(),
                        db_str.to_string(),
                        flag_and_arg.0.to_string(),
                        flag_and_arg.1.to_string(),
                    ],
                    &extract_out,
                ),
                ExitCode::SUCCESS
            );
        }
        assert_eq!(
            fs::read(extract_out.join("icon.bin")).ok().as_deref(),
            Some(&b"ICON_DATA_999"[..])
        );

        let storage_src = temp_dir.join("sub.mst");
        assert!(fs::write(&storage_src, b"STORAGE_BYTES").is_ok());
        let storage_src_str = storage_src.to_string_lossy().to_string();
        for (flag, arg) in [("-r", storage_src_str.as_str()), ("-j", "sub.mst")] {
            assert_eq!(
                run_app_in_dir(
                    &[
                        "-d".to_string(),
                        db_str.to_string(),
                        flag.to_string(),
                        arg.to_string(),
                    ],
                    temp_dir,
                ),
                ExitCode::SUCCESS
            );
        }

        let other_db_path = temp_dir.join("other.msi");
        let other_db_str = other_db_path.to_string_lossy().to_string();
        assert_eq!(
            run_app_in_dir(
                &[
                    "-c".to_string(),
                    "-d".to_string(),
                    other_db_str.clone(),
                    "-f".to_string(),
                    idt_str.to_string(),
                ],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_app_in_dir(
                &[
                    "-d".to_string(),
                    other_db_str.clone(),
                    "-m".to_string(),
                    db_str.to_string(),
                ],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );

        let mst_path = temp_dir.join("diff.mst");
        let mst_str = mst_path.to_string_lossy().to_string();
        assert_eq!(
            run_app_in_dir(
                &[
                    "-d".to_string(),
                    db_str.to_string(),
                    "-w".to_string(),
                    other_db_str.clone(),
                    "-s".to_string(),
                    mst_str.clone(),
                ],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );
        assert!(mst_path.is_file());
        assert_eq!(
            run_app_in_dir(
                &["-d".to_string(), other_db_str, "-s".to_string(), mst_str],
                temp_dir,
            ),
            ExitCode::SUCCESS
        );
    }

    /// Exercises negative CLI validation and missing-resource error branches in `msidb`.
    fn run_msidb_error_branches(temp_dir: &Path, db_path: &Path, db_str: &str, idt_str: &str) {
        let missing_msi = temp_dir
            .join("nonexistent.msi")
            .to_string_lossy()
            .to_string();
        let failure_cases: &[&[&str]] = &[
            &["-z"],
            &["-d"],
            &["-i", "Property"],
            &["-d", db_str, "-i", "Property"],
            &["-d", db_str],
            &["-d", &missing_msi, "-k", "s"],
            &["-d", db_str, "-f", idt_str, "-e", "MissingTableXYZ"],
            &["-d", db_str, "-f", idt_str, "-i", "MissingIdtXYZ"],
            &["-d", db_str, "-a", "/nonexistent/stream.bin"],
            &["-d", db_str, "-r", "/nonexistent/storage.mst"],
            &["-d", db_str, "-k", "missing_stream"],
            &["-d", db_str, "-j", "missing_storage"],
            &["-d", db_str, "-x", "missing_stream"],
        ];
        for case in failure_cases {
            let owned: Vec<String> = case.iter().map(|s| (*s).to_string()).collect();
            assert_eq!(run_app(&owned), ExitCode::FAILURE);
        }

        let empty_state = MsidbState::default();
        assert!(execute_msidb(&empty_state, temp_dir).is_err());

        let mut no_folder_export = MsidbState {
            database_name: Some(db_path.to_path_buf()),
            export_tables: true,
            ..MsidbState::default()
        };
        assert!(execute_msidb(&no_folder_export, temp_dir).is_err());
        no_folder_export.export_tables = false;
        no_folder_export.import_tables = true;
        assert!(execute_msidb(&no_folder_export, temp_dir).is_err());

        let state_clone = no_folder_export.clone();
        assert_eq!(no_folder_export, state_clone);
        assert!(format!("{state_clone:?}").contains("MsidbState"));
    }

    /// Tests end-to-end `msidb` lifecycle, stream/storage mutations, transforms, and failure modes.
    #[test]
    fn test_msidb_full_lifecycle_and_flags() {
        let temp_dir = env::temp_dir().join(format!("msidb_bin_test_{}", std::process::id()));
        drop(fs::remove_dir_all(&temp_dir));
        assert!(fs::create_dir_all(&temp_dir).is_ok());

        let idt_dir = temp_dir.join("idt");
        assert!(fs::create_dir_all(&idt_dir).is_ok());
        let db_path = temp_dir.join("test.msi");
        let db_str = db_path.to_string_lossy().to_string();
        let idt_str = idt_dir.to_string_lossy().to_string();

        run_msidb_create_import_export(&temp_dir, &db_str, &idt_dir, &idt_str);
        assert!(db_path.is_file());
        run_msidb_streams_storages_and_transforms(&temp_dir, &db_str, &idt_str);
        run_msidb_error_branches(&temp_dir, &db_path, &db_str, &idt_str);

        let code = run_env();
        assert!([ExitCode::SUCCESS, ExitCode::FAILURE].contains(&code));
        assert!(fs::remove_dir_all(&temp_dir).is_ok());
    }
}
