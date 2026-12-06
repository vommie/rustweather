//! The running app: owns the windows and the state, and connects tray, weather loop and radar. Everything here lives on the
//! UI thread; other threads hand results over with `invoke_from_event_loop`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rustweather_core::color::Rgb;
use rustweather_core::http::Http;
use rustweather_core::map::View;
use rustweather_core::paths::Paths;
use rustweather_core::radar::engine::{self, Command, Config, Handle, Setup};
use rustweather_core::secrets::{self, Secrets};
use rustweather_core::settings::Settings;
use rustweather_core::sources::warnings::Outline;
use rustweather_core::ui_state::UiState;
use rustweather_core::{APP_ID, legacy, store};
use slint::winit_030::winit::window::WindowAttributes;
use slint::{ComponentHandle as _, ModelRc, VecModel};
use tokio::sync::watch;

use crate::alerts::Notifier;
use crate::desktop::Desktop;
use crate::tray::{self, TrayData, TrayEvent};
use crate::weather::Presence;
use crate::weather::{self, Control, Snapshot};
use crate::{
    Cli, FlyoutWindow, MainWindow, MiniWindow, SettingsState, Theme, instance, logging, models, presence, radar_ui,
    settings_ui,
};
use slint::winit_030::WinitWindowAccessor as _;

pub struct App {
    pub main: MainWindow,
    pub flyout: FlyoutWindow,
    pub mini: MiniWindow,
    pub paths: Paths,
    pub desktop: Desktop,
    pub settings: RefCell<Settings>,
    pub secrets: RefCell<Secrets>,
    pub ui: RefCell<UiState>,
    pub runtime: tokio::runtime::Runtime,
    pub http: Http,
    pub radar: Handle,
    pub view: Cell<View>,
    pub snapshot: RefCell<Snapshot>,
    pub notifier: RefCell<Notifier>,
    pub settings_tx: watch::Sender<Settings>,
    pub control: RefCell<Option<Control>>,
    pub tray_tx: mpsc::Sender<TrayData>,
    pub cli_bg: Option<Rgb>,
    pub cli_fg: Option<Rgb>,
    pub position: Cell<f32>,
    pub frame_count: Cell<usize>,
    pub live: Cell<usize>,
    pub times: RefCell<Vec<chrono::DateTime<chrono::Utc>>>,
    pub playing: Cell<bool>,
    pub play_timer: slint::Timer,
    pub traffic_timer: slint::Timer,
    pub play_last: Cell<Instant>,
    pub toast_timer: slint::Timer,
    pub search_results: RefCell<Vec<rustweather_core::settings::Place>>,
    pub flyout_closed_at: Cell<Instant>,
    pub hover: RefCell<crate::hover::Hover>,
    /// The KDE helper while it runs (Plasma with Wayland only).
    pub kde: RefCell<Option<crate::kwin_helper::Helper>>,
    pub hover_timer: slint::Timer,
    pub window_timer: slint::Timer,
    pub shown_view: Cell<View>,
    pub radar_shown: Cell<(bool, bool, bool)>,
    pub layer_extents: RefCell<[Option<rustweather_core::map::Extent>; 3]>,
    pub heat_extent: Cell<Option<rustweather_core::map::Extent>>,
    pub band: RefCell<crate::timeline_ui::Band>,
    pub band_timer: slint::Timer,
    pub warning_outline: RefCell<Option<Outline>>,
    /// All warning shapes from the radar, for clicks and the pointer.
    pub warning_map: RefCell<Option<std::sync::Arc<rustweather_core::sources::warning_areas::WarningMap>>>,
    pub hover_outline: RefCell<Option<Outline>>,
    /// Only the newest question about the area under the pointer counts.
    pub hover_turn: Cell<u64>,
    /// Longitude and latitude of the note on the map.
    pub probe_at: Cell<Option<(f64, f64)>>,
    /// The screen is locked; a fullscreen window has the focus.
    pub outside: Cell<(bool, bool)>,
    quiet: Cell<bool>,
    /// A minimized window sends no signal here, so this looks.
    screen_timer: slint::Timer,
    pub presence: watch::Sender<Presence>,
    pub map_thumbs: RefCell<Vec<slint::Image>>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Runs `f` with the app, on the UI thread.
pub fn with_app(f: impl FnOnce(&Rc<App>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let app = APP.with(|a| a.borrow().clone());
        if let Some(app) = app {
            f(&app);
        }
    });
}

