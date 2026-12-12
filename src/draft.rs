//! Drafts: the session, written to a folder of its own a moment after it changes, so that a
//! crash, a closed terminal or a dropped connection costs seconds and not the afternoon.
//!
//! A draft is never a diagram's file. Only `:w` writes one of those: the home workbench is
//! the shared one, and a save on a timer would put half an edit in front of everyone who
//! opens it. So the folder is beside the config file and not in any workbench — a workbench
//! lists every `.json` under it as a diagram, and is often a folder other people read.
//!
//! One draft is one running session, whole: every tab, and which file each belongs to. Not
//! one a file, because unsaved work is the session's — a tab may have no file yet, and the
//! tabs of one file are saved together.
//!
//! **Whose a draft is** is a lock, not a number. The session that writes a draft holds a
//! lock on a file beside it for as long as it runs; a draft whose lock can be taken has
//! nobody writing it any more, and is offered back at the next start. A process id would
//! have to be asked of the system, differently on each one, and is handed out again.
//!
//! The lock is on a second file, not on the draft: the draft is written by renaming a new
//! file over the old (see [`crate::persistence::write_atomic`]), and a lock goes with the
//! file it was taken on, not with the name.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::Workspace;

/// The envelope's own version — not the diagram's and not the file's (`CURRENT_VERSION`,
/// `WORKSPACE_VERSION`): a draft is not a format anybody keeps, and the workspace inside it
/// is read as a file's is, by the same upgrade and the same checks.
pub const VERSION: u32 = 1;

/// How long a lock file with no draft beside it is left alone. A session makes its lock
/// file and then locks it, and for that instant it looks abandoned; nothing sweeps a file
/// that young.
const SETTLED: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Draft {
    pub version: u32,
    /// When it was written, in seconds since 1970.
    pub written: u64,
    /// The session's own file, as `App.path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// The workbench the session was in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench: Option<PathBuf>,
    /// For each tab, in order, the workbench file it was opened from.
    #[serde(default)]
    pub sources: Vec<Option<PathBuf>>,
    /// Every file the session's tabs belong to, and when each was last changed on disk as
    /// of this draft, in milliseconds since 1970 — so that a file somebody else has saved
    /// since can be said to have changed before `:w` goes over it. Sorted, as everything
    /// map-shaped the app writes is.
    #[serde(default)]
    pub stamps: BTreeMap<String, u64>,
    /// The workspace, as its file would hold it. Kept as JSON and not as a `Workspace`, so
    /// that reading it back goes by `persistence::from_value` and nowhere else.
    pub workspace: serde_json::Value,
}

impl Draft {
    /// A draft of a session as it stands now.
    pub fn of(ws: &Workspace, path: Option<PathBuf>, workbench: Option<PathBuf>, sources: Vec<Option<PathBuf>>) -> Draft {
        let mut stamps = BTreeMap::new();
        for file in sources.iter().flatten().chain(path.iter()) {
            if let Some(at) = changed(file) {
                stamps.insert(file.to_string_lossy().to_string(), at);
            }
        }
        Draft {
            version: VERSION,
            written: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            path,
            workbench,
            sources,
            stamps,
            workspace: serde_json::to_value(ws).unwrap_or_default(),
        }
    }

    /// The files that are not on disk as they were when the draft was written — changed
    /// since, or gone — by name. Restoring the draft and saving would go over each.
    pub fn stale(&self) -> Vec<String> {
        self.stamps
            .iter()
            .filter(|(file, at)| changed(Path::new(file)) != Some(**at))
            .map(|(file, _)| Path::new(file).file_name().map_or_else(|| file.clone(), |n| n.to_string_lossy().to_string()))
            .collect()
    }

    /// How many tabs it holds.
    pub fn tabs(&self) -> usize {
        self.workspace.get("tabs").and_then(|t| t.as_array()).map_or(1, Vec::len)
    }

    /// How long ago it was written, in words: "3 minutes ago".
    pub fn age(&self) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        ago(now.saturating_sub(self.written))
    }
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

/// A running session's hold on its draft: the lock, and the name the draft is written
/// under. Dropped — a quit, however it comes about short of the process dying — the lock
/// file goes and the lock with it; the draft stays unless [`Session::clear`] took it.
pub struct Session {
    draft: PathBuf,
    lock: PathBuf,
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
        Ok(Session { draft: dir.join(format!("{name}.draft")), lock, _held: held })
    }

    pub fn write(&self, draft: &Draft) -> std::io::Result<()> {
        let json = serde_json::to_string(draft).map_err(std::io::Error::other)?;
        crate::persistence::write_atomic(&self.draft, json.as_bytes())
    }

    /// Take the draft away: what it held is on disk, or was thrown away on purpose.
    pub fn clear(&self) {
        std::fs::remove_file(&self.draft).ok();
    }

    /// Whether there is a draft on disk under this session's name.
    pub fn written(&self) -> bool {
        self.draft.exists()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        std::fs::remove_file(&self.lock).ok();
    }
}

