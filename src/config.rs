//! The app's own preferences — the theme, the ink, the ink's glyphs — and what it remembers
//! between runs: the workbenches opened, and what was left open in each.
//!
//! A diagram's file holds the diagram; a preference is the reader's, so it lives with the
//! reader: `$XDG_CONFIG_HOME/shapes/config.json`, or `~/.config/shapes/config.json`, or — on
//! Windows, where a stock PowerShell or cmd sets neither — `%APPDATA%\shapes\config.json`.
//! (The app was called vim-shapes once, and kept its file in a folder of that name: a file
//! still there is read until one is written under the new name, so nobody's theme is lost
//! to the rename.)
//! JSON, one object, so it can be read and written by hand as the diagram files can. Missing
//! or unreadable, it is as if it said nothing.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// `dark`, `light`, or `auto` (the terminal's own hint, then dark).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// `lines` or `braille`: how the diagram is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<String>,
    /// `basic`, `rich`, or `auto` (what the terminal is known to draw): which characters the
    /// line ink may use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyphs: Option<String>,
    /// Every architecture workbench folder ever opened, most recently opened first — a
    /// person may keep a personal one and a team one, so this is a list, not a single "the"
    /// workbench. Each as its canonical path: a `.` would mean a different folder every time
    /// the app was started somewhere else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workbenches: Vec<String>,
    /// The workbenches the app works in, each by a name: the first is the home workbench —
    /// the folder the app opens to when it is started with nothing named — and the rest
    /// are switched to by name. Each path canonical,
    /// as the list above keeps them. Asked for at startup until there is a home (`ui::prefs`).
    /// Home is the first and not a field of its own: a field could name one not on the list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<Named>,
    /// The home workbench, as it was kept while there were two and only two: read, so that
    /// a config written then opens as it did ([`Config::named_workbenches`]), and never
    /// written again once the list above is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_workbench: Option<String>,
    /// The personal workbench, kept the same way then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_workbench: Option<String>,
    /// Which diagrams, under a workbench, were still open as tabs the last time the app
    /// quit — keyed by that workbench's own canonical path, so opening it again (by
    /// `:workbench <path>`, or picking it off the start dialog — always an explicit choice,
    /// never on its own) can pick back up. One entry per workbench ever quit out of with
    /// something open; a workbench quit out of with nothing open has none. Sorted by key, so
    /// the file reads the same whatever order the workbenches were visited in.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sessions: BTreeMap<String, WorkbenchSession>,
    /// How wide the workbench's panel is, in cells: set by dragging its right edge. Absent
    /// until it has been dragged, and the panel is then its default width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench_width: Option<u16>,
    /// How much of the screen's width the markdown pane has, in hundredths: set by
    /// dragging its left edge. Absent until it has been dragged, and the pane is then a
    /// third. A share and not a width, so that it is a third on any terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_share: Option<u16>,
    /// Whether the toolbox is shown down the left of the diagram: set by `:toolbox`.
    /// Absent until it has been turned off or on, and it is then shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolbox: Option<bool>,
    /// Whether the workbench's panel lists the diagrams as files, in their folders: set
    /// by `v` in the panel. Absent until it has been set, and they are then listed as
    /// files; `false`, they are filed by where each is in being reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench_files: Option<bool>,
    /// Whether every shape's details are written under it — its schema's marker, its
    /// status, its references: set by `:details`. Absent until it has been turned on or
    /// off, and they are then written only under the shape the pointer is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<bool>,
    /// Whether the app asks, now and then, what the newest release is: set by `:updates`.
    /// Absent until it has been turned off or on, and it then asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_updates: Option<bool>,
    /// When the newest release was last found, in seconds since 1970: an app started many
    /// times a day asks once (`update::FRESH`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_checked: Option<u64>,
    /// The newest release, as it was then found: said at the next start without asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_latest: Option<String>,
}

/// A workbench the app works in: what it is called, and its folder.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Named {
    /// One word, and no two the same: it is typed after `:switch`.
    pub name: String,
    pub path: String,
}

/// What the home workbench is called where nothing has named it: in a config written while
/// there were two, and where only the environment says where it is.
pub const HOME: &str = "home";

/// What the personal workbench was called while it was one of two, and the name the
/// environment's `PERSONAL_WORKBENCH` is the folder of.
pub const PERSONAL: &str = "personal";

/// What was left open in one workbench, at the last quit.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct WorkbenchSession {
    /// Every diagram file that was a tab, under this workbench, in the order first opened —
    /// a file of several tabs appears once, not once a tab, since opening it again (like
    /// picking its row in the workbench) brings every one of its tabs back with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<String>,
    /// Which of `tabs` was the one in front, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

/// How many recent workbenches the config remembers — enough to keep a personal one and a
/// few team ones in reach without the list becoming its own thing to manage.
const MAX_WORKBENCHES: usize = 10;

