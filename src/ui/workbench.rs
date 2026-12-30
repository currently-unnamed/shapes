//! The architecture workbench panel — `W`, `:workbench <path>` (`:wb`) — docked on the left.
//!
//! A live folder tree, not a one-shot listing: `n`/`N` add a diagram or a folder, `r`
//! renames, `m` grabs a row and `p` puts it in the folder under the cursor, `d` deletes
//! (after the app's own question). This file only shows the tree and holds its cursor, its
//! folds and what is being typed; every change on disk is `crate::workbench`'s, and every
//! key is handled in `App::workbench_key` — the split `props.rs` keeps between its own state
//! and the app's key handler.
//!
//! The panel's letters are actions (`n`, `N`, `r`, `m`, `p`, `d`), so a letter cannot also
//! mean "add to the search" without taking one of those away. `/` is the seam: it arms
//! `filtering`, and only then do letters go into `filter` instead of running a command. A
//! search ignores the folds and shows every path down to a match, so leaving it on is what
//! keeps a tree reachable however deep a team's workbench has grown.
//!
//! One list is walked, and [`State::rows`] is where it is made: the folders and files, and
//! under them the "shapes" section — every distinct thing drawn in any diagram under the
//! root, once, grouped by layer and then by kind. That section is read from the registry
//! (`crate::registry`), which is the app's and not the panel's: `e` on the diagram needs it
//! with the panel hidden. So the list is asked for with the registry in hand, and the panel
//! keeps only what is its own — the cursor, and which groups are open.
//!
//! `/` asks "is there a row of this name"; `g/` asks "does anything, anywhere, draw this" —
//! a search of what is inside the files (`ui::grep`), not of the rows. They are two
//! questions, and folding them into one filter would make the cheap, common one page through
//! every file's contents on every keystroke.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{chrome, theme};
use crate::ontology::{Layer, ShapeKind};
use crate::foundry_import::UNGROUPED;
use crate::registry::{self, Registry};
use crate::workbench as wb;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// The column the panel holds. It never floats and never hides: it is a folder being worked
/// against, not a dialog, so on a narrow terminal it is clamped and the diagram gives way.
pub const WIDTH: u16 = 40;

/// The narrowest the panel is dragged to: a name and its marker can still be read.
pub const MIN_WIDTH: u16 = 24;

/// How much of the screen a drag leaves the diagram beside the panel, where there is that
/// much: enough for one shape at its default size.
pub const LEAVES: u16 = 20;

/// What is being typed: a new folder's name, going in wherever the cursor is, or the
/// selected row's own new name. (A new diagram's is typed on the new tab's dialog,
/// `tabpick`, where its kind is chosen too.)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typing {
    NewFolder,
    Rename,
}

/// A group of the elements section: the whole of it, one layer, one kind on a layer, or —
/// under the object types — one of the export's type groups, by name. What a group row's
/// fold is kept by.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum GroupId {
    /// The diagrams a review did not approve: their section, between the files and the
    /// shapes, where the diagrams are listed as files. Shut until asked for.
    NotApproved,
    /// The diagrams at one place in being reviewed: a section of the panel where they
    /// are filed by that. Kept the other way round, as an object type's actions are: in
    /// the set it is *shut* — these are the files, and are there until folded away.
    Review(crate::model::ReviewState),
    /// The markdown pages, where the diagrams are filed by review: the same way round.
    Pages,
    Root,
    Layer(Layer),
    Kind(ShapeKind),
    TypeGroup(String),
    /// An object type's own actions, by the object type's token — and the one fold kept the
    /// other way round: in the set it is *shut*. An action is looked for under the object
    /// type it manages, so it is there until it is folded away, where a group is opened to
    /// be looked into.
    Actions(String),
    /// The diagrams that draw a shape, by the shape's token: in the set they are listed
    /// under its row (`o`). Shut until asked for — most shapes are in one diagram, and the
    /// list under every row would bury the shapes.
    Drawn(String),
}

pub struct State {
    /// `None` while no folder has been chosen this run: the panel then lists `recents` to
    /// pick one from.
    pub root: Option<PathBuf>,
    /// What this folder is called, where it is one of the app's named workbenches — said
    /// in the title strip. `None` for a folder that is none of them. The app's to set: it
    /// is the one that knows where they are.
    pub which: Option<String>,
    /// Every folder and diagram on disk under the root, in the portfolio or not.
    pub nodes: Vec<wb::Node>,
    /// Which of those folders are the workbench's, read with them.
    pub portfolio: wb::Portfolio,
    /// `.`: the folders that are not in the portfolio are rows too, to be added. Off, they
    /// are not listed — which is how the panel opens.
    pub show_all: bool,
    /// `v`: the diagrams are listed as files, in their folders, each row marked with
    /// where it is in being reviewed. Off, they are filed by that — no review, in
    /// progress, approved, not approved — and the folders are not shown. The app's to
    /// set (`App.bench_files`, kept in the config): a panel is made listing files.
    pub as_files: bool,
    /// Every workbench opened before, most recent first — the rows, while `root` is `None`.
    pub recents: Vec<PathBuf>,
    /// Folders open, by path. A folder just renamed or moved loses its fold, which is not
    /// worth following it for.
    expanded: HashSet<PathBuf>,
    /// Groups of the elements section open, by what they are. Reading the folder again
    /// leaves these be: a layer or a kind is the same one whatever the registry now holds.
    groups: HashSet<GroupId>,
    pub sel: usize,
    pub editing: Option<(Typing, super::input::Input)>,
    /// `m` on a row grabs it here; `p` on a folder row puts it there.
    pub grabbed: Option<wb::Entry>,
    /// The files and folders picked with shift held, to be dragged into a folder
    /// together. By what each is on disk and not by its row: a row folded away is still
    /// picked. Kept after the move, under the paths they went to, until a click elsewhere
    /// or `esc`.
    pub picked: Vec<wb::Entry>,
    /// What `/` narrows the tree to — empty is no filter. Kept after `filtering` goes back
    /// to `false` on `enter`, so browsing goes on in the narrowed list rather than snapping
    /// back to everything the moment the typing stops.
    pub filter: super::input::Input,
    /// Only while a `/` search is being typed: letters go into `filter` instead of running
    /// a command. `esc` clears `filter` too; `enter` leaves this `false` and `filter` as it is.
    pub filtering: bool,
    /// Armed by a bare `g` and spent by the very next key: `/` opens the search of what is
    /// drawn (`g/`), anything else drops it. One key of memory, and not `keymap::Prefix` —
    /// that is the diagram's grammar, and this panel's `g` means nothing outside this chord.
    pub pending_g: bool,
    /// Where each row was drawn — a row of the tree, or of `recents` — written by the draw
    /// and read by a click and by the pointer resting: the list scrolls and may sit under a
    /// search line, so only the draw knows where a row is.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// Pinned, the panel stays up when the diagram beside it is clicked; not pinned, that
    /// click hides it — it was raised to fetch something, and the click says it is fetched.
    /// Kept with the panel through hiding and raising, as its cursor and folds are.
    /// How far the list is scrolled: the wheel's to move, and the cursor's to bring back.
    pub scroll: chrome::Scroll,
    pub pinned: bool,
    /// Up, but the diagram beside it has the keys and the mouse: a pinned panel after the
    /// diagram was clicked, or after something was opened from it. A click on the panel
    /// takes them back. Never set on a panel that is not pinned — that one hides instead.
    pub blurred: bool,
    /// Where the pin was drawn at the end of the title strip, for a click to find.
    pub pin_at: std::cell::Cell<Option<Rect>>,
}

impl GroupId {
    /// Whether the fold is kept the other way round: in the set it is shut. The
    /// sections the diagrams are filed in are open until they are folded away.
    fn shut_in_the_set(&self) -> bool {
        matches!(self, GroupId::Review(_) | GroupId::Pages)
    }
}

impl State {
    pub fn recents(recents: Vec<PathBuf>) -> State {
        State { root: None, which: None, nodes: Vec::new(), portfolio: Default::default(), show_all: false, as_files: true, recents, expanded: HashSet::new(), groups: HashSet::new(), sel: 0, editing: None, grabbed: None, picked: Vec::new(), filter: Default::default(), filtering: false, pending_g: false, drawn: Default::default(), scroll: Default::default(), pinned: false, blurred: false, pin_at: Default::default() }
    }

    pub fn opened(root: PathBuf) -> State {
        let (nodes, portfolio) = (wb::scan(&root), wb::Portfolio::load(&root));
        State { root: Some(root), nodes, portfolio, ..State::recents(Vec::new()) }
    }

    /// Read the folder from disk again — after every create, rename, move or delete, and
    /// when the panel comes back from being hidden.
    pub fn rescan(&mut self) {
        if let Some(root) = &self.root {
            self.nodes = wb::scan(root);
            self.portfolio = wb::Portfolio::load(root);
        }
    }

