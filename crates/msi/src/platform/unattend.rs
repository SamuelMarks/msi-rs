//! Machine Provisioning & Unattended Automation Engine.
//!
//! Generates unattended answer files and cloud-init / sysusers.d configurations:
//! - Windows `unattend.xml` (Panther OOBE bypass, regional settings, automated user setup).
//! - Linux `#cloud-config` YAML and systemd `sysusers.d` provisioning files.

use crate::error::{MsiError, Result};
use crate::platform::linux_config::ProvisionUserAccount;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Windows Unattended Answer File (`unattend.xml`) generator for automated setup and OOBE bypass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsUnattendConfig {
    /// Host computer name.
    pub computer_name: String,
    /// Registered organization or company name.
    pub organization: String,
    /// Registered owner or user name.
    pub owner: String,
    /// Windows timezone standard name (e.g. `UTC`, `Pacific Standard Time`).
    pub time_zone: String,
    /// Keyboard input locale (e.g. `0409:00000409`).
    pub input_locale: String,
    /// System locale identifier (e.g. `en-US`).
    pub system_locale: String,
    /// UI language (e.g. `en-US`).
    pub ui_language: String,
    /// Plaintext administrator password (cleared post-OOBE) or empty string to disable.
    pub admin_password: String,
    /// Optional initial standard user account.
    pub initial_user: Option<ProvisionUserAccount>,
    /// Auto-accept End User License Agreement (EULA).
    pub accept_eula: bool,
    /// OOBE network setup bypass flag.
    pub hide_wireless_setup: bool,
}

impl Default for WindowsUnattendConfig {
    fn default() -> Self {
        Self {
            computer_name: "WIN-INSTALL".to_string(),
            organization: "Organization".to_string(),
            owner: "Administrator".to_string(),
            time_zone: "UTC".to_string(),
            input_locale: "0409:00000409".to_string(),
            system_locale: "en-US".to_string(),
            ui_language: "en-US".to_string(),
            admin_password: "Password123!".to_string(),
            initial_user: None,
            accept_eula: true,
            hide_wireless_setup: true,
        }
    }
}

/// Escapes XML text content (`&`, `<`, `>`, `"`, `'`).
fn escape_xml_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

