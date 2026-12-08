//! Windows come back the way they were: size, position and whether they were maximized. Wayland lets no program place a window;
//! under KWin the main window's place comes from KWin (`kwin_place`) and the small radar's from the KDE helper.

use std::rc::Rc;
use std::time::Duration;

use rustweather_core::ui_state::WindowState;
use slint::winit_030::WinitWindowAccessor as _;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, winit};
use slint::{ComponentHandle, PhysicalPosition, PhysicalSize};

use crate::app::App;

/// Long enough for a window manager to finish maximizing, so a half-done state is never kept.
const SETTLE: Duration = Duration::from_millis(400);
/// The window manager places a new window itself, so the position is set once more when the window is mapped.
const MAPPED: Duration = Duration::from_millis(60);
/// How often and how long a restored maximized state is asked for again after the window is shown (KWin may map the
/// window at its restored size first and drop a single request).
const MAXIMIZE_RETRY: Duration = Duration::from_millis(40);
const MAXIMIZE_TRIES: u32 = 35;

/// Whether the windows open on native Wayland.
pub fn native_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
}

/// Asks for the maximized state until the window reports it (winit's answer: Slint's own flag is only the state it was
/// asked for).
fn keep_maximized<T: ComponentHandle + 'static>(weak: slint::Weak<T>, attempt: u32) {
    let Some(component) = weak.upgrade() else { return };
    let maximized = component
        .window()
        .with_winit_window(winit::window::Window::is_maximized)
        .unwrap_or(false);
    if maximized || attempt > MAXIMIZE_TRIES {
        return;
    }
    component.window().set_maximized(true);
    slint::Timer::single_shot(MAXIMIZE_RETRY, move || keep_maximized(weak, attempt + 1));
}

/// True when the place lies on a screen that still exists.
fn on_a_screen(window: &slint::Window, state: &WindowState) -> bool {
    let inside = |m: winit::monitor::MonitorHandle| {
        let (p, s) = (m.position(), m.size());
        let (right, bottom) = (
            p.x + i32::try_from(s.width).unwrap_or(0),
            p.y + i32::try_from(s.height).unwrap_or(0),
        );
        state.x + 40 > p.x && state.y + 10 > p.y && state.x < right - 40 && state.y < bottom - 40
    };
    window
        .with_winit_window(|w| w.available_monitors().any(inside))
        .unwrap_or(true)
}

/// Shows a window at its remembered place. An open window only comes to the front.
pub fn show_restored<T: ComponentHandle + 'static>(
    component: &T,
    saved: Option<WindowState>,
) -> Result<(), slint::PlatformError> {
    let window = component.window();
    let hidden = !window.is_visible();
    let saved = saved.filter(|_| hidden);
    if let Some(state) = saved.filter(|s| s.width > 0 && s.height > 0) {
        window.set_size(PhysicalSize::new(state.width, state.height));
    }
    // Slint's `hide()` destroys the window on native Wayland and `show()` builds it anew without the maximized state;
    // Slint passes on only a change, so `false` first. On Wayland the state goes along with the new window.
    if let Some(state) = saved {
        window.set_maximized(false);
        if state.maximized && native_wayland() {
            window.set_maximized(true);
        }
    }
    component.show()?;
    window.with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
    if let Some(state) = saved {
        let weak = component.as_weak();
        let place = on_a_screen(window, &state) && state.width > 0;
        slint::Timer::single_shot(MAPPED, move || {
            if let Some(component) = weak.upgrade() {
                if place {
                    component.window().set_position(PhysicalPosition::new(state.x, state.y));
                }
                if state.maximized {
                    keep_maximized(component.as_weak(), 1);
                }
            }
        });
    }
    Ok(())
}

/// The state of a visible window; a fullscreen window keeps the state it came from.
fn capture(window: &slint::Window, old: Option<WindowState>) -> Option<WindowState> {
    if !window.is_visible() || window.is_fullscreen() {
        return old;
    }
    if window.is_maximized() {
        return Some(WindowState {
            maximized: true,
            ..old.unwrap_or_default()
        });
    }
    let (position, size) = (window.position(), window.size());
    Some(WindowState {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: false,
    })
}

/// Captures both windows' state and saves it when it changed (on a move or resize, when the main window goes to the
/// tray, at quit).
pub fn remember(app: &App) {
    let changed = {
        let mut ui = app.ui.borrow_mut();
        let before = (ui.main_window, ui.mini_window);
        ui.main_window = capture(app.main.window(), ui.main_window);
        // Native Wayland: the main window's normal place as KWin reported it last (also while maximized, also on another
        // monitor); without a report the one it had (winit reads 0,0 there).
        if native_wayland()
            && let Some(state) = ui.main_window.as_mut()
            && let Some((x, y)) = crate::kwin_place::reported().or_else(|| before.0.map(|o| (o.x, o.y)))
        {
            state.x = x;
            state.y = y;
        }
        ui.mini_window = capture(app.mini.window(), ui.mini_window);
        // Wayland tells a window nothing about its place; the KDE helper does.
        if let (Some(state), Some((x, y))) = (
            ui.mini_window.as_mut(),
            app.kde.borrow().as_ref().and_then(|h| h.state.lock().mini_place),
        ) {
            state.x = x;
            state.y = y;
        }
        before != (ui.main_window, ui.mini_window)
    };
    if changed {
        app.save_ui();
    }
}

fn watch(window: &slint::Window, app: &Rc<App>) {
    let weak = Rc::downgrade(app);
    window.on_winit_window_event(move |_, event| {
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_))
            && let Some(app) = weak.upgrade()
        {
            let later = Rc::downgrade(&app);
            app.window_timer.start(slint::TimerMode::SingleShot, SETTLE, move || {
                if let Some(app) = later.upgrade() {
                    remember(&app);
                }
            });
        }
        EventResult::Propagate
    });
}

/// Native Wayland under KWin: KWin reports the main window's every place and opens it there next time (a rule).
pub fn start_kwin(app: &App) {
    let place = app.ui.borrow().main_window.map(|w| (w.x, w.y));
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
        .join("rustweather");
    crate::kwin_place::start(native_wayland(), runtime, place, || {});
}

/// At quit: the main window's state, then KWin's rule for its last place (and the place script goes).
pub fn at_quit(app: &App) {
    remember(app);
    crate::kwin_place::finish(app.ui.borrow().main_window.map(|w| (w.x, w.y)));
}

pub fn wire(app: &Rc<App>) {
    watch(app.main.window(), app);
    watch(app.mini.window(), app);
}
