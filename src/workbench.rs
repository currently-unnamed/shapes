//! The architecture workbench's filesystem: a folder of folders and diagram files, scanned,
//! and written back to — new folder, new diagram, rename, move, delete. No `ratatui` here;
//! the panel (`ui::workbench`) only shows what this reads, the way `persistence` only reads
//! and writes and `ui::sheet` only shows.
//!
//! A folder is shown even when it is empty — a folder in a workbench is org structure
//! under active management, not a grouping derived from what happens to be inside it, so a
//! folder just made to put something in has to be visible before it holds anything. A
//! `.json` file is a diagram leaf by extension alone, never opened just to draw a row: its
//! validity is only checked when it is actually opened, through `persistence::load`.
//!
//! Which folders are the workbench's is its [`Portfolio`]: a workbench is very often a
//! repository, and `.git`, `.claude`, a `node_modules` are folders on the disk and no part
//! of the architecture. [`scan`] is still everything there is; [`scan_portfolio`] is what
//! the registry and an export read, and the panel shows the rest only when asked.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::{Document, PortfolioReview, Workspace};
use crate::ontology::View;
use crate::persistence;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeKind {
    Folder,
    Diagram,
    /// A markdown file: the writing kept beside the diagrams.
    Page,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Folder { path: PathBuf, name: String, children: Vec<Node> },
    Diagram { path: PathBuf, name: String },
    /// A `.md` file — read and edited in the app (`ui::markdown`), and no diagram: the
    /// registry and an export pass it by.
    Page { path: PathBuf, name: String },
}

impl Node {
    pub fn name(&self) -> &str {
        match self {
            Node::Folder { name, .. } | Node::Diagram { name, .. } | Node::Page { name, .. } => name,
        }
    }
}

/// A folder or a diagram's path, name and kind — enough to rename, move or delete it. Not a
/// `Node`: a `Node` is a subtree, and this is deliberately just the row itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: NodeKind,
}

/// The folder tree rooted at `root`, recursively — every real subfolder, and every `.json`
/// file as a diagram leaf, folders first then files, both alphabetical. `root` missing or
/// unreadable is an empty tree, not an error — the panel says so itself.
pub fn scan(root: &Path) -> Vec<Node> {
    walk(root, &|_| true)
}

/// The same, of the folders in the portfolio only: what the workbench is made of, as
/// against what is on its disk. `root` may be a folder inside a workbench — a portfolio
/// exported from one row — and is then read by that workbench's list ([`Portfolio::over`]).
pub fn scan_portfolio(root: &Path) -> Vec<Node> {
    let portfolio = Portfolio::over(root);
    walk(root, &|folder| portfolio.has(folder))
}

/// The tree under `root`, of the folders `wanted` says yes to. One that is not wanted is
/// not gone into: nothing under it is.
fn walk(root: &Path, wanted: &dyn Fn(&Path) -> bool) -> Vec<Node> {
    let Ok(entries) = fs::read_dir(root) else { return Vec::new() };
    let mut folders: Vec<Node> = Vec::new();
    let mut files: Vec<Node> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(ty) = entry.file_type() else { continue };
        if ty.is_dir() {
            if !wanted(&path) || name == RECORD {
                continue;
            }
            let children = walk(&path, wanted);
            folders.push(Node::Folder { path, name, children });
        } else if ty.is_file() && path.extension().is_some_and(|e| e == "json") {
            files.push(Node::Diagram { path, name });
        } else if ty.is_file() && is_page(&path) {
            files.push(Node::Page { path, name });
        }
    }
    folders.sort_by(|a, b| a.name().cmp(b.name()));
    files.sort_by(|a, b| a.name().cmp(b.name()));
    folders.into_iter().chain(files).collect()
}

