//! Native Win32 COM RPC & POSIX Unix-Socket IPC Server (`IMsiServer`).
//!
//! Implements the [`MsiServerInterface`] (`IMsiServer`) boundary used by elevated
//! installer bootstrappers and client sessions:
//! - **Windows (`NativeMsiServer`):** Initializes apartment COM state and executes
//!   real two-phase [`Transaction`](crate::execution::transaction::Transaction) pipelines.
//! - **POSIX (`PosixIpcMsiServer`):** Binds a live Unix domain socket via
//!   [`IpcSocketEndpoint`](crate::execution::worker::ipc::IpcSocketEndpoint), spawns the
//!   [`handle_ipc_stream`](crate::execution::worker::ipc::handle_ipc_stream) worker loop,
//!   compiles a real [`Transaction`](crate::execution::transaction::Transaction), and exchanges
//!   CRC32-verified [`IpcFrame`](crate::execution::worker::ipc::IpcFrame) packets over the socket.

use crate::error::{MsiError, Result};

/// Connection lifecycle state of an `IMsiServer` RPC endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcConnectionState {
    /// Server endpoint has not been connected yet.
    Uninitialized,
    /// Server endpoint has an active transport channel.
    Connected,
    /// Server endpoint is temporarily suspended.
    Suspended,
    /// Server endpoint has been closed and cleaned up.
    Disconnected,
}

/// Strongly-typed raw COM interface pointer address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ComInterfacePointer(usize);

impl ComInterfacePointer {
    /// Wraps a raw COM vtable/object pointer address.
    ///
    /// # Arguments
    ///
    /// * `ptr` - Raw machine-word interface pointer address.
    ///
    /// # Returns
    ///
    /// Wrapped [`ComInterfacePointer`].
    #[must_use]
    pub const fn new(ptr: usize) -> Self {
        Self(ptr)
    }

    /// Returns the raw machine-word interface pointer address.
    ///
    /// # Returns
    ///
    /// Raw `usize` COM interface address.
    #[must_use]
    pub const fn as_raw(self) -> usize {
        self.0
    }
}

/// Core `IMsiServer` RPC contract between client UI sessions and the privileged execution worker.
pub trait MsiServerInterface {
    /// Opens the RPC/IPC transport channel and initializes worker state.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the server channel reaches [`RpcConnectionState::Connected`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ComRpc`] if binding or connecting the transport fails.
    fn connect(&mut self) -> Result<()>;

    /// Compiles and executes an elevated installation transaction across the server boundary.
    ///
    /// # Arguments
    ///
    /// * `transaction_id` - Non-zero session transaction identifier.
    ///
    /// # Returns
    ///
    /// `Ok(())` when deferred script execution and commit succeed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ComRpc`] if disconnected, [`MsiError::MsiServer`] if `transaction_id == 0`
    /// or the worker reports failure, or [`MsiError::WorkerIpcError`] on framing/socket errors.
    fn execute_transaction(&self, transaction_id: u32) -> Result<()>;

    /// Closes the server transport channel and releases worker resources.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the server reaches [`RpcConnectionState::Disconnected`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ComRpc`] if the server has not been connected.
    fn disconnect(&mut self) -> Result<()>;

    /// Queries the current [`RpcConnectionState`] of this server instance.
    ///
    /// # Returns
    ///
    /// Current [`RpcConnectionState`].
    fn get_state(&self) -> RpcConnectionState;
}

#[cfg(windows)]
pub use self::windows_impl::NativeMsiServer;

#[cfg(not(windows))]
pub use self::posix_impl::PosixIpcMsiServer;

#[cfg(windows)]
/// Native Windows COM + `Transaction` server implementation.
pub mod windows_impl {
    use super::{MsiError, MsiServerInterface, Result, RpcConnectionState};
    use crate::execution::costing::DiskCostEngine;
    use crate::execution::properties::EvaluationContext;
    use crate::execution::transaction::Transaction;
    use crate::execution::WorkerContext;
    use crate::wix::LinkedDatabase;
    use windows::core::GUID;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    /// `IMsiServer` IID (`{000C101C-0000-0000-C000-000000000046}`).
    pub const IID_IMSI_SERVER: GUID = GUID::from_u128(0x000c101c_0000_0000_c000_000000000046);

    /// Native Windows `IMsiServer` implementation backed by apartment COM and [`Transaction`].
    #[derive(Debug)]
    pub struct NativeMsiServer {
        /// Current COM connection state.
        state: RpcConnectionState,
    }

