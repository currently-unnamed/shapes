//! The workbench's folder, watched: what somebody else — a teammate in the shared home, a
//! `git pull`, a file manager — changes on disk is found and read without being asked for.
//!
//! The app read the folder only when it had changed it itself, or when the panel was
//! raised: a diagram a colleague added to home was not a row until `W` was pressed twice,
//! and a shape drawn in it was not offered by `e` until then either.
//!
//! A [`Watch`] is a thread that looks at the folder every so often — every folder and
//! every `.json` under the root, by name, size and time written — and, when what it sees
//! is not what it saw last, reads it the way the app does (`workbench::scan`,
//! `registry::build`) and hands the reading over. The loop's thread only ever takes a
//! reading that is already made (`App::watch_tick`): a shared folder is often on a slow
//! disk, and looking at it is not allowed to hold a key.
//!
//! Looked at, not listened to: the operating systems' own notices differ, miss network
//! folders — which is where a shared workbench lives — and would be this app's first
//! dependency with a thread of its own. A walk of names and times every two seconds is
//! cheap beside one render.
//!
//! What it does not do: it reads no ontology export (megabytes, and `:import` is how one
//! is taken) and touches no open tab — a diagram open here and changed there is unsaved
//! work's question, and not one to answer unasked.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::registry::Registry;
use crate::workbench::{Node, Portfolio};

/// How often the folder is looked at: soon enough that a file saved by someone else is a
/// row by the time anyone looks for it, seldom enough that a large shared folder is not
/// walked without pause.
pub const EVERY: Duration = Duration::from_secs(2);

/// How often the loop asks whether a reading has come in, while it waits for a key: what
/// was found is on screen this long after it was read, at most.
pub const GLANCE: Duration = Duration::from_millis(250);

/// The name of a watch's thread, for the panic hook in `main`: a panic there ends the
/// watching and nothing else, and must not put the terminal back under a running app.
pub const THREAD: &str = "shapes-watch";

/// The folder as it was found changed: its listing, and what is drawn under it.
pub struct Found {
    pub nodes: Vec<Node>,
    /// Which of its folders are the workbench's: a teammate adds one as they add a file.
    pub portfolio: Portfolio,
    pub registry: Registry,
    /// How many times the app had read the folder itself when this reading was begun
    /// (see [`Watch::read_here`]).
    begun: u64,
}

/// What a folder looks like from outside, without opening a file: every folder, every
/// `.json` and every page under it, and the portfolio's own file, its review's and the registry's record's files, with a file's size and when it was
/// written. Two of these the same is nothing changed that a row or the registry could show.
///
/// A folder that is not in the portfolio is seen and not gone into: it is a row when the
/// panel shows them, and what is in it — a `.git` is thousands of files, rewritten at
/// every commit — is nothing the workbench reads.
type Looks = Vec<(PathBuf, Option<(u64, Option<SystemTime>)>)>;

fn looks(root: &Path) -> Looks {
    fn walk(dir: &Path, portfolio: &Portfolio, out: &mut Looks) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ty) = entry.file_type() else { continue };
            let stamp = |entry: &std::fs::DirEntry| {
                let meta = entry.metadata().ok();
                Some((meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok())))
            };
            if ty.is_dir() && entry.file_name() == crate::workbench::RECORD {
                // The registry's record: no folder of the workbench, and every file in it
                // is a bucket a teammate may have written.
                for bucket in std::fs::read_dir(&path).into_iter().flatten().flatten().filter(|b| b.file_type().is_ok_and(|t| t.is_file())) {
                    out.push((bucket.path(), stamp(&bucket)));
                }
            } else if ty.is_dir() {
                out.push((path.clone(), None));
                if portfolio.has(&path) {
                    walk(&path, portfolio, out);
                }
            } else if ty.is_file() && (path.extension().is_some_and(|e| e == "json") || crate::workbench::is_page(&path) || entry.file_name() == crate::workbench::PORTFOLIO || entry.file_name() == crate::workbench::REVIEW || entry.file_name() == crate::workbench::LEGACY_RECORD || entry.file_name() == crate::standards::PAGES || crate::ontology::Own::ALL.iter().any(|list| entry.file_name() == list.file())) {
                out.push((path, stamp(&entry)));
            }
        }
    }
    let mut out = Looks::new();
    walk(root, &Portfolio::load(root), &mut out);
    // A folder is listed in no promised order.
    out.sort();
    out
}

/// One look at the folder, and a reading of it if it does not look as it did at the
/// last reading. `last` is what the folder looked like when it was last read, or `None`
/// when that is not known — and the next look is then read whatever it shows.
///
/// The folder is looked at again after it is read, and `last` is kept only if the two
/// looks are the same. A reading takes a while, and it is of the folder as it is when
/// read, not as it looked before: a file written between the look and the reading was in
/// the reading and not in `last`, so when that file was deleted the folder looked as
/// `last` did, nothing was read, and the app went on offering what the file had drawn.
/// (Found on Windows, where a reading is slow enough for a teammate's second file to
/// land inside it.)
fn turn<R>(last: &mut Option<Looks>, mut look: impl FnMut() -> Looks, read: impl FnOnce() -> R) -> Option<R> {
    let now = look();
    if last.as_ref() == Some(&now) {
        return None;
    }
    let reading = read();
    *last = (look() == now).then_some(now);
    Some(reading)
}

pub struct Watch {
    root: PathBuf,
    found: Receiver<Found>,
    /// The newest reading come in and not yet taken: asked after ([`Watch::waiting`])
    /// many times for each one there is.
    newest: std::cell::RefCell<Option<Found>>,
    /// How many times the app has read the folder itself.
    read_here: Arc<AtomicU64>,
    /// Held, never sent on: the thread stops when this goes, which is when the watch does.
    _held: Sender<()>,
}