/// Whether a file is a page: markdown, by its ending.
pub fn is_page(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// The file a workbench keeps its portfolio in, in its own folder: one folder a line, as a
/// path from the root. In the workbench and not in the config beside the app, so that a
/// team sharing the folder shares what it is made of — and in lines, sorted, so that two
/// people adding a folder each is a merge and not a conflict. Not a `.json`: [`scan`]
/// lists every `.json` as a diagram.
pub const PORTFOLIO: &str = "portfolio.folders";

/// What the file starts with, for whoever finds it in the folder.
const PORTFOLIO_SAYS: &str = "# The folders of this workbench that are in its portfolio, one a line.\n# shapes writes this file: + and - on a folder's row in the workbench panel.\n";

/// Which folders of a workbench are the workbench's.
///
/// With no file, every folder is in but one whose name starts with a dot, and what is
/// under one: that is what a workbench was before there was a list, less the folders no
/// one drew. The first time one is added or taken out the list is written, whole, and
/// from then on a folder is in because it is listed — one made outside the app is not,
/// until it is added.
///
/// A folder in the list has every folder above it in the list ([`Portfolio::add`] sees to
/// it), so the tree shown is a tree, and taking one out takes out what is under it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Portfolio {
    root: PathBuf,
    /// The folders listed, each as its path from the root with `/` between — `None` with
    /// no file.
    listed: Option<BTreeSet<String>>,
}

impl Portfolio {
    /// The portfolio of the workbench at `root`, as its file has it.
    pub fn load(root: &Path) -> Portfolio {
        let listed = fs::read_to_string(root.join(PORTFOLIO)).ok().map(|text| text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect());
        Portfolio { root: root.to_path_buf(), listed }
    }

    /// The portfolio `folder` is read by: its own, if it keeps a list; else that of the
    /// nearest folder above it that keeps one and has `folder` in it — a folder of a
    /// workbench, exported by itself; else its own, by the rule for no list. A workbench
    /// inside another that does not list it is its own.
    pub fn over(folder: &Path) -> Portfolio {
        let own = Portfolio::load(folder);
        if own.listed.is_some() {
            return own;
        }
        match folder.ancestors().skip(1).map(Portfolio::load).find(|p| p.listed.is_some()) {
            Some(above) if above.has(folder) => above,
            _ => own,
        }
    }

    /// A folder's line in the file: its path from the root. `None` for the root itself
    /// and for a folder that is not under it.
    fn line(&self, folder: &Path) -> Option<String> {
        let rest = folder.strip_prefix(&self.root).ok()?;
        let parts: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
        (!parts.is_empty()).then(|| parts.join("/"))
    }

    /// Whether `folder` is in the portfolio. The root always is. The one place it is
    /// decided — the panel, the registry, an export and the watch all ask here.
    pub fn has(&self, folder: &Path) -> bool {
        let Some(line) = self.line(folder) else { return folder == self.root };
        match &self.listed {
            Some(listed) => listed.contains(&line),
            None => !line.split('/').any(|part| part.starts_with('.')),
        }
    }

    /// The list, made of what the rule for no list has in: the first change writes down
    /// what was true until then.
    fn listed(&mut self) -> &mut BTreeSet<String> {
        if self.listed.is_none() {
            let mut all = BTreeSet::new();
            self.gather(&self.root.clone(), &mut all);
            self.listed = Some(all);
        }
        self.listed.as_mut().expect("just made")
    }

    /// Every folder under `dir` whose name does not start with a dot, into `into`.
    fn gather(&self, dir: &Path, into: &mut BTreeSet<String>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|ty| ty.is_dir())
                && !entry.file_name().to_string_lossy().starts_with('.')
                && let Some(line) = self.line(&path)
            {
                into.insert(line);
                self.gather(&path, into);
            }
        }
    }

    /// Put `folder` in: itself, every folder above it — it is reached through them — and
    /// every folder in it but those whose names start with a dot.
    pub fn add(&mut self, folder: &Path) {
        let lines: Vec<String> = folder.ancestors().take_while(|a| *a != self.root).filter_map(|a| self.line(a)).collect();
        let mut under = BTreeSet::new();
        self.gather(folder, &mut under);
        let listed = self.listed();
        listed.extend(lines);
        listed.extend(under);
    }

    /// Take `folder` out, and every folder in it. Nothing on disk is touched.
    pub fn remove(&mut self, folder: &Path) {
        let Some(line) = self.line(folder) else { return };
        let under = format!("{line}/");
        self.listed().retain(|l| *l != line && !l.starts_with(&under));
    }

    /// A folder just made by the app at `folder`: in, if the folder it was made in is —
    /// which with no list it is by the rule, and nothing is written.
    pub fn made(&mut self, folder: &Path) {
        if self.listed.is_some() && folder.parent().is_some_and(|parent| self.has(parent)) {
            self.add(folder);
        }
    }

    /// A folder renamed or moved by the app, from `from` to `to`: its lines, and those of
    /// the folders in it, follow it — or go, if it has left this workbench.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let (Some(was), Some(listed)) = (self.line(from), self.listed.take()) else { return };
        let now = self.line(to);
        let under = format!("{was}/");
        self.listed = Some(
            listed
                .into_iter()
                .filter_map(|l| match (&now, l.strip_prefix(&under)) {
                    _ if l == was => now.clone(),
                    (Some(now), Some(rest)) => Some(format!("{now}/{rest}")),
                    (None, Some(_)) => None,
                    (_, None) => Some(l),
                })
                .collect(),
        );
    }

    /// Write the list, less the folders that are no longer on disk. With no list there is
    /// nothing to write, and no file is made.
    pub fn save(&self) -> io::Result<()> {
        let Some(listed) = &self.listed else { return Ok(()) };
        let lines: String = listed.iter().filter(|l| self.root.join(l).is_dir()).map(|l| format!("{l}\n")).collect();
        persistence::write_atomic(&self.root.join(PORTFOLIO), format!("{PORTFOLIO_SAYS}{lines}").as_bytes())
    }
}

