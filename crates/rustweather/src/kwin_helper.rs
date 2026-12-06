//! The KDE helper (user decision 2026-12-06, questionnaire `rustweather/2026-12-06-rustweather-wayland`). Wayland lets no
//! program see the pointer on the panel, place a window, keep it out of the taskbar or above the others, or learn that
//! another program is fullscreen. Under Plasma, KWin can, and its scripting interface is official: the app loads
//! `kwin_helper.js` over D-Bus at start and removes it when it quits. The script talks back over a small D-Bus
//! interface: whether the pointer is on the tray icon or the card, whether the active window is fullscreen, where the card
//! and the small radar should go, and where the small radar was moved to. On X11 and on other desktops it stays off.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use zbus::blocking::Connection;

const KWIN: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
const SCRIPT: &str = include_str!("kwin_helper.js");
/// Half the size of a tray icon, plus a little; the same as on X11.
const ICON_REACH: i32 = 14;

/// True while the script runs: hovering and fullscreen come from it.
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// What the script last said, and what the app wants it to know.
#[derive(Debug, Default)]
pub struct State {
    pub inside: bool,
    pub fullscreen: bool,
    pub card_place: Option<(i32, i32)>,
    pub mini_place: Option<(i32, i32)>,
    /// The small radar was moved: its place should be kept.
    pub mini_moved: bool,
    /// The main window is minimized (Wayland tells the app nothing about it).
    pub main_minimized: bool,
}

struct Interface {
    state: Arc<Mutex<State>>,
}

#[zbus::interface(name = "io.github.vommie.rustweather.Helper")]
impl Interface {
    fn hello(&self) {
        tracing::info!("[KDE helper] Running in KWin");
    }

    fn hover(&self, inside: bool) {
        self.state.lock().inside = inside;
    }

    fn minimized(&self, on: bool) {
        self.state.lock().main_minimized = on;
    }

    fn fullscreen(&self, on: bool) {
        tracing::debug!(on, "[KDE helper] Fullscreen");
        self.state.lock().fullscreen = on;
    }

    /// Where a window should go; `false` leaves it to KWin. Three reply values, so the script's callback gets them one by one.
    #[zbus(out_args("x", "y", "known"))]
    fn place(&self, which: &str) -> (i32, i32, bool) {
        let state = self.state.lock();
        let place = match which {
            "card" => state.card_place,
            "mini" => state.mini_place,
            _ => None,
        };
        place.map_or((0, 0, false), |(x, y)| (x, y, true))
    }

    fn moved(&self, which: &str, x: i32, y: i32) {
        if which == "mini" {
            let mut state = self.state.lock();
            state.mini_place = Some((x, y));
            state.mini_moved = true;
        }
    }
}

pub struct Helper {
    connection: Connection,
    plugin: String,
    file: PathBuf,
    pub state: Arc<Mutex<State>>,
}

/// Only Wayland needs it, and only KWin has it. Asked once: the desktop does not change while the app runs.
pub fn possible() -> bool {
    static POSSIBLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *POSSIBLE.get_or_init(ask_possible)
}

fn ask_possible() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        && Connection::session().is_ok_and(|c| {
            let owner = || -> zbus::Result<bool> {
                let name = zbus::names::BusName::try_from(KWIN)?;
                Ok(zbus::blocking::fdo::DBusProxy::new(&c)?.name_has_owner(name)?)
            };
            owner().unwrap_or(false)
        })
}

/// The script with this instance's D-Bus name, process id and tray icon place filled in.
fn script(service: &str, pid: u32, icon: Option<(i32, i32)>) -> String {
    SCRIPT
        .replace("%SERVICE%", service)
        .replace("%PID%", &pid.to_string())
        .replace(
            "%ICON%",
            &icon.map_or("null".to_owned(), |(x, y)| format!("{{ x: {x}, y: {y} }}")),
        )
        .replace("%REACH%", &ICON_REACH.to_string())
        .replace("%MINI%", "true")
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("rustweather")
}

impl Helper {
    /// Offers the interface and loads the script. `icon` is the tray icon's place, known after the first click.
    pub fn start(icon: Option<(i32, i32)>, mini_place: Option<(i32, i32)>) -> zbus::Result<Self> {
        let pid = std::process::id();
        let state = Arc::new(Mutex::new(State {
            mini_place,
            ..State::default()
        }));
        let service = format!("io.github.vommie.rustweather.helper_p{pid}");
        let connection = zbus::blocking::connection::Builder::session()?
            .name(service.as_str())?
            .serve_at(
                "/Helper",
                Interface {
                    state: Arc::clone(&state),
                },
            )?
            .build()?;
        let helper = Self {
            connection,
            plugin: format!("rustweather_helper_{pid}"),
            file: runtime_dir().join(format!("kwin-helper-{pid}.js")),
            state,
        };
        helper.load(&service, icon)?;
        helper.rules(true);
        ACTIVE.store(true, Ordering::Relaxed);
        Ok(helper)
    }

