# Changelog

All notable changes to RustWeather are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.20] - 2026-12-08

### Fixed

- Native Wayland under KWin: the main window opens where it was last, on the monitor it was on. KWin reports every
  place it gets (drag, key, tiling, Window to Next Screen), so this holds after a crash or a killed run too; a window
  maximized on another monitor opens there maximized and restores to its place on that monitor.
- A window shown again from the tray while it was maximized comes back maximized: the request is repeated until the
  window manager has done it, and on Wayland it goes along with the new window.
- The main window's size and place are saved when it goes to the tray and at quit.
- SIGTERM, SIGINT and SIGHUP quit RustWeather like the tray's Quit: the state is saved and the KDE helper's scripts and
  rules leave KWin. A second signal ends it at once.
- The KDE helper starts its script the way KWin runs it reliably and waits for its answer (on a desktop with many
  scripts it could stay loaded without running), only KWin's calls reach it, and its rules land in the file KWin reads
  also when RustWeather runs with other config folders; the file is written as KDE writes it and replaced atomically.

### Security

- serde_json 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659).

## [0.1.19] - 2026-12-06

### Fixed

- Under Plasma with Wayland the weather card still flashed up in the taskbar from its second opening on: the window is
  made anew each time, and the new one lost the id the window rule looked for. The rules now match the app id and the
  card's title, and every window keeps the app id, so no opening of the card reaches the taskbar.

## [0.1.18] - 2026-12-06

### Fixed

- Under Plasma with Wayland the weather card no longer flashes up in the taskbar for a moment when it opens. While it
  runs, the KDE helper adds two KWin window rules for the card and the small radar (shown in System Settings >
  Window Management > Window Rules) and takes them out again when RustWeather quits or the helper is switched off;
  your own rules stay untouched, and a copy of the rules file is kept once before the first change.

## [0.1.17] - 2026-12-06

### Changed

- A click on the tray icon sends RustWeather back to the tray when its window is open, and brings it back when it is in
  the tray or minimized (under Wayland the KDE helper restores a minimized window). After a click the weather card waits
  until the pointer has left the icon, so it no longer pops up over the window that just opened.

## [0.1.16] - 2026-12-06

### Added

- KDE helper for Plasma under Wayland (Settings > Tray > Under Wayland, on by default): a small KWin script that RustWeather
  loads while it runs. The weather card opens again when the pointer rests on the tray icon and sits right above it; the
  card and the small radar stay out of the taskbar and above other windows, and the small radar comes back where it was
  moved to. RustWeather also learns when any program is fullscreen and stays quiet then, like on X11. The switch is grayed
  out where it cannot work (X11, other desktops); there the card opens from the tray menu.

### Fixed

- Wayland: in the tray, RustWeather no longer puts "RustWeather", "RustWeather Radar" and "RustWeather Card" into the
  taskbar although no window is open (Slint 1.19 creates a hidden window only when it is shown).
