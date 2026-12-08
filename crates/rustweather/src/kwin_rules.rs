//! KWin window rules for the card and the small radar. The KDE helper's script only sees a window once KWin shows it,
//! so for a moment the panel listed the card. A rule is applied while KWin sets the window up, before anything sees it.
//! They match the app id and the exact title: Slint creates the card anew on every show under Wayland, and the title is
//! the one thing set from the first moment on each time.
//! The rules live in KWin's `kwinrulesrc` (in KWin's config folder, `kwin_place::config_dir`) only while the helper runs,
//! under their own group names, and leave the user's own rules alone; a copy of the file is kept once before the first
//! change. The file is read and written literally (no quotes, no escapes, as KDE writes it) and replaced atomically.

use std::path::{Path, PathBuf};

use ini::Ini;

use rustweather_core::APP_ID;

/// Group name, window title, description.
const GROUPS: [(&str, &str, &str); 2] = [
    (
        "rustweather-card",
        "RustWeather Card",
        "RustWeather card (added by RustWeather's KDE helper)",
    ),
    (
        "rustweather-radar",
        "RustWeather Radar",
        "RustWeather small radar (added by RustWeather's KDE helper)",
    ),
];

fn file() -> Option<PathBuf> {
    Some(crate::kwin_place::rules::file(&crate::kwin_place::config_dir()))
}

/// KWin 6 keeps the order of the rules under `Order`; older files (and KWin before it rewrote one) use `rules` and `count`.
fn uses_order(conf: &Ini) -> bool {
    conf.get_from(Some("General"), "Order").is_some() || conf.get_from(Some("General"), "rules").is_none()
}

/// The rule names KWin reads, in order.
fn names(conf: &Ini) -> Vec<String> {
    let key = if uses_order(conf) { "Order" } else { "rules" };
    conf.get_from(Some("General"), key)
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn set_names(conf: &mut Ini, names: &[String]) {
    if uses_order(conf) {
        conf.with_section(Some("General")).set("Order", names.join(","));
    } else {
        conf.with_section(Some("General"))
            .set("count", names.len().to_string())
            .set("rules", names.join(","));
    }
}

/// Adds (`on`) or removes the rules in `conf`; true when something changed.
fn apply(conf: &mut Ini, on: bool) -> bool {
    let mut list = names(conf);
    let before = list.clone();
    for (group, title, description) in GROUPS {
        list.retain(|n| n != group);
        conf.delete(Some(group));
        if on {
            list.push(group.to_owned());
            conf.with_section(Some(group))
                .set("Description", description)
                .set("wmclass", APP_ID)
                .set("wmclasscomplete", "false")
                .set("wmclassmatch", "1")
                .set("title", title)
                .set("titlematch", "1")
                .set("skiptaskbar", "true")
                .set("skiptaskbarrule", "2")
                .set("skippager", "true")
                .set("skippagerrule", "2")
                .set("skipswitcher", "true")
                .set("skipswitcherrule", "2")
                .set("above", "true")
                .set("aboverule", "2");
        }
    }
    set_names(conf, &list);
    on || list != before
}

fn backup_once(path: &Path) {
    let copy = path.with_extension("rustweather-backup");
    if path.exists()
        && !copy.exists()
        && let Err(error) = std::fs::copy(path, &copy)
    {
        tracing::warn!(%error, "[KDE helper] No backup of kwinrulesrc");
    }
}

/// Writes the rules in or out of KWin's file; KWin is told to read it again by the caller.
pub fn set(on: bool) -> std::io::Result<bool> {
    let Some(path) = file() else {
        return Ok(false);
    };
    let mut conf = match std::fs::read_to_string(&path) {
        Ok(text) => crate::kwin_place::rules::parse(&text).map_err(|e| std::io::Error::other(e.to_string()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ini::new(),
        Err(e) => return Err(e),
    };
    let present = names(&conf).iter().any(|n| GROUPS.iter().any(|g| g.0 == n));
    if !on && !present {
        return Ok(false);
    }
    backup_once(&path);
    if !apply(&mut conf, on) {
        return Ok(false);
    }
    let tmp = path.with_extension("rustweather-tmp");
    std::fs::write(&tmp, crate::kwin_place::rules::render(&conf)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_kwin_6_wrote_keeps_its_order_key() {
        let mut conf = Ini::load_from_str("[General]\nOrder=abc\n\n[abc]\nDescription=mine\n").unwrap();
        apply(&mut conf, true);
        assert_eq!(
            conf.get_from(Some("General"), "Order"),
            Some("abc,rustweather-card,rustweather-radar")
        );
        assert!(conf.get_from(Some("General"), "rules").is_none());
        apply(&mut conf, false);
        assert_eq!(names(&conf), ["abc"]);
    }

    #[test]
    fn the_rules_come_and_go_without_touching_the_users_own() {
        let mut conf = Ini::load_from_str("[General]\ncount=1\nrules=abc\n\n[abc]\nDescription=mine\n").unwrap();
        apply(&mut conf, true);
        assert_eq!(names(&conf), ["abc", "rustweather-card", "rustweather-radar"]);
        assert_eq!(conf.get_from(Some("General"), "count"), Some("3"));
        assert_eq!(conf.get_from(Some("rustweather-card"), "wmclass"), Some(APP_ID));
        assert_eq!(
            conf.get_from(Some("rustweather-card"), "title"),
            Some("RustWeather Card")
        );
        apply(&mut conf, true);
        assert_eq!(names(&conf).len(), 3, "added once");
        apply(&mut conf, false);
        assert_eq!(names(&conf), ["abc"]);
        assert!(conf.section(Some("rustweather-card")).is_none());
        assert_eq!(conf.get_from(Some("abc"), "Description"), Some("mine"));
    }
}
