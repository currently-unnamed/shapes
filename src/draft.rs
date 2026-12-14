//! Drafts: each file with unsaved work, written to a folder of its own a moment after it
//! changes, so that a crash, a closed terminal or a dropped connection costs seconds and not
//! the afternoon.
//!
//! A draft is never a diagram's file. Only `:w` writes one of those: the home workbench is
//! the shared one, and a save on a timer would put half an edit in front of everyone who
//! opens it. So the folder is beside the config file and not in any workbench — a workbench
//! lists every `.json` under it as a diagram, and is often a folder other people read.
//!
//! One draft is one file's tabs — every tab that came out of it, since they are saved
//! together — and it is there for as long as those tabs differ from the file. It was one
//! draft a session once, every tab of every file in it: saving one file could not take
//! its work out of the draft, and restoring any of it replaced everything open. The tabs
//! no file holds yet are a draft of their own.
//!
//! Beside a session's drafts is its record ([`Record`]): which files it had open, and in
//! which workbench. The drafts are the work; the record is where it was being done, and
//! restoring a draft opens those files again.
//!
//! **Whose a draft is** is a lock, not a number. The session that writes drafts holds a
//! lock on a file beside them for as long as it runs; drafts whose lock can be taken have
//! nobody writing them any more, and are offered back at the next start. A process id
//! would have to be asked of the system, differently on each one, and is handed out again.
//!
//! The lock is on a file of its own, not on a draft: a draft is written by renaming a new
//! file over the old (see [`crate::persistence::write_atomic`]), and a lock goes with the
//! file it was taken on, not with the name. A session's files share its name up to the
//! first dot — `<name>.lock`, `<name>.session`, `<name>.<n>.draft` — and that is how a
//! draft's lock is found.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::Workspace;

/// The envelope's own version — not the diagram's and not the file's (`CURRENT_VERSION`,
/// `WORKSPACE_VERSION`): a draft is not a format anybody keeps, and the workspace inside it
/// is read as a file's is, by the same upgrade and the same checks.
///
/// 2: a draft is one file's tabs. A draft of version 1 — a whole session — is taken apart
/// into those where it is found ([`upgrade`]).
pub const VERSION: u32 = 2;

/// How long a lock file with no draft beside it is left alone. A session makes its lock
/// file and then locks it, and for that instant it looks abandoned; nothing sweeps a file
/// that young.
const SETTLED: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Draft {
    pub version: u32,
    /// When it was written, in seconds since 1970.
    pub written: u64,
    /// The file the tabs belong to. None when no file holds them yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// The tabs were the session's own — opened with it or made in it, not brought in from
    /// a workbench — and `file` is where the session was saved (`App.path`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    /// When the file was last changed on disk as of this draft, in milliseconds since
    /// 1970 — so that a file somebody else has saved since can be said to have changed
    /// before `:w` goes over it. None when it was not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<u64>,
    /// The file's tabs, as the file would hold them. Kept as JSON and not as a
    /// `Workspace`, so that reading it back goes by `persistence::from_value` and nowhere
    /// else.
    pub workspace: serde_json::Value,
}

impl Draft {
    /// A draft of one file's tabs as they stand now.
    pub fn of(ws: &Workspace, file: Option<PathBuf>, own: bool) -> Draft {
        Draft {
            version: VERSION,
            written: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            stamp: file.as_deref().and_then(changed),
            file,
            own,
            workspace: serde_json::to_value(ws).unwrap_or_default(),
        }
    }

    /// Whether the file is not on disk as it was when the draft was written — changed
    /// since, or gone. Restoring the draft and saving would go over it.
    pub fn stale(&self) -> bool {
        self.file.as_deref().is_some_and(|file| changed(file) != self.stamp)
    }

    /// How many tabs it holds.
    pub fn tabs(&self) -> usize {
        self.workspace.get("tabs").and_then(|t| t.as_array()).map_or(1, Vec::len)
    }