/// The places of some of the main window's pages.
pub const FORECAST: i32 = 1;
pub const SETTINGS: i32 = 4;

/// A minimized window is not on screen, even though it is open.
fn on_screen(window: &slint::Window) -> bool {
    window.is_visible()
        && !window
            .with_winit_window(|w| w.is_minimized())
            .flatten()
            .unwrap_or(false)
}

impl App {
    pub fn save_settings(&self) {
        let settings = self.settings.borrow().clone();
        if let Err(e) = settings.save(&self.paths.settings_file()) {
            tracing::error!(error = %e, "[App] Could not save the settings");
            self.toast(&format!("Could not save the settings: {e}"), 3);
        }
        let _ = self.settings_tx.send(settings);
    }

    pub fn save_ui(&self) {
        let mut ui = self.ui.borrow_mut();
        let view = self.view.get();
        ui.view_lon = view.lon;
        ui.view_lat = view.lat;
        ui.view_zoom = view.zoom;
        ui.page = self.main.get_page();
        if let Err(e) = store::save(&self.paths.ui_state_file(), &*ui) {
            tracing::warn!(error = %e, "[App] Could not save the window state");
        }
    }

    pub fn toast(&self, text: &str, level: i32) {
        self.main.set_toast(text.into());
        self.main.set_toast_level(level);
        let main = self.main.as_weak();
        self.toast_timer
            .start(slint::TimerMode::SingleShot, Duration::from_secs(5), move || {
                if let Some(w) = main.upgrade() {
                    w.set_toast("".into());
                }
            });
    }

    pub fn radar_config(&self) -> Config {
        let settings = self.settings.borrow();
        let ui = self.ui.borrow();
        Config {
            source: settings.radar.source,
            basemap: settings.radar.basemap,
            palette: settings.radar.palette,
            opacity: settings.radar.opacity as f32 / 100.0,
            smooth: settings.radar.smooth,
            labels_above_rain: settings.radar.labels_above_rain,
            dark: self.main.global::<Theme>().get_dark(),
            carto_key: self.secrets.borrow().get(secrets::CARTO).map(str::to_owned),
            alerts_layer: ui.layer_alerts,
            clouds_layer: ui.layer_clouds,
            lightning_layer: ui.layer_lightning,
            temps_layer: ui.layer_temps,
            heat_layer: ui.layer_heat,
            wind_layer: ui.layer_wind,
        }
    }

    pub fn push_radar_config(&self) {
        self.radar.send(Command::Config(Box::new(self.radar_config())));
    }

    /// What the app may fetch: this follows the screen and its own windows.
    fn update_presence(&self) {
        let (locked, x11_fullscreen) = self.outside.get();
        // Under Wayland only the KDE helper sees a fullscreen Wayland program.
        let fullscreen = x11_fullscreen || self.kde.borrow().as_ref().is_some_and(|h| h.state.lock().fullscreen);
        let own_fullscreen = self.main.get_full() && on_screen(self.main.window());
        let quiet = locked || (fullscreen && !own_fullscreen);
        let in_use = on_screen(self.main.window()) || on_screen(self.mini.window()) || on_screen(self.flyout.window());
        let presence = match (quiet, in_use) {
            (true, _) => Presence::Quiet,
            (false, true) => Presence::Active,
            (false, false) => Presence::Background,
        };
        self.presence
            .send_if_modified(|old| std::mem::replace(old, presence) != presence);
        let forecast_open =
            presence == Presence::Active && on_screen(self.main.window()) && self.main.get_page() == FORECAST;
        if let Some(control) = self.control.borrow().as_ref() {
            control
                .forecast_open
                .send_if_modified(|old| std::mem::replace(old, forecast_open) != forecast_open);
        }
        if self.quiet.replace(quiet) != quiet {
            self.radar.send(Command::Away(quiet));
        }
    }

