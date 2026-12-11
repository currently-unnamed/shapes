//! The app's own preferences — the first and only one being the theme.
//!
//! A diagram's file holds the diagram; a preference is the reader's, so it lives with the
//! reader: `$XDG_CONFIG_HOME/shapes/config.json`, or `~/.config/shapes/config.json`.
//! (The app was called vim-shapes once, and kept its file in a folder of that name: a file
//! still there is read until one is written under the new name, so nobody's theme is lost
//! to the rename.)
//! JSON, one object, so it can be read and written by hand as the diagram files can. Missing
//! or unreadable, it is as if it said nothing.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// `dark`, `light`, or `auto` (the terminal's own hint, then dark).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// `lines` or `braille`: how the diagram is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<String>,
}

/// Where the file lives, from the environment; `None` when there is no home to put it in.
pub fn path() -> Option<PathBuf> {
    let dir = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(dir.join("shapes").join("config.json"))
}

/// The folder the file was kept in when the app was called vim-shapes.
const FORMER_NAME: &str = "vim-shapes";

/// Where the file was under the app's former name, given where it is now.
fn former(now: &std::path::Path) -> Option<PathBuf> {
    Some(now.parent()?.parent()?.join(FORMER_NAME).join(now.file_name()?))
}

pub fn load() -> Config {
    path().map(|p| load_from(&p)).unwrap_or_default()
}

pub fn load_from(p: &std::path::Path) -> Config {
    // The file under the present name; failing that, the one left under the former name.
    // A save reads through here too, so the first save carries the old settings across.
    std::fs::read_to_string(p)
        .ok()
        .or_else(|| std::fs::read_to_string(former(p)?).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Write the whole file — read, changed, written — so a field added later survives a save.
pub fn save(change: impl FnOnce(&mut Config)) -> Result<(), String> {
    let p = path().ok_or("no home directory to keep a config file in")?;
    save_to(&p, change)
}

pub fn save_to(p: &std::path::Path, change: impl FnOnce(&mut Config)) -> Result<(), String> {
    let mut c = load_from(p);
    change(&mut c);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?;
    std::fs::write(p, text + "\n").map_err(|e| format!("{}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_round_trips_through_its_file_and_a_missing_one_says_nothing() {
        let dir = std::env::temp_dir().join(format!("shapes-config-{}", std::process::id()));
        let p = dir.join("shapes").join("config.json");
        assert_eq!(load_from(&p), Config::default());
        save_to(&p, |c| c.theme = Some("light".into())).unwrap();
        assert_eq!(load_from(&p).theme.as_deref(), Some("light"));
        assert!(std::fs::read_to_string(&p).unwrap().contains("\"theme\": \"light\""));
        save_to(&p, |c| c.theme = None).unwrap();
        assert_eq!(load_from(&p), Config::default(), "cleared, and the file still parses");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_config_left_under_the_former_name_is_read_until_one_is_written_under_the_new() {
        let dir = std::env::temp_dir().join(format!("shapes-config-renamed-{}", std::process::id()));
        let (now, was) = (dir.join("shapes").join("config.json"), dir.join(FORMER_NAME).join("config.json"));
        std::fs::create_dir_all(was.parent().unwrap()).unwrap();
        std::fs::write(&was, r#"{ "theme": "light", "ink": "braille" }"#).unwrap();
        assert_eq!(load_from(&now).theme.as_deref(), Some("light"), "the old file, while there is no new one");
        // The first save carries everything across, and the new file is the one read after.
        save_to(&now, |c| c.ink = Some("lines".into())).unwrap();
        let c = load_from(&now);
        assert_eq!((c.theme.as_deref(), c.ink.as_deref()), (Some("light"), Some("lines")));
        assert!(now.exists());
        std::fs::write(&was, r#"{ "theme": "dark" }"#).unwrap();
        assert_eq!(load_from(&now).theme.as_deref(), Some("light"), "the old one is no longer consulted");
        assert_eq!(std::fs::read_to_string(&was).unwrap(), r#"{ "theme": "dark" }"#, "and never written to");
        std::fs::remove_dir_all(&dir).ok();
    }
}
