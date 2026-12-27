//! Public Management API DTOs.

use std::fmt;

use serde::{Deserialize, Serialize};
use yooz_core::{ApplicationConfig, HealthCheckConfig, RestartPolicyConfig};

fn default_context_path() -> String {
    "/".to_owned()
}

/// Paginated collection response.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    /// Page items.
    pub items: Vec<T>,
    /// 1-based page number.
    pub page: u32,
    /// Page size.
    pub size: u32,
    /// Total matching items.
    pub total_items: u64,
    /// Total pages.
    pub total_pages: u64,
}

/// Pagination query parameters.
#[derive(Debug, Deserialize)]
pub struct PageQuery {
    /// 1-based page number.
    pub page: Option<u32>,
    /// Page size.
    pub size: Option<u32>,
}

impl PageQuery {
    /// Normalize page and size with a maximum of 100.
    pub fn normalized(&self) -> Result<(u32, u32), crate::error::ApiError> {
        let page = self.page.unwrap_or(1);
        let size = self.size.unwrap_or(20);
        if page == 0 {
            return Err(crate::error::ApiError::Validation {
                message: "page must be at least 1".to_owned(),
                details: vec![crate::error::ErrorDetail {
                    field: "page".to_owned(),
                    reason: "must be at least 1".to_owned(),
                }],
            });
        }
        if size == 0 || size > 100 {
            return Err(crate::error::ApiError::Validation {
                message: "size must be between 1 and 100".to_owned(),
                details: vec![crate::error::ErrorDetail {
                    field: "size".to_owned(),
                    reason: "must be between 1 and 100".to_owned(),
                }],
            });
        }
        Ok((page, size))
    }
}

/// Public application resource.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationResource {
    /// Stable identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Artifact type.
    pub artifact_type: String,
    /// Optional version.
    pub version: Option<String>,
    /// Lifecycle status.
    pub status: String,
    /// Detected or configured Java home, if any.
    pub java_home: Option<String>,
    /// Backend address used by the proxy.
    pub backend_address: Option<String>,
    /// WAR context path. JAR applications keep the default `/`.
    pub context_path: String,
    /// Active deployment identifier.
    pub deployment_id: Option<String>,
    /// JAR or WAR path.
    pub jar: String,
    /// Redacted JVM arguments.
    pub jvm_args: Vec<String>,
    /// Application arguments.
    pub args: Vec<String>,
    /// Environment keys only.
    pub env_keys: Vec<String>,
    /// Creation timestamp.
    pub created_at: String,
    /// Update timestamp.
    pub updated_at: String,
    /// Optimistic revision.
    pub revision: i64,
}

/// Request body for creating an application.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateApplicationRequest {
    /// Optional stable identifier.
    pub id: Option<String>,
    /// Display name.
    pub name: String,
    /// `EXECUTABLE_JAR` or `WAR`.
    pub artifact_type: String,
    /// Optional version.
    pub version: Option<String>,
    /// Path to an existing executable JAR or WAR.
    pub jar: String,
    /// WAR context path.
    #[serde(default = "default_context_path")]
    pub context_path: String,
    /// Optional Java home.
    pub java_home: Option<String>,
    /// JVM arguments.
    #[serde(default)]
    pub jvm_args: Vec<String>,
    /// Application arguments.
    #[serde(default)]
    pub args: Vec<String>,
    /// Working directory.
    pub working_directory: Option<String>,
    /// Environment variables. Values are stored but never returned.
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// Backend address.
    pub backend_address: Option<String>,
    /// Health-check policy.
    pub health: Option<HealthCheckConfig>,
    /// Restart policy.
    pub restart: Option<RestartPolicyConfig>,
    /// Start automatically on server boot.
    #[serde(default)]
    pub auto_start: bool,
}

impl fmt::Debug for CreateApplicationRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CreateApplicationRequest")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("artifact_type", &self.artifact_type)
            .field("version", &self.version)
            .field("jar", &self.jar)
            .field("context_path", &self.context_path)
            .field("java_home", &self.java_home)
            .field("jvm_args", &self.jvm_args)
            .field("args", &self.args)
            .field("working_directory", &self.working_directory)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .field("backend_address", &self.backend_address)
            .field("health", &self.health)
            .field("restart", &self.restart)
            .field("auto_start", &self.auto_start)
            .finish()
    }
}

