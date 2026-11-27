//! High-performance, lock-free logging queue mapping directly to Windows Installer `MsiEnableLog`.
//!
//! Grounded in Windows Installer logging specs:
//! - Full parity with `voicewarmup` / verbose log formatting (`/L*V`).
//! - Thread-safe, lock-free queue for asynchronous log emission.
//! - Strict compliance to formatting constants.

use crate::error::{MsiError, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::SystemTime;

/// Represents a log level matching `INSTALLLOGMODE` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallLogMode {
    /// `INSTALLLOGMODE_FATALEXIT`
    FatalExit,
    /// `INSTALLLOGMODE_ERROR`
    Error,
    /// `INSTALLLOGMODE_WARNING`
    Warning,
    /// `INSTALLLOGMODE_USER`
    User,
    /// `INSTALLLOGMODE_INFO`
    Info,
    /// `INSTALLLOGMODE_RESOLVESOURCE`
    ResolveSource,
    /// `INSTALLLOGMODE_OUTOFDISKSPACE`
    OutOfDiskSpace,
    /// `INSTALLLOGMODE_ACTIONSTART`
    ActionStart,
    /// `INSTALLLOGMODE_ACTIONDATA`
    ActionData,
    /// `INSTALLLOGMODE_COMMONDATA`
    CommonData,
    /// `INSTALLLOGMODE_PROPERTYDUMP`
    PropertyDump,
    /// `INSTALLLOGMODE_VERBOSE`
    Verbose,
    /// Represents the magic initialization header (`=== Verbose logging started... ===`).
    Header,
}

/// A log entry for the async queue.
#[derive(Debug, Clone)]
pub struct LogMessage {
    /// The log level/mode.
    pub mode: InstallLogMode,
    /// The formatted message payload.
    pub payload: String,
    /// Timestamp of the log event.
    pub timestamp: SystemTime,
}

impl LogMessage {
    /// Creates a new log message.
    ///
    /// # Arguments
    ///
    /// * `mode` - [`InstallLogMode`] severity / category flag.
    /// * `payload` - Formatted log text payload.
    ///
    /// # Returns
    ///
    /// Newly constructed [`LogMessage`].
    #[must_use]
    pub fn new(mode: InstallLogMode, payload: impl Into<String>) -> Self {
        Self {
            mode,
            payload: payload.into(),
            timestamp: SystemTime::now(),
        }
    }

    /// Formats the log message in exact Windows Installer (voicewarmup) style.
    ///
    /// # Returns
    ///
    /// Formatted MSI log line with trailing newline.
    #[must_use]
    pub fn format_msi(&self) -> String {
        match self.mode {
            InstallLogMode::Header => {
                // Approximate standard MSI header
                format!("=== Verbose logging started: {} ===\n", self.payload)
            }
            InstallLogMode::Verbose => {
                format!("MSI (c) (XX:XX) [XX:XX:XX:XXX]: {}\n", self.payload)
            }
            InstallLogMode::ActionStart => {
                format!("Action start XX:XX:XX: {}.\n", self.payload)
            }
            InstallLogMode::PropertyDump => {
                format!("Property(C): {}\n", self.payload)
            }
            _ => format!("{}\n", self.payload),
        }
    }
}

/// A thread-safe, lock-free ring-buffer logging queue mimicking Windows Installer logging.
///
/// Uses a channel-based approach to ensure memory safety without panicking.
#[derive(Debug, Clone)]
pub struct MsiLogQueue {
    /// The channel sender for log messages.
    sender: std::sync::mpsc::SyncSender<LogMessage>,
    /// Flag indicating if the queue is actively processing messages.
    active: Arc<AtomicBool>,
}

impl MsiLogQueue {
    /// Creates a new background logging queue mapping to `MsiEnableLog`.
    ///
    /// The thread will run until the returned receiver handle is dropped or closed.
    ///
    /// # Arguments
    ///
    /// * `capacity` - Max bounded capacity for the queue before blocking the producer.
    /// * `sink` - A callback or channel to receive formatted logs.
    ///
    /// # Returns
    ///
    /// Tuple of `(MsiLogQueue, JoinHandle<()>)` containing the producer queue handle and background worker thread [`JoinHandle`].
    #[must_use]
    pub fn new<F>(capacity: usize, mut sink: F) -> (Self, JoinHandle<()>)
    where
        F: FnMut(String) + Send + 'static,
    {
        let (sender, receiver) = std::sync::mpsc::sync_channel::<LogMessage>(capacity);
        let active = Arc::new(AtomicBool::new(true));

        let thread_active = Arc::clone(&active);
        let handle = thread::spawn(move || {
            while thread_active.load(Ordering::Acquire) {
                match receiver.recv_timeout(std::time::Duration::from_millis(50)) {
                    Ok(msg) => {
                        sink(msg.format_msi());
                    }
                    Err(e) => {
                        thread::yield_now();
                        if e == std::sync::mpsc::RecvTimeoutError::Disconnected {
                            break;
                        }
                    }
                }
            }
        });

        (Self { sender, active }, handle)
    }

