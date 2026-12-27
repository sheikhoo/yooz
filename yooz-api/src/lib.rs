//! YOOZ Management API, SQLite metadata, and event stream.
//!
//! Remote management binds require TLS. Authentication is required for `/api/v1`
//! except login, bootstrap, and status. SQLite is used only on this management
//! plane and is never queried by the application request router.

#![forbid(unsafe_code)]

mod artifact;
mod auth;
mod backup;
mod console;
mod error;
mod events;
mod guard;
mod jvm_metrics;
mod models;
mod process_metrics;
mod routes;
pub mod secrets;
mod server;
mod store;
mod timeutil;

pub use auth::hash_password;
pub use backup::{backup_installation, restore_installation, BackupManifest};
pub use error::{ApiError, ErrorDetail};
pub use events::EventBus;
pub use models::{
    AcceptedOperation, ApplicationResource, CreateApplicationRequest, DeploymentResource,
    EventResource, OperationResource, Page, StoredApplication,
};
pub use secrets::SecretKeyring;
pub use server::{run_management_api, BoundManagement};
pub use store::{AuditWrite, Store};

/// Crate name used by workspace version reporting.
pub const CRATE_NAME: &str = "yooz-api";

/// Package version inherited from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Open SQLite, fail incomplete operations, seed TOML applications, and
/// return every stored application configuration.
pub fn bootstrap_store(
    config: &yooz_core::AppConfig,
) -> Result<(Store, Vec<yooz_core::ApplicationConfig>), ApiError> {
    let store = Store::open_configured(&config.storage)?;
    store.fail_incomplete_operations()?;
    for application in &config.applications {
        application
            .validate()
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        store.seed_application(application)?;
    }
    let applications = store
        .all_applications()?
        .into_iter()
        .map(|item| item.config)
        .collect();
    Ok((store, applications))
}
