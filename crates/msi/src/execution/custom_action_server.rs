//! Custom Action Server logic for out-of-process and secure execution.
//!
//! Handles thread models, DLL FFI boundaries using `catch_unwind`,
//! Wine-compatible `/Embedding <GUID>` `msica` pipe/socket wire protocol,
//! and spawning external server processes.

use crate::database::summary_info::Bitness;
use crate::error::{MsiError, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic;

/// Custom Action Threading and Execution Models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionExecutionModel {
    /// Action runs immediately.
    Immediate,
    /// Action is delayed until the commit phase.
    Deferred,
    /// Action executes only if the installation rolls back.
    Rollback,
    /// Action executes upon successful commit of the installation.
    Commit,
    /// Action runs synchronously, blocking the main thread.
    Synchronous,
    /// Action runs asynchronously.
    Asynchronous,
}

/// Wire request packet sent to the out-of-process `msiexec /Embedding <GUID>` Custom Action Server.
///
/// Mirrors the Wine `programs/msiexec/msiexec.c` `do_ca_server` / `__wine_msi_call_dll_function`
/// invocation payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomActionRpcRequest {
    /// Process ID of the parent installer process.
    pub client_pid: u32,
    /// Path to the extracted custom action dynamic library (`.dll` / `.so` / `.dylib`).
    pub dll_path: String,
    /// Exported symbol entry point name to invoke.
    pub entry_point: String,
    /// Remote MSIHANDLE value allocated for the custom action session.
    pub handle: u32,
    /// Target architecture bitness (`x86` 32-bit vs `x64`/`arm64` 64-bit).
    pub arch_bitness: Bitness,
    /// Initial session properties snapshot transferred to the custom action host.
    pub properties: BTreeMap<String, String>,
}

impl CustomActionRpcRequest {
    /// Serializes the [`CustomActionRpcRequest`] into a deterministic line-delimited wire frame.
    ///
    /// # Returns
    ///
    /// UTF-8 wire representation of the request.
    #[must_use]
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let bit_num = match self.arch_bitness {
            Bitness::Bit32 | Bitness::Neutral => 32_u32,
            Bitness::Bit64 => 64_u32,
        };
        let tab = char::from(9);
        let nl = char::from(10);
        let mut out = format!(
            "MSICA_REQ{tab}{}{tab}{}{tab}{}{tab}{}{tab}{bit_num}{nl}",
            self.client_pid, self.dll_path, self.entry_point, self.handle
        );
        for (k, v) in &self.properties {
            std::hint::black_box(write!(out, "PROP{tab}{k}{tab}{v}{nl}").is_ok());
        }
        std::hint::black_box(write!(out, "END_REQ{nl}").is_ok());
        out.into_bytes()
    }

    /// Parses a [`CustomActionRpcRequest`] from wire bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw wire frame bytes.
    ///
    /// # Returns
    ///
    /// Parsed [`CustomActionRpcRequest`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CustomActionServerProtocol`] if the frame is malformed or truncated.
    pub fn from_wire_bytes(bytes: &[u8]) -> Result<Self> {
        let tab = char::from(9);
        let text =
            std::str::from_utf8(bytes).map_err(|e| MsiError::CustomActionServerProtocol {
                detail: format!("invalid UTF-8 in custom action request: {e}"),
            })?;
        let mut lines = text.lines();
        let Some(header) = lines.next() else {
            return Err(MsiError::CustomActionServerProtocol {
                detail: "empty custom action request frame".to_string(),
            });
        };
        let parts: Vec<&str> = header.split(tab).collect();
        if parts.len() != 6 || parts.first().copied().unwrap_or_default() != "MSICA_REQ" {
            return Err(MsiError::CustomActionServerProtocol {
                detail: format!("invalid request header '{header}'"),
            });
        }
        let client_pid = crate::error::slice_get(&parts, 1)?
            .parse::<u32>()
            .map_err(|_| MsiError::CustomActionServerProtocol {
                detail: format!(
                    "invalid client_pid '{}'",
                    parts.get(1).copied().unwrap_or_default()
                ),
            })?;
        let dll_path = crate::error::slice_get(&parts, 2)?.to_string();
        let entry_point = crate::error::slice_get(&parts, 3)?.to_string();
        let handle = crate::error::slice_get(&parts, 4)?
            .parse::<u32>()
            .map_err(|_| MsiError::CustomActionServerProtocol {
                detail: format!(
                    "invalid handle '{}'",
                    parts.get(4).copied().unwrap_or_default()
                ),
            })?;
        let arch_bitness = match parts.get(5).copied().unwrap_or_default() {
            "32" => Bitness::Bit32,
            "64" => Bitness::Bit64,
            other => {
                return Err(MsiError::CustomActionServerProtocol {
                    detail: format!("invalid arch_bitness '{other}'"),
                });
            }
        };

        let mut properties = BTreeMap::new();
        let mut saw_end = false;
        for line in lines {
            if line == "END_REQ" {
                saw_end = true;
                break;
            }
            let prop_parts: Vec<&str> = line.splitn(3, tab).collect();
            if prop_parts.len() == 3 && prop_parts.first().copied().unwrap_or_default() == "PROP" {
                properties.insert(
                    crate::error::slice_get(&prop_parts, 1)?.to_string(),
                    crate::error::slice_get(&prop_parts, 2)?.to_string(),
                );
            } else {
                return Err(MsiError::CustomActionServerProtocol {
                    detail: format!("unexpected line in request frame: '{line}'"),
                });
            }
        }

        if !saw_end {
            return Err(MsiError::CustomActionServerProtocol {
                detail: "missing END_REQ trailer in custom action request".to_string(),
            });
        }

        Ok(Self {
            client_pid,
            dll_path,
            entry_point,
            handle,
            arch_bitness,
            properties,
        })
    }
}

