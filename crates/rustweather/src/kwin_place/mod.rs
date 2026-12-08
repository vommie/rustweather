//! The main window's place on native Wayland under KWin. Wayland lets no program read or set where its window is
//! (on X11 the app does both itself). KWin can: at start RustWeather loads a small KWin script (`place.js`) over
//! D-Bus that reports every place of the main window (it greets RustWeather first, so a script KWin loaded but never ran
//! is noticed); the place goes into `ui-state.toml` like on X11; every move and the quit write a KWin window rule
//! ("Apply initially", `rules.rs`) that asks KWin to open the window there next time (so a killed RustWeather also opens
//! where its window was), and at quit the script is removed. Everything else (size, maximized) the app restores itself.
//! Off on X11 and on other desktops. The family's recipe (RustView `system/kwin/`), verified on Plasma 6.8 Wayland.

pub mod rules;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use zbus::blocking::Connection;

const KWIN: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
const SCRIPT: &str = include_str!("place.js");
/// The helper's D-Bus interface (the script calls it).
const IFACE: &str = "io.github.vommie.rustweather.Place";
/// One name for the script, so a copy left by a crashed RustWeather is replaced at the next start.
const PLUGIN: &str = "rustweather_place";
/// The main window's titles ("RustWeather"; the card and the small radar are "RustWeather Card" and "RustWeather Radar"): a regular expression for the script and the rule (other windows are
/// not moved).
pub const TITLES: &str = r"^RustWeather$";

/// Where the user last moved the main window to (KWin's report, frame coordinates), until the app quits.
static REPORTED: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// Set when the script greets RustWeather from inside KWin (`Hello`): proof that KWin really runs it.
static ALIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How long to wait for the script's greeting before trying another way to start it.
const HELLO_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);
/// The running helper (made on a worker thread at start).
static HELPER: Mutex<Option<Helper>> = Mutex::new(None);
/// KWin's unique bus name: only its calls count (another program on the session bus could call the helper too).
static KWIN_OWNER: Mutex<Option<String>> = Mutex::new(None);
/// Asks the rule writer (a thread of its own, started with the helper) to write the rule for the last reported place.
static WRITE_RULE: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);

/// The main window's last reported place, `None` before the first move (and on X11).
pub fn reported() -> Option<(i32, i32)> {
    REPORTED.lock().ok().and_then(|p| *p)
}

/// Whether a call came from KWin itself.
fn sent_by_kwin(header: &zbus::message::Header<'_>) -> bool {
    let kwin = KWIN_OWNER.lock().ok().and_then(|k| k.clone());
    matches!((header.sender(), kwin), (Some(s), Some(k)) if s.as_str() == k)
}

type OnMoved = Box<dyn Fn() + Send + Sync>;

