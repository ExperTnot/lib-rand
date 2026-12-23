//! Listening, and stopping in time.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use axum::serve::ListenerExt;
use socket2::{SockRef, TcpKeepalive};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task;
use tokio::time::timeout;

use crate::api;
use crate::app::App;

/// How long running requests and background work may go on after the signal to stop.
/// Docker kills after 10 seconds, and a player may keep its stream open for hours.
const GRACE: Duration = Duration::from_secs(2);
/// Clients that vanish without a word (phones do) are noticed after a few of these.
const KEEPALIVE: Duration = Duration::from_secs(60);

pub async fn listen_and_serve(host: &str, port: u16, app: Arc<App>) -> anyhow::Result<()> {
    let stop = stop_signal().context("could not listen for signals")?;
    let listener = TcpListener::bind((host, port))
        .await
        .with_context(|| format!("could not listen on {host}:{port}"))?;
    serve(listener, app, stop).await
}

/// Serves until `stop` is ready.
pub async fn serve(
    listener: TcpListener,
    app: Arc<App>,
    stop: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let starting = Arc::clone(&app);
    task::spawn_blocking(move || starting.start()).await??;
    let caretaker = tokio::spawn(Arc::clone(&app).look_after());

    let service = api::router(Arc::clone(&app)).into_make_service_with_connect_info::<SocketAddr>();
    let (stop_accepting, stopping) = oneshot::channel::<()>();
    let server = axum::serve(listener.tap_io(|stream| tune(stream)), service)
        .with_graceful_shutdown(async {
            let _ = stopping.await;
        });
    let mut server = tokio::spawn(server.into_future());
    let result = tokio::select! {
        ended = &mut server => ended?.context("the server failed"),
        () = stop => Ok(()),
    };

    tracing::info!("stopping");
    caretaker.abort();
    let _ = stop_accepting.send(());
    let deadline = Instant::now() + GRACE;
    let background = task::spawn_blocking(move || app.stop(deadline));
    // Both are given up after the grace period; the process ends then.
    let (drained, _) = tokio::join!(
        async { result.is_err() || timeout(GRACE, server).await.is_ok() },
        timeout(GRACE, background),
    );
    if !drained {
        tracing::info!("closing connections that are still open");
    }
    result
}

fn tune(stream: &TcpStream) {
    let keepalive = TcpKeepalive::new()
        .with_time(KEEPALIVE)
        .with_interval(KEEPALIVE);
    let tuned = stream
        .set_nodelay(true)
        .and_then(|()| SockRef::from(stream).set_tcp_keepalive(&keepalive));
    if let Err(error) = tuned {
        tracing::debug!(%error, "could not set socket options");
    }
}

#[cfg(unix)]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    })
}

#[cfg(windows)]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::windows;
    let mut interrupt = windows::ctrl_c()?;
    let mut ctrl_break = windows::ctrl_break()?;
    let mut close = windows::ctrl_close()?;
    let mut shutdown = windows::ctrl_shutdown()?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = ctrl_break.recv() => {}
            _ = close.recv() => {}
            _ = shutdown.recv() => {}
        }
    })
}