    /// The one list `sel` walks: the folder tree, folded as it stands, and then — if the
    /// registry holds anything — the elements section, each of its groups shown only when
    /// something is under it (a group is worked out from what there is, unlike a folder
    /// above, which is shown empty). While there is a filter both halves are narrowed by it,
    /// and the folds of both ignored: every path down to a match is shown, so a search
    /// reaches the whole list and not only what was already open.
    pub fn rows(&self, registry: Option<&Registry>) -> Vec<Row> {
        let filter = self.filter.trim().to_ascii_lowercase();
        let shown = |folder: &Path| self.show_all || self.portfolio.has(folder);
        let named = |path: &Path| named_from(self.root.as_deref(), path);
        // Filed by where each is in being reviewed: a section a state, in the order a
        // diagram goes through them, only the states some diagram is in; the pages
        // after them, which are not reviewed; and then the shapes. No folders — a file
        // is named by its path from the workbench's folder.
        if let (false, Some(reg)) = (self.as_files, registry) {
            let mut files = Vec::new();
            listed(&self.nodes, &shown, &mut files);
            let found = |page: bool, state: Option<crate::model::ReviewState>| {
                let mut held: Vec<(String, PathBuf)> = files
                    .iter()
                    .filter(|(path, is_page)| *is_page == page && (page || reg.reviews.get(path).copied().unwrap_or(crate::model::ReviewState::NoReview) == state.unwrap_or(crate::model::ReviewState::NoReview)))
                    .map(|(path, _)| (named(path), path.clone()))
                    .filter(|(name, _)| filter.is_empty() || name.to_ascii_lowercase().contains(&filter))
                    .collect();
                held.sort();
                held
            };
            let mut out: Vec<Row> = Vec::new();
            let section = |id: GroupId, name: &str, kind: RowKind, held: Vec<(String, PathBuf)>, out: &mut Vec<Row>| {
                if held.is_empty() {
                    return;
                }
                if !out.is_empty() {
                    out.push(Row { path: PathBuf::new(), depth: 0, name: String::new(), kind: RowKind::Gap });
                }
                let expanded = !self.groups.contains(&id) || !filter.is_empty();
                out.push(Row { path: PathBuf::new(), depth: 0, name: name.to_string(), kind: RowKind::Group { id, expanded, count: held.len() } });
                if expanded {
                    out.extend(held.into_iter().map(|(name, path)| Row { path, depth: 1, name, kind: kind.clone() }));
                }
            };
            for state in crate::model::ReviewState::ALL {
                section(GroupId::Review(state), state.name(), RowKind::Diagram, found(false, Some(state)), &mut out);
            }
            section(GroupId::Pages, "pages", RowKind::Page, found(true, None), &mut out);
            let elements = element_rows(reg, &self.groups, &filter, self.root.as_deref());
            if !out.is_empty() && !elements.is_empty() {
                out.push(Row { path: PathBuf::new(), depth: 0, name: String::new(), kind: RowKind::Gap });
            }
            out.extend(elements);
            return out;
        }
        let mut out = rows(&self.nodes, &self.expanded, &filter, &shown);
        // The diagrams a review did not approve are not among the workbench's files:
        // they are a section of their own, between the files and the shapes, folded to
        // its one row until it is asked for. A file each, by its path from the root.
        if let Some(reg) = registry.filter(|reg| !reg.not_approved.is_empty()) {
            out.retain(|row| !(row.kind == RowKind::Diagram && reg.not_approved.contains(&row.path)));
            let mut held: Vec<(String, &PathBuf)> = reg.not_approved.iter().map(|path| (named(path), path)).filter(|(name, _)| filter.is_empty() || name.to_ascii_lowercase().contains(&filter)).collect();
            held.sort();
            if !held.is_empty() {
                if !out.is_empty() {
                    out.push(Row { path: PathBuf::new(), depth: 0, name: String::new(), kind: RowKind::Gap });
                }
                let expanded = self.groups.contains(&GroupId::NotApproved) || !filter.is_empty();
                out.push(Row { path: PathBuf::new(), depth: 0, name: NOT_APPROVED.into(), kind: RowKind::Group { id: GroupId::NotApproved, expanded, count: held.len() } });
                if expanded {
                    out.extend(held.into_iter().map(|(name, path)| Row { path: path.clone(), depth: 1, name, kind: RowKind::Diagram }));
                }
            }
        }
        if let Some(reg) = registry {
            let elements = element_rows(reg, &self.groups, &filter, self.root.as_deref());
            // A gap between the two, when there are two.
            if !out.is_empty() && !elements.is_empty() {
                out.push(Row { path: PathBuf::new(), depth: 0, name: String::new(), kind: RowKind::Gap });
            }
            out.extend(elements);
        }
        out
    }

    /// How many rows there are to walk: of the tree, or of `recents` while none is chosen.
    pub fn count(&self, registry: Option<&Registry>) -> usize {
        if self.root.is_some() { self.rows(registry).len() } else { self.recents.len() }
    }

    pub fn selected(&self, registry: Option<&Registry>) -> Option<Row> {
        self.rows(registry).into_iter().nth(self.sel)
    }

    /// The folder a new diagram or folder lands in: the row under the cursor if it is a
    /// folder, that row's parent if it is a diagram, the root with nothing selected — or
    /// standing among the elements, which are in no folder.
    pub fn current_dir(&self, registry: Option<&Registry>) -> Option<PathBuf> {
        match self.selected(registry) {
            Some(Row { kind: RowKind::Folder { .. }, path, .. }) => Some(path),
            Some(Row { kind: RowKind::Diagram | RowKind::Page, path, .. }) => path.parent().map(PathBuf::from),
            _ => self.root.clone(),
        }
    }

    /// How many diagrams are under a folder, in it and in every folder of the portfolio
    /// below it — what its row ends in. Of the diagrams the workbench has: a page is not
    /// one, and neither is one a review did not approve, which is listed apart. Of those
    /// a search finds, while one is typed, as a heading of the shapes counts.
    pub fn diagrams_under(&self, folder: &Path, registry: Option<&Registry>) -> usize {
        fn under<'a>(nodes: &'a [wb::Node], folder: &Path) -> Option<&'a [wb::Node]> {
            nodes.iter().find_map(|n| match n {
                wb::Node::Folder { path, children, .. } if path == folder => Some(children.as_slice()),
                wb::Node::Folder { path, children, .. } if folder.starts_with(path) => under(children, folder),
                _ => None,
            })
        }
        let filter = self.filter.trim().to_ascii_lowercase();
        let mut files = Vec::new();
        listed(under(&self.nodes, folder).unwrap_or_default(), &|f| self.show_all || self.portfolio.has(f), &mut files);
        files
            .iter()
            .filter(|(path, page)| !page && !registry.is_some_and(|r| r.not_approved.contains(path)))
            .filter(|(path, _)| filter.is_empty() || path.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().contains(&filter)))
            .count()
    }

    pub fn is_picked(&self, path: &Path) -> bool {
        self.picked.iter().any(|e| e.path == path)
    }

    /// Pick a file or a folder, or put it back.
    pub fn pick(&mut self, entry: wb::Entry, on: bool) {
        self.picked.retain(|e| e.path != entry.path);
        if on {
            self.picked.push(entry);
        }
    }

    /// Something on disk went from one path to another: what is picked at it, or under
    /// it, is picked where it now is.
    pub fn picks_moved(&mut self, from: &Path, to: &Path) {
        for e in &mut self.picked {
            if let Ok(rest) = e.path.strip_prefix(from) {
                e.path = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
            }
        }
    }

    pub fn toggle_expanded(&mut self, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_path_buf());
        }
    }

    pub fn expand(&mut self, path: &Path) {
        self.expanded.insert(path.to_path_buf());
    }

    pub fn toggle_group(&mut self, id: GroupId) {
        if !self.groups.remove(&id) {
            self.groups.insert(id);
        }
    }

    /// Whether a fold is in the set: open, for all but an object type's actions.
    pub fn lists(&self, id: &GroupId) -> bool {
        self.groups.contains(id)
    }

    pub fn expand_group(&mut self, id: GroupId) {
        match id.shut_in_the_set() {
            true => drop(self.groups.remove(&id)),
            false => drop(self.groups.insert(id)),
        }
    }

    pub fn move_by(&mut self, delta: isize, registry: Option<&Registry>) {
        let n = self.count(registry);
        self.sel = if n == 0 { 0 } else { (self.sel as isize + delta).rem_euclid(n as isize) as usize };
        self.off_the_gap(delta, registry);
    }

    /// `^d`/`^u`'s jump, and the wheel's step — clamped, not wrapped like `move_by`: landing
    /// past either end and coming round would leap clear across the tree instead of paging
    /// through it.
    pub fn page_by(&mut self, delta: isize, registry: Option<&Registry>) {
        let n = self.count(registry);
        self.sel = if n == 0 { 0 } else { (self.sel as isize + delta).clamp(0, n as isize - 1) as usize };
        self.off_the_gap(delta, registry);
    }

    /// The cursor kept on a row there is, after the list has changed under it — a file
    /// deleted, the folder read again.
    pub fn keep_in_range(&mut self, registry: Option<&Registry>) {
        self.sel = self.sel.min(self.count(registry).saturating_sub(1));
        self.off_the_gap(1, registry);
    }

    /// The cursor put back on the row it was on — `was` — after the list has changed
    /// under it without a key being pressed: a row found added above it by the watch
    /// would otherwise move the cursor to its neighbour, under a hand about to press
    /// `d`. A row that is no longer there leaves the cursor where it is, in range.
    pub fn stay_on(&mut self, was: Option<&Row>, registry: Option<&Registry>) {
        let same = |row: &Row, was: &Row| match (&row.kind, &was.kind) {
            (RowKind::Folder { .. }, RowKind::Folder { .. }) | (RowKind::Diagram, RowKind::Diagram) | (RowKind::Page, RowKind::Page) => row.path == was.path,
            (RowKind::Group { id: a, .. }, RowKind::Group { id: b, .. }) => a == b,
            (RowKind::Element { key: a, .. }, RowKind::Element { key: b, .. }) => a == b && row.depth == was.depth,
            (RowKind::Sighting { key: a }, RowKind::Sighting { key: b }) => a == b && row.path == was.path && row.depth == was.depth,
            _ => false,
        };
        if let Some(at) = was.and_then(|was| self.rows(registry).iter().position(|row| same(row, was))) {
            self.sel = at;
        }
        self.keep_in_range(registry);
    }

    /// The gap between the files and the elements is in the list — a row is a line, and the
    /// draw and a click count on that — but it is nothing to stand on: a move that lands
    /// there goes one further the way it was going. There is always a row either side of it.
    fn off_the_gap(&mut self, delta: isize, registry: Option<&Registry>) {
        if self.root.is_some() && self.selected(registry).is_some_and(|r| r.kind == RowKind::Gap) {
            self.sel = if delta < 0 { self.sel - 1 } else { self.sel + 1 };
        }
    }

    /// How many rows of the list fit in a panel drawn at `area` — a page, for `page_by`.
    pub fn page_size(&self, area: Rect) -> usize {
        self.list(area).height as usize
    }

    /// `/`'s typing. The cursor goes back to the top, so a narrower (or wider) list never
    /// leaves it past the end or on a row that has nothing to do with the one it was on.
    pub fn retype(&mut self, f: impl FnOnce(&mut super::input::Input)) {
        f(&mut self.filter);
        self.sel = 0;
    }

    /// A key of the search's cursor — the arrows along it, `home`, `end`, `delete` —
    /// given to it. Whether it was one. What `delete` takes is a change to what is
    /// searched for, and the cursor goes back to the top as for a letter typed.
    pub fn cursor_key(&mut self, k: crossterm::event::KeyEvent) -> bool {
        let before = self.filter.to_string();
        let was = self.filter.key(k);
        if self.filter.as_str() != before {
            self.sel = 0;
        }
        was
    }

    /// Whether the `/` line is showing, above the rows.
    fn searching(&self) -> bool {
        self.root.is_some() && (self.filtering || !self.filter.is_empty())
    }

    /// Where the rows go in a panel drawn at `area`: under the title strip and the `/` line
    /// when there is one, over the hint line, a column in from either side. One function, so
    /// the draw and a page's size cannot disagree about how many rows there is room for.
    fn list(&self, area: Rect) -> Rect {
        let above = 1 + self.searching() as u16;
        Rect { x: area.x + 1, y: area.y + above, width: area.width.saturating_sub(2), height: area.height.saturating_sub(above + 1) }
    }

    /// The first row shown, given how many there are and how many fit ([`chrome::Scroll`]):
    /// the wheel moves the list, and the cursor moving brings it back into view.
    fn scroll(&self, n: usize, view: usize) -> usize {
        self.scroll.offset(self.sel, n, view)
    }

    /// The row at a screen cell, and where it is — not the title strip, the hint line, the
    /// `/` line or a name being typed, none of which is a row.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn row_at(&self, col: u16, row: u16) -> Option<usize> {
        self.hovered(col, row).map(|(_, i)| i)
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub path: PathBuf,
    pub depth: usize,
    pub name: String,
    pub kind: RowKind,
}