struct Interface {
    on_moved: OnMoved,
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "zbus's interface macro hands the header over by value"
)]
// `spawn = false`: the calls are handled one after another in the order KWin sent them. With a task for each call
// (zbus's default), two places reported back to back (the maximized frame, then the script taking it back) could
// arrive the wrong way round, and the maximized frame was kept as the place.
#[zbus::interface(name = "io.github.vommie.rustweather.Place", spawn = false)]
impl Interface {
    #[allow(
        clippy::unused_self,
        reason = "zbus calls the methods of an interface on the object it serves"
    )]
    fn hello(&self, #[zbus(header)] header: zbus::message::Header<'_>) {
        if sent_by_kwin(&header) {
            ALIVE.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[allow(
        clippy::unused_self,
        reason = "zbus calls the methods of an interface on the object it serves"
    )]
    fn moved(&self, #[zbus(header)] header: zbus::message::Header<'_>, x: i32, y: i32) {
        if !sent_by_kwin(&header) {
            return;
        }
        tracing::debug!(x, y, "[KWin] The main window was moved");
        if let Ok(mut p) = REPORTED.lock() {
            *p = Some((x, y));
        }
        // The rule is written at once, outside this handler (its `reconfigure` call needs this connection).
        if let Some(tx) = WRITE_RULE.lock().ok().and_then(|t| t.clone()) {
            let _ = tx.send(());
        }
        (self.on_moved)();
    }
}

#[derive(Debug)]
struct Helper {
    connection: Connection,
    file: PathBuf,
    /// KWin's config folder, where its `kwinrulesrc` lives.
    kwin_config: PathBuf,
}

/// KWin's unique name on this (native Wayland) session's bus, `None` when KWin does not run there.
fn kwin_owner(c: &Connection) -> Option<String> {
    let name = zbus::names::BusName::try_from(KWIN).ok()?;
    let owner = zbus::blocking::fdo::DBusProxy::new(c).ok()?.get_name_owner(name).ok()?;
    Some(owner.to_string())
}

/// KWin's config folder: `XDG_CONFIG_HOME` (or `HOME/.config`) of the KWin process, read from its environment, so the rule
/// lands in the file KWin reads even when RustWeather runs with other XDG folders (a test profile). Falls back to RustWeather's own.
fn kwin_config_dir(c: &Connection) -> PathBuf {
    let from_kwin = || -> Option<PathBuf> {
        let name = zbus::names::BusName::try_from(KWIN).ok()?;
        let pid = zbus::blocking::fdo::DBusProxy::new(c)
            .ok()?
            .get_connection_unix_process_id(name)
            .ok()?;
        // kwin_wayland itself is not dumpable (it holds a capability), so its environment is root's to read; its parent
        // (kwin_wayland_wrapper) passed it the same one.
        let mut pid = i32::try_from(pid).ok()?;
        for _ in 0..3 {
            let process = procfs::process::Process::new(pid).ok()?;
            if let Ok(environ) = process.environ() {
                return config_dir_from_environ(&environ);
            }
            pid = process.stat().ok()?.ppid;
            if pid <= 1 {
                return None;
            }
        }
        None
    };
    from_kwin().unwrap_or_else(|| {
        directories::BaseDirs::new().map_or_else(|| PathBuf::from("."), |b| b.config_dir().to_path_buf())
    })
}

/// KWin's config folder (see `kwin_config_dir`), for the app's other rules (the card and the small radar).
pub fn config_dir() -> PathBuf {
    match Connection::session() {
        Ok(c) => kwin_config_dir(&c),
        Err(_) => directories::BaseDirs::new().map_or_else(|| PathBuf::from("."), |b| b.config_dir().to_path_buf()),
    }
}

/// `XDG_CONFIG_HOME`, else `HOME/.config`, from a process environment.
fn config_dir_from_environ(
    environ: &std::collections::HashMap<std::ffi::OsString, std::ffi::OsString>,
) -> Option<PathBuf> {
    let var = |name: &str| {
        environ
            .get(std::ffi::OsStr::new(name))
            .map(PathBuf::from)
            .filter(|value| value.is_absolute())
    };
    var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|home| home.join(".config")))
}

/// The file name of RustWeather's executable: KWin names a native Wayland window's resource after it.
fn executable_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| plain_executable_name(&n.to_string_lossy())))
        .unwrap_or_else(|| "rustweather".to_owned())
}

/// Linux adds " (deleted)" to the name of a running executable whose file was replaced (an update while RustWeather runs);
/// KWin names the window after the real file.
fn plain_executable_name(name: &str) -> String {
    name.strip_suffix(" (deleted)").unwrap_or(name).to_owned()
}

/// `text` as a JavaScript string literal.
fn js_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The script with this instance's D-Bus name, process id and the window's saved place filled in.
fn script(service: &str, pid: u32, place: Option<(i32, i32)>) -> String {
    SCRIPT
        .replace("%SERVICE%", service)
        .replace("%PID%", &pid.to_string())
        .replace("%MATCH%", &js_string(TITLES))
        .replace("%IFACE%", IFACE)
        .replace(
            "%PLACE%",
            &place.map_or("null".to_owned(), |(x, y)| format!("{{ x: {x}, y: {y} }}")),
        )
}