impl Config {
    /// The workbenches by name, home first: the list, or — in a config written while there
    /// were two — those two under the names they had. The one place the old keys are read.
    pub fn named_workbenches(&self) -> Vec<Named> {
        if !self.named.is_empty() {
            return self.named.clone();
        }
        let was = |name: &str, path: &Option<String>| path.clone().filter(|p| !p.trim().is_empty()).map(|path| Named { name: name.into(), path });
        // Personal with no home was half an answer then, and the dialog asked again: it
        // is still not a home.
        match was(HOME, &self.home_workbench) {
            Some(home) => std::iter::once(home).chain(was(PERSONAL, &self.personal_workbench)).collect(),
            None => Vec::new(),
        }
    }

    /// Move `path` to the front of the remembered workbenches — once only, and capped so the
    /// list stays a "recent" one rather than growing forever.
    fn touch_workbench(&mut self, path: String) {
        self.workbenches.retain(|p| p != &path);
        self.workbenches.insert(0, path);
        self.workbenches.truncate(MAX_WORKBENCHES);
    }

    /// `tabs` empty removes `key` outright rather than storing an empty session — quitting
    /// with nothing open from this workbench is the state to remember, not a reason to keep
    /// whatever an earlier quit left behind.
    fn set_workbench_session(&mut self, key: String, tabs: Vec<String>, current: Option<String>) {
        if tabs.is_empty() {
            self.sessions.remove(&key);
        } else {
            self.sessions.insert(key, WorkbenchSession { tabs, current });
        }
    }
}

/// Record a workbench as just opened — read, changed, written, like every other change to
/// the file — and give back the list as it now stands, most recent first, so whoever shows
/// that list need not read the file again to learn what this did to it.
pub fn touch_workbench(path: &Path) -> Result<Vec<String>, String> {
    let path = path.to_string_lossy().to_string();
    let mut now = Vec::new();
    save(|c| {
        c.touch_workbench(path);
        now = c.workbenches.clone();
    })?;
    Ok(now)
}

/// The environment variable that says where the home workbench is for one shell, one machine or one
/// container, over whatever the config file says: a team's launcher or a dotfile can point
/// everyone at the same folder without writing to anybody's config. Set and empty is unset.
pub const HOME_WORKBENCH: &str = "HOME_WORKBENCH";

/// The same for the workbench named `personal`: its folder, or — with none of that name —
/// one more workbench, of that name.
pub const PERSONAL_WORKBENCH: &str = "PERSONAL_WORKBENCH";

/// Set the workbenches, home first. The two keys they were kept under while there were
/// two are taken out: the list says both.
pub fn set_workbenches(named: Vec<Named>) -> Result<(), String> {
    save(move |c| {
        c.named = named;
        (c.home_workbench, c.personal_workbench) = (None, None);
    })
}

/// Record which diagrams, under `root`, were left open at quit.
pub fn save_workbench_session(root: &Path, tabs: Vec<String>, current: Option<String>) -> Result<(), String> {
    let key = root.to_string_lossy().to_string();
    save(move |c| c.set_workbench_session(key, tabs, current))
}

/// What was left open in `root` at the last quit, if anything was.
pub fn workbench_session(root: &Path) -> Option<WorkbenchSession> {
    load().sessions.get(root.to_string_lossy().as_ref()).cloned()
}