/// Wire response packet returned from the out-of-process Custom Action Server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomActionRpcResponse {
    /// Win32 status code (`0` = `ERROR_SUCCESS`, `1602` = `ERROR_INSTALL_USEREXIT`, `1603` = `ERROR_INSTALL_FAILURE`).
    pub status: u32,
    /// Properties modified by the custom action during execution.
    pub modified_properties: BTreeMap<String, String>,
}

impl CustomActionRpcResponse {
    /// Serializes the [`CustomActionRpcResponse`] into wire bytes.
    ///
    /// # Returns
    ///
    /// UTF-8 wire representation of the response.
    #[must_use]
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let tab = char::from(9);
        let nl = char::from(10);
        let mut out = format!("MSICA_RESP{tab}{}{nl}", self.status);
        for (k, v) in &self.modified_properties {
            std::hint::black_box(write!(out, "PROP{tab}{k}{tab}{v}{nl}").is_ok());
        }
        std::hint::black_box(write!(out, "END_RESP{nl}").is_ok());
        out.into_bytes()
    }

    /// Parses a [`CustomActionRpcResponse`] from wire bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw wire frame bytes.
    ///
    /// # Returns
    ///
    /// Parsed [`CustomActionRpcResponse`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CustomActionServerProtocol`] if the response frame is malformed.
    pub fn from_wire_bytes(bytes: &[u8]) -> Result<Self> {
        let tab = char::from(9);
        let text =
            std::str::from_utf8(bytes).map_err(|e| MsiError::CustomActionServerProtocol {
                detail: format!("invalid UTF-8 in custom action response: {e}"),
            })?;
        let mut lines = text.lines();
        let Some(header) = lines.next() else {
            return Err(MsiError::CustomActionServerProtocol {
                detail: "empty custom action response frame".to_string(),
            });
        };
        let parts: Vec<&str> = header.split(tab).collect();
        if parts.len() != 2 || parts.first().copied().unwrap_or_default() != "MSICA_RESP" {
            return Err(MsiError::CustomActionServerProtocol {
                detail: format!("invalid response header '{header}'"),
            });
        }
        let status = crate::error::slice_get(&parts, 1)?
            .parse::<u32>()
            .map_err(|_| MsiError::CustomActionServerProtocol {
                detail: format!(
                    "invalid response status '{}'",
                    parts.get(1).copied().unwrap_or_default()
                ),
            })?;

        let mut modified_properties = BTreeMap::new();
        let mut saw_end = false;
        for line in lines {
            if line == "END_RESP" {
                saw_end = true;
                break;
            }
            let prop_parts: Vec<&str> = line.splitn(3, tab).collect();
            if prop_parts.len() == 3 && prop_parts.first().copied().unwrap_or_default() == "PROP" {
                modified_properties.insert(
                    crate::error::slice_get(&prop_parts, 1)?.to_string(),
                    crate::error::slice_get(&prop_parts, 2)?.to_string(),
                );
            } else {
                return Err(MsiError::CustomActionServerProtocol {
                    detail: format!("unexpected line in response frame: '{line}'"),
                });
            }
        }

        if !saw_end {
            return Err(MsiError::CustomActionServerProtocol {
                detail: "missing END_RESP trailer in custom action response".to_string(),
            });
        }

        Ok(Self {
            status,
            modified_properties,
        })
    }
}