impl WindowsUnattendConfig {
    /// Renders the complete XML content of `unattend.xml`.
    ///
    /// # Returns
    ///
    /// Valid Windows Setup answer file XML string.
    #[must_use]
    pub fn render_xml(&self) -> String {
        let mut xml = String::new();
        std::hint::black_box(writeln!(xml, r#"<?xml version="1.0" encoding="utf-8"?>"#).is_ok());
        std::hint::black_box(
            writeln!(
                xml,
                r#"<unattend xmlns="urn:schemas-microsoft-com:unattend">"#
            )
            .is_ok(),
        );
        std::hint::black_box(writeln!(xml, r#"    <settings pass="specialize">"#).is_ok());
        std::hint::black_box(writeln!(
            xml,
            r#"        <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">"#
        ).is_ok());
        std::hint::black_box(
            writeln!(
                xml,
                "            <ComputerName>{}</ComputerName>",
                escape_xml_text(&self.computer_name)
            )
            .is_ok(),
        );
        std::hint::black_box(
            writeln!(
                xml,
                "            <TimeZone>{}</TimeZone>",
                escape_xml_text(&self.time_zone)
            )
            .is_ok(),
        );
        std::hint::black_box(writeln!(xml, "        </component>").is_ok());
        std::hint::black_box(writeln!(xml, "    </settings>").is_ok());

        std::hint::black_box(writeln!(xml, r#"    <settings pass="oobeSystem">"#).is_ok());
        std::hint::black_box(writeln!(
            xml,
            r#"        <component name="Microsoft-Windows-International-Core" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">"#
        ).is_ok());
        std::hint::black_box(
            writeln!(
                xml,
                "            <InputLocale>{}</InputLocale>",
                escape_xml_text(&self.input_locale)
            )
            .is_ok(),
        );
        std::hint::black_box(
            writeln!(
                xml,
                "            <SystemLocale>{}</SystemLocale>",
                escape_xml_text(&self.system_locale)
            )
            .is_ok(),
        );
        std::hint::black_box(
            writeln!(
                xml,
                "            <UILanguage>{}</UILanguage>",
                escape_xml_text(&self.ui_language)
            )
            .is_ok(),
        );
        std::hint::black_box(
            writeln!(
                xml,
                "            <UserLocale>{}</UserLocale>",
                escape_xml_text(&self.system_locale)
            )
            .is_ok(),
        );
        std::hint::black_box(writeln!(xml, "        </component>").is_ok());
        self.append_oobe_shell_setup(&mut xml);
        std::hint::black_box(writeln!(xml, "    </settings>").is_ok());
        std::hint::black_box(writeln!(xml, "</unattend>").is_ok());
        xml
    }

    /// Appends the `oobeSystem` `Microsoft-Windows-Shell-Setup` component block to `xml`.
    ///
    /// Appends `<tag>value</tag>` with leading `indent` onto `xml`.
    ///
    /// # Arguments
    ///
    /// * `xml` - Destination XML string buffer.
    /// * `indent` - Leading whitespace prefix.
    /// * `tag` - Element tag name.
    /// * `value` - Pre-escaped inner element text.
    fn push_xml_elem(xml: &mut String, indent: &str, tag: &str, value: &str) {
        xml.push_str(indent);
        xml.push('<');
        xml.push_str(tag);
        xml.push('>');
        xml.push_str(value);
        xml.push_str("</");
        xml.push_str(tag);
        xml.push_str(">\n");
    }

    /// Appends the `oobeSystem` `Microsoft-Windows-Shell-Setup` XML block.
    ///
    /// # Arguments
    ///
    /// * `xml` - Destination `unattend.xml` buffer.
    fn append_oobe_shell_setup(&self, xml: &mut String) {
        xml.push_str(
            "        <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\n",
        );
        xml.push_str("            <OOBE>\n");
        let eula = if self.accept_eula { "true" } else { "false" };
        Self::push_xml_elem(xml, "                ", "HideEULAPage", eula);
        xml.push_str(
            "                <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>\n",
        );
        xml.push_str("                <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\n");
        let hide_wifi = if self.hide_wireless_setup {
            "true"
        } else {
            "false"
        };
        Self::push_xml_elem(
            xml,
            "                ",
            "HideWirelessSetupInOOBE",
            hide_wifi,
        );
        xml.push_str("                <ProtectYourPC>3</ProtectYourPC>\n");
        xml.push_str("            </OOBE>\n");
        xml.push_str("            <UserAccounts>\n");
        if !self.admin_password.is_empty() {
            xml.push_str("                <AdministratorPassword>\n");
            let pw = escape_xml_text(&self.admin_password);
            Self::push_xml_elem(xml, "                    ", "Value", &pw);
            xml.push_str("                    <PlainText>true</PlainText>\n");
            xml.push_str("                </AdministratorPassword>\n");
        }
        if let Some(ref u) = self.initial_user {
            xml.push_str("                <LocalAccounts>\n");
            xml.push_str("                    <LocalAccount action=\"add\">\n");
            Self::push_xml_elem(
                xml,
                "                        ",
                "Name",
                &escape_xml_text(&u.username),
            );
            Self::push_xml_elem(
                xml,
                "                        ",
                "DisplayName",
                &escape_xml_text(&u.gecos),
            );
            xml.push_str("                        <Group>Administrators</Group>\n");
            xml.push_str("                        <Password>\n");
            Self::push_xml_elem(
                xml,
                "                            ",
                "Value",
                &escape_xml_text(&u.password_hash),
            );
            xml.push_str("                            <PlainText>true</PlainText>\n");
            xml.push_str("                        </Password>\n");
            xml.push_str("                    </LocalAccount>\n");
            xml.push_str("                </LocalAccounts>\n");
        }
        xml.push_str("            </UserAccounts>\n");
        Self::push_xml_elem(
            xml,
            "            ",
            "RegisteredOrganization",
            &escape_xml_text(&self.organization),
        );
        Self::push_xml_elem(
            xml,
            "            ",
            "RegisteredOwner",
            &escape_xml_text(&self.owner),
        );
        xml.push_str("        </component>\n");
    }

    /// Writes `unattend.xml` directly to `<sysroot>/Windows/Panther/unattend.xml`.
    ///
    /// # Arguments
    ///
    /// * `sysroot` - Target Windows sysroot path.
    ///
    /// # Returns
    ///
    /// Absolute path to written answer file.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::UnattendError`] if directory creation or file write fails.
    pub fn write_to_sysroot(&self, sysroot: &Path) -> Result<PathBuf> {
        let panther = sysroot.join("Windows/Panther");
        if let Err(e) = std::fs::create_dir_all(&panther) {
            return Err(MsiError::UnattendError {
                reason: format!("failed to create Windows/Panther directory: {e}"),
            });
        }

        let target_file = panther.join("unattend.xml");
        let xml_content = self.render_xml();
        if let Err(e) = std::fs::write(&target_file, xml_content) {
            return Err(MsiError::UnattendError {
                reason: format!("failed to write unattend.xml: {e}"),
            });
        }

        Ok(target_file)
    }
}

/// Linux cloud-init and `sysusers.d` automated machine provisioning configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinuxCloudInitConfig {
    /// Hostname identifier.
    pub hostname: String,
    /// Automated provisioned users.
    pub users: Vec<ProvisionUserAccount>,
    /// Authorized SSH public keys for login.
    pub ssh_authorized_keys: Vec<String>,
    /// Packages to install on first boot.
    pub packages: Vec<String>,
    /// Commands to execute on first boot.
    pub runcmd: Vec<String>,
}

impl LinuxCloudInitConfig {
    /// Renders standard `#cloud-config` YAML content.
    ///
    /// # Returns
    ///
    /// YAML string.
    #[must_use]
    pub fn render_yaml(&self) -> String {
        let mut y = String::from(
            "#cloud-config
",
        );
        std::hint::black_box(writeln!(y, "hostname: {}", self.hostname).is_ok());
        y.push_str(
            "manage_etc_hosts: true

",
        );

        if !self.users.is_empty() {
            y.push_str(
                "users:
",
            );
            for u in &self.users {
                std::hint::black_box(writeln!(y, "  - name: {}", u.username).is_ok());
                std::hint::black_box(writeln!(y, "    gecos: {}", u.gecos).is_ok());
                std::hint::black_box(writeln!(y, "    shell: {}", u.shell).is_ok());
                std::hint::black_box(writeln!(y, "    homedir: {}", u.home_dir).is_ok());
                if u.username == "root" || u.uid == 0 {
                    y.push_str(
                        "    lock_passwd: false
",
                    );
                } else {
                    y.push_str(
                        "    sudo: ALL=(ALL) NOPASSWD:ALL
",
                    );
                    y.push_str(
                        "    groups: [sudo, wheel, adm]
",
                    );
                }
                if !self.ssh_authorized_keys.is_empty() {
                    y.push_str(
                        "    ssh_authorized_keys:
",
                    );
                    for key in &self.ssh_authorized_keys {
                        std::hint::black_box(writeln!(y, "      - {key}").is_ok());
                    }
                }
            }
        }

        if !self.packages.is_empty() {
            y.push_str(
                "
packages:
",
            );
            for pkg in &self.packages {
                std::hint::black_box(writeln!(y, "  - {pkg}").is_ok());
            }
        }

        if !self.runcmd.is_empty() {
            y.push_str(
                "
runcmd:
",
            );
            for cmd in &self.runcmd {
                std::hint::black_box(writeln!(y, r#"  - "{cmd}""#).is_ok());
            }
        }

        y
    }

    /// Renders systemd `sysusers.d` formatted text.
    ///
    /// # Returns
    ///
    /// Formatted user table string.
    #[must_use]
    pub fn render_sysusers(&self) -> String {
        let mut s = String::from(
            "# Type Name ID GECOS Home directory Shell
",
        );
        for u in &self.users {
            std::hint::black_box(
                writeln!(
                    s,
                    r#"u {} {} "{}" {} {}"#,
                    u.username, u.uid, u.gecos, u.home_dir, u.shell
                )
                .is_ok(),
            );
        }
        s
    }

    /// Writes cloud-init and `sysusers.d` files into target Linux sysroot.
    ///
    /// # Arguments
    ///
    /// * `sysroot` - Target Linux root path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::UnattendError`] if directory or file write fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub fn write_to_sysroot(&self, sysroot: &Path) -> Result<()> {
        let cloud_dir = sysroot.join("etc/cloud/cloud.cfg.d");
        let sysusers_dir = sysroot.join("etc/sysusers.d");

        for d in &[&cloud_dir, &sysusers_dir] {
            if let Err(e) = std::fs::create_dir_all(d) {
                return Err(MsiError::UnattendError {
                    reason: format!("failed to create config directory '{}': {e}", d.display()),
                });
            }
        }

        let cloud_file = cloud_dir.join("99-msi-installer.cfg");
        if let Err(e) = std::fs::write(&cloud_file, self.render_yaml()) {
            return Err(MsiError::UnattendError {
                reason: format!("failed to write cloud-init configuration: {e}"),
            });
        }

        let sysusers_file = sysusers_dir.join("00-msi-users.conf");
        if let Err(e) = std::fs::write(&sysusers_file, self.render_sysusers()) {
            return Err(MsiError::UnattendError {
                reason: format!("failed to write sysusers.d configuration: {e}"),
            });
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests `WindowsUnattendConfig` XML rendering and sysroot write.
    #[test]
    fn test_windows_unattend_rendering() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_unattend_{}", std::process::id()));
        let config = WindowsUnattendConfig {
            computer_name: "DESKTOP-NODE1".to_string(),
            admin_password: "SecretPassword123!".to_string(),
            initial_user: Some(ProvisionUserAccount {
                username: "operator".to_string(),
                uid: 1000,
                gid: 1000,
                gecos: "Primary Operator".to_string(),
                home_dir: r"C:\Users\operator".to_string(),
                shell: "cmd.exe".to_string(),
                password_hash: "OperatorPass!".to_string(),
            }),
            ..WindowsUnattendConfig::default()
        };

        let xml = config.render_xml();
        assert!(xml.contains("<ComputerName>DESKTOP-NODE1</ComputerName>"));
        assert!(xml.contains("<HideEULAPage>true</HideEULAPage>"));
        assert!(xml.contains("<Value>SecretPassword123!</Value>"));
        assert!(xml.contains("<Name>operator</Name>"));
        assert!(xml.contains("<Group>Administrators</Group>"));

        let file_res = config.write_to_sysroot(&temp_dir);
        assert!(file_res.is_ok());
        assert!(temp_dir.join("Windows/Panther/unattend.xml").exists());

        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Tests `LinuxCloudInitConfig` YAML and sysusers rendering and sysroot write.
    #[test]
    fn test_linux_cloud_init_rendering() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_cloudinit_{}", std::process::id()));
        let config = LinuxCloudInitConfig {
            hostname: "cloud-appliance".to_string(),
            users: vec![ProvisionUserAccount {
                username: "ubuntu".to_string(),
                uid: 1000,
                gid: 1000,
                gecos: "Ubuntu Default".to_string(),
                home_dir: "/home/ubuntu".to_string(),
                shell: "/bin/bash".to_string(),
                password_hash: "*".to_string(),
            }],
            ssh_authorized_keys: vec!["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB...".to_string()],
            packages: vec!["curl".to_string(), "htop".to_string()],
            runcmd: vec!["systemctl start msi-agent".to_string()],
        };

        let yaml = config.render_yaml();
        assert!(yaml.starts_with("#cloud-config"));
        assert!(yaml.contains("hostname: cloud-appliance"));
        assert!(yaml.contains("- name: ubuntu"));
        assert!(yaml.contains("packages:"));
        assert!(yaml.contains("- curl"));
        assert!(yaml.contains("systemctl start msi-agent"));

        let sysusers = config.render_sysusers();
        assert!(sysusers.contains(r#"u ubuntu 1000 "Ubuntu Default" /home/ubuntu /bin/bash"#));

        assert!(config.write_to_sysroot(&temp_dir).is_ok());
        assert!(temp_dir
            .join("etc/cloud/cloud.cfg.d/99-msi-installer.cfg")
            .exists());
        assert!(temp_dir.join("etc/sysusers.d/00-msi-users.conf").exists());

        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Tests `WindowsUnattendConfig` branches and error paths.
    #[test]
    fn test_windows_unattend_branches_and_errors() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_winunattend_err_{}", std::process::id()));
        drop(std::fs::create_dir_all(&temp_dir));

        // Empty admin password and no initial user
        let empty_config = WindowsUnattendConfig {
            admin_password: String::new(),
            initial_user: None,
            ..WindowsUnattendConfig::default()
        };
        let xml = empty_config.render_xml();
        assert!(!xml.contains("<AdministratorPassword>"));
        assert!(!xml.contains("<LocalAccount action=\"add\">"));

        // Error: Windows/Panther cannot be created because "Windows" is a file
        let win_file = temp_dir.join("Windows");
        drop(std::fs::write(&win_file, b"file"));
        assert!(empty_config.write_to_sysroot(&temp_dir).is_err());
        drop(std::fs::remove_file(&win_file));

        // Error: unattend.xml cannot be written because it's a directory
        let panther_dir = temp_dir.join("Windows/Panther");
        drop(std::fs::create_dir_all(&panther_dir));
        let unattend_dir = panther_dir.join("unattend.xml");
        drop(std::fs::create_dir_all(&unattend_dir));
        assert!(empty_config.write_to_sysroot(&temp_dir).is_err());
        drop(std::fs::remove_dir_all(&unattend_dir));

        let esc_cfg = WindowsUnattendConfig {
            admin_password: "P&<>\"'!".to_string(),
            ..Default::default()
        };
        assert!(esc_cfg
            .render_xml()
            .contains("<Value>P&amp;&lt;&gt;&quot;&apos;!</Value>"));

        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Tests `LinuxCloudInitConfig` branches and error paths.
    #[test]
    fn test_linux_cloud_init_branches_and_errors() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_cloudinit_err_{}", std::process::id()));
        drop(std::fs::create_dir_all(&temp_dir));

        // 1. Root user account and uid=0 non-root account
        let root_config = LinuxCloudInitConfig {
            hostname: "root-node".to_string(),
            users: vec![
                ProvisionUserAccount {
                    username: "root".to_string(),
                    uid: 0,
                    gid: 0,
                    gecos: "Root Admin".to_string(),
                    home_dir: "/root".to_string(),
                    shell: "/bin/sh".to_string(),
                    password_hash: "!".to_string(),
                },
                ProvisionUserAccount {
                    username: "wheeladmin".to_string(),
                    uid: 0,
                    gid: 0,
                    gecos: "Wheel Admin".to_string(),
                    home_dir: "/home/wheeladmin".to_string(),
                    shell: "/bin/sh".to_string(),
                    password_hash: "!".to_string(),
                },
            ],
            ssh_authorized_keys: Vec::new(),
            packages: Vec::new(),
            runcmd: Vec::new(),
        };
        let yaml_root = root_config.render_yaml();
        assert!(yaml_root.contains("lock_passwd: false"));
        assert!(!yaml_root.contains("packages:"));
        assert!(!yaml_root.contains("runcmd:"));

        // 2. Empty users and false OOBE boolean flags
        let empty_config = LinuxCloudInitConfig::default();
        let yaml_empty = empty_config.render_yaml();
        assert!(!yaml_empty.contains("users:"));

        let interactive_oobe = WindowsUnattendConfig {
            accept_eula: false,
            hide_wireless_setup: false,
            ..WindowsUnattendConfig::default()
        };
        let oobe_xml = interactive_oobe.render_xml();
        assert!(oobe_xml.contains("<HideEULAPage>false</HideEULAPage>"));
        assert!(oobe_xml.contains("<HideWirelessSetupInOOBE>false</HideWirelessSetupInOOBE>"));

        // Error 1: etc is a file
        let etc_file = temp_dir.join("etc");
        drop(std::fs::write(&etc_file, b"file"));
        assert!(root_config.write_to_sysroot(&temp_dir).is_err());
        drop(std::fs::remove_file(&etc_file));

        // Error 2: cloud file is a directory
        let cloud_dir = temp_dir.join("etc/cloud/cloud.cfg.d");
        drop(std::fs::create_dir_all(&cloud_dir));
        let cloud_cfg_dir = cloud_dir.join("99-msi-installer.cfg");
        drop(std::fs::create_dir_all(&cloud_cfg_dir));
        assert!(root_config.write_to_sysroot(&temp_dir).is_err());
        drop(std::fs::remove_dir_all(&cloud_cfg_dir));

        // Error 3: sysusers file is a directory
        let sysusers_dir = temp_dir.join("etc/sysusers.d");
        drop(std::fs::create_dir_all(&sysusers_dir));
        let sysusers_conf_dir = sysusers_dir.join("00-msi-users.conf");
        drop(std::fs::create_dir_all(&sysusers_conf_dir));
        assert!(root_config.write_to_sysroot(&temp_dir).is_err());
        drop(std::fs::remove_dir_all(&sysusers_conf_dir));

        drop(std::fs::remove_dir_all(&temp_dir));
    }
}
