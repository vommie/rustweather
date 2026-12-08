//! SIGTERM, SIGINT and SIGHUP (a logout, `kill`, a closed terminal) quit RustWeather like the tray's Quit: the windows'
//! state is saved and the KDE helper's scripts and rules leave KWin again. A second signal while that runs ends the
//! process at once.

use tokio::signal::unix::{SignalKind, signal};

/// Starts listening on `runtime`.
pub fn install(runtime: &tokio::runtime::Handle) {
    runtime.spawn(async {
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            tracing::warn!("[App] Signal handlers could not be installed");
            return;
        };
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
            _ = hup.recv() => {}
        }
        tracing::info!("[App] Quit requested by a signal");
        crate::app::with_app(|app| app.quit());
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
            _ = hup.recv() => {}
        }
        exit_now();
    });
}

#[allow(
    clippy::exit,
    reason = "a second signal means the user wants the process gone even if quitting hangs"
)]
fn exit_now() -> ! {
    std::process::exit(130)
}
