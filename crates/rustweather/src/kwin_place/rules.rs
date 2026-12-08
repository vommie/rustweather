//! The KWin window rule that opens RustWeather's main window where it was last (native Wayland: a program can neither
//! read nor set its window's place there, KWin can). One group, `rustweather-main`, in KDE's `kwinrulesrc`: the complete
//! window class (see [`window_class`]) and a pattern for the main window's titles ("RustWeather"; the card and the small radar are "RustWeather Card" and "RustWeather Radar"), the place, "Apply initially" (KWin's rule
//! type 3: only when the window opens, the user moves it freely afterwards). Every other rule of the file stays as it
//! is; KWin 6 lists the rules under `[General] Order`, older files under `rules` with a `count`.
//! A place off every screen is no problem: KWin then places the window itself.

use std::io;
use std::path::{Path, PathBuf};

use ini::{EscapePolicy, Ini, ParseOption, WriteOption};

/// The rule's group (and its name in the rule list).
pub const GROUP: &str = "rustweather-main";
/// KWin's rule types: 3 = "Apply initially".
const APPLY_INITIALLY: &str = "3";

/// KDE's rules file in KWin's config folder (`$XDG_CONFIG_HOME` of the KWin process, which may differ from RustWeather's own
/// when a test profile moves RustWeather's settings elsewhere).
pub fn file(config_dir: &Path) -> PathBuf {
    config_dir.join("kwinrulesrc")
}

/// The complete window class the rule matches: KWin's resource name of a native Wayland window (the executable's file name)
/// and the app id. RustWeather's X11 window (`XWayland`) has the same class but an empty instance, so the rule
/// never moves it: X11 places its window itself.
pub fn window_class(executable: &str, app_id: &str) -> String {
    format!("{executable} {app_id}")
}

/// The keys of the rule for `place`, in the order KWin writes them; `title` is a regular expression.
fn keys(class: &str, title: &str, place: (i32, i32)) -> Vec<(&'static str, String)> {
    vec![
        (
            "Description",
            "RustWeather: open the main window where it was last (added by RustWeather)".to_owned(),
        ),
        ("position", format!("{},{}", place.0, place.1)),
        ("positionrule", APPLY_INITIALLY.to_owned()),
        ("title", title.to_owned()),
        ("titlematch", "3".to_owned()),
        ("types", "1".to_owned()),
        ("wmclass", class.to_owned()),
        ("wmclasscomplete", "true".to_owned()),
        ("wmclassmatch", "1".to_owned()),
    ]
}

/// KWin 6 keeps the rule list under `Order`; a file without any list is new, so it gets `Order` too.
fn uses_order(conf: &Ini) -> bool {
    let general = conf.section(Some("General"));
    general.is_some_and(|g| g.contains_key("Order")) || general.is_none_or(|g| !g.contains_key("rules"))
}