/// The drafts in `dir` that no running session is writing, newest first, each with the file
/// it is in. A draft that does not read — cut short, or from a build newer than this — is
/// left where it is and not listed: it is not this build's to throw away.
pub fn orphans(dir: &Path) -> Vec<(PathBuf, Draft)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(PathBuf, Draft)> = Vec::new();
    for file in entries.flatten().map(|e| e.path()) {
        match file.extension().and_then(|e| e.to_str()) {
            Some("draft") if !held(&file.with_extension("lock")) => {
                let read = std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str::<Draft>(&text).ok());
                if let Some(draft) = read.filter(|d| d.version <= VERSION) {
                    found.push((file, draft));
                }
            }
            // A lock left by a session that died with no draft to its name.
            Some("lock") if !file.with_extension("draft").exists() && settled(&file) && !held(&file) => {
                std::fs::remove_file(&file).ok();
            }
            _ => {}
        }
    }
    found.sort_by(|a, b| b.1.written.cmp(&a.1.written).then_with(|| b.0.cmp(&a.0)));
    found
}

/// Remove a draft and the lock file left beside it.
pub fn delete(draft: &Path) {
    std::fs::remove_file(draft).ok();
    std::fs::remove_file(draft.with_extension("lock")).ok();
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
        Draft::of(&Workspace::new(), None, None, vec![None])
    }

    #[test]
    fn a_draft_is_nobodys_only_once_the_session_that_wrote_it_is_gone() {
        let d = dir("owned");
        let session = Session::begin(&d).unwrap();
        session.write(&some()).unwrap();
        assert!(orphans(&d).is_empty(), "the session writing it is still running");
        // What a crash leaves: a draft, and a lock file that nobody holds any more.
        let crashed = d.join("1-1.draft");
        std::fs::copy(&session.draft, &crashed).unwrap();
        std::fs::write(d.join("1-1.lock"), "").unwrap();
        let found = orphans(&d);
        assert_eq!(found.iter().map(|(file, _)| file).collect::<Vec<_>>(), vec![&crashed], "a lock file is not a lock");
        delete(&crashed);
        assert!(!crashed.exists() && !d.join("1-1.lock").exists(), "and deleting it takes the lock file too");
        // The session ends without clearing its draft: now that one is nobody's.
        let left = session.draft.clone();
        drop(session);
        assert_eq!(orphans(&d).into_iter().map(|(file, _)| file).collect::<Vec<_>>(), vec![left]);
    }

    #[test]
    fn a_clean_end_leaves_nothing_behind_and_a_cleared_draft_is_not_offered() {
        let d = dir("clean");
        let session = Session::begin(&d).unwrap();
        session.write(&some()).unwrap();
        assert!(session.written());
        session.clear();
        assert!(!session.written());
        drop(session);
        assert!(orphans(&d).is_empty());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "neither the draft nor its lock is left");
    }

    #[test]
    fn a_draft_that_does_not_read_is_left_alone_and_not_offered() {
        let d = dir("unread");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("7-7.draft"), "{ cut sho").unwrap();
        let mut newer = some();
        newer.version = VERSION + 1;
        std::fs::write(d.join("8-8.draft"), serde_json::to_string(&newer).unwrap()).unwrap();
        assert!(orphans(&d).is_empty());
        assert!(d.join("7-7.draft").exists() && d.join("8-8.draft").exists(), "not this build's to throw away");
    }

    #[test]
    fn a_file_saved_after_the_draft_was_written_is_named_as_changed() {
        let d = dir("stale");
        std::fs::create_dir_all(&d).unwrap();
        let (kept, moved, gone) = (d.join("kept.json"), d.join("moved.json"), d.join("gone.json"));
        for f in [&kept, &moved, &gone] {
            std::fs::write(f, "{}").unwrap();
        }
        let draft = Draft::of(&Workspace::new(), Some(kept), None, vec![Some(moved.clone()), Some(gone.clone())]);
        assert!(draft.stale().is_empty(), "as it was written, nothing has changed");
        let later = SystemTime::now() + Duration::from_secs(5);
        File::options().write(true).open(&moved).unwrap().set_modified(later).unwrap();
        std::fs::remove_file(&gone).unwrap();
        assert_eq!(draft.stale(), vec!["gone.json".to_string(), "moved.json".to_string()]);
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