/// What the workbench at `root` says of the lists that are its own to say: its data
/// classifications and its criticality tiers, each a file in its folder, one a line
/// ([`ontology::Own::file`]). In the workbench and not in the config beside the app, as
/// the portfolio is: a team sharing the folder shares the enterprise's levels. Written by
/// hand, or by [`set_list`] for the `:lists` dialog.
pub fn scheme(root: &Path) -> crate::ontology::Scheme {
    crate::ontology::Scheme::of(|list| fs::read_to_string(root.join(list.file())).ok())
}

/// Say one of the workbench's own lists: its file written with these levels, one a line,
/// in this order. The one writer of either file.
///
/// The comment lines the file had are kept, at its head — it may have been written by
/// hand, and what someone noted there is theirs — and a file with none starts with a line
/// saying what it is, for whoever finds it in the folder.
///
/// A list that is the ontology's own is said by having no file, so the file is removed:
/// [`scheme`] reads a workbench with no file as the defaults, and a file that repeated
/// them would stop following them.
pub fn set_list(root: &Path, list: crate::ontology::Own, levels: &[String]) -> io::Result<()> {
    let path = root.join(list.file());
    if levels.iter().map(String::as_str).eq(list.default().iter().copied()) {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let had = fs::read_to_string(&path).unwrap_or_default();
    let mut text: String = had.lines().filter(|l| l.trim_start().starts_with('#')).map(|l| format!("{l}\n")).collect();
    if text.is_empty() {
        text = format!("# The {} of this workbench, one a line, {}.\n# shapes writes this file: :lists.\n", list.title(), list.order());
    }
    for level in levels {
        text.push_str(level);
        text.push('\n');
    }
    persistence::write_atomic(&path, text.as_bytes())
}

/// The Foundry ontology export a workbench was last brought up to date from, kept in the
/// workbench itself: `:import` copies the export here, byte for byte, and opening the
/// workbench reads it back — so `:tree`, `e` and `:lint` do not begin every session with an
/// import, and a team that shares the folder shares the one ontology it is drawn against.
/// Not a `.json`, on purpose: [`scan`] lists every `.json` as a diagram, and this is not one.
pub const EXPORT: &str = "foundry.ontology";

pub fn export_path(root: &Path) -> PathBuf {
    root.join(EXPORT)
}

/// The folder a workbench keeps its registry's record in (`registry::Record`): what is
/// said of each thing its diagrams draw, a thing once, shared out over files of a bucket
/// each (`registry::bucket`). In the workbench and shared, as the export is, so that a
/// team is held to one record. Its name starts with a dot so that it is no folder of the
/// portfolio — to this app and to an older one that shares the folder — and [`scan`] does
/// not list it.
pub const RECORD: &str = ".registry";

/// The file the record was kept in before it was shared out (`registry::RECORD_VERSION`
/// 1): read while it is there, and removed the first time the record is written. Not a
/// `.json`: [`scan`] lists every `.json` as a diagram.
pub const LEGACY_RECORD: &str = "workbench.registry";

/// The file a folder keeps the review of its portfolio in (`model::PortfolioReview`): of
/// every diagram under the folder, as one body of work. In the folder it is of, and not
/// beside the app, so that it is the team's and goes where the folder goes — moved,
/// renamed or moved to another workbench, the review is still in it. Not a `.json`: [`scan`] lists every
/// `.json` as a diagram.
pub const REVIEW: &str = "portfolio.review";

/// The review of the portfolio under `folder`, as its file has it. `Ok(None)` where the
/// folder keeps none; `Err` is a file that is there and does not read, in words.
pub fn review_of(folder: &Path) -> Result<Option<PortfolioReview>, String> {
    let path = folder.join(REVIEW);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    serde_json::from_str(&text).map(Some).map_err(|e| format!("{}: {e}", path.display()))
}

/// Write the review of the portfolio under `folder`. One that says nothing is no file:
/// a review opened and left as it was leaves the folder as it was, and one emptied takes
/// its file away.
pub fn save_review(folder: &Path, review: &PortfolioReview) -> io::Result<()> {
    let path = folder.join(REVIEW);
    if *review == PortfolioReview::default() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let json = serde_json::to_string_pretty(review).expect("a review always serializes");
    persistence::write_atomic(&path, json.as_bytes())
}

/// A name typed for a new folder, a new diagram, or a rename, made safe as a single path
/// segment — a `/` in a typed name would otherwise silently reach outside the folder it was
/// typed into. A name that is exactly `.` or `..` is not just an odd one but a directory that
/// walks out of the folder — and a name may one day be read from an imported file rather
/// than typed — so it is defanged into dashes rather than passed through, since neither can
/// otherwise appear from splitting on the separators above.
pub(crate) fn sanitize(name: &str) -> String {
    let cleaned: String =
        name.trim().chars().map(|c| if matches!(c, '/' | '\\' | '\0') { '-' } else { c }).collect();
    match cleaned.as_str() {
        "." | ".." => "-".repeat(cleaned.len()),
        _ => cleaned,
    }
}

/// A folder as somebody typed it — to `:workbench`, or into the start dialog — made into a
/// path: `~` is the home folder, anything else that is not absolute is under `base`, the
/// folder they are standing in. `home` is passed in (the environment's `HOME`, or
/// `USERPROFILE` on Windows — see [`home`]) so that a test can say where home is.
///
/// A shell would have expanded the `~` before the app saw it; nothing typed inside the app
/// goes through a shell, and `:workbench ~/architecture` used to make a folder called `~`.
pub fn typed_folder(text: &str, base: &Path, home: Option<PathBuf>) -> PathBuf {
    let text = text.trim();
    let rest = text.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(['/', '\\']));
    native(match (rest, home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ if Path::new(text).is_absolute() => PathBuf::from(text),
        _ => base.join(text),
    })
}

