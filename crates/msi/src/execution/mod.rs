//! Execution Engine and `msiexec` CLI Implementation.
//!
//! Grounded directly in official Microsoft Windows Installer execution specifications:
//! - Command-line parsing matching `msiexec.exe` actions, UI levels, and logging modes.
//! - Property scoping, formatted string expansion, and rich condition expression evaluation.

pub mod appsearch;
pub mod assembly;
pub mod bare_metal;
pub mod cli_parser;
pub mod costing;
pub mod custom_action;
pub mod custom_action_server;
pub mod handles;
pub mod native_action;
pub mod properties;
pub mod script;
pub mod script_engine;
pub mod transaction;
pub mod worker;

pub use bare_metal::{
    BareMetalRollbackJournal, DiskRollbackAction, OfflineActionDisposition,
    OfflineActionPolicyMode, OfflineChrootSandbox, OfflineExecutionPolicy,
};
pub use cli_parser::{
    ActionMode, AdvertiseScope, LoggingOptions, MsiExecOptions, MsiExitCode, RepairFlags, UiLevel,
    ERROR_INSTALL_USEREXIT, ERROR_UNKNOWN_PRODUCT,
};
pub use costing::{DiskCostEngine, VolumeCost, DEFAULT_CLUSTER_SIZE};
pub use custom_action::{
    CustomActionDefinition, CustomActionExecutionMode, CustomActionExecutor,
    CustomActionSourceType, InScriptMode, InstallSession, MsiCloseHandle, MsiCreateRecord,
    MsiDoActionW, MsiEvaluateConditionW, MsiGetActiveDatabase, MsiGetPropertyW, MsiProcessMessage,
    MsiRecordGetInteger, MsiRecordGetStringW, MsiRecordSetInteger, MsiRecordSetStringW,
    MsiSetPropertyW, ERROR_FUNCTION_FAILED, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER,
    ERROR_MORE_DATA, MSICONDITION_ERROR, MSICONDITION_FALSE, MSICONDITION_NONE, MSICONDITION_TRUE,
    MSIDB_CUSTOM_ACTION_TYPE_ASYNC, MSIDB_CUSTOM_ACTION_TYPE_CLIENT_REPEAT,
    MSIDB_CUSTOM_ACTION_TYPE_COMMIT, MSIDB_CUSTOM_ACTION_TYPE_CONTINUE,
    MSIDB_CUSTOM_ACTION_TYPE_DIRECTORY, MSIDB_CUSTOM_ACTION_TYPE_DLL, MSIDB_CUSTOM_ACTION_TYPE_EXE,
    MSIDB_CUSTOM_ACTION_TYPE_FIRST_SEQUENCE, MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_DLL,
    MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_EXE, MSIDB_CUSTOM_ACTION_TYPE_IN_SCRIPT,
    MSIDB_CUSTOM_ACTION_TYPE_JSCRIPT, MSIDB_CUSTOM_ACTION_TYPE_NO_IMPERSONATE,
    MSIDB_CUSTOM_ACTION_TYPE_ONCE_PER_PROCESS, MSIDB_CUSTOM_ACTION_TYPE_PROPERTY,
    MSIDB_CUSTOM_ACTION_TYPE_ROLLBACK, MSIDB_CUSTOM_ACTION_TYPE_TEXT_DATA,
    MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
};
pub use handles::{
    alloc_handle, alloc_raw_handle, close_all_handles, close_handle, global_handle_table,
    with_handle, with_handle_mut, with_handle_mut_and_read, HandleTable, MsiDatabaseHandle,
    MsiHandle, MsiObject, MsiRecordHandle, MsiSummaryInfoHandle, MsiTransactionHandle,
    MsiUiPreviewHandle, MsiViewHandle, RawMsiHandle, MSI_NULL_HANDLE,
};
pub use native_action::{
    MsiCustomActionFn, NativeLibraryLoader, SubprocessResult, SubprocessRunner,
    DEFAULT_ACTION_TIMEOUT_MS, ERROR_SUCCESS_REBOOT_REQUIRED,
};
pub use properties::{EvaluationContext, InstallState};
pub use script::{InstallScript, RollbackOp, RollbackScript, ScriptOp, IBS_MAGIC, RBS_MAGIC};
pub use script_engine::{
    JScriptEngine, JsValue, ScriptDatabase, ScriptEngine, ScriptLanguage, ScriptSession,
    ScriptValue, SessionMessage, VBScriptEngine, Variant, VbErr, DEFAULT_SCRIPT_FUEL,
    MSICONDITION_ERROR_CODE, MSICONDITION_FALSE_CODE, MSICONDITION_NONE_CODE,
    MSICONDITION_TRUE_CODE, MSIRUNMODE_ADMIN, MSIRUNMODE_ADVERTISE, MSIRUNMODE_CABPATH,
    MSIRUNMODE_COMMIT, MSIRUNMODE_LOGENABLED, MSIRUNMODE_MAINTENANCE, MSIRUNMODE_OPERATIONS,
    MSIRUNMODE_REBOOTATEND, MSIRUNMODE_REBOOTNOW, MSIRUNMODE_ROLLBACK, MSIRUNMODE_ROLLBACKENABLED,
    MSIRUNMODE_SCHEDULED, MSIRUNMODE_SOURCESHORTNAMES, MSIRUNMODE_TARGETSHORTNAMES,
    MSIRUNMODE_WINDOWS9X, MSIRUNMODE_ZAWENABLED,
};
pub use transaction::{
    Committed, Executed, Prepared, RolledBack, Transaction, Uninitialized, WorkerContext,
    WorkerIpcMessage, ERROR_INSTALL_FAILURE, ERROR_SUCCESS,
};
pub use worker::{
    compute_crc32, CommandSpec, EscalationMethod, InstalledFileRecord, IpcFrame, IpcSocketEndpoint,
    LiveWorkerExecutor, PrivilegeEscalator, WorkerMessage, IPC_FRAME_HEADER_SIZE, IPC_FRAME_MAGIC,
};
/// Assembly data types.
pub mod assembly_types;
pub mod bind_image;
pub mod com_rpc;
pub mod font;
pub mod ipc;
pub mod logging;
pub mod manifest_extract;
pub mod msdelta;
pub mod rm;
pub use logging::*;
pub use rm::{RestartManager, RmSessionOutcome};
/// Patching engine capabilities.
pub mod patching;
pub mod standard_actions;
pub mod vfs;
pub use font::*;

pub mod format;
pub use format::*;
pub mod source_resiliency;
pub use source_resiliency::*;
pub mod self_healing;
pub use self_healing::*;
pub mod media;
pub use media::*;
pub mod signature;
pub use signature::*;
pub mod advertisement;
pub mod automation;
pub mod locator;
pub mod reconfiguration;
/// Action execution dispatching logic.
pub use automation::*;
/// Sequence parsing and execution constants.
pub mod dispatcher;

pub mod rpc;
/// Sequence types.
pub mod sequence;
pub mod services;