impl Row {
    /// This row without what is under it — what `wb::rename`, `move_to` and `delete` take.
    /// `None` for a row of the elements section: an element is read out of the diagrams
    /// that draw it, and is no file or folder to rename, move or delete.
    pub fn entry(&self) -> Option<wb::Entry> {
        let kind = match self.kind {
            RowKind::Folder { .. } => wb::NodeKind::Folder,
            RowKind::Diagram => wb::NodeKind::Diagram,
            RowKind::Page => wb::NodeKind::Page,
            // A sighting has a file's path and is still no file to rename or delete from
            // here: it is the shape's row, said of one diagram.
            RowKind::Gap | RowKind::Group { .. } | RowKind::Element { .. } | RowKind::Sighting { .. } => return None,
        };
        Some(wb::Entry { path: self.path.clone(), name: self.name.clone(), kind })
    }
}

/// What a row is. The first two are on disk and have a path; the rest are the elements
/// section, and have none.
#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Folder { expanded: bool },
    Diagram,
    /// A markdown file: `enter` reads it.
    Page,
    /// The empty line between the files and the elements. Spacing carries the structure
    /// here, as everywhere in the app's chrome: no rule is drawn.
    Gap,
    /// "shapes", a layer under it, or a kind under that — and how many of the
    /// workbench's shapes are in it: every shape, of that layer, of that kind, in that
    /// type group. Of those a search finds, while one is typed.
    Group { id: GroupId, expanded: bool, count: usize },
    /// One distinct element, and how many diagrams draw it. `actions` is an object type's:
    /// `None` when no action manages it, else whether they are showing under it.
    Element { key: registry::Key, seen_in: usize, actions: Option<bool> },
    /// A diagram that draws the shape above it — the row's `path` is the file, its name
    /// the file from the workbench's folder down. `enter` opens it on the shape.
    Sighting { key: registry::Key },
}

/// The tree's rows, folded as `expanded` has them — or, while `filter` (already lowercased
/// and trimmed) is not empty, by the search's rule instead: the folds are ignored, and only a
/// folder on a path to a match, or a diagram that matches, is shown at all. A folder
/// `shown` says no to is not a row, and neither is anything in it: the search does not
/// reach into a folder that is not listed.
pub fn rows(nodes: &[wb::Node], expanded: &HashSet<PathBuf>, filter: &str, shown: &dyn Fn(&Path) -> bool) -> Vec<Row> {
    let mut out = Vec::new();
    walk(nodes, 0, expanded, filter, shown, &mut out);
    out
}

fn walk(nodes: &[wb::Node], depth: usize, expanded: &HashSet<PathBuf>, filter: &str, shown: &dyn Fn(&Path) -> bool, out: &mut Vec<Row>) {
    for n in nodes {
        match n {
            wb::Node::Folder { path, name, children } => {
                if !shown(path) {
                    continue;
                }
                let matches = filter.is_empty() || name.to_ascii_lowercase().contains(filter) || any_match(children, filter, shown);
                if !matches {
                    continue;
                }
                let open = expanded.contains(path) || !filter.is_empty();
                out.push(Row { path: path.clone(), depth, name: name.clone(), kind: RowKind::Folder { expanded: open } });
                if open {
                    walk(children, depth + 1, expanded, filter, shown, out);
                }
            }
            wb::Node::Diagram { path, name } => {
                if filter.is_empty() || name.to_ascii_lowercase().contains(filter) {
                    out.push(Row { path: path.clone(), depth, name: name.clone(), kind: RowKind::Diagram });
                }
            }
            wb::Node::Page { path, name } => {
                if filter.is_empty() || name.to_ascii_lowercase().contains(filter) {
                    out.push(Row { path: path.clone(), depth, name: name.clone(), kind: RowKind::Page });
                }
            }
        }
    }
}

impl State {
    /// Every diagram and page in the portfolio, each with whether it is a page, in the
    /// tree's order — what `^p` finds among. Not the folders `.` shows beside them: those
    /// are on the disk and not in the workbench.
    pub fn portfolio_files(&self) -> Vec<(PathBuf, bool)> {
        let mut files = Vec::new();
        listed(&self.nodes, &|folder| self.portfolio.has(folder), &mut files);
        files
    }
}

/// Every diagram and page under the folders `shown` says yes to, each with whether it is
/// a page: the files, out of their folders, for a panel that files them another way.
fn listed(nodes: &[wb::Node], shown: &dyn Fn(&Path) -> bool, out: &mut Vec<(PathBuf, bool)>) {
    for n in nodes {
        match n {
            wb::Node::Folder { path, children, .. } => {
                if shown(path) {
                    listed(children, shown, out);
                }
            }
            wb::Node::Diagram { path, .. } => out.push((path.clone(), false)),
            wb::Node::Page { path, .. } => out.push((path.clone(), true)),
        }
    }
}

fn any_match(nodes: &[wb::Node], filter: &str, shown: &dyn Fn(&Path) -> bool) -> bool {
    nodes.iter().any(|n| match n {
        wb::Node::Folder { path, name, children } => shown(path) && (name.to_ascii_lowercase().contains(filter) || any_match(children, filter, shown)),
        wb::Node::Diagram { name, .. } | wb::Node::Page { name, .. } => name.to_ascii_lowercase().contains(filter),
    })
}

/// By what it is known as after its name: two of one name (an API name apart) would
/// otherwise come out in whichever order the map held them this run.
/// A file's name where it is named by its path: from the workbench's folder, with `/`
/// between its parts on every system. `Path::display` writes the system's own separator,
/// so on Windows a row read `billing\begun.json` beside folders whose rows end in `/`.
fn named_from(root: Option<&Path>, path: &Path) -> String {
    let rel = root.and_then(|root| path.strip_prefix(root).ok()).unwrap_or(path);
    if rel.is_absolute() {
        return rel.display().to_string();
    }
    rel.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn by_name(mut entries: Vec<&registry::Entry>) -> Vec<&registry::Entry> {
    entries.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.key.token().cmp(&b.key.token())));
    entries
}