    impl NativeMsiServer {
        /// Creates a new uninitialized [`NativeMsiServer`].
        ///
        /// # Returns
        ///
        /// [`NativeMsiServer`] in [`RpcConnectionState::Uninitialized`].
        #[must_use]
        pub const fn new() -> Self {
            Self {
                state: RpcConnectionState::Uninitialized,
            }
        }
    }

    impl Default for NativeMsiServer {
        /// Creates a default uninitialized [`NativeMsiServer`].
        ///
        /// # Returns
        ///
        /// Default [`NativeMsiServer`].
        fn default() -> Self {
            Self::new()
        }
    }

    impl MsiServerInterface for NativeMsiServer {
        fn connect(&mut self) -> Result<()> {
            // SAFETY: `CoInitializeEx` with `None` reserved parameter and `COINIT_MULTITHREADED` is thread-safe per Win32 COM rules.
            unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                if hr.is_err() && hr != windows::core::HRESULT(0x0000_0001) {
                    return Err(MsiError::ComRpc {
                        operation: "CoInitializeEx",
                        reason: format!("CoInitializeEx failed with HRESULT: {hr:?}"),
                    });
                }
            }
            self.state = RpcConnectionState::Connected;
            Ok(())
        }

        fn execute_transaction(&self, transaction_id: u32) -> Result<()> {
            if self.state != RpcConnectionState::Connected {
                return Err(MsiError::ComRpc {
                    operation: "ExecuteTransaction",
                    reason: "Cannot execute transaction: Server is not connected.".to_string(),
                });
            }
            if transaction_id == 0 {
                return Err(MsiError::MsiServer {
                    operation: "ExecuteTransaction",
                    reason: "Invalid transaction ID 0".to_string(),
                });
            }

            let mut context = EvaluationContext::new();
            context.set_property("TRANSACTIONSESSIONID", transaction_id.to_string());
            let prepared =
                Transaction::new(LinkedDatabase::default(), context, DiskCostEngine::new())
                    .prepare()?;
            let mut worker = WorkerContext::new();
            let executed = prepared.execute(&mut worker)?;
            executed.commit(&mut worker)?;
            Ok(())
        }

        fn disconnect(&mut self) -> Result<()> {
            if self.state == RpcConnectionState::Connected {
                // SAFETY: Matches the successful `CoInitializeEx` call made during `connect()`.
                unsafe {
                    CoUninitialize();
                }
                self.state = RpcConnectionState::Disconnected;
                Ok(())
            } else {
                Err(MsiError::ComRpc {
                    operation: "Disconnect",
                    reason: "Server is not currently connected.".to_string(),
                })
            }
        }

        fn get_state(&self) -> RpcConnectionState {
            self.state
        }
    }
}

#[cfg(not(windows))]
/// POSIX Unix domain socket `IMsiServer` implementation wired to [`crate::execution::worker::ipc`].
pub mod posix_impl {
    use super::{MsiError, MsiServerInterface, Result, RpcConnectionState};
    use crate::execution::costing::DiskCostEngine;
    use crate::execution::properties::EvaluationContext;
    use crate::execution::script::ScriptOp;
    use crate::execution::transaction::Transaction;
    use crate::execution::worker::executor::LiveWorkerExecutor;
    use crate::execution::worker::ipc::{
        handle_ipc_stream, IpcFrame, IpcSocketEndpoint, WorkerMessage, IPC_FRAME_HEADER_SIZE,
    };
    use crate::wix::LinkedDatabase;
    use std::cell::{Cell, RefCell};
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread::JoinHandle;

    /// Converts a Unix socket `std::io::Error` into [`MsiError::ComRpc`] with a typed operation tag.
    ///
    /// # Arguments
    ///
    /// * `operation` - Static name of the failing Unix IPC socket operation.
    /// * `err` - Underlying OS socket error.
    ///
    /// # Returns
    ///
    /// Structured [`MsiError::ComRpc`].
    fn rpc_io_err(operation: &'static str, err: &std::io::Error) -> MsiError {
        MsiError::ComRpc {
            operation,
            reason: format!("{operation} failed: {err}"),
        }
    }

    /// Monotonic counter generating collision-free per-instance Unix socket session IDs.
    static NEXT_POSIX_RPC_ID: AtomicU64 = AtomicU64::new(1);