impl Helper {
    fn start(runtime: &Path, place: Option<(i32, i32)>, on_moved: OnMoved) -> zbus::Result<Option<Self>> {
        let pid = std::process::id();
        let service = format!("{}.place_p{pid}", rustweather_core::APP_ID);
        let probe = Connection::session()?;
        let Some(owner) = kwin_owner(&probe) else {
            return Ok(None);
        };
        if let Ok(mut k) = KWIN_OWNER.lock() {
            *k = Some(owner);
        }
        let kwin_config = kwin_config_dir(&probe);
        drop(probe);
        let connection = zbus::blocking::connection::Builder::session()?
            .name(service.as_str())?
            .serve_at("/Place", Interface { on_moved })?
            .build()?;
        let helper = Self {
            connection,
            file: runtime.join("kwin-place.js"),
            kwin_config,
        };
        helper.load(&service, pid, place)?;
        Ok(Some(helper))
    }

    fn load(&self, service: &str, pid: u32, place: Option<(i32, i32)>) -> zbus::Result<()> {
        let fail = |e: std::io::Error| zbus::Error::Failure(e.to_string());
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        std::fs::write(&self.file, script(service, pid, place)).map_err(fail)?;
        self.unload();
        let id: i32 = self
            .connection
            .call_method(
                Some(KWIN),
                "/Scripting",
                Some(SCRIPTING),
                "loadScript",
                &(self.file.to_string_lossy().into_owned(), PLUGIN),
            )?
            .body()
            .deserialize()?;
        if id < 0 {
            return Err(zbus::Error::Failure("KWin did not load the script".into()));
        }
        // `Scripting.start` runs every loaded script that does not run yet. Not `run` on the script's object first
        // (`/Scripting/Script<id>`): KWin numbers a new script by the count of loaded ones, so after another script (or our
        // own old copy, just unloaded) went, the id can be one that a running or dying script still holds, and `run` reaches
        // that one: ours never ran, nothing was reported and the window always opened at its old place (Plasma 6.8).
        ALIVE.store(false, std::sync::atomic::Ordering::SeqCst);
        let started = self
            .connection
            .call_method(Some(KWIN), "/Scripting", Some(SCRIPTING), "start", &())
            .map(drop);
        if started.is_err() || !Self::greeted() {
            // Plasma 6 names the script's object /Scripting/Script<id>; older versions /<id>.
            let run = |path: String| {
                self.connection
                    .call_method(Some(KWIN), path.as_str(), Some("org.kde.kwin.Script"), "run", &())
                    .map(drop)
            };
            run(format!("/Scripting/Script{id}")).or_else(|_| run(format!("/{id}")))?;
        }
        if Self::greeted() {
            tracing::info!(id, "[KWin] The place helper runs in KWin");
        } else {
            tracing::warn!(
                id,
                "[KWin] KWin loaded the place helper but does not run it: the window's place is not remembered"
            );
        }
        Ok(())
    }

