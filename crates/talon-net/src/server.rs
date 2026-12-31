use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tracing::{debug, error, warn};

use crate::config::ServerConfig;
use crate::session::{handle_connection, log_connection_error, next_connection_id};

/// Accepts TCP connections until the listener fails.
///
/// Each connection is handled in its own task, guarded by a connection-limit
/// semaphore. Protocol errors are logged per connection and do not affect the
/// listener.
pub async fn serve(listener: TcpListener, config: Arc<ServerConfig>) -> std::io::Result<()> {
    let semaphore = Arc::new(Semaphore::new(config.max_connections.max(1)));

    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let Ok(permit) = semaphore.clone().try_acquire_owned() else {
                    warn!(%peer, "Connection limit reached; dropping client");
                    drop(stream);
                    continue;
                };
                let config = Arc::clone(&config);
                let connection_id = next_connection_id();
                debug!(connection_id, %peer, "Accepted TCP connection");
                tokio::spawn(async move {
                    let _permit = permit;
                    if let Err(err) = handle_connection(stream, config, connection_id).await {
                        log_connection_error(connection_id, &err);
                    }
                });
            }
            Err(err) => {
                error!(error = %err, "TCP accept failed");
                if is_fatal_accept_error(&err) {
                    return Err(err);
                }
            }
        }
    }
}

fn is_fatal_accept_error(error: &std::io::Error) -> bool {
    !matches!(
        error.kind(),
        std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::Interrupted
            | std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::TimedOut
    )
}
