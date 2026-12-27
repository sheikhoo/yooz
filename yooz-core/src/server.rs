//! Tokio/Hyper HTTP/1.1 application listener with graceful shutdown.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tracing::{info, warn};

use crate::config::AppConfig;
use crate::error::{ConfigError, ServerError};
use crate::http::{handle_request, HttpState};
use crate::metrics::RequestMetrics;
use crate::routing::Router;
use crate::tls::{load_acceptor, tls_configured};

/// Bound application listener ready to accept connections.
pub struct BoundServer {
    config: AppConfig,
    listener: TcpListener,
    local_addr: SocketAddr,
    router: Arc<Router>,
    metrics: RequestMetrics,
    tls: Option<TlsAcceptor>,
}

impl BoundServer {
    /// Bind the configured application listener.
    pub async fn bind(config: AppConfig) -> Result<Self, ServerError> {
        config.validate().map_err(|error| ServerError::Bind {
            address: config.server.http_bind.clone(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, error.to_string()),
        })?;
        let address = config.bind_address().map_err(|error| ServerError::Bind {
            address: config.server.http_bind.clone(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, error.to_string()),
        })?;
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| ServerError::Bind {
                address: address.to_string(),
                source,
            })?;
        let local_addr = listener.local_addr().map_err(|source| ServerError::Bind {
            address: address.to_string(),
            source,
        })?;
        let router = Arc::new(
            Router::from_config(&config).map_err(|error| ServerError::Bind {
                address: address.to_string(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidInput, error.to_string()),
            })?,
        );
        let tls = match (
            config.server.tls_cert.as_deref(),
            config.server.tls_key.as_deref(),
        ) {
            (Some(cert), Some(key))
                if tls_configured(&config.server.tls_cert, &config.server.tls_key) =>
            {
                Some(load_acceptor(cert, key)?)
            }
            _ => None,
        };
        Ok(Self {
            config,
            listener,
            local_addr,
            router,
            metrics: RequestMetrics::new(),
            tls,
        })
    }

    /// Address actually bound by the listener.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Shared router used for matching and atomic reloads.
    pub fn router(&self) -> Arc<Router> {
        Arc::clone(&self.router)
    }

    /// Shared application request metrics.
    pub fn metrics(&self) -> RequestMetrics {
        self.metrics.clone()
    }

    /// Replace routes if the new configuration is valid.
    pub fn reload(&self, config: AppConfig) -> Result<(), ConfigError> {
        self.router.try_reload(&config)
    }

    /// Accept connections until `shutdown` becomes true, then drain.
    pub async fn run(self, mut shutdown: watch::Receiver<bool>) -> Result<(), ServerError> {
        let state = HttpState::with_metrics(
            self.config.limits.clone(),
            self.config.proxy.clone(),
            Arc::clone(&self.router),
            self.metrics.clone(),
        );
        let connection_slots =
            Arc::new(Semaphore::new(self.config.limits.max_connections as usize));
        let mut connections = JoinSet::new();
        let shutdown_timeout = self.config.server.shutdown_timeout();
        let sample_metrics = self.metrics.clone();
        let sample_interval = Duration::from_secs(self.config.metrics.sample_interval_seconds);
        let mut sample_shutdown = shutdown.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(sample_interval) => sample_metrics.retain_sample(),
                    changed = sample_shutdown.changed() => {
                        if changed.is_err() || *sample_shutdown.borrow() {
                            break;
                        }
                    }
                }
            }
        });
        let health_router = Arc::clone(&self.router);
        let health_shutdown = shutdown.clone();
        let health_task = tokio::spawn(async move {
            crate::health::run_health_checker(health_router, health_shutdown).await;
        });

        info!(
            server = %self.config.server.name,
            address = %self.local_addr,
            tls = self.tls.is_some(),
            "application listener started"
        );

        loop {
            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
                accepted = self.listener.accept() => {
                    let (stream, peer) = accepted?;
                    match connection_slots.clone().try_acquire_owned() {
                        Ok(permit) => {
                            let state = state.clone();
                            let limits = self.config.limits.clone();
                            let conn_shutdown = shutdown.clone();
                            let tls = self.tls.clone();
                            let metrics = self.metrics.clone();
                            connections.spawn(async move {
                                metrics.connection_opened();
                                if let Some(acceptor) = tls {
                                    match acceptor.accept(stream).await {
                                        Ok(tls_stream) => {
                                            serve_connection(tls_stream, peer, state, limits, conn_shutdown, permit).await;
                                        }
                                        Err(error) => {
                                            warn!(%peer, error = %error, "tls handshake failed");
                                        }
                                    }
                                } else {
                                    serve_connection(stream, peer, state, limits, conn_shutdown, permit).await;
                                }
                                metrics.connection_closed();
                            });
                        }
                        Err(_) => {
                            warn!(%peer, "dropping connection because max_connections was reached");
                            drop(stream);
                        }
                    }
                }
            }

            reap_finished(&mut connections);
        }

        info!("stopping application listener");
        drop(self.listener);
        drain_connections(connections, shutdown_timeout).await;
        if let Err(error) = health_task.await {
            warn!(error = %error, "health checker task failed during shutdown");
        }
        info!("application listener stopped");
        Ok(())
    }
}

/// Bind and run the application listener until shutdown.
pub async fn run_server(
    config: AppConfig,
    shutdown: watch::Receiver<bool>,
) -> Result<(), ServerError> {
    BoundServer::bind(config).await?.run(shutdown).await
}

async fn serve_connection<S>(
    stream: S,
    peer: SocketAddr,
    state: HttpState,
    limits: crate::config::LimitsConfig,
    mut shutdown: watch::Receiver<bool>,
    _permit: OwnedSemaphorePermit,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let io = TokioIo::new(stream);
    let service = service_fn(move |request| {
        let state = state.clone();
        async move { handle_request(state, peer, request).await }
    });

    let mut builder = http1::Builder::new();
    builder
        .keep_alive(true)
        .timer(TokioTimer::new())
        .header_read_timeout(limits.idle_timeout())
        .max_headers(limits.max_header_count as usize)
        .max_header_size(limits.max_header_bytes as usize)
        .max_buf_size((limits.max_header_bytes as usize).max(8192));

    let connection = builder.serve_connection(io, service);
    tokio::pin!(connection);

    tokio::select! {
        result = connection.as_mut() => {
            if let Err(error) = result {
                warn!(%peer, error = %error, "connection closed with error");
            }
        }
        changed = shutdown.changed() => {
            if changed.is_ok() && *shutdown.borrow() {
                connection.as_mut().graceful_shutdown();
                if let Err(error) = connection.await {
                    warn!(%peer, error = %error, "connection closed during shutdown");
                }
            }
        }
    }
}

fn reap_finished(connections: &mut JoinSet<()>) {
    while connections.try_join_next().is_some() {}
}

async fn drain_connections(mut connections: JoinSet<()>, timeout: Duration) {
    let drain = async { while connections.join_next().await.is_some() {} };
    if tokio::time::timeout(timeout, drain).await.is_err() {
        warn!(
            timeout_seconds = timeout.as_secs(),
            "shutdown timeout reached; aborting remaining connections"
        );
        connections.abort_all();
        while connections.join_next().await.is_some() {}
    }
}