/// The elements section's rows: "shapes", then the layers that have anything, then the
/// kinds of each that have anything, then the elements of each kind by name — folded as
/// `open` has them, or, while `filter` (already lowercased and trimmed) is not empty, every
/// path down to an element whose name matches. Nothing at all when nothing would be listed.
///
/// The layers and their kinds are read off the ontology's own lists, in its order, so a
/// layer here is the layer the legend names and a kind is filed under the layer it is on.
///
/// Two kinds are filed further, as the export itself has them. Object types are under the
/// export's type groups — one in two groups is under both, one in none (or hand-drawn) is
/// under `(ungrouped)`, and with no export there are no groups and the list is flat. An
/// action is under each object type it manages, and not under "Action Type" as well: only
/// one that manages nothing listed is left there. A search finds an action where it is, so
/// an object type one of whose actions matches is shown for it.
///
/// Under a shape whose diagrams are asked for (`GroupId::Drawn`), a row for each file that
/// draws it, before its actions. A search does not open these: it is of names, and a
/// file's name is found among the files above.
fn element_rows(reg: &Registry, open: &HashSet<GroupId>, filter: &str, root: Option<&Path>) -> Vec<Row> {
    let matches = |e: &registry::Entry| filter.is_empty() || e.name.to_ascii_lowercase().contains(filter);
    // An object type's actions that would be listed under it, by name.
    let actions_of = |object: &registry::Entry| by_name(reg.actions_of(&object.key).into_iter().filter(|a| matches(a)).collect());
    // What each kind lists directly under itself (or, for object types, under its groups) —
    // worked out in one pass over the entries, and asked of from here on. This runs on
    // every frame the panel is drawn, so nothing below goes back over the entries.
    let mut listed: std::collections::HashMap<ShapeKind, Vec<&registry::Entry>> = std::collections::HashMap::new();
    // How many shapes there are of each kind: every one, an action listed under its
    // object type as much as one listed by itself — a count is of what the workbench
    // has, not of the rows that happen to be under a heading.
    let mut counted: std::collections::HashMap<ShapeKind, usize> = std::collections::HashMap::new();
    for e in reg.entries.values() {
        if matches(e) {
            *counted.entry(e.key.kind).or_default() += 1;
        }
        let lists = match e.key.kind {
            // With no search every object type is listed; with one, one of whose actions
            // matches is listed for it.
            ShapeKind::ObjectType => matches(e) || reg.actions_of(&e.key).into_iter().any(matches),
            ShapeKind::ActionType => matches(e) && !reg.is_nested(&e.key),
            _ => matches(e),
        };
        if lists {
            listed.entry(e.key.kind).or_default().push(e);
        }
    }
    let mut out = Vec::new();
    if listed.is_empty() {
        return out;
    }
    let group = |id: GroupId, name: &str, depth: usize, count: usize| {
        let expanded = open.contains(&id) || !filter.is_empty();
        (expanded, Row { path: PathBuf::new(), depth, name: name.to_string(), kind: RowKind::Group { id, expanded, count } })
    };
    let of_kind = |k: ShapeKind| counted.get(&k).copied().unwrap_or(0);
    let of_layer = |l: Layer| ShapeKind::ALL.into_iter().filter(|k| k.layer() == l).map(of_kind).sum::<usize>();
    // The diagrams that draw an element, when they are asked for: a row a file.
    let sightings = |e: &registry::Entry, depth: usize, out: &mut Vec<Row>| {
        if !open.contains(&GroupId::Drawn(e.key.token())) {
            return;
        }
        for path in &e.seen_paths {
            let name = named_from(root, path);
            out.push(Row { path: path.clone(), depth, name, kind: RowKind::Sighting { key: e.key.clone() } });
        }
    };
    // An element, and under an object type its actions unless they are folded away.
    let element = |e: &registry::Entry, depth: usize, out: &mut Vec<Row>| {
        let under = if e.key.kind == ShapeKind::ObjectType { actions_of(e) } else { Vec::new() };
        let showing = under.is_empty() || !filter.is_empty() || !open.contains(&GroupId::Actions(e.key.token()));
        let actions = (!under.is_empty()).then_some(showing);
        out.push(Row { path: PathBuf::new(), depth, name: e.name.clone(), kind: RowKind::Element { key: e.key.clone(), seen_in: e.seen_in, actions } });
        sightings(e, depth + 1, out);
        if showing {
            for a in under {
                out.push(Row { path: PathBuf::new(), depth: depth + 1, name: a.name.clone(), kind: RowKind::Element { key: a.key.clone(), seen_in: a.seen_in, actions: None } });
                sightings(a, depth + 2, out);
            }
        }
    };
    let (root_open, root) = group(GroupId::Root, "shapes", 0, counted.values().sum());
    out.push(root);
    if !root_open {
        return out;
    }
    for layer in Layer::ALL {
        let kinds: Vec<ShapeKind> = ShapeKind::ALL.into_iter().filter(|k| k.layer() == layer && listed.contains_key(k)).collect();
        if kinds.is_empty() {
            continue;
        }
        let (layer_open, row) = group(GroupId::Layer(layer), layer.name(), 1, of_layer(layer));
        out.push(row);
        if !layer_open {
            continue;
        }
        for kind in kinds {
            let (kind_open, row) = group(GroupId::Kind(kind), kind.name(), 2, of_kind(kind));
            out.push(row);
            if !kind_open {
                continue;
            }
            let entries = by_name(listed.remove(&kind).unwrap_or_default());
            let groups = reg.type_groups();
            if kind != ShapeKind::ObjectType || groups.is_empty() {
                for e in entries {
                    element(e, 3, &mut out);
                }
                continue;
            }
            // The export's groups in its own order, then whatever it files nowhere — a
            // type drawn by hand, most often — with the export's own ungrouped, last. The
            // entries are in name order already, so each shelf is too.
            let mut shelves: Vec<(&str, Vec<&registry::Entry>)> = groups.iter().map(|(name, _)| (name.as_str(), Vec::new())).collect();
            let mut loose: Vec<&registry::Entry> = Vec::new();
            for e in entries {
                let mut filed = false;
                for (shelf, (_, members)) in shelves.iter_mut().zip(groups) {
                    if members.contains(&e.key) {
                        shelf.1.push(e);
                        filed = true;
                    }
                }
                if !filed {
                    loose.push(e);
                }
            }
            match shelves.iter_mut().find(|(name, _)| *name == UNGROUPED) {
                Some((_, held)) => *held = by_name(held.iter().copied().chain(loose).collect()),
                None => shelves.push((UNGROUPED, loose)),
            }
            for (name, held) in shelves {
                if held.is_empty() {
                    continue;
                }
                let (shelf_open, row) = group(GroupId::TypeGroup(name.to_string()), name, 3, held.len());
                out.push(row);
                if shelf_open {
                    for e in held {
                        element(e, 4, &mut out);
                    }
                }
            }
        }
    }
    out
}

/// The heading of the diagrams a review did not approve: the decision's own words.
pub const NOT_APPROVED: &str = "not approved";

/// What the title strip says before the folder.
const TITLE: &str = "workbench — ";

pub struct Browser<'a> {
    pub state: &'a State,
    /// The app's, not the panel's — see the top of this file.
    pub registry: Option<&'a Registry>,
}