/// A typed path with the system's own separator between its folders. A path is typed
/// with `/` on every system, and Windows reads `/` as a separator — but not in a path
/// that starts `\\?\`, which is what `canonicalize` gives there and so what a saved
/// workbench's folder is: `\\?\C:\work/sh` named no folder, and nothing was offered under
/// a workbench's folder being typed. No name on Windows has a `/` in it, so every one is
/// a separator. Elsewhere the path is as it was typed.
fn native(path: PathBuf) -> PathBuf {
    match cfg!(windows) {
        true => PathBuf::from(path.to_string_lossy().replace('/', "\\")),
        false => path,
    }
}

/// The folders a path being typed could go on to, as it would then be typed: what is
/// after the last `/` is the start of a folder's name, and what is before it the folder
/// looked in — read as [`typed_folder`] reads it, so `~/sh` looks in the home folder and
/// a path that is not absolute under `base`. Each ends in `/`, so that taking one and
/// asking again lists what is in it. Folders only, by name; one whose name starts with
/// a dot only once the dot is typed. A bare `~` goes on to `~/`.
///
/// What was typed is kept as it was typed: `~/shapes/`, not the home folder spelled out.
pub fn folders_typed(partial: &str, base: &Path, home: Option<PathBuf>) -> Vec<String> {
    if partial == "~" {
        return home.map(|_| vec!["~/".to_string()]).unwrap_or_default();
    }
    let (dir, stem) = match partial.rsplit_once('/') {
        Some((dir, stem)) => (format!("{dir}/"), stem),
        None => (String::new(), partial),
    };
    let looked_in = if dir.is_empty() { base.to_path_buf() } else { typed_folder(&dir, base, home) };
    let Ok(entries) = fs::read_dir(looked_in) else { return Vec::new() };
    let mut found: Vec<String> = entries
        .flatten()
        // A link to a folder is a folder to whoever types its name.
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.starts_with(stem) && (!stem.is_empty() || !name.starts_with('.')))
        .map(|name| format!("{dir}{name}/"))
        .collect();
    found.sort();
    found
}