    /// The radar loads only while it is on screen. A view that opens starts playing: the weather card always, the others by setting.
    pub fn update_radar_activity(&self) {
        self.update_presence();
        let now = (
            on_screen(self.main.window()) && self.main.get_page() == 2,
            on_screen(self.mini.window()),
            on_screen(self.flyout.window()),
        );
        let before = self.radar_shown.replace(now);
        if before == now {
            return;
        }
        let active = now.0 || now.1 || now.2;
        self.radar.send(Command::Active(active));
        if !active {
            radar_ui::stop(self);
            return;
        }
        let autoplay = self.settings.borrow().radar.autoplay;
        let opened = (now.0 && !before.0 && autoplay) || (now.1 && !before.1 && autoplay) || (now.2 && !before.2);
        if opened && !self.playing.get() {
            with_app(radar_ui::play);
        }
    }

    /// Shows the weather everywhere.
    pub fn show_weather(&self) {
        let snapshot = self.snapshot.borrow();
        let settings = self.settings.borrow();
        let now = models::now(&snapshot, &settings);
        self.main.set_now(now.clone());
        self.flyout.set_now(now);
        crate::timeline_ui::refresh(self);
        self.flyout
            .set_hours(ModelRc::new(VecModel::from(models::hours(&snapshot, 6, 1))));
        self.main
            .set_alerts(ModelRc::new(VecModel::from(models::alerts(&snapshot))));
        let bars = models::bars(&snapshot);
        self.main.set_bars(ModelRc::new(VecModel::from(bars.clone())));
        self.flyout.set_bars(ModelRc::new(VecModel::from(bars)));
        let line = rustweather_core::tooltip::rain_line(snapshot.outlook).unwrap_or_default();
        self.main
            .set_eta_title(line.split(',').next().unwrap_or_default().into());
        self.main.set_eta_text(line.split_once(", ").map_or("", |p| p.1).into());
        let cfg_bg = Rgb::parse(&settings.tray.background).or(self.cli_bg);
        let cfg_fg = Rgb::parse(&settings.tray.foreground).or(self.cli_fg);
        // The panel's tooltip gives way to the card only where the card can really appear.
        let own_card = settings.tray.hover_card && crate::hover::usable() && self.ui.borrow().tray_position.is_some();
        let _ = self
            .tray_tx
            .send(models::tray(&snapshot, &settings, cfg_bg, cfg_fg, own_card));
        if let Some(error) = &snapshot.error {
            self.main.set_status(error.as_str().into());
            self.main.set_status_level(2);
        } else if self.main.get_page() != 2 {
            let at = snapshot
                .fetched_at
                .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string());
            self.main
                .set_status(at.map_or(String::new(), |t| format!("Updated {t}")).into());
            self.main.set_status_level(1);
        }
        let mut notifier = self.notifier.borrow_mut();
        notifier.update(
            &settings.alerts,
            &snapshot.alerts,
            snapshot.forecast.as_ref(),
            snapshot.outlook,
        );
    }

    pub fn open_main(&self, page: Option<i32>) {
        if let Some(page) = page {
            self.main.set_page(page);
        }
        let saved = self.ui.borrow().main_window;
        if let Err(e) = crate::window_state::show_restored(&self.main, saved) {
            tracing::error!(error = %e, "[App] Could not show the window");
        }
        // Wayland lets a program not restore its own minimized window; KWin does it for the helper.
        if let Some(helper) = self.kde.borrow().as_ref()
            && std::mem::take(&mut helper.state.lock().main_minimized)
        {
            helper.raise("RustWeather");
        }
        self.update_radar_activity();
    }

    pub fn open_mini(&self) {
        let saved = self.ui.borrow().mini_window;
        if let Err(e) = crate::window_state::show_restored(&self.mini, saved) {
            tracing::error!(error = %e, "[App] Could not show the mini window");
        }
        self.update_radar_activity();
    }

    /// What `--open` asks for, at the start or from a second start.
    pub fn open_requested(&self, page: &str) {
        match page {
            "now" => self.open_main(Some(0)),
            "forecast" => self.open_main(Some(1)),
            "radar" => self.open_main(Some(2)),
            "alerts" => self.open_main(Some(3)),
            "settings" => self.open_settings(None),
            "flyout" => self.toggle_flyout(1000, 760),
            "mini" => {
                self.open_mini();
            }
            _ => self.open_main(None),
        }
    }

    pub fn open_settings(&self, page: Option<i32>) {
        if let Some(page) = page {
            self.settings_state().set_page(page);
            self.ui.borrow_mut().settings_page = page;
        }
        settings_ui::refresh(self);
        self.open_main(Some(SETTINGS));
        self.save_ui();
    }

    pub fn settings_state(&self) -> SettingsState<'_> {
        self.main.global::<SettingsState>()
    }

    pub fn toggle_flyout(&self, x: i32, y: i32) {
        if self.flyout.window().is_visible() {
            let _ = self.flyout.hide();
        } else if self.flyout_closed_at.get().elapsed() > Duration::from_millis(300) {
            // A click on the icon first takes the focus away, which already closed it.
            // Reading the position back from a window that is not on screen yet can give (0, 0), so the wanted place is kept here.
            let position = radar_ui::flyout_position(self, x, y);
            if let Some(helper) = self.kde.borrow().as_ref() {
                helper.state.lock().card_place = Some((position.x, position.y));
            }
            self.flyout.window().set_position(position);
            if let Err(e) = self.flyout.show() {
                tracing::error!(error = %e, "[Flyout] Could not show");
            }
            // The window manager places a new window itself, so the place is set again once it is mapped.
            for delay in [30, 150] {
                let weak = self.flyout.as_weak();
                slint::Timer::single_shot(Duration::from_millis(delay), move || {
                    if let Some(flyout) = weak.upgrade() {
                        flyout.window().set_position(position);
                    }
                });
            }
        }
        self.update_radar_activity();
    }

    pub fn select_place(&self, index: usize) {
        {
            let mut settings = self.settings.borrow_mut();
            if index >= settings.places.len() {
                return;
            }
            settings.active_place = index;
        }
        self.save_settings();
        self.show_weather();
        if let Some(control) = self.control.borrow().as_ref() {
            control.now.notify_one();
        }
    }

    fn on_tray(&self, event: TrayEvent) {
        tracing::debug!(?event, "[Tray] Event");
        match event {
            TrayEvent::Clicked(x, y) => {
                let moved = self.ui.borrow_mut().tray_position.replace((x, y)) != Some((x, y));
                if moved && let Some(helper) = self.kde.borrow().as_ref() {
                    helper.set_icon((x, y));
                }
                let _ = self.flyout.hide();
                self.hover.borrow_mut().clicked();
                // The same click brings RustWeather out of the tray and sends it back.
                if self.main_on_screen() {
                    self.hide_main();
                } else {
                    self.open_main(Some(2));
                }
                self.save_ui();
            }
            // Without the hover card, as under Wayland, this is the way to the card.
            TrayEvent::OpenCard => {
                let (x, y) = self.ui.borrow().tray_position.unwrap_or((0, 0));
                self.toggle_flyout(x, y);
            }
            TrayEvent::MiddleClicked | TrayEvent::OpenRadar => self.open_main(Some(2)),
            TrayEvent::Scrolled(delta) => {
                let (count, active) = {
                    let s = self.settings.borrow();
                    (s.places.len(), s.active_place)
                };
                if count > 1 {
                    let next = if delta > 0 { active + 1 } else { active + count - 1 };
                    self.select_place(next % count);
                }
            }
            TrayEvent::OpenWindow => self.open_main(None),
            TrayEvent::FetchNow => {
                if let Some(control) = self.control.borrow().as_ref() {
                    control.now.notify_one();
                }
            }
            TrayEvent::SelectPlace(index) => self.select_place(index),
            TrayEvent::TogglePause => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.alerts.paused = !s.alerts.paused;
                }
                self.save_settings();
                self.show_weather();
            }
            TrayEvent::OpenSettings => self.open_settings(None),
            TrayEvent::OpenLog => self.open_log(),
            TrayEvent::Quit => self.quit(),
            TrayEvent::Failed(text) => {
                tracing::error!(error = %text, "[Tray] The tray icon failed");
                self.open_main(None);
                self.toast("The tray is not available. RustWeather stays in this window.", 3);
            }
        }
    }

    pub fn open_log(&self) {
        if let Err(e) = opener::open(self.paths.logs()) {
            self.toast(&format!("Could not open the logs: {e}"), 3);
        }
    }

    /// True while the main window can be seen: open and not minimized. Under Wayland only the KDE helper knows the latter.
    pub fn main_on_screen(&self) -> bool {
        on_screen(self.main.window())
            && !self
                .kde
                .borrow()
                .as_ref()
                .is_some_and(|h| h.state.lock().main_minimized)
    }

    /// Back to the tray, the same as closing the window.
    pub fn hide_main(&self) {
        self.save_ui();
        let _ = self.main.hide();
        if let Some(helper) = self.kde.borrow().as_ref() {
            helper.state.lock().main_minimized = false;
        }
        self.update_radar_activity();
    }

    /// Loads or removes the KDE helper as the setting and the desktop allow.
    pub fn apply_kde_helper(&self) {
        let wanted = self.settings.borrow().tray.kde_helper && crate::kwin_helper::possible();
        let running = self.kde.borrow().is_some();
        if wanted && !running {
            let (icon, mini) = {
                let ui = self.ui.borrow();
                (ui.tray_position, ui.mini_window.map(|w| (w.x, w.y)))
            };
            match crate::kwin_helper::Helper::start(icon, mini) {
                Ok(helper) => *self.kde.borrow_mut() = Some(helper),
                Err(error) => tracing::warn!(%error, "[KDE helper] Not available"),
            }
        } else if !wanted && running {
            self.kde.borrow_mut().take();
        }
        self.show_weather();
    }

    /// The small radar was moved through KWin: its place is kept like on X11.
    pub fn keep_mini_place(&self) {
        let moved = self.kde.borrow().as_ref().and_then(|h| {
            let mut state = h.state.lock();
            std::mem::take(&mut state.mini_moved)
                .then_some(state.mini_place)
                .flatten()
        });
        if let Some((x, y)) = moved {
            let mut ui = self.ui.borrow_mut();
            let mut state = ui.mini_window.unwrap_or_default();
            state.x = x;
            state.y = y;
            ui.mini_window = Some(state);
            drop(ui);
            self.save_ui();
        }
    }

    pub fn quit(&self) {
        self.save_ui();
        // Takes the script out of KWin again.
        self.kde.borrow_mut().take();
        self.radar.send(Command::Close);
        let _ = slint::quit_event_loop();
    }
}