impl CreateApplicationRequest {
    /// Convert the request into a validated application configuration.
    pub fn into_config(
        self,
    ) -> Result<(ApplicationConfig, Option<String>, Option<String>), crate::error::ApiError> {
        if self.artifact_type != "EXECUTABLE_JAR" && self.artifact_type != "WAR" {
            return Err(crate::error::ApiError::Validation {
                message: "artifactType must be EXECUTABLE_JAR or WAR".to_owned(),
                details: vec![crate::error::ErrorDetail {
                    field: "artifactType".to_owned(),
                    reason: "must be EXECUTABLE_JAR or WAR".to_owned(),
                }],
            });
        }
        let id = self
            .id
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("app-{}", uuid::Uuid::new_v4()));
        let config = ApplicationConfig {
            id,
            name: Some(self.name),
            artifact_type: self.artifact_type,
            jar: self.jar,
            context_path: self.context_path,
            backend_address: self.backend_address.clone(),
            java_home: self.java_home,
            jvm_args: self.jvm_args,
            args: self.args,
            working_directory: self.working_directory,
            env: self.env,
            auto_start: self.auto_start,
            startup_timeout_seconds: 60,
            shutdown_timeout_seconds: 30,
            health: self.health.unwrap_or_default(),
            restart: self.restart.unwrap_or_default(),
        };
        config
            .validate()
            .map_err(|error| crate::error::ApiError::Validation {
                message: error.to_string(),
                details: Vec::new(),
            })?;
        Ok((config, self.version, self.backend_address))
    }
}

/// Persisted application row plus live status.
#[derive(Debug, Clone)]
pub struct StoredApplication {
    /// Application configuration.
    pub config: ApplicationConfig,
    /// Display name.
    pub name: String,
    /// Artifact type.
    pub artifact_type: String,
    /// Optional version.
    pub version: Option<String>,
    /// Last persisted status.
    pub status: String,
    /// Backend address.
    pub backend_address: Option<String>,
    /// Deployment identifier.
    pub deployment_id: Option<String>,
    /// Creation timestamp.
    pub created_at: String,
    /// Update timestamp.
    pub updated_at: String,
    /// Revision.
    pub revision: i64,
}

/// Public deployment resource.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentResource {
    /// Deployment identifier.
    pub id: String,
    /// Application identifier.
    pub application_id: String,
    /// Artifact file name.
    pub artifact_name: String,
    /// Artifact type.
    pub artifact_type: String,
    /// Optional checksum.
    pub artifact_checksum: Option<String>,
    /// Optional version.
    pub version: Option<String>,
    /// Storage path.
    pub storage_path: String,
    /// Deployment status.
    pub status: String,
    /// Creation timestamp.
    pub created_at: String,
    /// Activation timestamp.
    pub activated_at: Option<String>,
    /// Artifact size in bytes, if recorded.
    pub size_bytes: Option<i64>,
    /// Previously active deployment, if this one replaced it.
    pub previous_deployment_id: Option<String>,
}

/// Public operation resource.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationResource {
    /// Operation identifier.
    pub operation_id: String,
    /// Operation type.
    pub r#type: String,
    /// Target type.
    pub target_type: String,
    /// Target identifier.
    pub target_id: String,
    /// Operation status.
    pub status: String,
    /// Optional progress percentage.
    pub progress: Option<i64>,
    /// Creation timestamp.
    pub created_at: String,
    /// Start timestamp.
    pub started_at: Option<String>,
    /// Completion timestamp.
    pub completed_at: Option<String>,
    /// Safe result summary.
    pub result_summary: Option<String>,
    /// Safe error code.
    pub safe_error_code: Option<String>,
    /// Safe error message.
    pub safe_error_message: Option<String>,
    /// Resource path for polling.
    pub resource: String,
}

/// Accepted async operation response.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedOperation {
    /// Operation identifier.
    pub operation_id: String,
    /// Initial status.
    pub status: String,
    /// Resource path.
    pub resource: String,
}

/// Public event resource.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventResource {
    /// Event identifier.
    pub event_id: String,
    /// Event type.
    pub r#type: String,
    /// Timestamp.
    pub timestamp: String,
    /// Server identifier.
    pub server_id: String,
    /// Optional application identifier.
    pub application_id: Option<String>,
    /// Event payload.
    pub data: serde_json::Value,
}