/// A path as it is shown where one is typed: `~` for the home folder and what is under
/// it, as [`typed_folder`] reads back; any other path as it is.
pub fn tilde(path: &Path, home: Option<PathBuf>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        // With `/` between its folders, as one is typed and as `folders_typed` offers
        // them: `rest.display()` would write Windows' own separator after the `~/`.
        Some(rest) => format!("~/{}", rest.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")),
        None => path.display().to_string(),
    }
}

/// The home folder, from the environment.
pub fn home() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"].iter().find_map(|k| std::env::var_os(k).filter(|v| !v.is_empty())).map(PathBuf::from)
}

pub fn new_folder(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let path = parent.join(sanitize(name));
    fs::create_dir(&path)?;
    Ok(path)
}

/// A fresh, empty workspace — the same one `:new` starts — written as `{name}.json`, its one
/// tab named after the file rather than `Workspace::new()`'s own generic "diagram 1": opening
/// it from the workbench later finds it again by that name instead of piling up a duplicate.
/// `view` is the kind of tab it holds: a layer's makes an architecture tab, on that layer;
/// a frame's, a frame.
pub fn new_diagram(parent: &Path, name: &str, view: View) -> io::Result<PathBuf> {
    let stem = sanitize(name);
    let path = parent.join(format!("{stem}.json"));
    persistence::save(&Workspace::single(stem, Document::on(view)), &path)?;
    Ok(path)
}

/// Renamed in place — a folder keeps no extension, a diagram keeps `.json` regardless of
/// what was typed, since a workbench diagram is always this app's own file format.
pub fn rename(entry: &Entry, new_name: &str) -> io::Result<PathBuf> {
    let parent = entry.path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
    let stem = sanitize(new_name);
    let to = match entry.kind {
        NodeKind::Folder => parent.join(stem),
        NodeKind::Diagram => parent.join(format!("{stem}.json")),
        // A page keeps the ending it had, whichever of the two that is.
        NodeKind::Page => parent.join(match entry.path.extension() {
            Some(ext) if !stem.to_ascii_lowercase().ends_with(&format!(".{}", ext.to_string_lossy().to_ascii_lowercase())) => format!("{stem}.{}", ext.to_string_lossy()),
            _ => stem,
        }),
    };
    fs::rename(&entry.path, &to)?;
    Ok(to)
}

/// Moved into `new_parent`, keeping its own name — a real filesystem move, so everything
/// inside a moved folder moves with it for free.
pub fn move_to(entry: &Entry, new_parent: &Path) -> io::Result<PathBuf> {
    let to = new_parent.join(&entry.name);
    // A rename lands on top of whatever is there, without a word: refuse, so a diagram
    // dragged into a folder that has one of its name does not replace it.
    if to.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} already has one of that name", new_parent.display())));
    }
    fs::rename(&entry.path, &to)?;
    Ok(to)
}

/// Mark a diagram deprecated, or take the mark off: the one field of its file, written back
/// with everything else as it was read. A file drawn before the five layers is refused —
/// reading it converts it, and a mark is no reason to rewrite someone's picture unasked.
pub fn set_deprecated(path: &Path, deprecated: bool) -> io::Result<()> {
    mark(path, |ws| ws.deprecated = deprecated)
}

/// Mark a diagram experimental — a proposal — or take the mark off, the same way.
pub fn set_experimental(path: &Path, experimental: bool) -> io::Result<()> {
    mark(path, |ws| ws.experimental = experimental)
}

/// A mark of the file's own set, and the file written back with everything else as it was
/// read: the one place a diagram is rewritten for a mark.
fn mark(path: &Path, set: impl FnOnce(&mut crate::model::Workspace)) -> io::Result<()> {
    let (mut ws, converted) = persistence::load_noting(path).map_err(|e| io::Error::other(e.to_string()))?;
    if converted > 0 {
        return Err(io::Error::other("this file is in an older format — open it and :w it first, then mark it"));
    }
    set(&mut ws);
    persistence::save(&ws, path)
}

