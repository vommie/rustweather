//! The XDG activation token that the panel hands over with a click on the tray icon (Wayland). The window opened for that
//! click passes it on when it is created, so the compositor brings it to the front and gives it the focus; without it,
//! KWin's focus stealing prevention may leave the window behind the others.

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use slint::winit_030::winit::platform::startup_notify::WindowAttributesExtStartupNotify as _;
use slint::winit_030::winit::window::{ActivationToken, WindowAttributes};

static TOKEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// A token is meant for the window the click opens, not for one opened much later.
const FRESH: Duration = Duration::from_secs(5);

/// Keeps the token of the tray event being handled, if the panel sent one (KDE sends it right before the click).
pub fn remember() {
    if let Some(token) = ksni::current_xdg_activation_token() {
        *TOKEN.lock() = Some((token, Instant::now()));
    }
}

/// Adds a fresh token to a window being created; each token is used once.
pub fn attach(attributes: WindowAttributes) -> WindowAttributes {
    match TOKEN.lock().take() {
        Some((token, at)) if at.elapsed() < FRESH => attributes.with_activation_token(ActivationToken::from_raw(token)),
        _ => attributes,
    }
}
