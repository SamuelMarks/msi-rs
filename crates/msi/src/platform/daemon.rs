//! Daemon Lifecycle & Service Supervisors (systemd, launchd, rc.d, SMF).
//!
//! Grounded directly in POSIX daemon guidelines, Linux systemd unit file specifications,
//! Apple launchd property list schemas, FreeBSD rc.subr conventions, and SunOS/illumos SMF manifest DTDs:
//! - **Linux systemd:** Unit files (`[Unit]`, `[Service]`, `[Install]`) and `systemctl` lifecycle commands.
//! - **macOS launchd:** Property lists (`.plist`) with `Label`, `ProgramArguments`, `KeepAlive`, `RunAtLoad`.
//! - **FreeBSD rc.d:** Conforming `rc.subr` shell scripts and `sysrc` / `service` management.
//! - **`SunOS` / illumos SMF:** Service Management Facility XML manifests and `svccfg` / `svcadm` commands.

use crate::error::{MsiError, Result};
use crate::platform::paths::TargetOs;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Common service configuration representation mapped from MSI `ServiceInstall` and `ServiceControl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceDefinition {
    /// Internal service identifier name.
    pub name: String,
    /// Human-readable display name.
    pub display_name: String,
    /// Detailed service description.
    pub description: Option<String>,
    /// Path to the main executable binary.
    pub exec_start: PathBuf,
    /// Command-line arguments for launch.
    pub arguments: Vec<String>,
    /// Working directory for daemon process.
    pub working_directory: Option<PathBuf>,
    /// User account to run service as.
    pub user: Option<String>,
    /// Group account to run service as.
    pub group: Option<String>,
    /// Service restart policy (e.g. "always", "on-failure").
    pub restart_policy: String,
    /// Startup type: true if auto-started at boot, false for manual.
    pub auto_start: bool,
    /// Dependencies or services that must start before this service.
    pub after: Vec<String>,
    /// Hard dependency services required for execution.
    pub requires: Vec<String>,
    /// Windows NT service type bitmask (default 0x10 for `SERVICE_WIN32_OWN_PROCESS`).
    pub service_type: u32,
}

impl ServiceDefinition {
    /// Creates a new [`ServiceDefinition`].
    ///
    /// # Arguments
    ///
    /// * `name` - Service name.
    /// * `exec_start` - Executable path.
    ///
    /// # Returns
    ///
    /// A new [`ServiceDefinition`].
    #[must_use]
    pub fn new(name: impl Into<String>, exec_start: impl Into<PathBuf>) -> Self {
        let name_str = name.into();
        Self {
            name: name_str.clone(),
            display_name: name_str,
            description: None,
            exec_start: exec_start.into(),
            arguments: Vec::new(),
            working_directory: None,
            user: None,
            group: None,
            restart_policy: "on-failure".to_string(),
            auto_start: true,
            after: vec!["network.target".to_string()],
            requires: Vec::new(),
            service_type: 0x0000_0010,
        }
    }

    /// Sets the Windows NT service type bitmask (e.g. `0x1` for `SERVICE_KERNEL_DRIVER`).
    ///
    /// # Arguments
    ///
    /// * `service_type` - Service type bitmask flags.
    ///
    /// # Returns
    ///
    /// Self with service type set.
    #[must_use]
    pub const fn service_type(mut self, service_type: u32) -> Self {
        self.service_type = service_type;
        self
    }

    /// Sets the display name.
    ///
    /// # Arguments
    ///
    /// * `name` - Identifier or name of the target entity.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = name.into();
        self
    }

    /// Sets the description.
    ///
    /// # Arguments
    ///
    /// * `desc` - Human-readable description text.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }

    /// Appends a command-line argument.
    ///
    /// # Arguments
    ///
    /// * `argument` - Command-line argument to pass to the service executable.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn arg(mut self, argument: impl Into<String>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    /// Sets the working directory.
    ///
    /// # Arguments
    ///
    /// * `dir` - Directory path or `Directory` table identifier.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn working_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.working_directory = Some(dir.into());
        self
    }

    /// Sets the user and group.
    ///
    /// # Arguments
    ///
    /// * `user` - User account name or principal.
    /// * `group` - Group account name or principal.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn run_as(mut self, user: impl Into<String>, group: Option<String>) -> Self {
        self.user = Some(user.into());
        self.group = group;
        self
    }

    /// Sets auto-start flag.
    ///
    /// # Arguments
    ///
    /// * `auto` - Whether the service starts automatically at system boot.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn auto_start(mut self, auto: bool) -> Self {
        self.auto_start = auto;
        self
    }

    /// Adds a dependency service name to the `after` list.
    ///
    /// # Arguments
    ///
    /// * `service` - Service name dependency.
    ///
    /// # Returns
    ///
    /// Updated [`ServiceDefinition`].
    #[must_use]
    pub fn after(mut self, service: impl Into<String>) -> Self {
        self.after.push(service.into());
        self
    }

    // --------------------------------------------------------------------------------
    // Linux systemd Unit Generation
    // --------------------------------------------------------------------------------

    /// Returns the standard systemd unit file installation path (e.g. `/lib/systemd/system/<name>.service`).
    ///
    /// # Returns
    ///
    /// Vendor systemd `.service` unit path under `/lib/systemd/system`.
    #[must_use]
    pub fn systemd_unit_path(&self) -> PathBuf {
        PathBuf::from("/lib/systemd/system").join(format!("{}.service", self.name))
    }

    /// Returns the systemd system unit file installation path in `/etc/systemd/system/`.
    ///
    /// # Returns
    ///
    /// System administrator systemd `.service` unit path under `/etc/systemd/system`.
    #[must_use]
    pub fn systemd_etc_unit_path(&self) -> PathBuf {
        PathBuf::from("/etc/systemd/system").join(format!("{}.service", self.name))
    }

    /// Generates complete systemd unit file content (`[Unit]`, `[Service]`, `[Install]`).
    ///
    /// # Returns
    ///
    /// INI-formatted systemd unit file string.
    #[must_use]
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn generate_systemd_unit(&self) -> String {
        let desc = self.description.as_deref().unwrap_or(&self.display_name);
        let after_str = self.after.join(" ");
        let requires_str = self.requires.join(" ");

        let mut exec_cmd = self.exec_start.to_string_lossy().to_string();
        for a in &self.arguments {
            exec_cmd.push(' ');
            exec_cmd.push_str(a);
        }

        let mut out = String::new();
        out.push_str(
            "[Unit]
",
        );
        out.push_str(&format!(
            "Description={desc}
"
        ));
        if !after_str.is_empty() {
            out.push_str(&format!(
                "After={after_str}
"
            ));
        }
        if !requires_str.is_empty() {
            out.push_str(&format!(
                "Requires={requires_str}
"
            ));
        }

        out.push_str(
            "
[Service]
",
        );
        out.push_str(
            "Type=simple
",
        );
        out.push_str(&format!(
            "ExecStart={exec_cmd}
"
        ));
        out.push_str(&format!(
            "Restart={}
",
            self.restart_policy
        ));

        if let Some(ref u) = self.user {
            out.push_str(&format!(
                "User={u}
"
            ));
        }
        if let Some(ref g) = self.group {
            out.push_str(&format!(
                "Group={g}
"
            ));
        }
        if let Some(ref wd) = self.working_directory {
            out.push_str(&format!(
                "WorkingDirectory={}
",
                wd.display()
            ));
        }

        out.push_str(
            "
[Install]
",
        );
        out.push_str(
            "WantedBy=multi-user.target
",
        );

        out
    }

    /// Returns systemctl commands required to manage the service lifecycle.
    ///
    /// # Returns
    ///
    /// Sequence of `systemctl` shell command strings.
    #[must_use]
    pub fn systemd_lifecycle_commands(&self) -> Vec<String> {
        let mut cmds = vec!["systemctl daemon-reload".to_string()];
        if self.auto_start {
            cmds.push(format!("systemctl enable {}", self.name));
            cmds.push(format!("systemctl start {}", self.name));
        }
        cmds
    }

    // --------------------------------------------------------------------------------
    // macOS launchd Property List Generation
    // --------------------------------------------------------------------------------

    /// Returns the standard launchd plist file installation path.
    ///
    /// # Arguments
    ///
    /// * `is_system_daemon` - `true` for `/Library/LaunchDaemons`, `false` for `~/Library/LaunchAgents`.
    ///
    /// # Returns
    ///
    /// Target `.plist` installation path for the macOS launchd daemon or user agent.
    #[must_use]
    pub fn launchd_plist_path(&self, is_system_daemon: bool) -> PathBuf {
        let base = if is_system_daemon {
            PathBuf::from("/Library/LaunchDaemons")
        } else {
            PathBuf::from("~/Library/LaunchAgents")
        };
        base.join(format!("{}.plist", self.name))
    }

    /// Generates XML launchd property list (.plist) content.
    ///
    /// # Returns
    ///
    /// XML string.
    #[must_use]
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn generate_launchd_plist(&self) -> String {
        let mut args_xml = String::new();
        args_xml.push_str(&format!(
            "        <string>{}</string>\n",
            self.exec_start.display()
        ));
        for a in &self.arguments {
            args_xml.push_str(&format!("        <string>{a}</string>\n"));
        }

        let name = &self.name;
        let run_tag = if self.auto_start {
            "<true/>"
        } else {
            "<false/>"
        };

        let mut out = String::new();
        out.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        out.push('\n');
        out.push_str(r#"<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">"#);
        out.push('\n');
        out.push_str(r#"<plist version="1.0">"#);
        out.push('\n');
        out.push_str("<dict>\n");
        out.push_str(&format!(
            "    <key>Label</key>\n    <string>{name}</string>\n"
        ));
        out.push_str("    <key>ProgramArguments</key>\n    <array>\n");
        out.push_str(&args_xml);
        out.push_str("    </array>\n");
        out.push_str("    <key>KeepAlive</key>\n    <true/>\n");
        out.push_str(&format!("    <key>RunAtLoad</key>\n    {run_tag}\n"));
        out.push_str(&format!(
            "    <key>StandardOutPath</key>\n    <string>/var/log/{name}.log</string>\n"
        ));
        out.push_str(&format!(
            "    <key>StandardErrorPath</key>\n    <string>/var/log/{name}.err</string>\n"
        ));
        out.push_str("</dict>\n");
        out.push_str("</plist>\n");

        out
    }

    /// Returns `launchctl` commands required to bootstrap and manage the service.
    ///
    /// # Arguments
    ///
    /// * `is_system_daemon` - System daemon or user agent.
    ///
    /// # Returns
    ///
    /// Vector of `String` items.
    #[must_use]
    pub fn launchd_lifecycle_commands(&self, is_system_daemon: bool) -> Vec<String> {
        let path = self.launchd_plist_path(is_system_daemon);
        let path_str = path.to_string_lossy().replace('\\', "/");
        let domain = if is_system_daemon { "system" } else { "gui" };
        vec![
            format!("launchctl bootstrap {domain} {path_str}"),
            format!("launchctl kickstart -k {domain}/{}", self.name),
        ]
    }

    /// Returns the standard `launchctl load` command for macOS launchd (`launchctl load -w <path>`).
    ///
    /// # Arguments
    ///
    /// * `is_system_daemon` - `true` for system daemons in `/Library/LaunchDaemons`, `false` for user agents.
    ///
    /// # Returns
    ///
    /// Formatted `launchctl load` command string.
    #[must_use]
    pub fn launchd_load_command(&self, is_system_daemon: bool) -> String {
        let path = self.launchd_plist_path(is_system_daemon);
        let path_str = path.to_string_lossy().replace('\\', "/");
        format!("launchctl load -w {path_str}")
    }

    /// Returns the standard `launchctl unload` command for macOS launchd (`launchctl unload -w <path>`).
    ///
    /// # Arguments
    ///
    /// * `is_system_daemon` - `true` for system daemons in `/Library/LaunchDaemons`, `false` for user agents.
    ///
    /// # Returns
    ///
    /// Formatted `launchctl unload` command string.
    #[must_use]
    pub fn launchd_unload_command(&self, is_system_daemon: bool) -> String {
        let path = self.launchd_plist_path(is_system_daemon);
        let path_str = path.to_string_lossy().replace('\\', "/");
        format!("launchctl unload -w {path_str}")
    }

    /// Returns the lifecycle command sequence for Windows Win32 Service Control Manager (SCM).
    ///
    /// # Returns
    ///
    /// Vector of `sc.exe` command strings to create and optionally start the service.
    #[must_use]
    pub fn windows_scm_lifecycle_commands(&self) -> Vec<String> {
        let mut cmds = vec![Win32ServiceManager::create_service_command(self)];
        if self.auto_start {
            cmds.push(Win32ServiceManager::start_service_command(&self.name));
        }
        cmds
    }

    // --------------------------------------------------------------------------------
    // FreeBSD rc.d Control Script Generation
    // --------------------------------------------------------------------------------

    /// Returns the standard FreeBSD rc.d script path (`/usr/local/etc/rc.d/<service>`).
    ///
    /// # Returns
    ///
    /// `FreeBSD` `rc.d` control script path under `/usr/local/etc/rc.d`.
    #[must_use]
    pub fn freebsd_rc_script_path(&self) -> PathBuf {
        PathBuf::from("/usr/local/etc/rc.d").join(&self.name)
    }

    /// Generates FreeBSD `rc.subr` conforming shell script.
    ///
    /// # Returns
    ///
    /// Bourne shell script string.
    #[must_use]
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn generate_freebsd_rc_script(&self) -> String {
        let name = &self.name;
        let exec = self.exec_start.display();
        let mut out = String::new();
        out.push_str("#!/bin/sh\n\n");
        out.push_str(&format!("# PROVIDE: {name}\n"));
        out.push_str("# REQUIRE: LOGIN cleanvar\n");
        out.push_str("# KEYWORD: shutdown\n\n");
        out.push_str(". /etc/rc.subr\n\n");
        out.push_str(&format!(r#"name="{name}""#));
        out.push('\n');
        out.push_str(&format!(r#"rcvar="{name}_enable""#));
        out.push('\n');
        out.push_str(&format!(r#"command="{exec}""#));
        out.push('\n');

        if !self.arguments.is_empty() {
            let args = self.arguments.join(" ");
            out.push_str(&format!(r#"command_args="{args}""#));
            out.push('\n');
        }
        if let Some(ref u) = self.user {
            out.push_str(&format!(r#"{name}_user="{u}""#));
            out.push('\n');
        }

        out.push_str(&format!(r#"load_rc_config "{name}""#));
        out.push_str("\nrun_rc_command \"$1\"\n");

        out
    }

    /// Returns FreeBSD `sysrc` and `service` commands to enable and start.
    ///
    /// # Returns
    ///
    /// Vector of `String` items.
    #[must_use]
    pub fn freebsd_lifecycle_commands(&self) -> Vec<String> {
        let mut cmds = Vec::new();
        if self.auto_start {
            cmds.push(format!(r#"sysrc {}_enable="YES""#, self.name));
            cmds.push(format!("service {} start", self.name));
        }
        cmds
    }

    // --------------------------------------------------------------------------------
    // SunOS / illumos SMF Manifest Generation
    // --------------------------------------------------------------------------------

    /// Returns the SMF XML manifest path (`/lib/svc/manifest/site/<name>.xml`).
    ///
    /// # Returns
    ///
    /// `SunOS` / illumos SMF XML manifest path under `/lib/svc/manifest/site`.
    #[must_use]
    pub fn smf_manifest_path(&self) -> PathBuf {
        PathBuf::from("/lib/svc/manifest/site").join(format!("{}.xml", self.name))
    }

    /// Generates `SunOS` / illumos Service Management Facility (SMF) XML manifest.
    ///
    /// # Returns
    ///
    /// XML string.
    #[must_use]
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn generate_smf_manifest(&self) -> String {
        let desc = self.description.as_deref().unwrap_or(&self.display_name);
        let exec_cmd = self.exec_start.display();
        let name = &self.name;

        let mut out = String::new();
        out.push_str(r#"<?xml version="1.0"?>"#);
        out.push('\n');
        out.push_str(
            r#"<!DOCTYPE service_bundle SYSTEM "/usr/share/lib/xml/dtd/service_bundle.dtd.1">"#,
        );
        out.push('\n');
        out.push_str(r#"<service_bundle type="manifest" name="site:custom">"#);
        out.push('\n');
        out.push_str(&format!(
            r#"  <service name="site/{name}" type="service" version="1">"#
        ));
        out.push('\n');
        out.push_str(r#"    <create_default_instance enabled="true"/>"#);
        out.push('\n');
        out.push_str("    <single_instance/>");
        out.push('\n');
        out.push_str(r#"    <dependency name="network" grouping="require_all" restart_on="error" type="service">"#);
        out.push('\n');
        out.push_str(r#"      <service_fmri value="svc:/milestone/network:default"/>"#);
        out.push('\n');
        out.push_str("    </dependency>");
        out.push('\n');
        out.push_str(&format!(r#"    <exec_method type="method" name="start" exec="{exec_cmd}" timeout_seconds="60"/>"#));
        out.push('\n');
        out.push_str(
            r#"    <exec_method type="method" name="stop" exec=":kill" timeout_seconds="60"/>"#,
        );
        out.push('\n');
        out.push_str("    <template>");
        out.push('\n');
        out.push_str(&format!(
            r#"      <common_name><loctext xml:lang="C">{desc}</loctext></common_name>"#
        ));
        out.push('\n');
        out.push_str("    </template>");
        out.push('\n');
        out.push_str("  </service>");
        out.push('\n');
        out.push_str("</service_bundle>");
        out.push('\n');

        out
    }

    /// Returns `svccfg` and `svcadm` commands for SMF service registration and lifecycle.
    ///
    /// # Returns
    ///
    /// Vector of `String` items.
    #[must_use]
    pub fn smf_lifecycle_commands(&self) -> Vec<String> {
        let path = self.smf_manifest_path();
        let path_str = path.to_string_lossy().replace('\\', "/");
        vec![
            format!("svccfg import {path_str}"),
            format!("svcadm enable -s site/{}", self.name),
        ]
    }
}

/// Windows Win32 Service Control Manager (SCM) command synthesizer and API abstraction.
///
/// Implements `CreateServiceW`, `StartServiceW`, `ControlServiceW`, and `DeleteService` workflows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Win32ServiceManager;

impl Win32ServiceManager {
    /// Synthesizes the `sc.exe create` command line representing `CreateServiceW`.
    ///
    /// # Arguments
    ///
    /// * `svc` - Service definition.
    ///
    /// # Returns
    ///
    /// Formatted `sc.exe create` command line string.
    #[must_use]
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn create_service_command(svc: &ServiceDefinition) -> String {
        let mut bin = svc.exec_start.to_string_lossy().to_string();
        for arg in &svc.arguments {
            bin.push(' ');
            bin.push_str(arg);
        }
        let start_type = if svc.auto_start { "auto" } else { "demand" };
        let mut cmd = format!(
            "sc.exe create \"{}\" binPath= \"{}\" start= {} DisplayName= \"{}\"",
            svc.name, bin, start_type, svc.display_name
        );
        if !svc.after.is_empty() {
            cmd.push_str(&format!(" depend= \"{}\"", svc.after.join("/")));
        }
        cmd
    }

    /// Synthesizes the `sc.exe start` command line representing `StartServiceW`.
    ///
    /// # Arguments
    ///
    /// * `service_name` - Service name.
    ///
    /// # Returns
    ///
    /// `sc.exe start` command string.
    #[must_use]
    pub fn start_service_command(service_name: &str) -> String {
        format!("sc.exe start \"{service_name}\"")
    }

    /// Synthesizes the `sc.exe control` command line representing `ControlServiceW`.
    ///
    /// # Arguments
    ///
    /// * `service_name` - Service name.
    /// * `control_code` - Control code string or numeric parameter (e.g. `paramchange`, `pause`, `continue`).
    ///
    /// # Returns
    ///
    /// `sc.exe control` command string.
    #[must_use]
    pub fn control_service_command(service_name: &str, control_code: &str) -> String {
        format!("sc.exe control \"{service_name}\" {control_code}")
    }

    /// Synthesizes the `sc.exe stop` command line representing `ControlServiceW(SERVICE_CONTROL_STOP)`.
    ///
    /// # Arguments
    ///
    /// * `service_name` - Service name.
    ///
    /// # Returns
    ///
    /// `sc.exe stop` command string.
    #[must_use]
    pub fn stop_service_command(service_name: &str) -> String {
        format!("sc.exe stop \"{service_name}\"")
    }

    /// Synthesizes the `sc.exe delete` command line representing `DeleteService`.
    ///
    /// # Arguments
    ///
    /// * `service_name` - Service name.
    ///
    /// # Returns
    ///
    /// `sc.exe delete` command string.
    #[must_use]
    pub fn delete_service_command(service_name: &str) -> String {
        format!("sc.exe delete \"{service_name}\"")
    }
}

/// Host service supervisor subsystem classifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SupervisorType {
    /// Linux systemd service manager.
    Systemd,
    /// Apple macOS launchd daemon manager.
    Launchd,
    /// FreeBSD rc.d / rc.subr service system.
    FreeBsdRc,
    /// `SunOS` / illumos Service Management Facility (SMF).
    Smf,
    /// Windows Win32 Service Control Manager (SCM).
    WindowsScm,
}

impl SupervisorType {
    /// Detects the host platform service supervisor based on target OS.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn detect_host() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::WindowsScm
        }
        #[cfg(target_os = "macos")]
        {
            Self::Launchd
        }
        #[cfg(target_os = "freebsd")]
        {
            Self::FreeBsdRc
        }
        #[cfg(any(target_os = "solaris", target_os = "illumos"))]
        {
            Self::Smf
        }
        #[cfg(not(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "freebsd",
            target_os = "solaris",
            target_os = "illumos"
        )))]
        {
            Self::Systemd
        }
    }

    /// Returns the corresponding [`TargetOs`] for this supervisor type.
    ///
    /// # Returns
    ///
    /// Operating system family managed by this [`SupervisorType`].
    #[must_use]
    pub const fn target_os(self) -> TargetOs {
        match self {
            Self::Systemd => TargetOs::Linux,
            Self::Launchd => TargetOs::MacOs,
            Self::FreeBsdRc => TargetOs::FreeBsd,
            Self::Smf => TargetOs::SunOs,
            Self::WindowsScm => TargetOs::Windows,
        }
    }
}

/// Service control action command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServiceControlAction {
    /// Start the service daemon.
    Start,
    /// Stop the running service daemon.
    Stop,
    /// Restart the service daemon.
    Restart,
    /// Enable service auto-start at boot.
    Enable,
    /// Disable service auto-start at boot.
    Disable,
    /// Delete / remove service registration.
    Delete,
}

/// Information about a physically installed service artifact for tracking and rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledService {
    /// Internal service identifier.
    pub name: String,
    /// Target supervisor system.
    pub supervisor: SupervisorType,
    /// Absolute path to the written unit / plist / script file.
    pub unit_file_path: PathBuf,
    /// Whether the service was started during installation.
    pub was_started: bool,
    /// Whether the service was enabled at boot.
    pub was_enabled: bool,
}

/// Default command execution timeout in milliseconds (30 seconds).
pub const DEFAULT_SUPERVISOR_TIMEOUT_MS: u64 = 30_000;

/// Live host service supervisor execution engine executing unit writing and lifecycle commands.
#[derive(Debug, Clone)]
pub struct HostSupervisorExecutor {
    /// Audit log of installed services for rollback compensation.
    installed_services: Vec<InstalledService>,
    /// Chronological log of commands generated/dispatched.
    executed_commands: Vec<String>,
    /// Whether dry-run simulation mode is active.
    dry_run: bool,
    /// Command execution timeout in milliseconds.
    timeout_ms: u64,
}

impl Default for HostSupervisorExecutor {
    fn default() -> Self {
        Self {
            installed_services: Vec::new(),
            executed_commands: Vec::new(),
            dry_run: true,
            timeout_ms: DEFAULT_SUPERVISOR_TIMEOUT_MS,
        }
    }
}

impl HostSupervisorExecutor {
    /// Creates a new [`HostSupervisorExecutor`] with dry-run mode enabled by default.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets whether dry-run simulation mode is enabled.
    ///
    /// # Arguments
    ///
    /// * `dry_run` - When `true`, simulates the operation without modifying the host system.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Configures the command execution timeout in milliseconds.
    ///
    /// # Arguments
    ///
    /// * `timeout_ms` - Maximum wait timeout in milliseconds.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    /// Returns whether dry-run mode is enabled.
    ///
    /// # Returns
    ///
    /// `true` when supervisor commands are simulated without modifying the host.
    #[must_use]
    pub const fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    /// Returns the command timeout in milliseconds.
    ///
    /// # Returns
    ///
    /// Maximum command execution timeout in milliseconds.
    #[must_use]
    pub const fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    /// Returns the slice of installed service records.
    ///
    /// # Returns
    ///
    /// Computed `&[InstalledService]` value.
    #[must_use]
    pub fn installed_services(&self) -> &[InstalledService] {
        &self.installed_services
    }

    /// Returns the chronological log of executed supervisor lifecycle commands.
    ///
    /// # Returns
    ///
    /// Computed `&[String]` value.
    #[must_use]
    pub fn executed_commands(&self) -> &[String] {
        &self.executed_commands
    }

    /// Physically installs and writes the service unit/plist/script file to disk.
    ///
    /// # Arguments
    ///
    /// * `svc` - Service definition specification.
    /// * `supervisor` - Target supervisor platform.
    /// * `root_prefix` - Optional prefix path for isolated test installations.
    ///
    /// # Returns
    ///
    /// The recorded [`InstalledService`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::UnsupportedPlatformFeature`] if Windows kernel or file system drivers are targeted at non-Windows supervisors.
    /// Returns [`MsiError::Io`] on filesystem failure.
    pub fn install_service(
        &mut self,
        svc: &ServiceDefinition,
        supervisor: SupervisorType,
        root_prefix: Option<&Path>,
    ) -> Result<InstalledService> {
        if (svc.service_type == 0x0000_0001 || svc.service_type == 0x0000_0002)
            && supervisor != SupervisorType::WindowsScm
        {
            return Err(MsiError::UnsupportedPlatformFeature {
                feature: if svc.service_type == 0x0000_0001 {
                    "SERVICE_KERNEL_DRIVER".to_string()
                } else {
                    "SERVICE_FILE_SYSTEM_DRIVER".to_string()
                },
                target_os: supervisor.target_os(),
                reason: "Windows NT kernel and file system drivers cannot be installed or supervised by POSIX service managers".to_string(),
            });
        }

        let (rel_path, content, is_executable) = match supervisor {
            SupervisorType::Systemd => {
                (svc.systemd_unit_path(), svc.generate_systemd_unit(), false)
            }
            SupervisorType::Launchd => (
                svc.launchd_plist_path(true),
                svc.generate_launchd_plist(),
                false,
            ),
            SupervisorType::FreeBsdRc => (
                svc.freebsd_rc_script_path(),
                svc.generate_freebsd_rc_script(),
                true,
            ),
            SupervisorType::Smf => (svc.smf_manifest_path(), svc.generate_smf_manifest(), false),
            SupervisorType::WindowsScm => (
                PathBuf::from(format!("etc/systemd/system/{}.service", svc.name)),
                Win32ServiceManager::create_service_command(svc),
                false,
            ),
        };

        let target_path = if let Some(prefix) = root_prefix {
            let stripped = rel_path.strip_prefix("/").unwrap_or(&rel_path);
            prefix.join(stripped)
        } else {
            rel_path
        };

        let mut dir = target_path.clone();
        dir.pop();
        if !dir.exists() {
            fs::create_dir_all(&dir)?;
        }

        fs::write(&target_path, content.as_bytes())?;

        #[cfg(unix)]
        if is_executable {
            use std::os::unix::fs::PermissionsExt;
            let perm = fs::Permissions::from_mode(0o755);
            drop(fs::set_permissions(&target_path, perm));
        }
        #[cfg(not(unix))]
        std::hint::black_box(&(is_executable));

        let record = InstalledService {
            name: svc.name.clone(),
            supervisor,
            unit_file_path: target_path,
            was_started: false,
            was_enabled: svc.auto_start,
        };

        self.installed_services.push(record.clone());
        Ok(record)
    }

    /// Dispatches a lifecycle control command to the target supervisor.
    ///
    /// # Arguments
    ///
    /// * `svc_name` - Service name.
    /// * `action` - Control action ([`ServiceControlAction`]).
    /// * `supervisor` - Target supervisor platform.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if service is not found or supervisor rejects command.
    pub fn execute_control(
        &mut self,
        svc_name: &str,
        action: ServiceControlAction,
        supervisor: SupervisorType,
    ) -> Result<()> {
        let cmd = Self::format_control_command(svc_name, action, supervisor);
        self.executed_commands.push(cmd.clone());

        if !self.dry_run {
            Self::run_supervisor_command(&cmd, self.timeout_ms)?;
        }

        if let Some(record) = self
            .installed_services
            .iter_mut()
            .find(|s| s.name == svc_name)
        {
            match action {
                ServiceControlAction::Start => record.was_started = true,
                ServiceControlAction::Stop => record.was_started = false,
                ServiceControlAction::Enable => record.was_enabled = true,
                ServiceControlAction::Disable => record.was_enabled = false,
                ServiceControlAction::Restart | ServiceControlAction::Delete => {}
            }
        }

        Ok(())
    }

    /// Formats the native OS supervisor CLI command string for `(supervisor, action)`.
    ///
    /// # Arguments
    ///
    /// * `svc_name` - Registered service unit or SCM identifier.
    /// * `action` - Requested lifecycle transition.
    /// * `supervisor` - Target OS service manager backend.
    ///
    /// # Returns
    ///
    /// Shell command string ready for execution or dry-run recording.
    fn format_control_command(
        svc_name: &str,
        action: ServiceControlAction,
        supervisor: SupervisorType,
    ) -> String {
        match (supervisor, action) {
            (SupervisorType::Systemd, ServiceControlAction::Start) => {
                format!("systemctl start {svc_name}")
            }
            (SupervisorType::Systemd, ServiceControlAction::Stop) => {
                format!("systemctl stop {svc_name}")
            }
            (SupervisorType::Systemd, ServiceControlAction::Restart) => {
                format!("systemctl restart {svc_name}")
            }
            (SupervisorType::Systemd, ServiceControlAction::Enable) => {
                format!("systemctl enable {svc_name}")
            }
            (SupervisorType::Systemd, ServiceControlAction::Disable) => {
                format!("systemctl disable {svc_name}")
            }
            (SupervisorType::Systemd, ServiceControlAction::Delete) => {
                format!("systemctl disable --now {svc_name}")
            }
            (
                SupervisorType::Launchd,
                ServiceControlAction::Start | ServiceControlAction::Restart,
            ) => format!("launchctl kickstart -k system/{svc_name}"),
            (SupervisorType::Launchd, ServiceControlAction::Stop) => {
                format!("launchctl kill SIGTERM system/{svc_name}")
            }
            (SupervisorType::Launchd, ServiceControlAction::Enable) => {
                format!("launchctl enable system/{svc_name}")
            }
            (SupervisorType::Launchd, ServiceControlAction::Disable) => {
                format!("launchctl disable system/{svc_name}")
            }
            (SupervisorType::Launchd, ServiceControlAction::Delete) => {
                format!("launchctl bootout system/{svc_name}")
            }
            (SupervisorType::FreeBsdRc, ServiceControlAction::Start) => {
                format!("service {svc_name} start")
            }
            (SupervisorType::FreeBsdRc, ServiceControlAction::Stop) => {
                format!("service {svc_name} stop")
            }
            (SupervisorType::FreeBsdRc, ServiceControlAction::Restart) => {
                format!("service {svc_name} restart")
            }
            (SupervisorType::FreeBsdRc, ServiceControlAction::Enable) => {
                format!("sysrc {svc_name}_enable=\"YES\"")
            }
            (SupervisorType::FreeBsdRc, ServiceControlAction::Disable) => {
                format!("sysrc {svc_name}_enable=\"NO\"")
            }
            (SupervisorType::FreeBsdRc, ServiceControlAction::Delete) => {
                format!("service {svc_name} stop && sysrc -x {svc_name}_enable")
            }
            (SupervisorType::Smf, ServiceControlAction::Start) => {
                format!("svcadm enable -s site/{svc_name}")
            }
            (SupervisorType::Smf, ServiceControlAction::Stop) => {
                format!("svcadm disable -s site/{svc_name}")
            }
            (SupervisorType::Smf, ServiceControlAction::Restart) => {
                format!("svcadm restart site/{svc_name}")
            }
            (SupervisorType::Smf, ServiceControlAction::Enable) => {
                format!("svcadm enable site/{svc_name}")
            }
            (SupervisorType::Smf, ServiceControlAction::Disable) => {
                format!("svcadm disable site/{svc_name}")
            }
            (SupervisorType::Smf, ServiceControlAction::Delete) => {
                format!("svccfg delete site/{svc_name}")
            }
            (SupervisorType::WindowsScm, ServiceControlAction::Start) => {
                Win32ServiceManager::start_service_command(svc_name)
            }
            (SupervisorType::WindowsScm, ServiceControlAction::Stop) => {
                Win32ServiceManager::stop_service_command(svc_name)
            }
            (SupervisorType::WindowsScm, ServiceControlAction::Restart) => format!(
                "{} && {}",
                Win32ServiceManager::stop_service_command(svc_name),
                Win32ServiceManager::start_service_command(svc_name)
            ),
            (SupervisorType::WindowsScm, ServiceControlAction::Enable) => {
                format!("sc.exe config \"{svc_name}\" start= auto")
            }
            (SupervisorType::WindowsScm, ServiceControlAction::Disable) => {
                format!("sc.exe config \"{svc_name}\" start= disabled")
            }
            (SupervisorType::WindowsScm, ServiceControlAction::Delete) => {
                Win32ServiceManager::delete_service_command(svc_name)
            }
        }
    }

    /// Executes a supervisor shell command synchronously with a timeout.
    ///
    /// # Arguments
    ///
    /// * `cmd_str` - Command string to execute via `sh -c`.
    /// * `timeout_ms` - Maximum execution time in milliseconds.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if the command fails, times out, or cannot be spawned.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn run_supervisor_command(cmd_str: &str, timeout_ms: u64) -> Result<()> {
        #[cfg(windows)]
        {
            Self::run_supervisor_command_with_shell("cmd.exe", cmd_str, timeout_ms)
        }
        #[cfg(not(windows))]
        {
            Self::run_supervisor_command_with_shell("/bin/sh", cmd_str, timeout_ms)
        }
    }

    /// Executes a supervisor command using a specific shell binary.
    ///
    /// # Arguments
    ///
    /// * `shell` - Shell executable name or path.
    /// * `cmd_str` - Command string to execute.
    /// * `timeout_ms` - Maximum execution time in milliseconds.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if the command fails, times out, or cannot be spawned.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn run_supervisor_command_with_shell(
        shell: &str,
        cmd_str: &str,
        timeout_ms: u64,
    ) -> Result<()> {
        use std::io::Read as _;

        let mut cmd = Command::new(shell);
        #[cfg(windows)]
        let flag = if shell.to_ascii_lowercase().contains("cmd") {
            "/C"
        } else {
            "-c"
        };
        #[cfg(not(windows))]
        let flag = "-c";
        cmd.arg(flag).arg(cmd_str);
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn()?;

        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_millis(timeout_ms);

        loop {
            if let Some(status) = child.try_wait().unwrap_or(None) {
                if status.success() {
                    return Ok(());
                }
                let mut stderr_bytes = Vec::new();
                child
                    .stderr
                    .as_mut()
                    .map(|err| err.read_to_end(&mut stderr_bytes));
                let stderr = String::from_utf8_lossy(&stderr_bytes);
                return Err(MsiError::Daemon {
                    daemon: "supervisor",
                    reason: format!(
                        "Supervisor command '{cmd_str}' failed with status {status}: {stderr}"
                    ),
                });
            }
            if start.elapsed() > timeout {
                drop(child.kill());
                return Err(MsiError::Daemon {
                    daemon: "supervisor",
                    reason: format!(
                        "Supervisor command '{cmd_str}' timed out after {timeout_ms}ms"
                    ),
                });
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Compensating rollback restoring original state by stopping, disabling, and deleting installed service files.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] on filesystem deletion failure.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub fn rollback(&mut self) -> Result<()> {
        let services_to_rollback = std::mem::take(&mut self.installed_services);
        for svc in services_to_rollback.into_iter().rev() {
            if svc.was_started {
                drop(self.execute_control(&svc.name, ServiceControlAction::Stop, svc.supervisor));
            }
            if svc.was_enabled {
                drop(self.execute_control(
                    &svc.name,
                    ServiceControlAction::Disable,
                    svc.supervisor,
                ));
            }
            if svc.unit_file_path.exists() {
                drop(fs::remove_file(&svc.unit_file_path));
            }
        }
        Ok(())
    }
}

/// Windows SCM `SERVICE_CONTROL_STOP` control code (`1`).
pub const SERVICE_CONTROL_STOP: u32 = 1;
/// Windows SCM `SERVICE_CONTROL_INTERROGATE` control code (`4`).
pub const SERVICE_CONTROL_INTERROGATE: u32 = 4;
/// Windows SCM `SERVICE_CONTROL_SHUTDOWN` control code (`5`).
pub const SERVICE_CONTROL_SHUTDOWN: u32 = 5;
/// Win32 `NO_ERROR` (`0`) status returned by `HandlerEx`.
pub const NO_ERROR: u32 = 0;
/// Win32 `ERROR_CALL_NOT_IMPLEMENTED` (`120`) status returned by `HandlerEx` for unsupported control codes.
pub const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;

/// Lifecycle state of the `MSIServer` daemon matching Wine's `programs/msiexec/service.c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceLifecycleState {
    /// `SERVICE_STOPPED` (`1`).
    #[default]
    Stopped,
    /// `SERVICE_START_PENDING` (`2`).
    StartPending,
    /// `SERVICE_STOP_PENDING` (`3`).
    StopPending,
    /// `SERVICE_RUNNING` (`4`).
    Running,
}

