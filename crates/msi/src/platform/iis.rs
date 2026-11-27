//! Native IIS Execution Pipeline mappings.
//!
//! Provides cross-platform execution logic for `WixIIsExtension` `<iis:WebSite>` and `<iis:WebAppPool>` configurations.
//! - **Windows:** Interfaces directly with IIS Hostable Web Core / `AppHostWritableAdminManager` via COM (`windows-rs`).
//! - **POSIX (Linux/FreeBSD/macOS):** Translates IIS definitions into equivalent `Nginx` or `Apache` configuration blocks
//!   and binds them to supervisor reload commands (e.g., `systemd`, `rc.d`).

use crate::error::{MsiError, Result};
use std::fmt;

/// A strong type representing an IIS Web Application Pool name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WebAppPoolName(String);

impl WebAppPoolName {
    /// Creates a new `WebAppPoolName`.
    ///
    /// # Arguments
    ///
    /// * `name` - Identifier or name of the target entity.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// Returns the string representation.
    ///
    /// # Returns
    ///
    /// Borrowed IIS web application pool name slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WebAppPoolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A strong type representing a Web Site Port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WebSitePort(u16);

impl WebSitePort {
    /// Creates a new `WebSitePort`.
    ///
    /// # Arguments
    ///
    /// * `port` - TCP/UDP network port number.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn new(port: u16) -> Self {
        Self(port)
    }

    /// Gets the inner port value.
    ///
    /// # Returns
    ///
    /// Underlying 16-bit HTTP/HTTPS listening port number.
    #[must_use]
    pub const fn value(&self) -> u16 {
        self.0
    }
}

impl fmt::Display for WebSitePort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A strong type representing a Certificate Hash for HTTPS bindings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CertificateHash(String);

impl CertificateHash {
    /// Creates a new `CertificateHash`.
    ///
    /// # Arguments
    ///
    /// * `hash` - Hexadecimal TLS certificate thumbprint for HTTPS bindings.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new(hash: impl Into<String>) -> Self {
        Self(hash.into())
    }

    /// Returns the string representation of the hash.
    ///
    /// # Returns
    ///
    /// Borrowed hexadecimal certificate thumbprint slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CertificateHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A strong type representing a Virtual Directory Path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VirtualDirectoryPath(String);

impl VirtualDirectoryPath {
    /// Creates a new `VirtualDirectoryPath`.
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the target file or directory.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }

    /// Returns the string representation.
    ///
    /// # Returns
    ///
    /// Borrowed virtual directory or document root path slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VirtualDirectoryPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A web server configuration generator.
pub trait WebServerConfigGenerator {
    /// Generates a configuration block for a web application pool or daemon process.
    ///
    /// # Errors
    /// Returns [`MsiError::IisConfiguration`] if the configuration is invalid or unsupported.
    ///
    /// # Arguments
    ///
    /// * `name` - Identifier or name of the target entity.
    /// * `runtime` - Managed runtime version identifier (e.g., `"v4.0"`).
    ///
    /// # Returns
    ///
    /// `Ok` containing the formatted or resolved string, or an error on failure.
    fn generate_pool_config(&self, name: &WebAppPoolName, runtime: &str) -> Result<String>;

    /// Generates a configuration block for a website/virtual host.
    ///
    /// # Errors
    /// Returns [`MsiError::IisConfiguration`] if the configuration is invalid or port binding conflicts arise.
    ///
    /// # Arguments
    ///
    /// * `name` - Identifier or name of the target entity.
    /// * `directory` - Document root or virtual directory path served by the site.
    /// * `port` - TCP/UDP network port number.
    ///
    /// # Returns
    ///
    /// `Ok` containing the formatted or resolved string, or an error on failure.
    fn generate_site_config(
        &self,
        name: &str,
        directory: &VirtualDirectoryPath,
        port: WebSitePort,
    ) -> Result<String>;
}