    /// What its first tab is called: all there is to call a draft with no file.
    pub fn first_tab(&self) -> String {
        self.workspace.get("tabs").and_then(|t| t.get(0)).and_then(|t| t.get("name")).and_then(|n| n.as_str()).unwrap_or_default().to_string()
    }

    /// How long ago it was written, in words: "3 minutes ago".
    pub fn age(&self) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        ago(now.saturating_sub(self.written))
    }
}

/// Where a session was working: the files it had open, in the order of their tabs, and
/// the workbench. Written beside its drafts and kept only while it has one.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Record {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench: Option<PathBuf>,
    #[serde(default)]
    pub files: Vec<PathBuf>,
}

/// A span of seconds, in the largest unit that fits.
fn ago(secs: u64) -> String {
    let (n, unit) = match secs {
        0..60 => return "less than a minute ago".to_string(),
        60..3600 => (secs / 60, "minute"),
        3600..86400 => (secs / 3600, "hour"),
        _ => (secs / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// When a file was last changed, in milliseconds since 1970; `None` when it is not there.
fn changed(file: &Path) -> Option<u64> {
    let at = std::fs::metadata(file).ok()?.modified().ok()?;
    Some(at.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// The folder drafts are kept in: beside the config file.
pub fn folder() -> Option<PathBuf> {
    Some(crate::config::path()?.parent()?.join("drafts"))
}

/// The session a file in the drafts folder is of: its name up to the first dot.
fn session_of(file: &Path) -> Option<String> {
    Some(file.file_name()?.to_str()?.split('.').next()?.to_string())
}

/// A session's file of another sort beside `file`: its lock, its record.
fn beside(file: &Path, ext: &str) -> PathBuf {
    file.with_file_name(format!("{}.{ext}", session_of(file).unwrap_or_default()))
}

/// A running session's hold on its drafts: the lock, and the name they are written under.
/// Dropped — a quit, however it comes about short of the process dying — the lock file
/// goes and the lock with it; the drafts stay unless they were removed first.
pub struct Session {
    dir: PathBuf,
    name: String,
    lock: PathBuf,
    /// How many drafts have been named: the next is one more, so a name is never used
    /// for a second file.
    named: std::cell::Cell<usize>,
    /// Held, never read: the lock lasts as long as the file is open.
    _held: File,
}

impl Session {
    /// Take a name in `dir` and lock it. The name is the process and the instant, so two
    /// sessions started together, or one after another under a process id used before,
    /// never share one.
    pub fn begin(dir: &Path) -> std::io::Result<Session> {
        std::fs::create_dir_all(dir)?;
        // A draft is the diagrams themselves: the folder is the user's alone to read.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let name = format!("{}-{at}", std::process::id());
        let lock = dir.join(format!("{name}.lock"));
        let held = File::create(&lock)?;
        held.try_lock().map_err(|_| std::io::Error::other("the draft's lock is already held"))?;
        Ok(Session { dir: dir.to_path_buf(), name, lock, named: Default::default(), _held: held })
    }

    /// Where one more file's draft is to be written.
    pub fn fresh(&self) -> PathBuf {
        self.named.set(self.named.get() + 1);
        self.dir.join(format!("{}.{}.draft", self.name, self.named.get()))
    }

    pub fn write(&self, at: &Path, draft: &Draft) -> std::io::Result<()> {
        let json = serde_json::to_string(draft).map_err(std::io::Error::other)?;
        crate::persistence::write_atomic(at, json.as_bytes())
    }

    /// Write the session's record, or with none take it away.
    pub fn record(&self, record: Option<&Record>) -> std::io::Result<()> {
        let at = self.dir.join(format!("{}.session", self.name));
        match record {
            Some(record) => crate::persistence::write_atomic(&at, serde_json::to_string(record).map_err(std::io::Error::other)?.as_bytes()),
            None => {
                std::fs::remove_file(at).ok();
                Ok(())
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        std::fs::remove_file(&self.lock).ok();
    }
}

/// Take one of a running session's own drafts away: its file is saved, or its work was
/// thrown away by choice. The lock and the record are the session's to keep.
pub fn remove(draft: &Path) {
    std::fs::remove_file(draft).ok();
}

/// The drafts in `dir` that no running session is writing, newest first, each with the file
/// it is in. A draft that does not read — cut short, or from a build newer than this — is
/// left where it is and not listed: it is not this build's to throw away.
pub fn orphans(dir: &Path) -> Vec<(PathBuf, Draft)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    let is = |file: &Path, ext: &str| file.extension().is_some_and(|e| e == ext);
    let mut found: Vec<(PathBuf, Draft)> = Vec::new();
    let mut at = 0;
    while at < files.len() {
        let file = files[at].clone();
        at += 1;
        if !is(&file, "draft") || held(&beside(&file, "lock")) {
            continue;
        }
        let Some(value) = std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok()) else { continue };
        if value.get("version").and_then(|v| v.as_u64()) == Some(1) {
            // A session's draft from before they were a file each: its parts are read in
            // their turn.
            files.extend(upgrade(&file, &value));
            continue;
        }
        if let Some(draft) = serde_json::from_value::<Draft>(value).ok().filter(|d| d.version <= VERSION) {
            found.push((file, draft));
        }
    }
    // What a session that died leaves with no draft to its name: its lock, its record.
    let drafted = |file: &Path| files.iter().any(|f| is(f, "draft") && f.exists() && session_of(f) == session_of(file));
    for file in files.iter().filter(|f| (is(f, "lock") || is(f, "session")) && !drafted(f)) {
        let lock = beside(file, "lock");
        if !lock.exists() || (settled(&lock) && !held(&lock)) {
            std::fs::remove_file(file).ok();
        }
    }
    found.sort_by(|a, b| b.1.written.cmp(&a.1.written).then_with(|| a.0.cmp(&b.0)));
    found
}

/// A session's draft of version 1 — every tab of every file, with the file each belonged
/// to listed beside them — written again as a draft a file and a record, and the old one
/// removed once every part is on disk. The files written, to be read.
fn upgrade(file: &Path, old: &serde_json::Value) -> Vec<PathBuf> {
    let none = Vec::new();
    let path = |v: &serde_json::Value| v.as_str().map(PathBuf::from);
    let tabs = old.pointer("/workspace/tabs").and_then(|t| t.as_array()).unwrap_or(&none);
    let sources = old.get("sources").and_then(|s| s.as_array()).unwrap_or(&none);
    let own = old.get("path").and_then(path);
    let mut parts: Vec<(Option<PathBuf>, Vec<serde_json::Value>)> = Vec::new();
    for (i, tab) in tabs.iter().enumerate() {
        let source = sources.get(i).and_then(path);
        match parts.iter_mut().find(|(s, _)| *s == source) {
            Some((_, tabs)) => tabs.push(tab.clone()),
            None => parts.push((source, vec![tab.clone()])),
        }
    }
    let name = session_of(file).unwrap_or_default();
    let mut written = Vec::new();
    let mut record = Record { version: VERSION, workbench: old.get("workbench").and_then(path), files: Vec::new() };
    for (n, (source, tabs)) in parts.into_iter().enumerate() {
        let mut workspace = old.get("workspace").cloned().unwrap_or_default();
        workspace["tabs"] = serde_json::Value::Array(tabs);
        workspace["current"] = 0.into();
        let belongs = source.clone().or_else(|| own.clone());
        let stamp = belongs.as_ref().and_then(|f| old.pointer("/stamps").and_then(|s| s.get(f.to_string_lossy().as_ref())).and_then(|at| at.as_u64()));
        record.files.extend(belongs.clone());
        let draft = Draft { version: VERSION, written: old.get("written").and_then(|w| w.as_u64()).unwrap_or(0), file: belongs, own: source.is_none(), stamp, workspace };
        let at = file.with_file_name(format!("{name}.{}.draft", n + 1));
        let Ok(json) = serde_json::to_string(&draft) else { return Vec::new() };
        if crate::persistence::write_atomic(&at, json.as_bytes()).is_err() {
            return Vec::new();
        }
        written.push(at);
    }
    if let Ok(json) = serde_json::to_string(&record) {
        crate::persistence::write_atomic(&beside(file, "session"), json.as_bytes()).ok();
    }
    std::fs::remove_file(file).ok();
    written
}

/// Remove a draft nobody is writing — and, when it was the last of its session, the lock
/// file and the record left beside it.
pub fn delete(draft: &Path) {
    std::fs::remove_file(draft).ok();
    let more = draft.parent().and_then(|dir| std::fs::read_dir(dir).ok()).is_some_and(|entries| {
        entries.flatten().map(|e| e.path()).any(|f| f.extension().is_some_and(|e| e == "draft") && session_of(&f) == session_of(draft))
    });
    if !more && !held(&beside(draft, "lock")) {
        std::fs::remove_file(beside(draft, "lock")).ok();
        std::fs::remove_file(beside(draft, "session")).ok();
    }
}

/// The record of the session a draft is of, taken: read, and removed. It says where the
/// work was being done, and is acted on once.
pub fn take_record(draft: &Path) -> Option<Record> {
    let at = beside(draft, "session");
    let record = std::fs::read_to_string(&at).ok().and_then(|text| serde_json::from_str::<Record>(&text).ok());
    std::fs::remove_file(at).ok();
    record
}

/// Whether a running session holds this lock. A lock file that is not there is not held.
fn held(lock: &Path) -> bool {
    // Opened to write, never made: taking an exclusive lock wants a file open for writing,
    // and making one here would leave a lock file for every draft looked at.
    let Ok(file) = std::fs::OpenOptions::new().write(true).open(lock) else { return false };
    // Taken and let go at once, as the file closes: this only asks.
    file.try_lock().is_err()
}

fn settled(file: &Path) -> bool {
    std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age >= SETTLED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shapes-draft-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        d
    }

    fn some() -> Draft {
        Draft::of(&Workspace::new(), None, true)
    }

    fn files(found: Vec<(PathBuf, Draft)>) -> Vec<PathBuf> {
        found.into_iter().map(|(file, _)| file).collect()
    }

    #[test]
    fn a_draft_is_nobodys_only_once_the_session_that_wrote_it_is_gone() {
        let d = dir("owned");
        let session = Session::begin(&d).unwrap();
        let (one, two) = (session.fresh(), session.fresh());
        assert_ne!(one, two, "a draft a file");
        session.write(&one, &some()).unwrap();
        session.write(&two, &some()).unwrap();
        assert!(orphans(&d).is_empty(), "the session writing them is still running");
        // What a crash leaves: a draft, and a lock file that nobody holds any more.
        let crashed = d.join("1-1.1.draft");
        std::fs::copy(&one, &crashed).unwrap();
        std::fs::write(d.join("1-1.lock"), "").unwrap();
        std::fs::write(d.join("1-1.session"), serde_json::to_string(&Record { version: VERSION, workbench: None, files: vec![PathBuf::from("/a.json")] }).unwrap()).unwrap();
        assert_eq!(files(orphans(&d)), vec![crashed.clone()], "a lock file is not a lock");
        assert_eq!(take_record(&crashed).map(|r| r.files), Some(vec![PathBuf::from("/a.json")]));
        assert_eq!(take_record(&crashed), None, "taken once");
        delete(&crashed);
        assert!(!crashed.exists() && !d.join("1-1.lock").exists(), "and deleting the last of them takes the lock file too");
        // The session ends without removing its drafts: now they are nobody's.
        drop(session);
        assert_eq!(files(orphans(&d)), vec![one.clone(), two.clone()]);
        delete(&one);
        assert_eq!(files(orphans(&d)), vec![two]);
    }

    #[test]
    fn a_clean_end_leaves_nothing_behind_and_a_removed_draft_is_not_offered() {
        let d = dir("clean");
        let session = Session::begin(&d).unwrap();
        let at = session.fresh();
        session.write(&at, &some()).unwrap();
        session.record(Some(&Record::default())).unwrap();
        assert!(at.exists());
        remove(&at);
        session.record(None).unwrap();
        drop(session);
        assert!(orphans(&d).is_empty());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "neither the draft, nor the record, nor the lock is left");
    }

    #[test]
    fn a_draft_that_does_not_read_is_left_alone_and_not_offered() {
        let d = dir("unread");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("7-7.1.draft"), "{ cut sho").unwrap();
        let mut newer = some();
        newer.version = VERSION + 1;
        std::fs::write(d.join("8-8.1.draft"), serde_json::to_string(&newer).unwrap()).unwrap();
        assert!(orphans(&d).is_empty());
        assert!(d.join("7-7.1.draft").exists() && d.join("8-8.1.draft").exists(), "not this build's to throw away");
    }

    #[test]
    fn a_sessions_draft_from_before_is_taken_apart_into_a_draft_a_file() {
        let d = dir("upgrade");
        std::fs::create_dir_all(&d).unwrap();
        let tab = |name: &str| serde_json::json!({ "name": name, "layers": [] });
        let old = serde_json::json!({
            "version": 1,
            "written": 7,
            "path": "/own.json",
            "workbench": "/bench",
            "sources": ["/bench/a.json", null, "/bench/a.json"],
            "stamps": { "/bench/a.json": 5 },
            "workspace": { "version": 3, "current": 2, "tabs": [tab("one"), tab("loose"), tab("two")] },
        });
        std::fs::write(d.join("9-9.draft"), old.to_string()).unwrap();
        let found = orphans(&d);
        assert!(!d.join("9-9.draft").exists(), "written again, and the old one gone");
        let said: Vec<_> = found.iter().map(|(_, draft)| (draft.file.clone(), draft.own, draft.tabs(), draft.first_tab(), draft.stamp, draft.written)).collect();
        assert_eq!(
            said,
            vec![(Some(PathBuf::from("/bench/a.json")), false, 2, "one".to_string(), Some(5), 7), (Some(PathBuf::from("/own.json")), true, 1, "loose".to_string(), None, 7)]
        );
        assert_eq!(take_record(&found[0].0), Some(Record { version: VERSION, workbench: Some("/bench".into()), files: vec!["/bench/a.json".into(), "/own.json".into()] }));
    }

    #[test]
    fn a_file_saved_after_the_draft_was_written_is_said_to_have_changed() {
        let d = dir("stale");
        std::fs::create_dir_all(&d).unwrap();
        let (kept, moved, gone) = (d.join("kept.json"), d.join("moved.json"), d.join("gone.json"));
        for f in [&kept, &moved, &gone] {
            std::fs::write(f, "{}").unwrap();
        }
        let drafts: Vec<Draft> = [&kept, &moved, &gone].iter().map(|f| Draft::of(&Workspace::new(), Some((*f).clone()), false)).collect();
        assert!(drafts.iter().all(|d| !d.stale()), "as they were written, nothing has changed");
        let later = SystemTime::now() + Duration::from_secs(5);
        File::options().write(true).open(&moved).unwrap().set_modified(later).unwrap();
        std::fs::remove_file(&gone).unwrap();
        assert_eq!(drafts.iter().map(Draft::stale).collect::<Vec<_>>(), [false, true, true]);
        assert!(!some().stale(), "and tabs with no file have none to have changed");
    }

    #[test]
    fn an_age_is_said_in_the_largest_unit_that_fits() {
        assert_eq!(ago(12), "less than a minute ago");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(59 * 60), "59 minutes ago");
        assert_eq!(ago(2 * 3600 + 5), "2 hours ago");
        assert_eq!(ago(3 * 86400), "3 days ago");
    }
}
