//! Non-Blocking Background Transaction Worker for GUI Progress & Cancellation.
//!
//! Decouples installation execution from the GUI event loop thread via typed MPSC channels,
//! enabling responsive progress bar updates and clean user-initiated rollback cancellation.

use crate::error::{MsiError, Result};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::{self, JoinHandle};

/// Real-time progress tick emitted by a [`BackgroundTransactionWorker`] to the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionProgressTick {
    /// Overall completion percentage (`0..=100`).
    pub percent: u32,
    /// Estimated seconds remaining until completion, if available.
    pub time_remaining_secs: Option<u32>,
    /// Current step index within the active phase (`Progress1`).
    pub progress1: u32,
    /// Total step count within the active phase (`Progress2`).
    pub progress2: u32,
    /// Formatted `ActionText` description currently executing.
    pub action_text: String,
}

/// Control command sent from the UI thread to a running [`BackgroundTransactionWorker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionWorkerCommand {
    /// Signals the transaction worker to abort execution and unwind rollback scripts.
    Cancel,
}

/// Handle managing a background installation thread, progress stream, and cancellation channel.
#[derive(Debug)]
pub struct BackgroundTransactionWorker {
    /// Receiver polling [`TransactionProgressTick`] updates from the worker thread.
    progress_rx: Receiver<TransactionProgressTick>,
    /// Sender transmitting [`TransactionWorkerCommand`] signals to the worker thread.
    command_tx: Sender<TransactionWorkerCommand>,
    /// Background OS thread join handle (`Some` until [`Self::join`] consumes it).
    pub(crate) worker_handle: Option<JoinHandle<Result<bool>>>,
    /// Most recently polled `ActionText` description.
    current_action_text: String,
    /// Most recently polled completion percentage (`0..=100`).
    current_percent: u32,
    /// Whether [`Self::request_cancel`] has successfully queued a cancel signal.
    cancelled: bool,
}

impl BackgroundTransactionWorker {
    /// Spawns a background worker thread executing a transactional installation closure.
    ///
    /// # Arguments
    ///
    /// * `task` - Closure receiving a progress [`Sender`] and cancellation [`Receiver`], returning `Ok(true)` if committed or `Ok(false)` if rolled back.
    ///
    /// # Returns
    ///
    /// Active [`BackgroundTransactionWorker`] connected to the spawned thread.
    #[must_use]
    pub fn spawn<F>(task: F) -> Self
    where
        F: FnOnce(
                Sender<TransactionProgressTick>,
                Receiver<TransactionWorkerCommand>,
            ) -> Result<bool>
            + Send
            + 'static,
    {
        let (tick_tx, tick_rx) = channel();
        let (cmd_tx, cmd_rx) = channel();
        let handle = thread::spawn(move || task(tick_tx, cmd_rx));

        Self {
            progress_rx: tick_rx,
            command_tx: cmd_tx,
            worker_handle: Some(handle),
            current_action_text: String::new(),
            current_percent: 0,
            cancelled: false,
        }
    }

    /// Drains pending progress ticks without blocking and caches the latest state.
    ///
    /// # Returns
    ///
    /// `Some(TransactionProgressTick)` with the newest tick if at least one arrived, or `None`.
    pub fn poll_progress(&mut self) -> Option<TransactionProgressTick> {
        let mut latest = None;
        while let Ok(tick) = self.progress_rx.try_recv() {
            self.current_percent = tick.percent;
            self.current_action_text.clone_from(&tick.action_text);
            latest = Some(tick);
        }
        latest
    }

    /// Sends [`TransactionWorkerCommand::Cancel`] to the background worker thread.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the cancel command was queued onto the worker channel.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WorkerIpcError`] if the worker thread has already dropped its command receiver.
    pub fn request_cancel(&mut self) -> Result<()> {
        self.command_tx
            .send(TransactionWorkerCommand::Cancel)
            .map_err(|e| MsiError::WorkerIpcError {
                reason: format!("failed to send cancel command to transaction worker: {e}"),
            })?;
        self.cancelled = true;
        Ok(())
    }

    /// Returns whether cancellation has been requested on this worker.
    ///
    /// # Returns
    ///
    /// `true` if [`Self::request_cancel`] succeeded.
    #[must_use]
    pub const fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Returns the latest polled completion percentage (`0..=100`).
    ///
    /// # Returns
    ///
    /// Cached progress percentage from the most recent [`Self::poll_progress`] call.
    #[must_use]
    pub const fn current_percent(&self) -> u32 {
        self.current_percent
    }

    /// Returns the latest polled `ActionText` description string.
    ///
    /// # Returns
    ///
    /// String slice describing the most recently reported action.
    #[must_use]
    pub fn current_action_text(&self) -> &str {
        &self.current_action_text
    }

    /// Blocks until the background worker thread finishes and returns its commit outcome.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if the transaction committed, `Ok(false)` if cancelled/rolled back or if no handle was present.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PanicBoundary`] if the worker thread panicked, or propagates the worker's [`MsiError`].
    pub fn join(mut self) -> Result<bool> {
        if let Some(handle) = self.worker_handle.take() {
            handle.join().map_err(|_| MsiError::PanicBoundary {
                message: "background transaction worker thread panicked".to_string(),
            })?
        } else {
            Ok(false)
        }
    }
}