/// Where the file lives, from the environment; `None` when there is no home to put it in.
pub fn path() -> Option<PathBuf> {
    resolve_path(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"), std::env::var_os("APPDATA"))
}

/// [`path`]'s precedence, taken as arguments so it can be tested without touching the real
/// environment — the three variables it reads are the whole process's, and tests run side
/// by side.
fn resolve_path(xdg: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>, appdata: Option<std::ffi::OsString>) -> Option<PathBuf> {
    if let Some(d) = xdg.filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d).join("shapes").join("config.json"));
    }
    if let Some(h) = home.filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(h).join(".config").join("shapes").join("config.json"));
    }
    // Neither is set by a stock PowerShell or cmd; %APPDATA% is Windows' own answer, and a
    // Windows app does not nest under a ".config" folder the way XDG has it.
    let appdata = appdata.filter(|a| !a.is_empty())?;
    Some(PathBuf::from(appdata).join("shapes").join("config.json"))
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
    // Whole or not at all, as a diagram is saved: a config file cut short reads as no config,
    // and that is every workbench forgotten.
    crate::persistence::write_atomic(p, (text + "\n").as_bytes()).map_err(|e| format!("{}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_falls_back_from_xdg_to_home_to_appdata_for_a_windows_shell_with_no_home() {
        let some = |s: &str| Some(std::ffi::OsString::from(s));
        assert_eq!(resolve_path(some("/x"), some("/h"), some("/a")), Some(PathBuf::from("/x/shapes/config.json")), "XDG_CONFIG_HOME wins when set");
        assert_eq!(resolve_path(None, some("/h"), some("/a")), Some(PathBuf::from("/h/.config/shapes/config.json")), "HOME next");
        assert_eq!(
            resolve_path(None, None, some(r"C:\Users\a\AppData\Roaming")),
            Some(PathBuf::from(r"C:\Users\a\AppData\Roaming").join("shapes").join("config.json")),
            "a stock PowerShell or cmd sets neither XDG_CONFIG_HOME nor HOME, so %APPDATA% is what is left"
        );
        assert_eq!(resolve_path(None, None, None), None, "nowhere to put it");
        assert_eq!(resolve_path(some(""), some(""), some("")), None, "set and empty is the same as unset");
    }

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
    fn the_named_workbenches_round_trip_home_first_and_unset_is_no_key_at_all() {
        let dir = std::env::temp_dir().join(format!("shapes-config-home-{}", std::process::id()));
        let p = dir.join("shapes").join("config.json");
        let named = |pairs: &[(&str, &str)]| pairs.iter().map(|(name, path)| Named { name: (*name).into(), path: (*path).into() }).collect::<Vec<_>>();
        let three = named(&[("main", "/team"), ("personal", "/mine"), ("reference", "/reference")]);
        save_to(&p, |c| c.named = three.clone()).unwrap();
        assert_eq!(load_from(&p).named_workbenches(), three, "in the order they were set: the first is home");
        save_to(&p, |c| c.named.clear()).unwrap();
        assert!(!std::fs::read_to_string(&p).unwrap().contains("named"));
        // A config written before there were any opens as it did: none is set.
        std::fs::write(&p, r#"{ "workbenches": ["/team"] }"#).unwrap();
        assert!(load_from(&p).named_workbenches().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_config_written_while_there_were_two_workbenches_opens_as_it_did_and_is_rewritten_as_a_list() {
        let dir = std::env::temp_dir().join(format!("shapes-config-pair-{}", std::process::id()));
        let p = dir.join("shapes").join("config.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, r#"{ "home_workbench": "/team", "personal_workbench": "/mine", "theme": "light" }"#).unwrap();
        let two = load_from(&p).named_workbenches();
        assert_eq!(two, [Named { name: "home".into(), path: "/team".into() }, Named { name: "personal".into(), path: "/mine".into() }]);
        // Personal alone was never enough to open on, and is not a home now.
        let alone: Config = serde_json::from_str(r#"{ "personal_workbench": "/mine" }"#).unwrap();
        assert!(alone.named_workbenches().is_empty());
        // Set, the list is what is kept: the two keys are gone and nothing else is.
        save_to(&p, |c| {
            c.named = two.clone();
            (c.home_workbench, c.personal_workbench) = (None, None);
        })
        .unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("_workbench") && text.contains("\"named\""), "{text}");
        assert_eq!((load_from(&p).named_workbenches(), load_from(&p).theme.as_deref()), (two, Some("light")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn touching_a_workbench_moves_it_to_the_front_once_only_and_capped() {
        let mut c = Config::default();
        c.touch_workbench("/a".into());
        c.touch_workbench("/b".into());
        c.touch_workbench("/c".into());
        assert_eq!(c.workbenches, vec!["/c", "/b", "/a"]);
        c.touch_workbench("/a".into());
        assert_eq!(c.workbenches, vec!["/a", "/c", "/b"], "touching it again moves it to the front instead of listing it twice");
        for i in 0..MAX_WORKBENCHES + 5 {
            c.touch_workbench(format!("/many/{i}"));
        }
        assert_eq!(c.workbenches.len(), MAX_WORKBENCHES, "the list stays a \"recent\" one");
    }

    #[test]
    fn a_workbench_session_round_trips_through_its_file_and_an_empty_one_removes_it() {
        let dir = std::env::temp_dir().join(format!("shapes-config-session-{}", std::process::id()));
        let p = dir.join("shapes").join("config.json");
        save_to(&p, |c| c.set_workbench_session("/wb".into(), vec!["/wb/a.json".into(), "/wb/b.json".into()], Some("/wb/b.json".into()))).unwrap();
        let session = load_from(&p).sessions.get("/wb").cloned().expect("saved");
        assert_eq!(session.tabs, vec!["/wb/a.json", "/wb/b.json"]);
        assert_eq!(session.current.as_deref(), Some("/wb/b.json"));
        save_to(&p, |c| c.set_workbench_session("/wb".into(), Vec::new(), None)).unwrap();
        assert!(!load_from(&p).sessions.contains_key("/wb"), "quitting with nothing open removes the entry rather than storing an empty one");
        assert_eq!(load_from(&p), Config::default(), "and a config that remembers nothing says nothing");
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
