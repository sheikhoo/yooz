//! YOOZ command-line interface.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tokio::sync::watch;
use tracing::error;
use tracing_subscriber::EnvFilter;

mod management;
use yooz_api::{
    backup_installation, bootstrap_store, hash_password, restore_installation, BoundManagement,
    Store,
};
use yooz_core::{AppConfig, BoundServer};
use yooz_manager::{detect_java, Supervisor};

#[derive(Debug, Parser)]
#[command(name = "yooz", version, about = "YOOZ application server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start application and management listeners and auto-start configured JARs.
    Run {
        /// Path to the TOML configuration file.
        #[arg(long, default_value = "yooz.toml")]
        config: PathBuf,
    },
    /// Detect the Java runtime YOOZ would use to launch JARs.
    Java {
        #[command(subcommand)]
        command: JavaCommands,
    },
    /// Manage local management users.
    User {
        #[command(subcommand)]
        command: UserCommands,
    },
    /// Copy metadata and artifacts to a new backup directory.
    Backup {
        /// Path to the TOML configuration file.
        #[arg(long, default_value = "yooz.toml")]
        config: PathBuf,
        /// Empty directory that will receive the backup.
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore metadata and artifacts from a backup directory.
    Restore {
        /// Path to the TOML configuration file.
        #[arg(long, default_value = "yooz.toml")]
        config: PathBuf,
        /// Backup directory created by `yooz backup`.
        #[arg(long)]
        input: PathBuf,
    },
    /// Authenticate against the Management API and print a session token.
    Login {
        /// Management username.
        #[arg(long)]
        username: String,
    },
    /// List or control applications through the Management API.
    Apps {
        #[command(subcommand)]
        command: AppCommands,
    },
    /// Upload a JAR or WAR and optionally activate it.
    Deploy {
        /// Target application identifier.
        #[arg(long)]
        app: String,
        /// Local JAR or WAR path.
        #[arg(long)]
        file: PathBuf,
        /// Optional deployment version.
        #[arg(long)]
        version: Option<String>,
        /// Activate the uploaded deployment after validation.
        #[arg(long)]
        activate: bool,
    },
}

#[derive(Debug, Subcommand)]
enum UserCommands {
    /// Create a local user. The password is read from `YOOZ_PASSWORD`.
    Create {
        /// Path to the TOML configuration file.
        #[arg(long, default_value = "yooz.toml")]
        config: PathBuf,
        /// Username.
        #[arg(long)]
        username: String,
        /// Role name.
        #[arg(long, default_value = "SUPER_ADMIN")]
        role: String,
    },
}

#[derive(Debug, Subcommand)]
enum AppCommands {
    /// Print registered applications.
    List,
    /// Start an application.
    Start {
        /// Application identifier.
        id: String,
    },
    /// Stop an application.
    Stop {
        /// Application identifier.
        id: String,
    },
    /// Restart an application.
    Restart {
        /// Application identifier.
        id: String,
    },
}

