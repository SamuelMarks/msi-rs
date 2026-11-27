//! Tests for `create`, `info`, `worker`, UI level, and logging flags.

use super::*;

/// Tests invoking `main` directly.
#[test]

fn test_run_env() {
    let code = run_env();
    assert_eq!(code, ExitCode::FAILURE);
    assert_ne!(
        err_to_string(msi::MsiError::from(std::io::Error::other("err"))),
        ""
    );
}

/// Tests conversion from `CliUiLevel` to `UiLevel` and vice-versa.
#[test]
fn test_cli_ui_level_conversion() {
    assert_eq!(UiLevel::from(CliUiLevel::Quiet), UiLevel::None);
    assert_eq!(
        UiLevel::from(CliUiLevel::Basic),
        UiLevel::Basic { no_cancel: false }
    );
    assert_eq!(
        UiLevel::from(CliUiLevel::BasicNoCancel),
        UiLevel::Basic { no_cancel: true }
    );
    assert_eq!(UiLevel::from(CliUiLevel::Reduced), UiLevel::Reduced);
    assert_eq!(UiLevel::from(CliUiLevel::Full), UiLevel::Full);

    assert_eq!(CliUiLevel::from(UiLevel::None), CliUiLevel::Quiet);
    assert_eq!(
        CliUiLevel::from(UiLevel::Basic { no_cancel: false }),
        CliUiLevel::Basic
    );
    assert_eq!(
        CliUiLevel::from(UiLevel::Basic { no_cancel: true }),
        CliUiLevel::BasicNoCancel
    );
    assert_eq!(CliUiLevel::from(UiLevel::Reduced), CliUiLevel::Reduced);
    assert_eq!(CliUiLevel::from(UiLevel::Full), CliUiLevel::Full);
}

/// Tests `LoggingDispatcher` formatting all flag categories, disabled flags, console fallback, and errors.
#[test]
fn test_logging_dispatcher_options_and_errors() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_log_opts_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let log_file = temp_dir.join("test.log");

    let mut opts =
        LoggingOptions::parse("*v!", log_file.to_string_lossy().to_string()).unwrap_or_default();
    let logger = LoggingDispatcher::new(opts.clone());

    // Test all characters in match arm
    for ch in [
        'i', 'w', 'e', 'a', 'r', 'u', 'c', 'm', 'o', 'p', 'v', 'x', '?',
    ] {
        assert!(logger.log(ch, "test line").is_ok());
    }

    // Test when should_log is false
    opts.status = false;
    let quiet_logger = LoggingDispatcher::new(opts);
    assert!(quiet_logger.log('i', "ignored status").is_ok());

    // Console fallback when log_file is empty
    let console_opts = LoggingOptions {
        status: true,
        verbose: true,
        ..Default::default()
    };
    let console_logger = LoggingDispatcher::new(console_opts);
    assert!(console_logger.log('i', "verbose console log").is_ok());

    let non_verbose = LoggingOptions {
        errors: true,
        warnings: true,
        status: true,
        verbose: false,
        ..Default::default()
    };
    let non_verbose_logger = LoggingDispatcher::new(non_verbose);
    assert!(non_verbose_logger.log('e', "error to console").is_ok());
    assert!(non_verbose_logger.log('w', "warning to console").is_ok());
    assert!(non_verbose_logger.log('i', "unprinted info").is_ok());
    assert!(non_verbose_logger.log('p', "ignored prop").is_ok());

    // Error opening log file in nonexistent directory
    let bad_opts =
        LoggingOptions::parse("*", "/nonexistent/invalid_dir/bad.log").unwrap_or_default();
    let bad_logger = LoggingDispatcher::new(bad_opts);
    assert!(bad_logger.log('i', "failed open").is_err());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Tests running the `create` command successfully.
#[test]
fn test_cli_create_success() {
    let cli = Cli {
        command: Commands::Create(CreateArgs {
            name: "Sample App".to_string(),
            manufacturer: "Sample Corp".to_string(),
            version: "1.2.3".to_string(),
            product_code: "{12345678-1234-1234-1234-1234567890AB}".to_string(),
        }),
    };

    let result = run(&cli);
    assert_eq!(
        result,
        Ok("Created package configuration for 'Sample App' v1.2.3 by Sample Corp at Sample App.msi".to_string())
    );
    assert!(Path::new("Sample App.msi").exists());
    drop(std::fs::remove_file("Sample App.msi"));

    let arch_args = CreateArgs {
        name: "SampleArm64App".to_string(),
        manufacturer: "Sample Corp".to_string(),
        version: "1.2.3".to_string(),
        product_code: "{12345678-1234-1234-1234-1234567890AB}".to_string(),
    };
    assert!(handle_create_with_arch(&arch_args, Some("arm64"), Some(500)).is_ok());
    assert!(Path::new("SampleArm64App.msi").exists());
    drop(std::fs::remove_file("SampleArm64App.msi"));
    assert!(handle_create_with_arch(&arch_args, Some("invalid_arch"), None).is_err());
}