- Wayland: the card and the small radar carry the app's id like the main window, so the panel groups them with RustWeather.
- Wayland: a window opened by a click on the tray icon gets the focus (the panel's activation token is passed on).
- Wayland: the small radar window can be moved by dragging again; the window manager moves it, on X11 too.

## [0.1.15] - 2026-12-03

### Changed

- New app icon in the flat family look: an upright raindrop with a radar, with a simpler drawing for 16 to 24 px. It
  replaces the sun and cloud in the menu, the window and notifications.
- The tray tile now fills the whole icon. Its signs moved to the outer corners and got smaller: the warning triangle or
  the rain dot at the top right, the trend at the bottom right. Each sits in a small gap cut out of the tile, so the
  panel shows around it, instead of a dark outline. The trend is a white arrow on a neutral gray disc that reads on light
  and dark panels. The digits are drawn a little heavier and never run under a sign.

### Security

- Dependencies updated: `url` 2.5.9 (RUSTSEC-2026-0592, a stack overflow on nested `blob:` URLs), and the yanked
  releases `pin-project-lite` 0.2.17 and `async-executor` 1.14.0 replaced by 0.2.19 and 1.14.1.

## [0.1.14] - 2026-11-21

### Changed

- Every server now loads in parallel on its own: up to 8 tiles at once from each map and radar server, 6 from each weather
  service's map server, 2 from the volunteer-run OpenStreetMap and OpenTopoMap servers (as their usage policies ask). Before,
  all servers shared 8 places (and the weather services 6), so RainViewer could hold up the map and the clouds the lightning.

## [0.1.13] - 2026-11-21

### Changed

- Zooming in or out by any amount keeps everything that was drawn: the last picture of the map, the labels, the clouds,
  lightning and RainViewer's rain is scaled into place until the tiles of the new zoom are there, and any coarser tile
  that is at hand stands in, however coarse. Before, zooming out more than half a level left gaps until the new tiles came.

### Fixed

- Zooming out no longer empties the rain outside of Germany for up to a minute. Preloading all frames used up RainViewer's
  request limit, so the picture on screen waited behind it; it now goes first, and preloading always leaves part of the limit free.

## [0.1.12] - 2026-11-21

### Changed

- The radar shows rain for all of Europe at once: the DWD within reach of its radars, RainViewer elsewhere, blended over
  about 30 km at the edge. Before, the middle of the map picked one source, so the rain of the neighbors vanished as soon as
  Germany came into the middle. Pointing at the legend shows the edge as an orange line.
- The timeline runs in 5-minute steps for both sources. Outside of Germany the forecast moves RainViewer's last picture on
  along its motion for up to an hour, fading over the second half (RainViewer no longer has a forecast of its own).
- RainViewer pictures are fetched half a screen around the view, so panning shows sharp rain at once, and not where the
  DWD counts.

## [0.1.11] - 2026-11-18

### Changed

- Warnings on the radar are drawn by the app itself from one request for all of Germany, every 10 minutes while the layer is on.
  They show at every zoom with sharp district borders, and a click or the pointer finds its warning at once instead of after
  several seconds.
- RainViewer rain (outside of Germany) now travels smoothly between frames like the DWD radar does, instead of fading from one
  frame into the next and seeming to jump back.
- Zoomed in, DWD rain has round edges instead of the steps of its 1 km grid, and even drizzle no longer flickers pixel by pixel at its edge.
- Clouds are softened by the size of the satellite's cells when zoomed in, so they no longer show as squares.

### Fixed

- A layer tile that failed (clouds, lightning) is asked for again after half a minute instead of staying empty until the map moved.

## [0.1.10] - 2026-11-06

### Changed

- The place a new installation starts with is Berlin (city centre) with the Berlin-Tempelhof station. Places you chose
  yourself stay as they are.
- The repository is public now: contributor guide (AGENTS.md), security policy (SECURITY.md).

## [0.1.9] - 2026-10-31

### Fixed

- Clouds are complete now, at every zoom, by day and by night. Low clouds were thrown away because in the satellite picture they look like the
  ground. The layer now uses EUMETSAT's cloud mask for where clouds are and the infrared picture for their structure, every 15 minutes, and the
  world ring of all weather satellites beyond the view of Meteosat.

## [0.1.8] - 2026-10-31

### Added

- Horizontal lines on the Forecast page at round values, with a stronger one at 0 °C. A filter hides them.

### Changed

- Day tiles use their space: no empty room at the bottom, and the course of the day runs over the whole width.

### Fixed

- A day tile no longer shows a rain symbol next to "dry".

## [0.1.7] - 2026-10-31

### Added

- The Forecast page is new: one band of time from a week ago to 16 days ahead, measured on the left and forecast on the right. Drag it,
  zoom it with the wheel, page through it, jump to a day or back to now. Lanes for temperature, rain, wind and more, each with its numbers,
  and every value can be shown or hidden. The pointer shows all values of an hour.
- Days as tiles with the course of the day, as plain tiles, as columns or as bars, whichever you like, sliding sideways when the window is
  narrow. A click on a day takes the band there.
- A sentence and a few facts on top: next rain, warmest and coldest day, next frost. Warnings, dry spells, nights, the usual range of the
  season, how sure the forecast is and what had been announced for past hours all lie on the band.
- A setting for how often the forecast is fetched, two hours by default, and the page shows the time of the data.

### Changed

- Nothing the app keeps stays longer than a week: map and radar pictures, measured data and logs.

## [0.1.6] - 2026-10-30

### Changed

- A left click on the tray icon always opens the radar in the main window. The weather card comes on hover and from the tray menu.
- Wind comes from the DWD's model too, one request an hour for the whole world, so moving the map needs no new data. Open-Meteo only steps in
  when the DWD fails and no recent grid is left. The particles stay the same.

## [0.1.5] - 2026-10-30

### Added

- The status line names a service that does not answer as it should, like a reached limit, and leads to the Network page.

### Changed

- A new app icon, sun and cloud, in the frame of RustView and RustCut.
- Settings are now a page of the main window, at the bottom of the rail, instead of a window of their own.
- The Network page counts every place of a request toward today, as Open-Meteo does.

### Fixed

- City temperatures and the heatmap come from one DWD model grid, fetched once an hour, for the whole world. Asking Open-Meteo for each
  point used up its daily limit, which froze the map and also took the forecast away for the day. Labels and colors now follow every pan
  and zoom at once.
- A failed temperature load shows a banner instead of staying silent.

## [0.1.4] - 2026-10-30

### Added

- Temperature labels now belong to cities, with their name: big cities first, smaller ones appear as you zoom in.
- The district whose warning is open is outlined on the map, and districts with a warning light up under the pointer.

### Changed

- Every setting now explains itself in a short tooltip, shown over the whole row, instead of text under its name.
- The map that ships with the app is now called Standard map.
- The note about a clicked place stays on that place while the map moves, and closes with a right-click.
- The layer buttons on the radar show only their icon, with the explanation in the tooltip.

### Fixed

- The radar and the wind go on within a second when a minimized window comes back.
- The map previews no longer wait behind slow weather layers: each appears as soon as it is complete, and "Loading…" stands in until then.
- Maps no longer queue behind the DWD's slow map server when clouds, warnings or lightning are on.

## [0.1.3] - 2026-10-30

### Added

- The radar has a map picker right on the map, with a small preview of every map: satellite, satellite without clouds, topographic, streets and terrain, shaded relief,
  TopPlus, light and dark gray, OpenStreetMap, the own map and CARTO. It replaces the setting. Every map but CARTO works without a key; CARTO stays grayed out until there is one, and its tooltip says why.
- A Network page in the settings shows every request live, with statistics per server: running now, last minute, today against the
  service's limit, errors, data and average time. API keys never show.
- In the background the app only fetches the temperature for the tray. Forecast, warnings and the rain outlook wait until a window, the
  weather card or the radar is open, and are fetched then. Behind a locked screen, a screen saver or a fullscreen program nothing is
  fetched at all. Notifications about rain and warnings therefore only come while the app is in use. A new setting on the Alerts page,
  off by default, also checks the official warnings in the background, with one more request per update.
- A temperature heatmap colors the whole map, with its scale in the legend. It shares its values with the temperature labels.
- A click on a warning area opens the full warning in a floating panel on the right, in the DWD's German wording.
- Temperature layer on the radar: labels across the map, more of them the closer you zoom in.
- The radar plays when it opens (Settings > Radar), and the weather card always plays its small radar. Both use the same data.

### Fixed

- Outside Germany the rain vanished after the first picture when playing: frames still on their way are now skipped, and tiles for a place
  you already left no longer use up RainViewer's limit.

## [0.1.2] - 2026-10-30

### Changed

- Clouds, warnings and lightning are cached like the map: what was seen once appears at once, also after a restart, until the data is new.
- The rain curve in the weather card only appears when there is rain, and it is labeled.

### Added

- The weather card shows the time of the last update.

## [0.1.1] - 2026-10-30

### Changed

- The Now page is redesigned: a colored summary, symbols, small gauges for wind, UV, air and the sun, and a clearer 24-hour curve.
- The Forecast page has a temperature curve, a legend, named columns, weather symbols and tooltips on every hour and day.
- The app icon now matches RustView, RustCut and RustKnown.

### Added

- Every window comes back with its size and place, maximized or not.

### Fixed

- The weather card no longer opens in the top left corner of the screen now and then.
- Logs say what really failed: a slow server is no longer reported as "no connection", a stalled name lookup is retried, and a failing
  map layer is not asked again in a loop.
- The first press on the radar map was lost, so a first drag did nothing.
- Tooltips never appeared; now every button, card and chart explains itself.

- Clouds, warnings and lightning now stay on their place on the map and follow every pan and zoom at once; warnings no longer wait
  for the slow lightning data.
- The notice about a missing CARTO key disappears as soon as a key is stored.
- The Settings button of that notice, and anything else that opens a window, now brings an already open window to the front.

## [0.1.0] - 2026-10-30

First release, replacing the `weather_tray.py` script.

### Added

- Tray icon drawn from the app's own SVG pieces, with white digits on a tile in the temperature's color, and signs for rain,
  warnings, stale data and the trend.
- Tooltip in plain sentences; a panel above the tray with the weather, the rain curve and a small radar.
- Now, Forecast, Radar and Warnings pages, light and dark, following the system.
- Radar from the DWD and RainViewer with free zoom, smooth motion, forecast, saved views, warning and lightning layers, and a
  small always-on-top window.
- CARTO, OpenStreetMap and an offline map of the app's own; API keys in Settings, stored outside the program.
- A weather card while the pointer rests on the tray icon, as an option on X11.
- Settings > Alerts can send a test notification.
- Desktop notifications for rain, warnings, thunderstorms, frost and heat, with quiet hours.
- Loading indicators, a disk cache with limits, automatic retries, and a Diagnostics page.
- Import of the old `weather_tray.json`.
- Clouds layer on the radar from Meteosat pictures, with the picture's time on its button.
- Wind layer on the radar: particles flow with the current wind, colored from calm to stormy.
- App icon: a radar screen in the Breeze manner, with a desktop file.
- Settings > Desktop shows whether RustWeather is part of the desktop and installs, repairs or uninstalls the menu entry, the
  icons and the autostart in your own folders. `--desktop install`, `uninstall` and `status` do the same from a terminal.
- Arch package with `build-package.sh`.
- The application menu entry offers Radar and Settings as actions; a second start opens what it asks for.

[Unreleased]: https://github.com/vommie/rustweather/compare/v0.1.20...HEAD
[0.1.20]: https://github.com/vommie/rustweather/compare/v0.1.19...v0.1.20
[0.1.19]: https://github.com/vommie/rustweather/compare/v0.1.18...v0.1.19
[0.1.18]: https://github.com/vommie/rustweather/compare/v0.1.17...v0.1.18
[0.1.17]: https://github.com/vommie/rustweather/compare/v0.1.16...v0.1.17
[0.1.16]: https://github.com/vommie/rustweather/compare/v0.1.15...v0.1.16
[0.1.15]: https://github.com/vommie/rustweather/compare/v0.1.14...v0.1.15
[0.1.14]: https://github.com/vommie/rustweather/compare/v0.1.13...v0.1.14
[0.1.13]: https://github.com/vommie/rustweather/compare/v0.1.12...v0.1.13
[0.1.12]: https://github.com/vommie/rustweather/compare/v0.1.11...v0.1.12
[0.1.11]: https://github.com/vommie/rustweather/compare/v0.1.10...v0.1.11
[0.1.10]: https://github.com/vommie/rustweather/compare/v0.1.9...v0.1.10
[0.1.9]: https://github.com/vommie/rustweather/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/vommie/rustweather/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/vommie/rustweather/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/vommie/rustweather/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/vommie/rustweather/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/vommie/rustweather/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/vommie/rustweather/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/vommie/rustweather/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/vommie/rustweather/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/vommie/rustweather/releases/tag/v0.1.0