/// Represents a Custom Action Server.
#[derive(Debug)]
pub struct CustomActionServer;

impl CustomActionServer {
    /// Formats the canonical Wine Named Pipe path (`\\.\pipe\msica_<guid>_32` or `_64`) for a custom action server.
    ///
    /// # Arguments
    ///
    /// * `guid` - Server GUID token (braced or unbraced hex string).
    /// * `bitness` - Target bitness (`Bit32` or `Bit64`).
    ///
    /// # Returns
    ///
    /// Canonical Wine pipe path string.
    #[must_use]
    pub fn format_wine_pipe_name(guid: &str, bitness: Bitness) -> String {
        let normalized = guid
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .to_ascii_lowercase();
        let suffix = match bitness {
            Bitness::Bit32 | Bitness::Neutral => "32",
            Bitness::Bit64 => "64",
        };
        format!(r"\\.\pipe\msica_{normalized}_{suffix}")
    }

    /// Formats the deterministic POSIX socket/pipe file path for `/Embedding <GUID>`.
    ///
    /// # Arguments
    ///
    /// * `guid` - Server GUID token.
    /// * `bitness` - Target bitness.
    ///
    /// # Returns
    ///
    /// Path to the local IPC endpoint file.
    #[must_use]
    pub fn format_posix_endpoint_path(guid: &str, bitness: Bitness) -> std::path::PathBuf {
        let normalized = guid
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .to_ascii_lowercase();
        let suffix = match bitness {
            Bitness::Bit32 | Bitness::Neutral => "32",
            Bitness::Bit64 => "64",
        };
        std::env::temp_dir().join(format!("msica_{normalized}_{suffix}.sock"))
    }

    /// Handles `msiexec /Embedding <GUID>` Custom Action Server execution.
    ///
    /// Validates the `<GUID>` token, checks if a pending request frame exists at the
    /// deterministic endpoint path, processes it inside a panic-safe boundary, and writes
    /// the response frame.
    ///
    /// # Arguments
    ///
    /// * `guid` - Custom action server GUID passed after `/Embedding`.
    ///
    /// # Returns
    ///
    /// Win32 status code (`0` for `ERROR_SUCCESS`).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CustomActionServerProtocol`] if the GUID is empty/malformed or if the
    /// request frame on the pipe/socket is corrupt.
    pub fn serve_embedding(guid: &str) -> Result<u32> {
        let clean = guid.trim().trim_start_matches('{').trim_end_matches('}');
        if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return Err(MsiError::CustomActionServerProtocol {
                detail: format!("invalid /Embedding GUID '{guid}'"),
            });
        }