#[derive(Debug, Subcommand)]
enum JavaCommands {
    /// Print the detected Java executable and major version.
    Detect {
        /// Optional configuration file used for `java.home` and `java.min_version`.
        #[arg(long, default_value = "yooz.toml")]
        config: PathBuf,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    match Cli::parse().command {
        Some(Commands::Run { config }) => run(config).await,
        Some(Commands::Java {
            command: JavaCommands::Detect { config },
        }) => detect(config).await,
        Some(Commands::User {
            command:
                UserCommands::Create {
                    config,
                    username,
                    role,
                },
        }) => create_user(config, username, role).await,
        Some(Commands::Backup { config, output }) => backup(config, output),
        Some(Commands::Restore { config, input }) => restore(config, input),
        Some(Commands::Login { username }) => login(&username),
        Some(Commands::Apps { command }) => apps(command),
        Some(Commands::Deploy {
            app,
            file,
            version,
            activate,
        }) => deploy(&app, &file, version.as_deref(), activate),
        None => {
            eprintln!("missing command. Use --help for usage information.");
            ExitCode::from(2)
        }
    }
}

async fn run(config_path: PathBuf) -> ExitCode {
    init_tracing();

    let config = match AppConfig::load(&config_path) {
        Ok(config) => config,
        Err(error) => {
            error!(error = %error, "failed to load configuration");
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };

    let (store, applications) = match bootstrap_store(&config) {
        Ok(value) => value,
        Err(error) => {
            error!(error = %error, "failed to open management metadata store");
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };

    let supervisor = match Supervisor::new(&config.java, applications).await {
        Ok(supervisor) => supervisor,
        Err(error) => {
            error!(error = %error, "failed to initialize process manager");
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    supervisor
        .set_runtime_root(PathBuf::from(&config.storage.data_dir).join("runtime"))
        .await;
    supervisor
        .set_extract_limits(config.storage.extract_limits())
        .await;
    supervisor.set_isolation(config.isolation.clone()).await;
    supervisor
        .set_probe_access(yooz_manager::ProbeAccess {
            allow_private: config.health.allow_private_application_probes,
            allowed_cidrs: config.proxy.allowed_backend_cidrs.clone(),
        })
        .await;
    if let Err(error) = supervisor.start_auto().await {
        error!(error = %error, "failed to start configured applications");
        eprintln!("{error}");
        let _ = supervisor.shutdown().await;
        return ExitCode::from(1);
    }
    supervisor
        .wait_until_settled(std::time::Duration::from_secs(60))
        .await;

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let signal_tx = shutdown_tx.clone();
    tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        let _ = signal_tx.send(true);
    });

    let bound = match BoundServer::bind(config.clone()).await {
        Ok(bound) => bound,
        Err(error) => {
            error!(error = %error, "failed to bind application listener");
            eprintln!("{error}");
            let _ = supervisor.shutdown().await;
            return ExitCode::from(1);
        }
    };
    for (id, runtime) in supervisor.war_runtimes().await {
        if let Err(error) = bound.router().upsert_war_runtime(
            &id,
            runtime.address,
            &runtime.context_path,
            runtime.token,
        ) {
            error!(error = %error, application = %id, "failed to publish WAR route");
            eprintln!("{error}");
            let _ = supervisor.shutdown().await;
            return ExitCode::from(1);
        }
    }
    for application in store.all_applications().unwrap_or_default() {
        if application.config.artifact_type != "EXECUTABLE_JAR" {
            continue;
        }
        let Some(address) = application
            .backend_address
            .as_deref()
            .or(application.config.backend_address.as_deref())
            .and_then(|value| value.parse().ok())
        else {
            continue;
        };
        let running = supervisor
            .status(&application.config.id)
            .await
            .ok()
            .is_some_and(|status| status.state == yooz_manager::ApplicationState::Running);
        let ready = running
            && tokio::time::timeout(
                std::time::Duration::from_secs(1),
                tokio::net::TcpStream::connect(address),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .is_some();
        if ready {
            if let Err(error) = bound.router().upsert_jar_runtime(
                &application.config.id,
                address,
                &application.config.context_path,
                &application.config.health,
            ) {
                error!(error = %error, application = %application.config.id, "failed to publish JAR route");
                eprintln!("{error}");
                let _ = supervisor.shutdown().await;
                return ExitCode::from(1);
            }
        }
    }
    let management = match BoundManagement::bind_with_router(
        config,
        supervisor.clone(),
        store,
        bound.metrics(),
        bound.router(),
        bound.local_addr(),
    )
    .await
    {
        Ok(management) => management,
        Err(error) => {
            error!(error = %error, "failed to bind management listener");
            eprintln!("{error}");
            let _ = supervisor.shutdown().await;
            return ExitCode::from(1);
        }
    };
    let management = tokio::spawn(management.run(shutdown_rx.clone()));
    let server_result = bound.run(shutdown_rx).await;
    let _ = shutdown_tx.send(true);
    match management.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            error!(error = %error, "management api exited with error");
            eprintln!("{error}");
        }
        Err(error) => {
            error!(error = %error, "management api task failed");
        }
    }
    if let Err(error) = supervisor.shutdown().await {
        error!(error = %error, "failed to stop applications during shutdown");
    }

    match server_result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(error = %error, "server exited with error");
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

async fn create_user(config_path: PathBuf, username: String, role: String) -> ExitCode {
    let config = match AppConfig::load(&config_path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    let password = match std::env::var("YOOZ_PASSWORD") {
        Ok(password) => password,
        Err(_) => {
            eprintln!("YOOZ_PASSWORD must be set to create a user");
            return ExitCode::from(2);
        }
    };
    let store = match Store::open_configured(&config.storage) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    let hash = match hash_password(&password) {
        Ok(hash) => hash,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    match store.create_user(&username, &hash, &role) {
        Ok(id) => {
            println!("created user {username} ({id}) with role {role}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

async fn detect(config_path: PathBuf) -> ExitCode {
    let (home, min_version) = if config_path.exists() {
        match AppConfig::load(&config_path) {
            Ok(config) => (config.java.home, config.java.min_version),
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::from(2);
            }
        }
    } else {
        (None, 21)
    };

    match detect_java(home.as_deref(), min_version).await {
        Ok(runtime) => {
            println!("executable={}", runtime.executable.display());
            if let Some(java_home) = runtime.home {
                println!("home={}", java_home.display());
            }
            println!("major_version={}", runtime.major_version);
            println!("version={}", runtime.version_text);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn backup(config_path: PathBuf, output: PathBuf) -> ExitCode {
    let config = match AppConfig::load(&config_path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    match backup_installation(&config, &output) {
        Ok(manifest) => {
            println!(
                "backup written to {} (serverId={}, sha256={})",
                output.display(),
                manifest.server_id,
                manifest.database_sha256
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn restore(config_path: PathBuf, input: PathBuf) -> ExitCode {
    let config = match AppConfig::load(&config_path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    match restore_installation(&config, &input) {
        Ok(manifest) => {
            println!(
                "restored backup from {} (serverId={})",
                input.display(),
                manifest.server_id
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn login(username: &str) -> ExitCode {
    match management::login(username) {
        Ok(token) => {
            println!("{token}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn apps(command: AppCommands) -> ExitCode {
    let wait = !matches!(command, AppCommands::List);
    let result = match command {
        AppCommands::List => {
            management::api_json("GET", "/api/v1/applications?page=1&size=100", None)
        }
        AppCommands::Start { id } => {
            management::api_json("POST", &format!("/api/v1/applications/{id}/start"), None)
        }
        AppCommands::Stop { id } => {
            management::api_json("POST", &format!("/api/v1/applications/{id}/stop"), None)
        }
        AppCommands::Restart { id } => {
            management::api_json("POST", &format!("/api/v1/applications/{id}/restart"), None)
        }
    };
    print_cli_result(result.and_then(|body| {
        if wait {
            management::wait_for_operation(&body)
        } else {
            Ok(body)
        }
    }))
}

fn deploy(app: &str, file: &Path, version: Option<&str>, activate: bool) -> ExitCode {
    let uploaded = match management::upload_deployment(app, file, version) {
        Ok(body) => body,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    println!("{uploaded}");
    if !activate {
        return ExitCode::SUCCESS;
    }
    let deployment_id = match serde_json::from_str::<serde_json::Value>(&uploaded) {
        Ok(value) => value
            .get("id")
            .and_then(|id| id.as_str())
            .map(ToOwned::to_owned),
        Err(error) => {
            eprintln!("uploaded deployment response was invalid: {error}");
            return ExitCode::from(1);
        }
    };
    let Some(deployment_id) = deployment_id else {
        eprintln!("uploaded deployment response did not include an id");
        return ExitCode::from(1);
    };
    print_cli_result(
        management::api_json(
            "POST",
            &format!("/api/v1/deployments/{deployment_id}/activate"),
            None,
        )
        .and_then(|body| management::wait_for_operation(&body)),
    )
}

fn print_cli_result(result: Result<String, String>) -> ExitCode {
    match result {
        Ok(body) => {
            println!("{body}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};

        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    result = tokio::signal::ctrl_c() => {
                        if let Err(error) = result {
                            error!(error = %error, "failed to listen for Ctrl+C");
                        }
                    }
                    _ = terminate.recv() => {}
                }
            }
            Err(error) => {
                error!(error = %error, "failed to listen for SIGTERM");
                if let Err(ctrl_c_error) = tokio::signal::ctrl_c().await {
                    error!(error = %ctrl_c_error, "failed to listen for Ctrl+C");
                }
            }
        }
    }

    #[cfg(windows)]
    {
        match (
            tokio::signal::windows::ctrl_c(),
            tokio::signal::windows::ctrl_break(),
            tokio::signal::windows::ctrl_close(),
        ) {
            (Ok(mut ctrl_c), Ok(mut ctrl_break), Ok(mut ctrl_close)) => {
                tokio::select! {
                    _ = ctrl_c.recv() => {}
                    _ = ctrl_break.recv() => {}
                    _ = ctrl_close.recv() => {}
                }
            }
            (ctrl_c, ctrl_break, ctrl_close) => {
                if let Err(error) = ctrl_c {
                    error!(error = %error, "failed to listen for Ctrl+C");
                }
                if let Err(error) = ctrl_break {
                    error!(error = %error, "failed to listen for Ctrl+Break");
                }
                if let Err(error) = ctrl_close {
                    error!(error = %error, "failed to listen for console close");
                }
                if let Err(error) = tokio::signal::ctrl_c().await {
                    error!(error = %error, "failed to listen for Ctrl+C");
                }
            }
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        if let Err(error) = tokio::signal::ctrl_c().await {
            error!(error = %error, "failed to listen for Ctrl+C");
        }
    }
}