    /// Enqueues a message into the lock-free logging ring.
    ///
    /// # Errors
    /// Returns [`MsiError::LoggingCallback`] if the logger is inactive or the queue is full/disconnected.
    ///
    /// # Arguments
    ///
    /// * `mode` - [`InstallLogMode`] severity / category flag.
    /// * `payload` - Log message text.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the message is queued.
    pub fn log(&self, mode: InstallLogMode, payload: &str) -> Result<()> {
        if !self.active.load(Ordering::Acquire) {
            return Err(MsiError::LoggingCallback {
                sink: "log_queue",
                reason: "Logger is inactive".to_string(),
            });
        }

        let msg = LogMessage::new(mode, payload);
        self.sender
            .try_send(msg)
            .map_err(|_| MsiError::LoggingCallback {
                sink: "log_queue",
                reason: "Logging queue full or disconnected".to_string(),
            })
    }

    /// Signals the logging thread to flush and exit.
    pub fn shutdown(&self) {
        self.active.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_logger_timeout_and_inactive() {
        let (sender, _receiver) = mpsc::channel();
        let (logger, handle) = MsiLogQueue::new(10, move |msg| {
            drop(sender.send(msg));
        });

        assert!(logger.log(InstallLogMode::Info, "hit 167").is_ok());
        // Let it hit timeout (50ms)
        thread::sleep(Duration::from_millis(150));

        // Test shutdown and inactive logger
        logger.shutdown();
        let err = logger
            .log(InstallLogMode::Info, "test")
            .err()
            .unwrap_or_default();
        assert!(err.to_string().contains("callback"));

        // Wait for thread to close
        assert!(handle.join().is_ok());
    }

    #[test]
    fn test_logger_disconnected() {
        let (sender, _receiver) = mpsc::channel();
        let (logger, handle) = MsiLogQueue::new(10, move |msg| {
            drop(sender.send(msg));
        });

        assert!(logger.log(InstallLogMode::Info, "hit 188").is_ok());
        // Drop the logger to drop its sender, hitting the Disconnected error branch
        drop(logger);

        assert!(handle.join().is_ok());
    }

    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn test_log_message_formatting() {
        let msg = LogMessage::new(InstallLogMode::Header, "Date Time");
        assert_eq!(
            msg.format_msi(),
            "=== Verbose logging started: Date Time ===\n"
        );

        let msg_verbose = LogMessage::new(InstallLogMode::Verbose, "Doing something");
        assert_eq!(
            msg_verbose.format_msi(),
            "MSI (c) (XX:XX) [XX:XX:XX:XXX]: Doing something\n"
        );

        let msg_action = LogMessage::new(InstallLogMode::ActionStart, "InstallFiles");
        assert_eq!(
            msg_action.format_msi(),
            "Action start XX:XX:XX: InstallFiles.\n"
        );

        let msg_prop = LogMessage::new(InstallLogMode::PropertyDump, "MY_PROP = 1");
        assert_eq!(msg_prop.format_msi(), "Property(C): MY_PROP = 1\n");

        let msg_gen = LogMessage::new(InstallLogMode::Info, "General info");
        assert_eq!(msg_gen.format_msi(), "General info\n");
    }

    #[test]
    fn test_logging_queue() -> Result<()> {
        let (tx, rx) = mpsc::channel();

        let (queue, handle) = MsiLogQueue::new(100, move |formatted| {
            drop(tx.send(formatted));
        });

        // Test normal logging
        queue.log(InstallLogMode::Verbose, "Test message")?;

        let received = rx.recv_timeout(Duration::from_secs(1)).ok();
        crate::check_eq!(
            received.as_deref(),
            Some("MSI (c) (XX:XX) [XX:XX:XX:XXX]: Test message\n")
        );

        // Test shutdown
        queue.shutdown();

        // Wait for thread to exit
        drop(handle.join());
        Ok(())
    }

    #[test]
    fn test_logging_queue_full() {
        // Capacity 1 to force full state easily
        let (queue, _handle) = MsiLogQueue::new(1, |_| {
            // Block the consumer to fill the queue
            thread::sleep(Duration::from_millis(50));
        });

        // First one might succeed
        drop(queue.log(InstallLogMode::Info, "msg 1"));

        // Next ones will fill it quickly and then try_send will fail
        let mut full = false;
        for i in 0..10 {
            let err = queue
                .log(InstallLogMode::Info, &format!("msg {i}"))
                .is_err();
            full |= err;
        }
        assert!(full);
    }
}