/// The window class: the desktop file and the task manager match on it, so the taskbar shows the right icon. A window
/// opened by a click on the tray icon also takes the panel's activation token along (Wayland).
fn with_window_class(attributes: WindowAttributes) -> WindowAttributes {
    let class = window_class();
    let attributes = slint::winit_030::winit::platform::x11::WindowAttributesExtX11::with_name(
        attributes,
        class.as_str(),
        "rustweather",
    );
    let attributes = slint::winit_030::winit::platform::wayland::WindowAttributesExtWayland::with_name(
        attributes,
        class.as_str(),
        "rustweather",
    );
    crate::activation::attach(attributes)
}

/// Which window Slint creates next: windows are created in a fixed order at start, see `run`.
static NEXT_WINDOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const CARD_CLASS_SUFFIX: &str = ".card";
pub const RADAR_CLASS_SUFFIX: &str = ".radar";

/// The main window carries the app id; under KWin with Wayland the card and the small radar get their own, so the KDE
/// helper's window rules keep them out of the taskbar before they appear (their titles arrive only after KWin saw them).
fn window_class() -> String {
    // Without the helper the panel may list them, and it finds the app's icon only under the app id.
    if !crate::kwin_helper::possible() {
        return APP_ID.to_owned();
    }
    match NEXT_WINDOW.load(std::sync::atomic::Ordering::Relaxed) {
        1 => format!("{APP_ID}{CARD_CLASS_SUFFIX}"),
        2 => format!("{APP_ID}{RADAR_CLASS_SUFFIX}"),
        _ => APP_ID.to_owned(),
    }
}

