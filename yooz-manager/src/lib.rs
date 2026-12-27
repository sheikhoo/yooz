//! YOOZ Manager: executable JAR supervision, health checks, and restart policy.
//!
//! Each application runs as a child JVM process. YOOZ does not execute Java
//! bytecode itself. A Spring Boot JAR keeps its embedded web server.

#![forbid(unsafe_code)]

mod error;
mod health;
mod java;
mod logs;
mod process;
mod redact;
mod supervisor;
mod war;

pub use error::ManagerError;
pub use health::ProbeAccess;
pub use java::{detect_java, parse_major_version, JavaRuntime};
pub use redact::redact_argument;
pub use supervisor::{
    parse_backend_address, ApplicationState, ApplicationStatus, PreparedWarReplacement, Supervisor,
};
pub use war::WarRuntime;
pub use yooz_isolate::AppliedIsolation;

/// Crate name used by workspace version reporting.
pub const CRATE_NAME: &str = "yooz-manager";

/// Package version inherited from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::{CRATE_NAME, VERSION};

    #[test]
    fn exposes_crate_identity() {
        assert_eq!(CRATE_NAME, "yooz-manager");
        assert!(!VERSION.is_empty());
    }
}