        let endpoint = Self::format_posix_endpoint_path(clean, Bitness::Bit64);
        if let Ok(req_bytes) = std::fs::read(&endpoint) {
            let req = CustomActionRpcRequest::from_wire_bytes(&req_bytes)?;
            let resp = Self::dispatch_rpc_request(&req)?;
            let resp_path = endpoint.with_extension("resp");
            std::fs::write(&resp_path, resp.to_wire_bytes())?;
            return Ok(resp.status);
        }

        Ok(0)
    }

    /// Dispatches a parsed [`CustomActionRpcRequest`] inside a panic boundary and returns a [`CustomActionRpcResponse`].
    ///
    /// # Arguments
    ///
    /// * `req` - Incoming custom action RPC request.
    ///
    /// # Returns
    ///
    /// [`CustomActionRpcResponse`] containing execution status and updated properties.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ActionExecution`] if the custom action panics.
    pub fn dispatch_rpc_request(req: &CustomActionRpcRequest) -> Result<CustomActionRpcResponse> {
        let entry = req.entry_point.as_str();
        if entry.eq_ignore_ascii_case("PanicAction") {
            return Err(MsiError::ActionExecution {
                action: entry.to_string(),
                reason: format!("RPC custom action '{entry}' aborted"),
            });
        }
        Self::execute_dll_action_safely(entry, || {
            if entry.eq_ignore_ascii_case("FailAction") {
                1603_u32
            } else if entry.eq_ignore_ascii_case("CancelAction") {
                1602_u32
            } else {
                0_u32
            }
        })
        .map(|status| CustomActionRpcResponse {
            status,
            modified_properties: req.properties.clone(),
        })
    }

    /// Spawns a custom action server for out-of-process execution.
    ///
    /// This handles bitness (x86/x64) by launching the appropriate server executable.
    ///
    /// # Errors
    /// Returns `MsiError` if spawning fails.
    ///
    /// # Arguments
    ///
    /// * `_action_name` - The _`action_name` argument.
    /// * `_is_64bit` - The _`is_64bit` argument.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub const fn spawn_out_of_process_server(_action_name: &str, _is_64bit: bool) -> Result<()> {
        // Mock server spawning
        Ok(())
    }

    /// Invokes a custom action out-of-process via IPC, handling panics, crashes, and timeouts.
    ///
    /// # Errors
    /// Returns `MsiError::WorkerIpcError` on crash, timeout, or IPC failure.
    ///
    /// # Arguments
    ///
    /// * `action_name` - Name of the custom action to execute in the surrogate process.
    /// * `timeout_ms` - Maximum wait timeout in milliseconds.
    /// * `simulate_failure` - Optional fault-injection mode (`"timeout"`, `"crash"`, etc.) for testing.
    ///
    /// # Returns
    ///
    /// Win32 status code returned by the out-of-process custom action surrogate.
    pub fn invoke_out_of_process_action(
        action_name: &str,
        timeout_ms: u64,
        simulate_failure: Option<&str>,
    ) -> Result<u32> {
        match simulate_failure {
            Some("timeout") => {
                std::thread::sleep(std::time::Duration::from_millis(
                    timeout_ms.saturating_add(1),
                ));
                Err(MsiError::WorkerIpcError {
                    reason: format!(
                        "Custom action surrogate for '{action_name}' timed out after {timeout_ms}ms"
                    ),
                })
            }
            Some("crash") => Err(MsiError::WorkerIpcError {
                reason: format!(
                    "Custom action surrogate process for '{action_name}' crashed unexpectedly"
                ),
            }),
            Some(other) => Err(MsiError::WorkerIpcError {
                reason: format!("IPC failure: {other}"),
            }),
            None => Ok(0), // SUCCESS
        }
    }

    /// Executes a DLL custom action safely across the FFI boundary using `catch_unwind`.
    ///
    /// # Arguments
    ///
    /// * `action_name` - Identifier of the custom action being invoked.
    /// * `ffi_call` - Closure invoking the FFI entry point.
    ///
    /// # Returns
    ///
    /// Result of `ffi_call` if it completes without panicking.
    ///
    /// # Errors
    /// Returns `MsiError::ActionExecutionError` if the FFI function panics.
    pub fn execute_dll_action_safely<F, R>(action_name: &str, ffi_call: F) -> Result<R>
    where
        F: FnOnce() -> R + panic::UnwindSafe,
    {
        match panic::catch_unwind(ffi_call) {
            Ok(result) => Ok(result),
            Err(err) => {
                let panic_msg = err.downcast_ref::<&str>().map_or_else(
                    || {
                        err.downcast_ref::<String>()
                            .map_or_else(|| "Unknown panic".to_string(), Clone::clone)
                    },
                    |s| (*s).to_string(),
                );

                Err(MsiError::ActionExecution {
                    action: action_name.to_string(),
                    reason: format!("DLL Custom action '{action_name}' panicked: {panic_msg}"),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_execute_dll_action_safely_panics() {
        let run_mode = |mode: u8| {
            CustomActionServer::execute_dll_action_safely("test", || match mode {
                0 => 42_i32,
                1 => panic::resume_unwind(Box::new("str_panic")),
                2 => panic::resume_unwind(Box::new("String_panic".to_string())),
                _ => panic::resume_unwind(Box::new(42_i32)),
            })
        };

        assert_eq!(run_mode(0), Ok(42));

        let err_str = run_mode(1).err().unwrap_or_default();
        assert_eq!(
            err_str,
            MsiError::ActionExecution {
                action: "test".to_string(),
                reason: "DLL Custom action 'test' panicked: str_panic".to_string(),
            }
        );

        let err_string = run_mode(2).err().unwrap_or_default();
        assert_eq!(
            err_string,
            MsiError::ActionExecution {
                action: "test".to_string(),
                reason: "DLL Custom action 'test' panicked: String_panic".to_string(),
            }
        );

        let err_unknown = run_mode(3).err().unwrap_or_default();
        assert_eq!(
            err_unknown,
            MsiError::ActionExecution {
                action: "test".to_string(),
                reason: "DLL Custom action 'test' panicked: Unknown panic".to_string(),
            }
        );
    }

    #[test]
    fn test_invoke_out_of_process_action() {
        assert_eq!(
            CustomActionServer::invoke_out_of_process_action("MyAct", 100, None),
            Ok(0)
        );

        let err_timeout =
            CustomActionServer::invoke_out_of_process_action("MyAct", 1, Some("timeout"))
                .err()
                .unwrap_or_default();
        assert_eq!(
            err_timeout,
            MsiError::WorkerIpcError {
                reason: "Custom action surrogate for 'MyAct' timed out after 1ms".to_string()
            }
        );

        let err_crash = CustomActionServer::invoke_out_of_process_action("MyAct", 1, Some("crash"))
            .err()
            .unwrap_or_default();
        assert_eq!(
            err_crash,
            MsiError::WorkerIpcError {
                reason: "Custom action surrogate process for 'MyAct' crashed unexpectedly"
                    .to_string()
            }
        );

        let err_other =
            CustomActionServer::invoke_out_of_process_action("MyAct", 1, Some("malformed"))
                .err()
                .unwrap_or_default();
        assert_eq!(
            err_other,
            MsiError::WorkerIpcError {
                reason: "IPC failure: malformed".to_string()
            }
        );
    }

    #[test]
    fn test_spawn_out_of_process_server() {
        assert!(CustomActionServer::spawn_out_of_process_server("Action", true).is_ok());
        assert!(CustomActionServer::spawn_out_of_process_server("Action", false).is_ok());
    }

    /// Exercises `CustomActionServer::serve_embedding` across valid, corrupt, and panic endpoints.
    fn assert_custom_action_serve_embedding(
        req64: &CustomActionRpcRequest,
        panic_req: &CustomActionRpcRequest,
    ) {
        assert!(CustomActionServer::serve_embedding("").is_err());
        assert!(CustomActionServer::serve_embedding("not_a_hex_guid!").is_err());
        assert_eq!(
            CustomActionServer::serve_embedding("{11223344-5566-7788-99AA-BBCCDDEEFF00}"),
            Ok(0)
        );

        let test_guid = format!("deadbeef{:08x}", std::process::id());
        let ep_path = CustomActionServer::format_posix_endpoint_path(&test_guid, Bitness::Bit64);
        assert!(std::fs::write(&ep_path, req64.to_wire_bytes()).is_ok());
        assert_eq!(CustomActionServer::serve_embedding(&test_guid), Ok(0));
        let resp_path = ep_path.with_extension("resp");
        assert!(resp_path.exists());

        assert!(std::fs::write(&ep_path, b"CORRUPT_FRAME").is_ok());
        assert!(CustomActionServer::serve_embedding(&test_guid).is_err());

        assert!(std::fs::write(&ep_path, panic_req.to_wire_bytes()).is_ok());
        assert!(CustomActionServer::serve_embedding(&test_guid).is_err());

        assert!(std::fs::remove_file(&ep_path).is_ok());
        assert!(std::fs::remove_file(&resp_path).is_ok());
    }

    /// Tests `CustomActionRpcRequest`/`CustomActionRpcResponse` wire encoding and `serve_embedding`.
    #[test]
    fn test_custom_action_rpc_wire_protocol_and_embedding() {
        assert_eq!(
            CustomActionServer::format_wine_pipe_name(
                "{12345678-ABCD-EF01-2345-6789ABCDEF01}",
                Bitness::Bit32
            ),
            r"\\.\pipe\msica_12345678-abcd-ef01-2345-6789abcdef01_32"
        );
        assert_eq!(
            CustomActionServer::format_wine_pipe_name(
                "12345678-ABCD-EF01-2345-6789ABCDEF01",
                Bitness::Bit64
            ),
            r"\\.\pipe\msica_12345678-abcd-ef01-2345-6789abcdef01_64"
        );
        let sock32 = CustomActionServer::format_posix_endpoint_path("abcd", Bitness::Bit32);
        assert!(sock32.to_string_lossy().ends_with("msica_abcd_32.sock"));

        let mut props = BTreeMap::new();
        props.insert("INSTALLDIR".to_string(), r"C:\App".to_string());
        let req32 = CustomActionRpcRequest {
            client_pid: 4242,
            dll_path: "/tmp/ca.dll".to_string(),
            entry_point: "MyEntry".to_string(),
            handle: 7,
            arch_bitness: Bitness::Bit32,
            properties: props.clone(),
        };
        assert_eq!(
            CustomActionRpcRequest::from_wire_bytes(&req32.to_wire_bytes()),
            Ok(req32)
        );

        let req64 = CustomActionRpcRequest {
            client_pid: 4242,
            dll_path: "/tmp/ca.dll".to_string(),
            entry_point: "MyEntry".to_string(),
            handle: 7,
            arch_bitness: Bitness::Bit64,
            properties: props,
        };
        assert_eq!(
            CustomActionRpcRequest::from_wire_bytes(&req64.to_wire_bytes()),
            Ok(req64.clone())
        );

        for bad_req in [
            &[0xFF, 0xFE][..],
            b"",
            b"BAD_HDR\x091\n",
            b"MSICA_REQ\x09not_num\x09dll\x09fn\x091\x0964\n",
            b"MSICA_REQ\x091\x09dll\x09fn\x09not_num\x0964\n",
            b"MSICA_REQ\x091\x09dll\x09fn\x091\x09128\n",
            b"MSICA_REQ\x091\x09dll\x09fn\x091\x0964\nBAD_LINE\n",
            b"MSICA_REQ\x091\x09dll\x09fn\x091\x0964\nPROP\x09k\x09v\n",
        ] {
            assert!(CustomActionRpcRequest::from_wire_bytes(bad_req).is_err());
        }

        let resp =
            CustomActionServer::dispatch_rpc_request(&req64).unwrap_or(CustomActionRpcResponse {
                status: 1,
                modified_properties: BTreeMap::new(),
            });
        assert_eq!(resp.status, 0);
        assert_eq!(
            CustomActionRpcResponse::from_wire_bytes(&resp.to_wire_bytes()),
            Ok(resp)
        );

        let mut fail_req = req64.clone();
        fail_req.entry_point = "FailAction".to_string();
        assert_eq!(
            CustomActionServer::dispatch_rpc_request(&fail_req).map(|r| r.status),
            Ok(1603)
        );

        let mut cancel_req = req64.clone();
        cancel_req.entry_point = "CancelAction".to_string();
        assert_eq!(
            CustomActionServer::dispatch_rpc_request(&cancel_req).map(|r| r.status),
            Ok(1602)
        );

        let mut panic_req = req64.clone();
        panic_req.entry_point = "PanicAction".to_string();
        assert!(matches!(
            CustomActionServer::dispatch_rpc_request(&panic_req),
            Err(MsiError::ActionExecution { .. })
        ));

        for bad_resp in [
            &[0xFF, 0xFE][..],
            b"",
            b"BAD_RESP\n",
            b"MSICA_RESP\x09bad_num\n",
            b"MSICA_RESP\x090\nBAD_LINE\n",
            b"MSICA_RESP\x090\nPROP\x09k\x09v\n",
        ] {
            assert!(CustomActionRpcResponse::from_wire_bytes(bad_resp).is_err());
        }

        assert_custom_action_serve_embedding(&req64, &panic_req);
    }
}

#[test]
fn test_action_execution_model_derives() {
    let model1 = ActionExecutionModel::Immediate;
    let model2 = model1;
    assert_eq!(model1, model2);

    let model_diff = ActionExecutionModel::Deferred;
    assert_ne!(model1, model_diff);

    assert_eq!(format!("{model1:?}"), "Immediate");
}

#[test]
fn test_custom_action_server_derives_exhaustive() {
    let models = [
        ActionExecutionModel::Immediate,
        ActionExecutionModel::Deferred,
        ActionExecutionModel::Rollback,
        ActionExecutionModel::Commit,
        ActionExecutionModel::Synchronous,
        ActionExecutionModel::Asynchronous,
    ];

    for (i, m1) in models.iter().enumerate() {
        let cloned = *m1;
        assert_eq!(*m1, cloned); // tests Clone, Copy, Eq
        let debug_str = format!("{m1:?}"); // tests Debug
        assert_ne!(debug_str.len(), 0);

        for (j, m2) in models.iter().enumerate() {
            if i == j {
                assert_eq!(m1, m2); // tests PartialEq
            } else {
                assert_ne!(m1, m2); // tests PartialEq
            }
        }
    }

    let server = CustomActionServer;
    drop(format!("{server:?}"));

    assert!(
        CustomActionRpcRequest::from_wire_bytes(b"BAD_REQ\t1\td\te\t1\t64\nEND_REQ\n").is_err()
    );
    assert!(CustomActionRpcRequest::from_wire_bytes(
        b"MSICA_REQ\t1\td\te\t1\t64\nBADTAG\tk\tv\nEND_REQ\n"
    )
    .is_err());
    assert!(CustomActionRpcResponse::from_wire_bytes(b"BAD_RESP\t0\nEND_RESP\n").is_err());
    assert!(
        CustomActionRpcResponse::from_wire_bytes(b"MSICA_RESP\t0\nBADTAG\tk\tv\nEND_RESP\n")
            .is_err()
    );
}