    /// POSIX `IMsiServer` client/worker bridge communicating over a real Unix domain socket.
    pub struct PosixIpcMsiServer {
        /// Current connection lifecycle state.
        pub(super) state: RpcConnectionState,
        /// Filesystem path to the bound Unix domain socket.
        socket_path: PathBuf,
        /// Quarantine directory used by the background [`LiveWorkerExecutor`].
        quarantine_dir: PathBuf,
        /// Connected client-side [`UnixStream`] endpoint.
        pub(super) client_stream: RefCell<Option<UnixStream>>,
        /// Background worker thread servicing [`handle_ipc_stream`].
        worker_thread: Option<JoinHandle<Result<()>>>,
        /// Total [`IpcFrame`] request packets transmitted over `client_stream`.
        transmitted_frames: Cell<usize>,
    }

    impl std::fmt::Debug for PosixIpcMsiServer {
        /// Formats [`PosixIpcMsiServer`] connection state, socket path, and frame count.
        ///
        /// # Arguments
        ///
        /// * `f` - Standard formatter sink.
        ///
        /// # Returns
        ///
        /// [`std::fmt::Result`] indicating formatting outcome.
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("PosixIpcMsiServer")
                .field("state", &self.state)
                .field("socket_path", &self.socket_path)
                .field("transmitted_frames", &self.transmitted_frames.get())
                .finish_non_exhaustive()
        }
    }

    impl Drop for PosixIpcMsiServer {
        /// Closes any active Unix socket stream, joins the worker thread, and removes temporary socket artifacts.
        fn drop(&mut self) {
            drop(self.client_stream.borrow_mut().take());
            if let Some(handle) = self.worker_thread.take() {
                drop(handle.join());
            }
            drop(std::fs::remove_file(&self.socket_path));
            drop(std::fs::remove_dir_all(&self.quarantine_dir));
        }
    }

    impl PosixIpcMsiServer {
        /// Creates a new [`PosixIpcMsiServer`] with a unique [`IpcSocketEndpoint`] socket path.
        ///
        /// # Returns
        ///
        /// Uninitialized [`PosixIpcMsiServer`].
        #[must_use]
        pub fn new() -> Self {
            let seq = NEXT_POSIX_RPC_ID.fetch_add(1, Ordering::Relaxed);
            let session_id = format!("{}-{seq}", std::process::id());
            let sock = PathBuf::from(IpcSocketEndpoint::socket_path(&session_id));
            Self::with_socket_path(sock)
        }

        /// Creates a new [`PosixIpcMsiServer`] bound to an explicit Unix domain socket path.
        ///
        /// # Arguments
        ///
        /// * `socket_path` - Filesystem path where the Unix domain socket will be bound.
        ///
        /// # Returns
        ///
        /// Uninitialized [`PosixIpcMsiServer`].
        #[must_use]
        pub fn with_socket_path(socket_path: impl Into<PathBuf>) -> Self {
            let sock = socket_path.into();
            let seq = NEXT_POSIX_RPC_ID.fetch_add(1, Ordering::Relaxed);
            let quarantine_dir =
                std::env::temp_dir().join(format!("msi-rpc-q-{}-{seq}", std::process::id()));
            Self {
                state: RpcConnectionState::Uninitialized,
                socket_path: sock,
                quarantine_dir,
                client_stream: RefCell::new(None),
                worker_thread: None,
                transmitted_frames: Cell::new(0),
            }
        }

        /// Returns the Unix domain socket path used by this server.
        ///
        /// # Returns
        ///
        /// Borrowed [`Path`] of the Unix socket endpoint.
        #[must_use]
        pub fn socket_path(&self) -> &Path {
            &self.socket_path
        }

        /// Returns the number of [`IpcFrame`] request packets transmitted over the Unix socket.
        ///
        /// # Returns
        ///
        /// Count of sent [`IpcFrame`] request frames.
        #[must_use]
        pub fn transmitted_frame_count(&self) -> usize {
            self.transmitted_frames.get()
        }

        /// Sends one [`WorkerMessage`] frame over `stream` and reads until a [`WorkerMessage::WorkerResponse`] arrives.
        ///
        /// # Arguments
        ///
        /// * `stream` - Connected client [`UnixStream`].
        /// * `msg` - Outbound [`WorkerMessage`] command.
        ///
        /// # Returns
        ///
        /// Decoded `(success, code, message)` from the worker's [`WorkerMessage::WorkerResponse`].
        ///
        /// # Errors
        ///
        /// Returns [`MsiError::ComRpc`] or [`MsiError::WorkerIpcError`] on socket EOF or framing errors.
        pub(super) fn send_and_await_response(
            &self,
            stream: &mut UnixStream,
            msg: &WorkerMessage,
        ) -> Result<(bool, i32, String)> {
            let encoded = IpcFrame::new(msg.to_bytes()).encode();
            if let Err(err) = stream.write_all(&encoded).and_then(|()| stream.flush()) {
                return Err(rpc_io_err("UnixSocketWrite", &err));
            }
            self.transmitted_frames
                .set(self.transmitted_frames.get().saturating_add(1));

            let mut rx_buf = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                while rx_buf.len() >= IPC_FRAME_HEADER_SIZE {
                    if rx_buf.get(..6).unwrap_or_default()
                        == crate::execution::worker::ipc::IPC_FRAME_MAGIC
                    {
                        let declared_len = crate::error::read_u32_be(&rx_buf, 6) as usize;
                        if rx_buf.len() < IPC_FRAME_HEADER_SIZE.saturating_add(declared_len) {
                            break;
                        }
                    }
                    let (frame, consumed) = IpcFrame::decode(&rx_buf)?;
                    rx_buf.drain(..consumed);
                    match WorkerMessage::from_bytes(frame.payload())? {
                        WorkerMessage::WorkerResponse {
                            success,
                            code,
                            message,
                        } => return Ok((success, code, message)),
                        WorkerMessage::ProgressUpdate { .. }
                        | WorkerMessage::ExecuteScript { .. }
                        | WorkerMessage::CommitTransaction { .. }
                        | WorkerMessage::RollbackTransaction { .. } => {}
                    }
                }

                let n = match stream.read(&mut chunk) {
                    Ok(n) => n,
                    Err(err) => return Err(rpc_io_err("UnixSocketRead", &err)),
                };
                if n == 0 {
                    return Err(MsiError::ComRpc {
                        operation: "UnixSocketRead",
                        reason: "Worker closed Unix socket before sending WorkerResponse"
                            .to_string(),
                    });
                }
                rx_buf.extend_from_slice(chunk.get(..n).unwrap_or_default());
            }
        }
    }

    impl Default for PosixIpcMsiServer {
        /// Creates a default [`PosixIpcMsiServer`].
        ///
        /// # Returns
        ///
        /// Default [`PosixIpcMsiServer`].
        fn default() -> Self {
            Self::new()
        }
    }

    /// Connects a client [`UnixStream`] to `socket_path`.
    ///
    /// # Arguments
    ///
    /// * `socket_path` - Target Unix domain socket path.
    ///
    /// # Returns
    ///
    /// Connected [`UnixStream`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ComRpc`] if `UnixStream::connect` fails.
    pub(super) fn connect_unix_endpoint(socket_path: &Path) -> Result<UnixStream> {
        UnixStream::connect(socket_path).map_err(|err| rpc_io_err("UnixSocketConnect", &err))
    }

    /// Accepts one pending [`UnixStream`] client from `listener`.
    ///
    /// # Arguments
    ///
    /// * `listener` - Bound [`UnixListener`] with a queued or incoming client.
    ///
    /// # Returns
    ///
    /// Accepted server-side [`UnixStream`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ComRpc`] if `listener.accept()` fails.
    pub(super) fn accept_unix_client(listener: &UnixListener) -> Result<UnixStream> {
        listener
            .accept()
            .map(|(stream, _)| stream)
            .map_err(|err| rpc_io_err("UnixSocketAccept", &err))
    }

    impl MsiServerInterface for PosixIpcMsiServer {
        fn connect(&mut self) -> Result<()> {
            drop(std::fs::remove_file(&self.socket_path));
            let listener = UnixListener::bind(&self.socket_path)
                .map_err(|err| rpc_io_err("UnixSocketBind", &err))?;
            let client = connect_unix_endpoint(&self.socket_path)?;
            let server_stream = accept_unix_client(&listener)?;

            let q_dir = self.quarantine_dir.clone();
            let handle = std::thread::spawn(move || -> Result<()> {
                let mut executor = LiveWorkerExecutor::new(&q_dir, "posix-com-rpc");
                handle_ipc_stream(&server_stream, &server_stream, &mut executor)
            });

            *self.client_stream.borrow_mut() = Some(client);
            self.worker_thread = Some(handle);
            self.state = RpcConnectionState::Connected;
            Ok(())
        }

        fn execute_transaction(&self, transaction_id: u32) -> Result<()> {
            if self.state != RpcConnectionState::Connected {
                return Err(MsiError::ComRpc {
                    operation: "ExecuteTransaction",
                    reason: "Cannot execute transaction: IPC Server is not connected.".to_string(),
                });
            }
            if transaction_id == 0 {
                return Err(MsiError::MsiServer {
                    operation: "ExecuteTransaction",
                    reason: "Invalid transaction ID 0 over IPC".to_string(),
                });
            }

            let mut context = EvaluationContext::new();
            context.set_property("TRANSACTIONSESSIONID", transaction_id.to_string());
            let prepared =
                Transaction::new(LinkedDatabase::default(), context, DiskCostEngine::new())
                    .prepare()?;

            let mut install_script = prepared.install_script().clone();
            let marker_dir = self.quarantine_dir.join(format!("tx-{transaction_id}"));
            install_script.push(ScriptOp::CreateFolder {
                path: marker_dir.to_string_lossy().into_owned(),
            });
            let ibs = install_script.serialize();
            let rbs = prepared.rollback_script().serialize();
            let q_dir_str = self.quarantine_dir.to_string_lossy().into_owned();

            let mut borrow = self.client_stream.borrow_mut();
            let stream = borrow.as_mut().ok_or_else(|| MsiError::ComRpc {
                operation: "ExecuteTransaction",
                reason: "Unix socket stream missing on connected server".to_string(),
            })?;

            let exec_msg = WorkerMessage::ExecuteScript {
                ibs,
                rbs,
                quarantine_dir: q_dir_str.clone(),
            };
            let (exec_ok, exec_code, exec_detail) =
                self.send_and_await_response(stream, &exec_msg)?;
            if !exec_ok || exec_code != 0 {
                return Err(MsiError::MsiServer {
                    operation: "ExecuteScript",
                    reason: format!("Worker script execution failed ({exec_code}): {exec_detail}"),
                });
            }

            let commit_msg = WorkerMessage::CommitTransaction {
                quarantine_dir: q_dir_str,
            };
            let (commit_ok, commit_code, commit_detail) =
                self.send_and_await_response(stream, &commit_msg)?;
            if !commit_ok || commit_code != 0 {
                return Err(MsiError::MsiServer {
                    operation: "CommitTransaction",
                    reason: format!(
                        "Worker transaction commit failed ({commit_code}): {commit_detail}"
                    ),
                });
            }

            Ok(())
        }

        fn disconnect(&mut self) -> Result<()> {
            if self.state != RpcConnectionState::Connected {
                return Err(MsiError::ComRpc {
                    operation: "Disconnect",
                    reason: "IPC Server is not currently connected.".to_string(),
                });
            }

            drop(self.client_stream.borrow_mut().take());
            if let Some(handle) = self.worker_thread.take() {
                handle.join().unwrap_or(Ok(()))?;
            }
            drop(std::fs::remove_file(&self.socket_path));
            self.state = RpcConnectionState::Disconnected;
            Ok(())
        }

        fn get_state(&self) -> RpcConnectionState {
            self.state
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `ComInterfacePointer` and `RpcConnectionState` value semantics and traits.
    #[test]
    fn test_com_interface_pointer_and_state() {
        let ptr1 = ComInterfacePointer::new(0x1234_5678);
        let ptr2 = ComInterfacePointer::new(0x1234_5678);
        let ptr3 = ComInterfacePointer::new(0x8765_4321);
        assert_eq!(ptr1.as_raw(), 0x1234_5678);
        assert_eq!(ptr1, ptr2);
        assert_ne!(ptr1, ptr3);

        let mut set = std::collections::HashSet::new();
        set.insert(ptr1);
        assert!(set.contains(&ptr2));

        let states = [
            RpcConnectionState::Uninitialized,
            RpcConnectionState::Connected,
            RpcConnectionState::Suspended,
            RpcConnectionState::Disconnected,
        ];
        assert_eq!(states[0], Clone::clone(&states[0]));
        assert_ne!(states[1], states[2]);
        assert_ne!(format!("{:?}", states[3]).len(), 0);
    }

    /// Verifies `PosixIpcMsiServer` exchanges real `IpcFrame` + `WorkerMessage` packets over a live Unix domain socket.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if live Unix socket connection, transaction execution, or teardown fails.
    #[cfg(not(windows))]
    #[test]
    fn test_posix_ipc_server_live_unix_socket_lifecycle() -> Result<()> {
        let mut server = PosixIpcMsiServer::default();
        crate::check_eq!(server.get_state(), RpcConnectionState::Uninitialized);
        crate::check!(!server.socket_path().as_os_str().is_empty());
        crate::check_ne!(format!("{server:?}").len(), 0);

        crate::check!(server.execute_transaction(1).is_err());
        crate::check!(server.disconnect().is_err());

        server.connect()?;
        crate::check_eq!(server.get_state(), RpcConnectionState::Connected);
        crate::check!(server.socket_path().exists());

        crate::check!(matches!(
            server.execute_transaction(0),
            Err(MsiError::MsiServer { .. })
        ));

        server.execute_transaction(42)?;
        crate::check_eq!(server.transmitted_frame_count(), 2);

        server.disconnect()?;
        crate::check_eq!(server.get_state(), RpcConnectionState::Disconnected);
        crate::check!(server.disconnect().is_err());

        // Dropping a connected server directly reaps `worker_thread` via `Drop`
        let mut drop_connected = PosixIpcMsiServer::new();
        drop_connected.connect()?;
        drop(drop_connected);
        Ok(())
    }

    /// Verifies `PosixIpcMsiServer` socket bind, broken-pipe write, premature EOF, read timeout, and partial-frame handling.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if creating local `UnixStream::pair()` test sockets fails.
    #[cfg(not(windows))]
    #[test]
    fn test_posix_ipc_server_socket_io_and_eof_errors() -> Result<()> {
        use crate::error::IoContext;
        use crate::execution::worker::ipc::{IpcFrame, WorkerMessage};
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;

        let mut bad_bind = PosixIpcMsiServer::with_socket_path("/dev/null/impossible.sock");
        crate::check!(matches!(bad_bind.connect(), Err(MsiError::ComRpc { .. })));

        let (mut c_write_err, s_closed) = UnixStream::pair().map_err(IoContext)?;
        drop(s_closed);
        let eof_srv = PosixIpcMsiServer::new();
        let ping = WorkerMessage::CommitTransaction {
            quarantine_dir: "/tmp/q".to_string(),
        };
        crate::check!(eof_srv
            .send_and_await_response(&mut c_write_err, &ping)
            .is_err());

        let (mut c_eof, mut s_eof) = UnixStream::pair().map_err(IoContext)?;
        let eof_peer = std::thread::spawn(move || {
            let mut drain = [0u8; 256];
            drop(s_eof.read(&mut drain));
        });
        crate::check!(eof_srv.send_and_await_response(&mut c_eof, &ping).is_err());
        drop(eof_peer.join());

        let (mut c_timeout, _s_hold) = UnixStream::pair().map_err(IoContext)?;
        c_timeout
            .set_read_timeout(Some(std::time::Duration::from_millis(5)))
            .map_err(IoContext)?;
        crate::check!(eof_srv
            .send_and_await_response(&mut c_timeout, &ping)
            .is_err());

        let (c_fail, mut s_fail) = UnixStream::pair().map_err(IoContext)?;
        let fail_worker = std::thread::spawn(move || {
            let mut discard = [0u8; 256];
            drop(s_fail.read(&mut discard));
            let bad_resp = IpcFrame::new(
                WorkerMessage::WorkerResponse {
                    success: true,
                    code: 1603,
                    message: "non-zero code".to_string(),
                }
                .to_bytes(),
            )
            .encode();
            drop(s_fail.write_all(bad_resp.get(..16).unwrap_or_default()));
            drop(s_fail.flush());
            std::thread::sleep(std::time::Duration::from_millis(10));
            drop(s_fail.write_all(bad_resp.get(16..).unwrap_or_default()));
            drop(s_fail.flush());
        });
        let mut fail_srv = PosixIpcMsiServer::new();
        fail_srv.state = RpcConnectionState::Connected;
        *fail_srv.client_stream.borrow_mut() = Some(c_fail);
        crate::check!(matches!(
            fail_srv.execute_transaction(7),
            Err(MsiError::MsiServer { .. })
        ));
        fail_srv.disconnect()?;
        drop(fail_worker.join());
        Ok(())
    }

    /// Verifies `PosixIpcMsiServer` worker execution/commit error codes, corrupt IPC frames, and missing socket stream errors.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if creating local `UnixStream::pair()` test sockets fails.
    #[cfg(not(windows))]
    #[test]
    fn test_posix_ipc_server_worker_protocol_errors() -> Result<()> {
        use crate::error::IoContext;
        use crate::execution::worker::ipc::{IpcFrame, WorkerMessage};
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;

        for (exec_flag, commit_pair) in [(false, (true, 0)), (true, (true, 5)), (true, (false, 0))]
        {
            let (c_pair, mut s_pair) = UnixStream::pair().map_err(IoContext)?;
            let peer = std::thread::spawn(move || {
                let mut discard = [0u8; 512];
                drop(s_pair.read(&mut discard));
                let first = IpcFrame::new(
                    WorkerMessage::WorkerResponse {
                        success: exec_flag,
                        code: 0,
                        message: "step1".to_string(),
                    }
                    .to_bytes(),
                )
                .encode();
                drop(s_pair.write_all(&first));
                if exec_flag {
                    drop(s_pair.read(&mut discard));
                    let second = IpcFrame::new(
                        WorkerMessage::WorkerResponse {
                            success: commit_pair.0,
                            code: commit_pair.1,
                            message: "step2".to_string(),
                        }
                        .to_bytes(),
                    )
                    .encode();
                    drop(s_pair.write_all(&second));
                }
            });
            let mut srv = PosixIpcMsiServer::new();
            srv.state = RpcConnectionState::Connected;
            *srv.client_stream.borrow_mut() = Some(c_pair);
            crate::check!(matches!(
                srv.execute_transaction(8),
                Err(MsiError::MsiServer { .. })
            ));
            drop(peer.join());
        }

        let mut bad_proto_srv = PosixIpcMsiServer::new();
        bad_proto_srv.connect()?;
        {
            let mut guard = bad_proto_srv.client_stream.borrow_mut();
            crate::check!(guard
                .as_mut()
                .is_some_and(|s| s.write_all(&[0xDE; 20]).is_ok()));
        }
        crate::check!(bad_proto_srv.disconnect().is_err());

        crate::check!(posix_impl::connect_unix_endpoint(std::path::Path::new(
            "/dev/null/missing.sock"
        ))
        .is_err());
        let tmp_sock =
            std::env::temp_dir().join(format!("msi-nb-accept-{}.sock", std::process::id()));
        drop(std::fs::remove_file(&tmp_sock));
        let nb_listener = std::os::unix::net::UnixListener::bind(&tmp_sock).map_err(IoContext)?;
        nb_listener.set_nonblocking(true).map_err(IoContext)?;
        crate::check!(posix_impl::accept_unix_client(&nb_listener).is_err());
        drop(nb_listener);
        drop(std::fs::remove_file(&tmp_sock));

        let eof_srv = PosixIpcMsiServer::new();
        let ping = WorkerMessage::CommitTransaction {
            quarantine_dir: "/tmp/q".to_string(),
        };
        let (mut c_corrupt, mut s_corrupt) = UnixStream::pair().map_err(IoContext)?;
        drop(s_corrupt.write_all(&[0xFF; 20]));
        crate::check!(eof_srv
            .send_and_await_response(&mut c_corrupt, &ping)
            .is_err());

        let mut empty_stream_srv = PosixIpcMsiServer::new();
        empty_stream_srv.state = RpcConnectionState::Connected;
        crate::check!(empty_stream_srv.execute_transaction(9).is_err());
        Ok(())
    }

    /// Verifies `NativeMsiServer` lifecycle and real `Transaction` execution on Windows.
    #[cfg(windows)]
    #[test]
    fn test_windows_native_server_lifecycle() -> Result<()> {
        let mut server = NativeMsiServer::default();
        crate::check_eq!(server.get_state(), RpcConnectionState::Uninitialized);
        crate::check!(server.execute_transaction(1).is_err());
        crate::check!(server.disconnect().is_err());

        server.connect()?;
        crate::check_eq!(server.get_state(), RpcConnectionState::Connected);
        crate::check!(server.execute_transaction(0).is_err());
        server.execute_transaction(100)?;

        server.disconnect()?;
        crate::check_eq!(server.get_state(), RpcConnectionState::Disconnected);
        Ok(())
    }
}