    /// Waits up to `HELLO_WAIT` for the script's greeting (on this worker thread; the connection serves calls meanwhile).
    fn greeted() -> bool {
        let until = std::time::Instant::now() + HELLO_WAIT;
        while std::time::Instant::now() < until {
            if ALIVE.load(std::sync::atomic::Ordering::SeqCst) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        ALIVE.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn unload(&self) {
        let _ = self
            .connection
            .call_method(Some(KWIN), "/Scripting", Some(SCRIPTING), "unloadScript", &(PLUGIN,));
    }

    /// Writes the window rule for `place` (`None` removes it) and lets KWin read it if it changed.
    fn write_rule(&self, place: Option<(i32, i32)>) {
        let path = rules::file(&self.kwin_config);
        let class = rules::window_class(&executable_name(), rustweather_core::APP_ID);
        match rules::update(&path, &class, TITLES, place) {
            Ok(true) => {
                tracing::info!(?place, "[KWin] Window rule written");
                if let Err(e) = self
                    .connection
                    .call_method(Some(KWIN), "/KWin", Some(KWIN), "reconfigure", &())
                {
                    tracing::warn!(error = %e, "[KWin] KWin did not read the window rule again");
                }
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(error = %e, path = %path.display(), "[KWin] Could not write the window rule");
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.unload();
        let _ = std::fs::remove_file(&self.file);
    }
}

/// Starts the helper on a worker thread when the session is native Wayland and KWin runs (nothing on X11). `place` is
/// the window's saved place (the rule opens it there; the script restores to it after a maximized start). `on_moved`
/// runs on the D-Bus thread after each reported move.
pub fn start(wayland: bool, runtime: PathBuf, place: Option<(i32, i32)>, on_moved: impl Fn() + Send + Sync + 'static) {
    if !wayland {
        return;
    }
    let spawned = std::thread::Builder::new().name("kwin-place".into()).spawn(move || {
        match Helper::start(&runtime, place, Box::new(on_moved)) {
            Ok(Some(h)) => {
                if let Ok(mut slot) = HELPER.lock() {
                    *slot = Some(h);
                }
                start_rule_writer();
            }
            Ok(None) => tracing::info!("[KWin] No KWin: the window's place is left to the compositor"),
            Err(e) => tracing::warn!(error = %e, "[KWin] The place helper could not start"),
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "[KWin] The place helper could not start");
    }
}

/// Starts the thread that writes the rule after each reported move (one write for the moves that came meanwhile).
fn start_rule_writer() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let spawned = std::thread::Builder::new().name("kwin-rule".into()).spawn(move || {
        while rx.recv().is_ok() {
            while rx.try_recv().is_ok() {}
            let place = reported();
            if place.is_none() {
                continue;
            }
            let helper = HELPER.lock();
            if let Ok(h) = helper.as_deref()
                && let Some(h) = h.as_ref()
            {
                h.write_rule(place);
            }
        }
    });
    match spawned {
        Ok(_) => {
            if let Ok(mut t) = WRITE_RULE.lock() {
                *t = Some(tx);
            }
        }
        Err(e) => tracing::warn!(error = %e, "[KWin] The window rule is written only at quit"),
    }
}

/// At quit: the rule for the window's last place (`None`: no place known, the rule goes), then the script goes. Does
/// nothing when the helper never ran (X11, no KWin). Called once; later calls find no helper.
pub fn finish(place: Option<(i32, i32)>) {
    if let Ok(mut t) = WRITE_RULE.lock() {
        *t = None;
    }
    let helper = HELPER.lock().ok().and_then(|mut h| h.take());
    if let Some(h) = helper {
        h.write_rule(place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_placeholder_of_the_script_is_filled() {
        let s = script("io.github.vommie.rustweather.place_p42", 42, Some((-5, 120)));
        assert!(s.contains("let PLACE = { x: -5, y: 120 };"));
        assert!(script("s", 1, None).contains("let PLACE = null;"));
        assert!(!s.contains('%'), "a placeholder was left");
        assert!(s.contains("const PID = 42;"));
        assert!(s.contains("const SERVICE = \"io.github.vommie.rustweather.place_p42\";"));
        assert!(s.contains("const MATCH = new RegExp(\""));
        assert!(s.contains("let PLACE = { x: -5, y: 120 };") || s.contains("const PLACE"));
    }

    #[test]
    fn a_replaced_executable_keeps_its_name() {
        assert_eq!(plain_executable_name("rustweather (deleted)"), "rustweather");
        assert_eq!(plain_executable_name("rustweather"), "rustweather");
    }

    #[test]
    fn kwins_config_folder_comes_from_its_environment() {
        let env = |pairs: &[(&str, &str)]| -> std::collections::HashMap<std::ffi::OsString, std::ffi::OsString> {
            pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
        };
        let both = env(&[("HOME", "/home/a"), ("XDG_CONFIG_HOME", "/x/cfg"), ("PATH", "/usr/bin")]);
        assert_eq!(config_dir_from_environ(&both), Some(PathBuf::from("/x/cfg")));
        let home = env(&[("PATH", "/bin"), ("HOME", "/home/a")]);
        assert_eq!(config_dir_from_environ(&home), Some(PathBuf::from("/home/a/.config")));
        let relative = env(&[("XDG_CONFIG_HOME", "rel")]);
        assert_eq!(config_dir_from_environ(&relative), None, "relative paths are ignored");
        assert_eq!(config_dir_from_environ(&env(&[])), None);
    }
}