/// A diagram `remove_file`s; a folder `remove_dir_all`s — the caller (the panel's confirm
/// step) has already asked first.
pub fn delete(entry: &Entry) -> io::Result<()> {
    match entry.kind {
        NodeKind::Folder => fs::remove_dir_all(&entry.path),
        NodeKind::Diagram | NodeKind::Page => fs::remove_file(&entry.path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_being_typed_goes_on_to_the_folders_that_start_as_it_does_with_the_tilde_kept() {
        let root = std::env::temp_dir().join(format!("shapes-folders-typed-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        let (home, base) = (root.join("home"), root.join("here"));
        for dir in ["home/shapes/main", "home/shapes/mine", "home/shared", "home/.hidden", "here/team"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(home.join("shapes.txt"), "a file is not a folder").unwrap();
        let typed = |partial: &str| folders_typed(partial, &base, Some(home.clone()));
        assert_eq!(typed("~"), ["~/"], "a bare tilde goes on to what is in it");
        assert_eq!(typed("~/"), ["~/shapes/", "~/shared/"], "folders only, by name, and none that starts with a dot");
        assert_eq!(typed("~/sha"), ["~/shapes/", "~/shared/"]);
        assert_eq!(typed("~/shap"), ["~/shapes/"], "not the file of that name");
        assert_eq!(typed("~/shapes/"), ["~/shapes/main/", "~/shapes/mine/"], "one taken, asked again, is what is in it");
        assert_eq!(typed("~/."), ["~/.hidden/"], "once the dot is typed");
        // Not a tilde: under where you stand, or as absolute as it says.
        assert_eq!(typed("te"), ["team/"]);
        let abs = format!("{}/sh", home.display());
        assert_eq!(typed(&abs), [format!("{}/shapes/", home.display()), format!("{}/shared/", home.display())]);
        assert!(typed("~/nothing/like/this/").is_empty() && typed("zz").is_empty());
        assert!(folders_typed("~", &base, None).is_empty(), "with no home there is nowhere a tilde goes");
        // And a path is shown the way it is typed.
        assert_eq!(tilde(&home.join("shapes/main"), Some(home.clone())), "~/shapes/main");
        assert_eq!((tilde(&home, Some(home.clone())), tilde(&base, Some(home.clone()))), ("~".to_string(), base.display().to_string()));
        assert_eq!(typed_folder(&tilde(&home.join("shared"), Some(home.clone())), &base, Some(home.clone())), home.join("shared"), "and reads back as the folder it was");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_typed_folder_is_under_where_you_stand_unless_it_says_otherwise() {
        let (base, home) = (Path::new("/work/here"), Some(PathBuf::from("/home/me")));
        assert_eq!(typed_folder("architecture", base, home.clone()), PathBuf::from("/work/here/architecture"));
        assert_eq!(typed_folder("  team/retail ", base, home.clone()), PathBuf::from("/work/here/team/retail"), "trimmed, and as deep as it says");
        assert_eq!(typed_folder("/srv/models", base, home.clone()), PathBuf::from("/srv/models"), "an absolute path is itself");
        assert_eq!(typed_folder("~/architecture", base, home.clone()), PathBuf::from("/home/me/architecture"));
        assert_eq!(typed_folder("~", base, home.clone()), PathBuf::from("/home/me"));
        assert_eq!(typed_folder("~team", base, home), PathBuf::from("/work/here/~team"), "a name that starts with a tilde is a name");
        assert_eq!(typed_folder("~/x", base, None), PathBuf::from("/work/here/~/x"), "with no home to go to it is taken as written");
    }

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("shapes-workbench-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn scanning_lists_folders_before_files_both_alphabetical_and_recurses() {
        let root = tmp("scan");
        fs::create_dir(root.join("Billing")).unwrap();
        fs::create_dir(root.join("Application")).unwrap();
        fs::write(root.join("Application").join("Overview.json"), "{}").unwrap();
        fs::write(root.join("zzz.json"), "{}").unwrap();
        fs::write(root.join("aaa.json"), "{}").unwrap();

        let nodes = scan(&root);
        let names: Vec<&str> = nodes.iter().map(Node::name).collect();
        assert_eq!(names, vec!["Application", "Billing", "aaa.json", "zzz.json"], "folders first, then files, both alphabetical");

        let Node::Folder { children, .. } = &nodes[0] else { panic!("Application should be a folder") };
        assert_eq!(children.len(), 1);
        assert!(matches!(&children[0], Node::Diagram { name, .. } if name == "Overview.json"));

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn with_no_list_every_folder_is_in_the_portfolio_but_one_whose_name_starts_with_a_dot() {
        let root = tmp("default");
        for dir in ["Billing/Ledgers", ".git/objects", "Billing/.cache"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join(".git").join("config.json"), "{}").unwrap();
        fs::write(root.join("Billing").join("Ledgers").join("ledger.json"), "{}").unwrap();
        let p = Portfolio::load(&root);
        assert!(p.has(&root) && p.has(&root.join("Billing")) && p.has(&root.join("Billing").join("Ledgers")));
        assert!(!p.has(&root.join(".git")) && !p.has(&root.join(".git").join("objects")) && !p.has(&root.join("Billing").join(".cache")));
        // Everything is still there to be scanned; the portfolio's scan leaves those out,
        // and what is in them.
        let names = |nodes: &[Node]| nodes.iter().map(|n| n.name().to_string()).collect::<Vec<_>>();
        assert_eq!(names(&scan(&root)), [".git", "Billing"]);
        let of = scan_portfolio(&root);
        assert_eq!(names(&of), ["Billing"]);
        assert!(matches!(&of[0], Node::Folder { children, .. } if names(children) == ["Ledgers"]));
        assert!(!root.join(PORTFOLIO).exists(), "and nothing is written by asking");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_first_change_writes_the_list_and_from_then_on_a_folder_is_in_because_it_is_listed() {
        let root = tmp("listed");
        for dir in ["Billing/Ledgers", "Orders", ".claude/skills", "scratch/deep/deeper"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        // Taking one out lists the rest as they were, and takes what is under it too.
        let mut p = Portfolio::load(&root);
        p.remove(&root.join("scratch"));
        p.save().unwrap();
        let read = fs::read_to_string(root.join(PORTFOLIO)).unwrap();
        assert_eq!(read.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>(), ["Billing", "Billing/Ledgers", "Orders"], "a line a folder, sorted");
        assert_eq!(Portfolio::load(&root), p, "and it is read back as it was written");
        // A folder made outside the app is on disk and not in it.
        fs::create_dir(root.join("Imported")).unwrap();
        assert!(!Portfolio::load(&root).has(&root.join("Imported")));
        // Adding one brings the folders above it and the folders in it — a dot folder
        // only when it is the one named.
        let mut p = Portfolio::load(&root);
        p.add(&root.join("scratch").join("deep"));
        assert!(p.has(&root.join("scratch")) && p.has(&root.join("scratch").join("deep").join("deeper")));
        p.add(&root.join(".claude"));
        assert!(p.has(&root.join(".claude")) && p.has(&root.join(".claude").join("skills")));
        // One the app makes is in if where it was made is; one renamed keeps its place.
        fs::create_dir(root.join("Orders").join("Returns")).unwrap();
        fs::create_dir(root.join("Imported").join("Old")).unwrap();
        p.made(&root.join("Orders").join("Returns"));
        p.made(&root.join("Imported").join("Old"));
        assert!(p.has(&root.join("Orders").join("Returns")) && !p.has(&root.join("Imported").join("Old")));
        fs::rename(root.join("Billing"), root.join("Finance")).unwrap();
        p.moved(&root.join("Billing"), &root.join("Finance"));
        assert!(p.has(&root.join("Finance").join("Ledgers")) && !p.has(&root.join("Billing")));
        // Moved out of the workbench, it is no longer this one's; and a folder deleted is
        // not written back.
        p.moved(&root.join("Orders"), Path::new("/somewhere/else/Orders"));
        assert!(!p.has(&root.join("Orders")) && !p.has(&root.join("Orders").join("Returns")));
        fs::remove_dir_all(root.join("scratch")).unwrap();
        p.save().unwrap();
        assert!(!fs::read_to_string(root.join(PORTFOLIO)).unwrap().contains("scratch"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_folder_of_a_workbench_is_read_by_the_workbench_s_list_and_a_workbench_it_does_not_list_by_its_own() {
        let root = tmp("over");
        for dir in ["audit/kept", "audit/dropped", "personal/mine"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let mut p = Portfolio::load(&root);
        p.remove(&root.join("audit").join("dropped"));
        p.remove(&root.join("personal"));
        p.save().unwrap();
        let names = |nodes: Vec<Node>| nodes.iter().map(|n| n.name().to_string()).collect::<Vec<_>>();
        assert_eq!(names(scan_portfolio(&root.join("audit"))), ["kept"], "what the workbench took out of it is not exported with it");
        assert_eq!(names(scan_portfolio(&root.join("personal"))), ["mine"], "not listed above, so its own");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_empty_folder_still_appears_before_it_holds_anything() {
        let root = tmp("empty");
        fs::create_dir(root.join("Nothing Yet")).unwrap();
        let nodes = scan(&root);
        assert_eq!(nodes.len(), 1, "org structure under active management is shown even before it holds anything");
        assert!(matches!(&nodes[0], Node::Folder { children, .. } if children.is_empty()));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_non_workspace_json_is_still_listed_as_a_leaf() {
        let root = tmp("garbage");
        fs::write(root.join("not-a-diagram.json"), "not json at all").unwrap();
        let nodes = scan(&root);
        let Node::Diagram { path, name } = &nodes[0] else { panic!("scanning never parses — only opening does") };
        assert_eq!(name, "not-a-diagram.json");
        assert!(persistence::load(path).is_err(), "and opening it is what actually catches it");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_dot_dot_name_is_defanged_not_a_traversal() {
        let root = tmp("traversal");
        let escaped = root.parent().unwrap().join("shapes-workbench-traversal-escaped");
        fs::remove_dir_all(&escaped).ok();

        let made = new_folder(&root, "..").unwrap();
        assert!(made.starts_with(&root), "a folder named .. must land inside the parent it was made in, not above it: {made:?}");
        assert!(!escaped.exists());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn new_folder_and_new_diagram_write_real_things_that_reopen() {
        let root = tmp("new");
        new_folder(&root, "Payments").unwrap();
        assert!(root.join("Payments").is_dir());
        let path = new_diagram(&root, "Checkout Flow", View::default()).unwrap();
        assert_eq!(path, root.join("Checkout Flow.json"));
        let ws = persistence::load(&path).unwrap();
        assert_eq!(ws.tabs.len(), 1, "the same fresh workspace :new starts");
        assert_eq!(ws.tabs[0].name, "Checkout Flow", "named after the file, not the generic \"diagram 1\" — so reopening it finds it by name");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn renaming_a_diagram_keeps_the_json_extension_and_a_folder_keeps_none() {
        let root = tmp("rename");
        let diagram_path = new_diagram(&root, "old-name", View::default()).unwrap();
        let renamed = rename(&Entry { path: diagram_path.clone(), name: "old-name.json".into(), kind: NodeKind::Diagram }, "new-name").unwrap();
        assert_eq!(renamed, root.join("new-name.json"));
        assert!(!diagram_path.exists() && renamed.exists());

        let folder_path = new_folder(&root, "old-folder").unwrap();
        let renamed = rename(&Entry { path: folder_path.clone(), name: "old-folder".into(), kind: NodeKind::Folder }, "new-folder").unwrap();
        assert_eq!(renamed, root.join("new-folder"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn moving_a_folder_takes_everything_inside_it_along() {
        let root = tmp("move");
        fs::create_dir(root.join("dest")).unwrap();
        let src = root.join("src");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("inside.json"), "{}").unwrap();
        let entry = Entry { path: src.clone(), name: "src".into(), kind: NodeKind::Folder };
        let moved = move_to(&entry, &root.join("dest")).unwrap();
        assert_eq!(moved, root.join("dest").join("src"));
        assert!(moved.join("inside.json").exists());
        assert!(!src.exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn deleting_removes_a_file_outright_and_a_folder_recursively() {
        let root = tmp("delete");
        let file = new_diagram(&root, "gone", View::default()).unwrap();
        delete(&Entry { path: file.clone(), name: "gone.json".into(), kind: NodeKind::Diagram }).unwrap();
        assert!(!file.exists());

        let dir = root.join("gone-folder");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("inside.json"), "{}").unwrap();
        delete(&Entry { path: dir.clone(), name: "gone-folder".into(), kind: NodeKind::Folder }).unwrap();
        assert!(!dir.exists());
        fs::remove_dir_all(&root).ok();
    }
}