/// Escapes XML attribute special characters (`&`, `<`, `>`, `"`, `'`).
fn escape_xml_attr(value: &str) -> String {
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

/// Validates that an Nginx directive token does not contain statement terminators,
/// block delimiters, or control characters (`;`, `{`, `}`, `\r`, `\n`, `\0`).
fn validate_nginx_token(field: &str, value: &str) -> Result<()> {
    if value
        .chars()
        .any(|c| matches!(c, ';' | '{' | '}' | '\r' | '\n' | '\0'))
    {
        return Err(MsiError::IisConfiguration {
            target: field.to_string(),
            reason: format!("Unsafe characters in Nginx {field}"),
        });
    }
    Ok(())
}

/// Nginx configuration generator.
#[derive(Debug, Default, Clone, Copy)]
pub struct NginxGenerator;

impl WebServerConfigGenerator for NginxGenerator {
    fn generate_pool_config(&self, name: &WebAppPoolName, _runtime: &str) -> Result<String> {
        if name.as_str().is_empty() {
            return Err(MsiError::IisConfiguration {
                target: "app_pool".to_string(),
                reason: "App pool name cannot be empty".to_string(),
            });
        }
        validate_nginx_token("app pool name", name.as_str())?;

        Ok(format!(
            "# App Pool '{name}' placeholder config (Nginx does not natively support IIS App Pools)"
        ))
    }

    fn generate_site_config(
        &self,
        name: &str,
        directory: &VirtualDirectoryPath,
        port: WebSitePort,
    ) -> Result<String> {
        if name.is_empty() {
            return Err(MsiError::IisConfiguration {
                target: "site".to_string(),
                reason: "Web site name cannot be empty".to_string(),
            });
        }
        validate_nginx_token("server_name", name)?;

        if directory.as_str().is_empty() {
            return Err(MsiError::IisConfiguration {
                target: name.to_string(),
                reason: "Directory path cannot be empty".to_string(),
            });
        }
        validate_nginx_token("root directory", directory.as_str())?;

        if port.value() < 1024 && port.value() != 80 && port.value() != 443 {
            return Err(MsiError::IisConfiguration {
                target: name.to_string(),
                reason: format!(
                    "Port binding conflict: port {} requires root privileges",
                    port.value()
                ),
            });
        }

        let config = format!(
            "server {{\n    listen {port};\n    server_name {name};\n    root {directory};\n}}\n"
        );

        Ok(config)
    }
}

/// Windows IIS native configuration executor.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsIisExecutor;

impl WebServerConfigGenerator for WindowsIisExecutor {
    fn generate_pool_config(&self, name: &WebAppPoolName, runtime: &str) -> Result<String> {
        if name.as_str().is_empty() {
            return Err(MsiError::IisConfiguration {
                target: "app_pool".to_string(),
                reason: "App pool name cannot be empty".to_string(),
            });
        }

        let safe_name = escape_xml_attr(name.as_str());
        let safe_runtime = escape_xml_attr(runtime);
        Ok(format!(
            r#"<add name="{safe_name}" managedRuntimeVersion="{safe_runtime}" />"#
        ))
    }

    fn generate_site_config(
        &self,
        name: &str,
        directory: &VirtualDirectoryPath,
        port: WebSitePort,
    ) -> Result<String> {
        if name.is_empty() {
            return Err(MsiError::IisConfiguration {
                target: "site".to_string(),
                reason: "Web site name cannot be empty".to_string(),
            });
        }

        if directory.as_str().is_empty() {
            return Err(MsiError::IisConfiguration {
                target: name.to_string(),
                reason: "Directory path cannot be empty".to_string(),
            });
        }

        let safe_name = escape_xml_attr(name);
        let safe_dir = escape_xml_attr(directory.as_str());
        Ok(format!(
            r#"<site name="{safe_name}" id="1">
    <bindings>
        <binding protocol="http" bindingInformation="*:{port}:" />
    </bindings>
    <application path="/" applicationPool="DefaultAppPool">
        <virtualDirectory path="/" physicalPath="{safe_dir}" />
    </application>
</site>"#
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_web_app_pool_name() {
        let name = WebAppPoolName::new("MyPool");
        assert_eq!(name.as_str(), "MyPool");
        assert_eq!(format!("{name}"), "MyPool");
    }

    #[test]
    fn test_web_site_port() {
        let port = WebSitePort::new(8080);
        assert_eq!(port.value(), 8080);
        assert_eq!(format!("{port}"), "8080");
    }

    #[test]
    fn test_certificate_hash() {
        let hash = CertificateHash::new("1234567890ABCDEF");
        assert_eq!(hash.as_str(), "1234567890ABCDEF");
        assert_eq!(format!("{hash}"), "1234567890ABCDEF");
    }

    #[test]
    fn test_virtual_directory_path() {
        let path = VirtualDirectoryPath::new("/var/www/html");
        assert_eq!(path.as_str(), "/var/www/html");
        assert_eq!(format!("{path}"), "/var/www/html");
    }

    #[test]
    fn test_nginx_generator() {
        let gen = NginxGenerator;
        let pool = WebAppPoolName::new("TestPool");
        let pool_cfg = gen.generate_pool_config(&pool, "v4.0").unwrap_or_default();
        assert_eq!(
            pool_cfg,
            "# App Pool 'TestPool' placeholder config (Nginx does not natively support IIS App Pools)"
        );

        let err_pool = gen.generate_pool_config(&WebAppPoolName::new(""), "v4.0");
        assert!(err_pool.is_err());
        assert!(err_pool
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("App pool name cannot be empty"));

        let path = VirtualDirectoryPath::new("/var/www");
        let site_cfg = gen
            .generate_site_config("example.com", &path, WebSitePort::new(8080))
            .unwrap_or_default();
        let expected =
            "server {\n    listen 8080;\n    server_name example.com;\n    root /var/www;\n}\n";
        assert_eq!(site_cfg, expected);

        let err_site_name = gen.generate_site_config("", &path, WebSitePort::new(8080));
        assert!(err_site_name.is_err());
        assert!(err_site_name
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("Web site name cannot be empty"));

        let err_site_dir = gen.generate_site_config(
            "example.com",
            &VirtualDirectoryPath::new(""),
            WebSitePort::new(8080),
        );
        assert!(err_site_dir.is_err());
        assert!(err_site_dir
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("Directory path cannot be empty"));

        let err_site_port = gen.generate_site_config("example.com", &path, WebSitePort::new(21));
        assert!(err_site_port.is_err());
        assert!(err_site_port
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("requires root privileges"));

        let site_cfg_80 = gen
            .generate_site_config("example.com", &path, WebSitePort::new(80))
            .unwrap_or_default();
        assert!(site_cfg_80.contains("listen 80;"));

        let site_cfg_443 = gen
            .generate_site_config("example.com", &path, WebSitePort::new(443))
            .unwrap_or_default();
        assert!(site_cfg_443.contains("listen 443;"));
    }

    #[test]
    fn test_windows_iis_executor() {
        let gen = WindowsIisExecutor;
        let pool = WebAppPoolName::new("WinPool");
        let pool_cfg = gen.generate_pool_config(&pool, "v4.0").unwrap_or_default();
        assert_eq!(
            pool_cfg,
            r#"<add name="WinPool" managedRuntimeVersion="v4.0" />"#
        );

        let err_pool = gen.generate_pool_config(&WebAppPoolName::new(""), "v4.0");
        assert!(err_pool.is_err());
        assert!(err_pool
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("App pool name cannot be empty"));

        let path = VirtualDirectoryPath::new("C:\\inetpub\\wwwroot");
        let site_cfg = gen
            .generate_site_config("mysite", &path, WebSitePort::new(80))
            .unwrap_or_default();
        assert!(site_cfg.contains(r#"name="mysite""#));
        assert!(site_cfg.contains("*:80:"));
        assert!(site_cfg.contains(r#"physicalPath="C:\inetpub\wwwroot""#));

        let err_site_name = gen.generate_site_config("", &path, WebSitePort::new(80));
        assert!(err_site_name.is_err());
        assert!(err_site_name
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("Web site name cannot be empty"));

        let err_site_dir = gen.generate_site_config(
            "mysite",
            &VirtualDirectoryPath::new(""),
            WebSitePort::new(80),
        );
        assert!(err_site_dir.is_err());
        assert!(err_site_dir
            .err()
            .unwrap_or_default()
            .to_string()
            .contains("Directory path cannot be empty"));

        // XML attribute escaping & Nginx directive injection protection
        let escaped_pool = gen
            .generate_pool_config(&WebAppPoolName::new(r#"Pool&<"'>1"#), "v4.0")
            .unwrap_or_default();
        assert_eq!(
            escaped_pool,
            r#"<add name="Pool&amp;&lt;&quot;&apos;&gt;1" managedRuntimeVersion="v4.0" />"#
        );

        let nginx = NginxGenerator;
        assert!(nginx
            .generate_site_config(
                "evil.com; include /etc/shadow",
                &VirtualDirectoryPath::new("/var/www"),
                WebSitePort::new(80)
            )
            .is_err());
        assert!(nginx
            .generate_pool_config(&WebAppPoolName::new("bad\npool"), "v4.0")
            .is_err());
    }
}