impl Widget for Browser<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.drawn.borrow_mut().clear();
        // The folder's path kept at its end: in forty columns the start of an absolute path
        // is the same for every workbench there is, and the end is which one this is.
        // The pin sits at the end of the title strip, and the path gives it the room.
        // A circle, filled while it holds — the dot `:tree` and the unsaved mark already
        // use, so it is drawn wherever they are.
        let pin = if s.pinned { " ● " } else { " ○ " };
        let pin_w = Span::raw(pin).width();
        // What the workbench is called comes before the folder: the path is cut to fit, and the
        // word is what says where you are.
        let which = s.which.as_ref().map(|w| format!("{w}: ")).unwrap_or_default();
        let title = match &s.root {
            Some(root) => format!("{TITLE}{which}{}", fit_end(&root.display().to_string(), (area.width as usize).saturating_sub(TITLE.chars().count() + which.chars().count() + 1 + pin_w))),
            None => format!("{TITLE}pick one"),
        };
        let inner = chrome::panel(buf, area, &title, theme::t().aqua);
        s.pin_at.set(None);
        if area.width as usize > pin_w && area.height > 0 {
            let at = Rect { x: area.right() - pin_w as u16, y: area.y, width: pin_w as u16, height: 1 };
            let style = Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold();
            buf.set_string(at.x, at.y, pin, style);
            s.pin_at.set(Some(at));
        }
        // The panel is one column of forty: the hint names what there is room for, and the
        // manual (:help workbench) has every key.
        let picked = format!(" {} picked — drag to a folder, esc lets go", s.picked.len());
        let hint = match (s.filtering, &s.editing, &s.grabbed, &s.root) {
            _ if s.blurred => " click here for its keys — W hides it",
            (true, _, _, _) => " type — enter keeps it, esc clears",
            (false, Some(_), _, _) => " type a name — enter, or esc",
            (false, None, Some(_), _) => " to a folder, then p — esc cancels",
            (false, None, None, _) if !s.picked.is_empty() => &picked,
            (false, None, None, Some(_)) => " enter i  n F N  r m p d  . + -  / g/",
            (false, None, None, None) => " j/k move  enter opens it  esc closes",
        };
        let body = chrome::hint(buf, inner, hint);
        if body.height < 2 {
            return;
        }
        let list = s.list(area);
        // The cursor's row is solid while the panel has the keys, and only tinted while the
        // diagram has them: the solid row is where the next key lands.
        let selected = if s.blurred { Style::new().fg(theme::t().ink).bg(theme::t().hover) } else { Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold() };

        if s.root.is_none() {
            if s.recents.is_empty() {
                Paragraph::new(Line::styled(" none opened yet — :workbench <path>", Style::new().fg(theme::t().dim))).render(list, buf);
                return;
            }
            let view = list.height as usize;
            let off = s.scroll(s.recents.len(), view);
            let mut lines: Vec<Line> = Vec::new();
            for (k, (i, p)) in s.recents.iter().enumerate().skip(off).take(view).enumerate() {
                let on = i == s.sel;
                s.drawn.borrow_mut().push((Rect { y: list.y + k as u16, height: 1, ..list }, i));
                let text = format!("{}{}", chrome::marker(on), p.display());
                lines.push(Line::styled(fit_end(&text, list.width as usize), if on { selected } else { Style::new().fg(theme::t().ink) }));
            }
            Paragraph::new(lines).render(list, buf);
            return;
        }

        if s.searching() {
            // The cursor is in it while it is typed; left, it is what is searched for.
            let prompt = " /";
            Paragraph::new(Line::styled(prompt, Style::new().fg(theme::t().aqua).bold())).render(Rect { y: list.y - 1, height: 1, ..list }, buf);
            let from = list.x + prompt.chars().count() as u16;
            let room = list.right().saturating_sub(from) as usize;
            match s.filtering {
                true => s.filter.paint(buf, from, list.y - 1, room, super::input::typed()),
                false => s.filter.show(buf, from, list.y - 1, room, super::input::typed()),
            }
        }
        let all = s.rows(self.registry);
        let mut lines: Vec<Line> = Vec::new();
        // The name being typed: how far into its row it is, and which row that is.
        let mut field: Option<(usize, usize)> = None;
        if all.is_empty() && s.editing.is_none() && !s.filter.is_empty() {
            lines.push(Line::styled(format!(" nothing matches {:?}", s.filter.as_str()), Style::new().fg(theme::t().red)));
        } else if all.is_empty() && s.editing.is_none() {
            lines.push(Line::styled(" empty — n adds a diagram, F a frame, N a folder", Style::new().fg(theme::t().dim)));
        }
        // A new name is typed on a line of its own under the rows, which costs the list one.
        let naming = matches!(s.editing, Some((Typing::NewFolder, _)));
        let view = (list.height as usize).saturating_sub(naming as usize);
        let off = s.scroll(all.len(), view);
        for (k, (i, row)) in all.iter().enumerate().skip(off).take(view).enumerate() {
            let on = i == s.sel;
            // The gap is a line and no row: nothing to click, nothing to tint.
            if row.kind == RowKind::Gap {
                lines.push(Line::raw(""));
                continue;
            }
            s.drawn.borrow_mut().push((Rect { y: list.y + k as u16, height: 1, ..list }, i));
            // A sighting has its diagram's path, and is not the row that was taken hold of.
            let grabbed = s.grabbed.as_ref().is_some_and(|g| g.path == row.path) && !matches!(row.kind, RowKind::Sighting { .. });
            let indent = "  ".repeat(row.depth);
            let glyph = match row.kind {
                RowKind::Folder { expanded: true } | RowKind::Group { expanded: true, .. } => "▾",
                RowKind::Folder { expanded: false } | RowKind::Group { expanded: false, .. } => "▸",
                RowKind::Diagram | RowKind::Sighting { .. } => "▪",
                // A page is a file too, and not a diagram: the same square, hollow.
                RowKind::Page => "▫",
                // An object type with actions under it says so, and which way it is folded.
                RowKind::Element { actions: Some(true), .. } => "◆▾",
                RowKind::Element { actions: Some(false), .. } => "◆▸",
                RowKind::Element { .. } => "◆",
                RowKind::Gap => "",
            };
            // A folder says it is one by how its name ends, the way a path does: the arrow
            // in front is the fold, and "shapes" and its groups have that too. One that is
            // not in the portfolio — shown only after `.` — is dim, and says so at its end.
            let folder = matches!(row.kind, RowKind::Folder { .. });
            let outside = folder && !s.portfolio.has(&row.path);
            // Marked as no longer the one to use: said, and struck through below.
            let deprecated = row.kind == RowKind::Diagram && self.registry.is_some_and(|r| r.deprecated.contains(&row.path));
            // Marked as a proposal: its name ends in the mark a row wears for not being
            // settled (`Status::TRYING`), as a property's row does.
            let experimental = row.kind == RowKind::Diagram && self.registry.is_some_and(|r| r.experimental.contains(&row.path));
            let text = match (&s.editing, on, &row.kind) {
                // Its words and a cell for the cursor after them: painted over below.
                (Some((Typing::Rename, t)), true, _) => {
                    field = Some((format!(" {indent}{glyph} ").chars().count(), k));
                    format!(" {indent}{glyph} {t} ")
                }
                _ if deprecated => format!(" {indent}{glyph} {} (deprecated)", row.name),
                _ if experimental => format!(" {indent}{glyph} {} {} experimental", row.name, crate::model::Status::TRYING),
                // How many diagrams draw it, when it is more than one: worth a look for drift.
                (_, _, RowKind::Element { seen_in, .. }) if *seen_in > 1 => format!(" {indent}{glyph} {} ({seen_in})", row.name),
                _ if folder => format!(" {indent}{glyph} {}/", row.name),
                _ => format!(" {indent}{glyph} {}", row.name),
            };
            let base = match row.kind {
                RowKind::Folder { .. } if outside => theme::t().dim,
                RowKind::Folder { .. } | RowKind::Group { .. } => theme::t().yellow,
                RowKind::Sighting { .. } => theme::t().muted,
                RowKind::Diagram | RowKind::Page | RowKind::Element { .. } | RowKind::Gap => theme::t().ink,
            };
            // A picked row is tinted across its whole width, as the cursor's is solid: a
            // sighting has its diagram's path and is not the row that was picked.
            let picked = !on && s.is_picked(&row.path) && row.entry().is_some();
            let style = match (on, grabbed) {
                (true, _) => selected,
                (false, _) if picked => Style::new().fg(theme::t().bright).bg(theme::t().hover).bold(),
                (false, true) => Style::new().fg(theme::t().green).italic(),
                (false, false) if deprecated => Style::new().fg(theme::t().dim).add_modifier(Modifier::CROSSED_OUT),
                (false, false) => Style::new().fg(base),
            };
            // What the rest of the row is drawn on: the cursor's ground, a pick's, or none.
            let ground = if on { Some(selected) } else if picked { Some(style) } else { None };
            // What kind of diagram the file is, at the end of its row: a word for each kind
            // of tab it holds, each in its own colour. Not while its name is being typed.
            let marks = match (row.kind == RowKind::Diagram, &s.editing, on) {
                (false, Some((Typing::Rename, _)), true) => Vec::new(),
                (false, ..) if outside => vec![(NOT_IN, theme::t().dim)],
                (false, ..) if row.kind == RowKind::Page => vec![("md", theme::t().muted)],
                (false, ..) | (true, Some((Typing::Rename, _)), true) => Vec::new(),
                _ => kind_marks(self.registry.and_then(|r| r.kinds.get(&row.path)).map_or(&[][..], Vec::as_slice)),
            };
            // And where the file is in being reviewed, where the files are not filed by
            // it: a tick, a cross, a pencil or a dash at the row's end, in its colour.
            let mut marks = marks;
            let renaming = on && matches!(s.editing, Some((Typing::Rename, _)));
            // A diagram's own review — or, on a folder's row, the folder's review of its
            // portfolio, where one is begun.
            let reviewed = match &row.kind {
                RowKind::Diagram if s.as_files => self.registry.and_then(|r| r.reviews.get(&row.path)),
                RowKind::Folder { .. } if !outside => self.registry.and_then(|r| r.folder_reviews.get(&row.path)),
                _ => None,
            };
            if let (false, Some(state)) = (renaming, reviewed) {
                use crate::model::ReviewState as R;
                marks.push((state.mark(), match state {
                    R::Approved => theme::t().green,
                    R::NotApproved => theme::t().red,
                    R::InProgress => theme::t().yellow,
                    R::NoReview => theme::t().dim,
                }));
            }
            let room = list.width as usize;
            // A heading of the shapes ends in how many shapes are under it, set to the
            // right-hand edge so the numbers of a level read down as a column.
            // A folder's ends the same way, in how many diagrams are under it.
            let count = match row.kind {
                RowKind::Group { count, .. } => Some(count),
                RowKind::Folder { .. } if !outside && !renaming => Some(s.diagrams_under(&row.path, self.registry)),
                _ => None,
            };
            if let Some(count) = count {
                let count = format!("{count} ");
                // A folder's review of its portfolio is marked before the count: the mark
                // is the folder's, and the numbers still read down as a column.
                let marked: usize = marks.iter().map(|(word, _)| word.chars().count() + 1).sum();
                let ends = count.chars().count() + marked;
                if room >= ends + 8 {
                    let name = fit(&text, room - ends - 1);
                    let pad = " ".repeat(room - ends - name.chars().count());
                    let mut spans = vec![Span::styled(name, style), Span::styled(pad, ground.unwrap_or_default())];
                    for (word, colour) in &marks {
                        spans.push(Span::styled(format!("{word} "), ground.unwrap_or(Style::new().fg(*colour))));
                    }
                    spans.push(Span::styled(count, ground.unwrap_or(Style::new().fg(theme::t().muted))));
                    lines.push(Line::from(spans));
                    continue;
                }
            }
            let marked: usize = marks.iter().map(|(word, _)| word.chars().count() + 1).sum();
            if marks.is_empty() || room < marked + 8 {
                // A picked row's ground runs to the panel's edge, as its marks' would.
                let name = fit(&text, room);
                let pad = " ".repeat(if picked { room.saturating_sub(name.chars().count()) } else { 0 });
                lines.push(Line::from(vec![Span::styled(name, style), Span::styled(pad, style)]));
                continue;
            }
            let name = fit(&text, room - marked);
            let pad = " ".repeat(room - marked - name.chars().count());
            let mut spans = vec![Span::styled(name, style), Span::styled(pad, ground.unwrap_or_default())];
            for (word, colour) in marks {
                spans.push(Span::styled(format!(" {word}"), ground.unwrap_or(Style::new().fg(colour))));
            }
            lines.push(Line::from(spans));
        }
        if let Some((Typing::NewFolder, t)) = &s.editing {
            field = Some((NEW_FOLDER.chars().count(), lines.len()));
            lines.push(Line::styled(format!("{NEW_FOLDER}{t} "), Style::new().fg(theme::t().green).bold()));
        }
        Paragraph::new(lines).render(list, buf);
        if let (Some((at, row)), Some((_, typed))) = (field, &s.editing) {
            typed.over(buf, (list.x, list.y + row as u16), at, (list.right(), list.bottom()));
        }
    }
}