    fn load(&self, service: &str, icon: Option<(i32, i32)>) -> zbus::Result<()> {
        let script = script(service, std::process::id(), icon);
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&self.file, script).map_err(|e| zbus::Error::Failure(e.to_string()))?;
        self.unload();
        let file = self.file.to_string_lossy().into_owned();
        let id: i32 = self
            .connection
            .call_method(
                Some(KWIN),
                "/Scripting",
                Some(SCRIPTING),
                "loadScript",
                &(file, self.plugin.as_str()),
            )?
            .body()
            .deserialize()?;
        if id < 0 {
            return Err(zbus::Error::Failure("KWin did not load the script".into()));
        }
        // Plasma 6 names the script's object /Scripting/Script<id>; older versions /<id>.
        let run = |path: String| {
            self.connection
                .call_method(Some(KWIN), path.as_str(), Some("org.kde.kwin.Script"), "run", &())
                .map(drop)
        };
        run(format!("/Scripting/Script{id}")).or_else(|_| run(format!("/{id}")))?;
        tracing::info!(id, "[KDE helper] Script loaded");
        Ok(())
    }

    /// The tray icon moved (or its place became known): the script learns it by being loaded again.
    pub fn set_icon(&self, icon: (i32, i32)) {
        let service = format!("io.github.vommie.rustweather.helper_p{}", std::process::id());
        if let Err(error) = self.load(&service, Some(icon)) {
            tracing::warn!(%error, "[KDE helper] Could not reload the script");
        }
    }

    /// Restores and activates one of this app's windows by its title: a one-off script, loaded, run and removed again.
    pub fn raise(&self, caption: &str) {
        let pid = std::process::id();
        let plugin = format!("rustweather_raise_{pid}");
        let file = self.file.with_file_name(format!("kwin-raise-{pid}.js"));
        let script = format!(
            "for (const w of workspace.windowList()) {{ if (w.pid === {pid} && w.caption === {caption:?}) {{ \
             w.minimized = false; workspace.activeWindow = w; }} }}"
        );
        let run = || -> zbus::Result<()> {
            std::fs::write(&file, script).map_err(|e| zbus::Error::Failure(e.to_string()))?;
            let _ = self.connection.call_method(
                Some(KWIN),
                "/Scripting",
                Some(SCRIPTING),
                "unloadScript",
                &(plugin.as_str(),),
            );
            let id: i32 = self
                .connection
                .call_method(
                    Some(KWIN),
                    "/Scripting",
                    Some(SCRIPTING),
                    "loadScript",
                    &(file.to_string_lossy().into_owned(), plugin.as_str()),
                )?
                .body()
                .deserialize()?;
            let path = format!("/Scripting/Script{id}");
            self.connection
                .call_method(Some(KWIN), path.as_str(), Some("org.kde.kwin.Script"), "run", &())?;
            let _ = self.connection.call_method(
                Some(KWIN),
                "/Scripting",
                Some(SCRIPTING),
                "unloadScript",
                &(plugin.as_str(),),
            );
            Ok(())
        };
        if let Err(error) = run() {
            tracing::warn!(%error, "[KDE helper] Could not restore the window");
        }
        let _ = std::fs::remove_file(&file);
    }

    /// Adds or removes the window rules and lets KWin read them.
    fn rules(&self, on: bool) {
        match crate::kwin_rules::set(on) {
            Ok(true) => {
                let _ = self
                    .connection
                    .call_method(Some(KWIN), "/KWin", Some("org.kde.KWin"), "reconfigure", &());
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "[KDE helper] Could not write the window rules"),
        }
    }

    fn unload(&self) {
        let _ = self.connection.call_method(
            Some(KWIN),
            "/Scripting",
            Some(SCRIPTING),
            "unloadScript",
            &(self.plugin.as_str(),),
        );
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
        self.rules(false);
        self.unload();
        let _ = std::fs::remove_file(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_placeholder_of_the_script_is_filled() {
        let with = script("io.github.vommie.rustweather.helper_p42", 42, Some((1382, 885)));
        assert!(!with.contains('%'), "a placeholder was left");
        assert!(with.contains("const ICON = { x: 1382, y: 885 };") && with.contains("const PID = 42;"));
        assert!(script("s", 1, None).contains("const ICON = null;"));
    }
}