fn select_backend() -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(with_window_class)
        .select()
}

fn view_from(ui: &UiState) -> View {
    View {
        lon: ui.view_lon,
        lat: ui.view_lat,
        zoom: ui.view_zoom,
        width: 900,
        height: 640,
    }
}

pub fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let desktop = cli
        .home
        .as_deref()
        .map_or_else(Desktop::standard, |h| Ok(Desktop::under(h)))?;
    if let Some(action) = &cli.desktop {
        return desktop.run_action(action);
    }
    if !cli.allow_multiple && instance::signal_running(cli.open.as_deref().unwrap_or("window")) {
        return Ok(());
    }
    let paths = cli
        .home
        .as_deref()
        .map_or_else(Paths::standard, |h| Ok(Paths::under(h)))?;
    paths.create_all()?;
    let mut settings = Settings::load(&paths)?;
    let _log = logging::init(
        &paths.logs(),
        cli.log_level.as_deref().unwrap_or(&settings.general.log_level),
    );
    let mut ui: UiState = store::load(&paths.ui_state_file()).unwrap_or_default();
    if !ui.legacy_import_done {
        ui.legacy_import_done = true;
        if let Some(path) = legacy::candidates().into_iter().find(|p| p.exists())
            && legacy::import(&path, &mut settings)
        {
            tracing::info!(path = %path.display(), "[App] Imported the old settings");
            settings.save(&paths.settings_file())?;
        }
    }
    if let Some(minutes) = cli.interval {
        settings.general.refresh_minutes = minutes.max(1);
    }
    if let Some(url) = &cli.url {
        settings.general.station_url.clone_from(url);
    }
    let secrets_store = Secrets::load(&paths.secrets_file())?;
    select_backend()?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()?;
    // Quiet until the first look at the screen, a moment after the start.
    let (presence_tx, presence_rx) = watch::channel(Presence::Quiet);
    let http = Http::new()?;
    http.traffic().persist_to(paths.cache.join("traffic.json"));
    let main = MainWindow::new()?;
    NEXT_WINDOW.store(1, std::sync::atomic::Ordering::Relaxed);
    let flyout = FlyoutWindow::new()?;
    NEXT_WINDOW.store(2, std::sync::atomic::Ordering::Relaxed);
    let mini = MiniWindow::new()?;
    NEXT_WINDOW.store(0, std::sync::atomic::Ordering::Relaxed);
    let mode = match settings.general.theme {
        rustweather_core::settings::ThemeMode::System => 0,
        rustweather_core::settings::ThemeMode::Dark => 1,
        rustweather_core::settings::ThemeMode::Light => 2,
    };
    main.global::<Theme>().set_mode(mode);
    flyout.global::<Theme>().set_mode(mode);
    mini.global::<Theme>().set_mode(mode);

    let view = view_from(&ui);
    let (settings_tx, settings_rx) = watch::channel(settings.clone());
    let (tray_tx, tray_rx) = mpsc::channel();
    let (tray_events, tray_inbox) = mpsc::channel();
    tray::start(tray_events, tray_rx);

    let config = Config {
        source: settings.radar.source,
        basemap: settings.radar.basemap,
        palette: settings.radar.palette,
        opacity: settings.radar.opacity as f32 / 100.0,
        smooth: settings.radar.smooth,
        labels_above_rain: settings.radar.labels_above_rain,
        dark: main.global::<Theme>().get_dark(),
        carto_key: secrets_store.get(secrets::CARTO).map(str::to_owned),
        alerts_layer: ui.layer_alerts,
        clouds_layer: ui.layer_clouds,
        lightning_layer: ui.layer_lightning,
        temps_layer: ui.layer_temps,
        heat_layer: ui.layer_heat,
        wind_layer: ui.layer_wind,
    };
    if settings.radar.basemap.needs_key() && config.carto_key.is_none() {
        tracing::info!("[App] No CARTO key yet, the standard map stands in");
    }
    let setup = Setup {
        http: http.clone(),
        cache_dir: paths.cache.clone(),
        runtime: runtime.handle().clone(),
        view,
        config,
    };
    let radar = engine::start(setup, |event| with_app(move |app| radar_ui::on_event(app, event)))?;

    let start = weather::load_cached(&paths.cache).unwrap_or_default();
    let bg = cli.bg_color.as_deref().and_then(Rgb::parse);
    let fg = cli.fg_color.as_deref().and_then(Rgb::parse);
    let (ui_start_span, ui_start_filters) = (ui.forecast_span, ui.forecast_filters.clone());
    let ui_grid_known = ui.forecast_grid_known;
    let app = Rc::new(App {
        main,
        flyout,
        mini,
        paths,
        desktop,
        settings: RefCell::new(settings),
        secrets: RefCell::new(secrets_store),
        ui: RefCell::new(ui),
        runtime,
        http,
        radar,
        view: Cell::new(view),
        snapshot: RefCell::new(start.clone()),
        notifier: RefCell::new(Notifier::default()),
        settings_tx,
        control: RefCell::new(None),
        tray_tx,
        cli_bg: bg,
        cli_fg: fg,
        position: Cell::new(0.0),
        frame_count: Cell::new(0),
        live: Cell::new(0),
        times: RefCell::new(Vec::new()),
        playing: Cell::new(false),
        play_timer: slint::Timer::default(),
        traffic_timer: slint::Timer::default(),
        play_last: Cell::new(Instant::now()),
        toast_timer: slint::Timer::default(),
        search_results: RefCell::new(Vec::new()),
        flyout_closed_at: Cell::new(Instant::now() - Duration::from_secs(5)),
        hover: RefCell::new(crate::hover::Hover::default()),
        kde: RefCell::new(None),
        hover_timer: slint::Timer::default(),
        window_timer: slint::Timer::default(),
        shown_view: Cell::new(view),
        radar_shown: Cell::new((false, false, false)),
        layer_extents: RefCell::new([None; 3]),
        heat_extent: Cell::new(None),
        band: crate::timeline_ui::Band::from_saved(ui_start_span, &ui_start_filters, ui_grid_known),
        band_timer: slint::Timer::default(),
        warning_outline: RefCell::new(None),
        warning_map: RefCell::new(None),
        hover_outline: RefCell::new(None),
        hover_turn: Cell::new(0),
        probe_at: Cell::new(None),
        outside: Cell::new((false, false)),
        quiet: Cell::new(false),
        screen_timer: slint::Timer::default(),
        presence: presence_tx,
        map_thumbs: RefCell::new(vec![
            slint::Image::default();
            rustweather_core::settings::Basemap::ALL.len()
        ]),
    });
    APP.with(|a| *a.borrow_mut() = Some(Rc::clone(&app)));

    radar_ui::wire(&app);
    settings_ui::wire(&app);
    crate::traffic_ui::wire(&app);
    crate::timeline_ui::wire(&app);
    crate::hover::start(&app);
    app.apply_kde_helper();
    crate::window_state::wire(&app);
    app.main.set_page(app.ui.borrow().page);
    app.settings_state().set_page(app.ui.borrow().settings_page);
    settings_ui::refresh(&app);

    let control = weather::spawn(
        app.runtime.handle(),
        app.http.clone(),
        app.paths.cache.clone(),
        settings_rx,
        presence_rx,
        start,
        |snapshot| {
            with_app(move |app| {
                *app.snapshot.borrow_mut() = snapshot;
                app.show_weather();
                settings_ui::refresh_health(app);
            });
        },
    );
    *app.control.borrow_mut() = Some(control);
    app.show_weather();

    app.screen_timer
        .start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
            with_app(|app| {
                app.update_radar_activity();
                crate::traffic_ui::show_problems(app);
                app.keep_mini_place();
            });
        });

    // Behind a locked screen or a fullscreen program nothing is fetched; the app catches up when the user is back.
    app.runtime.handle().spawn(async move {
        loop {
            let state = tokio::task::spawn_blocking(|| (presence::away(), presence::fullscreen()))
                .await
                .unwrap_or((false, false));
            with_app(move |app| {
                app.outside.set(state);
                app.update_radar_activity();
            });
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    });

    // Tray events arrive on a plain channel; a thread hands them to the UI thread.
    std::thread::Builder::new().name("tray-events".into()).spawn(move || {
        while let Ok(event) = tray_inbox.recv() {
            with_app(move |app| app.on_tray(event));
        }
    })?;
    if !cli.allow_multiple {
        instance::listen(|page| with_app(move |app| app.open_requested(&page)));
    }
    if let Some(page) = cli.open.as_deref() {
        app.open_requested(page);
    }
    slint::run_event_loop_until_quit()?;
    Ok(())
}