/// What the row of a folder that is not in the portfolio ends in.
pub const NOT_IN: &str = "not in portfolio";

/// The words a diagram's row ends in, and the colour of each: one for each kind of tab the
/// file holds (`Registry::kinds`). Short, since the panel is narrow and the name is what
/// the row is for — `arch`, `frame`, `sum`, `free`; the manual says what each is.
fn kind_marks(kinds: &[&'static str]) -> Vec<(&'static str, Color)> {
    kinds
        .iter()
        .map(|kind| match *kind {
            "frame" => ("frame", theme::t().aqua),
            "summary" => ("sum", theme::t().green),
            "freeform" => ("free", theme::t().sand),
            _ => ("arch", theme::t().structure),
        })
        .collect()
}

/// A row cut to the room there is, the cut marked: a name is told apart by how it starts.
fn fit(s: &str, room: usize) -> String {
    super::chrome::fit(s, room)
}

/// The same, keeping the end: a path is told apart by its last folder, and what is being
/// typed is typed at the end.
/// What the row a new folder is named on begins with.
const NEW_FOLDER: &str = " new folder: ";

fn fit_end(s: &str, room: usize) -> String {
    super::chrome::fit_end(s, room)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<wb::Node> {
        vec![
            wb::Node::Folder {
                path: "/root/Billing".into(),
                name: "Billing".into(),
                children: vec![wb::Node::Diagram { path: "/root/Billing/Overview.json".into(), name: "Overview.json".into() }],
            },
            wb::Node::Diagram { path: "/root/aaa.json".into(), name: "aaa.json".into() },
        ]
    }

    /// A panel on the sample tree — `opened` scans a folder that is not there, and the
    /// sample stands in for what it would have found.
    fn on_sample() -> State {
        let mut st = State::opened(PathBuf::from("/root"));
        st.nodes = sample();
        st
    }

    fn draw(st: &State, w: u16, h: u16) -> String {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        Browser { state: st, registry: None }.render(area, &mut buf);
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect()
    }

    #[test]
    fn a_folded_folder_hides_its_children_until_expanded() {
        let expanded = HashSet::new();
        let closed = rows(&sample(), &expanded, "", &|_| true);
        assert_eq!(closed.len(), 2, "Billing folded, plus the top-level diagram");
        assert!(matches!(closed[0].kind, RowKind::Folder { expanded: false }));

        let mut expanded = HashSet::new();
        expanded.insert(PathBuf::from("/root/Billing"));
        let opened = rows(&sample(), &expanded, "", &|_| true);
        assert_eq!(opened.len(), 3);
        assert_eq!(opened[1].name, "Overview.json");
        assert_eq!(opened[1].depth, 1);
    }

    #[test]
    fn a_search_ignores_fold_state_and_shows_every_matching_path() {
        // Billing is folded, but searching for its own child must still reveal it.
        let found = rows(&sample(), &HashSet::new(), "overview", &|_| true);
        assert_eq!(found.len(), 2, "Billing (a path to the match) plus the match itself");
        assert!(matches!(found[0].kind, RowKind::Folder { expanded: true }), "forced open by the search");
        assert_eq!(found[1].name, "Overview.json");

        // A query matching nothing at all shows nothing, not everything.
        assert!(rows(&sample(), &HashSet::new(), "nothing-like-this", &|_| true).is_empty());
    }

    #[test]
    fn current_dir_is_the_selected_folder_or_a_diagram_s_own_parent_or_the_root() {
        let mut st = on_sample();
        st.sel = 0;
        assert_eq!(st.current_dir(None), Some(PathBuf::from("/root/Billing")), "a folder row: itself");
        st.sel = 1;
        assert_eq!(st.current_dir(None), Some(PathBuf::from("/root")), "a diagram row: its own parent");
        st.nodes = Vec::new();
        assert_eq!(st.current_dir(None), Some(PathBuf::from("/root")), "nothing selected: the root");
    }

    #[test]
    fn selection_wraps_and_a_page_does_not() {
        let mut s = State::recents((0..3).map(|i| PathBuf::from(format!("/w{i}"))).collect());
        s.move_by(-1, None);
        assert_eq!(s.sel, 2);
        s.move_by(1, None);
        assert_eq!(s.sel, 0);
        s.page_by(-5, None);
        assert_eq!(s.sel, 0, "a page stops at the top");
        s.page_by(5, None);
        assert_eq!(s.sel, 2, "and at the bottom");
        let mut none = State::recents(Vec::new());
        none.move_by(1, None);
        none.page_by(1, None);
        assert_eq!(none.sel, 0, "nothing to walk: stays put rather than dividing by zero");
    }

    #[test]
    fn recents_starts_with_no_root_and_expand_and_toggle_each_flip_a_fold() {
        let st = State::recents(vec![PathBuf::from("/a")]);
        assert!(st.root.is_none(), "no folder chosen yet");
        assert_eq!(st.recents, vec![PathBuf::from("/a")]);

        let mut st = on_sample();
        let p = PathBuf::from("/root/Billing");
        assert!(!st.expanded.contains(&p));
        st.expand(&p);
        assert!(st.expanded.contains(&p));
        st.toggle_expanded(&p);
        assert!(!st.expanded.contains(&p), "toggle closes what expand opened");
        st.toggle_expanded(&p);
        assert!(st.expanded.contains(&p), "toggle opens it again");
    }

    #[test]
    fn a_row_s_own_entry_is_what_move_and_delete_take() {
        let rows = rows(&sample(), &HashSet::new(), "", &|_| true);
        let e = rows[0].entry().expect("a folder is on disk");
        assert_eq!(e.path, PathBuf::from("/root/Billing"));
        assert_eq!(e.kind, wb::NodeKind::Folder);
    }

    #[test]
    fn the_browser_draws_recents_and_a_tree_being_renamed_added_to_and_moved() {
        // No folder chosen yet: the list of those opened before, or the reason there is none.
        let out = draw(&State::recents(Vec::new()), 50, 8);
        assert!(out.contains("none opened yet"), "{out}");
        let out = draw(&State::recents(vec![PathBuf::from("/a"), PathBuf::from("/b")]), 50, 8);
        assert!(out.contains("/a") && out.contains("/b"), "{out}");

        // A real tree, typing a rename, then typing a brand new name.
        let mut st = on_sample();
        st.editing = Some((Typing::Rename, "renamed".into()));
        let out = draw(&st, 50, 8);
        assert!(out.contains("renamed") && !out.contains("Billing"), "typing a rename shows what is typed in the row's place: {out}");
        st.editing = Some((Typing::NewFolder, "fresh".into()));
        let out = draw(&st, 50, 8);
        assert!(out.contains("new folder:") && out.contains("fresh"), "{out}");
        st.editing = None;

        // A row grabbed for a move asks for `p` instead of the usual keys.
        st.grabbed = st.rows(None)[1].entry();
        let out = draw(&st, 50, 8);
        assert!(out.contains("then p"), "{out}");
        st.grabbed = None;

        // The strip names the folder by the end of its path, which is what tells one from another.
        st.root = Some(PathBuf::from("/a/long/way/down/to/the/team/architecture"));
        assert!(draw(&st, 40, 8).contains(" workbench — …o/the/team/architecture ○ "), "{}", draw(&st, 40, 8));
        // An empty folder says how to fill it; a search with no match says so.
        st.nodes = Vec::new();
        assert!(draw(&st, 50, 8).contains("n adds a diagram"));
        st.filter = "zzz".into();
        assert!(draw(&st, 50, 8).contains("nothing matches"));
    }

    #[test]
    fn a_click_finds_the_row_drawn_there_and_not_the_title_or_the_hint() {
        let st = on_sample();
        draw(&st, 50, 10);
        assert_eq!(st.row_at(5, 0), None, "the title strip");
        assert_eq!(st.row_at(5, 1), Some(0), "the first row, right under it");
        assert_eq!(st.row_at(5, 2), Some(1));
        assert_eq!(st.row_at(0, 1), None, "the margin, off the left edge of the rows");
        assert_eq!(st.row_at(5, 3), None, "under the last row");
        assert_eq!(st.row_at(5, 9), None, "the hint line");
    }

    #[test]
    fn a_click_skips_the_search_line_when_one_is_showing() {
        let mut st = on_sample();
        st.filtering = true;
        draw(&st, 50, 10);
        assert_eq!(st.row_at(5, 1), None, "the / line itself, not a row");
        assert_eq!(st.row_at(5, 2), Some(0), "the first real row, one line lower");
        assert_eq!(st.page_size(Rect::new(0, 0, 50, 10)), 7, "and the page is a row shorter for it");
    }

    #[test]
    fn a_click_agrees_with_where_a_long_list_has_scrolled_to() {
        let mut st = State::recents((0..20).map(|i| PathBuf::from(format!("/w{i}"))).collect());
        st.sel = 15;
        let area = Rect::new(0, 0, 50, 10);
        draw(&st, 50, 10);
        // The title strip and the hint line are the only two rows not the list's, so eight
        // rows show — scrolled just far enough to have the cursor's row among them.
        assert_eq!(st.page_size(area), 8);
        let off = st.scroll(20, 8);
        assert_eq!(st.row_at(5, 1), Some(off), "the first row showing is wherever the scroll put it");
        assert_eq!(st.row_at(5, 1 + (15 - off) as u16), Some(15), "the cursor's row is in view, and found where it is");
        assert_eq!(st.drawn.borrow().len(), 8, "a row is drawn for every line of the page, and no more");
    }

    #[test]
    fn standing_on_a_row_already_in_view_does_not_move_the_list_under_the_pointer() {
        let mut st = State::recents((0..20).map(|i| PathBuf::from(format!("/w{i}"))).collect());
        st.sel = 15;
        draw(&st, 50, 10);
        let first = st.row_at(5, 1).unwrap();
        assert_eq!(first, 8, "scrolled until the cursor's row is the last showing");
        // A click — left or right — puts the cursor on the row under it. Every row stays
        // where it was: the one clicked is still under the pointer on the next frame.
        for clicked in [10, 8, 15, 12] {
            st.sel = clicked;
            draw(&st, 50, 10);
            assert_eq!(st.row_at(5, 1), Some(first), "standing on row {clicked} moved the list");
            assert_eq!(st.row_at(5, 1 + (clicked - first) as u16), Some(clicked));
        }
        // Walking off an edge moves it, by as much as that takes and no more.
        st.sel = 7;
        draw(&st, 50, 10);
        assert_eq!(st.row_at(5, 1), Some(7));
        st.sel = 16;
        draw(&st, 50, 10);
        assert_eq!(st.row_at(5, 1), Some(9));
        // And a list that got shorter is not left scrolled past its end.
        st.recents.truncate(5);
        st.sel = 4;
        draw(&st, 50, 10);
        assert_eq!(st.row_at(5, 1), Some(0));
    }

    #[test]
    fn a_long_name_is_cut_at_its_end_and_a_long_path_at_its_start() {
        assert_eq!(fit("abcdefgh", 5), "abcd…");
        assert_eq!(fit_end("abcdefgh", 5), "…efgh");
        assert_eq!(fit("abc", 5), "abc");
        assert_eq!(fit_end("abc", 5), "abc");
    }

    // ─── the elements section ───────────────────────────────────────────────

    use crate::model::Status;
    use crate::registry::{Entry, Ident, Key};

    fn entry(kind: ShapeKind, name: &str, seen_in: usize) -> Entry {
        let key = Key { kind, ident: Ident::Name(name.into()) };
        Entry { key, name: name.into(), rid: None, api_name: None, properties: Vec::new(), status: Status::Active, facts: Default::default(), tags: Default::default(), seen_in, seen_paths: Vec::new(), drawn: Vec::new() }
    }

    fn known() -> Registry {
        let entries = [entry(ShapeKind::ObjectType, "Order", 1), entry(ShapeKind::ObjectType, "Customer", 3), entry(ShapeKind::Storage, "Lake", 1)];
        Registry { entries: entries.into_iter().map(|e| (e.key.clone(), e)).collect(), edges: Vec::new(), ..Default::default() }
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn the_elements_are_under_the_files_folded_by_layer_then_kind_in_the_ontology_s_order() {
        let mut st = on_sample();
        let reg = known();
        assert_eq!(names(&st.rows(None)), ["Billing", "aaa.json"], "with no registry there is no section");
        assert_eq!(names(&st.rows(Some(&reg))), ["Billing", "aaa.json", "", "shapes"], "folded to its one row, a gap above it");

        st.expand_group(GroupId::Root);
        assert_eq!(names(&st.rows(Some(&reg))), ["Billing", "aaa.json", "", "shapes", "infrastructure", "ontology"], "only the layers something is on, lowest first");
        st.expand_group(GroupId::Layer(Layer::Ontology));
        st.expand_group(GroupId::Kind(ShapeKind::ObjectType));
        let rows = st.rows(Some(&reg));
        assert_eq!(names(&rows), ["Billing", "aaa.json", "", "shapes", "infrastructure", "ontology", "Object Type", "Customer", "Order"], "a kind's elements by name");
        assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 0, 0, 0, 1, 1, 2, 3, 3]);
        assert!(matches!(&rows[7].kind, RowKind::Element { key, seen_in: 3, .. } if key.kind == ShapeKind::ObjectType));
        st.toggle_group(GroupId::Layer(Layer::Ontology));
        assert_eq!(st.rows(Some(&reg)).len(), 6, "and a group folds again");

        // An empty registry, or an empty folder, has no gap to draw.
        assert_eq!(st.rows(Some(&Registry { entries: Default::default(), edges: Vec::new(), ..Default::default() })).len(), 2);
        st.nodes = Vec::new();
        assert_eq!(names(&st.rows(Some(&reg)))[0], "shapes", "nothing above it, so nothing to set it apart from");
    }

    #[test]
    fn every_heading_of_the_shapes_says_how_many_are_under_it_at_its_row_s_end() {
        let mut st = on_sample();
        let reg = known();
        let counts = |st: &State| st.rows(Some(&reg)).into_iter().filter_map(|r| match r.kind { RowKind::Group { count, .. } => Some((r.name, count)), _ => None }).collect::<Vec<_>>();
        // Folded to its one row, the total: every shape the workbench has.
        assert_eq!(counts(&st), [("shapes".to_string(), 3)]);
        st.expand_group(GroupId::Root);
        st.expand_group(GroupId::Layer(Layer::Ontology));
        assert_eq!(counts(&st), [("shapes".to_string(), 3), ("infrastructure".to_string(), 1), ("ontology".to_string(), 2), ("Object Type".to_string(), 2)]);
        // A search counts what it finds.
        st.filter = "ord".into();
        assert_eq!(counts(&st), [("shapes".to_string(), 1), ("ontology".to_string(), 1), ("Object Type".to_string(), 1)]);
        st.filter.clear();
        // Drawn: the number at the right-hand end of the heading's row.
        let area = Rect::new(0, 0, 40, 20);
        let mut buf = Buffer::empty(area);
        Browser { state: &st, registry: Some(&reg) }.render(area, &mut buf);
        let rows: Vec<String> = (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect()).collect();
        let row = |name: &str| rows.iter().find(|r| r.contains(name)).unwrap_or_else(|| panic!("{name}: {rows:#?}")).trim_end().to_string();
        assert!(row("shapes").ends_with(" 3") && row("infrastructure").ends_with(" 1") && row("ontology").ends_with(" 2") && row("Object Type").ends_with(" 2"), "{rows:#?}");
        assert_eq!(row("shapes").chars().count(), row("ontology").chars().count(), "in a column");
    }

    /// What an export leaves in the registry: Customer in CRM, Order in Billing, and two
    /// actions — one managing both, one managing nothing. `Lake` and a hand-drawn `Sketch`
    /// are in no group.
    fn filed() -> Registry {
        let rid = |kind, name: &str, rid: &str| {
            let key = Key { kind, ident: Ident::Rid(rid.into()) };
            Entry { key, rid: Some(rid.into()), ..entry(kind, name, 0) }
        };
        let entries = [
            rid(ShapeKind::ObjectType, "Customer", "ot.customer"),
            rid(ShapeKind::ObjectType, "Order", "ot.order"),
            entry(ShapeKind::ObjectType, "Sketch", 1),
            rid(ShapeKind::ActionType, "Close Account", "at.close"),
            rid(ShapeKind::ActionType, "Nightly Sweep", "at.sweep"),
            entry(ShapeKind::Storage, "Lake", 1),
        ];
        Registry {
            entries: entries.into_iter().map(|e| (e.key.clone(), e)).collect(),
            groups: vec![("Billing".into(), vec!["ot.order".into()]), ("CRM".into(), vec!["ot.customer".into()])],
            managed: vec![("at.close".into(), "ot.customer".into()), ("at.close".into(), "ot.order".into())],
            ..Default::default()
        }
    }

    fn opened_to(st: &mut State, ids: &[GroupId]) {
        for id in ids {
            st.expand_group(id.clone());
        }
    }

    #[test]
    fn object_types_are_under_the_export_s_type_groups_and_an_action_under_each_object_type_it_manages() {
        let mut st = on_sample();
        st.nodes = Vec::new();
        let reg = filed();
        let group = |name: &str| GroupId::TypeGroup(name.into());
        opened_to(&mut st, &[GroupId::Root, GroupId::Layer(Layer::Ontology), GroupId::Kind(ShapeKind::ObjectType)]);
        assert_eq!(names(&st.rows(Some(&reg))), ["shapes", "infrastructure", "ontology", "Object Type", "Billing", "CRM", "(ungrouped)", "Action Type"], "the groups as the export orders them, and what it files nowhere last");

        opened_to(&mut st, &[group("Billing"), group("CRM"), group("(ungrouped)"), GroupId::Kind(ShapeKind::ActionType)]);
        let rows = st.rows(Some(&reg));
        assert_eq!(
            names(&rows),
            ["shapes", "infrastructure", "ontology", "Object Type", "Billing", "Order", "Close Account", "CRM", "Customer", "Close Account", "(ungrouped)", "Sketch", "Action Type", "Nightly Sweep"],
            "an action is under every object type it manages, and only one that manages none is left under its own kind"
        );
        assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 1, 1, 2, 3, 4, 5, 3, 4, 5, 3, 4, 2, 3]);
        assert!(matches!(&rows[5].kind, RowKind::Element { actions: Some(true), .. }), "an object type with actions says they are showing");
        assert!(matches!(&rows[11].kind, RowKind::Element { actions: None, .. }), "and one with none has nothing to fold");

        // An object type's actions fold away, one object type at a time.
        st.toggle_group(GroupId::Actions("ot.order".into()));
        let rows = st.rows(Some(&reg));
        assert_eq!(names(&rows)[4..9], ["Billing", "Order", "CRM", "Customer", "Close Account"]);
        assert!(matches!(&rows[5].kind, RowKind::Element { actions: Some(false), .. }));

        // A search finds an action where it is: under its object types, folds ignored.
        st.filter = "close".into();
        assert_eq!(names(&st.rows(Some(&reg))), ["shapes", "ontology", "Object Type", "Billing", "Order", "Close Account", "CRM", "Customer", "Close Account"]);
    }

    /// A registry the size of a real ontology: `objects` object types in thirty type
    /// groups, three actions managing each.
    fn large(objects: usize) -> Registry {
        let rid = |kind, name: String, rid: String| {
            let key = Key { kind, ident: Ident::Rid(rid.clone()) };
            Entry { key, rid: Some(rid), ..entry(kind, &name, 0) }
        };
        let mut entries = Vec::new();
        let mut groups: Vec<(String, Vec<String>)> = (0..30).map(|g| (format!("Group {g:02}"), Vec::new())).collect();
        let mut managed = Vec::new();
        for o in 0..objects {
            entries.push(rid(ShapeKind::ObjectType, format!("Object {o:05}"), format!("ot.{o}")));
            groups[o % 30].1.push(format!("ot.{o}"));
            for v in 0..3 {
                entries.push(rid(ShapeKind::ActionType, format!("Action {o:05}.{v}"), format!("at.{o}.{v}")));
                managed.push((format!("at.{o}.{v}"), format!("ot.{o}")));
            }
        }
        Registry { entries: entries.into_iter().map(|e| (e.key.clone(), e)).collect(), groups, managed, ..Default::default() }
    }

    /// `cargo test --release timing -- --ignored --nocapture`: how long the panel takes to
    /// work out its rows, which it does on every frame it is drawn — every pointer move.
    #[test]
    #[ignore]
    fn timing_of_the_rows_of_a_large_workbench() {
        for objects in [500, 2000] {
            let reg = large(objects);
            let mut st = on_sample();
            let mut ids = vec![GroupId::Root, GroupId::Layer(Layer::Ontology), GroupId::Kind(ShapeKind::ObjectType)];
            ids.extend((0..30).map(|g| GroupId::TypeGroup(format!("Group {g:02}"))));
            opened_to(&mut st, &ids);
            let started = std::time::Instant::now();
            let rows = st.rows(Some(&reg)).len();
            let unfolded = started.elapsed();
            st.filter = "object 0001".into();
            let started = std::time::Instant::now();
            let found = st.rows(Some(&reg)).len();
            println!("{objects} object types: {rows} rows in {unfolded:?}; a search, {found} rows in {:?}", started.elapsed());
        }
    }

    #[test]
    fn with_no_export_there_are_no_groups_and_a_drawn_action_is_still_under_what_it_is_drawn_managing() {
        use crate::foundry_import::{Edge, Via};
        use crate::ontology::RelationKind;
        let mut st = on_sample();
        st.nodes = Vec::new();
        let (order, ship) = (entry(ShapeKind::ObjectType, "Order", 1), entry(ShapeKind::ActionType, "Ship", 1));
        let edge = Edge { via: Via::Line(RelationKind::Modifies), from: ship.key.token(), to: order.key.token(), tail_label: None, head_label: None, center_label: None, facts: Default::default(), many_to_many: false, fk_property_api_name: None };
        let reg = Registry { entries: [order, ship].into_iter().map(|e| (e.key.clone(), e)).collect(), edges: vec![edge], ..Default::default() };
        opened_to(&mut st, &[GroupId::Root, GroupId::Layer(Layer::Ontology), GroupId::Kind(ShapeKind::ObjectType)]);
        assert_eq!(names(&st.rows(Some(&reg))), ["shapes", "ontology", "Object Type", "Order", "Ship"], "flat, and no Action Type row: its one action is under Order");
    }

    #[test]
    fn a_search_narrows_the_elements_too_and_opens_every_group_on_the_way_to_a_match() {
        let mut st = on_sample();
        let reg = known();
        st.filter = "cust".into();
        assert_eq!(names(&st.rows(Some(&reg))), ["shapes", "ontology", "Object Type", "Customer"], "no file matches, one element does, and nothing was unfolded by hand");
        st.filter = "zzz".into();
        assert!(st.rows(Some(&reg)).is_empty(), "a search that matches nothing shows nothing, not an empty section");
    }

    #[test]
    fn the_cursor_steps_over_the_gap_and_an_element_is_no_file_to_act_on() {
        let mut st = on_sample();
        let reg = known();
        st.sel = 1;
        st.move_by(1, Some(&reg));
        assert_eq!(st.selected(Some(&reg)).map(|r| r.name), Some("shapes".into()), "down from the last file lands on the section, not on the line between");
        assert_eq!(st.current_dir(Some(&reg)), Some(PathBuf::from("/root")), "which is in no folder: a new diagram made from here goes in the root");
        assert_eq!(st.selected(Some(&reg)).and_then(|r| r.entry()), None, "and is nothing on disk to rename, move or delete");
        st.move_by(-1, Some(&reg));
        assert_eq!(st.sel, 1, "and up from it, back on the file");
        st.page_by(1, Some(&reg));
        assert_eq!(st.sel, 3, "a page, or the wheel, steps over it the same way");
        st.sel = 2;
        st.keep_in_range(Some(&reg));
        assert_eq!(st.sel, 3, "nor is it left there when the list changes under the cursor");
    }

    #[test]
    fn an_element_drawn_in_more_than_one_diagram_says_in_how_many_and_the_gap_is_no_row_to_click() {
        let mut st = on_sample();
        let reg = known();
        for id in [GroupId::Root, GroupId::Layer(Layer::Ontology), GroupId::Kind(ShapeKind::ObjectType)] {
            st.expand_group(id);
        }
        let area = Rect::new(0, 0, 50, 14);
        let mut buf = Buffer::empty(area);
        Browser { state: &st, registry: Some(&reg) }.render(area, &mut buf);
        let lines: Vec<String> = (0..14).map(|y| (0..50).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
        assert!(lines[4].contains("▾ shapes"), "{lines:#?}");
        assert!(lines[8].contains("◆ Customer (3)"), "three diagrams draw it: {lines:#?}");
        assert!(lines[9].contains("◆ Order") && !lines[9].contains('('), "one does, which is not worth saying: {lines:#?}");
        assert!(lines[3].trim().is_empty(), "the gap is an empty line — no rule is drawn: {lines:#?}");
        assert_eq!(st.row_at(5, 3), None, "and a click on it lands on nothing");
        assert_eq!(st.row_at(5, 4), Some(3));
    }
}