/// Cross-platform `MSIServer` daemon runtime replicating Wine's `programs/msiexec/service.c`
/// (`ServiceMain`, `HandlerEx`, `CLSID_MsiServer` registration, and kill event signaling).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MsiServerRuntime {
    /// Current lifecycle state of `MSIServer`.
    state: ServiceLifecycleState,
    /// Whether `CLSID_MsiServer` COM class factory is currently registered.
    class_object_registered: bool,
    /// Whether the kill event has been signaled.
    kill_event_signaled: bool,
}

impl MsiServerRuntime {
    /// Creates a new `MsiServerRuntime` in the [`ServiceLifecycleState::Stopped`] state.
    ///
    /// # Returns
    ///
    /// Newly initialized [`MsiServerRuntime`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: ServiceLifecycleState::Stopped,
            class_object_registered: false,
            kill_event_signaled: false,
        }
    }

    /// Returns the current [`ServiceLifecycleState`] of the `MSIServer` runtime.
    ///
    /// # Returns
    ///
    /// Current [`ServiceLifecycleState`].
    #[must_use]
    pub const fn state(&self) -> ServiceLifecycleState {
        self.state
    }

    /// Returns whether the `CLSID_MsiServer` class factory is registered.
    ///
    /// # Returns
    ///
    /// `true` if registered, `false` otherwise.
    #[must_use]
    pub const fn is_class_object_registered(&self) -> bool {
        self.class_object_registered
    }

    /// Returns whether the termination kill event has been signaled.
    ///
    /// # Returns
    ///
    /// `true` if signaled, `false` otherwise.
    #[must_use]
    pub const fn is_kill_event_signaled(&self) -> bool {
        self.kill_event_signaled
    }

    /// Transitions `MSIServer` through `SERVICE_START_PENDING` to `SERVICE_RUNNING` and registers `CLSID_MsiServer`.
    ///
    /// # Returns
    ///
    /// `Ok(())` on successful startup.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::MsiServer`] if the service is already running.
    pub fn start(&mut self) -> Result<()> {
        if self.state == ServiceLifecycleState::Running {
            return Err(MsiError::MsiServer {
                operation: "start",
                reason: "MSIServer is already running".to_string(),
            });
        }
        self.state = ServiceLifecycleState::StartPending;
        self.class_object_registered = true;
        self.kill_event_signaled = false;
        self.state = ServiceLifecycleState::Running;
        Ok(())
    }

    /// Handles a Windows SCM service control code matching Wine's `HandlerEx` in `programs/msiexec/service.c`.
    ///
    /// # Arguments
    ///
    /// * `control` - SCM control code (`SERVICE_CONTROL_STOP`, `SERVICE_CONTROL_SHUTDOWN`, `SERVICE_CONTROL_INTERROGATE`, etc.).
    ///
    /// # Returns
    ///
    /// `NO_ERROR` (`0`) for handled control codes, or `ERROR_CALL_NOT_IMPLEMENTED` (`120`) for unrecognized control codes.
    pub fn handle_control(&mut self, control: u32) -> u32 {
        match control {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                self.state = ServiceLifecycleState::StopPending;
                self.kill_event_signaled = true;
                drop(self.stop());
                NO_ERROR
            }
            SERVICE_CONTROL_INTERROGATE => NO_ERROR,
            _ => ERROR_CALL_NOT_IMPLEMENTED,
        }
    }

    /// Revokes `CLSID_MsiServer` and transitions `MSIServer` to [`ServiceLifecycleState::Stopped`].
    ///
    /// # Returns
    ///
    /// `Ok(())` on clean shutdown.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::MsiServer`] if the service is already stopped.
    pub fn stop(&mut self) -> Result<()> {
        if self.state == ServiceLifecycleState::Stopped {
            return Err(MsiError::MsiServer {
                operation: "stop",
                reason: "MSIServer is not running".to_string(),
            });
        }
        self.state = ServiceLifecycleState::StopPending;
        self.class_object_registered = false;
        self.kill_event_signaled = true;
        self.state = ServiceLifecycleState::Stopped;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests systemd unit and command generation.
    #[test]
    fn test_systemd_generation() {
        let svc = ServiceDefinition::new("acme-agent", "/usr/bin/acme-agent")
            .display_name("Acme Agent Service")
            .description("Acme Cloud Agent Daemon")
            .arg("--config")
            .arg("/etc/acme.conf")
            .working_dir("/var/lib/acme")
            .run_as("acme", Some("acme".to_string()))
            .auto_start(true);

        assert_eq!(
            svc.systemd_unit_path(),
            PathBuf::from("/lib/systemd/system/acme-agent.service")
        );

        let unit = svc.generate_systemd_unit();
        assert!(unit.contains("Description=Acme Cloud Agent Daemon"));
        assert!(unit.contains("ExecStart=/usr/bin/acme-agent --config /etc/acme.conf"));
        assert!(unit.contains("User=acme"));
        assert!(unit.contains("Group=acme"));
        assert!(unit.contains("WorkingDirectory=/var/lib/acme"));
        assert!(unit.contains("WantedBy=multi-user.target"));

        let cmds = svc.systemd_lifecycle_commands();
        assert_eq!(
            cmds,
            vec![
                "systemctl daemon-reload",
                "systemctl enable acme-agent",
                "systemctl start acme-agent",
            ]
        );
    }

    /// Tests launchd plist generation and lifecycle commands.
    #[test]
    fn test_launchd_generation() {
        let svc = ServiceDefinition::new(
            "com.acme.agent",
            "/Applications/Acme.app/Contents/MacOS/agent",
        )
        .arg("-v");

        let plist = svc.generate_launchd_plist();
        assert!(plist.contains("<key>Label</key>"));
        assert!(plist.contains("com.acme.agent"));
        assert!(plist.contains("<string>/Applications/Acme.app/Contents/MacOS/agent</string>"));
        assert!(plist.contains("<string>-v</string>"));
        assert!(plist.contains("<key>KeepAlive</key>"));

        let cmds = svc.launchd_lifecycle_commands(true);
        assert_eq!(cmds.len(), 2);
        assert!(cmds
            .first()
            .cloned()
            .unwrap_or_default()
            .contains("launchctl bootstrap system /Library/LaunchDaemons/com.acme.agent.plist"));
    }

    /// Tests FreeBSD rc.d script and `SunOS` SMF manifest generation.
    #[test]
    fn test_freebsd_and_smf_generation() {
        let svc = ServiceDefinition::new("acmesvc", "/usr/local/bin/acmesvc")
            .arg("-d")
            .run_as("daemon", None);

        // FreeBSD rc.d
        assert_eq!(
            svc.freebsd_rc_script_path(),
            PathBuf::from("/usr/local/etc/rc.d/acmesvc")
        );
        let rc = svc.generate_freebsd_rc_script();
        assert!(rc.contains("# PROVIDE: acmesvc"));
        assert!(rc.contains(". /etc/rc.subr"));
        assert!(rc.contains(r#"name="acmesvc""#));
        assert!(rc.contains(r#"command_args="-d""#));
        assert!(rc.contains(r#"acmesvc_user="daemon""#));

        let rc_cmds = svc.freebsd_lifecycle_commands();
        assert_eq!(
            rc_cmds,
            vec![r#"sysrc acmesvc_enable="YES""#, "service acmesvc start",]
        );

        // SunOS SMF
        assert_eq!(
            svc.smf_manifest_path(),
            PathBuf::from("/lib/svc/manifest/site/acmesvc.xml")
        );
        let smf = svc.generate_smf_manifest();
        assert!(smf.contains(r#"<service name="site/acmesvc""#));
        assert!(smf.contains(r#"exec="/usr/local/bin/acmesvc""#));
        assert!(smf.contains(r#"<service_fmri value="svc:/milestone/network:default"/>"#));

        let smf_cmds = svc.smf_lifecycle_commands();
        assert_eq!(
            smf_cmds,
            vec![
                "svccfg import /lib/svc/manifest/site/acmesvc.xml",
                "svcadm enable -s site/acmesvc",
            ]
        );
    }

    #[test]
    fn test_host_supervisor_executor_lifecycle_and_rollback() {
        let temp_dir = std::env::temp_dir().join(format!("msi_daemon_test_{}", std::process::id()));
        let mut executor = HostSupervisorExecutor::new();
        let svc = ServiceDefinition::new("my-daemon", "/usr/bin/my-daemon").auto_start(true);

        // Install for systemd
        let res_inst = executor.install_service(&svc, SupervisorType::Systemd, Some(&temp_dir));
        assert!(res_inst.is_ok());
        let installed = res_inst.unwrap_or(InstalledService {
            name: String::new(),
            supervisor: SupervisorType::Systemd,
            unit_file_path: PathBuf::new(),
            was_started: false,
            was_enabled: false,
        });
        assert!(installed.unit_file_path.exists());
        assert_eq!(installed.name, "my-daemon");
        assert_eq!(installed.supervisor, SupervisorType::Systemd);

        // Execute control actions
        assert!(executor
            .execute_control(
                "my-daemon",
                ServiceControlAction::Start,
                SupervisorType::Systemd
            )
            .is_ok());
        assert!(executor
            .execute_control(
                "my-daemon",
                ServiceControlAction::Enable,
                SupervisorType::Systemd
            )
            .is_ok());
        assert!(executor
            .execute_control(
                "my-daemon",
                ServiceControlAction::Restart,
                SupervisorType::Systemd
            )
            .is_ok());
        assert_eq!(executor.executed_commands().len(), 3);
        assert!(executor
            .executed_commands()
            .first()
            .cloned()
            .unwrap_or_default()
            .contains("systemctl start"));

        // Rollback
        let res_rb = executor.rollback();
        assert!(res_rb.is_ok());
        assert_eq!(executor.installed_services().len(), 0);

        // Verify file was removed on rollback
        let unit_path = temp_dir.join("lib/systemd/system/my-daemon.service");
        assert!(!unit_path.exists());

        drop(fs::remove_dir_all(&temp_dir));
    }

    #[test]
    fn test_host_supervisor_executor_options_and_live_dispatch() {
        let executor = HostSupervisorExecutor::new()
            .with_dry_run(true)
            .with_timeout_ms(5000);
        assert!(executor.is_dry_run());
        assert_eq!(executor.timeout_ms(), 5000);

        // Test run_supervisor_command success
        assert!(HostSupervisorExecutor::run_supervisor_command("echo hello", 30_000).is_ok());

        // Test run_supervisor_command failure
        let res_err = HostSupervisorExecutor::run_supervisor_command("exit 1", 30_000);
        assert!(res_err.is_err());

        // Test run_supervisor_command timeout
        #[cfg(windows)]
        let sleep_cmd = "ping -n 3 127.0.0.1";
        #[cfg(not(windows))]
        let sleep_cmd = "/bin/sleep 1";
        let res_timeout = HostSupervisorExecutor::run_supervisor_command(sleep_cmd, 50);
        assert!(res_timeout.is_err());
    }

    #[test]
    fn test_supervisor_type_detect_host() {
        let sup = SupervisorType::detect_host();
        match sup {
            SupervisorType::Systemd
            | SupervisorType::Launchd
            | SupervisorType::FreeBsdRc
            | SupervisorType::Smf
            | SupervisorType::WindowsScm => {}
        }
    }

    /// Tests systemd unit edge cases with empty `after` and populated `requires`, no user/group/wd, and disabled `auto_start`.
    #[test]
    fn test_systemd_generation_edge_cases() {
        let mut svc = ServiceDefinition::new("minimal-agent", "/usr/bin/minimal");
        svc.after = Vec::new();
        svc.requires = vec!["custom.target".to_string()];
        svc.auto_start = false;

        let unit = svc.generate_systemd_unit();
        assert!(!unit.contains("After="));
        assert!(unit.contains("Requires=custom.target"));
        assert!(!unit.contains("User="));
        assert!(!unit.contains("Group="));
        assert!(!unit.contains("WorkingDirectory="));

        let cmds = svc.systemd_lifecycle_commands();
        assert_eq!(cmds, vec!["systemctl daemon-reload"]);
    }

    /// Tests launchd property list edge cases with non-daemon user agents, no arguments, and disabled `auto_start`.
    #[test]
    fn test_launchd_generation_edge_cases() {
        let svc =
            ServiceDefinition::new("com.acme.useragent", "/usr/bin/useragent").auto_start(false);

        let user_path = svc.launchd_plist_path(false);
        assert_eq!(
            user_path,
            PathBuf::from("~/Library/LaunchAgents/com.acme.useragent.plist")
        );

        let plist = svc.generate_launchd_plist();
        assert!(plist.contains("<key>RunAtLoad</key>\n    <false/>"));

        let cmds = svc.launchd_lifecycle_commands(false);
        assert_eq!(cmds.len(), 2);
        assert!(cmds
            .first()
            .cloned()
            .unwrap_or_default()
            .contains("launchctl bootstrap gui ~/Library/LaunchAgents/com.acme.useragent.plist"));
        assert!(cmds
            .get(1)
            .cloned()
            .unwrap_or_default()
            .contains("launchctl kickstart -k gui/com.acme.useragent"));
    }

    /// Tests FreeBSD rc script edge cases with no arguments, no user, and `auto_start` disabled.
    #[test]
    fn test_freebsd_generation_edge_cases() {
        let svc = ServiceDefinition::new("simple-rc", "/usr/local/bin/simple").auto_start(false);

        let rc = svc.generate_freebsd_rc_script();
        assert!(!rc.contains("command_args="));
        assert!(!rc.contains("simple-rc_user="));

        let cmds = svc.freebsd_lifecycle_commands();
        assert_eq!(cmds.len(), 0);
    }

    /// Tests SMF manifest generation fallback when description is None.
    #[test]
    fn test_smf_generation_fallback() {
        let svc = ServiceDefinition::new("smf-service", "/opt/site/bin/smf-service");
        let manifest = svc.generate_smf_manifest();
        assert!(manifest
            .contains("<common_name><loctext xml:lang=\"C\">smf-service</loctext></common_name>"));
    }

    /// Tests all combinations of supervisor platforms and service control actions.
    #[test]
    fn test_execute_control_all_supervisors_and_actions() {
        let mut executor = HostSupervisorExecutor::new();
        let svc = ServiceDefinition::new("matrix-daemon", "/bin/daemon").auto_start(true);
        let temp_dir =
            std::env::temp_dir().join(format!("msi_daemon_ctrl_test_{}", std::process::id()));

        // Register installed service
        let inst = executor.install_service(&svc, SupervisorType::Systemd, Some(&temp_dir));
        assert!(inst.is_ok());

        let supervisors = [
            SupervisorType::Systemd,
            SupervisorType::Launchd,
            SupervisorType::FreeBsdRc,
            SupervisorType::Smf,
        ];
        let actions = [
            ServiceControlAction::Start,
            ServiceControlAction::Stop,
            ServiceControlAction::Restart,
            ServiceControlAction::Enable,
            ServiceControlAction::Disable,
            ServiceControlAction::Delete,
        ];

        for sup in supervisors {
            for act in actions {
                assert!(executor.execute_control("matrix-daemon", act, sup).is_ok());
            }
        }

        // Test control when service name is not in installed_services (find returns None)
        assert!(executor
            .execute_control(
                "unknown-daemon",
                ServiceControlAction::Start,
                SupervisorType::Systemd
            )
            .is_ok());

        drop(fs::remove_dir_all(&temp_dir));
    }

    /// Tests installing service files across Launchd, FreeBSD, and SMF, as well as failure branches.
    #[test]
    fn test_install_service_all_variants_and_errors() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_daemon_install_test_{}", std::process::id()));
        let mut executor = HostSupervisorExecutor::new();
        let svc = ServiceDefinition::new("test-agent", "/usr/bin/test-agent");

        // Launchd
        let res_launchd = executor.install_service(&svc, SupervisorType::Launchd, Some(&temp_dir));
        assert!(res_launchd.is_ok());

        // Second install when parent directory already exists (exercises parent.exists() == true branch)
        let svc2 = ServiceDefinition::new("second-agent", "/usr/bin/second-agent");
        let res_second = executor.install_service(&svc2, SupervisorType::Launchd, Some(&temp_dir));
        assert!(res_second.is_ok());

        // FreeBSD rc (sets executable permissions on Unix)
        let res_freebsd =
            executor.install_service(&svc, SupervisorType::FreeBsdRc, Some(&temp_dir));
        assert!(res_freebsd.is_ok());

        // SMF
        let res_smf = executor.install_service(&svc, SupervisorType::Smf, Some(&temp_dir));
        assert!(res_smf.is_ok());

        // Windows SCM
        let res_scm = executor.install_service(&svc, SupervisorType::WindowsScm, Some(&temp_dir));
        assert!(res_scm.is_ok());

        // Failure when parent path is blocked by a file (making create_dir_all fail)
        let file_as_dir = temp_dir.join("blocked_dir_file");
        drop(fs::write(&file_as_dir, b"not a directory"));
        let blocked_prefix = file_as_dir.join("sub");
        let res_blocked =
            executor.install_service(&svc, SupervisorType::Systemd, Some(&blocked_prefix));
        assert!(res_blocked.is_err());

        // Failure when write to target_path fails (target_path itself is an existing directory)
        let dir_target = temp_dir.join("lib/systemd/system/dir_target.service");
        drop(fs::create_dir_all(&dir_target));
        let svc_dir = ServiceDefinition::new("dir_target", "/usr/bin/dir_target");
        let res_write_err =
            executor.install_service(&svc_dir, SupervisorType::Systemd, Some(&temp_dir));
        assert!(res_write_err.is_err());

        // Failure when installing with root_prefix = None onto a non-directory parent (/dev/null)
        #[cfg(unix)]
        {
            let bad_root_svc = ServiceDefinition::new("/dev/null/bad_svc", "/usr/bin/bad_svc");
            let res_no_prefix =
                executor.install_service(&bad_root_svc, SupervisorType::Systemd, None);
            assert!(res_no_prefix.is_err());
        }

        drop(fs::remove_dir_all(&temp_dir));
    }

    /// Tests live dispatch (`dry_run` = false) in `execute_control`.
    #[test]
    fn test_execute_control_live_command_error() {
        let mut executor = HostSupervisorExecutor::new().with_dry_run(false);
        // Attempting to control a nonexistent service in live mode fails with MsiError::Io
        let res = executor.execute_control(
            "nonexistent-mock-service-msi",
            ServiceControlAction::Start,
            SupervisorType::Systemd,
        );
        assert!(res.is_err());
    }

    /// Tests supervisor command spawn error using invalid shell path.
    #[test]
    fn test_run_supervisor_command_spawn_error() {
        let res = HostSupervisorExecutor::run_supervisor_command_with_shell(
            "/nonexistent/mock_sh_binary_msi",
            "true",
            1000,
        );
        assert!(res.is_err());
    }

    /// Tests rollback branches where services were not started, not enabled, and unit file does not exist.
    #[test]
    fn test_rollback_inactive_and_missing_file() {
        let mut executor = HostSupervisorExecutor::new();
        let record = InstalledService {
            name: "phantom-service".to_string(),
            supervisor: SupervisorType::Systemd,
            unit_file_path: PathBuf::from("/nonexistent/path/phantom.service"),
            was_started: false,
            was_enabled: false,
        };
        executor.installed_services.push(record);

        let res = executor.rollback();
        assert!(res.is_ok());
        assert_eq!(executor.installed_services.len(), 0);
    }

    /// Tests `Win32ServiceManager` command synthesis, `/etc/systemd/system/` paths, launchd load/unload, and Windows SCM lifecycle dispatch.
    #[test]

    fn test_win32_service_manager_and_systemd_etc() {
        let svc = ServiceDefinition::new("LibScript_MySQL", r"C:\Program Files\MySQL\mysqld.exe")
            .display_name("MySQL Database Server")
            .arg("--console")
            .after("Tcpip")
            .auto_start(true);

        // Systemd /etc path
        assert_eq!(
            svc.systemd_etc_unit_path(),
            PathBuf::from("/etc/systemd/system/LibScript_MySQL.service")
        );

        // Launchd load / unload
        assert!(svc
            .launchd_load_command(true)
            .contains("launchctl load -w /Library/LaunchDaemons/"));
        assert!(svc
            .launchd_unload_command(true)
            .contains("launchctl unload -w /Library/LaunchDaemons/"));

        // Win32 SCM commands
        let create_cmd = Win32ServiceManager::create_service_command(&svc);
        assert!(create_cmd.contains("sc.exe create \"LibScript_MySQL\""));
        assert!(create_cmd.contains("binPath= \"C:\\Program Files\\MySQL\\mysqld.exe --console\""));
        assert!(create_cmd.contains("start= auto"));
        assert!(create_cmd.contains("DisplayName= \"MySQL Database Server\""));
        assert!(create_cmd.contains("depend= "));
        assert!(create_cmd.contains("Tcpip"));

        let mut manual_svc =
            ServiceDefinition::new("LibScript_Manual", "C:\\bin\\manual.exe").auto_start(false);
        manual_svc.after.clear();
        let manual_create_cmd = Win32ServiceManager::create_service_command(&manual_svc);
        assert!(manual_create_cmd.contains("start= demand"));
        assert!(!manual_create_cmd.contains("depend="));
        let manual_scm_cmds = manual_svc.windows_scm_lifecycle_commands();
        assert_eq!(manual_scm_cmds.len(), 1);
        assert!(manual_scm_cmds
            .first()
            .cloned()
            .unwrap_or_default()
            .contains("sc.exe create"));

        assert_eq!(
            Win32ServiceManager::start_service_command("LibScript_MySQL"),
            "sc.exe start \"LibScript_MySQL\""
        );
        assert_eq!(
            Win32ServiceManager::control_service_command("LibScript_MySQL", "paramchange"),
            "sc.exe control \"LibScript_MySQL\" paramchange"
        );
        assert_eq!(
            Win32ServiceManager::stop_service_command("LibScript_MySQL"),
            "sc.exe stop \"LibScript_MySQL\""
        );
        assert_eq!(
            Win32ServiceManager::delete_service_command("LibScript_MySQL"),
            "sc.exe delete \"LibScript_MySQL\""
        );

        let scm_cmds = svc.windows_scm_lifecycle_commands();
        assert_eq!(scm_cmds.len(), 2);
        assert!(scm_cmds
            .first()
            .cloned()
            .unwrap_or_default()
            .contains("sc.exe create"));
        assert_eq!(
            scm_cmds.get(1).cloned().unwrap_or_default(),
            "sc.exe start \"LibScript_MySQL\""
        );
    }

    /// Tests `HostSupervisorExecutor` command generation across all `WindowsScm` control actions.
    #[test]
    fn test_win32_supervisor_executor_control_actions() {
        // Dispatch via HostSupervisorExecutor
        let mut executor = HostSupervisorExecutor::new();
        for action in [
            ServiceControlAction::Start,
            ServiceControlAction::Stop,
            ServiceControlAction::Restart,
            ServiceControlAction::Enable,
            ServiceControlAction::Disable,
            ServiceControlAction::Delete,
        ] {
            assert!(executor
                .execute_control("LibScript_MySQL", action, SupervisorType::WindowsScm)
                .is_ok());
        }

        let cmds = executor.executed_commands();
        assert_eq!(cmds.len(), 6);
        assert_eq!(
            cmds.first().cloned().unwrap_or_default(),
            "sc.exe start \"LibScript_MySQL\""
        );
        assert_eq!(
            cmds.get(1).cloned().unwrap_or_default(),
            "sc.exe stop \"LibScript_MySQL\""
        );
        assert!(cmds
            .get(2)
            .cloned()
            .unwrap_or_default()
            .contains("sc.exe stop"));
        assert!(cmds
            .get(2)
            .cloned()
            .unwrap_or_default()
            .contains("sc.exe start"));
        assert_eq!(
            cmds.get(3).cloned().unwrap_or_default(),
            "sc.exe config \"LibScript_MySQL\" start= auto"
        );
        assert_eq!(
            cmds.get(4).cloned().unwrap_or_default(),
            "sc.exe config \"LibScript_MySQL\" start= disabled"
        );
        assert_eq!(
            cmds.get(5).cloned().unwrap_or_default(),
            "sc.exe delete \"LibScript_MySQL\""
        );

        // Host detection
        let host = SupervisorType::detect_host();
        match host {
            SupervisorType::WindowsScm
            | SupervisorType::Systemd
            | SupervisorType::Launchd
            | SupervisorType::FreeBsdRc
            | SupervisorType::Smf => {}
        }
    }

    /// Tests that Windows NT kernel and file system drivers are explicitly rejected on non-Windows platforms.
    #[test]
    fn test_driver_rejection_and_supervisor_target_os() {
        assert_eq!(SupervisorType::Systemd.target_os(), TargetOs::Linux);
        assert_eq!(SupervisorType::Launchd.target_os(), TargetOs::MacOs);
        assert_eq!(SupervisorType::FreeBsdRc.target_os(), TargetOs::FreeBsd);
        assert_eq!(SupervisorType::Smf.target_os(), TargetOs::SunOs);
        assert_eq!(SupervisorType::WindowsScm.target_os(), TargetOs::Windows);

        let temp_dir = std::env::temp_dir().join("msi_test_driver_rejection");
        drop(fs::create_dir_all(&temp_dir));

        let kernel_svc =
            ServiceDefinition::new("driver_kernel", "/bin/driver").service_type(0x0000_0001);
        let fs_svc = ServiceDefinition::new("driver_fs", "/bin/driver").service_type(0x0000_0002);
        let win32_svc =
            ServiceDefinition::new("standard_svc", "/bin/standard").service_type(0x0000_0010);

        let mut executor = HostSupervisorExecutor::new().with_dry_run(true);

        // Kernel driver rejection across POSIX supervisors
        for &sup in &[
            SupervisorType::Systemd,
            SupervisorType::Launchd,
            SupervisorType::FreeBsdRc,
            SupervisorType::Smf,
        ] {
            let res = executor.install_service(&kernel_svc, sup, Some(&temp_dir));
            assert_eq!(
                res,
                Err(MsiError::UnsupportedPlatformFeature {
                    feature: "SERVICE_KERNEL_DRIVER".to_string(),
                    target_os: sup.target_os(),
                    reason: "Windows NT kernel and file system drivers cannot be installed or supervised by POSIX service managers".to_string(),
                })
            );

            let res_fs = executor.install_service(&fs_svc, sup, Some(&temp_dir));
            assert_eq!(
                res_fs,
                Err(MsiError::UnsupportedPlatformFeature {
                    feature: "SERVICE_FILE_SYSTEM_DRIVER".to_string(),
                    target_os: sup.target_os(),
                    reason: "Windows NT kernel and file system drivers cannot be installed or supervised by POSIX service managers".to_string(),
                })
            );
        }

        // On WindowsScm, kernel and win32 services install successfully
        let res_win =
            executor.install_service(&kernel_svc, SupervisorType::WindowsScm, Some(&temp_dir));
        assert!(res_win.is_ok());

        let res_win32 =
            executor.install_service(&win32_svc, SupervisorType::Systemd, Some(&temp_dir));
        assert!(res_win32.is_ok());

        drop(fs::remove_dir_all(&temp_dir));
    }

    /// Tests `MsiServerRuntime` lifecycle transitions and SCM control codes (`STOP`, `SHUTDOWN`, `INTERROGATE`, unknown).
    #[test]
    fn test_msi_server_runtime_lifecycle_and_controls() {
        let mut runtime = MsiServerRuntime::default();
        assert_eq!(runtime.state(), ServiceLifecycleState::Stopped);
        assert!(!runtime.is_class_object_registered());
        assert!(!runtime.is_kill_event_signaled());

        // Stopping while already stopped fails
        assert!(runtime.stop().is_err());

        // Starting succeeds and registers class object
        assert!(runtime.start().is_ok());
        assert_eq!(runtime.state(), ServiceLifecycleState::Running);
        assert!(runtime.is_class_object_registered());
        assert!(!runtime.is_kill_event_signaled());

        // Starting while already running fails
        assert!(runtime.start().is_err());

        // Interrogate returns NO_ERROR
        assert_eq!(
            runtime.handle_control(SERVICE_CONTROL_INTERROGATE),
            NO_ERROR
        );
        assert_eq!(runtime.state(), ServiceLifecycleState::Running);

        // Unknown control code returns ERROR_CALL_NOT_IMPLEMENTED (120)
        assert_eq!(runtime.handle_control(999), ERROR_CALL_NOT_IMPLEMENTED);

        // SERVICE_CONTROL_STOP stops the runtime and signals kill event
        assert_eq!(runtime.handle_control(SERVICE_CONTROL_STOP), NO_ERROR);
        assert_eq!(runtime.state(), ServiceLifecycleState::Stopped);
        assert!(!runtime.is_class_object_registered());
        assert!(runtime.is_kill_event_signaled());

        // Restart and test SERVICE_CONTROL_SHUTDOWN
        assert!(runtime.start().is_ok());
        assert_eq!(runtime.handle_control(SERVICE_CONTROL_SHUTDOWN), NO_ERROR);
        assert_eq!(runtime.state(), ServiceLifecycleState::Stopped);

        let cloned = runtime.clone();
        assert_eq!(runtime, cloned);
        assert!(format!("{runtime:?}").contains("MsiServerRuntime"));
        assert_eq!(
            format!("{:?}", ServiceLifecycleState::StartPending),
            "StartPending"
        );
        assert_eq!(
            format!("{:?}", ServiceLifecycleState::StopPending),
            "StopPending"
        );
    }
}