fn names(conf: &Ini) -> Vec<String> {
    let key = if uses_order(conf) { "Order" } else { "rules" };
    conf.section(Some("General"))
        .and_then(|g| g.get(key))
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn set_names(conf: &mut Ini, names: &[String]) {
    let list = names.join(",");
    if uses_order(conf) {
        conf.with_section(Some("General")).set("Order", list);
    } else {
        conf.with_section(Some("General"))
            .set("rules", list)
            .set("count", names.len().to_string());
    }
}

/// Puts the rule for `place` into `conf` (`None` takes it out). `true` when `conf` changed.
pub fn apply(conf: &mut Ini, class: &str, title: &str, place: Option<(i32, i32)>) -> bool {
    let mut list = names(conf);
    let listed = list.iter().any(|n| n == GROUP);
    let Some(place) = place else {
        if !listed && conf.section(Some(GROUP)).is_none() {
            return false;
        }
        list.retain(|n| n != GROUP);
        set_names(conf, &list);
        conf.delete(Some(GROUP));
        return true;
    };
    let wanted = keys(class, title, place);
    let current: Vec<(String, String)> = conf
        .section(Some(GROUP))
        .map(|s| s.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect())
        .unwrap_or_default();
    let same =
        current.len() == wanted.len() && wanted.iter().zip(&current).all(|((k, v), (ck, cv))| k == ck && v == cv);
    if listed && same {
        return false;
    }
    if !listed {
        list.push(GROUP.to_owned());
        set_names(conf, &list);
    }
    conf.delete(Some(GROUP));
    let mut section = conf.with_section(Some(GROUP));
    for (k, v) in wanted {
        section.set(k, v);
    }
    true
}

/// KDE's config files are taken literally: no quotes, no escapes (a rule's title pattern may hold a backslash).
fn parse_option() -> ParseOption {
    ParseOption {
        enabled_quote: false,
        enabled_escape: false,
        ..ParseOption::default()
    }
}

pub fn parse(text: &str) -> Result<Ini, ini::ParseError> {
    Ini::load_from_str_opt(text, parse_option())
}

pub fn render(conf: &Ini) -> io::Result<String> {
    let mut out = Vec::new();
    conf.write_to_opt(
        &mut out,
        WriteOption {
            escape_policy: EscapePolicy::Nothing,
            kv_separator: "=",
            ..WriteOption::default()
        },
    )?;
    String::from_utf8(out).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Brings the rule in `path` up to date. `Ok(true)` when the file was written (KWin must then read it again). The file
/// is copied once to `kwinrulesrc.rustweather-backup` before RustWeather changes it the first time; writes are atomic.
pub fn update(path: &Path, class: &str, title: &str, place: Option<(i32, i32)>) -> io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if place.is_none() {
                return Ok(false);
            }
            String::new()
        }
        Err(e) => return Err(e),
    };
    let mut conf = parse(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    if !apply(&mut conf, class, title, place) {
        return Ok(false);
    }
    let backup = path.with_extension("rustweather-backup");
    if !text.is_empty() && !backup.exists() {
        std::fs::write(&backup, &text)?;
    }
    let tmp = path.with_extension("rustweather-tmp");
    std::fs::write(&tmp, render(&conf)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "rustweather io.github.vommie.rustweather";

    fn group(conf: &Ini) -> Vec<(String, String)> {
        conf.section(Some(GROUP))
            .map(|s| s.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_new_file_gets_the_rule_under_order() {
        let mut conf = parse("").unwrap();
        assert!(apply(&mut conf, ID, "RustWeather", Some((120, -40))));
        let text = render(&conf).unwrap();
        assert!(text.contains("[General]\nOrder=rustweather-main\n"), "{text}");
        let g = group(&conf);
        assert!(g.contains(&("position".to_owned(), "120,-40".to_owned())));
        assert!(g.contains(&("positionrule".to_owned(), "3".to_owned())));
        assert!(g.contains(&("title".to_owned(), "RustWeather".to_owned())));
        assert!(g.contains(&("wmclass".to_owned(), ID.to_owned())));
        assert!(g.contains(&("wmclasscomplete".to_owned(), "true".to_owned())));
        assert_eq!(window_class("rustweather", "io.github.vommie.rustweather"), ID);
    }

    #[test]
    fn the_users_rules_stay_and_the_same_place_writes_nothing() {
        let text = "[General]\nOrder=mine\n\n[mine]\nDescription=Mine\ntitle=a\\d+ b\ntitlematch=3\nwmclass=foo\n";
        let mut conf = parse(text).unwrap();
        assert!(apply(&mut conf, ID, "RustWeather", Some((10, 20))));
        assert_eq!(names(&conf), ["mine", GROUP]);
        assert!(!apply(&mut conf, ID, "RustWeather", Some((10, 20))), "unchanged");
        assert!(apply(&mut conf, ID, "RustWeather", Some((11, 20))), "moved");
        assert_eq!(names(&conf), ["mine", GROUP], "listed once");
        let out = render(&conf).unwrap();
        assert!(out.contains("title=a\\d+ b\n"), "the backslash stays: {out}");
        assert!(apply(&mut conf, ID, "RustWeather", None));
        assert_eq!(names(&conf), ["mine"]);
        assert!(conf.section(Some(GROUP)).is_none());
        assert!(conf.section(Some("mine")).is_some());
        assert!(!apply(&mut conf, ID, "RustWeather", None), "nothing to take out");
    }

    #[test]
    fn an_old_file_keeps_rules_and_count() {
        let mut conf = parse("[General]\ncount=1\nrules=1\n\n[1]\nwmclass=foo\n").unwrap();
        assert!(apply(&mut conf, ID, "RustWeather", Some((0, 0))));
        let g = conf.section(Some("General")).unwrap();
        assert_eq!(g.get("rules"), Some("1,rustweather-main"));
        assert_eq!(g.get("count"), Some("2"));
        assert!(!g.contains_key("Order"));
    }

    #[test]
    fn update_backs_up_once_and_writes_only_changes() {
        let dir = std::env::temp_dir().join(format!("rw-kwin-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kwinrulesrc");
        assert!(
            !update(&path, ID, "RustWeather", None).unwrap(),
            "no file, nothing to remove"
        );
        assert!(!path.exists());
        std::fs::write(&path, "[General]\nOrder=mine\n\n[mine]\nwmclass=foo\n").unwrap();
        assert!(update(&path, ID, "RustWeather", Some((5, 6))).unwrap());
        let backup = dir.join("kwinrulesrc.rustweather-backup");
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "[General]\nOrder=mine\n\n[mine]\nwmclass=foo\n"
        );
        assert!(!update(&path, ID, "RustWeather", Some((5, 6))).unwrap());
        assert!(update(&path, ID, "RustWeather", Some((7, 6))).unwrap());
        assert!(std::fs::read_to_string(&path).unwrap().contains("position=7,6"));
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "[General]\nOrder=mine\n\n[mine]\nwmclass=foo\n",
            "the first copy stays"
        );
        assert!(!dir.join("kwinrulesrc.rustweather-tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