/// Tests running the `worker` command.
#[test]
fn test_cli_worker() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_worker_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let sock_file = temp_dir.join("worker.sock");

    #[cfg(unix)]
    let valid_socket = sock_file.to_string_lossy().to_string();
    #[cfg(not(unix))]
    let valid_socket = format!(r"\\.\pipe\msi_worker_test_{}", std::process::id());

    let cli = Cli {
        command: Commands::Worker(WorkerArgs {
            socket: valid_socket,
        }),
    };
    let result = run(&cli);
    assert!(result.is_ok());

    // Test worker with existing socket file to cover remove_file branch on Unix
    #[cfg(unix)]
    {
        drop(std::fs::write(&sock_file, b"existing"));
        let cli_unix = Cli {
            command: Commands::Worker(WorkerArgs {
                socket: sock_file.to_string_lossy().to_string(),
            }),
        };
        assert!(run(&cli_unix).is_ok());
    }

    // Test worker with non-pipe socket path on Windows
    #[cfg(not(unix))]
    {
        let non_pipe_cli = Cli {
            command: Commands::Worker(WorkerArgs {
                socket: sock_file.to_string_lossy().to_string(),
            }),
        };
        assert!(run(&non_pipe_cli).is_err());
    }

    // Test worker with invalid socket path (bind failure on Unix, prefix failure on Windows)
    let bad_cli = Cli {
        command: Commands::Worker(WorkerArgs {
            socket: "/dev/null/impossible_dir/socket.sock".to_string(),
        }),
    };
    assert!(run(&bad_cli).is_err());

    // Test worker with root path ("/") where path.parent() is None on Unix, or invalid prefix on Windows
    let root_cli = Cli {
        command: Commands::Worker(WorkerArgs {
            socket: "/".to_string(),
        }),
    };
    assert!(run(&root_cli).is_err());

    // Test worker client connection
    #[cfg(unix)]
    {
        let connect_sock = temp_dir.join("worker_active.sock");
        let connect_str = connect_sock.to_string_lossy().to_string();
        let connect_clone = connect_str.clone();

        let handle = std::thread::spawn(move || {
            for attempt in 0..100 {
                let target = if attempt == 0 {
                    "/tmp/non_existent_probe_socket.sock"
                } else {
                    &connect_clone
                };
                match std::os::unix::net::UnixStream::connect(target) {
                    Ok(mut stream) => {
                        use std::io::Write;
                        drop(stream.write_all(
                            b"QUIT
",
                        ));
                        drop(stream.flush());
                        return;
                    }
                    Err(_) => {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                }
            }
        });

        let client_cli = Cli {
            command: Commands::Worker(WorkerArgs {
                socket: connect_str,
            }),
        };
        assert!(run(&client_cli).is_ok());
        drop(handle.join());
    }

    let cli_empty = Cli {
        command: Commands::Worker(WorkerArgs {
            socket: "   ".to_string(),
        }),
    };
    assert!(run(&cli_empty).is_err());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Tests [`WorkerSocketAddress`] parsing, formatted display, and equality traits.
#[test]
fn test_worker_socket_address() {
    assert!(WorkerSocketAddress::parse("  ").is_err());
    let addr = WorkerSocketAddress::parse("/tmp/test_parse.sock");
    assert_eq!(
        addr.as_ref().map(WorkerSocketAddress::as_str),
        Ok("/tmp/test_parse.sock")
    );
    let addr_dbg = format!("{addr:?}");
    assert!(addr_dbg.contains("WorkerSocketAddress"));
    let addr_val = addr.ok();
    assert_eq!(addr_val, addr_val.clone());
}

/// Tests [`repair_flags_to_string`] serialization across all flag configurations.
#[test]
fn test_repair_flags_serialization() {
    let all_flags = RepairFlags {
        reinstall_missing: true,
        reinstall_older: true,
        reinstall_equal_or_older: true,
        reinstall_different: true,
        reinstall_checksum: true,
        reinstall_all: true,
        rewrite_user_registry: true,
        rewrite_machine_registry: true,
        overwrite_shortcuts: true,
        recache_source: true,
    };
    assert_eq!(repair_flags_to_string(&all_flags), "poedcaumsv");
    assert_eq!(repair_flags_to_string(&RepairFlags::default()), "pecmsu");
}

/// Tests running `create` with an invalid version string.
#[test]
fn test_cli_create_invalid_version() {
    let cli = Cli {
        command: Commands::Create(CreateArgs {
            name: "Sample App".to_string(),
            manufacturer: "Sample Corp".to_string(),
            version: "not-a-version".to_string(),
            product_code: "{12345678-1234-1234-1234-1234567890AB}".to_string(),
        }),
    };

    let result = run(&cli);
    assert!(result.is_err());
}

/// Tests running `create` with validation failure (e.g. empty name).
#[test]
fn test_cli_create_validation_failure() {
    let cli = Cli {
        command: Commands::Create(CreateArgs {
            name: String::new(),
            manufacturer: "Sample Corp".to_string(),
            version: "1.0.0".to_string(),
            product_code: "{12345678-1234-1234-1234-1234567890AB}".to_string(),
        }),
    };

    let result = run(&cli);
    assert!(result.is_err());
}

/// Tests running the `info` command successfully and failures.
/// Tests running `create` where saving the package fails due to an invalid path.
#[test]
fn test_cli_create_save_failure() {
    #[cfg(unix)]
    let bad_name = "impossible/dir/SampleApp";
    #[cfg(not(unix))]
    let bad_name = "impossible\\dir\\SampleApp";

    let cli = Cli {
        command: Commands::Create(CreateArgs {
            name: bad_name.to_string(),
            manufacturer: "Sample Corp".to_string(),
            version: "1.0.0".to_string(),
            product_code: "{12345678-1234-1234-1234-1234567890AB}".to_string(),
        }),
    };

    let result = run(&cli);
    assert!(result.is_err());
}