impl Watch {
    /// Watch `root`, looking every `every`. `None` is the thread not starting: the folder
    /// is then read when the app changes it and when the panel is raised, as it was.
    pub fn start(root: PathBuf, every: Duration) -> Option<Watch> {
        let (say, found) = mpsc::channel();
        let (held, gone) = mpsc::channel::<()>();
        let read_here = Arc::new(AtomicU64::new(0));
        let (of, count) = (root.clone(), read_here.clone());
        // What the folder looks like now, taken here and not on the thread: the app has
        // this moment read it, and a change made before the thread's first look would be
        // what the thread took for how things had always been.
        let mut last = Some(looks(&root));
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn(move || {
                // Waiting is listening for the watch to go: it goes at once, not a look later.
                while let Err(RecvTimeoutError::Timeout) = gone.recv_timeout(every) {
                    let begun = count.load(Ordering::SeqCst);
                    let read = || (crate::workbench::scan(&of), Portfolio::load(&of), crate::registry::build(&of));
                    let Some((nodes, portfolio, registry)) = turn(&mut last, || looks(&of), read) else { continue };
                    // One the app will not take (`Watch::waiting`) is no reading at all:
                    // what it was of is looked at again.
                    if count.load(Ordering::SeqCst) != begun {
                        last = None;
                    }
                    if say.send(Found { nodes, portfolio, registry, begun }).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Watch { root, found, newest: Default::default(), read_here, _held: held })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The app has read the folder itself, just now: a reading begun before this is older
    /// than what the app holds, and is not taken. (The app's own save is a change like any
    /// other to the thread, which has no way to tell whose it was. Without this a reading
    /// begun before a rename and finished after it would put the old name back on the
    /// panel until the next look.)
    pub fn read_here(&self) {
        self.read_here.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether a reading has come in that is not older than the app's own. Asked by the
    /// loop while it waits for a key, several times a second: it costs a look at a queue.
    pub fn waiting(&self) -> bool {
        let current = self.read_here.load(Ordering::SeqCst);
        let mut newest = self.newest.borrow_mut();
        if let Some(found) = self.found.try_iter().last() {
            *newest = Some(found);
        }
        if newest.as_ref().is_some_and(|f| f.begun < current) {
            *newest = None;
        }
        newest.is_some()
    }

    /// That reading, if there is one — never waited for.
    pub fn take(&self) -> Option<Found> {
        self.waiting();
        self.newest.borrow_mut().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shapes-watch-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait_for(w: &Watch) -> Found {
        for _ in 0..2000 {
            if let Some(found) = w.take() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("nothing was found changed");
    }

    #[test]
    fn a_file_or_a_folder_made_by_someone_else_is_found_and_one_that_is_not_a_diagram_is_not() {
        let dir = folder("found");
        let w = Watch::start(dir.clone(), Duration::from_millis(10)).unwrap();
        let before = looks(&dir);
        // Not a row, so not a change.
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        assert_eq!(looks(&dir), before);
        std::fs::create_dir(dir.join("team")).unwrap();
        std::fs::write(dir.join("team").join("orders.json"), "{}").unwrap();
        let mut found = wait_for(&w);
        // The folder and the file may be seen a look apart: the last reading has both.
        while found.nodes != crate::workbench::scan(&dir) {
            found = wait_for(&w);
        }
        assert!(matches!(&found.nodes[..], [Node::Folder { name, children, .. }] if name == "team" && children.len() == 1), "{:?}", found.nodes);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_written_while_the_folder_was_being_read_and_deleted_after_is_read_as_gone() {
        let dir = folder("during");
        let mut last = Some(looks(&dir));
        std::fs::write(dir.join("orders.json"), "{}").unwrap();
        // The second file lands after the look and before the reading: it is in the
        // reading, and not in what the folder looked like.
        let seen = turn(&mut last, || looks(&dir), || {
            std::fs::write(dir.join("aaa.json"), "{}").unwrap();
            crate::workbench::scan(&dir)
        });
        assert_eq!(seen.map(|nodes| nodes.len()), Some(2));
        std::fs::remove_file(dir.join("aaa.json")).unwrap();
        // The folder now looks as it did at that look. It is read all the same.
        let seen = turn(&mut last, || looks(&dir), || crate::workbench::scan(&dir));
        assert_eq!(seen.map(|nodes| nodes.len()), Some(1), "the file that went is read as gone");
        // And with nothing changed during a reading, nothing is read twice.
        assert!(turn(&mut last, || looks(&dir), || ()).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_reading_begun_before_the_app_read_the_folder_itself_is_not_taken() {
        let (say, found) = mpsc::channel();
        let (held, _gone) = mpsc::channel::<()>();
        let w = Watch { root: PathBuf::new(), found, newest: Default::default(), read_here: Arc::new(AtomicU64::new(0)), _held: held };
        let reading = |begun| Found { nodes: Vec::new(), portfolio: Portfolio::default(), registry: Registry::default(), begun };
        say.send(reading(0)).unwrap();
        w.read_here();
        assert!(w.take().is_none(), "what the app holds is the newer");
        // One begun since is taken, and the newest of several.
        say.send(reading(1)).unwrap();
        say.send(Found { nodes: vec![Node::Diagram { path: "a.json".into(), name: "a.json".into() }], ..reading(1) }).unwrap();
        assert!(w.waiting() && w.waiting(), "asked after as often as the loop likes");
        assert_eq!(w.take().map(|f| f.nodes.len()), Some(1));
        assert!(w.take().is_none(), "taken once");
    }
}
