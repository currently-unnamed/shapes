//! The app: state, the event loop's two halves — `on_key` and `draw` — and what each
//! ex-command does.
//!
//! Tables describe; this file acts. `keymap::COMMANDS` says what a key can do and when;
//! `excmd::COMMANDS` says what a typed word names; the ontology says what a relation may join.
//! None of them can change anything. Everything that changes the document goes through a
//! method here, after a `checkpoint`, so that every edit is one undo step.

pub mod browse;
pub mod canvas;
pub mod chrome;
pub mod ask;
pub mod cmdline;
pub mod colour;
pub mod conflictpick;
pub mod ctxmenu;
pub mod debug;
pub mod excmd;
pub mod expandpick;
pub mod exportdlg;
pub mod planesdlg;
pub mod form;
pub mod grep;
pub mod help;
pub mod importdlg;
pub mod keymap;
pub mod layers;
pub mod legend;
pub mod manual;
pub mod palette;
pub mod problems;
pub mod props;
pub mod refpick;
pub mod relpick;
pub mod sheet;
pub mod splash;
pub mod start;
pub mod prefs;
pub mod tabpick;
pub mod trace;
pub mod tree;
pub mod theme;
pub mod wildmenu;
pub mod wire;
pub mod workbench;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

use crate::foundry_import::{Edge, Via};
use crate::layout;
use crate::model::{Ref, Referred, Document, Element, ElementId, Node, Order, Port, Relation, RelationId, Tab, Workspace};
use crate::ontology::{idiom, Colour, Layer, RelationKind, ShapeKind, View};
use crate::persistence;

/// A tab's name as a scratch file's stem.
fn exportdlg_slug(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}
/// The first few kilobytes of a file, to tell what format it is by what it holds rather than
/// by its name — a draw.io file's root is always `<mxfile` — without reading a large one twice.
fn sniff_prefix(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = [0u8; 4096];
    let n = f.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
}

/// A Foundry ontology export, by what it holds: JSON, with `"objectTypes"` — the second key
/// Foundry itself writes, right after `"version"` — inside the first few kilobytes.
/// `"actionTypes"` is a later top-level key, written only after the whole (often
/// many-megabyte) array of object types, so it is never in reach of a cheap read of the
/// start of the file and cannot be part of this check.
fn sniff_is_foundry_ontology(prefix: &str) -> bool {
    prefix.trim_start().starts_with('{') && prefix.contains("\"objectTypes\"")
}

/// Whether the file at `path` is a Foundry ontology export — which draws nothing and
/// replaces nothing, so it is never a reason to ask about unsaved work.
fn is_ontology_export(path: &Path) -> bool {
    sniff_prefix(path).is_ok_and(|prefix| sniff_is_foundry_ontology(&prefix))
}

/// What a shape is known as, to the workbench's export and to its registry alike: its RID
/// if it has one, and otherwise the registry's name for it (`registry::Key`). Read off the
/// shape every time and never remembered beside it — so it is the same after an undo, a
/// save, and a file opened again tomorrow, which a map kept in memory by element id was
/// not: `e` did nothing on a diagram opened from disk, and a shape added after an undo
/// could inherit a deleted one's connections.
fn known(e: &crate::model::Element) -> String {
    crate::registry::Key::of(e).token()
}

use canvas::Target;
use keymap::{Avail, Focus, Mode, Prefix, Resolved, Spot, Where};

/// How long after the last change a draft is written. Long enough that a run of keys — a
/// shape nudged ten cells, a label typed — is one write and not ten; short enough that
/// what a crash costs is the last thought, not the last minute.
const DRAFT_PAUSE: Duration = Duration::from_secs(2);

/// How long a draft is put off at most, however steadily the edits keep coming: a drag
/// that never pauses for two seconds is still written twice a minute.
const DRAFT_LONGEST: Duration = Duration::from_secs(30);

/// How many undo steps are kept.
const UNDO_DEPTH: usize = 200;

/// What is being asked before something is done that carrying on would not put back. Every
/// one is asked by the question dialog (`ask`, its state in `App::asking`), never on the
/// footer: `App::question` is what each says and `App::answered` what each answer does.
#[derive(Clone, Debug, PartialEq)]
enum Confirm {
    DeleteElement(ElementId),
    DeletePicked,
    /// Close a tab whose diagram is not on disk.
    CloseTab,
    /// Throw away unsaved work, and then…
    Discard(Pending),
    /// `d` in the workbench panel — a real `rm`, of a file or of a folder and all in it.
    DeleteWorkbenchEntry(crate::workbench::Entry),
    /// A draft no running session is writing: restore it, delete it, or leave it. `said`
    /// is the question's title, made once when it is asked — how old the draft is and what
    /// has changed on disk since are read off the disk, and the dialog is drawn every frame.
    Recover { file: PathBuf, said: String },
    /// `d` on that question. A draft is the only copy of the work in it, so it does not
    /// go on the one answer.
    DeleteDraft(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Quit,
    New,
    Open(PathBuf),
    Import(PathBuf),
    /// Restore the draft in this file.
    Restore(PathBuf),
}

impl Pending {
    fn verb(&self) -> &'static str {
        match self {
            Pending::Quit => "quit",
            Pending::New => "start a new diagram",
            Pending::Open(_) => "open another",
            Pending::Import(_) => "import another",
            Pending::Restore(_) => "restore the draft",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Good,
    Bad,
    Note,
    /// About a layer — turning to it, say — and so in that layer's own colour, which is
    /// the colour of its bar in the legend and of its shapes on the diagram.
    Layer(crate::ontology::Layer),
}

struct Insert {
    target: Target,
    buf: String,
}

/// A stop on the walk: a shape, or a relation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    Shape(ElementId),
    Relation(RelationId),
}

/// Stepped into the cursor's shape: which handle the cursor is on, whether it is in hand for
/// dragging, and whether a relation's end has been picked up off a handle to move.
#[derive(Clone, Copy, Debug)]
struct Reshape {
    /// Index into `Element::handles`: clockwise from the top-left corner.
    handle: usize,
    held: bool,
    /// `(relation, this end is its `from`, the handle it came from)`.
    moving: Option<(RelationId, bool, usize)>,
}

/// Which way each handle faces: `(dx, dy)` in {-1, 0, 1}, clockwise from the top-left.
const HANDLE_DIR: [(f64, f64); 8] = [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0), (-1.0, 0.0)];

/// The room `e` leaves between a box and what it puts in it, across and down: enough that
/// the two outlines are plainly two.
const NEST_PAD: (f64, f64) = (3.0, 1.0);
/// The same at the top, where a box's kind and its name are written on its first two rows.
const NEST_TOP: f64 = 3.0;
/// The gutter `e` keeps between two things it puts in one box.
const NEST_GAP: (f64, f64) = (2.0, 1.0);

/// How far a handle moves per keypress with a modifier held.
const BIG_STEP: f64 = 4.0;
/// How far one pan step moves the view: a few cells, square-ish on the screen.
/// How far one notch of the wheel moves the view, across and down: the same distance to
/// the eye, a cell being half as wide as it is tall — and one row, the least there is, since
/// a trackpad sends a notch for every little of a two-finger movement.
const WHEEL: (f64, f64) = (2.0, 1.0);
const PAN_X: f64 = 8.0;
const PAN_Y: f64 = 4.0;
/// How near a line or a bend the pointer has to be to take hold of it, in cells: a line is
/// one cell thin, and nobody can be asked to hit it exactly.
const GRAB: f64 = 1.5;
/// How close together two presses must be to be a double click: the half second most
/// desktops default to, since the terminal has no setting of its own to ask.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(500);
const MIN_W: f64 = 4.0;
const MIN_H: f64 = 2.0;

/// What the mouse has hold of, between the left button going down and coming up.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    /// A shape — whatever a move of the cursor's shape carries — and the place on the
    /// diagram the pointer was at when it was last moved.
    Shape { last: (f64, f64), moved: bool },
    /// A line, by one of its grips.
    Line { rel: RelationId, grip: Grip, moved: bool },
    /// The label at one node of a line, by its words: it goes where the pointer goes, as
    /// `T` and hjkl take it, and the line stays where it is.
    Label { last: (f64, f64), moved: bool },
    /// One of the arrows a hovered shape wears, on the side `dir` (a handle index). Let go
    /// where it was pressed, it opens a new shape that way, already related; dragged, it
    /// is a relation in hand, to be dropped on another shape.
    ///
    /// `anchored` is the same pull begun on the shape's own outline — any place on it,
    /// marked while the pointer is there — and is where: the line made is attached there,
    /// and at the place on the other shape's outline it is dropped nearest. `dir` is not
    /// read then. Let go where it was pressed it was only a click on the shape.
    Arrow { from: ElementId, dir: usize, moved: bool, to: (f64, f64), anchored: Option<Port> },
    /// An end of the line the cursor is on, pressed where it meets its shape: dragged, it
    /// goes along that shape's outline to the place nearest the pointer, and is attached
    /// there. `from` says which end. `off` is how far from the end the pointer
    /// was when it took hold — a press beside the end is still a hold of it — and is kept
    /// the whole way: the end is that far from the pointer, and does not jump under it.
    End { rel: RelationId, from: bool, moved: bool, off: (f64, f64) },
    /// A corner of the cursor's shape, by its handle: dragging it resizes the shape, the
    /// opposite corner staying where it is.
    Corner { handle: usize, last: (f64, f64), moved: bool },
    /// The empty canvas, by the screen cell the pointer was last at: dragging it moves the
    /// view, the diagram staying under the pointer as if the page itself were held. Let go
    /// without having moved, it was a click, and a click on the canvas deselects.
    ///
    /// `over` is the inside of a grouping, which is dragged as the canvas is: the grouping
    /// was stood on by the press, and a click there leaves the cursor on it.
    Canvas { last: (u16, u16), moved: bool, over: bool },
    /// A box pulled out over the empty canvas with ctrl held, from the place on the diagram
    /// it was pressed to the place the pointer is: let go, every shape wholly inside it is
    /// picked, as `v` and `space` pick them one at a time. Wholly inside, and not merely
    /// touched: a box drawn among the shapes of a grouping would otherwise pick the
    /// grouping around them every time.
    Band { from: (f64, f64), to: (f64, f64), moved: bool },
}

/// The most rows the header takes, however many tabs there are: past this the last row is
/// cut at the edge of the screen, and `:tabs` lists what does not fit.
const HEADER_ROWS: u16 = 5;

/// The header, laid out ([`App::header_plan`]): places are counted from its own top-left
/// corner, a row for each line of it.
struct HeaderPlan {
    rows: u16,
    /// The workbench's button and the file's name, each with where it starts, on the row
    /// under the menu bar.
    fixed: Vec<(u16, Span<'static>)>,
    bench: Rect,
    brand_w: u16,
    tabs: Vec<(Rect, Span<'static>)>,
    plus: (Rect, Span<'static>),
    freeform: Option<(Rect, Span<'static>)>,
    /// The run at the right-hand end of the first row, and where it starts — `None` when
    /// the screen is too narrow for it.
    right: Vec<Span<'static>>,
    right_x: Option<u16>,
    badge_w: u16,
}

/// Where on a line the mouse took hold of it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    /// One of its bends.
    Bend(usize),
    /// The middle leg of an orthogonal line with no bends: dragging it slides the leg
    /// across, which is moving the line's elbow.
    Elbow,
    /// Somewhere along it that is neither: a bend is made there if the pointer moves.
    At((f64, f64)),
}

/// A diagram that is not the one on screen: everything about it that the app keeps per
/// diagram, parked until you switch back. The diagram on screen lives in `App`'s own fields
/// and its place here holds nothing — so every method that says `self.doc` keeps meaning
/// "the diagram you are looking at", and switching is a swap.
#[derive(Default)]
struct Parked {
    doc: Document,
    cursor: Option<ElementId>,
    focus: usize,
    camera: (f64, f64),
    undo: Vec<Document>,
    redo: Vec<Document>,
}

/// Somewhere the cursor has been: a tab, a layer of it, and the shape it was on there.
/// What `^o` and `^i` walk. Tabs are named by their place in the header, so the lists are
/// put right whenever a tab is taken away (`App::forget_tab`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Place {
    tab: usize,
    layer: usize,
    cursor: Option<ElementId>,
}

/// A tab: its name, its diagrams, and which of them is showing. A freeform tab and a frame
/// have one diagram; an architecture tab has five, one a layer, in `View::FIVE`'s order.
///
/// Each layer is parked whole, with its own cursor, camera and undo — switching layer is
/// the same swap switching tab is, one level down. That is what keeps the layers apart
/// without any code having to remember to: selection, grouping by position, layout and
/// export all work on `self.doc`, and `self.doc` is one layer.
struct TabSlot {
    name: String,
    layers: Vec<Parked>,
    layer: usize,
    /// The workbench file this tab was opened from — it, and every other tab that came out
    /// of the same file. It is how a second `enter` on that file's row finds the family
    /// already open, and where a bare `:w` puts the family back. By the file's path and not
    /// the tab's name: a file's first tab can be called anything, the "diagram 1" every
    /// fresh session starts with included, and matching on that once landed a real file on
    /// an unrelated blank tab, looking exactly as if the file had nothing in it.
    source: Option<PathBuf>,
    /// Its one diagram is a frame. Kept here, as the number of layers is, because the
    /// diagram on screen is not in its slot to be asked.
    frame: bool,
}

impl TabSlot {
    fn of(tab: Tab) -> TabSlot {
        let layer = tab.layer.min(tab.layers.len().saturating_sub(1));
        let frame = tab.layers.len() == 1 && tab.layers[0].metadata.view.is_frame();
        TabSlot { name: tab.name, layers: tab.layers.into_iter().map(|doc| Parked { doc, ..Default::default() }).collect(), layer, source: None, frame }
    }

    /// A workspace's tabs, as the app keeps them — whether they are about to be all the
    /// tabs there are (`:open`) or more beside the ones already here (the workbench).
    fn all_of(ws: Workspace) -> Vec<TabSlot> {
        let mut slots: Vec<TabSlot> = ws.tabs.into_iter().map(TabSlot::of).collect();
        // An older file kept one grid switch for the whole workspace: honour it everywhere.
        if !ws.grid {
            for p in slots.iter_mut().flat_map(|t| &mut t.layers) {
                p.doc.metadata.page.grid = false;
            }
        }
        slots
    }

    /// The views of its diagrams, in order. Read off how many there are rather than off the
    /// diagrams, because the one on screen is not in its slot.
    fn views(&self) -> &'static [View] {
        match (self.layers.len() == View::FIVE.len(), self.frame) {
            (true, _) => &View::FIVE,
            (false, true) => &[View::Frame],
            (false, false) => &[View::Freeform],
        }
    }
}
/// What the mouse's pointer looks like (`App::pointer_shape`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pointer {
    /// Whatever the terminal shows over an app that has the mouse.
    Plain,
    /// Two arrows, left and right: a column's edge that a drag moves.
    Resize,
}

pub struct App {
    /// The tabs, the current one's slot holding only its name.
    tabs: Vec<TabSlot>,
    pub tab: usize,
    pub doc: Document,
    /// The document as last saved or opened, serialized — dirtiness is a comparison against
    /// this, so undoing back to the saved state correctly reports clean.
    saved: String,
    pub path: Option<PathBuf>,
    /// The folder drafts are written to and looked for in (see [`crate::draft`]). `None`
    /// writes and offers none: `main` sets it, so an `App` made by a test never touches
    /// the folder beside the real config file.
    pub drafts: Option<PathBuf>,
    /// This session's hold on its own draft, taken the first time one is written.
    draft: Option<crate::draft::Session>,
    /// The session as it was the last time it was looked at for a draft. Its own baseline
    /// and not `saved`: saving one workbench file calls the whole session saved, so `dirty`
    /// goes quiet over edits in every other tab, and a draft that listened to it would stop
    /// being written exactly when it was the only copy.
    draft_seen: String,
    /// When the session was first seen changed since the last draft, and when last: a
    /// draft is due a pause after the last change, or a while after the first.
    draft_pending: Option<(Instant, Instant)>,
    /// A draft could not be written, and that has been said. Said once: the folder that
    /// refused it will refuse the next, two seconds later, over whatever the status line
    /// was saying.
    draft_refused: bool,
    pub cursor: Option<ElementId>,
    /// 0 is the element itself; n is its n-th relation, in `Document::incident` order.
    focus: usize,
    /// On a relation, which of its three nodes the cursor is on.
    node: Node,
    /// A shape just opened off another with `o`: once its relation is picked, its label is
    /// the next thing to type.
    pending_label: Option<ElementId>,
    /// `o` or a `^`-direction from inside a shape: which handle the new shape opens out of.
    pending_port: Option<usize>,
    /// A line pulled by the mouse from one shape's outline to another's: where it is
    /// attached, tail and head, once the picker has said which kind it is.
    pending_ends: Option<(Port, Port)>,
    visual: bool,
    selection: Vec<ElementId>,
    holding: Option<ElementId>,
    insert: Option<Insert>,
    reshape: Option<Reshape>,
    /// Presenting: the diagram alone, framed by its bounds.
    present: bool,
    /// The start dialog — up after the title screen when no file was asked for.
    start: Option<start::State>,
    /// The debugging panel is up.
    debug: bool,
    /// The last keys pressed, newest last, for the debugging panel.
    keys: Vec<String>,
    /// What the command table said of the last key: allowed, refused and why, or unknown.
    last_resolved: String,
    pending_prefix: Option<Prefix>,
    count: Option<usize>,
    undo: Vec<Document>,
    redo: Vec<Document>,
    clip: Option<(Vec<Element>, Vec<Relation>)>,
    cmdline: Option<cmdline::State>,
    cmd_history: Vec<String>,
    palette: Option<palette::State>,
    help: Option<help::State>,
    manual: Option<manual::State>,
    relpick: Option<relpick::State>,
    /// The reference picker: what the cursor's shape refers to on the other layers.
    refpick: Option<refpick::State>,
    /// Where each reference was followed from, newest last — tab, layer, cursor — so `gR`
    /// can come back. Across layers, so it cannot live in a layer's own jump list.
    trail: Vec<(usize, usize, Option<ElementId>)>,
    tabpick: Option<tabpick::State>,
    /// The preferences dialog, while it is up (`:preferences`).
    prefs: Option<prefs::State>,
    /// The home workbench, as the config file has it: where the app opens to when it is
    /// started with nothing named. Kept here so the preferences dialog can mark it without
    /// reading the file; `App::set_home` is the only thing that changes it, and writes both.
    home: Option<PathBuf>,
    /// The home workbench the environment names (`HOME_WORKBENCH`), if it names one: read
    /// once, at startup, and what the app opens to over the config file's.
    home_env: Option<PathBuf>,
    /// The personal workbench, the same two ways: the config file's, and the environment's
    /// (`PERSONAL_WORKBENCH`).
    personal: Option<PathBuf>,
    personal_env: Option<PathBuf>,
    trace: Option<trace::State>,
    /// The list of what the rules refuse, while it is up.
    issues: Option<problems::State>,
    /// Where the header's ⚠ was drawn, for a click to find: written by the header's draw,
    /// which is the only thing that knows — the header is laid out from its right-hand end.
    problems_at: std::cell::Cell<Option<Rect>>,
    /// Where the header drew each tab's name, in the tabs' own order, for a click to find:
    /// written by the header's draw, as the ⚠'s place is. A tab the header had no room
    /// for is an empty rectangle, so a click never lands on what is not there.
    tabs_at: std::cell::RefCell<Vec<Rect>>,
    /// Where the header drew the `+` after the tabs, for a click to find — `None` when
    /// there was no room for it.
    new_at: std::cell::Cell<Option<Rect>>,
    /// Where the header drew the workbench's button, for a click to find.
    bench_at: std::cell::Cell<Option<Rect>>,
    /// Where the header drew the app's name, top left: a click there raises the app's menu.
    brand_at: std::cell::Cell<Rect>,
    /// Where each word of the menu bar was drawn, the app's name first.
    bar_at: std::cell::RefCell<Vec<Rect>>,
    /// A diagram's row of the workbench held by the mouse: the row as a thing on disk, which
    /// row it was pressed on, and whether the pointer has left that row since.
    bench_drag: Option<(crate::workbench::Entry, usize, bool)>,
    /// How wide the workbench's panel is asked to be. The draw clamps it to the screen; a
    /// drag of the panel's right edge sets it, and letting go keeps it in the config file.
    bench_width: u16,
    /// The panel's right edge is in hand, being dragged.
    bench_sizing: bool,
    /// How wide the screen under the header was at the last draw: what a drag of the
    /// panel's edge is clamped by.
    bench_room: u16,
    /// The config file a width is kept in. `main` sets it; with none — as in a test that
    /// names no file — nothing is written, so no test writes to the reader's own config.
    pub config_file: Option<PathBuf>,
    /// Whether the press that took hold of that row was one that opens it when let go — the
    /// second of a double click, or a click with ctrl held — and not one that only selects.
    bench_open: bool,
    sheet: Option<sheet::State>,
    layers: Option<layers::State>,
    /// The model tree — the type groups the workbench's Foundry ontology export came in,
    /// each holding its object types. Empty unless the workbench has one.
    model_tree: Vec<crate::tree::ModelNode>,
    /// The whole of the workbench's Foundry ontology export, resident but never drawn in
    /// full. It is the workbench's and not the workspace's: `:import` keeps a copy in the
    /// workbench's folder and opening the workbench reads it back, so it is here whatever
    /// is opened, closed or started in between, and goes only when the workbench does.
    /// What a shape has to do with it is the shape's own `rid` — saved with it — and never
    /// anything remembered here.
    ontology: Option<crate::foundry_import::Index>,
    /// `:tree`, while it is up.
    tree: Option<tree::State>,
    /// The property browser, on an ontology type's rows, while one is up.
    props: Option<props::State>,
    /// The colour picker, over the sheet, while one is up.
    colour: Option<colour::State>,
    /// Colours picked this session, newest first — the picker's recent row.
    recent_colours: Vec<Colour>,
    export: Option<exportdlg::State>,
    /// The planes exporter, while it is up (`gx`, or the legend's button).
    planesdlg: Option<planesdlg::State>,
    confirm: Option<Confirm>,
    status: Option<(String, Tone)>,
    /// World coordinates of the top-left cell of the view.
    camera: (f64, f64),
    /// The body's size at the last draw, for the camera to keep the cursor inside.
    view_size: (u16, u16),
    /// The legend of the tab's layers, bottom right of the diagram: open as a stack, or
    /// folded to one chip. `gk` and a click on it switch between the two.
    legend_open: bool,
    /// Bending the focused relation: which of its bends is in hand, for hjkl to drag.
    bending: Option<usize>,
    /// The context menu a right-click on a shape or a line raised, while it is up.
    ctx: Option<ctxmenu::State>,
    /// Where the properties dialog was last drawn: a click outside it closes it.
    sheet_area: Option<Rect>,
    /// Where the dialog on top was put, written by the draw each frame: the ones that keep
    /// no area of their own (`App::plain_dialog`) are backed out of by a click off this.
    dialog_area: Option<Rect>,
    /// The question dialog's own state: which answer it stands on and where it was drawn.
    /// Made afresh each time a question is asked (`App::ask`).
    asking: ask::State,
    /// The architecture workbench — a live folder of diagrams, docked on the left — while
    /// its panel is up.
    workbench: Option<workbench::State>,
    /// The workbench this session is in, if any: set by `open_workbench`, and kept when the
    /// panel closes. One session, one workbench — closing the panel only hides it, and a
    /// bare `:workbench` or `W` comes straight back to this folder instead of asking.
    workbench_root: Option<PathBuf>,
    /// The home folder, as the environment had it when the app started: what renders are
    /// kept under (`App::renders_folder`). Kept here so that a test can say where home is.
    /// Not `home`, which is the home *workbench*.
    user_home: Option<PathBuf>,
    /// The panel as it was when it was last hidden — cursor, open folders, filter — so that
    /// coming back is coming back to where you were, not to the top of the tree.
    workbench_parked: Option<workbench::State>,
    /// Where the workbench panel was last drawn: a page of it is as many rows as fit there.
    workbench_area: Option<Rect>,
    /// Every distinct element drawn in any diagram under the workbench's root, compiled when
    /// it is opened and whenever the folder is read again ([`App::compile_registry`]). The
    /// app's, not the panel's: the panel is hidden for most of a session — opening a diagram
    /// from it hides it — and `e` on the diagram needs this all the while.
    registry: Option<crate::registry::Registry>,
    /// `g/` in the workbench: the search of what is drawn inside every diagram. It lies over
    /// the panel rather than taking its place — esc comes back to the tree, not the diagram.
    grep: Option<grep::State>,
    /// `:import` with no path: the folder browser.
    importdlg: Option<importdlg::State>,
    /// `e` (expand), while its list is showing.
    expandpick: Option<expandpick::State>,
    /// What a Foundry import just read changed since the export before, and what it says
    /// differently from how the workbench draws it — one conflict at a time, until they are
    /// answered.
    conflictpick: Option<conflictpick::State>,
    /// Every workbench opened before, most recent first: what the config file held when the
    /// app started ([`App::remember_workbenches`]) and what this session has opened since.
    /// Kept here rather than read from the file each time it is shown, so that raising the
    /// start dialog or pressing `W` reads nothing from disk.
    workbenches: Vec<PathBuf>,
    /// What the mouse is dragging, while the left button is down.
    drag: Option<Drag>,
    /// The shape the cursor was on when a click on the empty canvas took it off everything.
    /// With the cursor off, nothing is highlighted and every shape is its own colour; the
    /// next key puts it back here, because the keyboard has to be standing somewhere.
    rested: Option<ElementId>,
    /// The shape the pointer is over — or was, and has not strayed far from. It wears an
    /// arrow on each side, to click for a connected shape or drag to another.
    hover: Option<ElementId>,
    /// Where the pointer last was on the screen. What it is resting on in a dialog is not
    /// kept: it is asked of the dialog's `drawn` at each draw ([`App::pointed`]), so a list
    /// that scrolls under a still pointer tints the row that is under it now.
    pointer: Option<(u16, u16)>,
    /// When and where the left button last went down, to notice a double click.
    last_click: Option<(std::time::Instant, u16, u16)>,
    /// Where the legend was last drawn, so a click can be measured against it; `None` when
    /// it was not — a freeform tab, a presentation.
    legend_area: Option<Rect>,
    /// Where on the screen the diagram was last drawn: the cell of its top-left corner. A
    /// click arrives in screen cells, and this is what turns it into a place on the diagram.
    view_origin: (u16, u16),
    /// Where the shape the palette adds goes, when a right-click opened it: the place on
    /// the diagram under the pointer. It belongs to that palette — taken when it adds,
    /// dropped when it closes — and `:add <kind>` never reads it.
    add_at: Option<(f64, f64)>,
    search: Option<String>,
    /// Where the cursor has been, across every layer and tab, oldest first — `^o` goes back
    /// along it and `^i` forward again, as in vim. One list for the whole app: it was one a
    /// layer once, kept with the layer's cursor, and so `^o` after following a reference or
    /// turning to another layer did nothing, the list of the layer just arrived on being
    /// empty — exactly when "back" is what is wanted.
    back: Vec<Place>,
    forward: Vec<Place>,
    /// Set while the app itself is moving between layers or tabs — retracing a jump, or
    /// visiting a layer to draw on it and coming straight back — so that is not recorded
    /// as somewhere the reader went.
    retracing: bool,
    /// The title screen is up. Any key takes it down.
    pub loading: bool,
    pub should_quit: bool,
    /// The terminal speaks the kitty keyboard protocol, so shift+ctrl+h and ctrl+h arrive
    /// as different keys. Without it they are one byte, and the app has to pick.
    pub enhanced_keys: bool,
    /// Moving the cursor's label (`T`): hjkl drag it, the cursor stays.
    placing: bool,
    /// Panning (`zv`): hjkl move the view, the cursor stays.
    viewing: bool,
    /// How many cells of the diagram one cell of the screen shows: 1, or 2 or 4 zoomed out
    /// ([`App::zoom_by`]). The view's and not the diagram's: it is not saved.
    zoom: u8,
    /// The view has been panned away from the cursor on purpose, and stays there until the
    /// cursor moves again.
    panned: bool,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> App {
        // A fresh app is a fresh workspace: one architecture tab, its first layer on screen
        // and out of its slot.
        let mut first = TabSlot::of(Tab::new("diagram 1", View::default()));
        let doc = std::mem::take(&mut first.layers[0].doc);
        let mut app = App {
            tabs: vec![first],
            tab: 0,
            doc,
            saved: String::new(),
            path: None,
            drafts: None,
            draft: None,
            draft_seen: String::new(),
            draft_pending: None,
            draft_refused: false,
            cursor: None,
            focus: 0,
            node: Node::Centre,
            pending_label: None,
            pending_port: None,
            pending_ends: None,
            visual: false,
            selection: Vec::new(),
            holding: None,
            insert: None,
            reshape: None,
            present: false,
            start: None,
            debug: false,
            keys: Vec::new(),
            last_resolved: String::new(),
            pending_prefix: None,
            count: None,
            undo: Vec::new(),
            redo: Vec::new(),
            clip: None,
            cmdline: None,
            cmd_history: Vec::new(),
            palette: None,
            help: None,
            manual: None,
            relpick: None,
            refpick: None,
            trail: Vec::new(),
            tabpick: None,
            prefs: None,
            home: None,
            home_env: None,
            personal: None,
            personal_env: None,
            trace: None,
            issues: None,
            problems_at: Default::default(),
            tabs_at: Default::default(),
            new_at: Default::default(),
            bench_at: Default::default(),
            brand_at: Default::default(),
            bar_at: Default::default(),
            bench_drag: None,
            bench_width: workbench::WIDTH,
            bench_sizing: false,
            bench_room: 0,
            config_file: None,
            bench_open: false,
            sheet: None,
            layers: None,
            model_tree: Vec::new(),
            ontology: None,
            tree: None,
            props: None,
            colour: None,
            recent_colours: Vec::new(),
            enhanced_keys: false,
            placing: false,
            viewing: false,
            zoom: 1,
            panned: false,
            planesdlg: None,
            export: None,
            confirm: None,
            status: None,
            camera: (0.0, 0.0),
            view_size: (80, 22),
            legend_open: true,
            bending: None,
            last_click: None,
            ctx: None,
            sheet_area: None,
            dialog_area: None,
            asking: Default::default(),
            workbench: None,
            workbench_root: None,
            user_home: crate::workbench::home(),
            workbench_parked: None,
            workbench_area: None,
            registry: None,
            grep: None,
            importdlg: None,
            expandpick: None,
            conflictpick: None,
            workbenches: Vec::new(),
            drag: None,
            rested: None,
            hover: None,
            pointer: None,
            legend_area: None,
            view_origin: (0, 2),
            add_at: None,
            search: None,
            back: Vec::new(),
            forward: Vec::new(),
            retracing: false,
            loading: true,
            should_quit: false,
        };
        app.saved = app.serialized();
        app
    }

    // ─── the workspace, and its tabs ────────────────────────────────────────

    /// The whole workspace as the file would hold it: every parked diagram, and the one on
    /// screen put back in its place from the app's own fields.
    fn workspace(&self) -> Workspace {
        let tabs = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| Tab {
                name: t.name.clone(),
                layers: t
                    .layers
                    .iter()
                    .enumerate()
                    .map(|(j, p)| if i == self.tab && j == t.layer { self.doc.clone() } else { p.doc.clone() })
                    .collect(),
                layer: t.layer,
            })
            .collect();
        Workspace { version: crate::model::WORKSPACE_VERSION, grid: true, current: self.tab, tabs, deprecated: false }
    }

    fn serialized(&self) -> String {
        serde_json::to_string(&self.workspace()).unwrap_or_default()
    }

    /// Replace everything with a workspace — what opening a file and `:new` both do.
    fn load_workspace(&mut self, ws: Workspace) {
        // The tree's browser closes with whatever was open under it. The export it lists is
        // the workbench's, and stays.
        self.tree = None;
        let current = ws.current;
        self.tabs = TabSlot::all_of(ws);
        self.holding = None;
        self.visual = false;
        self.selection.clear();
        self.insert = None;
        self.trail.clear();
        // Another file's tabs: nowhere in the lists is anywhere now.
        self.back.clear();
        self.forward.clear();
        // Park nothing: the app's fields are about to be filled from the slot we switch to.
        self.tab = usize::MAX;
        self.switch_tab(current.min(self.tabs.len() - 1));
    }

    /// Put the diagram on screen away in its slot. Leaving a diagram drops whatever was half
    /// done in it: a relation in hand, a selection.
    fn park(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.tab) {
            let slot = &mut tab.layers[tab.layer];
            slot.doc = std::mem::take(&mut self.doc);
            slot.cursor = self.cursor.take();
            slot.focus = std::mem::take(&mut self.focus);
            slot.camera = self.camera;
            slot.undo = std::mem::take(&mut self.undo);
            slot.redo = std::mem::take(&mut self.redo);
        }
        self.holding = None;
        self.visual = false;
        self.selection.clear();
    }

    /// Take the showing diagram of the current tab out of its slot and onto the screen.
    fn unpark(&mut self) {
        let tab = &mut self.tabs[self.tab];
        let slot = &mut tab.layers[tab.layer];
        self.doc = std::mem::take(&mut slot.doc);
        self.cursor = slot.cursor.take();
        self.focus = std::mem::take(&mut slot.focus);
        self.camera = slot.camera;
        self.undo = std::mem::take(&mut slot.undo);
        self.redo = std::mem::take(&mut slot.redo);
        self.ensure_cursor();
        self.follow_camera();
    }

    /// Park the current tab's diagram, and take the other tab's out.
    fn switch_tab(&mut self, to: usize) {
        if to >= self.tabs.len() {
            return;
        }
        if to != self.tab {
            self.leave_a_place();
        }
        self.park();
        self.tab = to;
        self.unpark();
    }

    /// Look at another layer of this tab: park this one, take that one out. Each keeps its
    /// own cursor, camera and undo, so coming back is coming back to where you were.
    fn switch_layer(&mut self, to: usize) {
        let tab = &self.tabs[self.tab];
        if to >= tab.layers.len() || to == tab.layer {
            return;
        }
        self.leave_a_place();
        self.park();
        self.tabs[self.tab].layer = to;
        self.unpark();
    }

    /// The layers of the current tab, in order — one view for a freeform tab, five for an
    /// architecture one — and which is showing.
    pub fn layers(&self) -> (&'static [View], usize) {
        let tab = &self.tabs[self.tab];
        (tab.views(), tab.layer)
    }

    // ─── references ─────────────────────────────────────────────────────────

    /// The current tab's diagrams in order, the one on screen in its place: what a reference
    /// is looked up in.
    fn layer_docs(&self) -> Vec<&Document> {
        let tab = &self.tabs[self.tab];
        tab.layers.iter().enumerate().map(|(i, p)| if i == tab.layer { &self.doc } else { &p.doc }).collect()
    }

    /// What the shapes on screen refer to on the other layers, looked up and judged.
    fn referred(&self) -> Vec<Referred> {
        self.doc.referred(&self.layer_docs())
    }

    /// The same, as the canvas writes them under each shape.
    fn chips(&self) -> Vec<canvas::Chip> {
        self.referred()
            .into_iter()
            .map(|r| canvas::Chip { on: r.from, layer: r.to.layer, text: r.name.unwrap_or_else(|| "(gone)".into()), broken: r.says.is_err() })
            .collect()
    }

    /// Everything the rules refuse on the whole tab: on every layer, the lines they refuse
    /// and the references they refuse or that point at nothing. What the header counts — a
    /// model is not clean because the layer you happen to be looking at is.
    fn problems(&self) -> usize {
        self.problem_list().len()
    }

    /// Everything the rules refuse on this tab, layer by layer: each layer's refused lines,
    /// then its refused references. The one place it is gathered — the header counts it, the
    /// problems panel lists it, and so the number and the rows cannot differ.
    fn problem_list(&self) -> Vec<problems::Row> {
        let docs = self.layer_docs();
        let mut out = Vec::new();
        for (at, d) in docs.iter().enumerate() {
            let layer = d.metadata.view.layer();
            let called = |id| d.element(id).map(|e| e.display()).unwrap_or_else(|| "?".into());
            for p in d.lint() {
                let Some(r) = d.relation(p.relation) else { continue };
                out.push(problems::Row { at, layer, what: problems::What::Line(r.id), who: format!("{} → {}", called(r.from), called(r.to)), kind: r.kind.name().to_string(), why: p.why });
            }
            for r in d.referred(&docs) {
                let Err(why) = r.says else { continue };
                let who = format!("{} → {} ({})", called(r.from), r.name.as_deref().unwrap_or("(gone)"), r.to.layer.name());
                out.push(problems::Row { at, layer, what: problems::What::Reference(r.from), who, kind: "reference".into(), why });
            }
            for h in d.held() {
                let Err(why) = h.says else { continue };
                out.push(problems::Row { at, layer, what: problems::What::Thing(h.thing), who: format!("{} in {}", called(h.thing), called(h.boundary)), kind: "position".into(), why });
            }
            for (id, why) in self.gone(d) {
                out.push(problems::Row { at, layer, what: problems::What::Thing(id), who: called(id), kind: "not in the export".into(), why });
            }
        }
        out
    }

    /// The shapes of a diagram that the workbench's ontology export no longer defines, each
    /// with the reason — nothing, with no export to judge by. `Index::gone` decides; this
    /// only walks the diagram, for the two things that list problems.
    fn gone(&self, doc: &Document) -> Vec<(ElementId, &'static str)> {
        let Some(index) = &self.ontology else { return Vec::new() };
        doc.elements.iter().filter_map(|e| index.gone(e).map(|why| (e.id, why))).collect()
    }

    /// `g!`, `:problems`, a click on the header's ⚠: the list of them.
    fn open_problems(&mut self) {
        let rows = self.problem_list();
        if rows.is_empty() {
            self.say("nothing the rules refuse on this tab", Tone::Good);
            return;
        }
        // Open on the first that is on the layer in front, if any: that is the one in sight.
        let showing = self.tabs[self.tab].layer;
        let mut state = problems::State::new(rows);
        state.sel = state.rows.iter().position(|r| r.at == showing).unwrap_or(0);
        self.issues = Some(state);
    }

    fn issues_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char(':') {
            self.issues = None;
            self.cmdline = Some(cmdline::State::new(':'));
            return;
        }
        let Some(p) = &mut self.issues else { return };
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.issues = None,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => p.move_by(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => p.move_by(-1),
            KeyCode::Enter => {
                let row = p.picked().cloned();
                self.issues = None;
                if let Some(row) = row {
                    self.go_to_problem(&row);
                }
            }
            _ => {}
        }
    }

    /// Go to a problem: its layer in front, the cursor on the thing that made it — on the
    /// line itself, if it is a line — and its reason on the footer. `gR` comes back, as from
    /// a reference followed, when it was on another layer.
    fn go_to_problem(&mut self, row: &problems::Row) {
        let showing = self.tabs[self.tab].layer;
        if row.at != showing {
            self.trail.push((self.tab, showing, self.cursor));
            self.switch_layer(row.at);
        } else {
            self.push_jump();
        }
        match row.what {
            problems::What::Line(id) => {
                if let Some(r) = self.doc.relation(id).cloned() {
                    self.set_cursor(r.from);
                    let rels = self.doc.incident(r.from);
                    self.focus = rels.iter().position(|&x| x == r.id).map_or(0, |i| i + 1);
                }
            }
            problems::What::Reference(id) | problems::What::Thing(id) => self.set_cursor(id),
        }
        self.follow_camera();
        self.say(format!("{}: {}", row.who, row.why), Tone::Bad);
    }

    /// `R`: the reference picker, on the cursor's shape.
    fn open_refpick(&mut self) {
        let Some(e) = self.cursor_element() else {
            self.say("put the cursor on a shape — R sets what it refers to", Tone::Bad);
            return;
        };
        if self.doc.metadata.view.is_frame() {
            self.say("a frame draws a reference as a line — v on this shape, carry the line to the other, and pick reference", Tone::Bad);
            return;
        }
        if self.layers().0.len() == 1 {
            self.say("a freeform tab has no other layers to refer to — :tabnew architecture starts a model", Tone::Bad);
            return;
        }
        self.refpick = Some(refpick::State::new(e, &self.doc, &self.layer_docs()));
    }

    fn refpick_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char(':') {
            self.refpick = None;
            self.cmdline = Some(cmdline::State::new(':'));
            return;
        }
        let Some(p) = &mut self.refpick else { return };
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('R') => self.refpick = None,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => p.move_by(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => p.move_by(-1),
            KeyCode::Enter | KeyCode::Char(' ') => {
                let (from, Some((to, name, says))) = (p.from, p.picked().map(|r| (r.to, r.name.clone(), r.says))) else { return };
                self.checkpoint();
                let (now, grew) = self.toggle_reference(from, to);
                let who = self.doc.element(from).map(|e| e.display()).unwrap_or_default();
                // The list stays up — a service refers to several things — rebuilt, with
                // the selection where it was.
                if let Some(e) = self.doc.element(from) {
                    self.refpick = Some(refpick::State::new(e, &self.doc, &self.layer_docs()).keep(Some(to)));
                }
                match (now, says) {
                    (true, Ok(verb)) => self.say(format!("{who} {verb} {name}{}", if grew { " — and is taller" } else { "" }), Tone::Good),
                    (true, Err(why)) => self.say(format!("kept, and marked — {why}"), Tone::Bad),
                    (false, _) => self.say(format!("{who} no longer refers to {name}"), Tone::Note),
                }
            }
            KeyCode::Char('g') => {
                if let Some(to) = p.picked().map(|r| r.to) {
                    self.refpick = None;
                    self.follow_ref(to);
                }
            }
            _ => {}
        }
    }

    /// Make `from`, a shape of the diagram on screen, refer to `to` — or stop it, if it
    /// already does. Returns whether it now refers, and whether it grew to hold the name.
    /// The one way a reference is made: `R`'s picker comes through here, and so does `e`
    /// when what it adds is on the layer beneath. The caller has taken the checkpoint.
    fn toggle_reference(&mut self, from: ElementId, to: Ref) -> (bool, bool) {
        let now = self.doc.toggle_ref(from, to);
        // A reference made is a name more inside the shape: it is given the room, in the
        // same step, so that undo takes both back.
        let grew = now && {
            let names: Vec<String> = self.referred().into_iter().filter(|r| r.from == from).map(|r| r.name.unwrap_or_else(|| "?".into())).collect();
            self.doc.make_room(from, &names)
        };
        (now, grew)
    }

    /// `0` on a line, ctrl+click on one: put it back where it puts itself. Everything that
    /// was done to lead it — bends, an end moved to a port of its own, an elbow dragged — is
    /// undone at once, as one step; its kind, its labels and how it is laid (straight,
    /// right-angled, curved) are not its position, and stay.
    fn reset_line(&mut self) {
        let Some(id) = self.focused_relation() else { return };
        self.checkpoint();
        if let Some(r) = self.doc.relation_mut(id) {
            r.bends.clear();
            r.from_port = None;
            r.to_port = None;
            r.elbow = None;
        }
        self.bending = None;
        self.say("reset — the line is routed between the sides that face each other", Tone::Note);
    }

    /// `gs`: the cursor's shape, traced through the stack.
    fn open_trace(&mut self) {
        let Some(layer) = self.doc.metadata.view.layer() else {
            self.say(
                match self.doc.metadata.view.is_frame() {
                    true => "a frame has no layers to trace through — the lines on it say what a shape rests on",
                    false => "a freeform tab has no other layers to trace through — :tabnew architecture starts a model",
                },
                Tone::Bad,
            );
            return;
        };
        let Some(id) = self.cursor_element().map(|e| e.id) else {
            self.say("put the cursor on a shape to trace it", Tone::Bad);
            return;
        };
        let state = trace::State::new(&crate::planes::compose(&self.layer_docs()), layer, id, &self.doc.held());
        if state.rows.is_empty() {
            // An empty panel would be a question with no answer in it; say the answer.
            self.say(format!("{} is in no box, rests on nothing, and nothing rests on it — R makes a reference", state.name), Tone::Note);
            return;
        }
        self.trace = Some(state);
    }

    fn trace_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char(':') {
            self.trace = None;
            self.cmdline = Some(cmdline::State::new(':'));
            return;
        }
        let Some(t) = &mut self.trace else { return };
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.trace = None,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => t.move_by(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => t.move_by(-1),
            KeyCode::Enter => {
                let to = t.picked().map(|r| r.end);
                self.trace = None;
                if let Some(to) = to {
                    self.follow_ref(to);
                }
            }
            _ => {}
        }
    }

    /// The tab's layers stood one over another, drawn — `None` on a freeform tab, which has
    /// none to stand.
    #[cfg(test)]
    fn planes_picture(&self) -> Option<crate::export::Picture> {
        self.planes_picture_of(&[])
    }

    /// The same of only some of the layers — `keep`, or all of them when it names none.
    /// Things joined by way of a layer left out are still joined in it, by a dashed riser
    /// that says through what (`planes::Stack::only`).
    fn planes_picture_of(&self, keep: &[Layer]) -> Option<crate::export::Picture> {
        let docs = self.layer_docs();
        let stack = crate::planes::compose(&docs);
        if stack.planes.is_empty() {
            return None;
        }
        Some(match keep.is_empty() {
            true => crate::planes::picture(&stack, &docs, false, &crate::export::Options::preview()),
            // What is made for the layers left out is derived, and is what is being asked for.
            false => crate::planes::picture(&stack.only(keep), &docs, true, &crate::export::Options::preview()),
        })
    }

    /// `gV`: the planes as a PNG, in a scratch file, opened with whatever opens pictures
    /// here — `V`, for the whole stack. A terminal's cells cannot lean a sheet legibly, so
    /// the stack is a picture; the trace (`gs`) is its reading in the terminal.
    fn planes_preview(&mut self) {
        self.planes_preview_of("");
    }

    /// `:planes data ontology business`: the planes of the layers named, and no others —
    /// each by its name or the start of it. None named is all of them.
    fn planes_preview_of(&mut self, named: &str) {
        let mut keep: Vec<Layer> = Vec::new();
        // A word with a dot in it is a file to write, in the format its ending names — an
        // export to keep, where none given is a preview to look at.
        let mut out: Option<PathBuf> = None;
        for word in named.split_whitespace() {
            let want = word.to_ascii_lowercase();
            match Layer::FIVE.into_iter().find(|l| l.name().starts_with(&want)) {
                Some(l) if !keep.contains(&l) => keep.push(l),
                Some(_) => {}
                None if word.contains('.') && out.is_none() => out = Some(PathBuf::from(word)),
                None => return self.say(format!("{word:?} is not a layer — {}; a name with a dot is a file to write (.png .svg .pdf .html)", Layer::FIVE.map(|l| l.name()).join(", ")), Tone::Bad),
            }
        }
        self.planes_render(&keep, out);
    }

    /// The planes of the layers in `keep` — all of them, if it names none — written to
    /// `out` in the format its ending asks for, or, with nowhere to write, to a scratch
    /// PNG that is opened. The one place it is done: `:planes`, `gV` and the exporter's
    /// two buttons all come here, so the look and the file are the same picture.
    fn planes_render(&mut self, keep: &[Layer], out: Option<PathBuf>) -> bool {
        let Some(p) = self.planes_picture_of(keep) else {
            self.say("a freeform tab has no layers to stand over one another — V previews it as it is", Tone::Bad);
            return false;
        };
        if let Some(path) = out {
            return match self.ready_for_render(&path).and_then(|()| crate::export::write_picture(&p, self.tab_name(), &path)) {
                Ok(said) => {
                    self.say(format!("planes {said}"), Tone::Good);
                    true
                }
                Err(e) => {
                    self.say(e, Tone::Bad);
                    false
                }
            };
        }
        let mut path = std::env::temp_dir();
        // Named after what is in it, so one of some layers does not replace one of all.
        let which: String = Layer::FIVE.into_iter().filter(|l| keep.contains(l)).map(|l| format!("-{}", l.name())).collect();
        path.push(format!("shapes-planes-{}{which}.png", exportdlg_slug(self.tab_name())));
        match crate::export::write_picture(&p, self.tab_name(), &path) {
            Ok(said) => match crate::export::open_with_system(&path) {
                Ok(()) => {
                    self.say(format!("planes {said}"), Tone::Good);
                    true
                }
                Err(e) => {
                    self.say(format!("rendered {said} — but {e}"), Tone::Bad);
                    false
                }
            },
            Err(e) => {
                self.say(e, Tone::Bad);
                false
            }
        }
    }

    /// `gx`, and the legend's button: the planes exporter, on this tab's layers.
    fn open_planes_dialog(&mut self) {
        let layers = self.legend_layers();
        if layers.len() < 2 {
            return self.say("a freeform tab has no layers to stand over one another — V previews it as it is", Tone::Bad);
        }
        self.hover = None;
        self.planesdlg = Some(planesdlg::State::new(&layers, self.renders_folder(), format!("{}-planes", exportdlg_slug(self.tab_name()))));
    }

    /// Where a picture written to disk goes unless another place is chosen: a folder named
    /// after the workbench, under `shapes` in the home folder — `~/shapes/architecture` —
    /// so that what is rendered is kept apart from the diagrams it is rendered from, and
    /// one workbench's pictures from another's. With no workbench it is `~/shapes` itself.
    /// The one place it is decided: the export dialog and the planes exporter both start
    /// here. (They started in the workbench's own folder once, and the pictures piled up
    /// among the diagrams.)
    ///
    /// With no home folder to be found it is what it was: beside the file that is open, or
    /// where the app was started.
    fn renders_folder(&self) -> PathBuf {
        Self::renders_under(self.user_home.clone(), self.workbench_root.as_deref())
            .or_else(|| self.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).filter(|p| !p.as_os_str().is_empty()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
    }

    /// [`App::renders_folder`], given where home is.
    fn renders_under(home: Option<PathBuf>, workbench: Option<&Path>) -> Option<PathBuf> {
        let shapes = home?.join("shapes");
        Some(match workbench.and_then(Path::file_name) {
            Some(name) => shapes.join(name),
            None => shapes,
        })
    }

    /// Make the renders folder if `path` is to be written in it and it is not there yet.
    /// Only that folder: a path somebody typed is theirs, and a folder made for a
    /// misspelling would hide the mistake.
    fn ready_for_render(&self, path: &Path) -> Result<(), String> {
        let folder = self.renders_folder();
        match path.parent() {
            Some(dir) if dir.starts_with(&folder) && !dir.exists() => std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display())),
            _ => Ok(()),
        }
    }

    /// What the exporter asked for: a look, which leaves it up to choose again; the file,
    /// which closes it once written; or to go.
    fn planes_decided(&mut self, outcome: planesdlg::Outcome) {
        let Some(d) = &self.planesdlg else { return };
        let (keep, path) = (d.chosen(), d.path());
        match outcome {
            planesdlg::Outcome::Nothing => {}
            planesdlg::Outcome::Close => self.planesdlg = None,
            planesdlg::Outcome::Preview | planesdlg::Outcome::Export if keep.is_empty() => self.say("no layer is ticked — space on one, or a for all of them", Tone::Bad),
            planesdlg::Outcome::Preview => {
                self.planes_render(&keep, None);
            }
            planesdlg::Outcome::Export => {
                if self.planes_render(&keep, Some(path)) {
                    self.planesdlg = None;
                }
            }
        }
    }

    /// Go to what a reference points at: turn to its layer and put the cursor on it. Where
    /// you came from is kept, so `gR` comes back — and `^o` does too, since turning to a
    /// layer is a jump like any other; `gR` is the one that is only ever about references.
    fn follow_ref(&mut self, to: Ref) {
        let (views, showing) = self.layers();
        let at = views.iter().position(|v| *v == View::of(to.layer));
        let name = at.and_then(|i| self.layer_docs()[i].element(to.id).map(|e| e.display()));
        let (Some(at), Some(name)) = (at, name) else {
            self.say(crate::model::REFERENCE_GONE, Tone::Bad);
            return;
        };
        self.trail.push((self.tab, showing, self.cursor));
        self.switch_layer(at);
        self.set_cursor(to.id);
        self.follow_camera();
        self.say(format!("{name} — on the {} layer; gR goes back", to.layer.name()), Tone::Good);
    }

    /// `gr`: follow the cursor's shape's `nth` reference, counting from one.
    fn follow_nth_ref(&mut self, nth: usize) {
        let refs = self.cursor_element().map(|e| e.refs.clone()).unwrap_or_default();
        match refs.get(nth.saturating_sub(1)) {
            Some(to) => self.follow_ref(*to),
            None if refs.is_empty() => self.say("this refers to nothing — R makes a reference", Tone::Bad),
            None => self.say(format!("it refers to {} thing{} — gr, or a count up to that", refs.len(), if refs.len() == 1 { "" } else { "s" }), Tone::Bad),
        }
    }

    /// `gR`: back to where the last reference was followed from.
    fn back_along_trail(&mut self) {
        let Some((tab, layer, cursor)) = self.trail.pop() else {
            self.say("nowhere to go back to — gr follows a reference first", Tone::Bad);
            return;
        };
        if tab != self.tab {
            self.switch_tab(tab);
        }
        self.switch_layer(layer);
        if let Some(id) = cursor.filter(|id| self.doc.element(*id).is_some()) {
            self.set_cursor(id);
        }
        self.follow_camera();
    }

    /// Where a thing is on the screen, as the box it occupies — a shape's own box, the cell
    /// a relation's node is at — clipped to the diagram's area. `None` for the diagram
    /// itself and for a picked set, which have no one place, and for anything out of view.
    fn on_screen(&self, target: Option<Target>, body: Rect) -> Option<Rect> {
        let (x, y, w, h) = match target? {
            Target::Element(id) => {
                let e = self.doc.element(id)?;
                (e.x, e.y, e.w + 1.0, e.h + 1.0)
            }
            Target::Relation(id, node) => {
                let (x, y) = self.doc.label_point(self.doc.relation(id)?, node)?;
                (x.round(), y.round(), 1.0, 1.0)
            }
            Target::Diagram | Target::Picked => return None,
        };
        let z = self.z();
        let (left, top, w, h) = ((x - self.camera.0) / z + body.x as f64, (y - self.camera.1) / z + body.y as f64, (w / z).max(1.0), (h / z).max(1.0));
        let (l, t) = (left.max(body.x as f64), top.max(body.y as f64));
        let (r, b) = ((left + w).min(body.right() as f64), (top + h).min(body.bottom() as f64));
        (r > l && b > t).then_some(Rect { x: l as u16, y: t as u16, width: (r - l) as u16, height: (b - t) as u16 })
    }

    /// The tab's layers in their own order, each with how many shapes are drawn on it: what
    /// the legend shows. Empty for a freeform tab, which has none. A frame has all five on
    /// its one diagram, and the count is of its shapes of each.
    fn legend_layers(&self) -> Vec<(crate::ontology::Layer, usize)> {
        if self.doc.metadata.view.is_frame() {
            return crate::ontology::Layer::FIVE.into_iter().map(|l| (l, self.doc.elements.iter().filter(|e| e.kind.layer() == l).count())).collect();
        }
        self.layer_docs().iter().filter_map(|d| d.metadata.view.layer().map(|l| (l, d.elements.len()))).collect()
    }

    /// What a click at a screen cell would be to the legend, where it was last drawn.
    fn legend_hit(&self, col: u16, row: u16) -> Option<legend::Hit> {
        let stack = self.legend_layers();
        let legend = legend::Legend { layers: &stack, showing: self.tabs[self.tab].layer, open: self.legend_open, frame: self.doc.metadata.view.is_frame() };
        self.legend_area.and_then(|area| legend.hit(area, col, row))
    }

    /// Whether the add dialog is up to add a shape on its own. The legend then still takes
    /// a click: the dialog stays up and lists the kinds of the layer turned to. Not while
    /// it opens a shape off another — that shape is on this layer, and so is the line.
    fn adding(&self) -> bool {
        self.palette.as_ref().is_some_and(|p| p.purpose == palette::Purpose::Add) && self.cmdline.is_none() && self.confirm.is_none() && self.ctx.is_none()
    }

    /// A click on the legend while the add dialog is up: a bar turns the diagram and the
    /// dialog to that layer, the title or the chip folds the legend, and the planes
    /// exporter is not opened over the dialog.
    fn legend_while_adding(&mut self, hit: legend::Hit) {
        match hit {
            legend::Hit::Toggle => self.toggle_legend(),
            legend::Hit::Export => {}
            legend::Hit::Layer(at) => {
                self.look_at(self.layers().0[at]);
                // A place chosen by a right-click was on the layer left behind, under its
                // camera: the new shape goes where `a` puts one.
                self.add_at = None;
                let view = self.doc.metadata.view;
                if let Some(p) = &mut self.palette {
                    p.turn_to(view);
                }
            }
        }
    }

    /// `gk`: fold the legend to its chip, or open it again.
    fn toggle_legend(&mut self) {
        if self.layers().0.len() == 1 && !self.doc.metadata.view.is_frame() {
            self.say("a freeform tab has no layers to list in a legend", Tone::Bad);
            return;
        }
        self.legend_open = !self.legend_open;
    }

    /// Go and look at `view`, and say what is there — or say why not: a tab is freeform or
    /// architecture from the moment it is made, and a whiteboard has no layers to turn to.
    fn look_at(&mut self, view: View) {
        let (views, showing) = self.layers();
        match views.iter().position(|v| *v == view) {
            // What a layer is, said in the layer's own colour: the one its bar in the legend
            // and its shapes on the diagram are in.
            Some(at) if at == showing => self.say(format!("already on {} — {}", view.name(), view.tagline()), view.layer().map_or(Tone::Note, Tone::Layer)),
            Some(at) => {
                self.switch_layer(at);
                let n = self.doc.elements.len();
                let drawn = if n == 0 { String::new() } else { format!(" · {n} element{}", if n == 1 { "" } else { "s" }) };
                self.say(format!("{} — {}{drawn}", view.name(), view.tagline()), view.layer().map_or(Tone::Good, Tone::Layer));
            }
            None if views == [View::Frame] => self.say("a frame has no layers — its shapes are on one diagram; :tabnew architecture starts a model beside it", Tone::Bad),
            None if views.len() == 1 => self.say("a freeform tab has no layers — :tabnew architecture starts a model beside it", Tone::Bad),
            None if view.is_frame() => self.say("an architecture tab has no frame layer — :tabnew frame opens a frame beside it", Tone::Bad),
            None => self.say("an architecture tab has no freeform layer — :tabnew freeform opens a whiteboard beside it", Tone::Bad),
        }
    }
    pub fn tab_name(&self) -> &str {
        &self.tabs[self.tab].name
    }

    /// A new tab looking at `view` — freeform, or architecture on that layer — named after
    /// its number, and switched to.
    fn new_tab(&mut self, view: View) {
        let n = self.tabs.len() + 1;
        self.tabs.push(TabSlot::of(Tab::new(format!("diagram {n}"), view)));
        self.switch_tab(self.tabs.len() - 1);
    }

    /// Close the current tab. The last tab cannot be closed — `:new` is how you start over.
    fn close_tab(&mut self) {
        if self.tabs.len() == 1 {
            self.say("the only tab — :new starts over, :tabnew adds another", Tone::Bad);
            return;
        }
        let closing = self.tab;
        let name = self.tab_name().to_string();
        // The trail names tabs by their place, and the places are about to shift.
        self.trail.clear();
        // Not somewhere to come back to: the tab left is the one going.
        let was = std::mem::replace(&mut self.retracing, true);
        self.switch_tab(if closing == 0 { 1 } else { closing - 1 });
        self.retracing = was;
        self.forget_tab(closing);
        self.tabs.remove(closing);
        if closing < self.tab {
            self.tab -= 1;
        }
        self.say(format!("closed {name}"), Tone::Note);
    }

    /// A tab with nothing drawn on any of its layers and no file of its own — the tab the
    /// app starts with, or one `:new` just made, before anything has touched it.
    fn tab_is_blank(&self, idx: usize) -> bool {
        let tab = &self.tabs[idx];
        tab.source.is_none()
            && tab.layers.iter().enumerate().all(|(j, p)| {
                let doc = if idx == self.tab && j == tab.layer { &self.doc } else { &p.doc };
                doc.elements.is_empty() && doc.relations.is_empty()
            })
    }

    /// Take the tab at `idx` away without asking, if it is still blank and is not the one
    /// on screen. Called right after something was opened into new tabs, with `idx` the tab
    /// that was standing empty when that happened: there is somewhere better to be now, and
    /// it need not linger. Never called for a tab made on purpose with `^t` or `:tabnew` —
    /// there the emptiness is the point.
    fn drop_if_still_blank(&mut self, idx: usize) {
        if idx == self.tab || self.tabs.len() <= 1 || !self.tab_is_blank(idx) {
            return;
        }
        // The trail names tabs by their place, and the places are about to shift.
        self.trail.clear();
        self.forget_tab(idx);
        self.tabs.remove(idx);
        if idx < self.tab {
            self.tab -= 1;
        }
    }

    // ─── what an import and the registry know, drawn a piece at a time ───────

    /// Go to another layer of this tab, do something there, and come back: the view is
    /// where it was, and what was done there is that layer's own — drawn by its own paths,
    /// on its own undo. (Leaving a layer lets go of a line in hand and a pick, as turning to
    /// another always does; nothing that comes through here has either.)
    fn visiting<T>(&mut self, at: usize, f: impl FnOnce(&mut App) -> T) -> T {
        let here = self.tabs[self.tab].layer;
        // The app's errand, not the reader's: ^o must not lead to a layer never looked at.
        let was = std::mem::replace(&mut self.retracing, true);
        self.switch_layer(at);
        let out = f(self);
        self.switch_layer(here);
        self.retracing = was;
        out
    }

    /// Which of this tab's diagrams a thing of `kind` belongs on — `None` on a freeform tab,
    /// which has no layers, and for a plain shape, which is on none.
    fn layer_of_kind(&self, kind: ShapeKind) -> Option<usize> {
        let view = View::of(kind.layer());
        view.is_architecture().then(|| self.tabs[self.tab].views().iter().position(|v| *v == view)).flatten()
    }

    /// The element of the diagram on screen that is known as `raw`, if there is one.
    fn placed_as(&self, raw: &str) -> Option<ElementId> {
        self.doc.elements.iter().find(|e| known(e) == raw).map(|e| e.id)
    }

    /// What `raw` names — its kind, and what it is called — wherever it is known: in the
    /// workbench's export, if the export defines it; else in the workbench's registry, which
    /// has what the diagrams draw; else it is something the export only points at (a
    /// function, a datasource), told apart by how the edge to it crosses.
    fn known_as(&self, raw: &str, via: Via) -> Option<(ShapeKind, String)> {
        let defined = self.ontology.as_ref().filter(|index| index.defines(raw));
        if let Some(index) = defined {
            return Some((index.kind_of(raw, via), index.display_name(raw)));
        }
        if let Some(entry) = self.registry.as_ref().and_then(|r| r.by_token(raw)) {
            return Some((entry.key.kind, entry.name.clone()));
        }
        self.ontology.as_ref().map(|index| (index.kind_of(raw, via), index.display_name(raw)))
    }

    /// Draw what `raw` names on the diagram on screen — or find it, if it is drawn already.
    /// Where it goes is the caller's to say. Looked for in the order `known_as` looks: the
    /// export's own definition says the most, a plural and a visibility included.
    fn place_known(&mut self, raw: &str, via: Via) -> Option<ElementId> {
        if let Some(existing) = self.placed_as(raw) {
            return Some(existing);
        }
        if let Some(id) = self.ontology.as_ref().and_then(|index| index.place(&mut self.doc, raw)) {
            return Some(id);
        }
        match (self.registry.as_ref().and_then(|r| r.by_token(raw)), &self.ontology) {
            (Some(entry), _) => Some(crate::registry::Registry::place(&mut self.doc, entry)),
            (None, Some(index)) => Some(crate::foundry_import::add_opaque(&mut self.doc, index.kind_of(raw, via), raw)),
            (None, None) => None,
        }
    }

    /// A tab opened around one element just drawn in it: named after it, the cursor on it,
    /// and the tab that was standing blank — if one was — given way to it.
    fn settle_fresh_tab(&mut self, id: ElementId, blank: Option<usize>) {
        self.cursor = Some(id);
        self.center_camera();
        let name = self.doc.element(id).map(|e| e.display()).unwrap_or_default();
        self.tabs[self.tab].name = name.clone();
        if let Some(idx) = blank {
            self.drop_if_still_blank(idx);
        }
        self.say(format!("{name} — e to expand what it connects to"), Tone::Good);
    }

    /// A resource picked in the tree: a fresh architecture tab, on the ontology layer —
    /// where a Foundry export's object types and actions belong — holding just this one
    /// element, ready to `e`xpand. Does nothing more than make the tab if the id is somehow
    /// not in the export: the tree is only ever built from it, so that should not happen,
    /// but a stale row is not worth a panic.
    fn place_ontology_resource(&mut self, id: &str) {
        let blank = self.tab_is_blank(self.tab).then_some(self.tab);
        self.new_tab(View::Ontology);
        self.checkpoint();
        let Some(new_id) = self.ontology.as_ref().and_then(|index| index.place(&mut self.doc, id)) else { return };
        self.settle_fresh_tab(new_id, blank);
    }

    /// A link picked in the tree: the tree's shortcut for what picking `from`, then `e`,
    /// then this same connection, would otherwise take three moves to do — one undo step,
    /// since `place_ontology_resource`'s checkpoint already covers everything after it.
    fn place_ontology_link(&mut self, from: &str, to: &str) {
        self.place_ontology_resource(from);
        let Some(source) = self.cursor else { return };
        let Some(edge) = self.ontology.as_ref().and_then(|index| index.find_link(from, to)) else { return };
        self.add_ontology_connection(source, &edge);
    }

    /// `enter` on an element in the workbench: a fresh tab holding just this one thing — an
    /// architecture tab showing the layer it is on, or a freeform one for a plain shape,
    /// which is on none — ready to `e` (expand) into whatever it is really connected to
    /// anywhere in the workbench. `i` puts it in the tab already open instead.
    fn open_registry_resource(&mut self, key: &crate::registry::Key) {
        let Some(entry) = self.registry.as_ref().and_then(|r| r.entries.get(key)).cloned() else { return };
        let blank = self.tab_is_blank(self.tab).then_some(self.tab);
        self.new_tab(View::of(key.kind.layer()));
        self.checkpoint();
        let new_id = crate::registry::Registry::place(&mut self.doc, &entry);
        self.settle_fresh_tab(new_id, blank);
    }

    /// `i` on an element in the workbench: into the tab already open, beside what is being
    /// drawn there, rather than a tab of its own. On an architecture tab that is the layer
    /// the element is on, turned to first — a layer is its kinds, and an object type put on
    /// the data layer because that was the one showing would be a stranger there. A plain
    /// shape, and anything on a freeform tab, goes on the diagram that is showing.
    fn place_registry_resource(&mut self, key: &crate::registry::Key) {
        let Some(entry) = self.registry.as_ref().and_then(|r| r.entries.get(key)).cloned() else { return };
        if let Some(at) = self.layer_of_kind(key.kind) {
            self.switch_layer(at);
        }
        let (w, h) = key.kind.default_size();
        let (x, y) = self.free_spot(w, h);
        self.checkpoint();
        let new_id = crate::registry::Registry::place(&mut self.doc, &entry);
        if let Some(e) = self.doc.element_mut(new_id) {
            (e.x, e.y) = (x, y);
        }
        self.set_cursor(new_id);
        self.follow_camera();
        // What it is really joined to, of what is already drawn here, is drawn with it: the
        // same step, so one undo takes the shape and its lines back together.
        let linked = self.link_to_what_is_here(new_id);
        match linked {
            0 => self.say(format!("{} — e to expand what it connects to", entry.name), Tone::Good),
            n => self.say(format!("{} — joined to {n} shape{} already here; e for the rest it connects to", entry.name, if n == 1 { "" } else { "s" }), Tone::Good),
        }
    }

    /// Draw every line the export, or the workbench's other diagrams, have between `id`
    /// and a shape already on this diagram — in the direction each means, a link type with
    /// its cardinality and labels — and say how many. Only what is not drawn yet, and only
    /// lines: what crosses to another layer is a reference, and `e` offers those.
    fn link_to_what_is_here(&mut self, id: ElementId) -> usize {
        let Some(raw) = self.doc.element(id).map(known) else { return 0 };
        let here: std::collections::HashMap<String, ElementId> = self.doc.elements.iter().filter(|o| o.id != id).map(|o| (known(o), o.id)).collect();
        // The export's own first — it knows the labels — and then what a diagram draws that
        // the export does not say, as `e` lists them.
        let mut edges: Vec<Edge> = self.ontology.as_ref().map(|index| index.edges_of(&raw).cloned().collect()).unwrap_or_default();
        for drawn in self.registry.iter().flat_map(|reg| reg.edges.iter()).filter(|e| e.from != e.to && (e.from == raw || e.to == raw)) {
            let same = |e: &Edge| e.via == drawn.via && ((e.from == drawn.from && e.to == drawn.to) || (e.from == drawn.to && e.to == drawn.from));
            if !edges.iter().any(same) {
                edges.push(drawn.clone());
            }
        }
        let frame = self.doc.metadata.view.is_frame();
        let mut joined: Vec<ElementId> = Vec::new();
        for edge in edges {
            let kind = match edge.via {
                Via::Line(kind) => kind,
                // On a frame the thing referred to is on the same diagram, and the
                // reference is a line.
                Via::Reference if frame => RelationKind::Refers,
                _ => continue,
            };
            let outward = edge.from == raw;
            let Some(&other) = here.get(if outward { &edge.to } else { &edge.from }) else { continue };
            let (from, to) = if outward { (id, other) } else { (other, id) };
            if self.doc.relations.iter().any(|r| r.kind == kind && r.from == from && r.to == to) {
                continue;
            }
            let Ok(rel) = self.doc.connect(kind, from, to) else { continue };
            if kind == RelationKind::LinkType {
                crate::foundry_import::apply_link_notation(&mut self.doc, rel, &edge);
            }
            if !joined.contains(&other) {
                joined.push(other);
            }
        }
        // And on a frame, what follows from references in a row, to the shapes here that
        // it reaches only by way of things the frame leaves out: a service and its
        // database, with no object type between them. Not where a line already joins them.
        if frame {
            let placed: HashSet<&str> = here.keys().map(String::as_str).collect();
            for down in [true, false] {
                for far in self.derived_ends(&raw, &placed, down) {
                    let Some(&other) = here.get(&far) else { continue };
                    let (from, to) = if down { (id, other) } else { (other, id) };
                    let said = |doc: &Document| Some(crate::ontology::says(doc.element(from)?.kind, doc.element(to)?.kind).ok()?.derived);
                    if said(&self.doc) != Some(true) || self.doc.relations.iter().any(|r| (r.from == from && r.to == to) || (r.from == to && r.to == from)) {
                        continue;
                    }
                    if self.doc.connect(RelationKind::Derived, from, to).is_ok() && !joined.contains(&other) {
                        joined.push(other);
                    }
                }
            }
        }
        joined.len()
    }

    // ─── frames ─────────────────────────────────────────────────────────────

    /// Every reference the workbench has — the export's, and the ones the layers of its
    /// diagrams make — by what each end is known as. `down` is the way a reference goes,
    /// each thing with what it refers to; otherwise each thing with what refers to it.
    fn workbench_references(&self, down: bool) -> std::collections::HashMap<&str, Vec<&str>> {
        let mut out: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
        let export = self.ontology.iter().flat_map(|index| index.edges().iter());
        let drawn = self.registry.iter().flat_map(|reg| reg.edges.iter());
        for e in export.chain(drawn).filter(|e| e.via == Via::Reference && e.from != e.to) {
            let (a, b) = if down { (e.from.as_str(), e.to.as_str()) } else { (e.to.as_str(), e.from.as_str()) };
            let ends = out.entry(a).or_default();
            if !ends.contains(&b) {
                ends.push(b);
            }
        }
        out
    }

    /// What `raw` has to do with by references in a row: everything reached from it in two
    /// steps or more — down the stack, or up it — going on only through things that are
    /// not in `placed`. It is `planes::Stack::only`'s walk, over the whole workbench: two
    /// things are joined by way of what is left out, and a thing on the frame is where a
    /// chain stops, since the frame's own lines say the rest from there.
    fn derived_ends(&self, raw: &str, placed: &HashSet<&str>, down: bool) -> Vec<String> {
        let next = self.workbench_references(down);
        let mut seen: HashSet<&str> = HashSet::from([raw]);
        let mut walk: Vec<(&str, usize)> = vec![(raw, 0)];
        let mut ends = Vec::new();
        while let Some((at, depth)) = walk.pop() {
            for &to in next.get(at).into_iter().flatten() {
                if !seen.insert(to) {
                    continue;
                }
                if depth >= 1 {
                    ends.push(to.to_string());
                }
                if !placed.contains(to) {
                    walk.push((to, depth + 1));
                }
            }
        }
        ends
    }

    /// What a frame draws that the workbench's layers do not say: a reference no layer
    /// makes, a derived line no chain of references bears out — each with the line. Only
    /// of lines whose two ends the workbench knows; a shape it does not have is counted
    /// apart, since a frame may be drawn ahead of the model. Nothing, with no workbench.
    fn not_borne_out(&self) -> (Vec<RelationId>, usize) {
        if !self.doc.metadata.view.is_frame() || (self.registry.is_none() && self.ontology.is_none()) {
            return (Vec::new(), 0);
        }
        let has = |raw: &str| self.registry.as_ref().is_some_and(|r| r.by_token(raw).is_some()) || self.ontology.as_ref().is_some_and(|i| i.defines(raw));
        let strangers = self.doc.elements.iter().filter(|e| !e.kind.is_sketch() && !e.kind.is_composite() && !has(&known(e))).count();
        let said = self.workbench_references(true);
        let mut lines = Vec::new();
        for r in self.doc.relations.iter().filter(|r| r.kind.family() == crate::ontology::Family::Crossing) {
            let (Some(a), Some(b)) = (self.doc.element(r.from), self.doc.element(r.to)) else { continue };
            // A reference goes down, whichever way the line was drawn.
            let (upper, lower) = if b.kind.layer().is_above(a.kind.layer()) { (known(b), known(a)) } else { (known(a), known(b)) };
            if !has(&upper) || !has(&lower) {
                continue;
            }
            let holds = match r.kind {
                RelationKind::Refers => said.get(upper.as_str()).is_some_and(|ends| ends.contains(&lower.as_str())),
                _ => self.derived_ends(&upper, &HashSet::new(), true).contains(&lower),
            };
            if !holds {
                lines.push(r.id);
            }
        }
        (lines, strangers)
    }

    /// `gf`, `:frame`: a frame of the cursor's shape — a new tab holding it, everything it
    /// rests on down the stack and everything that rests on it, each reference between
    /// them drawn as a line, and whatever lines its layers have between two of them. A
    /// copy, arranged a layer to a row with the business at the top: the frame is its own
    /// diagram from here, and the five layers are not touched.
    ///
    /// With no shape under the cursor, or on a tab with no layers to read, it is an empty
    /// frame — what `:tabnew frame` makes.
    fn frame_of_cursor(&mut self, name: &str) {
        use crate::ontology::Layer;
        let start = self.cursor_element().and_then(|e| Some(Ref { layer: self.doc.metadata.view.layer()?, id: e.id }));
        let Some(start) = start else {
            self.new_tab(View::Frame);
            if !name.is_empty() {
                self.tabs[self.tab].name = name.to_string();
            }
            self.say(format!("new frame tab: {} — i in the workbench puts a shape on it, a adds one", self.tab_name()), Tone::Good);
            return;
        };
        let mut frame = Document::on(View::Frame);
        let mut made: Vec<(Ref, ElementId)> = Vec::new();
        {
            let docs = self.layer_docs();
            let stack = crate::planes::compose(&docs);
            // Down from it, and up from it: what was said, and holds.
            let mut held: Vec<Ref> = vec![start];
            for down in [true, false] {
                let mut walk = vec![start];
                while let Some(at) = walk.pop() {
                    for r in stack.risers.iter().filter(|r| !r.derived && r.says.is_ok() && if down { r.from == at } else { r.to == at }) {
                        let next = if down { r.to } else { r.from };
                        if !held.contains(&next) {
                            held.push(next);
                            walk.push(next);
                        }
                    }
                }
            }
            let doc_of = |l: Layer| stack.planes.iter().find(|(p, _)| *p == l).map(|(_, d)| *d);
            // A layer to a row, the business at the top, each row in the middle of the widest.
            const GAP_X: f64 = 6.0;
            // Room between two rows for a line, its verb, and the marker under a shape with a schema.
            const GAP_Y: f64 = 7.0;
            let rows: Vec<Vec<(Ref, &Element)>> = Layer::FIVE
                .iter()
                .rev()
                .map(|l| held.iter().filter(|r| r.layer == *l).filter_map(|r| Some((*r, doc_of(*l)?.element(r.id)?))).collect::<Vec<_>>())
                .filter(|row: &Vec<(Ref, &Element)>| !row.is_empty())
                .collect();
            let width = |row: &Vec<(Ref, &Element)>| row.iter().map(|(_, e)| e.w).sum::<f64>() + GAP_X * (row.len() as f64 - 1.0);
            let widest = rows.iter().map(width).fold(0.0, f64::max);
            let mut y = 2.0;
            for row in &rows {
                let mut x = (4.0 + (widest - width(row)) / 2.0).round();
                for (at, e) in row {
                    let id = frame.alloc_element_id();
                    // Its references are lines here, and its drawing layer was its own diagram's.
                    frame.elements.push(Element { id, x, y, refs: Vec::new(), layer: 0, ..(*e).clone() });
                    made.push((*at, id));
                    x += e.w + GAP_X;
                }
                y += row.iter().map(|(_, e)| e.h).fold(0.0, f64::max) + GAP_Y;
            }
            let new = |at: Ref| made.iter().find(|(r, _)| *r == at).map(|(_, id)| *id);
            for r in stack.risers.iter().filter(|r| !r.derived && r.says.is_ok()) {
                if let (Some(from), Some(to)) = (new(r.from), new(r.to)) {
                    let _ = frame.connect(RelationKind::Refers, from, to);
                }
            }
            // The layers' own lines between two things that are both here, as they are drawn
            // there — but not their bends, which were places on another page.
            for (layer, doc) in &stack.planes {
                for r in &doc.relations {
                    if let (Some(from), Some(to)) = (new(Ref { layer: *layer, id: r.from }), new(Ref { layer: *layer, id: r.to })) {
                        let id = frame.alloc_relation_id();
                        frame.relations.push(Relation { id, from, to, layer: 0, bends: Vec::new(), from_port: None, to_port: None, elbow: None, ..r.clone() });
                    }
                }
            }
        }
        let called = self.cursor_element().map(|e| e.display()).unwrap_or_default();
        let (shapes, layers) = (frame.elements.len(), Layer::FIVE.iter().filter(|l| made.iter().any(|(r, _)| r.layer == **l)).count());
        let title = if name.is_empty() { format!("{called} frame") } else { name.to_string() };
        self.tabs.push(TabSlot::of(Tab { name: title, layers: vec![frame], layer: 0 }));
        self.switch_tab(self.tabs.len() - 1);
        if let Some((_, id)) = made.iter().find(|(r, _)| *r == start) {
            self.set_cursor(*id);
        }
        self.center_camera();
        self.say(format!("a frame of {called} — {shapes} shape{} of {layers} layer{}, with what it rests on and what rests on it", if shapes == 1 { "" } else { "s" }, if layers == 1 { "" } else { "s" }), Tone::Good);
    }

    /// `e` — expand: every real connection `source` has, in the export it came out of or in
    /// the workbench's registry, that is not on this tab yet — each with the verb it is read
    /// aloud by. Nothing if `source` came from neither, or has none left. The one list: the
    /// command table's `can_expand` asks whether it is empty, and the picker shows it.
    ///
    /// A connection is a line to something on this layer, or a reference to (or from)
    /// something on another. A line is "already here" when its far end is drawn on this
    /// diagram; a reference, when it has been made — the far end being on its layer is not
    /// enough, since two object types may rest on one storage. A reference's verb is the
    /// ontology's (`refers`), read back from the far end when `source` is what is referred
    /// to; one the rules refuse is not offered, having no verb to be offered by, and neither
    /// is one on a freeform tab, which has no layer for the far end to go on.
    fn expand_rows(&self, source: ElementId) -> Vec<expandpick::Row> {
        let Some(here) = self.doc.element(source) else { return Vec::new() };
        let raw = known(here);
        // What is here already, by what each is known as: everything on this diagram, and
        // on the tab's other layers whatever this refers to or is referred to by.
        let mut here_already: Vec<String> = self.doc.elements.iter().map(known).collect();
        let tab = &self.tabs[self.tab];
        let this_layer = self.doc.metadata.view.layer();
        for parked in tab.layers.iter().enumerate().filter(|(at, _)| *at != tab.layer).map(|(_, p)| p) {
            let Some(layer) = parked.doc.metadata.view.layer() else { continue };
            for there in &parked.doc.elements {
                let referred_to = here.refs.contains(&Ref { layer, id: there.id });
                let refers_here = this_layer.is_some_and(|l| there.refs.contains(&Ref { layer: l, id: source }));
                if referred_to || refers_here {
                    here_already.push(known(there));
                }
            }
        }
        let placed: HashSet<&str> = here_already.iter().map(String::as_str).collect();
        // The export's connections first, then whatever else the workbench's diagrams draw
        // from here. A line somebody drew between the same two things the same way is the
        // export's own connection, drawn: offered once, as the export has it — it knows the
        // labels and the cardinality, and a drawn line only that it is there.
        let frame = self.doc.metadata.view.is_frame();
        // On a frame, after what is said of it: what follows from references in a row, to
        // things reached only by way of what the frame leaves out — each read from here,
        // down the stack and up it.
        let derived: Vec<expandpick::Row> = [true, false]
            .into_iter()
            .filter(|_| frame)
            .flat_map(|down| self.derived_ends(&raw, &placed, down).into_iter().map(move |far| (down, far)))
            .filter(|(_, far)| !placed.contains(far.as_str()))
            .filter_map(|(down, far)| {
                let (other_kind, other_label) = self.known_as(&far, Via::Reference)?;
                let verb = crate::ontology::says(here.kind, other_kind).ok().filter(|s| s.derived)?.verb;
                let (from, to) = if down { (raw.clone(), far) } else { (far, raw.clone()) };
                Some(expandpick::Row { edge: crate::foundry_import::plain_edge(Via::Derived, from, to), verb, other_kind, other_label })
            })
            .collect();
        let mut edges: Vec<Edge> = self.ontology.as_ref().map(|index| index.connections(&raw, &placed).into_iter().cloned().collect()).unwrap_or_default();
        for drawn in self.registry.as_ref().map(|reg| reg.connections(&raw, &placed)).unwrap_or_default() {
            let same = |e: &Edge| e.via == drawn.via && ((e.from == drawn.from && e.to == drawn.to) || (e.from == drawn.to && e.to == drawn.from));
            if !edges.iter().any(same) {
                edges.push(drawn);
            }
        }
        edges
            .into_iter()
            .filter_map(|edge| {
                let outward = edge.from == raw;
                let (other_kind, other_label) = self.known_as(if outward { &edge.to } else { &edge.from }, edge.via)?;
                let verb = match edge.via {
                    Via::Line(kind) => kind.verb(),
                    // Worked out below, for a frame, and never among the edges read here.
                    Via::Derived => return None,
                    // Listed after, by a test of its own for what is here already.
                    Via::Within => return None,
                    Via::Reference => {
                        // On a layer the far end goes on its own layer of the tab; on a
                        // frame it goes on the frame.
                        if !frame {
                            self.layer_of_kind(other_kind)?;
                        }
                        match outward {
                            true => crate::ontology::refers(here.kind, other_kind).ok()?,
                            false => crate::ontology::read_back(crate::ontology::refers(other_kind, here.kind).ok()?)?,
                        }
                    }
                };
                Some(expandpick::Row { edge, verb, other_kind, other_label })
            })
            .chain(self.nesting_rows(source))
            .chain(derived)
            .collect()
    }

    /// The nestings `source` has in the workbench's diagrams that this one does not draw:
    /// the box it is directly in there, and what is directly in it — each a row for `e`.
    ///
    /// A nesting is "already here" when it is drawn — the one wholly inside the other —
    /// and not when its far end merely is on the diagram, as a line's is: a network beside
    /// its datacenter is not in it yet, and the row is how it is put there. Read from the
    /// thing inside, the verb is the ontology's (`holds`); read from the box, it holds.
    /// A nesting the rules refuse is no edge of the registry's and is never offered.
    fn nesting_rows(&self, source: ElementId) -> Vec<expandpick::Row> {
        let (Some(here), Some(reg)) = (self.doc.element(source), &self.registry) else { return Vec::new() };
        let raw = known(here);
        let mut rows: Vec<expandpick::Row> = Vec::new();
        for edge in reg.edges.iter().filter(|e| e.via == Via::Within && e.from != e.to && (e.from == raw || e.to == raw)) {
            // Two diagrams that draw one nesting say it once.
            if rows.iter().any(|r| r.edge.from == edge.from && r.edge.to == edge.to) {
                continue;
            }
            let inward = edge.from == raw;
            let far = if inward { &edge.to } else { &edge.from };
            let Some((other_kind, other_label)) = self.known_as(far, Via::Within) else { continue };
            let drawn = self.placed_as(far).and_then(|id| self.doc.element(id)).is_some_and(|other| if inward { here.inside(other) } else { other.inside(here) });
            if drawn {
                continue;
            }
            let verb = match inward {
                true => crate::ontology::holds(other_kind, here.kind),
                false => crate::ontology::holds(here.kind, other_kind).map(|_| "holds"),
            };
            let Ok(verb) = verb else { continue };
            rows.push(expandpick::Row { edge: edge.clone(), verb, other_kind, other_label });
        }
        rows
    }

    /// The nesting half of `add_ontology_connection`: nothing is drawn between the two —
    /// the one is put inside the other, which is how a nesting is said. `inward` is whether
    /// `source` is the thing inside. A box not on the diagram yet is drawn around `source`;
    /// anything else is put into the box, which is made larger if it has no room. Either
    /// way every box that held the one that grew is grown to hold it still, so what the
    /// diagram already said by position it still says.
    fn add_nesting(&mut self, source: ElementId, other_raw: &str, inward: bool) -> Option<ElementId> {
        let fresh = self.placed_as(other_raw).is_none();
        // Asked before the far end is drawn: a shape just placed is wherever it was put
        // down, and that is no statement about anything.
        let around_source = self.boxes_around(source);
        let other = self.place_known(other_raw, Via::Within)?;
        let (thing, boundary) = if inward { (source, other) } else { (other, source) };
        if fresh && inward {
            // The boxes the thing is in now are the ones the new box goes inside.
            let around = around_source;
            let t = self.doc.element(thing)?;
            let (x, y, w, h) = (t.x - NEST_PAD.0, t.y - NEST_TOP, t.w + 2.0 * NEST_PAD.0, t.h + NEST_TOP + NEST_PAD.1);
            if let Some(b) = self.doc.element_mut(boundary) {
                (b.x, b.y, b.w, b.h) = (x, y, w, h);
            }
            // Under what it was drawn around, not over it.
            self.doc.raise_element(boundary, crate::model::Raise::Back);
            self.grow_to_hold(&around, boundary);
        } else {
            let around = if inward { self.boxes_around(boundary) } else { around_source };
            self.put_inside(thing, boundary, fresh);
            self.grow_to_hold(&around, boundary);
        }
        Some(other)
    }

    /// The boxes `id` is wholly inside on this diagram, smallest first.
    fn boxes_around(&self, id: ElementId) -> Vec<ElementId> {
        let Some(e) = self.doc.element(id) else { return Vec::new() };
        let mut boxes: Vec<&Element> = self.doc.elements.iter().filter(|b| b.id != id && b.kind.is_composite() && e.inside(b)).collect();
        boxes.sort_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
        boxes.into_iter().map(|b| b.id).collect()
    }

    /// Make each of `boxes` — smallest first, each around the one before — large enough to
    /// hold `inner` again, after `inner` grew or was drawn: out to the right and down, and
    /// up and to the left where the new box reaches past them.
    fn grow_to_hold(&mut self, boxes: &[ElementId], inner: ElementId) {
        let mut held = inner;
        for &outer in boxes {
            let Some((x, y, r, b)) = self.doc.element(held).map(|e| (e.x - NEST_PAD.0, e.y - NEST_TOP, e.right() + NEST_PAD.0, e.bottom() + NEST_PAD.1)) else { return };
            if let Some(o) = self.doc.element_mut(outer) {
                let (left, top) = (o.x.min(x), o.y.min(y));
                let (right, bottom) = (o.right().max(r), o.bottom().max(b));
                (o.x, o.y, o.w, o.h) = (left, top, right - left, bottom - top);
            }
            held = outer;
        }
    }

    /// Move `thing` — and, if it is a box, what is in it — to a place inside `boundary`
    /// that nothing else in the box is on: the first there is, reading across and down.
    /// With no room, it goes under what the box holds and the box is made taller, and wider
    /// if the thing is. A thing just drawn (`fresh`) has nothing in it yet, whatever lies
    /// where it was put down.
    fn put_inside(&mut self, thing: ElementId, boundary: ElementId, fresh: bool) {
        let (Some(t), Some(b)) = (self.doc.element(thing).cloned(), self.doc.element(boundary).cloned()) else { return };
        let mut moved = vec![thing];
        if !fresh {
            moved.extend(self.doc.members(thing));
        }
        // What is in the box already, each with a gutter kept clear around it.
        let taken: Vec<(f64, f64, f64, f64)> = self
            .doc
            .elements
            .iter()
            .filter(|e| e.id != boundary && !moved.contains(&e.id) && e.inside(&b))
            .map(|e| (e.x - NEST_GAP.0, e.y - NEST_GAP.1, e.right() + NEST_GAP.0, e.bottom() + NEST_GAP.1))
            .collect();
        let clear = |x: f64, y: f64| !taken.iter().any(|&(l, top, r, bot)| x < r && l < x + t.w && y < bot && top < y + t.h);
        let (x0, y0) = (b.x + NEST_PAD.0, b.y + NEST_TOP);
        let (x1, y1) = (b.right() - NEST_PAD.0 - t.w, b.bottom() - NEST_PAD.1 - t.h);
        let mut spot = None;
        let mut y = y0;
        'rows: while y <= y1 {
            let mut x = x0;
            while x <= x1 {
                if clear(x, y) {
                    spot = Some((x, y));
                    break 'rows;
                }
                x += 1.0;
            }
            y += 1.0;
        }
        let (x, y) = spot.unwrap_or_else(|| (x0, taken.iter().map(|&(_, _, _, bot)| bot).fold(y0, f64::max)));
        self.shift(&moved, x - t.x, y - t.y);
        if let Some(bx) = self.doc.element_mut(boundary) {
            bx.w = bx.w.max(x + t.w + NEST_PAD.0 - bx.x);
            bx.h = bx.h.max(y + t.h + NEST_PAD.1 - bx.y);
        }
    }

    /// The link a foreign-key row in the property browser backs, if any — `e` there expands
    /// it, the same connection `e` on the diagram would offer for the object type it belongs
    /// to. `None` for a row that is not a foreign key, or an element the export does not know.
    fn props_fk_edge(&self) -> Option<Edge> {
        let st = self.props.as_ref()?;
        let el = self.doc.element(st.target)?;
        let api_name = el.properties.get(st.sel)?.api_name.as_deref()?;
        self.ontology.as_ref()?.foreign_key_edge(el.rid.as_deref()?, api_name)
    }

    /// Add one connection `source` has: a line, with its far end drawn here (or found, if
    /// something else already drew it) in the direction the edge itself means and — for a
    /// link type — with its cardinality and labels; or a reference, with its far end on the
    /// layer it belongs on. The caller has taken the checkpoint, so this is one undo step
    /// whether it is called once or, from "add all", many times. Returns the far end when it
    /// is on this diagram, so a caller can move the cursor there (`e` in the property
    /// browser does).
    fn add_ontology_connection(&mut self, source: ElementId, edge: &Edge) -> Option<ElementId> {
        let source_raw = self.doc.element(source).map(known)?;
        let outward = edge.from == source_raw;
        let other_raw = if outward { &edge.to } else { &edge.from };
        match edge.via {
            Via::Line(kind) => {
                let other = self.place_known(other_raw, edge.via)?;
                let (from, to) = if outward { (source, other) } else { (other, source) };
                let Ok(rel) = self.doc.connect(kind, from, to) else { return Some(other) };
                if kind == RelationKind::LinkType {
                    crate::foundry_import::apply_link_notation(&mut self.doc, rel, edge);
                }
                self.place_expanded(source, other, edge.prefers_vertical());
                Some(other)
            }
            // On a frame both things are on the one diagram, and what crosses is a line:
            // the reference, or what follows from references in a row.
            Via::Reference | Via::Derived if self.doc.metadata.view.is_frame() => {
                let other = self.place_known(other_raw, Via::Reference)?;
                let (from, to) = if outward { (source, other) } else { (other, source) };
                let kind = if edge.via == Via::Derived { RelationKind::Derived } else { RelationKind::Refers };
                if !self.doc.relations.iter().any(|r| r.kind == kind && r.from == from && r.to == to) {
                    let _ = self.doc.connect(kind, from, to);
                }
                // Under what it rests on, over what rests on it — the way the stack is read.
                self.place_expanded(source, other, true);
                Some(other)
            }
            Via::Reference => {
                self.add_ontology_reference(source, other_raw, outward);
                None
            }
            // Only a frame offers one.
            Via::Derived => None,
            Via::Within => self.add_nesting(source, other_raw, outward),
        }
    }

    /// The reference half of `add_ontology_connection`. Nothing is drawn between the two:
    /// what an object type has to do with the storage that embodies it is a reference, on
    /// the object type, and the storage is on the layer beneath. So the far end is put on
    /// its own layer — visited for it, the view left where it is — as that layer's own undo
    /// step, and the reference is made by the path `R` makes one by, on whichever of the two
    /// it is that refers.
    fn add_ontology_reference(&mut self, source: ElementId, other_raw: &str, outward: bool) {
        let Some((other_kind, other_name)) = self.known_as(other_raw, Via::Reference) else { return };
        let (Some(at), Some(here)) = (self.layer_of_kind(other_kind), self.doc.metadata.view.layer()) else { return };
        let Some((kind, who)) = self.doc.element(source).map(|e| (e.kind, e.display())) else { return };
        let (w, h) = other_kind.default_size();
        let other = self.visiting(at, |app| {
            app.checkpoint();
            let id = match app.placed_as(other_raw) {
                Some(id) => id,
                None => {
                    let (x, y) = app.free_spot(w, h);
                    let id = app.place_known(other_raw, Via::Reference)?;
                    if let Some(e) = app.doc.element_mut(id) {
                        (e.x, e.y) = (x, y);
                    }
                    id
                }
            };
            // When it is the far end that refers, the reference is its, made where it is.
            let back = Ref { layer: here, id: source };
            if !outward && !app.doc.element(id).is_some_and(|e| e.refs.contains(&back)) {
                app.toggle_reference(id, back);
            }
            Some(id)
        });
        let Some(other) = other else { return };
        let to = Ref { layer: other_kind.layer(), id: other };
        if outward && !self.doc.element(source).is_some_and(|e| e.refs.contains(&to)) {
            self.toggle_reference(source, to);
        }
        // Said, because nothing appears on this layer but, at most, a name under the shape.
        let on = format!("{other_name} is on the {} layer", other_kind.layer().name());
        let (referrer, referred, says) = match outward {
            true => (who, other_name, crate::ontology::refers(kind, other_kind)),
            false => (other_name, who, crate::ontology::refers(other_kind, kind)),
        };
        if let Ok(verb) = says {
            self.say(format!("{referrer} {verb} {referred} — a reference, not a line: {on}"), Tone::Good);
        }
    }

    /// Where a freshly expanded neighbour lands. Side by side by default — a column to the
    /// right of the element being expanded, stacked downward if more than one lands there.
    /// But a line drawn straight across to it carries this edge's own label, and a label too
    /// long for that gutter (`Edge::prefers_vertical`) bleeds into the boxes on either side of
    /// it, or — once elements stop lining up — smears across a diagonal. So a long label gets
    /// a straight line under the element instead, where it has the room a sentence needs.
    /// Neither is a general layout, just enough that expanding one element's neighbourhood
    /// never has to fight the rest of the diagram for space.
    fn place_expanded(&mut self, source: ElementId, new_el: ElementId, vertical: bool) {
        let Some(src) = self.doc.element(source) else { return };
        let (sx, sy, sw, sh) = (src.x, src.y, src.w, src.h);
        let others = || self.doc.elements.iter().filter(|e| e.id != new_el);
        let (x, y) = if vertical {
            let below: f64 = others().filter(|e| e.x < sx + sw && e.x + e.w > sx).map(|e| e.y + e.h + layout::GUT_Y).fold(sy + sh + layout::GUT_Y, f64::max);
            (sx, below)
        } else {
            let below: f64 = others().filter(|e| e.x >= sx + sw).map(|e| e.y + e.h + layout::GUT_Y).fold(sy, f64::max);
            (sx + sw + layout::GUT_X, below)
        };
        if let Some(e) = self.doc.element_mut(new_el) {
            e.x = x;
            e.y = y;
        }
    }

    /// `e`: open the list of what the cursor's element really connects to. The command
    /// table (`Where::can_expand`) already refused the key if there is nothing to show, so
    /// this is never opened empty.
    fn open_expand(&mut self) {
        let Some(source) = self.cursor else { return };
        self.expandpick = Some(expandpick::State::new(self.expand_rows(source)));
    }

    /// What the expand picker decided, carried out — whether a key decided it or a click.
    /// One undo step on this diagram, however many were added; none at all if everything
    /// added went on other layers, which keep their own.
    fn expand_decided(&mut self, outcome: expandpick::Outcome) {
        let Some(st) = &self.expandpick else { return };
        let edges: Vec<Edge> = match outcome {
            expandpick::Outcome::Nothing => return,
            expandpick::Outcome::Cancel => Vec::new(),
            expandpick::Outcome::One(i) => st.rows.get(i).map(|r| r.edge.clone()).into_iter().collect(),
            expandpick::Outcome::All => st.rows.iter().map(|r| r.edge.clone()).collect(),
        };
        self.expandpick = None;
        let Some(source) = self.cursor.filter(|_| !edges.is_empty()) else { return };
        self.checkpoint();
        for edge in &edges {
            self.add_ontology_connection(source, edge);
        }
        if self.undo.last() == Some(&self.doc) {
            self.undo.pop();
        }
        self.follow_camera();
    }

    /// The conflict resolver's keys: one conflict answered, or all that are left.
    fn conflict_key(&mut self, k: KeyEvent) {
        let Some(st) = &mut self.conflictpick else { return };
        match st.key(k) {
            conflictpick::Outcome::Nothing => return,
            conflictpick::Outcome::Read => st.read(),
            conflictpick::Outcome::Resolve { take_incoming } => st.answer(take_incoming),
            conflictpick::Outcome::ResolveAll { take_incoming } => {
                while st.current().is_some() {
                    st.answer(take_incoming);
                }
            }
            // Stopped early: whatever is left is kept as it is drawn.
            conflictpick::Outcome::Done => st.stop(),
        }
        if !st.finished() {
            return;
        }
        // Answered to the end, or stopped: what was taken is carried out now, all of it at
        // once — a file that holds three of them is read and written the one time.
        let (asked, taken) = (st.conflicts.len(), std::mem::take(&mut st.taken));
        self.conflictpick = None;
        match (asked, taken.is_empty()) {
            (0, _) => {}
            (_, true) => self.say("kept as drawn — nothing was changed; the next import asks again", Tone::Note),
            (_, false) => self.take_from_export(&taken),
        }
    }

    /// What the import browser decided, carried out — whether a key decided it or a click.
    fn import_decided(&mut self, outcome: importdlg::Outcome) {
        match outcome {
            importdlg::Outcome::Nothing => {}
            importdlg::Outcome::Cancel => self.importdlg = None,
            importdlg::Outcome::Import(path) => {
                self.importdlg = None;
                if self.dirty() && !is_ontology_export(&path) {
                    self.ask(Confirm::Discard(Pending::Import(path)));
                } else if let Err(e) = self.import_path(path) {
                    self.say(e, Tone::Bad);
                }
            }
        }
    }

    /// The model tree's keys — arrows move and fold, like the add palette, so every letter
    /// can go to the search instead.
    fn tree_key(&mut self, k: KeyEvent) {
        let Some(st) = &mut self.tree else { return };
        match k.code {
            KeyCode::Esc => self.tree = None,
            KeyCode::Char(':') => {
                self.tree = None;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Down => st.move_by(1, &tree::rows(&self.model_tree, &st.filter)),
            KeyCode::Up => st.move_by(-1, &tree::rows(&self.model_tree, &st.filter)),
            KeyCode::Backspace => st.retype(|f| {
                f.pop();
            }),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => st.retype(|f| f.push(c)),
            KeyCode::Right => {
                let rows = tree::rows(&self.model_tree, &st.filter);
                if let Some(path) = rows.get(st.sel).map(|r| r.path.clone()) {
                    tree::expand(&mut self.model_tree, &path);
                }
            }
            KeyCode::Left => {
                let rows = tree::rows(&self.model_tree, &st.filter);
                if let Some(path) = rows.get(st.sel).map(|r| r.path.clone()) {
                    tree::collapse(&mut self.model_tree, &path);
                }
            }
            KeyCode::Enter => {
                let rows = tree::rows(&self.model_tree, &st.filter);
                let Some(row) = rows.get(st.sel).cloned() else { return };
                match row.kind {
                    tree::RowKind::Folder { .. } => tree::toggle(&mut self.model_tree, &row.path),
                    tree::RowKind::Resource { id, .. } => {
                        self.tree = None;
                        self.place_ontology_resource(&id);
                    }
                    tree::RowKind::Link { from, to } => {
                        self.tree = None;
                        self.place_ontology_link(&from, &to);
                    }
                }
            }
            _ => {}
        }
    }

    /// The content search's keys — a query and a flat list of hits; `enter` on one opens
    /// that file and drops both the search and the workbench under it, as `enter` on a
    /// diagram's row in the workbench does: go and look at it.
    fn grep_key(&mut self, k: KeyEvent) {
        let Some(st) = &mut self.grep else { return };
        let hits = self.registry.as_ref().map(|r| grep::results(&st.query, r)).unwrap_or_default();
        match k.code {
            KeyCode::Esc => self.grep = None,
            KeyCode::Backspace => st.retype(|q| {
                q.pop();
            }),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => st.retype(|q| q.push(c)),
            KeyCode::Up => st.move_by(-1, hits.len()),
            KeyCode::Down => st.move_by(1, hits.len()),
            KeyCode::Enter => {
                if let Some(hit) = hits.into_iter().nth(st.sel) {
                    self.grep = None;
                    self.leave_workbench();
                    self.workbench_open_diagram(hit.path);
                }
            }
            _ => {}
        }
    }

    // ─── the document ───────────────────────────────────────────────────────

    /// Open a file, replacing whatever is here. The caller has already decided that is fine.
    /// What was named on the command line: a folder is a workbench — opened as `:workbench`
    /// opens one, its panel up — and anything else is a diagram's file.
    pub fn open_given(&mut self, path: PathBuf) -> Result<(), String> {
        if path.is_dir() {
            self.open_workbench(path);
            return Ok(());
        }
        self.open_path(path)
    }

    pub fn open_path(&mut self, path: PathBuf) -> Result<(), String> {
        let (ws, converted) = persistence::load_noting(&path).map_err(|e| e.to_string())?;
        self.load_workspace(ws);
        self.saved = self.serialized();
        self.path = Some(path.clone());
        // Another file in place of the session: the draft was of what it replaced.
        self.clear_draft();
        let (said, tone) = Self::opened(&path, converted);
        self.say(said, tone);
        Ok(())
    }

    /// What to say of a file just opened, given how many of its shapes and lines were drawn
    /// in the vocabulary from before the five layers and have been made plain.
    fn opened(path: &Path, converted: usize) -> (String, Tone) {
        match converted {
            0 => (format!("opened {}", path.display()), Tone::Good),
            // Said once, at the moment it happened: the file on disk is untouched until :w.
            n => (format!("opened {} — an older format: {n} shapes and lines are now plain ones; :help layers", path.display()), Tone::Note),
        }
    }

    /// `:import`: a file in someone else's format — a draw.io file, read into a workspace
    /// of one tab named after it, or a Foundry ontology export, which is kept and not drawn
    /// ([`App::import_ontology`]). Which format is told by what the file holds, not by what
    /// it is called. The workspace has no path of its own — the file imported is not ours to
    /// write back to — so the first `:w` asks where.
    pub fn import_path(&mut self, path: PathBuf) -> Result<(), String> {
        let prefix = sniff_prefix(&path)?;
        if sniff_is_foundry_ontology(&prefix) {
            return self.import_ontology(path);
        }
        if !prefix.contains("<mxfile") {
            return Err(format!("{}: not a draw.io file or a Foundry ontology export — :import reads those; :open reads this app's own", path.display()));
        }
        let crate::drawio_import::Imported { doc, loose } = crate::drawio_import::import(&path).map_err(|e| e.to_string())?;
        persistence::validate(&doc).map_err(|why| format!("{}: {why}", path.display()))?;
        let (shapes, lines) = (doc.elements.len(), doc.relations.len());
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "diagram 1".into());
        self.load_workspace(Workspace::single(name, doc));
        self.saved = self.serialized();
        self.path = None;
        let came = format!("imported {} — {shapes} shapes, {lines} lines", path.display());
        match loose {
            0 => self.say(came, Tone::Good),
            n => self.say(format!("{came}; {n} with a loose end left out"), Tone::Note),
        }
        Ok(())
    }

    /// A Foundry ontology export. Everything a real one holds is a tangle if drawn at once,
    /// so nothing is: the export is kept, and the tree opens on its own to pick from. What
    /// is open stays open — an export draws nothing and replaces nothing, and the second
    /// import of an ontology is made by somebody in the middle of drawing it.
    ///
    /// It is the one import refused without a workbench, because the workbench is where it
    /// is kept: a copy in the folder ([`crate::workbench::export_path`]), read back whenever
    /// the workbench is opened, and what it defines in the workbench's elements at once
    /// (`Registry::absorb`).
    ///
    /// The second time, it is an update. What changed since the export before is said
    /// ([`crate::foundry_import::Index::changes_since`]); every resource a diagram draws
    /// differently from what the export now says is asked about, one at a time
    /// ([`App::export_conflicts`]); and what the export no longer defines is left drawn and
    /// marked, for `:lint` to go to. Everything is matched by RID and by nothing else.
    fn import_ontology(&mut self, path: PathBuf) -> Result<(), String> {
        let Some(root) = self.workbench_root.clone().filter(|_| self.registry.is_some()) else {
            return Err("no workbench is open to keep a Foundry ontology export in — :workbench <dir> first, then :import that export again".into());
        };
        let index = crate::foundry_import::import(&path).map_err(|e| e.to_string())?;
        // Kept before anything is changed: an export that cannot be kept is not half
        // imported. The copy is the file as it was given, byte for byte.
        let kept = crate::workbench::export_path(&root);
        let already_there = path.canonicalize().is_ok_and(|p| kept.canonicalize().is_ok_and(|k| k == p));
        if !already_there {
            std::fs::copy(&path, &kept).map_err(|e| format!("{}: the export could not be kept in the workbench — {e}", kept.display()))?;
        }
        let changes = self.ontology.as_ref().map(|before| index.changes_since(before));
        self.model_tree = index.tree();
        self.ontology = Some(index);
        // The registry again, with what this export defines in place of what the last did.
        self.rescan_workbench();
        let conflicts = self.export_conflicts();
        self.tree = Some(tree::State::new());
        let differ = match conflicts.len() {
            0 => String::new(),
            1 => "; 1 type is drawn differently".to_string(),
            n => format!("; {n} types are drawn differently"),
        };
        match &changes {
            None => self.say(format!("imported {} — kept in the workbench; nothing is drawn yet: pick a resource to start from{differ}", path.display()), Tone::Good),
            Some(c) => self.say(format!("imported {} — since the last export: {}{differ}", path.display(), c.in_short()), Tone::Good),
        }
        let changes = changes.unwrap_or_default();
        if !changes.is_empty() || !conflicts.is_empty() {
            self.conflictpick = Some(conflictpick::State::new(changes, conflicts));
        }
        Ok(())
    }

    /// The export this workbench keeps, read back — when the workbench is opened. `None` is
    /// the ordinary answer: no export yet, or one read. `Some` says why one that is there
    /// could not be read; the workbench opens all the same, without it.
    fn load_kept_export(&mut self) -> Option<String> {
        self.ontology = None;
        self.model_tree = Vec::new();
        self.tree = None;
        let kept = crate::workbench::export_path(self.workbench_root.as_deref()?);
        if !kept.is_file() {
            return None;
        }
        match crate::foundry_import::import(&kept) {
            Ok(index) => {
                self.model_tree = index.tree();
                self.ontology = Some(index);
                None
            }
            Err(e) => Some(format!(" — {} was not read: {e}", crate::workbench::EXPORT)),
        }
    }

    /// Whether a file is open here: one of the workbench's rows open as tabs, or the file
    /// this session itself was opened from. Such a file is not rewritten under the tabs
    /// that hold it — what is open is changed where it is, and saved when its owner says.
    fn is_open(&self, path: &Path) -> bool {
        let same = |other: &Path| other == path || other.canonicalize().is_ok_and(|o| path.canonicalize().is_ok_and(|p| p == o));
        self.path.as_deref().is_some_and(same) || self.tabs.iter().any(|t| t.source.as_deref().is_some_and(same))
    }

    /// Every resource the workbench's export says differently from how it is drawn — in a
    /// diagram that is open, on any layer of any tab, or in a file under the workbench that
    /// is not. One conflict a resource, by name, however many shapes draw it.
    fn export_conflicts(&self) -> Vec<crate::registry::Conflict> {
        let Some(index) = &self.ontology else { return Vec::new() };
        let mut out = Vec::new();
        for (t, tab) in self.tabs.iter().enumerate() {
            for (l, parked) in tab.layers.iter().enumerate() {
                let doc = if t == self.tab && l == tab.layer { &self.doc } else { &parked.doc };
                crate::registry::note_conflicts(index, doc, None, &mut out);
            }
        }
        for path in self.workbench_root.as_deref().map(crate::registry::diagram_files).unwrap_or_default() {
            if self.is_open(&path) {
                continue;
            }
            let Ok(ws) = persistence::load(&path) else { continue };
            for doc in ws.tabs.iter().flat_map(|t| &t.layers) {
                crate::registry::note_conflicts(index, doc, Some(&path), &mut out);
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.rid.cmp(&b.rid)));
        out
    }

    /// "Take the import's", carried out for every conflict so answered: each shape that is
    /// one of those resources is brought up to date with the export, wherever it is drawn.
    /// A diagram that is open is changed where it is — one undo step on each layer that had
    /// one to change, and unsaved until it is saved, like any other edit. A file that is
    /// not open is rewritten on disk: there is nobody to save it later, and a workbench
    /// half brought up to date would ask the same questions at the next import.
    fn take_from_export(&mut self, taken: &[crate::registry::Conflict]) {
        if taken.is_empty() {
            return;
        }
        // Taken out while the diagrams are changed, and put back: it is read throughout.
        let Some(index) = self.ontology.take() else { return };
        let rids: HashSet<String> = taken.iter().map(|c| c.rid.clone()).collect();
        let mut here = 0;
        let mut next = self.doc.clone();
        let n = crate::registry::bring_up_to_date(&index, &rids, &mut next);
        if n > 0 {
            self.checkpoint();
            self.doc = next;
            here += n;
        }
        let (showing_tab, showing_layer) = (self.tab, self.tabs[self.tab].layer);
        for (t, tab) in self.tabs.iter_mut().enumerate() {
            for (l, parked) in tab.layers.iter_mut().enumerate() {
                if t == showing_tab && l == showing_layer {
                    continue;
                }
                let mut next = parked.doc.clone();
                let n = crate::registry::bring_up_to_date(&index, &rids, &mut next);
                if n > 0 {
                    // That layer's own undo step, as a checkpoint there would have been.
                    parked.undo.push(std::mem::replace(&mut parked.doc, next));
                    if parked.undo.len() > UNDO_DEPTH {
                        parked.undo.remove(0);
                    }
                    parked.redo.clear();
                    here += n;
                }
            }
        }
        let mut files: Vec<&PathBuf> = Vec::new();
        for f in taken.iter().flat_map(|c| &c.files) {
            if !files.contains(&f) {
                files.push(f);
            }
        }
        let (mut on_disk, mut written, mut failed) = (0, 0, Vec::new());
        for f in files {
            match crate::registry::rewrite(&index, &rids, f) {
                Ok(0) => {}
                Ok(n) => {
                    on_disk += n;
                    written += 1;
                }
                Err(why) => failed.push(why),
            }
        }
        self.ontology = Some(index);
        self.after_document_change();
        self.rescan_workbench();
        let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let mut said = Vec::new();
        if here > 0 {
            said.push(format!("{} in what is open — u undoes it, :w keeps it", plural(here, "shape")));
        }
        if on_disk > 0 {
            said.push(format!("{} in {} rewritten", plural(on_disk, "shape"), plural(written, "file")));
        }
        match failed.first() {
            Some(why) => self.say(format!("brought up to date: {} — but {why}", if said.is_empty() { "nothing".to_string() } else { said.join("; ") }), Tone::Bad),
            None => self.say(format!("brought up to date with the export: {}", said.join("; ")), Tone::Good),
        }
    }

    fn new_document(&mut self) {
        self.load_workspace(Workspace::new());
        self.saved = self.serialized();
        self.path = None;
        // What the draft held was thrown away, or saved first.
        self.clear_draft();
    }

    pub fn dirty(&self) -> bool {
        self.serialized() != self.saved
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let now = std::mem::replace(&mut self.doc, prev);
            self.redo.push(now);
            self.after_document_change();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let now = std::mem::replace(&mut self.doc, next);
            self.undo.push(now);
            self.after_document_change();
        }
    }

    fn after_document_change(&mut self) {
        self.holding = None;
        self.reshape = None;
        self.bending = None;
        // A pick of something an undo took away is no pick.
        self.selection.retain(|id| self.doc.element(*id).is_some());
        // The sheet reads the document; after an undo it must read it again.
        if let Some(sh) = &mut self.sheet {
            sh.refresh(&self.doc);
        }
        self.selection.retain(|id| self.doc.element(*id).is_some());
        self.ensure_cursor();
    }

    fn say(&mut self, msg: impl Into<String>, tone: Tone) {
        self.status = Some((msg.into(), tone));
    }

    // ─── where the cursor is ────────────────────────────────────────────────

    /// Elements in reading order: top to bottom, then left to right.
    fn ordered(&self) -> Vec<ElementId> {
        let mut v: Vec<&Element> = self.doc.elements.iter().filter(|e| self.doc.element_visible(e.id)).collect();
        v.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap().then(a.x.partial_cmp(&b.x).unwrap()).then(a.id.cmp(&b.id)));
        v.into_iter().map(|e| e.id).collect()
    }

    fn ensure_cursor(&mut self) {
        let valid = self.cursor.is_some_and(|id| self.doc.element(id).is_some() && self.doc.element_visible(id));
        if !valid {
            self.cursor = self.ordered().first().copied();
            self.focus = 0;
        }
        let n = self.cursor.map_or(0, |id| self.doc.incident(id).len());
        if self.focus > n {
            self.focus = 0;
        }
    }

    fn set_cursor(&mut self, id: ElementId) {
        self.cursor = Some(id);
        self.focus = 0;
        self.node = Node::Centre;
        self.panned = false;
    }

    /// Move the view by `(dx, dy)` cells, and keep it there: a pan is on purpose, and the
    /// camera stops following the cursor until the cursor next moves.
    fn pan(&mut self, dx: f64, dy: f64) {
        self.camera = (self.camera.0 + dx, self.camera.1 + dy);
        self.panned = true;
    }

    /// A pan's steps: a few cells, or half the view.
    fn pan_step(&self, c: char, big: bool, count: usize) -> Option<(f64, f64)> {
        let (sx, sy) = if big { ((self.view_size.0 / 2) as f64, (self.view_size.1 / 2) as f64) } else { (PAN_X, PAN_Y) };
        let n = count as f64;
        Some(match c.to_ascii_lowercase() {
            'h' => (-sx * n, 0.0),
            'l' => (sx * n, 0.0),
            'k' => (0.0, -sy * n),
            'j' => (0.0, sy * n),
            _ => return None,
        })
    }

    /// `T`: start dragging the cursor's label — one undo step for the whole drag.
    fn start_placing(&mut self) {
        let Some(target) = self.target() else { return };
        if target == Target::Diagram {
            return;
        }
        if form::locked(&self.doc, target) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        self.checkpoint();
        self.placing = true;
        self.say("moving the label — hjkl drag it anywhere, HJKL four cells, 0 puts it back, esc leaves it", Tone::Note);
    }

    fn nudge_label(&mut self, dx: f64, dy: f64) {
        match self.target() {
            Some(Target::Element(id)) => {
                if let Some(e) = self.doc.element_mut(id) {
                    e.text.offset = (e.text.offset.0 + dx, e.text.offset.1 + dy);
                }
            }
            Some(Target::Relation(id, node)) => {
                // A label the app placed is taken in hand where it stands, not half way.
                if node == crate::model::Node::Centre {
                    self.doc.hold_label(id);
                }
                if let Some(r) = self.doc.relation_mut(id) {
                    let o = r.offset_mut(node);
                    *o = (o.0 + dx, o.1 + dy);
                }
            }
            _ => {}
        }
    }

    fn reset_label(&mut self) {
        match self.target() {
            Some(Target::Element(id)) => {
                if let Some(e) = self.doc.element_mut(id) {
                    e.text.offset = (0.0, 0.0);
                }
            }
            Some(Target::Relation(id, node)) => {
                if let Some(r) = self.doc.relation_mut(id) {
                    *r.offset_mut(node) = (0.0, 0.0);
                }
            }
            _ => {}
        }
    }

    /// The keys while a label is being moved: the reshape grammar, on the text.
    fn place_key(&mut self, k: KeyEvent, count: usize) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let n = count as f64;
        let step = |c: char, big: bool| -> Option<(f64, f64)> {
            let s = if big { BIG_STEP } else { 1.0 } * n;
            Some(match c {
                'h' => (-s, 0.0),
                'l' => (s, 0.0),
                'k' => (0.0, -s),
                'j' => (0.0, s),
                _ => return None,
            })
        };
        match k.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('T') => self.placing = false,
            KeyCode::Char('0') => self.reset_label(),
            KeyCode::Char(':') => {
                self.placing = false;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('?') => self.help = Some(help::State::new()),
            KeyCode::Left => self.nudge_label(-n, 0.0),
            KeyCode::Right => self.nudge_label(n, 0.0),
            KeyCode::Up => self.nudge_label(0.0, -n),
            KeyCode::Down => self.nudge_label(0.0, n),
            KeyCode::Backspace => self.nudge_label(-BIG_STEP * n, 0.0),
            KeyCode::Char(c) => {
                let big = ctrl || c.is_ascii_uppercase();
                if let Some((dx, dy)) = step(c.to_ascii_lowercase(), big) {
                    self.nudge_label(dx, dy);
                }
            }
            _ => {}
        }
    }

    /// The keys while panning: hjkl the view, HJKL half a screen, esc back.
    fn view_key(&mut self, k: KeyEvent, count: usize) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('v') => self.viewing = false,
            KeyCode::Char(':') => {
                self.viewing = false;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('?') => self.help = Some(help::State::new()),
            KeyCode::Left => self.pan(-PAN_X * count as f64, 0.0),
            KeyCode::Right => self.pan(PAN_X * count as f64, 0.0),
            KeyCode::Up => self.pan(0.0, -PAN_Y * count as f64),
            KeyCode::Down => self.pan(0.0, PAN_Y * count as f64),
            KeyCode::Char(c) => {
                if let Some((dx, dy)) = self.pan_step(c, ctrl || c.is_ascii_uppercase(), count) {
                    self.pan(dx, dy);
                }
            }
            _ => {}
        }
    }

    fn focused_relation(&self) -> Option<RelationId> {
        if self.focus == 0 {
            return None;
        }
        self.doc.incident(self.cursor?).get(self.focus - 1).copied()
    }

    fn cursor_element(&self) -> Option<&Element> {
        self.doc.element(self.cursor?)
    }

    fn mode(&self) -> Mode {
        if self.manual.is_some() {
            Mode::Manual
        } else if self.insert.is_some() {
            Mode::Insert
        } else if self.sheet.as_ref().is_some_and(|s| s.focused) {
            Mode::Sheet
        } else if self.present {
            Mode::Present
        } else if self.placing {
            Mode::Text
        } else if self.viewing {
            Mode::View
        } else if self.bend_in_hand().is_some() {
            Mode::Bend
        } else if self.reshape.is_some() {
            Mode::Reshape
        } else if self.visual {
            Mode::Visual
        } else {
            Mode::Normal
        }
    }

    /// Where we are, as the command table sees it. A plain snapshot on purpose.
    fn whereami(&self) -> Where {
        let on = self.cursor_element().map(|e| {
            let rels = self.doc.incident(e.id).len();
            let (focus, refused) = match self.focused_relation() {
                Some(r) => (Focus::Relation, self.doc.relation(r).is_some_and(|r| self.doc.check(r).is_err())),
                None => (Focus::Body, false),
            };
            Spot { focus, composite: e.kind.is_composite(), relations: rels, refused }
        });
        Where {
            mode: self.mode(),
            on,
            holding: self.holding.is_some(),
            carrying: self.clip.is_some(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            can_back: !self.back.is_empty(),
            can_fwd: !self.forward.is_empty(),
            picked: self.selection.len(),
            searched: self.search.is_some(),
            elements: self.doc.elements.len(),
            dirty: self.dirty(),
            tabs: self.tabs.len(),
            layers: self.tabs[self.tab].layers.len(),
            frame: self.tabs[self.tab].frame,
            refs: self.cursor_element().map_or(0, |e| e.refs.len()),
            trail: !self.trail.is_empty(),
            problems: self.problems(),
            rerouted: self.focused_relation().and_then(|id| self.doc.relation(id)).is_some_and(|r| !r.bends.is_empty() || r.from_port.is_some() || r.to_port.is_some() || r.elbow.is_some()),
            plain_keys: !self.enhanced_keys,
            in_group: self.cursor.is_some_and(|id| self.parent_group(id).is_some()),
            can_expand: self.cursor.is_some_and(|id| !self.expand_rows(id).is_empty()),
            held: self.reshape.is_some_and(|r| r.held),
            patched: self.reshape.zip(self.cursor).is_some_and(|(r, id)| !self.doc.at_port(id, r.handle).is_empty()),
            moving_end: self.reshape.is_some_and(|r| r.moving.is_some()),
        }
    }

    /// Where the cursor is, in words, for the menu's title.
    fn here_label(&self) -> String {
        if let Some(r) = self.reshape {
            const NAMES: [&str; 8] = ["top-left", "top", "top-right", "right", "bottom-right", "bottom", "bottom-left", "left"];
            let name = self.cursor_element().map(|e| e.display()).unwrap_or_default();
            return format!("reshaping {name} · {} handle{}", NAMES[r.handle.min(7)], if r.held { " in hand" } else { "" });
        }
        if self.visual {
            return format!("picking · {} picked", self.selection.len());
        }
        let Some(e) = self.cursor_element() else { return "empty diagram".into() };
        match self.focused_relation().and_then(|r| self.doc.relation(r)) {
            Some(r) => {
                let other = self.doc.other_end(r.id, e.id).and_then(|o| self.doc.element(o)).map(|o| o.display()).unwrap_or_default();
                let line = if r.from == e.id {
                    format!("{} {} {}", e.display(), r.kind.verb(), other)
                } else {
                    format!("{} {} {}", other, r.kind.verb(), e.display())
                };
                format!("{line} · {}", self.node.name())
            }
            None if self.holding.is_some() => format!("{} · relation in hand", e.display()),
            None => format!("{} · {}", e.display(), e.kind.name().to_ascii_lowercase()),
        }
    }

    // ─── moving ─────────────────────────────────────────────────────────────

    /// The point hjkl measures from. A composite's is its label, up on the top edge: its
    /// centre would coincide with whatever is drawn inside it, and the box would then be
    /// impossible to hop to — or away from.
    fn nav_point(e: &Element) -> (f64, f64) {
        if e.kind.is_composite() { (e.x + 3.0, e.y) } else { e.center() }
    }

    /// Where a relation is, for the walk: the middle of its drawn line.
    fn rel_point(&self, r: &Relation) -> Option<(f64, f64)> {
        let (p1, p2) = self.doc.end_points(r)?;
        Some(((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0))
    }

    /// Where the cursor is, for the walk: on a relation, its middle; else the element.
    fn here_point(&self) -> Option<(f64, f64)> {
        match self.focused_relation().and_then(|r| self.doc.relation(r)) {
            Some(r) => self.rel_point(r),
            None => self.cursor_element().map(Self::nav_point),
        }
    }

    /// Among every shape and relation other than the one the cursor is on, the one most
    /// directly in the (dx, dy) direction: strictly on that side, minimizing distance along
    /// the axis plus a penalty off it. A relation is a stop on the walk like any shape — the
    /// two are one concept, and the walk treats them as one.
    fn nearest(&self, dx: f64, dy: f64) -> Option<Stop> {
        let origin = self.here_point()?;
        let on_rel = self.focused_relation();
        let on_el = if on_rel.is_none() { self.cursor } else { None };
        let score = |p: (f64, f64)| -> Option<f64> {
            let (ddx, ddy) = (p.0 - origin.0, (p.1 - origin.1) * 2.0);
            let primary = ddx * dx + ddy * dy;
            if primary <= 0.0 {
                return None;
            }
            Some(primary + (ddx * dy - ddy * dx).abs() * 2.0)
        };
        let shapes = self
            .doc
            .elements
            .iter()
            .filter(|e| Some(e.id) != on_el && self.doc.element_visible(e.id))
            .filter_map(|e| score(Self::nav_point(e)).map(|s| (Stop::Shape(e.id), s)));
        let rels = self
            .doc
            .relations
            .iter()
            .filter(|r| Some(r.id) != on_rel && self.doc.relation_visible(r.id))
            .filter_map(|r| self.rel_point(r).and_then(&score).map(|s| (Stop::Relation(r.id), s)));
        shapes.chain(rels).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|(stop, _)| stop)
    }

    /// Put the cursor on a stop. A relation is stood on from the element it starts at, so
    /// everything that reads "the cursor's element and its focused relation" keeps working.
    fn go_to(&mut self, stop: Stop) {
        match stop {
            Stop::Shape(id) => self.set_cursor(id),
            Stop::Relation(rid) => {
                let Some(r) = self.doc.relation(rid) else { return };
                let from = r.from;
                self.cursor = Some(from);
                self.focus = self.doc.incident(from).iter().position(|&x| x == rid).map_or(0, |i| i + 1);
                self.node = Node::Centre;
            }
        }
    }

    fn navigate(&mut self, dx: f64, dy: f64, count: usize) {
        for _ in 0..count.max(1) {
            match self.nearest(dx, dy) {
                Some(next) => self.go_to(next),
                None => break,
            }
        }
    }

    /// How many places `^o` remembers: more than anyone retraces, and an end to a list
    /// that a day of clicking would otherwise grow without one. Vim keeps a hundred.
    const JUMPS: usize = 100;

    /// Where the cursor is now, as somewhere to come back to.
    fn here(&self) -> Place {
        Place { tab: self.tab, layer: self.tabs.get(self.tab).map_or(0, |t| t.layer), cursor: self.cursor }
    }

    /// Remember where the cursor is, before it goes somewhere else: the place `^o` comes
    /// back to. Going somewhere new forgets the way forward, as in vim; standing still —
    /// the same place twice — is not a step.
    fn remember_here(&mut self) {
        let here = self.here();
        if self.back.last() != Some(&here) {
            self.back.push(here);
            if self.back.len() > Self::JUMPS {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }

    /// The cursor is about to jump to another shape on this diagram — a search, a letter,
    /// a click, the far end of a line.
    fn push_jump(&mut self) {
        if self.cursor.is_some() {
            self.remember_here();
        }
    }

    /// The reader is turning to another layer or another tab, however they asked to: a
    /// key, the legend, a tab's name, a reference followed. Called by the two functions
    /// every one of those goes through, so none can be forgotten — and not while the app
    /// is the one moving.
    fn leave_a_place(&mut self) {
        // No tab on screen: a file is being loaded, and there is nowhere being left.
        if !self.retracing && self.tab < self.tabs.len() {
            self.remember_here();
        }
    }

    /// A tab is about to be taken away: the places on it are nowhere now, and the tabs
    /// after it are each one place along.
    fn forget_tab(&mut self, gone: usize) {
        for list in [&mut self.back, &mut self.forward] {
            list.retain(|p| p.tab != gone);
            for p in list.iter_mut().filter(|p| p.tab > gone) {
                p.tab -= 1;
            }
        }
    }

    /// Whether a place can still be gone to: its tab and layer are there, and so is the
    /// shape the cursor was on — one since deleted is passed over, as it always was.
    fn still_there(&self, p: Place) -> bool {
        let Some(tab) = self.tabs.get(p.tab) else { return false };
        let Some(slot) = tab.layers.get(p.layer) else { return false };
        let doc = if p.tab == self.tab && p.layer == tab.layer { &self.doc } else { &slot.doc };
        p.cursor.is_none_or(|id| doc.element(id).is_some())
    }

    /// Go to a place: its tab, its layer, its shape — without that being a jump itself.
    fn go_to_place(&mut self, p: Place) {
        let was = std::mem::replace(&mut self.retracing, true);
        self.switch_tab(p.tab);
        self.switch_layer(p.layer);
        self.retracing = was;
        if let Some(id) = p.cursor {
            self.set_cursor(id);
        }
        self.follow_camera();
    }

    /// `^o`: back to where the cursor was before the last jump, on whatever layer and tab
    /// that was; where it is now becomes somewhere `^i` can return to.
    fn jump_back(&mut self) {
        while let Some(p) = self.back.pop() {
            if self.still_there(p) && p != self.here() {
                let here = self.here();
                self.forward.push(here);
                return self.go_to_place(p);
            }
        }
    }

    /// `^i`: forward again along what `^o` came back over.
    fn jump_forward(&mut self) {
        while let Some(p) = self.forward.pop() {
            if self.still_there(p) && p != self.here() {
                let here = self.here();
                self.back.push(here);
                return self.go_to_place(p);
            }
        }
    }

    /// The letter every element wears while `f` is pending.
    fn letters(&self) -> Vec<(ElementId, char)> {
        let alphabet: Vec<char> = ('a'..='z').chain('A'..='Z').collect();
        self.ordered().into_iter().zip(alphabet).collect()
    }

    fn search_step(&mut self, forward: bool) {
        let Some(q) = self.search.clone() else { return };
        let q = q.to_ascii_lowercase();
        let order = self.ordered();
        if order.is_empty() {
            return;
        }
        let n = order.len();
        let start = self.cursor.and_then(|c| order.iter().position(|&i| i == c)).unwrap_or(0);
        for step in 1..=n {
            let i = if forward { (start + step) % n } else { (start + n - step % n) % n };
            let id = order[i];
            if self.doc.element(id).is_some_and(|e| e.label.to_ascii_lowercase().contains(&q)) {
                self.push_jump();
                self.set_cursor(id);
                return;
            }
        }
        self.say(format!("no label matches {q:?}"), Tone::Bad);
    }

    // ─── the camera ─────────────────────────────────────────────────────────

    fn follow_camera(&mut self) {
        if self.present || self.panned {
            return;
        }
        let Some(e) = self.cursor_element() else { return };
        let (w, h) = (self.view_size.0 as f64 * self.z(), self.view_size.1 as f64 * self.z());
        let margin = 2.0;
        let (ex, ey, er, eb) = (e.x - margin, e.y - margin, e.right() + margin, e.bottom() + margin);
        let (mut cx, mut cy) = self.camera;
        if er > cx + w {
            cx = er - w;
        }
        if ex < cx {
            cx = ex;
        }
        if eb > cy + h {
            cy = eb - h;
        }
        if ey < cy {
            cy = ey;
        }
        self.camera = (cx.round(), cy.round());
    }

    fn center_camera(&mut self) {
        self.panned = false;
        let Some(e) = self.cursor_element() else { return };
        let (cx, cy) = e.center();
        let (w, h) = (self.view_size.0 as f64 * self.z(), self.view_size.1 as f64 * self.z());
        self.camera = ((cx - w / 2.0).round(), (cy - h / 2.0).round());
    }

    /// The zoom, as a number to multiply by.
    fn z(&self) -> f64 {
        self.zoom as f64
    }

    /// `zo` / `zi`, and ctrl+scroll: a step out or in through 100%, 50% and 25%. About a
    /// screen cell — the pointer's, which stays over the same place of the diagram — or
    /// about the middle of the view.
    ///
    /// Zoomed out, the diagram is looked at and walked: every key does what it does, a
    /// click stands on a shape or a line, a drag moves the view. What the mouse does to a
    /// shape — moving it, resizing it, pulling a line from its outline — it does at 100%,
    /// where a cell of the screen is a cell of the diagram and a place can be pointed at.
    fn zoom_by(&mut self, out: bool, about: Option<(u16, u16)>) {
        let to = match (self.zoom, out) {
            (1, true) => 2,
            (2, true) => 4,
            (4, false) => 2,
            (2, false) => 1,
            (_, true) => return self.say("25% — zoomed out all the way; zi, or ctrl+scroll up, zooms in", Tone::Note),
            (_, false) => return self.say("100% — zoomed in all the way; zo, or ctrl+scroll down, zooms out", Tone::Note),
        };
        self.zoom_to(to, about);
    }

    fn zoom_to(&mut self, to: u8, about: Option<(u16, u16)>) {
        let (ox, oy) = self.view_origin;
        let (col, row) = about.map_or((self.view_size.0 as f64 / 2.0, self.view_size.1 as f64 / 2.0), |(c, r)| (c.saturating_sub(ox) as f64, r.saturating_sub(oy) as f64));
        // The place of the diagram under that cell is under it afterwards.
        let at = (self.camera.0 + col * self.z(), self.camera.1 + row * self.z());
        self.zoom = to;
        self.camera = ((at.0 - col * self.z()).round(), (at.1 - row * self.z()).round());
        self.hover = None;
        self.say(
            match to {
                1 => "100%",
                2 => "50% — click stands on a shape, drag moves the view, double click is 100% there; shapes are edited at 100%",
                _ => "25% — click stands on a shape, drag moves the view, double click is 100% there; shapes are edited at 100%",
            },
            Tone::Note,
        );
    }

    /// Back to 100% when something has begun that is drawn and done a cell at a time —
    /// a label typed, a shape stepped into, a bend in hand — with the cursor's shape kept
    /// in view. Asked after every key and every press.
    fn settle_zoom(&mut self) {
        if self.zoom > 1 && !matches!(self.mode(), Mode::Normal | Mode::Visual | Mode::View | Mode::Sheet | Mode::Manual) {
            self.zoom = 1;
            self.center_camera();
        }
    }

    /// The left button and the pointer on the diagram while it is zoomed out: a press
    /// stands on the shape or the line under it and takes hold of the view, to be dragged;
    /// the second press of a double is 100%, there. Whether the event was the diagram's
    /// to take — the wheel and the right button are left to do what they do at any size.
    fn zoomed_mouse(&mut self, m: &MouseEvent, double: bool) -> bool {
        match m.kind {
            MouseEventKind::Moved => self.hover = None,
            MouseEventKind::Down(MouseButton::Left) => {
                self.drag = None;
                let Some(at) = self.world_at(m.column, m.row) else { return true };
                if double {
                    self.zoom_to(1, Some((m.column, m.row)));
                    return true;
                }
                let on = match (self.shape_at(at), self.relation_at(at)) {
                    (Some(id), _) => {
                        if self.cursor != Some(id) || self.focus != 0 {
                            self.push_jump();
                            self.set_cursor(id);
                        }
                        true
                    }
                    (None, Some((rel, leg))) => {
                        self.grab_line(rel, leg, at);
                        true
                    }
                    (None, None) => false,
                };
                self.drag = Some(Drag::Canvas { last: (m.column, m.row), moved: false, over: on });
            }
            _ => return false,
        }
        true
    }

    // ─── editing ────────────────────────────────────────────────────────────

    fn overlaps_any(&self, x: f64, y: f64, w: f64, h: f64, ignore: &[ElementId]) -> bool {
        self.doc.elements.iter().filter(|e| !e.kind.is_composite() && !ignore.contains(&e.id)).any(|e| {
            !(x + w + 1.0 <= e.x || e.right() + 1.0 <= x || y + h + 1.0 <= e.y || e.bottom() + 1.0 <= y)
        })
    }

    /// Somewhere a `w × h` box fits: beside the cursor, then below it, then further along.
    fn free_spot(&self, w: f64, h: f64) -> (f64, f64) {
        let (sx, sy) = match self.cursor_element() {
            Some(e) if e.kind.is_composite() => (e.x + 2.0, e.y + 2.0),
            Some(e) => (e.right() + layout::GUT_X, e.y),
            None => match self.doc.bounds() {
                Some((bx, _, _, bb)) => (bx, bb + layout::GUT_Y),
                None => (self.camera.0 + 2.0, self.camera.1 + 2.0),
            },
        };
        for col in 0..8 {
            for row in 0..12 {
                let (x, y) = (sx + col as f64 * (w + layout::GUT_X), sy + row as f64 * (h + layout::GUT_Y));
                if !self.overlaps_any(x, y, w, h, &[]) {
                    return (x, y);
                }
            }
        }
        (sx, sy)
    }

    /// Add a shape of `kind` — `at` a place on the diagram, if a right-click chose one, and
    /// otherwise wherever there is room by the cursor.
    fn add_kind(&mut self, kind: ShapeKind, at: Option<(f64, f64)>) {
        let (w, h) = kind.default_size();
        // Centred on the place clicked: the pointer is where the shape's middle goes.
        let (x, y) = match at {
            Some((px, py)) => ((px - w / 2.0).round(), (py - h / 2.0).round()),
            None => self.free_spot(w, h),
        };
        self.checkpoint();
        let id = self.doc.add(kind, "", x, y);
        self.set_cursor(id);
        self.follow_camera();
        let outside = !self.doc.metadata.view.shows(kind);
        self.start_insert(Target::Element(id));
        if outside {
            self.say(
                format!("added {} — outside a {} view; type its label, esc when done", kind.name(), self.doc.metadata.view.name()),
                Tone::Note,
            );
        } else {
            self.say(format!("added {} — type its label, esc when done", kind.name()), Tone::Note);
        }
    }

    fn start_insert(&mut self, target: Target) {
        let buf = match target {
            Target::Element(id) => self.doc.element(id).map(|e| e.label.clone()).unwrap_or_default(),
            Target::Relation(id, node) => self.doc.relation(id).and_then(|r| r.label_at(node)).unwrap_or_default().to_string(),
            // The diagram's text is its title, and the sheet's text tab has it.
            Target::Diagram => self.doc.metadata.title.clone().unwrap_or_default(),
            Target::Picked => String::new(),
        };
        self.insert = Some(Insert { target, buf });
    }

    fn commit_insert(&mut self) {
        let Some(ins) = self.insert.take() else { return };
        let text = ins.buf.trim().to_string();
        let unchanged = match ins.target {
            Target::Element(id) => self.doc.element(id).is_some_and(|e| e.label == text),
            Target::Relation(id, node) => self.doc.relation(id).is_some_and(|r| r.label_at(node).unwrap_or("") == text),
            Target::Diagram => self.doc.metadata.title.clone().unwrap_or_default() == text,
            Target::Picked => true,
        };
        if unchanged {
            return;
        }
        self.checkpoint();
        match ins.target {
            Target::Element(id) => {
                if let Some(e) = self.doc.element_mut(id) {
                    e.label = text;
                }
            }
            Target::Relation(id, node) => {
                if let Some(r) = self.doc.relation_mut(id) {
                    r.set_label_at(node, &text);
                }
            }
            Target::Diagram => self.doc.metadata.title = if text.is_empty() { None } else { Some(text) },
            Target::Picked => {}
        }
    }

    /// `o`: a new shape off the cursor's, related to it. The palette asks the kind of shape;
    /// what happens after is `open_off_finish`. From inside a shape, `port` is the handle the
    /// new shape opens out of, and decides where it lands and where the relation attaches.
    fn open_off(&mut self, port: Option<usize>) {
        let Some(kind) = self.cursor_element().map(|e| e.kind) else { return };
        self.pending_port = port;
        self.palette = Some(palette::State::relating(self.doc.metadata.view, kind, port));
    }

    /// Where a shape of `w × h` opened out of handle `port` of `e` lands: beside that side,
    /// or off that corner, and further along the same way if something is already there.
    fn spot_from_port(&self, e: &Element, port: usize, w: f64, h: f64) -> (f64, f64) {
        let (dx, dy) = HANDLE_DIR[port.min(7)];
        let place = |k: f64| {
            let x = match dx {
                d if d > 0.0 => e.right() + layout::GUT_X + (k - 1.0) * (w + layout::GUT_X),
                d if d < 0.0 => e.x - layout::GUT_X - w - (k - 1.0) * (w + layout::GUT_X),
                _ => e.x + (e.w - w) / 2.0,
            };
            let y = match dy {
                d if d > 0.0 => e.bottom() + layout::GUT_Y + (k - 1.0) * (h + layout::GUT_Y),
                d if d < 0.0 => e.y - layout::GUT_Y - h - (k - 1.0) * (h + layout::GUT_Y),
                _ => e.y + (e.h - h) / 2.0,
            };
            (x, y)
        };
        (1..=10)
            .map(|k| place(k as f64))
            .find(|&(x, y)| !self.overlaps_any(x, y, w, h, &[e.id]))
            .unwrap_or_else(|| place(1.0))
    }

    /// The palette has picked a kind: place it, relate it, and go on to its label. On a
    /// freeform tab the relation is a plain link and needs no picking; on an architecture
    /// tab the picker asks which kind, and the label waits for its answer — unless the row
    /// picked was a suggested line, `via`, which has answered already.
    fn open_off_finish(&mut self, from: ElementId, kind: ShapeKind, via: Option<RelationKind>) {
        let (w, h) = kind.default_size();
        let port = self.pending_port.take();
        let (x, y) = match (port, self.doc.element(from)) {
            (Some(p), Some(e)) => self.spot_from_port(e, p, w, h),
            _ => self.free_spot(w, h),
        };
        self.checkpoint();
        let id = self.doc.add(kind, "", x, y);
        // Opened out of a handle, the relation is anchored there — and at the facing handle
        // of the new shape — so it stays put whichever way the shapes are later moved.
        let anchor = |doc: &mut Document, rid: RelationId| {
            if let (Some(p), Some(r)) = (port, doc.relation_mut(rid)) {
                r.from_port = Some(Port::Handle(p as u8));
                r.to_port = Some(Port::Handle(((p + 4) % 8) as u8));
            }
        };
        self.reshape = None;
        if self.doc.metadata.view == View::Freeform || (kind.is_sketch() && self.doc.element(from).is_some_and(|e| e.kind.is_sketch())) {
            if let Ok(rid) = self.doc.connect(RelationKind::Link, from, id) {
                anchor(&mut self.doc, rid);
            }
            self.set_cursor(id);
            self.follow_camera();
            self.start_insert(Target::Element(id));
            self.say(format!("added {} linked from here — type its label, esc when done", kind.name()), Tone::Note);
        } else {
            self.set_cursor(id);
            self.follow_camera();
            self.pending_label = Some(id);
            self.pending_port = port;
            self.relpick = Some(relpick::State::new(&self.doc, from, id, None));
            // A suggested line is the picker answered in advance: the same path, so the
            // anchoring, the landing and the label all happen the one way they always do.
            if let Some(r) = via {
                let verdict = crate::ontology::allowed(r, self.doc.element(from).map_or(kind, |e| e.kind), kind);
                self.apply_relpick(r, verdict);
            }
        }
    }

    fn drop_relation(&mut self) {
        let (Some(from), Some(to)) = (self.holding, self.cursor) else { return };
        if from == to {
            self.say("carry it to another element first — hjkl", Tone::Bad);
            return;
        }
        self.relpick = Some(relpick::State::new(&self.doc, from, to, None));
    }

    fn apply_relpick(&mut self, kind: RelationKind, verdict: Result<(), &'static str>) {
        let Some(pick) = self.relpick.take() else { return };
        self.checkpoint();
        match pick.existing {
            Some(id) => {
                if let Some(r) = self.doc.relation_mut(id) {
                    r.kind = kind;
                }
            }
            None => match self.doc.connect(kind, pick.from, pick.to) {
                Ok(id) => {
                    // Where the mouse said, for a line it pulled from one outline to another;
                    // else out of the handle a shape was opened from, to the one facing it.
                    let facing = self.pending_port.take().map(|p| (Port::Handle(p as u8), Port::Handle(((p + 4) % 8) as u8)));
                    // A line the mouse pulled from one outline to another is made at right
                    // angles: held at two places that need not face each other, a straight
                    // line would cut across a corner of one of the shapes, and squared it
                    // leaves and arrives out of the sides it was put on. The route is the
                    // line's own, on the sheet, to set back.
                    let pulled = self.pending_ends.take();
                    if let (Some((tail, head)), Some(r)) = (pulled.or(facing), self.doc.relation_mut(id)) {
                        r.from_port = Some(tail);
                        r.to_port = Some(head);
                        if pulled.is_some() {
                            r.style = Some(crate::ontology::Notation { route: crate::ontology::Route::Orthogonal, ..r.notation() });
                        }
                    }
                    self.holding = None;
                    // Land on the new relation, from the element it was drawn to.
                    self.set_cursor(pick.to);
                    let rels = self.doc.incident(pick.to);
                    self.focus = rels.iter().position(|&r| r == id).map_or(0, |i| i + 1);
                }
                Err(why) => {
                    self.say(why, Tone::Bad);
                    return;
                }
            },
        }
        match verdict {
            Ok(()) => self.say(format!("{} — drawn", kind.name()), Tone::Good),
            Err(why) => self.say(format!("{} — drawn, but the rules refuse it: {why}", kind.name()), Tone::Bad),
        }
        if let Some(id) = self.pending_label.take() {
            self.set_cursor(id);
            self.start_insert(Target::Element(id));
            self.say("related — now type the new shape's label, esc when done", Tone::Note);
        }
    }

    fn delete_element(&mut self, id: ElementId) {
        self.checkpoint();
        self.doc.remove_element(id);
        self.after_document_change();
        self.say("deleted", Tone::Note);
    }

    fn delete_picked(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.checkpoint();
        for id in std::mem::take(&mut self.selection) {
            self.doc.remove_element(id);
        }
        self.visual = false;
        self.after_document_change();
        self.say("deleted", Tone::Note);
    }

    /// The elements a move applies to: the picked set, or the cursor's element and — for a
    /// composite — everything drawn inside it.
    /// The grouping the cursor's element sits inside — the smallest, when they nest.
    fn parent_group(&self, id: ElementId) -> Option<ElementId> {
        let e = self.doc.element(id)?;
        self.doc
            .elements
            .iter()
            .filter(|g| g.id != id && g.kind.is_composite() && g.contains(e.center()))
            .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
            .map(|g| g.id)
    }

    /// `g` in visual mode: a box around what is picked, named. Membership is where things
    /// sit, so the box is all there is to make — and the name is what it is for.
    fn group_picked(&mut self) {
        if self.selection.is_empty() {
            self.say("nothing picked yet — space", Tone::Bad);
            return;
        }
        let es: Vec<&Element> = self.selection.iter().filter_map(|&id| self.doc.element(id)).collect();
        if es.is_empty() {
            return;
        }
        let x = es.iter().map(|e| e.x).fold(f64::INFINITY, f64::min) - 2.0;
        let y = es.iter().map(|e| e.y).fold(f64::INFINITY, f64::min) - 2.0;
        let r = es.iter().map(|e| e.right()).fold(f64::NEG_INFINITY, f64::max) + 2.0;
        let b = es.iter().map(|e| e.bottom()).fold(f64::NEG_INFINITY, f64::max) + 1.0;
        // Every layer's box has a name of its own — a schema, a network, a system, a lane —
        // and the view says which; on a freeform diagram it is a plain grouping. On a frame
        // it is the box of the layer everything in it is of, and a plain grouping around
        // things of more than one: no layer's boundary is the name for that.
        let kind = match (self.doc.metadata.view.is_frame(), es.first().map(|e| e.kind.layer())) {
            (true, Some(l)) if crate::ontology::Layer::FIVE.contains(&l) && es.iter().all(|e| e.kind.layer() == l) => View::of(l).grouping(),
            _ => self.doc.metadata.view.grouping(),
        };
        self.checkpoint();
        let id = self.doc.add(kind, "", x, y);
        if let Some(g) = self.doc.element_mut(id) {
            g.w = r - x;
            g.h = b - y;
        }
        // The box goes behind what it holds, or it would cover them.
        self.doc.raise_element(id, crate::model::Raise::Back);
        let n = self.selection.len();
        self.visual = false;
        self.selection.clear();
        self.set_cursor(id);
        self.say(format!("a grouping round {n} shape{} — type its name, esc when done", if n == 1 { "" } else { "s" }), Tone::Good);
        self.start_insert(Target::Element(id));
    }

    /// `gu`: the box goes; what was inside stays where it is, since membership is position.
    fn dissolve_group(&mut self) {
        let Some(id) = self.cursor else { return };
        let Some(e) = self.doc.element(id) else { return };
        if !e.kind.is_composite() {
            self.say("put the cursor on a grouping to dissolve it", Tone::Bad);
            return;
        }
        if self.doc.element_locked(id) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        let n = self.doc.members(id).len();
        let name = e.display();
        self.checkpoint();
        self.doc.remove_element(id);
        self.after_document_change();
        self.say(format!("{name} dissolved — {n} shape{} stay where they are", if n == 1 { "" } else { "s" }), Tone::Note);
    }

    fn movable(&self) -> Vec<ElementId> {
        if self.visual {
            return self.selection.clone();
        }
        let Some(e) = self.cursor_element() else { return Vec::new() };
        let mut v = vec![e.id];
        v.extend(self.doc.members(e.id));
        v
    }

    fn nudge(&mut self, dx: f64, dy: f64) {
        let ids: Vec<ElementId> = self.movable().into_iter().filter(|id| !self.doc.element_locked(*id)).collect();
        if ids.is_empty() {
            if self.cursor.is_some_and(|id| self.doc.element_locked(id)) {
                self.say(form::LOCKED, Tone::Bad);
            }
            return;
        }
        self.checkpoint();
        self.shift(&ids, dx, dy);
    }

    /// Move these shapes, and the bends that go with them ([`Document::shift_bends`]). No
    /// checkpoint: the caller decides what one undo step is — a keypress, or a whole drag.
    fn shift(&mut self, ids: &[ElementId], dx: f64, dy: f64) {
        for id in ids {
            if let Some(e) = self.doc.element_mut(*id) {
                e.x += dx;
                e.y += dy;
            }
        }
        // A line whose two ends both moved takes its bends with it; a picked set takes the
        // near bends of the lines that leave it, too.
        self.doc.shift_bends(ids, dx, dy, self.visual);
    }

    fn resize(&mut self, dw: f64, dh: f64) {
        let Some(id) = self.cursor else { return };
        if self.doc.element_locked(id) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        self.checkpoint();
        if let Some(e) = self.doc.element_mut(id) {
            e.w = (e.w + dw).max(4.0);
            e.h = (e.h + dh).max(2.0);
        }
    }

    /// In visual mode `- = _ +` stretch the picked set: its bounding box grows or shrinks by
    /// `(dw, dh)` cells (a count: that many), and every picked shape's place and size scale
    /// with it from the box's top-left, so the set keeps its layout at the new size. What
    /// dragging a corner of a desktop tool's group selection does.
    fn stretch(&mut self, dw: f64, dh: f64) {
        let ids: Vec<ElementId> = self.selection.iter().copied().filter(|&id| !self.doc.element_locked(id)).collect();
        if ids.is_empty() {
            if !self.selection.is_empty() {
                self.say(form::LOCKED, Tone::Bad);
            }
            return;
        }
        let es: Vec<&Element> = ids.iter().filter_map(|&id| self.doc.element(id)).collect();
        let gx = es.iter().map(|e| e.x).fold(f64::INFINITY, f64::min);
        let gy = es.iter().map(|e| e.y).fold(f64::INFINITY, f64::min);
        let gw = es.iter().map(|e| e.right()).fold(f64::NEG_INFINITY, f64::max) - gx;
        let gh = es.iter().map(|e| e.bottom()).fold(f64::NEG_INFINITY, f64::max) - gy;
        // Never below the smallest shape's own minimum, or the set folds onto itself.
        if gw + dw < 4.0 || gh + dh < 2.0 {
            self.say("as small as it goes", Tone::Note);
            return;
        }
        let (fx, fy) = ((gw + dw) / gw, (gh + dh) / gh);
        self.checkpoint();
        for id in ids {
            if let Some(e) = self.doc.element_mut(id) {
                e.x = (gx + (e.x - gx) * fx).round();
                e.y = (gy + (e.y - gy) * fy).round();
                e.w = (e.w * fx).round().max(4.0);
                e.h = (e.h * fy).round().max(2.0);
            }
        }
    }

    /// `]` `[` `g]` `g[`: the cursor's shape, or the picked set, forward or backward in the
    /// drawing order. One undo step, and none when it was there already.
    fn order(&mut self, to: Order) {
        let ids: Vec<ElementId> = if self.visual { self.selection.clone() } else { self.cursor.into_iter().collect() };
        let ids: Vec<ElementId> = ids.into_iter().filter(|id| !self.doc.element_locked(*id)).collect();
        if ids.is_empty() {
            if self.cursor.is_some_and(|id| self.doc.element_locked(id)) {
                self.say(form::LOCKED, Tone::Bad);
            }
            return;
        }
        let mut after = self.doc.clone();
        if !after.reorder(&ids, to) {
            return self.say(
                match to {
                    Order::Front | Order::Forward => "at the front of its drawing layer already",
                    Order::Back | Order::Backward => "at the back of its drawing layer already",
                },
                Tone::Note,
            );
        }
        self.checkpoint();
        self.doc = after;
        self.say(
            match to {
                Order::Front => "brought to the front",
                Order::Back => "sent to the back",
                Order::Forward => "brought forward one",
                Order::Backward => "sent backward one",
            },
            Tone::Note,
        );
    }

    /// `<` / `>` lean the cursor's shape a cell to the left or the right; `{` / `}` a cell
    /// up or down.
    fn skew(&mut self, dx: f64, dy: f64) {
        let Some(id) = self.cursor else { return };
        if self.doc.element_locked(id) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        self.checkpoint();
        if let Some(e) = self.doc.element_mut(id) {
            e.skew = (e.skew + dx).clamp(-e.w, e.w);
            e.skew_y = (e.skew_y + dy).clamp(-e.h, e.h);
        }
    }

    fn yank(&mut self) {
        let ids: Vec<ElementId> = if self.visual { self.selection.clone() } else { self.cursor.into_iter().collect() };
        if ids.is_empty() {
            return;
        }
        let elements: Vec<Element> = self.doc.elements.iter().filter(|e| ids.contains(&e.id)).cloned().collect();
        let relations: Vec<Relation> =
            self.doc.relations.iter().filter(|r| ids.contains(&r.from) && ids.contains(&r.to)).cloned().collect();
        let n = elements.len();
        self.clip = Some((elements, relations));
        if self.visual {
            self.visual = false;
            self.selection.clear();
        }
        self.say(format!("copied {n} element{}", if n == 1 { "" } else { "s" }), Tone::Note);
    }

    fn paste(&mut self) {
        let Some((elements, relations)) = self.clip.clone() else { return };
        let Some(first) = elements.first() else { return };
        let (bx, by) = elements.iter().fold((first.x, first.y), |(x, y), e| (x.min(e.x), y.min(e.y)));
        let (br, bb) = elements.iter().fold((first.right(), first.bottom()), |(r, b), e| (r.max(e.right()), b.max(e.bottom())));
        let (x, y) = self.free_spot(br - bx, bb - by);
        self.checkpoint();
        let mut map: Vec<(ElementId, ElementId)> = Vec::new();
        for e in &elements {
            let id = self.doc.alloc_element_id();
            // A reference names a thing on another layer of the tab it was made in. A frame
            // has no other layers, and says the same with a line: it is not carried there.
            let refs = if self.doc.metadata.view.is_frame() { Vec::new() } else { e.refs.clone() };
            self.doc.elements.push(Element { id, x: e.x - bx + x, y: e.y - by + y, refs, ..e.clone() });
            map.push((e.id, id));
        }
        let new = |old| map.iter().find(|(o, _)| *o == old).map(|(_, n)| *n);
        for r in &relations {
            if let (Some(f), Some(t)) = (new(r.from), new(r.to)) {
                let id = self.doc.alloc_relation_id();
                // Its bends are places on the page, so they come along by as much as the
                // shapes did.
                let bends = r.bends.iter().map(|b| (b.0 - bx + x, b.1 - by + y)).collect();
                self.doc.relations.push(Relation { id, from: f, to: t, bends, ..r.clone() });
            }
        }
        if let Some((_, id)) = map.first() {
            self.set_cursor(*id);
        }
        self.follow_camera();
        self.say(format!("pasted {}", elements.len()), Tone::Note);
    }

    fn apply_layout(&mut self, positions: Vec<(ElementId, f64, f64)>) {
        self.checkpoint();
        for (id, x, y) in positions {
            if let Some(e) = self.doc.element_mut(id) {
                e.x = x;
                e.y = y;
            }
        }
        // A bend was a way round where things used to be. Everything has just been put
        // somewhere else, so every line starts again from its own route.
        for r in &mut self.doc.relations {
            r.bends.clear();
        }
        self.camera = (0.0, 0.0);
        self.follow_camera();
    }

    fn lint(&mut self) {
        let problems = self.doc.lint();
        let outside = self.doc.out_of_view().len();
        if problems.is_empty() {
            // Then what this layer refers to on the others: a reference the rules refuse,
            // or one whose target has been deleted.
            if let Some(bad) = self.referred().into_iter().find(|r| r.says.is_err()) {
                self.push_jump();
                self.set_cursor(bad.from);
                self.follow_camera();
                let who = self.doc.element(bad.from).map(|e| e.display()).unwrap_or_default();
                let why = bad.says.err().unwrap_or_default();
                self.say(format!("{who} → {} ({}): {why}", bad.name.as_deref().unwrap_or("?"), bad.to.layer.name()), Tone::Bad);
                return;
            }
            // Then where things are drawn: a shape inside a box that cannot hold its kind.
            if let Some(bad) = self.doc.held().into_iter().find(|h| h.says.is_err()) {
                self.push_jump();
                self.set_cursor(bad.thing);
                self.follow_camera();
                let called = |id| self.doc.element(id).map(|e| e.display()).unwrap_or_default();
                let why = bad.says.err().unwrap_or_default();
                self.say(format!("{} in {}: {why}", called(bad.thing), called(bad.boundary)), Tone::Bad);
                return;
            }
            // Then what is drawn here that the workbench's ontology export no longer has.
            if let Some((id, why)) = self.gone(&self.doc).into_iter().next() {
                self.push_jump();
                self.set_cursor(id);
                self.follow_camera();
                let who = self.doc.element(id).map(|e| e.display()).unwrap_or_default();
                self.say(format!("{who}: {why}"), Tone::Bad);
                return;
            }
            // Then the other layers. A model is five diagrams, and the one on screen being
            // clean says nothing of the rest: turn to the first that is not, and say what
            // is wrong there. That layer now has something refused, so this ends.
            let elsewhere = {
                let docs = self.layer_docs();
                let showing = self.tabs[self.tab].layer;
                docs.iter().enumerate().position(|(i, d)| i != showing && (!d.lint().is_empty() || d.referred(&docs).iter().any(|r| r.says.is_err()) || d.held().iter().any(|h| h.says.is_err()) || !self.gone(d).is_empty()))
            };
            if let Some(at) = elsewhere {
                self.switch_layer(at);
                self.lint();
                return;
            }
            // An ontology has more to get right than its lines: the schema's own checks.
            // They are a layer's: a frame is some of a model, drawn to be read, and an
            // object type on it with its properties left off is not an unfinished schema.
            let schema = if self.doc.metadata.view.is_frame() { Vec::new() } else { crate::ontology::doc::check(&self.doc) };
            if let Some(first) = schema.first() {
                self.say(format!("{first}{}", if schema.len() > 1 { format!(" — and {} more (--check lists them)", schema.len() - 1) } else { String::new() }), Tone::Bad);
                return;
            }
            // A frame is judged by the rules like any diagram, and that is done. What is
            // left is whether the workbench's layers say what it draws: not a refusal — a
            // frame may be drawn ahead of the model — so it is said here and counted nowhere.
            let (unsaid, strangers) = self.not_borne_out();
            if let Some(r) = unsaid.first().and_then(|id| self.doc.relation(*id)).cloned() {
                self.push_jump();
                self.set_cursor(r.from);
                self.focus = self.doc.incident(r.from).iter().position(|&x| x == r.id).map_or(0, |i| i + 1);
                self.follow_camera();
                let called = |id| self.doc.element(id).map(|e| e.display()).unwrap_or_default();
                let more = if unsaid.len() > 1 { format!(" — and {} more", unsaid.len() - 1) } else { String::new() };
                self.say(format!("nothing the rules refuse; no layer in the workbench says {} → {}{more} — draw it on the layers, or keep it as a sketch", called(r.from), called(r.to)), Tone::Note);
                return;
            }
            if strangers > 0 {
                self.say(format!("nothing the rules refuse; {strangers} shape{} here {} not in the workbench's layers", if strangers == 1 { "" } else { "s" }, if strangers == 1 { "is" } else { "are" }), Tone::Note);
                return;
            }
            let msg = match outside {
                0 => format!("nothing the rules refuse — {} elements, {} relations", self.doc.elements.len(), self.doc.relations.len()),
                n => format!("nothing the rules refuse; {n} element{} outside a {} view", if n == 1 { "" } else { "s" }, self.doc.metadata.view.name()),
            };
            self.say(msg, Tone::Good);
            return;
        }
        let first = &problems[0];
        if let Some(r) = self.doc.relation(first.relation).cloned() {
            self.push_jump();
            self.set_cursor(r.from);
            let rels = self.doc.incident(r.from);
            self.focus = rels.iter().position(|&x| x == r.id).map_or(0, |i| i + 1);
            self.follow_camera();
        }
        let n = problems.len();
        self.say(format!("{n} refused — {}", first.why), Tone::Bad);
    }

    // ─── bending a line ─────────────────────────────────────────────────────

    /// The relation being bent and which of its bends is in hand — `None` unless the cursor
    /// is on a relation that still has that bend. The mode is read off this, so a bend that
    /// an undo or a delete took away ends the mode by not being there.
    fn bend_in_hand(&self) -> Option<(RelationId, usize)> {
        let at = self.bending?;
        let id = self.focused_relation()?;
        (at < self.doc.relation(id)?.bends.len()).then_some((id, at))
    }

    /// `b` on a relation: take hold of a bend in it. A line with none gets one, where the
    /// cursor is on it — at the node it is on — and that is the break the line now turns at.
    /// A line that already has some gives up the one nearest the cursor; `b` again, with
    /// one in hand, adds the next.
    fn start_bend(&mut self) {
        let Some(id) = self.focused_relation() else { return };
        if self.doc.relation_locked(id) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        let Some(here) = self.doc.relation(id).and_then(|r| self.doc.label_point(r, self.node)) else { return };
        let bends = self.doc.relation(id).map(|r| r.bends.clone()).unwrap_or_default();
        if bends.is_empty() {
            self.checkpoint();
            self.bending = self.doc.add_bend(id, (here.0.round(), here.1.round()));
            self.say("a bend — hjkl drag it, b adds another, tab the next, x takes it out, 0 straightens the line, esc done", Tone::Note);
        } else {
            // Nearest in what the eye sees: a cell is twice as tall as it is wide.
            let far = |b: &(f64, f64)| (b.0 - here.0).powi(2) + ((b.1 - here.1) * 2.0).powi(2);
            self.bending = bends.iter().enumerate().min_by(|a, b| far(a.1).partial_cmp(&far(b.1)).unwrap_or(std::cmp::Ordering::Equal)).map(|(i, _)| i);
            self.say(format!("bend {} of {} — hjkl drag it, b adds another, tab the next, x takes it out, 0 straightens the line, esc done", self.bending.map_or(1, |i| i + 1), bends.len()), Tone::Note);
        }
    }

    /// The keys while a bend is in hand.
    fn bend_key(&mut self, k: KeyEvent, count: usize) {
        let Some((id, at)) = self.bend_in_hand() else { return };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let n = count as f64;
        let drag = |app: &mut App, dx: f64, dy: f64| {
            app.checkpoint();
            if let Some(b) = app.doc.relation_mut(id).and_then(|r| r.bends.get_mut(at)) {
                *b = (b.0 + dx, b.1 + dy);
            }
        };
        match k.code {
            KeyCode::Esc | KeyCode::Enter => self.bending = None,
            KeyCode::Char(':') => {
                self.bending = None;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('?') => self.help = Some(help::State::new()),
            KeyCode::Tab | KeyCode::BackTab => {
                let total = self.doc.relation(id).map_or(1, |r| r.bends.len());
                let step = if k.code == KeyCode::Tab { 1 } else { total - 1 };
                self.bending = Some((at + step) % total);
            }
            // Another bend, half way from this one to the next point of the line.
            KeyCode::Char('b') => {
                let Some(r) = self.doc.relation(id) else { return };
                let Some((_, end)) = self.doc.end_points(r) else { return };
                let (here, next) = (r.bends[at], r.bends.get(at + 1).copied().unwrap_or(end));
                let mid = (((here.0 + next.0) / 2.0).round(), ((here.1 + next.1) / 2.0).round());
                self.checkpoint();
                if let Some(r) = self.doc.relation_mut(id) {
                    r.bends.insert(at + 1, mid);
                }
                self.bending = Some(at + 1);
            }
            KeyCode::Char('x') => {
                self.checkpoint();
                let left = self.doc.relation_mut(id).map_or(0, |r| {
                    r.bends.remove(at);
                    r.bends.len()
                });
                // The one before it is in hand next; with none left the line is its own
                // route again, and the bending is over.
                self.bending = (left > 0).then(|| at.min(left - 1));
            }
            KeyCode::Char('0') => {
                self.checkpoint();
                if let Some(r) = self.doc.relation_mut(id) {
                    r.bends.clear();
                }
                self.bending = None;
                self.say("straightened — the bends are removed", Tone::Note);
            }
            KeyCode::Left => drag(self, -n, 0.0),
            KeyCode::Right => drag(self, n, 0.0),
            KeyCode::Up => drag(self, 0.0, -n),
            KeyCode::Down => drag(self, 0.0, n),
            KeyCode::Backspace => drag(self, -BIG_STEP * n, 0.0),
            KeyCode::Char(c) => {
                let s = if ctrl || c.is_ascii_uppercase() { BIG_STEP } else { 1.0 } * n;
                match c.to_ascii_lowercase() {
                    'h' => drag(self, -s, 0.0),
                    'l' => drag(self, s, 0.0),
                    'k' => drag(self, 0.0, -s),
                    'j' => drag(self, 0.0, s),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// `s` on a relation: the next shape of line — straight, orthogonal, curved. It is the
    /// sheet's `route` field, set the way the sheet sets it.
    fn cycle_route(&mut self) {
        let Some(id) = self.focused_relation() else { return };
        let Some(r) = self.doc.relation(id) else { return };
        let all = crate::ontology::Route::ALL;
        let now = r.notation().route;
        let next = all[(all.iter().position(|x| *x == now).unwrap_or(0) + 1) % all.len()];
        let bent = !r.bends.is_empty();
        self.checkpoint();
        match form::apply(&mut self.doc, Target::Relation(id, self.node), "route", next.name()) {
            Ok(()) => {
                let what = match next {
                    crate::ontology::Route::Straight => "straight — end to end",
                    crate::ontology::Route::Orthogonal => "orthogonal — right angles; elbow, on the sheet's arrange tab, says where it turns",
                    crate::ontology::Route::Curved => "curved",
                };
                // A line with bends goes where they lead, whatever its route.
                let led = if bent { " (its bends lead it for now: b, then 0, straightens)" } else { "" };
                self.say(format!("{what}{led}"), Tone::Note);
            }
            Err(why) => {
                self.undo.pop();
                self.say(why, Tone::Bad);
            }
        }
    }

    // ─── reshaping ──────────────────────────────────────────────────────────

    /// Move between handles: the nearest one in that direction, measured with the cell
    /// aspect corrected so "up" from the right handle finds the top-right corner and not
    /// the far top-left.
    fn next_handle(&self, from: usize, dx: f64, dy: f64) -> Option<usize> {
        let e = self.cursor_element()?;
        let hs = e.handles();
        let (ox, oy) = hs[from];
        hs.iter()
            .enumerate()
            .filter(|(i, _)| *i != from)
            .filter_map(|(i, (hx, hy))| {
                let (ddx, ddy) = (hx - ox, (hy - oy) * 2.0);
                let primary = ddx * dx + ddy * dy;
                if primary <= 0.0 {
                    return None;
                }
                Some((i, primary + (ddx * dy - ddy * dx).abs() * 2.0))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|(i, _)| i)
    }

    /// Drag the handle in hand by `(dx, dy)`: a side handle moves one edge, a corner two,
    /// and the far edges stay where they are. The box never shrinks past the minimum.
    fn drag_handle(&mut self, handle: usize, dx: f64, dy: f64) {
        let Some(id) = self.cursor else { return };
        if self.doc.element_locked(id) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        let Some(e) = self.doc.element_mut(id) else { return };
        let (top, right, bottom, left) = (
            matches!(handle, 0..=2),
            matches!(handle, 2..=4),
            matches!(handle, 4..=6),
            matches!(handle, 6 | 7 | 0),
        );
        if left && dx != 0.0 {
            let nx = (e.x + dx).min(e.right() - MIN_W);
            e.w = e.right() - nx;
            e.x = nx;
        }
        if right && dx != 0.0 {
            e.w = (e.w + dx).max(MIN_W);
        }
        if top && dy != 0.0 {
            let ny = (e.y + dy).min(e.bottom() - MIN_H);
            e.h = e.bottom() - ny;
            e.y = ny;
        }
        if bottom && dy != 0.0 {
            e.h = (e.h + dy).max(MIN_H);
        }
    }

    fn reshape_key(&mut self, k: KeyEvent, rs: Reshape) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Some(id) = self.cursor else { return };
        // A ^direction with nothing in hand opens a linked shape that way: the four sides
        // on ^hjkl, the four corners on ^yubn — the rogue-like's diagonals.
        if ctrl && !rs.held && rs.moving.is_none() {
            let port = match k.code {
                KeyCode::Char('h') | KeyCode::Char('H') => Some(7),
                KeyCode::Char('l') | KeyCode::Char('L') => Some(3),
                KeyCode::Char('k') | KeyCode::Char('K') => Some(1),
                KeyCode::Char('j') | KeyCode::Char('J') => Some(5),
                KeyCode::Char('y') => Some(0),
                KeyCode::Char('u') => Some(2),
                KeyCode::Char('b') => Some(6),
                KeyCode::Char('n') => Some(4),
                _ => None,
            };
            if let Some(p) = port {
                self.open_off(Some(p));
                return;
            }
        }
        match k.code {
            // Out of this very handle — a corner handle opens at that corner.
            KeyCode::Char('o') if !rs.held && rs.moving.is_none() => {
                self.open_off(Some(rs.handle));
                return;
            }
            // Disconnect what is attached here.
            KeyCode::Char('x') if !rs.held && rs.moving.is_none() => {
                if let Some(&rid) = self.doc.at_port(id, rs.handle).first() {
                    self.checkpoint();
                    self.doc.remove_relation(rid);
                    self.say("disconnected", Tone::Note);
                }
                return;
            }
            KeyCode::Char(c @ ('<' | '>' | '{' | '}')) if !rs.held && rs.moving.is_none() => {
                match c {
                    '<' => self.skew(-1.0, 0.0),
                    '>' => self.skew(1.0, 0.0),
                    '{' => self.skew(0.0, -1.0),
                    _ => self.skew(0.0, 1.0),
                }
                return;
            }
            _ => {}
        }
        let (dir, big) = match k.code {
            KeyCode::Char('h') | KeyCode::Left => (Some((-1.0, 0.0)), ctrl),
            KeyCode::Char('l') | KeyCode::Right => (Some((1.0, 0.0)), ctrl),
            KeyCode::Char('k') | KeyCode::Up => (Some((0.0, -1.0)), ctrl),
            KeyCode::Char('j') | KeyCode::Down => (Some((0.0, 1.0)), ctrl),
            // Shift as well as control: a terminal without the kitty protocol delivers ^h as
            // Backspace and ^j as a bare newline, and a drag that only sometimes works is
            // worse than one with two spellings.
            KeyCode::Char('H') | KeyCode::Backspace => (Some((-1.0, 0.0)), true),
            KeyCode::Char('L') => (Some((1.0, 0.0)), true),
            KeyCode::Char('K') => (Some((0.0, -1.0)), true),
            KeyCode::Char('J') => (Some((0.0, 1.0)), true),
            _ => (None, false),
        };
        match (k.code, dir) {
            (_, Some((dx, dy))) if rs.held => {
                let step = if big { BIG_STEP } else { 1.0 };
                self.drag_handle(rs.handle, dx * step, dy * step);
            }
            (_, Some((dx, dy))) => {
                if let Some(next) = self.next_handle(rs.handle, dx, dy) {
                    self.reshape = Some(Reshape { handle: next, ..rs });
                }
            }
            // Enter, in order of what is in hand: place a moving end on an open handle; let
            // go of a held handle; pick up the relation attached here; take hold to drag.
            (KeyCode::Enter, _) => match rs.moving {
                Some((rid, is_from, _)) => {
                    if !self.doc.at_port(id, rs.handle).is_empty() {
                        self.say("this handle is taken — pick an open one", Tone::Bad);
                        return;
                    }
                    self.checkpoint();
                    if let Some(r) = self.doc.relation_mut(rid) {
                        if is_from { r.from_port = Some(Port::Handle(rs.handle as u8)) } else { r.to_port = Some(Port::Handle(rs.handle as u8)) }
                    }
                    self.reshape = Some(Reshape { handle: rs.handle, held: false, moving: None });
                    self.say("moved", Tone::Note);
                }
                None if rs.held => self.reshape = Some(Reshape { handle: rs.handle, held: false, moving: None }),
                None => match self.doc.at_port(id, rs.handle).first().copied() {
                    Some(rid) => {
                        let is_from = self.doc.relation(rid).is_some_and(|r| r.from == id);
                        self.reshape = Some(Reshape { handle: rs.handle, held: false, moving: Some((rid, is_from, rs.handle)) });
                        self.say("end in hand — hjkl to an open handle, enter places it, esc puts it back", Tone::Note);
                    }
                    None => {
                        // One checkpoint per grab: the whole drag is one undo step.
                        self.checkpoint();
                        self.reshape = Some(Reshape { handle: rs.handle, held: true, moving: None });
                    }
                },
            },
            (KeyCode::Esc, _) => {
                self.reshape = match (rs.moving, rs.held) {
                    (Some((_, _, back)), _) => Some(Reshape { handle: back, held: false, moving: None }),
                    (None, true) => Some(Reshape { handle: rs.handle, held: false, moving: None }),
                    (None, false) => None,
                };
            }
            _ => {}
        }
    }

    // ─── keys ───────────────────────────────────────────────────────────────

    /// What the start dialog decided, carried out — whether a key decided it or a click.
    fn start_decided(&mut self, outcome: start::Outcome) {
        match outcome {
            start::Outcome::Nothing => {}
            start::Outcome::Dismiss => self.start = None,
            start::Outcome::New { path, view } => {
                self.start = None;
                // One tab of the kind picked, named after the file: freeform, or
                // architecture with its five layers and the first of them showing.
                let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "diagram 1".into());
                self.load_workspace(Workspace::single(stem, Document::on(view)));
                self.saved = self.serialized();
                self.path = Some(path.clone());
                self.say(format!("a new {} diagram — :w saves it to {}", view.kind(), path.display()), Tone::Good);
            }
            start::Outcome::Open(path) => {
                self.start = None;
                if let Err(e) = self.open_path(path) {
                    self.say(e, Tone::Bad);
                }
            }
            start::Outcome::Workbench(path) => {
                self.start = None;
                self.open_workbench(path);
            }
        }
    }

    // ─── the workbench ──────────────────────────────────────────────────────

    /// The workbenches the config file remembers, handed over once at start. `main` reads
    /// the file anyway, for the theme; the app keeps the list from there on.
    pub fn remember_workbenches(&mut self, remembered: Vec<String>) {
        self.workbenches = remembered.into_iter().map(PathBuf::from).collect();
    }

    /// `:workbench <path>` — make the folder if it is not there yet (a team's brand-new
    /// folder is the ordinary case, not an error), remember it as just opened, and raise
    /// the panel on it.
    fn open_workbench(&mut self, path: PathBuf) {
        if path.is_file() {
            self.say(format!("{} is a file, not a folder — :open it, or :workbench the folder it is in", path.display()), Tone::Bad);
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&path) {
            self.say(format!("{}: {e}", path.display()), Tone::Bad);
            return;
        }
        // Made absolute, now that it is sure to exist: `:workbench .` would otherwise be
        // remembered as ".", which is a different folder every time the app is started
        // somewhere else.
        let path = path.canonicalize().unwrap_or(path);
        // Only a workbench other than the one this session is already in restores what was
        // left open. Coming back to the same one — `W`, a bare `:workbench` — must not: every
        // toggle would put the tab that was in front at the last quit back in front, over
        // whichever one had been turned to since.
        let switching = self.workbench_root.as_deref() != Some(path.as_path());
        // The same workbench again takes the panel up as it was hidden — cursor, folds and
        // filter — and reads the folder again for what changed on disk meanwhile.
        self.workbench = Some(match self.workbench_parked.take() {
            Some(mut st) if !switching && st.root.as_deref() == Some(path.as_path()) => {
                st.rescan();
                st
            }
            _ => workbench::State::opened(path.clone()),
        });
        let which = self.which_workbench(&path);
        if let Some(st) = &mut self.workbench {
            st.which = which;
        }
        self.workbench_root = Some(path.clone());
        // The ontology export this workbench keeps, if it keeps one — read when the session
        // comes to the workbench, not every time its panel is raised: a real export is
        // megabytes, and `W` is pressed all day.
        //
        // What is drawn under the root is compiled with the folder's listing: both are what
        // is on disk now, and the cursor is kept on a row of the two together. The export
        // and the diagrams are two readings of the disk that need nothing of each other
        // until both are done, so the diagrams are read on other cores while the export —
        // one large document, which cannot be shared out — is parsed on this one.
        let reload = switching || self.ontology.is_none();
        let (built, unread) = std::thread::scope(|scope| {
            let building = scope.spawn(|| crate::registry::build(&path));
            let unread = if reload { self.load_kept_export() } else { None };
            (building.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), unread)
        });
        self.take_registry(built);
        if let Some(st) = &mut self.workbench {
            st.keep_in_range(self.registry.as_ref());
        }
        let unremembered = match crate::config::touch_workbench(&path) {
            Ok(now) => {
                self.workbenches = now.into_iter().map(PathBuf::from).collect();
                String::new()
            }
            Err(e) => format!(" — not remembered: {e}"),
        };
        let unremembered = format!("{unremembered}{}", unread.unwrap_or_default());
        if switching {
            self.restore_workbench_session(&path, &unremembered);
        } else if unremembered.is_empty() {
            self.say(format!("workbench: {}", path.display()), Tone::Good);
        } else {
            self.say(format!("workbench: {}{unremembered}", path.display()), Tone::Note);
        }
    }

    /// Open again whichever of this workbench's diagrams were still open the last time the
    /// app quit. The one place that happens, and only ever from `open_workbench` choosing a
    /// workbench the session was not in — typing `:workbench <path>`, picking one off the
    /// start dialog — never by itself. The status line says what came back.
    fn restore_workbench_session(&mut self, path: &Path, unremembered: &str) {
        let session = crate::config::workbench_session(path).unwrap_or_default();
        // Coming back to where the last session left off is not work done in this one: if
        // there was nothing unsaved before, there is nothing unsaved after — the tab it
        // lands on included, which is otherwise a difference from what any file holds.
        let clean = !self.dirty();
        for p in &session.tabs {
            self.workbench_open_diagram(PathBuf::from(p));
        }
        // What is open now, not what was asked for: a file deleted since does not come back,
        // and saying it had would be saying something untrue.
        let open = |p: &str| self.tabs.iter().any(|t| t.source.as_deref() == Some(Path::new(p)));
        let n = session.tabs.iter().filter(|p| open(p)).count();
        if n == 0 {
            let gone = if session.tabs.is_empty() { "" } else { " — what was open last time is no longer there" };
            self.say(format!("workbench: {}{gone}{unremembered}", path.display()), Tone::Good);
            return;
        }
        if let Some(i) = session.current.as_deref().and_then(|cur| self.tabs.iter().position(|t| t.source.as_deref() == Some(Path::new(cur)))) {
            self.switch_tab(i);
        }
        // The panel stays up: coming into a workbench is coming to its folder, and what
        // was open last time is behind it, a click away.
        if clean {
            self.saved = self.serialized();
        }
        self.say(format!("workbench: {} — restored {n} diagram{}{unremembered}", path.display(), if n == 1 { "" } else { "s" }), Tone::Good);
    }

    /// Hide the panel. Every way out of it — `esc`, `q`, `W`, opening a diagram, dropping
    /// into `:` — comes through here rather than setting it to `None`, so that the cursor,
    /// the folds and the filter are where they were the next time it is raised.
    fn close_workbench(&mut self) {
        self.workbench_parked = self.workbench.take();
        // Raised again, it has the keys again.
        if let Some(st) = &mut self.workbench_parked {
            st.blurred = false;
        }
    }

    /// Going from the panel to the diagram — something was opened from it, or the diagram
    /// was clicked. Not pinned, the panel hides: it was raised to fetch something. Pinned,
    /// it stays where it is and the diagram takes the keys and the mouse.
    fn leave_workbench(&mut self) {
        match &mut self.workbench {
            Some(st) if st.pinned => st.blurred = true,
            _ => self.close_workbench(),
        }
    }

    /// Whether the panel is up and has the keys and the mouse — as opposed to up, pinned,
    /// and left for the diagram beside it.
    fn bench_focused(&self) -> bool {
        self.workbench.as_ref().is_some_and(|st| !st.blurred)
    }

    /// `W` and a bare `:workbench`: hide the panel if it is up (the session stays in its
    /// workbench, so the next one comes straight back); raise it on the session's workbench
    /// if it has one; and the first time in a session, offer every folder opened before,
    /// most recent first.
    fn toggle_workbench(&mut self) {
        if self.workbench.is_some() {
            self.close_workbench();
        } else if let Some(root) = self.workbench_root.clone() {
            self.open_workbench(root);
        } else if let Some(home) = self.home_workbench().filter(|h| h.is_dir()).map(Path::to_path_buf) {
            // Not in one yet this run: home is where the app works unless told otherwise.
            self.open_workbench(home);
        } else if self.workbenches.is_empty() {
            self.say("usage: :workbench <path> — no workbench opened before to pick from", Tone::Bad);
        } else {
            // A list of them hidden earlier keeps its cursor; the list itself is put to it
            // again, in case one has been opened since.
            let recents = self.workbenches.clone();
            self.workbench = Some(match self.workbench_parked.take() {
                Some(mut st) if st.root.is_none() => {
                    st.recents = recents;
                    st.keep_in_range(None);
                    st
                }
                _ => workbench::State::recents(recents),
            });
        }
    }

    /// Called once, as the app quits: the workbench this session was in remembers which of
    /// its diagrams were open, and which was in front, for `restore_workbench_session` the
    /// next time it is opened. Nothing to do with no workbench this session. Quitting with
    /// none of its diagrams open overwrites what an earlier quit remembered — nothing open
    /// is what there was.
    pub fn persist_workbench_session(&self) {
        let Some(root) = &self.workbench_root else { return };
        // Only what is under this workbench: a tab from another one, opened earlier in the
        // session, is not this one's to bring back.
        let of_this = |t: &TabSlot| t.source.as_ref().filter(|p| p.starts_with(root)).map(|p| p.to_string_lossy().to_string());
        let mut tabs: Vec<String> = Vec::new();
        for s in self.tabs.iter().filter_map(of_this) {
            if !tabs.contains(&s) {
                tabs.push(s);
            }
        }
        let current = of_this(&self.tabs[self.tab]);
        // Quitting does not wait on this, and has nowhere left to say it failed.
        let _ = crate::config::save_workbench_session(root, tabs, current);
    }

    /// Read the workbench's folder again — after every create, rename, move or delete, and
    /// after a save into it. This is the one place that knows the disk has changed: the
    /// panel's listing is read again, if the panel is up (hidden, it reads when it comes
    /// back), and the registry is compiled again either way — `e` on the diagram reads it
    /// with the panel hidden, and an element just deleted from the last diagram that drew it
    /// has to stop being offered at once, not the next time the panel happens to be raised.
    fn rescan_workbench(&mut self) {
        if let Some(st) = &mut self.workbench {
            st.rescan();
        }
        self.compile_registry();
        if let Some(st) = &mut self.workbench {
            st.keep_in_range(self.registry.as_ref());
        }
    }

    /// Where `:newdiagram` puts a file: the workbench's folder, so that it is a row there —
    /// or, with no workbench, the folder the app was started in.
    fn new_diagram_dir(&self) -> Result<PathBuf, String> {
        match &self.workbench_root {
            Some(root) => Ok(root.clone()),
            None => std::env::current_dir().map_err(|e| format!("no folder to put it in: {e}")),
        }
    }

    /// `:newdiagram <name>`, the `+` after the tabs, and `n` or `F` in the workbench's
    /// panel (which name the folder, `into`): an empty diagram written as `<name>.json`
    /// and opened as a tab beside what is open — nothing is replaced, so
    /// nothing is asked about unsaved work. A name already taken is refused rather than
    /// written over: the file there is someone's diagram. The refusal is handed back, not
    /// said, because the two callers say it in different places: the command on the status
    /// line, the dialog on itself, where the name can be typed again.
    fn new_diagram_file(&mut self, name: &str, view: View, into: Option<PathBuf>) -> Result<(), String> {
        if name.is_empty() {
            return Err("usage: :newdiagram <name> — names the file and the tab".into());
        }
        let dir = match into {
            Some(dir) => dir,
            None => self.new_diagram_dir()?,
        };
        let name = name.strip_suffix(".json").unwrap_or(name);
        let taken = dir.join(format!("{}.json", crate::workbench::sanitize(name)));
        if taken.exists() {
            return Err(format!("{} is already there — :open it, or give the new one another name", taken.display()));
        }
        let path = crate::workbench::new_diagram(&dir, name, view).map_err(|e| format!("{}: {e}", taken.display()))?;
        if self.workbench_root.is_some() {
            self.rescan_workbench();
        }
        // Opened at once and in front, the panel out of the way if it was only raised to
        // fetch something: not left for a second enter on its row.
        self.leave_workbench();
        self.workbench_open_diagram(path);
        Ok(())
    }

    /// The registry, compiled from what is on disk under the workbench's root. What a
    /// resident ontology export defines and nothing draws yet is put back after: it was
    /// registered when the export was read, and reading the folder again — a diagram made,
    /// a file saved — is no reason for it to drop out of the elements while `:tree` still
    /// offers it. (A conflict answered "take the import's" needs no keeping across this: it
    /// was carried out on the diagrams themselves, and the disk is what this is compiled
    /// from.)
    fn compile_registry(&mut self) {
        let Some(root) = &self.workbench_root else { return };
        let registry = crate::registry::build(root);
        self.take_registry(registry);
    }

    /// A registry just compiled from the disk, made the workbench's: with what the resident
    /// export defines put into it.
    fn take_registry(&mut self, mut registry: crate::registry::Registry) {
        if let Some(index) = &self.ontology {
            registry.absorb(index);
        }
        self.registry = Some(registry);
    }

    /// A diagram's row picked in the workbench: every tab of that file, added — not only
    /// the one that was showing when it was saved — since a row is one file, and a file may
    /// hold a whole family of diagrams. Nothing here is replaced, so unlike `:open` this
    /// never has to ask about unsaved work.
    fn workbench_open_diagram(&mut self, path: PathBuf) {
        // Whether there was unsaved work before: what is added below is what is on disk,
        // so a session that was clean is still clean after — and one that was not, is not.
        let clean = !self.dirty();
        // Noted before anything changes: if the tab on screen is still blank (the one the
        // app started with, most often), the diagram opened takes its place rather than
        // piling up beside a tab nobody was going to use.
        let blank = self.tab_is_blank(self.tab).then_some(self.tab);
        if let Some(i) = self.tabs.iter().position(|t| t.source.as_deref() == Some(path.as_path())) {
            self.switch_tab(i);
            self.say(format!("{} — already open", path.display()), Tone::Note);
        } else {
            let (ws, converted) = match persistence::load_noting(&path) {
                Ok(read) => read,
                Err(e) => return self.say(e.to_string(), Tone::Bad),
            };
            // A file of one tab is named after the file, whatever name it carries inside:
            // `new_diagram` writes that name anyway, and a file made elsewhere might not.
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string());
            let single = ws.tabs.len() == 1;
            // On the tab that was showing when the file was saved, as `:open` lands — not
            // the first of them, which for a file saved from its third tab might be an
            // empty one, and look as if the file had nothing in it.
            let land_on = self.tabs.len() + ws.current.min(ws.tabs.len().saturating_sub(1));
            for slot in TabSlot::all_of(ws) {
                let name = if single { stem.clone() } else { slot.name };
                self.tabs.push(TabSlot { name, source: Some(path.clone()), ..slot });
            }
            self.switch_tab(land_on);
            let (said, tone) = Self::opened(&path, converted);
            self.say(said, tone);
        }
        if let Some(idx) = blank {
            self.drop_if_still_blank(idx);
        }
        if clean {
            self.saved = self.serialized();
        }
    }

    /// `d`, answered yes: a real `rm`, and the panel reads the folder again.
    fn workbench_delete(&mut self, entry: crate::workbench::Entry) {
        let name = entry.name.clone();
        if let Err(e) = crate::workbench::delete(&entry) {
            self.say(format!("{name}: {e}"), Tone::Bad);
            return;
        }
        self.rescan_workbench();
        if let Some(st) = &mut self.workbench
            && st.grabbed.as_ref().is_some_and(|g| g.path == entry.path)
        {
            st.grabbed = None;
        }
        self.say(format!("{name} deleted"), Tone::Note);
    }

    /// `N` or `r`, typed and entered: make a folder in `dir`, or rename `selected` —
    /// whichever `what` says.
    fn workbench_commit_name(&mut self, what: workbench::Typing, text: String, dir: Option<PathBuf>, selected: Option<crate::workbench::Entry>) {
        let made = match (what, dir, selected) {
            (workbench::Typing::NewFolder, Some(d), _) => crate::workbench::new_folder(&d, &text),
            (workbench::Typing::Rename, _, Some(entry)) => crate::workbench::rename(&entry, &text),
            (workbench::Typing::Rename, ..) => return self.say("nothing selected", Tone::Bad),
            _ => return self.say("no folder to add it to", Tone::Bad),
        };
        if let Err(e) = made {
            return self.say(e.to_string(), Tone::Bad);
        }
        self.rescan_workbench();
        match what {
            workbench::Typing::NewFolder => self.say(format!("{text} added"), Tone::Good),
            workbench::Typing::Rename => self.say(format!("renamed to {text}"), Tone::Good),
        }
    }

    /// `p`: put whatever `m` grabbed into the folder under the cursor.
    fn workbench_put(&mut self) {
        let Some(st) = &mut self.workbench else { return };
        let Some(grabbed) = st.grabbed.clone() else {
            self.say("nothing grabbed — m on a row first", Tone::Bad);
            return;
        };
        let dest = match st.selected(self.registry.as_ref()) {
            Some(row) if matches!(row.kind, workbench::RowKind::Folder { .. }) => row.path,
            _ => {
                self.say("p lands on a folder", Tone::Bad);
                return;
            }
        };
        self.workbench_move(grabbed, dest);
    }

    /// Move a row into a folder — `p` after `m`, or a diagram dragged there. The one place
    /// it is done: a folder is not moved into itself, nothing is moved onto something of
    /// its own name, and a diagram open in a tab goes on being saved to where it now is.
    fn workbench_move(&mut self, entry: crate::workbench::Entry, dest: PathBuf) {
        self.workbench_move_saying(entry, dest, "moved");
    }

    /// The move itself, and whether it was made — `done` being the word for it, since a
    /// row promoted into the home workbench is moved by this same path and is not "moved".
    fn workbench_move_saying(&mut self, entry: crate::workbench::Entry, dest: PathBuf, done: &str) -> bool {
        if dest.starts_with(&entry.path) {
            self.say("a folder cannot be moved into itself", Tone::Bad);
            return false;
        }
        if entry.path.parent() == Some(dest.as_path()) {
            if let Some(st) = &mut self.workbench {
                st.grabbed = None;
            }
            self.say(format!("{} is already there", entry.name), Tone::Note);
            return false;
        }
        match crate::workbench::move_to(&entry, &dest) {
            Ok(to) => {
                // A tab opened from the file — or from one inside a folder moved — knows it
                // by its path, and `:w` goes there: the path is the new one from now.
                for tab in &mut self.tabs {
                    if let Some(rest) = tab.source.as_ref().and_then(|src| src.strip_prefix(&entry.path).ok().map(Path::to_path_buf)) {
                        tab.source = Some(if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) });
                    }
                }
                if let Some(st) = &mut self.workbench {
                    st.grabbed = None;
                    st.expand(&dest);
                }
                // A file moved is the same diagrams at another path: the registry names
                // the files an element is drawn in, so it is compiled again with the list.
                self.rescan_workbench();
                self.say(format!("{} {done}", entry.name), Tone::Good);
                true
            }
            Err(e) => {
                self.say(format!("{}: {e}", entry.name), Tone::Bad);
                false
            }
        }
    }

    /// `D` on a diagram's row: mark it deprecated, or take the mark off. The file stays and
    /// still opens; its row is struck through, so the folder says which one to use.
    fn workbench_deprecate(&mut self, entry: crate::workbench::Entry) {
        let now = !self.registry.as_ref().is_some_and(|r| r.deprecated.contains(&entry.path));
        match crate::workbench::set_deprecated(&entry.path, now) {
            Ok(()) => {
                self.rescan_workbench();
                self.say(if now { format!("{} marked deprecated — D takes the mark off", entry.name) } else { format!("{} is no longer marked deprecated", entry.name) }, Tone::Note);
            }
            Err(e) => self.say(format!("{}: {e}", entry.name), Tone::Bad),
        }
    }

    /// The menu a right click raises over the workbench's panel, for the row under the
    /// cursor: everything that can happen to a diagram or a folder, from being made to
    /// being deleted. Each entry is one of the panel's own keys, replayed.
    fn open_bench_ctx(&mut self, at: (u16, u16)) {
        use workbench::RowKind as K;
        let Some(st) = &self.workbench else { return };
        if st.root.is_none() {
            return;
        }
        let row = st.selected(self.registry.as_ref());
        let deprecated = row.as_ref().is_some_and(|r| self.registry.as_ref().is_some_and(|reg| reg.deprecated.contains(&r.path)));
        let (enter, ch) = (KeyCode::Enter, KeyCode::Char);
        let new: [(&str, &'static str, KeyCode); 3] = [("New diagram here…", "n", ch('n')), ("New frame here…", "F", ch('F')), ("New folder here…", "N", ch('N'))];
        // Only where it can be done: on a row of the personal workbench.
        let promote: Option<(&str, &'static str, KeyCode)> = (st.which == Some("personal")).then_some(("Promote to home", "U", ch('U')));
        let (title, wanted): (String, Vec<(&str, &'static str, KeyCode)>) = match row.as_ref().map(|r| (&r.kind, r.name.clone())) {
            Some((K::Diagram, name)) => (
                name,
                [("Open", "enter", enter), ("Rename…", "r", ch('r')), ("Move: then p on a folder", "m", ch('m')), (if deprecated { "Unmark deprecated" } else { "Mark deprecated" }, "D", ch('D')), ("Delete…", "d", ch('d'))].into_iter().chain(promote).chain(new).collect(),
            ),
            Some((K::Folder { .. }, name)) => (name, new.into_iter().chain([("Rename…", "r", ch('r')), ("Move: then p on a folder", "m", ch('m')), ("Delete…", "d", ch('d'))]).chain(promote).collect()),
            Some((K::Element { .. }, name)) => (name, vec![("Open in a tab of its own", "enter", enter), ("Put in the diagram open", "i", ch('i'))]),
            _ => ("workbench".into(), new.to_vec()),
        };
        let entries = wanted.into_iter().map(|(label, keys, key)| ctxmenu::Entry { label: label.into(), act: ctxmenu::Act::Bench { keys, key }, avail: Avail::Yes }).collect();
        self.ctx = Some(ctxmenu::State::new(title, theme::t().aqua, at, entries));
    }

    /// The left button came up with a diagram's row in hand. Let go where it was pressed,
    /// it was a click: enter on the row. Dragged, it is moved into the folder it was let go
    /// on — or the folder of the diagram it was let go on, or the workbench's own folder
    /// below the rows — and let go off the panel, it is put back.
    fn bench_released(&mut self, entry: crate::workbench::Entry, moved: bool, m: &MouseEvent) {
        if !moved {
            // A click selects, and the press already did; the second of a double, or one
            // with ctrl held, opens it.
            if std::mem::take(&mut self.bench_open) {
                self.workbench_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            }
            return;
        }
        self.bench_open = false;
        let Some(st) = &mut self.workbench else { return };
        st.grabbed = None;
        let on_panel = self.workbench_area.is_some_and(|a| m.column >= a.x && m.column < a.right() && m.row >= a.y && m.row < a.bottom());
        let rows = st.rows(self.registry.as_ref());
        let dest = match st.row_at(m.column, m.row).and_then(|i| rows.get(i)) {
            Some(row) if matches!(row.kind, workbench::RowKind::Folder { .. }) => Some(row.path.clone()),
            Some(row) if row.kind == workbench::RowKind::Diagram => row.path.parent().map(Path::to_path_buf),
            Some(_) => None,
            None if on_panel => st.root.clone(),
            None => None,
        };
        match dest {
            Some(dest) => self.workbench_move(entry, dest),
            None => self.say(format!("{} was not moved — let go of it on a folder", entry.name), Tone::Note),
        }
    }

    /// The workbench panel's keys — picking a folder opened before when none is chosen yet,
    /// typing a name or a search, or walking the tree and acting on it.
    fn workbench_key(&mut self, k: KeyEvent) {
        let Some(st) = &mut self.workbench else { return };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let page = self.workbench_area.map_or(1, |a| st.page_size(a)).max(1) as isize;

        if st.root.is_none() {
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('W') => self.close_workbench(),
                KeyCode::Char('j') | KeyCode::Down => st.move_by(1, None),
                KeyCode::Char('k') | KeyCode::Up => st.move_by(-1, None),
                KeyCode::Char('d') if ctrl => st.page_by(page, None),
                KeyCode::Char('u') if ctrl => st.page_by(-page, None),
                KeyCode::Enter => {
                    if let Some(path) = st.recents.get(st.sel).cloned() {
                        self.open_workbench(path);
                    }
                }
                _ => {}
            }
            return;
        }

        // Read before `st.editing` is borrowed below.
        let registry = self.registry.as_ref();
        let dir = st.current_dir(registry);
        let sel = st.selected(registry);

        if let Some((what, buf)) = &mut st.editing {
            match k.code {
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) if !ctrl => buf.push(c),
                KeyCode::Esc => st.editing = None,
                KeyCode::Enter => {
                    let what = *what;
                    let text = buf.trim().to_string();
                    st.editing = None;
                    if text.is_empty() {
                        self.say("needs a name", Tone::Bad);
                        return;
                    }
                    self.workbench_commit_name(what, text, dir, sel.and_then(|row| row.entry()));
                }
                _ => {}
            }
            return;
        }

        if st.filtering {
            match k.code {
                KeyCode::Backspace => st.retype(|f| {
                    f.pop();
                }),
                KeyCode::Char(c) if !ctrl => st.retype(|f| f.push(c)),
                KeyCode::Esc => {
                    st.filtering = false;
                    st.retype(String::clear);
                }
                KeyCode::Enter => st.filtering = false,
                _ => {}
            }
            return;
        }

        // A bare `g` arms the chord, and the very next key spends it whatever it is: `/`
        // opens the search of what is drawn, and anything else just drops it — as the
        // diagram's own prefixes do with a key that names nothing.
        if st.pending_g {
            st.pending_g = false;
            if k.code == KeyCode::Char('/') {
                self.grep = Some(grep::State::new());
            }
            return;
        }

        // What is on disk under the cursor, if it is a file or a folder: an element is read
        // out of the diagrams that draw it, and is nothing to rename, move or delete.
        let on_disk = sel.as_ref().and_then(|row| row.entry());
        let among_elements = sel.is_some() && on_disk.is_none();
        const NOT_A_FILE: &str = "a shape is not a file — enter opens it in a tab of its own, i puts it in this one, g/ finds the diagrams it is in";
        match k.code {
            // Esc backs off one step at a time: a row in hand is let go, then a search left
            // narrowing the tree is cleared, and only then does it mean "leave".
            KeyCode::Esc if st.grabbed.is_some() => st.grabbed = None,
            KeyCode::Esc if !st.filter.is_empty() => st.retype(String::clear),
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('W') => self.close_workbench(),
            KeyCode::Char('/') => st.filtering = true,
            KeyCode::Char('g') => st.pending_g = true,
            KeyCode::Char(':') => {
                self.close_workbench();
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('j') | KeyCode::Down => st.move_by(1, registry),
            KeyCode::Char('k') | KeyCode::Up => st.move_by(-1, registry),
            KeyCode::Char('d') if ctrl => st.page_by(page, registry),
            KeyCode::Char('u') if ctrl => st.page_by(-page, registry),
            KeyCode::Enter => self.workbench_enter(sel),
            KeyCode::Char('i') => match sel.map(|row| row.kind) {
                Some(workbench::RowKind::Element { key, .. }) => {
                    self.place_registry_resource(&key);
                    self.leave_workbench();
                }
                _ => self.say("i puts a shape in the diagram already open — stand on one under shapes, below the files", Tone::Bad),
            },
            KeyCode::Right => match sel.map(|row| (row.kind, row.path)) {
                Some((workbench::RowKind::Folder { expanded: false }, path)) => st.expand(&path),
                Some((workbench::RowKind::Group { id, expanded: false }, _)) => st.expand_group(id),
                Some((workbench::RowKind::Element { key, actions: Some(false), .. }, _)) => st.toggle_group(workbench::GroupId::Actions(key.token())),
                _ => {}
            },
            KeyCode::Left => match sel.map(|row| (row.kind, row.path)) {
                Some((workbench::RowKind::Folder { expanded: true }, path)) => st.toggle_expanded(&path),
                Some((workbench::RowKind::Group { id, expanded: true }, _)) => st.toggle_group(id),
                Some((workbench::RowKind::Element { key, actions: Some(true), .. }, _)) => st.toggle_group(workbench::GroupId::Actions(key.token())),
                _ => {}
            },
            KeyCode::Char('n' | 'N' | 'F' | 'r' | 'm' | 'd' | 'U') if among_elements => self.say(NOT_A_FILE, Tone::Bad),
            KeyCode::Char('U') => match on_disk {
                Some(entry) => self.workbench_promote(entry),
                None => self.say("nothing here to promote — stand on a diagram or a folder", Tone::Bad),
            },
            // A new diagram is asked for on the new tab's own dialog — its name and its
            // kind — with the folder the cursor is in to put the file in. `F` is the same
            // with the frame selected.
            KeyCode::Char(c @ ('n' | 'F')) => match dir {
                Some(dir) => self.tabpick = Some(tabpick::State::making(tabpick::Makes::FileIn(dir), if c == 'F' { View::Frame } else { View::default() })),
                None => self.say("no folder to add it to", Tone::Bad),
            },
            KeyCode::Char('N') => st.editing = Some((workbench::Typing::NewFolder, String::new())),
            KeyCode::Char('r') => match on_disk {
                Some(entry) => {
                    let stem = entry.name.strip_suffix(".json").map(str::to_string).unwrap_or(entry.name);
                    st.editing = Some((workbench::Typing::Rename, stem));
                }
                None => self.say("nothing here to rename — n adds a diagram, N a folder", Tone::Bad),
            },
            KeyCode::Char('m') => match on_disk {
                Some(entry) => st.grabbed = Some(entry),
                None => self.say("nothing here to move — n adds a diagram, N a folder", Tone::Bad),
            },
            KeyCode::Char('p') => self.workbench_put(),
            KeyCode::Char('D') => match on_disk {
                Some(entry) if entry.kind == crate::workbench::NodeKind::Diagram => self.workbench_deprecate(entry),
                _ => self.say("only a diagram is marked deprecated — stand on one", Tone::Bad),
            },
            KeyCode::Char('P') => {
                st.pinned = !st.pinned;
                let pinned = st.pinned;
                self.say(if pinned { "workbench pinned — it stays up when the diagram is clicked; P or the pin lets it go" } else { "workbench not pinned — a click on the diagram hides it" }, Tone::Note);
            }
            KeyCode::Char('d') => match on_disk {
                Some(entry) => self.ask(Confirm::DeleteWorkbenchEntry(entry)),
                None => self.say("nothing here to delete", Tone::Bad),
            },
            _ => {}
        }
    }

    /// `enter` on a row: a folder folds or unfolds, and so does a group of the elements; a
    /// diagram opens, and an element starts a tab of its own — and for either the panel
    /// closes, since opening one is going to look at it, and the diagram's keys (`e`) are
    /// wanted straight after. A click on a row comes here too, once it has put the cursor
    /// there, so a row means the same whichever pressed it.
    fn workbench_enter(&mut self, sel: Option<workbench::Row>) {
        let Some(row) = sel else { return };
        match row.kind {
            workbench::RowKind::Folder { .. } => {
                if let Some(st) = &mut self.workbench {
                    st.toggle_expanded(&row.path);
                }
            }
            workbench::RowKind::Diagram => {
                self.workbench_open_diagram(row.path);
                self.leave_workbench();
            }
            workbench::RowKind::Group { id, .. } => {
                if let Some(st) = &mut self.workbench {
                    st.toggle_group(id);
                }
            }
            workbench::RowKind::Element { key, .. } => {
                self.open_registry_resource(&key);
                self.leave_workbench();
            }
            workbench::RowKind::Gap => {}
        }
    }

    /// The workbench's mouse: the wheel moves through the rows, and a click on one is
    /// `enter` on it, by `enter`'s own path. Nothing while a name or a search is being typed
    /// — those are the keyboard's — or while a question is asked: a click that opened a
    /// diagram then would leave the question standing over something else.
    fn workbench_mouse(&mut self, m: &MouseEvent, double: bool) {
        let Some(st) = &mut self.workbench else { return };
        // A search being typed does not hold the mouse off: the rows it has narrowed to are
        // there to be clicked, and a click on one is enter on the search — the term kept,
        // the typing over — and then enter on the row.
        if st.editing.is_some() || self.confirm.is_some() {
            return;
        }
        match m.kind {
            // The wheel moves the list and leaves the cursor on its row: a click picks.
            MouseEventKind::ScrollDown => st.scroll.wheel(true),
            MouseEventKind::ScrollUp => st.scroll.wheel(false),
            // The pin, at the end of the title strip: `P`, by that key's path.
            MouseEventKind::Down(MouseButton::Left) if !st.filtering && st.pin_at.get().is_some_and(|r| m.row == r.y && m.column >= r.x && m.column < r.right()) => {
                self.workbench_key(KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE));
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(i) = st.row_at(m.column, m.row) {
                    st.sel = i;
                    st.filtering = false;
                    // A chord half typed is not finished by a click.
                    st.pending_g = false;
                    // A click only selects what can be brought in — a diagram, a shape — and
                    // the press has done that. The second click of a double brings it in:
                    // a diagram is opened, a shape is put in the diagram that is open (`i`),
                    // joined to what it belongs with there. Ctrl held, it is opened in a tab
                    // of its own (`enter`). A folder or a group has nothing to bring in, and
                    // folds on the click, as it did.
                    let ctrl = m.modifiers.contains(KeyModifiers::CONTROL);
                    let row = st.selected(self.registry.as_ref());
                    match row.as_ref().map(|r| &r.kind) {
                        // Held until the button comes up: dragged meanwhile, it is moved.
                        Some(workbench::RowKind::Diagram) => {
                            self.bench_open = double || ctrl;
                            self.bench_drag = row.and_then(|r| r.entry()).map(|entry| (entry, i, false));
                        }
                        Some(workbench::RowKind::Element { .. }) if ctrl => self.workbench_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
                        Some(workbench::RowKind::Element { .. }) if double => self.workbench_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE)),
                        Some(workbench::RowKind::Element { .. }) => {}
                        _ => self.workbench_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
                    }
                }
            }
            // A right click stands on the row and raises the menu of what can be done there.
            MouseEventKind::Down(MouseButton::Right) => {
                if let Some(i) = st.row_at(m.column, m.row) {
                    st.sel = i;
                }
                st.filtering = false;
                st.pending_g = false;
                self.open_bench_ctx((m.column, m.row));
            }
            _ => {}
        }
    }

    /// The mouse in whichever pick-list is up — asked in the order the keyboard is given to
    /// them. The wheel moves the list and leaves the cursor on its row; a click puts the
    /// cursor on the row under it and then presses enter, so a row means the same whichever
    /// picked it.
    fn list_mouse(&mut self, m: &MouseEvent) {
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let wheel = match m.kind {
            MouseEventKind::ScrollDown => Some(true),
            MouseEventKind::ScrollUp => Some(false),
            _ => None,
        };
        let click = m.kind == MouseEventKind::Down(MouseButton::Left);
        if let Some(st) = &mut self.expandpick {
            if let Some(down) = wheel {
                return st.scroll.wheel(down);
            }
            if st.hovered(m.column, m.row).filter(|_| click).map(|(_, i)| st.sel = i).is_some() {
                let outcome = st.key(enter);
                self.expand_decided(outcome);
            }
        } else if let Some(st) = &mut self.tree {
            if let Some(down) = wheel {
                return st.scroll.wheel(down);
            }
            if st.hovered(m.column, m.row).filter(|_| click).map(|(_, i)| st.sel = i).is_some() {
                self.tree_key(enter);
            }
        } else if let Some(st) = &mut self.grep {
            if let Some(down) = wheel {
                return st.scroll.wheel(down);
            }
            if st.hovered(m.column, m.row).filter(|_| click).map(|(_, i)| st.sel = i).is_some() {
                self.grep_key(enter);
            }
        }
    }

    // ─── the mouse ──────────────────────────────────────────────────────────

    /// Whether something other than the diagram has the keyboard — a picker, the palette,
    /// the `:` line, a browser — and so the mouse too: a click then is not for the diagram.
    fn modal(&self) -> bool {
        self.loading
            || self.start.is_some()
            || self.cmdline.is_some()
            || self.palette.is_some()
            || self.help.is_some()
            || self.relpick.is_some()
            || self.refpick.is_some()
            || self.ctx.is_some()
            || self.tabpick.is_some()
            || self.prefs.is_some()
            || self.trace.is_some()
            || self.issues.is_some()
            || self.layers.is_some()
            || self.props.is_some()
            || self.colour.is_some()
            || self.export.is_some()
            || self.planesdlg.is_some()
            || self.bench_focused()
            || self.tree.is_some()
            || self.grep.is_some()
            || self.importdlg.is_some()
            || self.expandpick.is_some()
            || self.conflictpick.is_some()
    }

    /// Whether a dialog is up that keeps no area of its own to tell a click off it by. The
    /// draw records where the one on top was put (`dialog_area`), and `on_mouse` backs out
    /// of it on a click anywhere else. The other dialogs — the line picker, the new tab,
    /// the problems, a schema, the properties, the colours, the workbenches, the planes —
    /// hold their own area and answer for themselves there.
    fn plain_dialog(&self) -> bool {
        self.start.is_some()
            || self.palette.is_some()
            || self.refpick.is_some()
            || self.trace.is_some()
            || self.layers.is_some()
            || self.help.is_some()
            || self.export.is_some()
            || self.importdlg.is_some()
            || self.conflictpick.is_some()
            || self.expandpick.is_some()
            || self.tree.is_some()
            || self.grep.is_some()
    }

    /// Whether a click landed off the dialog on top. Not while the `:` line or the footer's
    /// question is up: esc would be theirs, and the dialog would stay.
    fn off_dialog(&self, m: &MouseEvent) -> bool {
        // Nor under a menu or a dialog that answers for itself: that one is on top, and
        // the click is its own.
        let under = self.ctx.is_some() || self.relpick.is_some() || self.tabpick.is_some() || self.issues.is_some() || self.prefs.is_some() || self.planesdlg.is_some();
        !under
            && self.cmdline.is_none()
            && self.confirm.is_none()
            && self.dialog_area.is_some_and(|a| m.column < a.x || m.column >= a.right() || m.row < a.y || m.row >= a.bottom())
    }

    /// A click off a dialog: out of it by esc's own path, so that whatever esc tidies is
    /// tidied. Where esc first steps out of something inside the dialog — a search being
    /// typed, the compass, a name — it is pressed again: the click means the whole dialog.
    fn back_out(&mut self) {
        let up = |a: &App| {
            [
                a.start.is_some(), a.palette.is_some(), a.refpick.is_some(), a.trace.is_some(), a.layers.is_some(), a.help.is_some(),
                a.export.is_some(), a.importdlg.is_some(), a.conflictpick.is_some(), a.expandpick.is_some(), a.tree.is_some(), a.grep.is_some(),
            ]
        };
        let before = up(self);
        // Three is one more than the deepest any of them nests.
        for _ in 0..3 {
            self.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            if up(self) != before {
                break;
            }
        }
    }

    /// The edge of the workbench's panel that a drag moves: its last column, under the
    /// title strip — where the pin is — and the one place its width is taken hold of. The
    /// column is the panel's own margin, so no row of the list is under it.
    fn bench_grip(&self) -> Option<Rect> {
        let a = self.workbench_area.filter(|a| a.width > 0 && a.height > 1)?;
        Some(Rect { x: a.right() - 1, y: a.y + 1, width: 1, height: a.height - 1 })
    }

    /// The width the workbench's panel is asked to be: no narrower than its rows can be
    /// read in, and leaving the diagram beside it some room where the screen has it.
    fn set_bench_width(&mut self, w: u16) {
        let most = self.bench_room.saturating_sub(workbench::LEAVES).max(workbench::MIN_WIDTH);
        self.bench_width = w.clamp(workbench::MIN_WIDTH, most);
    }

    /// The width the config file had when the app started; none, and it is the default.
    pub fn remember_bench_width(&mut self, w: Option<u16>) {
        self.bench_width = w.unwrap_or(workbench::WIDTH).max(workbench::MIN_WIDTH);
    }

    /// The panel's width, written to the config file — once, when its edge is let go, and
    /// not for every cell of the drag.
    fn keep_bench_width(&mut self) {
        let (Some(file), w) = (self.config_file.clone(), self.bench_width) else { return };
        if let Err(why) = crate::config::save_to(&file, |c| c.workbench_width = Some(w)) {
            self.say(format!("width not saved: {why}"), Tone::Bad);
        }
    }

    /// What the mouse's pointer should look like: the arrows of a column being resized
    /// while it is on the workbench's edge or has it in hand. `main` tells the terminal;
    /// one that does not know how shows the pointer it always did, and the edge is tinted
    /// either way.
    pub fn pointer_shape(&self) -> Pointer {
        let on = self.bench_sizing || (self.bench_grip().is_some() && self.pointed() == self.bench_grip());
        if on { Pointer::Resize } else { Pointer::Plain }
    }

    /// The place on the diagram under a screen cell, if the cell is on the diagram at all.
    fn world_at(&self, col: u16, row: u16) -> Option<(f64, f64)> {
        let (ox, oy) = self.view_origin;
        let (w, h) = self.view_size;
        (col >= ox && col < ox + w && row >= oy && row < oy + h).then(|| (self.camera.0 + (col - ox) as f64 * self.z(), self.camera.1 + (row - oy) as f64 * self.z()))
    }

    /// The shape under a place on the diagram: the one drawn last, and a shape before the
    /// box around it — clicking a service inside a system means the service. Of the boxes
    /// there, the smallest: one grouping inside another is the one meant, whichever of the
    /// two was drawn first.
    fn element_at(&self, (x, y): (f64, f64)) -> Option<ElementId> {
        let mut under: Vec<&Element> =
            self.doc.elements_in_order().into_iter().filter(|e| self.doc.element_visible(e.id) && x >= e.x && x <= e.right() && y >= e.y && y <= e.bottom()).collect();
        under.reverse();
        under.iter().find(|e| !e.kind.is_composite()).or(under.iter().min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))).map(|e| e.id)
    }

    /// The grouping whose inside a place is: under it, with no shape of its own there, and
    /// below the two rows its kind and its name are written on — which, with its top edge,
    /// are what a grouping is taken hold of by. A grouping is mostly empty and holds most
    /// of a diagram: moved by a drag anywhere in it, it went — and everything in it — on
    /// any drag that missed a shape, and the canvas inside it could not be dragged at all.
    fn ground_at(&self, at: (f64, f64)) -> Option<ElementId> {
        let id = self.element_at(at)?;
        let e = self.doc.element(id)?;
        (e.kind.is_composite() && at.1 > e.y + 1.0).then_some(id)
    }

    /// The shape a press on the diagram means: the one under it — but not a grouping where
    /// a line runs, which is the line's. A grouping is the ground its things and their
    /// lines are drawn on, and every line inside one is over it its whole length: asked
    /// for the shape first, a line in a network could not be clicked at all.
    fn shape_at(&self, at: (f64, f64)) -> Option<ElementId> {
        let id = self.element_at(at)?;
        let ground = self.doc.element(id).is_some_and(|e| e.kind.is_composite());
        (!(ground && self.relation_at(at).is_some())).then_some(id)
    }

    /// The arrows a hovered shape wears, one off the middle of each side: which handle
    /// each stands for, the cell it is drawn in, and its glyph. Clear of the outline by a
    /// cell, and of the row under the shape where its references are written.
    fn hover_arrows(&self, id: ElementId) -> Vec<(usize, (f64, f64), &'static str)> {
        let Some(e) = self.doc.element(id) else { return Vec::new() };
        let (cx, cy) = (e.x + (e.w / 2.0).floor(), e.y + (e.h / 2.0).floor());
        // Under the rows its references are written on, however many those are.
        let chips = self.chips();
        let mine: Vec<&canvas::Chip> = chips.iter().filter(|c| c.on == id).collect();
        let below = 1.0 + canvas::chip_rows(e, &mine) as f64;
        vec![(1, (cx, e.y - 1.0), "▲"), (3, (e.right() + 2.0, cy), "▶"), (5, (cx, e.bottom() + below), "▼"), (7, (e.x - 2.0, cy), "◀")]
    }

    /// The reference written at a place on the diagram: whose it is, and which of its
    /// references — counting from one, as `gr` counts them. Asked of where the canvas wrote
    /// them, so a click lands on what is seen.
    fn chip_at(&self, at: (f64, f64)) -> Option<(ElementId, usize)> {
        self.chip_written_at(at).map(|(id, nth, _)| (id, nth))
    }

    /// The same, with where it is written: the one search a click and the pointer resting
    /// both make, so what lights under the pointer is what a click there follows.
    fn chip_written_at(&self, at: (f64, f64)) -> Option<(ElementId, usize, canvas::Placed)> {
        let chips = self.chips();
        for e in self.doc.elements_in_order().into_iter().filter(|e| !e.refs.is_empty() && self.doc.element_visible(e.id)) {
            let mine: Vec<&canvas::Chip> = chips.iter().filter(|c| c.on == e.id).collect();
            let mut placed = canvas::place_chips(e, &mine);
            if let Some(nth) = placed.iter().position(|p| p.holds(at)) {
                return Some((e.id, nth + 1, placed.swap_remove(nth)));
            }
        }
        None
    }

    /// The words under the pointer that a click would follow or open — a reference written
    /// under a shape, or a shape's schema marker — as the place on the diagram they start at
    /// and how many cells they run. `None` whenever a click there would not be the
    /// diagram's, so nothing lights that would not answer.
    fn pointed_words(&self) -> Option<((f64, f64), usize)> {
        if self.mode() != Mode::Normal || self.modal() || self.drag.is_some() {
            return None;
        }
        let (col, row) = self.pointer?;
        let at = self.world_at(col, row)?;
        // In the order a click asks: the schema's marker, then a reference.
        if let Some(e) = self.schema_chip_at(at).and_then(|id| self.doc.element(id)) {
            let text = canvas::schema_chip(e, self.props.as_ref().is_some_and(|p| p.target == e.id))?;
            return Some(((e.x + 1.0, canvas::schema_row(e)), text.chars().count()));
        }
        self.chip_written_at(at).map(|(_, _, p)| ((p.x, p.y), p.text.chars().count()))
    }

    /// The shape whose schema marker is at a place on the diagram.
    fn schema_chip_at(&self, at: (f64, f64)) -> Option<ElementId> {
        self.doc.elements_in_order().into_iter().filter(|e| self.doc.element_visible(e.id)).find_map(|e| {
            let open = self.props.as_ref().is_some_and(|p| p.target == e.id);
            let text = canvas::schema_chip(e, open)?;
            (at.1 == canvas::schema_row(e) && at.0 >= e.x + 1.0 && at.0 < e.x + 1.0 + text.chars().count() as f64).then_some(e.id)
        })
    }

    /// The middle of each of a shape's sides, as the handle it is and the cell it is in.
    /// A line attached in one of those cells is held by the handle, so that it stays in
    /// the middle of its side however the shape is resized, and the keys that work a
    /// handle from inside a shape work it. The corners are handles too, but a corner is
    /// what a drag resizes by.
    fn ports(e: &Element) -> [(usize, (f64, f64)); 4] {
        let hs = e.handles();
        [1, 3, 5, 7].map(|h| (h, Self::cell_of(hs[h])))
    }

    /// The cell of the diagram a place is drawn in, by the ink in use: the lines ink draws
    /// a place in the cell it is nearest, the braille ink in the cell it is inside — half a
    /// cell's difference, and the whole of the difference between a line's end being under
    /// the pointer and being beside it. Everything that asks what cell a place on an
    /// outline is in — a press, the mark, a handle's cell — asks here.
    fn cell_of(p: (f64, f64)) -> (f64, f64) {
        match wire::ink() {
            wire::Ink::Lines => (p.0.round(), p.1.round()),
            wire::Ink::Braille => (p.0.floor(), p.1.floor()),
        }
    }

    /// The place a cell of the diagram stands for — the one place in it that [`App::cell_of`]
    /// gives that cell back for whichever way a line then runs: the pointer, as a place.
    fn middle_of(at: (f64, f64)) -> (f64, f64) {
        match wire::ink() {
            wire::Ink::Lines => at,
            wire::Ink::Braille => (at.0 + 0.5, at.1 + 0.5),
        }
    }

    /// The port that holds a line at `p`, a place on `e`'s outline: the handle whose cell it
    /// is in, or else the place itself.
    fn port_for(e: &Element, p: (f64, f64)) -> Port {
        match Self::ports(e).into_iter().find(|(_, c)| *c == Self::cell_of(p)) {
            Some((h, _)) => Port::Handle(h as u8),
            None => e.port_at(p),
        }
    }

    /// Of some places on an outline, the one nearest the middle of a cell of the diagram —
    /// measured as the eye sees it, a cell being twice as tall as it is wide.
    fn nearest_to_cell(places: impl Iterator<Item = (f64, f64)>, at: (f64, f64)) -> Option<(f64, f64)> {
        let mid = Self::middle_of(at);
        let far = |p: &(f64, f64)| (p.0 - mid.0).powi(2) + ((p.1 - mid.1) * 2.0).powi(2);
        places.min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The place on `e`'s outline nearest a cell of the diagram, and the port that holds a
    /// line there. Where a line pulled to a shape lands, and where an end dragged about its
    /// own shape goes: anywhere on the outline, whichever part of it the pointer is nearest.
    fn port_near(&self, e: &Element, at: (f64, f64)) -> Option<((f64, f64), Port)> {
        let p = Self::nearest_to_cell(crate::shapes::rim(&self.doc.metadata.page, e).into_iter(), at)?;
        Some((p, Self::port_for(e, p)))
    }

    /// The outline of a shape at a place on the diagram — the cell the outline passes
    /// through, and no other — as the shape and the port that holds a line there. Never a
    /// box around things: it takes no lines.
    fn edge_at(&self, at: (f64, f64)) -> Option<(ElementId, Port)> {
        let e = self.element_at(at).and_then(|id| self.doc.element(id)).filter(|e| !e.kind.is_composite())?;
        let here = |p: &(f64, f64)| Self::cell_of(*p) == at;
        let p = Self::nearest_to_cell(crate::shapes::rim(&self.doc.metadata.page, e).into_iter().filter(here), at)?;
        Some((e.id, Self::port_for(e, p)))
    }

    /// The line the mouse is pulling out of a shape, as the places it passes through — the
    /// line that would be made if the button came up now, so that what is in the hand on
    /// the way across is what is on the diagram after. `None` unless one is being pulled.
    ///
    /// From where it was pressed, for a line pulled from the outline, or from wherever the
    /// shape's edge faces where it is going, for one pulled from an arrow. To where it would
    /// land on the shape it is over — [`App::port_near`], the same answer the drop takes —
    /// or, over nothing, to the pointer. A line pulled from the outline is drawn at right
    /// angles, as it is made ([`App::apply_relpick`]); one pulled from an arrow is the kind's
    /// own line, which is straight.
    fn pulled_route(&self) -> Option<Vec<(f64, f64)>> {
        let Some(Drag::Arrow { from, moved: true, to, anchored, .. }) = self.drag else { return None };
        let a = self.doc.element(from)?;
        let onto = self.cursor.filter(|id| *id != from).and_then(|id| self.doc.element(id));
        let pointer = Self::middle_of(to);
        let p1 = match anchored {
            Some(port) => a.port_point(port),
            None => crate::shapes::edge_point(a.x, a.y, a.w, a.h, onto.map_or(pointer, |b| b.center())),
        };
        let p2 = match (onto, anchored) {
            (Some(b), Some(_)) => b.port_point(self.port_near(b, to)?.1),
            (Some(b), None) => crate::shapes::edge_point(b.x, b.y, b.w, b.h, a.center()),
            (None, _) => pointer,
        };
        let route = if anchored.is_some() { crate::ontology::Route::Orthogonal } else { crate::ontology::Route::Straight };
        Some(self.doc.lead(Some(a), p1, onto, p2, route, None))
    }

    /// Where a press takes hold of a line to pull: anywhere on a shape's outline but its
    /// corners, which are what a drag resizes by. The one place that is decided — the
    /// press asks it, and so does the mark under the pointer that says a press would.
    fn pull_at(&self, at: (f64, f64)) -> Option<(ElementId, Port)> {
        self.edge_at(at).filter(|(id, _)| self.corner_at(*id, at).is_none())
    }

    /// The end of the focused line at a place on the diagram — within a cell or so of where
    /// it meets its shape — as the line and whether it is its tail. Only the line the
    /// cursor is on: on any other, that spot is the shape's, or a connection point to pull
    /// a new line from, and which was meant could not be told.
    fn end_at(&self, at: (f64, f64)) -> Option<(RelationId, bool)> {
        let rel = self.focused_relation()?;
        let (tail, head) = self.doc.end_points(self.doc.relation(rel)?)?;
        let far = |p: (f64, f64)| ((p.0 - at.0).abs(), (p.1 - at.1).abs());
        let near = |p: (f64, f64)| far(p).0 <= GRAB && far(p).1 <= 1.0;
        let score = |p: (f64, f64)| far(p).0 + far(p).1 * 2.0;
        match (near(tail), near(head)) {
            (true, true) => Some((rel, score(tail) <= score(head))),
            (true, false) => Some((rel, true)),
            (false, true) => Some((rel, false)),
            (false, false) => None,
        }
    }

    /// The hovered shape's arrow at a place on the diagram — the cell it is in, or the one
    /// either side of it: an arrow is one cell, and a pointer is not that exact.
    fn arrow_at(&self, at: (f64, f64)) -> Option<(ElementId, usize)> {
        let id = self.hover?;
        self.hover_arrows(id).into_iter().find(|(_, c, _)| (c.0 - at.0).abs() <= 1.0 && c.1 == at.1).map(|(dir, ..)| (id, dir))
    }

    /// What the pointer is resting on that a click would take, in whichever dialog has the
    /// mouse — the dialogs asked in the order [`App::on_mouse`] gives it to them, so the
    /// tint is never on something a click would not reach. `None` on the diagram: a shape
    /// under the pointer wears its arrows instead.
    ///
    /// The context menu is not here: there the pointer moves the selection itself.
    fn pointed(&self) -> Option<Rect> {
        let (col, row) = self.pointer?;
        if self.loading {
            return None;
        }
        if self.confirm.is_some() {
            return self.asking.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(st) = &self.start {
            return st.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(p) = &self.palette {
            return p.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(p) = &self.issues {
            return p.hovered(col, row).map(|(r, _)| r);
        }
        if self.ctx.is_some() {
            return None;
        }
        if let Some(p) = &self.prefs {
            return p.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(st) = &self.importdlg {
            return st.hovered(col, row).map(|(r, _)| r);
        }
        // The resolver has no rows to take a click: its answers are keys.
        if self.conflictpick.is_some() {
            return None;
        }
        if let Some(st) = &self.expandpick {
            return st.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(st) = &self.tree {
            return st.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(st) = &self.grep {
            return st.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(p) = &self.relpick {
            return p.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(p) = &self.tabpick {
            return p.hovered(col, row).map(|(r, _)| r);
        }
        if let Some(d) = &self.planesdlg {
            // Its rows are tinted as any dialog's are; its buttons answer for themselves.
            return d.hovered(col, row).filter(|(_, hit)| !d.typing && !hit.is_button()).map(|(r, _)| r);
        }
        if let Some(st) = &self.workbench {
            // Its edge, which a drag moves: the whole of it, so it shows where to take hold.
            if let Some(grip) = self.bench_grip().filter(|g| self.bench_sizing || g.contains((col, row).into())) {
                return Some(grip);
            }
            // Whatever `workbench_mouse` leaves to the keyboard is not a click's to take.
            let live = st.editing.is_none() && self.confirm.is_none();
            let row = st.hovered(col, row).filter(|_| live).map(|(r, _)| r);
            // Left for the diagram, only its own rows are its: the dialogs after it are
            // the diagram's, and are asked.
            if row.is_some() || !st.blurred {
                return row;
            }
        }
        if let Some(st) = &self.props {
            // A row being typed is the keyboard's: a click does nothing there.
            return st.hovered(col, row).filter(|_| st.editing.is_none()).map(|(r, _)| r);
        }
        if let Some(pk) = &self.colour {
            return pk.hovered(col, row).map(|(r, _)| r);
        }
        self.sheet.as_ref().and_then(|sh| sh.hovered(col, row)).map(|(r, _)| r)
    }

    /// The pointer moved with no button down: which shape it is over. A shape stays hovered
    /// while the pointer is within reach of its arrows, or there would be no getting to
    /// them — they are outside it. A box around things is never hovered: it takes no lines.
    fn hovered(&mut self, at: Option<(f64, f64)>) {
        let Some(at) = at else {
            self.hover = None;
            return;
        };
        let within_reach = |id: &ElementId| {
            self.doc.element(*id).is_some_and(|e| at.0 >= e.x - 3.0 && at.0 <= e.right() + 3.0 && at.1 >= e.y - 2.0 && at.1 <= e.bottom() + 3.0)
        };
        let over = self.element_at(at).filter(|id| self.doc.element(*id).is_some_and(|e| !e.kind.is_composite()));
        self.hover = over.or(self.hover.filter(within_reach));
    }

    /// The left button came up: whatever the mouse had hold of is let go.
    fn released(&mut self, at: Option<(f64, f64)>) {
        let (from, dir, moved, anchored) = match self.drag.take() {
            Some(Drag::Arrow { from, dir, moved, anchored, .. }) => (from, dir, moved, anchored),
            // The canvas, pressed and let go without moving: a click on nothing. The
            // cursor comes off everything, and every shape is its own colour again; where
            // it was is kept for the keyboard to come back to.
            Some(Drag::Canvas { moved: false, over: false, .. }) => {
                // While picking, a click on nothing also stops the picking — `esc`, by that
                // key's path — so that nothing is left picked with no cursor to say so.
                if self.visual {
                    self.tap(KeyCode::Esc);
                }
                if let Some(was) = self.cursor.take() {
                    self.rested = Some(was);
                    self.focus = 0;
                }
                return;
            }
            Some(Drag::Band { from, to, moved: true }) => return self.pick_within(from, to),
            // A box that was never pulled out, begun inside a grouping: ctrl+click on it.
            Some(Drag::Band { from, moved: false, .. }) => {
                if let Some(id) = self.ground_at(from) {
                    self.pick_by_click(id);
                }
                return;
            }
            _ => return,
        };
        // Pressed and let go on the outline: a click on the shape, which the press already
        // stood on.
        if !moved && anchored.is_some() {
            return;
        }
        if !moved {
            // Pressed and let go on the arrow: a new shape that way, already related. It is
            // `o` out of that side, and is refused where `o` is.
            match keymap::COMMANDS.iter().find(|c| c.keys == "o").map(|c| (c.avail)(&self.whereami())) {
                Some(Avail::No(why)) => self.say(why, Tone::Bad),
                _ => self.open_off(Some(dir)),
            }
            return;
        }
        // Dragged: dropped on another shape it is a relation between the two — the same
        // drop `enter` makes, so the picker asks which kind. Dropped anywhere else, let go.
        let onto = at.and_then(|at| self.element_at(at)).filter(|id| *id != from && self.cursor == Some(*id));
        match onto {
            Some(to) => {
                // Pulled from a place on the outline, the line is attached there and at the
                // place on this shape's outline nearest where it was dropped — said before
                // the drop, for whichever path makes the line.
                if let Some(tail) = anchored {
                    self.pending_ends = at.and_then(|at| self.port_near(self.doc.element(to)?, at)).map(|(_, head)| (tail, head));
                }
                self.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                // Nothing asked and nothing made: nothing is left waiting for a line.
                if self.relpick.is_none() {
                    self.pending_ends = None;
                }
            }
            None => {
                self.holding = None;
                self.set_cursor(from);
            }
        }
    }

    /// Raise the context menu for whatever the cursor is on — a shape, or a line — at a
    /// screen cell. What it lists is a few commands from the command table, each with
    /// whether the table allows it here; the menu itself decides nothing.
    fn open_ctx(&mut self, at: (u16, u16)) {
        let w = self.whereami();
        let on_line = self.focused_relation().and_then(|id| self.doc.relation(id));
        let (title, accent, wanted): (String, Color, Vec<(String, &str)>) = match (on_line, self.cursor_element()) {
            (Some(r), _) => (
                r.kind.name().to_string(),
                theme::t().structure,
                vec![
                    ("Properties…".into(), "c"),
                    ("Label".into(), "t"),
                    ("Change its kind…".into(), "r"),
                    ("Bend it".into(), "b"),
                    ("Reset its route".into(), "0"),
                    ("Straight / right-angled / curved".into(), "s"),
                    ("Remove".into(), "x"),
                ],
            ),
            (None, Some(e)) => {
                let mut v: Vec<(String, &str)> = vec![("Properties…".into(), "c"), ("Edit label".into(), "t"), ("New connected shape…".into(), "o")];
                // Only on a shape that has something to expand: an import or the workbench
                // put it here. On any other it would be a row that could never be picked.
                if w.can_expand {
                    v.push(("Expand: what it connects to…".into(), "e"));
                }
                if self.layers().0.len() > 1 {
                    v.push(("Refers to…".into(), "R"));
                    v.push(("Frame of this shape".into(), "gf"));
                }
                if e.takes_rows() {
                    let rows = e.rows_word();
                    v.push((format!("{}{}…", rows[..1].to_uppercase(), &rows[1..]), "P"));
                }
                v.extend([("Bring to front".into(), "g]"), ("Bring forward".into(), "]"), ("Send backward".into(), "["), ("Send to back".into(), "g["), ("Handles: resize, connect".into(), "i"), ("Copy".into(), "y"), ("Delete".into(), "d")]);
                (e.display(), theme::layer_color(e.kind.layer()), v)
            }
            (None, None) => return,
        };
        let entries = wanted
            .into_iter()
            .filter_map(|(label, keys)| {
                // A key can be several commands, one for each place it means something: the
                // one that is allowed here, or failing that the first, for its reason. By
                // its keys as the table writes them, prefix and all — `gf` is one command.
                // (Only those with no prefix were looked among once, and a `g` command
                // listed above was never on the menu.)
                let mut named = keymap::COMMANDS.iter().filter(|c| c.keys == keys);
                let first = named.next()?;
                let cmd = std::iter::once(first).chain(named).find(|c| (c.avail)(&w).ok()).unwrap_or(first);
                Some(ctxmenu::Entry { label, act: ctxmenu::Act::Table(cmd), avail: (cmd.avail)(&w) })
            })
            .collect();
        self.ctx = Some(ctxmenu::State::new(title, accent, at, entries));
    }

    /// The words of the app's menu bar, the header's first row: its name, and then a word
    /// for each of the menus the commands of the command line are filed in.
    fn bar_words() -> Vec<&'static str> {
        std::iter::once("shapes").chain(excmd::Menu::ALL.into_iter().map(|m| m.name())).collect()
    }

    /// The menu bar as it stands with nothing open: its words, none of them picked. Drawn
    /// along the header's first row every frame; the same thing, with a menu open under a
    /// word, is what `open_app_ctx` makes — so the bar closed and the bar open are one
    /// layout, and cannot come to sit a cell apart.
    fn closed_bar(at: (u16, u16)) -> ctxmenu::State {
        let entries = Self::bar_words().into_iter().map(|w| ctxmenu::Entry { label: w.into(), act: ctxmenu::Act::Menu(Vec::new()), avail: Avail::Yes }).collect();
        ctxmenu::State { across: true, dropped: true, sel: usize::MAX, ..ctxmenu::State::new(String::new(), theme::t().aqua, at, entries) }
    }

    /// Which word of the menu bar a press is on, if it is on one.
    fn bar_word(&self, m: &MouseEvent) -> Option<usize> {
        self.bar_at.borrow().iter().position(|r| m.row == r.y && m.column >= r.x && m.column < r.right())
    }

    /// One of the app's own menus, opened under its word on the menu bar — `word` counted
    /// along the bar, the app's name being the first. Under the name itself, what is
    /// reached for most — another workbench, saving everything, quitting — and under each
    /// of the others the commands of the command line filed in it (`excmd::Op::menu`,
    /// [`App::app_menu`]).
    fn open_app_ctx(&mut self, word: usize) {
        let ex = |(label, shown, line, run): (&str, &str, &str, bool)| ctxmenu::Entry { label: label.into(), act: ctxmenu::Act::Ex { shown: shown.into(), line: line.into(), run }, avail: Avail::Yes };
        let own: Vec<ctxmenu::Entry> = [("Open workbench…", ":wb", "workbench ", false), ("Save all", ":wa", "wall", true), ("Save all and quit", ":wqa", "wqall", true), ("Quit", ":q", "q", true)].into_iter().map(ex).collect();
        let menu = |label: &str, entries| ctxmenu::Entry { label: label.into(), act: ctxmenu::Act::Menu(entries), avail: Avail::Yes };
        let entries = std::iter::once(menu("shapes", own)).chain(excmd::Menu::ALL.into_iter().map(|m| menu(m.name(), Self::app_menu(m)))).collect();
        // The bar itself, where the header draws it, with the word clicked picked and its
        // menu open under it.
        let brand = self.brand_at.get();
        let mut bar = ctxmenu::State { across: true, dropped: true, ..ctxmenu::State::new(String::new(), theme::t().aqua, (brand.x, brand.y), entries) };
        bar.sel = word.min(bar.entries.len() - 1);
        bar.open();
        self.ctx = Some(bar);
    }

    /// The entries of one of the app's menus: the commands filed under it.
    ///
    /// Nothing here is the menu's own. Which commands, and what each is called in a word
    /// or a few, are the command table's (`excmd::Op::menu`, `Op::label`). One that takes
    /// a word from a short list — on or off, a theme, a layer — is a menu of those words;
    /// one that does something as it stands is run; one that wants something typed after
    /// it is put on the command line to be finished, and says so with `…`.
    fn app_menu(within: excmd::Menu) -> Vec<ctxmenu::Entry> {
        let ex = |label: String, shown: String, line: String, run: bool| ctxmenu::Entry { label, act: ctxmenu::Act::Ex { shown, line, run }, avail: Avail::Yes };
        excmd::COMMANDS
            .iter()
            .filter(|c| c.op.menu().0 == within)
            .map(|cmd| {
                let (label, words) = (cmd.op.label(), cmd.words());
                match (words.is_empty(), cmd.op.menu().1) {
                    (false, _) => ctxmenu::Entry {
                        label: label.into(),
                        act: ctxmenu::Act::Menu(words.iter().map(|w| ex((*w).into(), format!(":{} {w}", cmd.name), format!("{} {w}", cmd.name), true)).collect()),
                        avail: Avail::Yes,
                    },
                    (true, true) => ex(label.into(), format!(":{}", cmd.name), cmd.name.into(), true),
                    (true, false) => ex(format!("{label}…"), format!(":{}", cmd.name), format!("{} ", cmd.name), false),
                }
            })
            .collect()
    }

    /// The menu a right click raises on the empty canvas: add a shape at the place clicked,
    /// or render what is drawn — this layer, the planes of all of them, or the planes of
    /// some. Commands of the command table, and one of the command line; the place goes
    /// with the menu, for the palette "add" opens.
    fn open_canvas_ctx(&mut self, place: (f64, f64), at: (u16, u16)) {
        let w = self.whereami();
        let entries: Vec<ctxmenu::Entry> = [("Add a shape here…", "a"), ("Render a preview", "V"), ("Render the planes", "gV"), ("Export planes…", "gx")]
            .into_iter()
            .filter_map(|(label, keys)| {
                let cmd = keymap::COMMANDS.iter().find(|c| c.keys == keys)?;
                Some(ctxmenu::Entry { label: label.into(), act: ctxmenu::Act::Table(cmd), avail: (cmd.avail)(&w) })
            })
            .collect();
        self.ctx = Some(ctxmenu::State { place: Some(place), ..ctxmenu::State::new("diagram".into(), theme::t().ink, at, entries) }.fitted());
    }

    /// The context menu for the tab on screen, raised by a right click on its name in the
    /// header. Like the one for a shape, it lists commands from the command table and
    /// decides nothing itself.
    fn open_tab_ctx(&mut self, at: (u16, u16)) {
        let w = self.whereami();
        let entries = [("Rename…", "gn"), ("Close", "gc")]
            .into_iter()
            .filter_map(|(label, keys)| {
                let cmd = keymap::COMMANDS.iter().find(|c| c.keys == keys)?;
                Some(ctxmenu::Entry { label: label.into(), act: ctxmenu::Act::Table(cmd), avail: (cmd.avail)(&w) })
            })
            .collect();
        self.ctx = Some(ctxmenu::State::new(self.tab_name().to_string(), theme::t().ink, at, entries));
    }

    /// Choose the menu's entry `at`: by `enter`'s own path, as if the cursor had been put
    /// there — it is run and the menu goes, or, if it is a menu itself, it opens.
    fn run_ctx(&mut self, at: usize) {
        let Some(menu) = &mut self.ctx else { return };
        menu.sub = None;
        menu.sel = at.min(menu.entries.len().saturating_sub(1));
        self.ctx_enter();
    }

    /// `enter` on whatever is picked in the innermost menu that is open: a menu opens
    /// beside its entry and the rest stay; anything else is done, and every menu goes.
    fn ctx_enter(&mut self) {
        let Some(menu) = &mut self.ctx else { return };
        let inner = menu.deepest();
        let Some(entry) = inner.entries.get(inner.sel).cloned() else { return };
        if matches!(entry.act, ctxmenu::Act::Menu(_)) {
            return inner.open();
        }
        self.run_entry(entry);
    }

    /// Do what an entry says, and close the menus: a command of the command table by its
    /// own keys, through the dispatcher, the way `?` runs one; a command of the command
    /// line run, or put on the line to be finished; a key of the workbench's panel, sent
    /// to it.
    fn run_entry(&mut self, e: ctxmenu::Entry) {
        // A place the menu was raised at is for what it raises next, and nothing after.
        let place = self.ctx.take().and_then(|menu| menu.place);
        match (e.act, e.avail) {
            (ctxmenu::Act::Table(cmd), avail) => self.run_cmd(cmd, avail),
            (ctxmenu::Act::Ex { .. }, Avail::No(why)) => self.say(why, Tone::Bad),
            (ctxmenu::Act::Ex { line, run: true, .. }, _) => self.run_excmd(line),
            (ctxmenu::Act::Ex { line, run: false, .. }, _) => {
                let mut cl = cmdline::State::new(':');
                cl.buf = line;
                self.cmdline = Some(cl);
            }
            (ctxmenu::Act::Menu(_), _) => {}
            (ctxmenu::Act::Bench { .. }, Avail::No(why)) => self.say(why, Tone::Bad),
            (ctxmenu::Act::Bench { key, .. }, Avail::Yes) => self.workbench_key(KeyEvent::new(key, KeyModifiers::NONE)),
        }
        if self.palette.is_some() {
            self.add_at = place;
        }
    }

    /// The menu's keys, which are the innermost open menu's: j and k walk it, enter or →
    /// opens the menu an entry is — enter does anything else that is picked — and ← closes
    /// it, back to the entry it hangs from. Esc closes one menu at a time, and then all.
    fn ctx_key(&mut self, k: KeyEvent) {
        let Some(menu) = &mut self.ctx else { return };
        // On a bar the menu under a word is not "within" anything to step back out of: ←
        // and → there go along the bar, as they do in any program's menus — → only when
        // the entry it is on is not a menu to open — and esc closes the lot.
        let nested = if menu.across { menu.depth() > 1 } else { menu.sub.is_some() };
        let on_menu = {
            let inner = menu.deepest();
            matches!(inner.entries.get(inner.sel).map(|e| &e.act), Some(ctxmenu::Act::Menu(_)))
        };
        match k.code {
            KeyCode::Left | KeyCode::Char('h') if menu.across && !nested => menu.step(-1),
            KeyCode::Right | KeyCode::Char('l') if menu.across && !nested && (!on_menu || menu.sub.is_none()) => menu.step(1),
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Left | KeyCode::Char('h') if nested => {
                menu.close_deepest();
            }
            KeyCode::Esc | KeyCode::Char('q') => self.ctx = None,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => menu.deepest().move_by(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => menu.deepest().move_by(-1),
            KeyCode::Enter | KeyCode::Char(' ') => self.ctx_enter(),
            KeyCode::Right | KeyCode::Char('l') => {
                let inner = menu.deepest();
                if matches!(inner.entries.get(inner.sel).map(|e| &e.act), Some(ctxmenu::Act::Menu(_))) {
                    inner.open();
                }
            }
            // An entry's own key does it too: the menu shows the keys so they can be used.
            _ if !nested && !menu.across => {
                if let Some(at) = menu.entries.iter().position(|e| match &e.act {
                    ctxmenu::Act::Table(cmd) => cmd.on.iter().any(|s| s.matches(&k)),
                    ctxmenu::Act::Bench { key, .. } => *key == k.code && !k.modifiers.contains(KeyModifiers::CONTROL),
                    ctxmenu::Act::Ex { .. } | ctxmenu::Act::Menu(_) => false,
                }) {
                    self.run_ctx(at);
                }
            }
            _ => {}
        }
    }

    /// The corner of a shape at a place on the diagram, as its handle — the corner cell
    /// itself, or the one beside it along the top or bottom edge.
    fn corner_at(&self, id: ElementId, at: (f64, f64)) -> Option<usize> {
        let e = self.doc.element(id)?;
        let hs = e.handles();
        [0usize, 2, 4, 6].into_iter().find(|h| (hs[*h].0 - at.0).abs() <= 1.0 && hs[*h].1 == at.1)
    }

    /// The line under a place on the diagram, and which of its legs: the nearest within a
    /// cell or so, measured in what the eye sees — a cell is twice as tall as it is wide.
    fn relation_at(&self, (x, y): (f64, f64)) -> Option<(RelationId, usize)> {
        let off = |a: (f64, f64), b: (f64, f64)| {
            let (ax, ay, bx, by, px, py) = (a.0, a.1 * 2.0, b.0, b.1 * 2.0, x, y * 2.0);
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = dx * dx + dy * dy;
            let t = if len2 < f64::EPSILON { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) };
            ((px - ax - dx * t).powi(2) + (py - ay - dy * t).powi(2)).sqrt()
        };
        let mut best: Option<(f64, RelationId, usize)> = None;
        for r in self.doc.relations.iter().filter(|r| self.doc.relation_visible(r.id)) {
            let Some(route) = self.doc.route(r) else { continue };
            for (leg, w) in route.windows(2).enumerate() {
                let d = off(w[0], w[1]);
                if d <= GRAB && best.is_none_or(|(b, ..)| d < b) {
                    best = Some((d, r.id, leg));
                }
            }
        }
        best.map(|(_, id, leg)| (id, leg))
    }

    /// Whether a place on the diagram is on the words written at a node of a line, `width`
    /// cells of them, where `canvas::line_label_at` puts them.
    fn on_line_label(&self, rel: RelationId, node: Node, width: f64, at: (f64, f64)) -> bool {
        let Some(p) = self.doc.relation(rel).and_then(|r| self.doc.label_point(r, node)) else { return false };
        let (x, y) = canvas::line_label_at(p, width);
        at.0 >= x - 0.5 && at.0 <= x + width + 0.5 && (at.1 - y).abs() <= 1.0
    }

    /// The line label under a place on the diagram: the one drawn last, as the eye has it.
    fn line_label_at(&self, at: (f64, f64)) -> Option<(RelationId, Node)> {
        self.doc.relations_in_order().into_iter().rev().filter(|r| self.doc.relation_visible(r.id)).find_map(|r| {
            Node::ALL.into_iter().find(|&node| {
                // As wide as it is written, which for a long one is not as long as it is.
                self.doc.caption(r, node).filter(|t| !t.is_empty()).is_some_and(|t| self.on_line_label(r.id, node, canvas::abbreviated(&t).chars().count() as f64, at))
            }).map(|node| (r.id, node))
        })
    }

    /// The label the screen has cut short that is to be shown whole: the one the pointer is
    /// resting on, or else the one at the node the cursor is on. With where its words start
    /// on the diagram, and all of them. `None` while something else has the screen.
    fn peeked_label(&self) -> Option<((f64, f64), String)> {
        if self.modal() || self.insert.is_some() || self.drag.is_some() {
            return None;
        }
        // On the words themselves — the cells they are written in, and no row either side.
        // Taking hold of a label to drag it is forgiving by a row, since a hand is not
        // exact; a look that came up from the row above or below the words came up for
        // something the pointer was not on.
        let pointed = self.pointer.and_then(|(col, row)| self.world_at(col, row)).and_then(|at| self.line_label_at(at)).filter(|(rel, node)| {
            let (Some((col, row)), Some(r)) = (self.pointer, self.doc.relation(*rel)) else { return false };
            let Some(at) = self.world_at(col, row) else { return false };
            let (Some(text), Some(p)) = (self.doc.caption(r, *node), self.doc.label_point(r, *node)) else { return false };
            let width = canvas::abbreviated(&text).chars().count() as f64;
            let (x, y) = canvas::line_label_at(p, width);
            // Where the canvas writes them: each rounded to a cell from the view's corner.
            let (x, y) = ((x - self.camera.0).round() + self.camera.0, (y - self.camera.1).round() + self.camera.1);
            at.1 == y && at.0 >= x && at.0 < x + width
        });
        let (rel, node) = pointed.or_else(|| self.focused_relation().map(|r| (r, self.node)))?;
        let r = self.doc.relation(rel)?;
        let text = self.doc.caption(r, node).filter(|t| t.chars().count() > canvas::LINE_LABEL)?;
        let at = canvas::line_label_at(self.doc.label_point(r, node)?, canvas::LINE_LABEL as f64);
        Some((at, text))
    }

    /// The whole of a label the screen has cut short, in a small panel under the words:
    /// wrapped, and kept on the screen. It is there while the pointer rests on the label or
    /// the cursor is on it, and gone when either moves off — a look, not a dialog.
    fn draw_peek(&self, f: &mut Frame, body: Rect) {
        const WIDTH: usize = 48;
        // Zoomed out no label of a line is written, so there is none to show the whole of.
        if self.zoom > 1 {
            return;
        }
        let Some(((x, y), text)) = self.peeked_label() else { return };
        let lines = chrome::wrap(&text, WIDTH.min((body.width as usize).saturating_sub(2)).max(8));
        let (w, h) = (lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u16 + 2, lines.len() as u16);
        if w > body.width || h + 1 > body.height {
            return;
        }
        let (col, row) = ((x - self.camera.0).round() + body.x as f64, (y - self.camera.1).round() + body.y as f64 + 1.0);
        let col = (col.max(body.x as f64) as u16).min(body.right() - w);
        // Under the words; over them when there is no room under.
        let row = row.max(body.y as f64) as u16;
        let row = if row + h > body.bottom() { row.saturating_sub(h + 1).max(body.y).min(body.bottom() - h) } else { row };
        let style = Style::new().fg(theme::t().ink).bg(theme::t().panel);
        for (i, line) in lines.iter().enumerate() {
            f.buffer_mut().set_string(col, row + i as u16, format!(" {line:<pad$} ", pad = w as usize - 2), style);
        }
    }

    /// A double click types the label of what the cursor is on: it is `t`, and is refused
    /// where `t` is — on a locked shape, say — with the same reason.
    fn type_label_by_click(&mut self) {
        self.drag = None;
        match keymap::COMMANDS.iter().find(|c| c.keys == "t").map(|c| (c.avail)(&self.whereami())) {
            Some(Avail::No(why)) => self.say(why, Tone::Bad),
            _ => self.on_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE)),
        }
    }

    /// The left button went down on a line: stand on it, and take hold of it by whatever
    /// is under the pointer — a bend, the middle leg of a right-angled line, or the line
    /// itself, where a bend will be made if the pointer then moves.
    fn grab_line(&mut self, rel: RelationId, leg: usize, at: (f64, f64)) {
        let Some(r) = self.doc.relation(rel).cloned() else { return };
        if self.cursor != Some(r.from) {
            self.push_jump();
        }
        self.set_cursor(r.from);
        self.focus = self.doc.incident(r.from).iter().position(|&x| x == rel).map_or(0, |i| i + 1);
        let near = |b: &(f64, f64)| (b.0 - at.0).abs() <= GRAB && (b.1 - at.1).abs() <= GRAB;
        let orthogonal = r.notation().route == crate::ontology::Route::Orthogonal;
        let legs = self.doc.route(&r).map_or(0, |p| p.len().saturating_sub(1));
        let grip = match r.bends.iter().position(near) {
            Some(i) => Grip::Bend(i),
            None if orthogonal && r.bends.is_empty() && legs == 3 && leg == 1 => Grip::Elbow,
            None => Grip::At((at.0.round(), at.1.round())),
        };
        self.drag = Some(Drag::Line { rel, grip, moved: false });
    }

    /// The pointer moved with the left button down. A whole drag — press to release — is
    /// one undo step, taken when the pointer first moves, so a click that goes nowhere
    /// changes nothing and leaves nothing to undo.
    fn dragged(&mut self, to: (f64, f64)) {
        match self.drag {
            Some(Drag::Shape { last, moved }) => {
                let (dx, dy) = ((to.0 - last.0).round(), (to.1 - last.1).round());
                if dx == 0.0 && dy == 0.0 {
                    return;
                }
                let ids: Vec<ElementId> = self.movable().into_iter().filter(|id| !self.doc.element_locked(*id)).collect();
                // The shape under the pointer is what is being dragged: if it is locked,
                // nothing goes — not even what is inside it.
                if ids.is_empty() || self.cursor.is_some_and(|id| self.doc.element_locked(id)) {
                    self.say(form::LOCKED, Tone::Bad);
                    self.drag = None;
                    return;
                }
                if !moved {
                    self.checkpoint();
                }
                self.shift(&ids, dx, dy);
                self.drag = Some(Drag::Shape { last: (last.0 + dx, last.1 + dy), moved: true });
            }
            // A line's label follows the pointer. `nudge_label` is the one place a label is
            // moved, from `T` or from here; a locked line's is refused as `T` refuses it.
            Some(Drag::Label { last, moved }) => {
                let (dx, dy) = (to.0 - last.0, to.1 - last.1);
                if dx == 0.0 && dy == 0.0 {
                    return;
                }
                if self.target().is_some_and(|t| form::locked(&self.doc, t)) {
                    self.say(form::LOCKED, Tone::Bad);
                    self.drag = None;
                    return;
                }
                if !moved {
                    self.checkpoint();
                }
                self.nudge_label(dx, dy);
                self.drag = Some(Drag::Label { last: to, moved: true });
            }
            // An arrow pulled off its shape is a relation in hand: it follows the pointer
            // from shape to shape, as it follows the cursor when `enter` took hold of it.
            Some(Drag::Arrow { from, dir, anchored, .. }) => {
                self.holding = Some(from);
                self.hover = None;
                let over = self.element_at(to).filter(|id| self.doc.element(*id).is_some_and(|e| !e.kind.is_composite()));
                self.set_cursor(over.unwrap_or(from));
                self.drag = Some(Drag::Arrow { from, dir, moved: true, to, anchored });
            }
            // A line's end goes to the place on its shape's outline nearest the pointer.
            // Nothing changes until that is another place than it has, so a press that
            // goes nowhere is no edit.
            Some(Drag::End { rel, from, moved, off }) => {
                let to = (to.0 - off.0, to.1 - off.1);
                if self.doc.relation_locked(rel) {
                    self.say(form::LOCKED, Tone::Bad);
                    self.drag = None;
                    return;
                }
                let Some(r) = self.doc.relation(rel) else { return };
                let (on, has) = if from { (r.from, r.from_port) } else { (r.to, r.to_port) };
                let Some((_, nearest)) = self.doc.element(on).and_then(|e| self.port_near(e, to)) else { return };
                if Some(nearest) == has {
                    return;
                }
                if !moved {
                    self.checkpoint();
                }
                if let Some(r) = self.doc.relation_mut(rel) {
                    if from { r.from_port = Some(nearest) } else { r.to_port = Some(nearest) }
                }
                self.drag = Some(Drag::End { rel, from, moved: true, off });
            }
            // A corner follows the pointer; the opposite corner stays. `drag_handle` is the
            // one place a handle is moved, from the keyboard or from here, and is where a
            // locked shape is refused and a shape stops shrinking at its smallest.
            Some(Drag::Corner { handle, last, moved }) => {
                let (dx, dy) = ((to.0 - last.0).round(), (to.1 - last.1).round());
                if dx == 0.0 && dy == 0.0 {
                    return;
                }
                if self.cursor.is_some_and(|id| self.doc.element_locked(id)) {
                    self.say(form::LOCKED, Tone::Bad);
                    self.drag = None;
                    return;
                }
                if !moved {
                    self.checkpoint();
                }
                self.drag_handle(handle, dx, dy);
                self.drag = Some(Drag::Corner { handle, last: (last.0 + dx, last.1 + dy), moved: true });
            }
            // The canvas is moved by `on_mouse` itself, in screen cells.
            Some(Drag::Canvas { .. }) => {}
            // The box's far corner is where the pointer is. Nothing is picked until it is
            // let go, so a box pulled out and thought better of changes nothing.
            Some(Drag::Band { from, moved, .. }) => self.drag = Some(Drag::Band { from, to, moved: moved || to != from }),
            Some(Drag::Line { rel, grip, moved }) => {
                if self.doc.relation_locked(rel) {
                    self.say(form::LOCKED, Tone::Bad);
                    self.drag = None;
                    return;
                }
                let to = (to.0.round(), to.1.round());
                if !moved {
                    if matches!(grip, Grip::At(from) if from == to) {
                        return;
                    }
                    self.checkpoint();
                }
                let grip = match grip {
                    // The line itself: a bend where it was pressed, and that is what is
                    // dragged from here on.
                    Grip::At(from) => match self.doc.add_bend(rel, from) {
                        Some(i) => Grip::Bend(i),
                        None => return,
                    },
                    g => g,
                };
                // The end beside the bend in hand comes along: let go of its port, it
                // leaves its shape level with the bend and slides along the edge as the
                // bend is dragged — so a leg pulled level with a shape runs straight out of
                // it, where an end held at the middle of a side would jog to get there.
                // Part of the drag's one undo step.
                if !moved && let Grip::Bend(i) = grip {
                    self.doc.loosen_ends_at(rel, i);
                }
                match grip {
                    Grip::Bend(i) => {
                        if let Some(b) = self.doc.relation_mut(rel).and_then(|r| r.bends.get_mut(i)) {
                            *b = to;
                        }
                    }
                    // Slide the middle leg to the pointer: the elbow is how far along the
                    // first leg the line turns, counted from its tail.
                    Grip::Elbow => {
                        if let Some(route) = self.doc.relation(rel).and_then(|r| self.doc.route(r))
                            && route.len() == 4
                        {
                            let (tail, head) = (route[0], route[3]);
                            let upright = (route[1].0 - route[2].0).abs() < 0.5;
                            let cells = if upright { (to.0 - tail.0) * (head.0 - tail.0).signum() } else { (to.1 - tail.1) * (head.1 - tail.1).signum() };
                            let _ = form::apply(&mut self.doc, Target::Relation(rel, Node::Centre), "elbow", &format!("{}", cells.round().max(1.0) as i64));
                        }
                    }
                    Grip::At(_) => {}
                }
                self.drag = Some(Drag::Line { rel, grip, moved: true });
            }
            None => {}
        }
    }

    /// Press a key for the mouse: by the key's own path, so the command table gates it and
    /// the dispatcher says the table's reason when it is refused. Whether it was allowed.
    /// A chord or a count half typed is dropped first: the mouse did not finish it.
    fn tap(&mut self, code: KeyCode) -> bool {
        let k = KeyEvent::new(code, KeyModifiers::NONE);
        self.pending_prefix = None;
        self.count = None;
        let allowed = keymap::resolve(&k, None, &self.whereami()) == Resolved::Allow;
        self.on_key(k);
        allowed
    }

    /// Ctrl+click on a shape: pick it, or put it back. It is `space` on that shape; with
    /// nothing being picked yet it is `v` first — on the shape the cursor was on, when it
    /// was on one, so that a shape clicked and then another ctrl+clicked are both picked,
    /// as a hand on a mouse expects.
    fn pick_by_click(&mut self, id: ElementId) {
        self.hover = None;
        if self.visual {
            self.set_cursor(id);
            self.tap(KeyCode::Char(' '));
            return;
        }
        let first = self.cursor.filter(|c| *c != id && self.focus == 0);
        if first.is_none() {
            self.push_jump();
            self.set_cursor(id);
        }
        if self.tap(KeyCode::Char('v')) && first.is_some() {
            self.set_cursor(id);
            self.tap(KeyCode::Char(' '));
        }
    }

    /// A box let go: every shape wholly inside it is picked, added to what is picked
    /// already. Each is picked as the keys pick it — the cursor on it, then `v` for the
    /// first of a set and `space` for the rest — so the table gates the box as it gates them.
    fn pick_within(&mut self, a: (f64, f64), b: (f64, f64)) {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let inside: Vec<ElementId> = self
            .doc
            .elements_in_order()
            .into_iter()
            .filter(|e| self.doc.element_visible(e.id) && e.x >= x0 && e.right() <= x1 && e.y >= y0 && e.bottom() <= y1)
            .map(|e| e.id)
            .filter(|id| !self.selection.contains(id))
            .collect();
        if inside.is_empty() {
            if !self.visual {
                self.say("no shape is inside the box — pull it right round a shape", Tone::Note);
            }
            return;
        }
        // The box was drawn on what is in view, and the view stays where it was: the
        // cursor going from shape to shape would otherwise pull it after a shape at the edge.
        let camera = self.camera;
        for id in inside {
            self.set_cursor(id);
            if !self.tap(KeyCode::Char(if self.visual { ' ' } else { 'v' })) {
                break;
            }
        }
        self.camera = camera;
    }

    /// The pointer moved with the left button down, on the diagram: the canvas in hand
    /// moves the view, and anything else in hand goes where the pointer is.
    fn pulled_to(&mut self, m: &MouseEvent) {
        // The canvas is dragged in screen cells: the place under the pointer is
        // the one thing that does not change while the view moves.
        if let Some(Drag::Canvas { last, moved, over }) = self.drag {
            let (dx, dy) = (m.column as f64 - last.0 as f64, m.row as f64 - last.1 as f64);
            if dx != 0.0 || dy != 0.0 {
                self.pan(-dx * self.z(), -dy * self.z());
                self.drag = Some(Drag::Canvas { last: (m.column, m.row), moved: true, over });
                // Said once, as the drag begins: where to take hold of the grouping instead.
                if over && !moved && self.zoom == 1 {
                    self.say("the view moves — drag a grouping by its name or its top edge; ctrl+drag boxes what is inside", Tone::Note);
                }
            }
        } else if let Some(to) = self.world_at(m.column, m.row) {
            self.dragged(to);
        }
    }

    /// The mouse on the diagram while shapes are being picked. A click stands on a shape,
    /// as hjkl does; ctrl+click picks it or puts it back; a picked shape dragged takes the
    /// picked set with it — one that is not picked moves nothing, since the set is what a
    /// move applies to here ([`App::movable`]) and it is not under the pointer. The empty
    /// canvas is dragged as ever, boxed with ctrl, and clicked to stop picking.
    fn picking_mouse(&mut self, m: &MouseEvent) {
        self.hover = None;
        let ctrl = m.modifiers.contains(KeyModifiers::CONTROL);
        match m.kind {
            MouseEventKind::Drag(MouseButton::Left) => self.pulled_to(m),
            MouseEventKind::Down(MouseButton::Left) => {
                self.drag = None;
                let Some(at) = self.world_at(m.column, m.row) else { return };
                match self.element_at(at) {
                    // Ctrl inside a grouping: a box begun there — or, let go where it was
                    // pressed, the grouping picked ([`App::released`]).
                    Some(_) if ctrl && self.ground_at(at).is_some() => self.drag = Some(Drag::Band { from: at, to: at, moved: false }),
                    Some(id) if ctrl => self.pick_by_click(id),
                    Some(id) => {
                        self.set_cursor(id);
                        if self.selection.contains(&id) {
                            self.drag = Some(Drag::Shape { last: at, moved: false });
                        }
                    }
                    None if ctrl => self.drag = Some(Drag::Band { from: at, to: at, moved: false }),
                    None => self.drag = Some(Drag::Canvas { last: (m.column, m.row), moved: false, over: false }),
                }
            }
            _ => {}
        }
    }

    /// Whether this press of the left button is the second of a double click: the same
    /// cell, or the one beside it, within [`DOUBLE_CLICK`] of the last. The terminal reports
    /// presses and nothing more, so a double click is something the app has to notice.
    fn double_click(&mut self, m: &MouseEvent) -> bool {
        let now = std::time::Instant::now();
        let double = self.last_click.is_some_and(|(at, col, row)| now.duration_since(at) <= DOUBLE_CLICK && row == m.row && col.abs_diff(m.column) <= 1);
        // A third press is the first of a new pair, not a second double.
        self.last_click = if double { None } else { Some((now, m.column, m.row)) };
        double
    }

    /// A click or a turn of the wheel. The app is a keyboard's, and the mouse is a courtesy:
    /// it does what a hand on a mouse expects and nothing a key does not already do.
    ///
    /// On the diagram a left click stands on the shape under it and a double click types
    /// its label (`t`); ctrl+click picks it and ctrl+drag on the empty canvas boxes some
    /// (`v` and `space`); a right click adds a shape there — it is `a`, with the place chosen —
    /// and the wheel moves the view a row a notch, as dragging the empty canvas moves it. While a label is being typed, a click anywhere off that shape
    /// finishes the typing, as `esc` does — so a shape just added can be left unnamed by
    /// clicking away. In the palette the wheel moves through the list, a click picks a row
    /// and a double click adds it, as `enter` does. In the start dialog a click picks a
    /// kind of diagram and a double click submits the form.
    ///
    /// Whatever a click does that a key does, it does by that key's own path: gated by the
    /// command table where the key is, and refused with the same reason.
    fn on_bench_button(&self, m: &MouseEvent) -> bool {
        self.bench_at.get().is_some_and(|r| m.row == r.y && m.column >= r.x && m.column < r.right())
    }


    pub fn on_mouse(&mut self, m: MouseEvent) {
        self.mouse_event(m);
        self.settle_zoom();
    }

    fn mouse_event(&mut self, m: MouseEvent) {
        self.pointer = Some((m.column, m.row));
        let left = m.kind == MouseEventKind::Down(MouseButton::Left);
        let double = left && self.double_click(&m);
        // A button of the planes exporter is done when the mouse's button comes up on it:
        // held until then, pushed in, so that it can be slid off and thought better of.
        if m.kind == MouseEventKind::Up(MouseButton::Left)
            && let Some(d) = &mut self.planesdlg
        {
            let outcome = d.release(m.column, m.row);
            return self.planes_decided(outcome);
        }
        // The workbench's edge let go: the width it was dragged to is kept.
        if m.kind == MouseEventKind::Up(MouseButton::Left) && self.bench_sizing {
            self.bench_sizing = false;
            return self.keep_bench_width();
        }
        // A diagram's row held in the workbench is let go first: it is the panel's, and
        // nothing on the diagram was in hand.
        if m.kind == MouseEventKind::Up(MouseButton::Left)
            && let Some((entry, _, moved)) = self.bench_drag.take()
        {
            return self.bench_released(entry, moved, &m);
        }
        // The button coming up lets go, wherever and whenever.
        if m.kind == MouseEventKind::Up(MouseButton::Left) {
            let at = self.world_at(m.column, m.row);
            self.released(at);
            return;
        }
        if self.loading {
            return;
        }
        // The manual owns the mouse as it owns the keyboard: the wheel scrolls it, a click
        // follows a link or presses a button of its title strip, and nothing reaches the
        // diagram it covers — which it used to, unseen, shapes moving under the page.
        if let Some(man) = &mut self.manual {
            if self.cmdline.is_some() {
                return;
            }
            match m.kind {
                MouseEventKind::ScrollDown => man.wheel(true),
                MouseEventKind::ScrollUp => man.wheel(false),
                MouseEventKind::Down(MouseButton::Left) if man.click(m.column, m.row) => self.manual = None,
                _ => {}
            }
            return;
        }
        // A question is over everything and has the mouse to itself: a click on an answer
        // is that answer, a click off it is no, and nothing under it is reached.
        if let Some(c) = self.confirm.clone() {
            if left && let Some(key) = self.asking.click(&self.question(&c), m.column, m.row) {
                self.confirm = None;
                self.answered(c, key);
            }
            return;
        }
        // Every dialog that keeps no area of its own — the start, the palette, the
        // references, the trace, the drawing layers, the command list, the export, the
        // import, a conflict, and the lists a pick is made from: a click off it backs out,
        // as esc does. The rest of what the mouse does in each is its own, below.
        // The legend is beside the add dialog, not under it, and a click on it is not a click
        // off the dialog: it turns the layer, and the dialog with it.
        if left
            && self.adding()
            && let Some(hit) = self.legend_hit(m.column, m.row)
        {
            return self.legend_while_adding(hit);
        }
        if left && self.plain_dialog() && self.off_dialog(&m) {
            return self.back_out();
        }
        if let Some(st) = &mut self.start {
            match m.kind {
                MouseEventKind::ScrollDown => st.scroll(true),
                MouseEventKind::ScrollUp => st.scroll(false),
                MouseEventKind::Down(MouseButton::Left) => {
                    let outcome = st.click(m.column, m.row, double);
                    self.start_decided(outcome);
                }
                _ => {}
            }
            return;
        }
        if let Some(p) = &mut self.palette {
            match m.kind {
                MouseEventKind::ScrollDown => p.scroll.wheel(true),
                MouseEventKind::ScrollUp => p.scroll.wheel(false),
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some(entry) = p.entry_at(m.column, m.row) {
                        p.sel = entry;
                        if double {
                            self.palette_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        // The planes exporter has the mouse while it is up: a click ticks a layer, turns
        // the format, starts the name, or presses a button; off the dialog, it closes.
        if let Some(d) = &mut self.planesdlg {
            match m.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    let outcome = d.press(m.column, m.row);
                    self.planes_decided(outcome);
                }
                MouseEventKind::ScrollDown => d.wheel(true),
                MouseEventKind::ScrollUp => d.wheel(false),
                _ => {}
            }
            return;
        }
        // The new-tab question has the mouse while it is up: a click on a tile selects that
        // kind — the tab is made by enter, which is where the name is asked for — and a
        // click off the panel backs out, as esc does.
        if let Some(p) = &mut self.tabpick {
            if let MouseEventKind::Down(MouseButton::Left) = m.kind {
                match p.hovered(m.column, m.row) {
                    Some((_, i)) => p.sel = i,
                    None if !p.contains(m.column, m.row) => self.tabpick_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
                    None => {}
                }
            }
            return;
        }
        // The relation picker has the mouse while it is up: the wheel moves through the
        // kinds, a click on one draws it — enter on that row, by enter's own path — and a
        // click off the panel backs out, as esc does. A heading is nothing to click.
        if let Some(p) = &mut self.relpick {
            match m.kind {
                MouseEventKind::ScrollDown => p.scroll.wheel(true),
                MouseEventKind::ScrollUp => p.scroll.wheel(false),
                MouseEventKind::Down(MouseButton::Left) => match p.hovered(m.column, m.row) {
                    Some((_, i)) => {
                        p.sel = i;
                        self.relpick_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                    }
                    None if !p.contains(m.column, m.row) => self.relpick_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
                    None => {}
                },
                _ => {}
            }
            return;
        }
        // The problems have the mouse while they are up: the wheel moves through them, a
        // click picks one — so its reason can be read — a double click goes to it, and a
        // click anywhere off the panel closes it.
        if let Some(p) = &mut self.issues {
            match m.kind {
                MouseEventKind::ScrollDown => p.scroll.wheel(true),
                MouseEventKind::ScrollUp => p.scroll.wheel(false),
                MouseEventKind::Down(MouseButton::Left) => match p.row_at(m.column, m.row) {
                    Some(i) => {
                        p.sel = i;
                        if double {
                            self.issues_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                        }
                    }
                    None if !p.contains(m.column, m.row) => self.issues = None,
                    None => {}
                },
                _ => {}
            }
            return;
        }
        // The context menu has the mouse while it is up: the pointer moving over it moves
        // the selection, a click on an entry does it, and a click anywhere else closes it.
        if let Some(menu) = &mut self.ctx {
            match m.kind {
                // Over an entry: it is picked, the menu that hung from the last one goes,
                // and one that hangs from this one opens — as a dropdown's do.
                MouseEventKind::Moved => {
                    menu.point(m.column, m.row, false);
                }
                // A click on the word of the bar whose menu is open closes it, as a click on
                // an open menu's name does anywhere.
                MouseEventKind::Down(MouseButton::Left) if menu.across && menu.sub.is_some() && menu.entry_at(m.column, m.row) == Some(menu.sel) => self.ctx = None,
                MouseEventKind::Down(MouseButton::Left) => match menu.point(m.column, m.row, true) {
                    ctxmenu::Point::Run(entry) => self.run_entry(entry),
                    ctxmenu::Point::Outside => self.ctx = None,
                    ctxmenu::Point::Inside => {}
                },
                MouseEventKind::Down(MouseButton::Right) => self.ctx = None,
                _ => {}
            }
            return;
        }
        // The workbenches dialog has the mouse while it is up: a click on a field puts the
        // keys there, one on its button sets the two, and a click off it closes it — unless
        // the run cannot go on without them.
        if let Some(p) = &mut self.prefs {
            if left {
                match p.hovered(m.column, m.row) {
                    Some((_, prefs::Hit::Field(i))) => p.sel = i,
                    Some((_, prefs::Hit::Save)) => self.submit_workbenches(),
                    None if !p.required && !p.contains(m.column, m.row) => self.prefs = None,
                    None => {}
                }
            }
            return;
        }
        // The import's browser is the start dialog's folder: the wheel walks it, a click
        // stands on a row and a double click is enter there.
        if let Some(st) = &mut self.importdlg {
            match m.kind {
                MouseEventKind::ScrollDown => st.folder.scroll(true),
                MouseEventKind::ScrollUp => st.folder.scroll(false),
                MouseEventKind::Down(MouseButton::Left) => {
                    let outcome = st.click(m.column, m.row, double);
                    self.import_decided(outcome);
                }
                _ => {}
            }
            return;
        }
        // A conflict is answered by a key, and nothing under it is clicked through to. A
        // click off it stops, as esc does: what is left is kept as it is drawn.
        if self.conflictpick.is_some() {
            return;
        }
        // The lists a pick is made from — what `e` offers, the model tree, a search's hits:
        // the wheel moves through the rows and a click on one is enter on it, by enter's own
        // path, as in the workbench they lie beside or over.
        if self.expandpick.is_some() || self.tree.is_some() || self.grep.is_some() {
            self.list_mouse(&m);
            return;
        }
        // The workbench has the mouse over its own column, always. Beside it, it depends:
        // not pinned, a click on the diagram hides it; pinned, the diagram is used as if
        // the panel were not there — clicked, dragged, its layers turned to — and the keys
        // go with the mouse, until the panel is clicked again.
        if self.workbench.is_some() {
            // Its own button in the header hides it again, as `W` does there — unless a
            // name or a search is being typed, where `W` is a letter and a click is nothing.
            let typing = self.workbench.as_ref().is_some_and(|st| st.editing.is_some() || (st.filtering && !st.blurred));
            // Its right edge in hand: the panel is as wide as where the pointer is, and
            // nothing else is the mouse's until it is let go.
            if self.bench_sizing {
                if m.kind == MouseEventKind::Drag(MouseButton::Left) {
                    let x = self.workbench_area.map_or(0, |a| a.x);
                    self.set_bench_width((m.column + 1).saturating_sub(x));
                }
                return;
            }
            // A press on the edge takes it in hand — not while a name or a search is being
            // typed, or a question is being asked, which are not walked away from.
            if left && !typing && self.confirm.is_none() && self.bench_grip().is_some_and(|g| g.contains((m.column, m.row).into())) {
                self.bench_sizing = true;
                self.hover = None;
                return;
            }
            if left && self.on_bench_button(&m) {
                if !typing && self.confirm.is_none() {
                    self.close_workbench();
                }
                return;
            }
            // And a word of the menu bar opens its menu, as it does with no panel up: the
            // header is above the panel and is nobody's but the app's. It used to fall
            // through to "a click beside the panel", which hid the panel or did nothing.
            // The same exception as the button's — a name half typed is not walked away from.
            if (left || m.kind == MouseEventKind::Down(MouseButton::Right))
                && let Some(word) = self.bar_word(&m)
            {
                if !typing && self.confirm.is_none() {
                    self.hover = None;
                    self.open_app_ctx(word);
                }
                return;
            }
            // A diagram's row in hand: it is being carried once the pointer is off the row
            // it was pressed on, and the row under the pointer is where it would land.
            if let Some((entry, from, moved)) = self.bench_drag.clone() {
                if m.kind == MouseEventKind::Drag(MouseButton::Left)
                    && let Some(st) = &mut self.workbench
                {
                    let over = st.row_at(m.column, m.row);
                    if moved || over != Some(from) {
                        st.grabbed = Some(entry.clone());
                        st.sel = over.unwrap_or(st.sel);
                        self.bench_drag = Some((entry, from, true));
                    }
                }
                return;
            }
            let (pinned, blurred) = self.workbench.as_ref().map_or((false, false), |st| (st.pinned, st.blurred));
            let naming = self.workbench.as_ref().is_some_and(|st| st.editing.is_some());
            let beside = self.workbench_area.is_none_or(|a| m.column < a.x || m.column >= a.right() || m.row < a.y || m.row >= a.bottom());
            let press = matches!(m.kind, MouseEventKind::Down(_));
            if !beside {
                // On the panel: a press takes the keys back, and is then the panel's own.
                if press && let Some(st) = &mut self.workbench {
                    st.blurred = false;
                }
                self.hover = None;
                self.workbench_mouse(&m, double);
                return;
            }
            // A name half typed or a question being asked is not walked away from.
            if !blurred && (naming || self.confirm.is_some()) {
                return;
            }
            if !pinned {
                // It was raised to fetch something, and going back to the diagram says
                // that is done. The click is spent on that — nothing under it is selected
                // by surprise.
                if left && self.world_at(m.column, m.row).is_some() {
                    self.close_workbench();
                }
                return;
            }
            // Pinned: a press beside it hands the keys to the diagram, and whatever the
            // mouse did is the diagram's to answer, below. Until one, the panel keeps the
            // keys and the pointer passing over the diagram lights nothing.
            if !blurred {
                if !press {
                    return;
                }
                if let Some(st) = &mut self.workbench {
                    st.blurred = true;
                }
            }
        }
        // A shape's schema has the mouse while it is up: the wheel moves through its rows, a
        // click on a row stands on it, and a click off the dialog — on the marker it hangs
        // from, as much as anywhere — closes it. A row being typed is left to the keyboard.
        if let Some(st) = &mut self.props {
            let rows = self.doc.element(st.target).map_or(0, |e| e.properties.len());
            if st.editing.is_none() {
                match m.kind {
                    MouseEventKind::ScrollDown => st.move_by(1, rows),
                    MouseEventKind::ScrollUp => st.move_by(-1, rows),
                    MouseEventKind::Down(MouseButton::Left) => match st.row_at(m.column, m.row) {
                        Some(i) => st.sel = i,
                        None if !st.contains(m.column, m.row) => self.props = None,
                        None => {}
                    },
                    _ => {}
                }
            }
            return;
        }
        // The colour picker has the mouse while it is up, over the dialog it was opened from:
        // a click on a swatch goes to it and a second takes it, the wheel moves a row, and a
        // click off the picker lets it go — back to the dialog, which stays.
        if let Some(pk) = &mut self.colour {
            match m.kind {
                MouseEventKind::ScrollDown => pk.scroll(true),
                MouseEventKind::ScrollUp => pk.scroll(false),
                MouseEventKind::Down(MouseButton::Left) => {
                    let outcome = pk.click(m.column, m.row);
                    self.colour_decided(outcome);
                }
                _ => {}
            }
            return;
        }
        // The properties dialog has the mouse while it is up. The wheel moves through the
        // fields; a click on a tab turns to it, on a field stands on it, and a double click
        // steps into the field as enter does; a click outside the dialog closes it. A value
        // half typed is finished first, as it is when a key moves off it.
        if self.sheet.is_some() && self.colour.is_none() {
            let editing = self.sheet.as_ref().is_some_and(|s| s.editing.is_some());
            match m.kind {
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp if !editing => {
                    if let Some(sh) = &mut self.sheet {
                        sh.move_by(if m.kind == MouseEventKind::ScrollDown { 1 } else { -1 });
                    }
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    if editing {
                        self.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                    }
                    let inside = self.sheet_area.is_some_and(|a| m.column >= a.x && m.column < a.right() && m.row >= a.y && m.row < a.bottom());
                    match self.sheet.as_ref().and_then(|s| s.hit(m.column, m.row)) {
                        Some(sheet::Hit::Tab(t)) => {
                            if let Some(sh) = &mut self.sheet {
                                sh.go_tab(t);
                            }
                        }
                        Some(sheet::Hit::Field(i)) => {
                            if let Some(sh) = &mut self.sheet {
                                sh.go_field(i);
                            }
                            if double {
                                self.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                            }
                        }
                        None if !inside => self.sheet = None,
                        None => {}
                    }
                }
                _ => {}
            }
            return;
        }
        // A label being typed: a click off what it is on is done with it — what was typed
        // is kept, as enter keeps it — and then is a click. A line's label is "on" its line
        // and on the words themselves, which may have been dragged well away from it. A title is on nothing, so any click ends it.
        if left && let Some(ins) = self.insert.as_ref() {
            let at = self.world_at(m.column, m.row);
            let over = at.and_then(|at| self.element_at(at));
            let on_it = match ins.target {
                Target::Element(id) => over == Some(id),
                Target::Relation(rid, node) => at.is_some_and(|at| {
                    self.on_line_label(rid, node, ins.buf.chars().count() as f64 + 1.0, at) || self.relation_at(at).is_some_and(|(r, _)| r == rid)
                }),
                Target::Diagram => false,
                Target::Picked => return,
            };
            if on_it {
                return;
            }
            self.commit_insert();
        }
        if self.modal() || !matches!(self.mode(), Mode::Normal | Mode::Visual) {
            self.hover = None;
            return;
        }
        // While shapes are being picked the mouse picks, moves what is picked and moves
        // the view, and nothing else: the header and the legend are for when it is done.
        if self.visual {
            return self.picking_mouse(&m);
        }
        // A click on the header's ⚠ is `g!`: by that key's path, gated by the table.
        if left && self.problems_at.get().is_some_and(|r| m.column >= r.x && m.column < r.right() && m.row == r.y) {
            if let Some(cmd) = keymap::COMMANDS.iter().find(|c| c.keys == "g!") {
                let avail = (cmd.avail)(&self.whereami());
                self.run_cmd(cmd, avail);
            }
            return;
        }
        // A click on a tab's name in the header turns to it, as `:tab N` does. The one you
        // are on is left alone: parking it and taking it out again would drop what is held.
        if left {
            let on = self.tabs_at.borrow().iter().position(|r| m.row == r.y && m.column >= r.x && m.column < r.right());
            if let Some(i) = on {
                if i != self.tab {
                    self.switch_tab(i);
                }
                return;
            }
        }
        // A right click on a tab's name turns to it and raises the menu of what can be done
        // to a tab: rename it, close it.
        if m.kind == MouseEventKind::Down(MouseButton::Right) {
            let on = self.tabs_at.borrow().iter().position(|r| m.row == r.y && m.column >= r.x && m.column < r.right());
            if let Some(i) = on {
                if i != self.tab {
                    self.switch_tab(i);
                }
                self.hover = None;
                return self.open_tab_ctx((m.column, m.row));
            }
        }
        // A click on a word of the menu bar opens the menu under it.
        if (left || m.kind == MouseEventKind::Down(MouseButton::Right))
            && let Some(word) = self.bar_word(&m)
        {
            self.hover = None;
            return self.open_app_ctx(word);
        }
        // A click on the workbench's button is `W`: by that key's path, gated by the table.
        if left && self.on_bench_button(&m) {
            if let Some(cmd) = keymap::COMMANDS.iter().find(|c| c.keys == "W") {
                match (cmd.avail)(&self.whereami()) {
                    Avail::Yes => self.on_key(KeyEvent::new(KeyCode::Char('W'), KeyModifiers::NONE)),
                    Avail::No(why) => self.say(why, Tone::Bad),
                }
            }
            return;
        }
        // A click on the `+` after the tabs asks what `^t` asks, on the same dialog — a
        // name and a kind — and makes a diagram in a file of its own.
        if left && self.new_at.get().is_some_and(|r| m.row == r.y && m.column >= r.x && m.column < r.right()) {
            self.tabpick = Some(tabpick::State::making(tabpick::Makes::File, View::default()));
            return;
        }
        if self.zoom > 1 && self.zoomed_mouse(&m, double) {
            return;
        }
        match m.kind {
            MouseEventKind::Moved => {
                let at = self.world_at(m.column, m.row);
                self.hovered(at);
            }
            // The wheel moves the view — two fingers on a trackpad: a row a notch up or down,
            // two columns across (a cell is half as wide as it is tall), and with shift the
            // up-and-down wheel goes across, for a mouse that has only the one. Not while
            // the button is down: a shape or a line in hand stays under the pointer.
            //
            // (It did nothing here for a while, on purpose: a trackpad sends it for two
            // fingers resting or brushing past, and the view slid about under the hand.
            // It was asked for back, as what two fingers are expected to do; a step is
            // kept this small so that a brush moves the view a row and not a screen.)
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp | MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                if self.drag.is_some() || self.world_at(m.column, m.row).is_none() {
                    return;
                }
                // With ctrl it is the zoom, a step a notch about the pointer — the nearest a
                // terminal has to a pinch, which it keeps for itself. It is `zo` and `zi`,
                // gated by the table as they are.
                if m.modifiers.contains(KeyModifiers::CONTROL) {
                    let out = match m.kind {
                        MouseEventKind::ScrollDown => true,
                        MouseEventKind::ScrollUp => false,
                        _ => return,
                    };
                    let w = self.whereami();
                    return match keymap::COMMANDS.iter().find(|c| c.keys == if out { "zo" } else { "zi" }).map(|c| (c.avail)(&w)) {
                        Some(Avail::No(why)) => self.say(why, Tone::Bad),
                        _ => self.zoom_by(out, Some((m.column, m.row))),
                    };
                }
                let shift = m.modifiers.contains(KeyModifiers::SHIFT);
                let z = self.z();
                let (dx, dy) = match (m.kind, shift) {
                    (MouseEventKind::ScrollDown, false) => (0.0, WHEEL.1),
                    (MouseEventKind::ScrollUp, false) => (0.0, -WHEEL.1),
                    (MouseEventKind::ScrollRight, _) | (MouseEventKind::ScrollDown, true) => (WHEEL.0, 0.0),
                    _ => (-WHEEL.0, 0.0),
                };
                // As far on the screen at any zoom.
                self.pan(dx * z, dy * z);
                // What is under the pointer has changed without the pointer moving.
                self.hover = None;
            }
            MouseEventKind::Drag(MouseButton::Left) => self.pulled_to(&m),
            MouseEventKind::Down(MouseButton::Left) => {
                self.drag = None;
                // The legend first: it sits over the diagram, so a click on it is for it.
                match self.legend_hit(m.column, m.row) {
                    Some(legend::Hit::Toggle) => return self.toggle_legend(),
                    Some(legend::Hit::Layer(at)) => return self.look_at(self.layers().0[at]),
                    Some(legend::Hit::Export) => return self.open_planes_dialog(),
                    None => {}
                }
                let Some(at) = self.world_at(m.column, m.row) else { return };
                // Ctrl held, on a shape — its outline as much as its inside: pick it, and
                // start picking. Asked before anything else a press on a shape could mean.
                let ctrl = m.modifiers.contains(KeyModifiers::CONTROL);
                if ctrl && let Some(id) = self.element_at(at) {
                    // Inside a grouping it may be a box begun, to pick what the grouping
                    // holds: held as one, and a click if it is let go where it was pressed.
                    if self.ground_at(at).is_some() {
                        self.drag = Some(Drag::Band { from: at, to: at, moved: false });
                        return;
                    }
                    return self.pick_by_click(id);
                }
                // An end of the line the cursor is on, where it meets its shape: held, to be
                // dragged to another of that shape's connection points. Asked first — the
                // spot is also the shape's, and the line was selected to say which is meant.
                if let Some((rel, from)) = self.end_at(at).filter(|_| !double) {
                    self.hover = None;
                    // How far from the end the press was, in cells as they are drawn.
                    let end = self.doc.relation(rel).and_then(|r| self.doc.end_points(r)).map_or(at, |(tail, head)| Self::cell_of(if from { tail } else { head }));
                    self.drag = Some(Drag::End { rel, from, moved: false, off: (at.0 - end.0, at.1 - end.1) });
                    return;
                }
                // One of the hovered shape's arrows: stand on the shape, and hold the
                // arrow — to open a shape that way on release, or to be pulled to another.
                if let Some((id, dir)) = self.arrow_at(at) {
                    if self.cursor != Some(id) || self.focus != 0 {
                        self.push_jump();
                        self.set_cursor(id);
                    }
                    self.drag = Some(Drag::Arrow { from: id, dir, moved: false, to: at, anchored: None });
                    return;
                }
                // A shape's outline, anywhere along it: stand on the shape and hold a line by
                // that place, to be pulled to another shape. Let go without moving it was a
                // click; the second click of a double still types the label. A shape is
                // moved by its inside, and resized by a corner.
                if let Some((id, port)) = self.pull_at(at).filter(|_| !double) {
                    if self.cursor != Some(id) || self.focus != 0 {
                        self.push_jump();
                        self.set_cursor(id);
                    }
                    self.drag = Some(Drag::Arrow { from: id, dir: 0, moved: false, to: at, anchored: Some(port) });
                    return;
                }
                // A shape's schema marker: stand on the shape and open its schema — `P`, by
                // that key's path, gated by the table.
                if let Some(id) = self.schema_chip_at(at) {
                    if self.cursor != Some(id) || self.focus != 0 {
                        self.push_jump();
                        self.set_cursor(id);
                    }
                    self.hover = None;
                    if let Some(cmd) = keymap::COMMANDS.iter().find(|c| c.keys == "P") {
                        let avail = (cmd.avail)(&self.whereami());
                        self.run_cmd(cmd, avail);
                    }
                    return;
                }
                // A reference written under a shape: stand on the shape and follow it — `gr`,
                // with the count that says which, by that key's path and gated by the table.
                // Before a line is looked for: a reference is words, and a line may pass under them.
                if let Some((id, nth)) = self.chip_at(at) {
                    if self.cursor != Some(id) || self.focus != 0 {
                        self.push_jump();
                        self.set_cursor(id);
                    }
                    self.hover = None;
                    if let Some(cmd) = keymap::COMMANDS.iter().find(|c| c.keys == "gr") {
                        let avail = (cmd.avail)(&self.whereami());
                        self.count = Some(nth);
                        self.run_cmd(cmd, avail);
                        self.count = None;
                    }
                    return;
                }
                // The words of a line's label, before the shape they may have been dragged
                // over: stand on the line at that node, and hold the label to be dragged —
                // or, on a double click, type it.
                if let Some((rel, node)) = self.line_label_at(at) {
                    self.grab_line(rel, 0, at);
                    self.node = node;
                    if double {
                        self.type_label_by_click();
                    } else {
                        self.drag = Some(Drag::Label { last: at, moved: false });
                    }
                    return;
                }
                let Some(id) = self.shape_at(at) else {
                    // Not a shape: a line, perhaps — stood on, and held by where it was
                    // pressed, to be dragged.
                    if let Some((rel, leg)) = self.relation_at(at) {
                        self.grab_line(rel, leg, at);
                        // A double click on a line types a label on it: on the node whose
                        // mark is nearest the pointer, so the diamond clicked is the one
                        // written on. It is `t`, and is refused where `t` is.
                        if double {
                            let far = |p: (f64, f64)| (p.0 - at.0).powi(2) + (p.1 - at.1).powi(2);
                            if let Some(marks) = self.doc.relation(rel).and_then(|r| self.doc.node_marks(r))
                                && let Some(&(node, _)) = marks.iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
                            {
                                self.node = node;
                            }
                            return self.type_label_by_click();
                        }
                        // Ctrl held: not to drag it but to put it back — `0`, by that key's
                        // path, so the table gates it and says why when there is nothing to reset.
                        if m.modifiers.contains(KeyModifiers::CONTROL) {
                            self.drag = None;
                            let w = self.whereami();
                            if let Some(cmd) = keymap::COMMANDS.iter().find(|c| c.keys == "0" && c.section == keymap::Section::Relate) {
                                self.run_cmd(cmd, (cmd.avail)(&w));
                            }
                        }
                    } else {
                        // The empty canvas: held, to be dragged about — or, let go where
                        // it was pressed, clicked. With ctrl it is a box pulled out, to pick
                        // what is inside it.
                        self.drag = Some(if ctrl { Drag::Band { from: at, to: at, moved: false } } else { Drag::Canvas { last: (m.column, m.row), moved: false, over: false } });
                    }
                    return;
                };
                if self.cursor != Some(id) || self.focus != 0 {
                    self.push_jump();
                    self.set_cursor(id);
                }
                // Held, to be dragged — by a corner, which resizes it, or anywhere else,
                // which moves it — unless this is the second click of a double.
                if !double {
                    self.drag = Some(match self.corner_at(id, at) {
                        Some(handle) => Drag::Corner { handle, last: at, moved: false },
                        // The inside of a grouping is ground: dragged, it is the view that
                        // moves. The grouping is taken hold of by its name.
                        None if self.ground_at(at) == Some(id) => Drag::Canvas { last: (m.column, m.row), moved: false, over: true },
                        None => Drag::Shape { last: at, moved: false },
                    });
                }
                // A double click on a shape types its label.
                if double {
                    self.focus = 0;
                    self.type_label_by_click();
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                let Some(at) = self.world_at(m.column, m.row) else { return };
                // On a shape, or on a line: stand on it, and the menu of what can be done
                // to it. On the empty canvas there is nothing to act on, so it adds.
                if let Some(id) = self.shape_at(at) {
                    if self.cursor != Some(id) || self.focus != 0 {
                        self.push_jump();
                        self.set_cursor(id);
                    }
                    self.hover = None;
                    return self.open_ctx((m.column, m.row));
                }
                if let Some((rel, leg)) = self.relation_at(at) {
                    self.grab_line(rel, leg, at);
                    self.drag = None;
                    return self.open_ctx((m.column, m.row));
                }
                // On the empty canvas: the menu of what can be done with the diagram itself
                // — a shape added here, where the click was, or the diagram rendered.
                self.hover = None;
                self.open_canvas_ctx(at, (m.column, m.row));
            }
            _ => {}
        }
    }

    pub fn on_key(&mut self, k: KeyEvent) {
        self.key_pressed(k);
        self.settle_zoom();
    }

    fn key_pressed(&mut self, k: KeyEvent) {
        // A key is the keyboard taking over: the arrows the pointer left on a shape go.
        self.hover = None;
        // And if a click on the canvas took the cursor off everything, the keyboard has to
        // be standing somewhere to do anything: back where it was — or, if that has gone,
        // on the first shape. For a motion that is the whole of the move; any other key
        // then does what it does.
        if self.cursor.is_none() && !self.doc.elements.is_empty() && !self.modal() && self.mode() == Mode::Normal {
            self.cursor = self.rested.take().filter(|id| self.doc.element(*id).is_some());
            self.ensure_cursor();
            let motion = matches!(k.code, KeyCode::Char('h' | 'j' | 'k' | 'l') | KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down) && k.modifiers.is_empty();
            if motion {
                self.follow_camera();
                return;
            }
        }
        // A place chosen by a right-click is for the palette that click opened, and for
        // nothing after it.
        if self.palette.is_none() {
            self.add_at = None;
        }
        // With the kitty protocol, shift+ctrl+h arrives as `h` with both modifiers; the
        // table spells it `^H`. One spelling, whatever the terminal.
        let k = match k.code {
            KeyCode::Char(c) if c.is_ascii_lowercase() && k.modifiers.contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT) => {
                KeyEvent::new(KeyCode::Char(c.to_ascii_uppercase()), k.modifiers - KeyModifiers::SHIFT)
            }
            _ => k,
        };
        self.keys.push(debug::describe(&k));
        if self.keys.len() > debug::KEEP {
            self.keys.remove(0);
        }
        if self.loading {
            self.loading = false;
            // Nothing was asked for, so ask: a new diagram, or an old one.
            if self.path.is_none() {
                self.start = Some(start::State { workbenches: self.workbenches.clone(), ..start::State::new() });
            }
            return;
        }
        self.status = None;
        if let Some(st) = &mut self.start {
            if k.code == KeyCode::Char(':') && !st.typing() {
                self.start = None;
                self.cmdline = Some(cmdline::State::new(':'));
                return;
            }
            let outcome = st.key(k);
            self.start_decided(outcome);
            return;
        }

        if self.manual.is_some() {
            if k.code == KeyCode::Char(':') {
                self.manual = None;
                self.cmdline = Some(cmdline::State::new(':'));
                return;
            }
            if self.manual.as_mut().is_some_and(|m| m.key(k)) {
                self.manual = None;
            }
            return;
        }
        if self.help.is_some() {
            self.help_key(k);
            return;
        }
        if self.palette.is_some() {
            self.palette_key(k);
            return;
        }
        if self.relpick.is_some() {
            self.relpick_key(k);
            return;
        }
        if self.refpick.is_some() {
            self.refpick_key(k);
            return;
        }
        if self.trace.is_some() {
            self.trace_key(k);
            return;
        }
        if self.issues.is_some() {
            self.issues_key(k);
            return;
        }
        if self.ctx.is_some() {
            self.ctx_key(k);
            return;
        }
        if self.prefs.is_some() {
            self.prefs_key(k);
            return;
        }
        if self.tabpick.is_some() {
            self.tabpick_key(k);
            return;
        }
        if self.layers.is_some() {
            self.layers_key(k);
            return;
        }
        if self.props.is_some() {
            self.props_key(k);
            return;
        }
        // The command line is reachable from the two pickers below, as from every panel
        // whose letters are not text: it closes them.
        if (self.importdlg.is_some() || self.expandpick.is_some()) && k.code == KeyCode::Char(':') {
            self.importdlg = None;
            self.expandpick = None;
            self.cmdline = Some(cmdline::State::new(':'));
            return;
        }
        if let Some(st) = &mut self.importdlg {
            let outcome = st.key(k);
            self.import_decided(outcome);
            return;
        }
        // Before the tree an import opens beside it: what the import disagrees with the
        // workbench about is answered first.
        if self.conflictpick.is_some() {
            self.conflict_key(k);
            return;
        }
        if let Some(st) = &mut self.expandpick {
            let outcome = st.key(k);
            self.expand_decided(outcome);
            return;
        }
        if self.tree.is_some() {
            self.tree_key(k);
            return;
        }
        // Over the workbench it searches, and so before it.
        if self.grep.is_some() {
            self.grep_key(k);
            return;
        }
        if self.bench_focused() {
            // `d` on a row raises its question while the panel stays up: answer it
            // here, since this branch is reached before the one that would.
            if self.confirm.is_some() {
                self.confirm_key(k);
            } else {
                self.workbench_key(k);
            }
            return;
        }
        if self.colour.is_some() {
            self.colour_key(k);
            return;
        }
        if self.sheet.as_ref().is_some_and(|s| s.focused) {
            self.sheet_key(k);
            self.follow_camera();
            return;
        }
        if self.export.is_some() {
            self.export_key(k);
            return;
        }
        if let Some(d) = &mut self.planesdlg {
            let outcome = d.key(k);
            self.planes_decided(outcome);
            return;
        }
        if self.cmdline.is_some() {
            self.cmdline_key(k);
            return;
        }
        if self.confirm.is_some() {
            self.confirm_key(k);
            return;
        }
        if self.insert.is_some() {
            self.insert_key(k);
            return;
        }

        // `f` is waiting for a letter — the next key is that letter and nothing else.
        if self.pending_prefix == Some(Prefix::F) {
            self.pending_prefix = None;
            if let KeyCode::Char(c) = k.code
                && let Some((id, _)) = self.letters().into_iter().find(|(_, l)| *l == c)
            {
                self.push_jump();
                self.set_cursor(id);
                self.follow_camera();
            }
            return;
        }

        // A count belongs to the very next motion. Digits extend it; anything else spends it.
        if let KeyCode::Char(c) = k.code
            && c.is_ascii_digit()
            && (c != '0' || self.count.is_some())
            && !k.modifiers.contains(KeyModifiers::CONTROL)
        {
            let d = c as usize - '0' as usize;
            self.count = Some(self.count.unwrap_or(0).saturating_mul(10).saturating_add(d).min(999));
            return;
        }
        let given = self.count;
        let count = self.count.take().unwrap_or(1);

        // A terminal without the kitty protocol sends shift+ctrl+h as ctrl+h. On the diagram
        // that has to be the MOVE: it is the foundational control, and a linked shape still
        // has o, the corners, and i then a side. (Backspace was folded in here too, as if it
        // were how ctrl+h arrived. It is not — ctrl+h is 0x08 and comes as ctrl+h, backspace
        // is 0x7f — and it made the key everyone reaches for to remove a shape shove it left.)
        let k = if !self.enhanced_keys && self.reshape.is_none() {
            let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
            match k.code {
                KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l')) if ctrl => KeyEvent::new(KeyCode::Char(c.to_ascii_uppercase()), KeyModifiers::CONTROL),
                _ => k,
            }
        } else {
            k
        };
        let w = self.whereami();
        // Space leads a chord in the diagram, as g does — armed here and not found by the
        // table, where space alone is the pick and is refused outside picking.
        if self.pending_prefix.is_none() && k.code == KeyCode::Char(' ') && w.normal() {
            self.pending_prefix = Some(Prefix::Leader);
            self.last_resolved = "leader".into();
            return;
        }
        let resolved = keymap::resolve(&k, self.pending_prefix, &w);
        self.last_resolved = match &resolved {
            Resolved::Allow => "allowed".into(),
            Resolved::Refuse(why) => format!("refused: {why}"),
            Resolved::Unknown => "not a command".into(),
        };
        match resolved {
            Resolved::Refuse(why) => {
                self.pending_prefix = None;
                if k.code != KeyCode::Esc {
                    self.say(why, Tone::Bad);
                }
                return;
            }
            Resolved::Unknown => {
                // Not a command here — but it may be arming a prefix.
                let pending = self.pending_prefix.take();
                match (pending, k.code) {
                    (None, KeyCode::Char('g')) => self.pending_prefix = Some(Prefix::G),
                    (None, KeyCode::Char('Z')) => self.pending_prefix = Some(Prefix::Z),
                    (None, KeyCode::Char('z')) => self.pending_prefix = Some(Prefix::Zz),
                    _ => {}
                }
                // A count typed before a prefix is for the chord: `2zj` pans twice.
                if self.pending_prefix.is_some() {
                    self.count = given;
                }
                return;
            }
            Resolved::Allow => {}
        }

        let pending = self.pending_prefix.take();
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        if self.placing {
            self.place_key(k, count);
            self.follow_camera();
            return;
        }
        if self.viewing {
            self.view_key(k, count);
            return;
        }
        if self.bend_in_hand().is_some() {
            self.bend_key(k, count);
            return;
        }
        if let Some(rs) = self.reshape {
            if k.code == KeyCode::Char(':') {
                self.reshape = None;
                self.cmdline = Some(cmdline::State::new(':'));
                return;
            }
            self.reshape_key(k, rs);
            self.follow_camera();
            return;
        }
        // Presenting draws nothing but the diagram, so the line and the menu bring the chrome
        // back first: they must be usable, and they must be visible to be used.
        if self.present && matches!(k.code, KeyCode::Char(':') | KeyCode::Char('?')) {
            self.present = false;
        }
        match (pending, k.code) {
            (Some(Prefix::G), KeyCode::Char('g')) => {
                if let Some(first) = self.ordered().first().copied() {
                    self.set_cursor(first);
                }
            }
            (Some(Prefix::G), KeyCode::Char('d')) => {
                if let Some(rid) = self.focused_relation()
                    && let Some(r) = self.doc.relation(rid).cloned()
                {
                    let here = self.cursor.unwrap_or(0);
                    // From an end, that end; from the centre, the far end.
                    let to = match self.node {
                        Node::Tail => r.from,
                        Node::Head => r.to,
                        Node::Centre => if r.from == here { r.to } else { r.from },
                    };
                    self.push_jump();
                    self.set_cursor(to);
                }
            }
            (_, KeyCode::Char('a')) => self.palette = Some(palette::State::new(self.doc.metadata.view)),
            (Some(Prefix::G), KeyCode::Char('p')) => {
                if let Some(g) = self.cursor.and_then(|id| self.parent_group(id)) {
                    self.push_jump();
                    self.set_cursor(g);
                }
            }
            (Some(Prefix::G), KeyCode::Char('u')) => self.dissolve_group(),
            (Some(Prefix::G), KeyCode::Char(']')) => self.order(Order::Front),
            (Some(Prefix::G), KeyCode::Char('[')) => self.order(Order::Back),
            (_, KeyCode::Char(']')) => self.order(Order::Forward),
            (_, KeyCode::Char('[')) => self.order(Order::Backward),
            (_, KeyCode::Char('g')) if self.visual => self.group_picked(),
            // A bare `g` outside visual mode is the prefix: gg, gd, gp, gu, gt, gT.
            (None, KeyCode::Char('g')) => {
                self.pending_prefix = Some(Prefix::G);
                // A count typed before the prefix is for the chord: 3gl is the third layer.
                self.count = given;
            }
            (Some(Prefix::G), KeyCode::Char('t')) => self.switch_tab((self.tab + 1) % self.tabs.len()),
            (Some(Prefix::G), KeyCode::Char('T')) => self.switch_tab((self.tab + self.tabs.len() - 1) % self.tabs.len()),
            // References: gr follows one to its layer, gR comes back, R picks them. Before
            // the bare `r` below, which would otherwise take gr for itself.
            (Some(Prefix::G), KeyCode::Char('r')) => self.follow_nth_ref(given.unwrap_or(1)),
            (Some(Prefix::G), KeyCode::Char('R')) => self.back_along_trail(),
            (None, KeyCode::Char('R')) => self.open_refpick(),
            // The stack: gs traces one shape through it, gV stands the whole of it up.
            (Some(Prefix::G), KeyCode::Char('s')) => self.open_trace(),
            (Some(Prefix::G), KeyCode::Char('f')) => self.frame_of_cursor(""),
            (Some(Prefix::G), KeyCode::Char('!')) => self.open_problems(),
            (Some(Prefix::G), KeyCode::Char('V')) => self.planes_preview(),
            (Some(Prefix::G), KeyCode::Char('k')) => self.toggle_legend(),
            (Some(Prefix::G), KeyCode::Char('x')) => self.open_planes_dialog(),
            (Some(Prefix::G), KeyCode::Char('n')) => {
                let mut line = cmdline::State::new(':');
                line.buf = "tabrename ".into();
                self.cmdline = Some(line);
            }
            (Some(Prefix::G), KeyCode::Char('c')) => self.run_excmd("tabclose".into()),
            // A count names the layer, as it names the tab in vim: 3gl is the third.
            (Some(Prefix::G), KeyCode::Char('l')) | (Some(Prefix::G), KeyCode::Char('L')) => {
                let (views, showing) = self.layers();
                let n = views.len();
                let to = match (given, k.code) {
                    (Some(c), _) => c.clamp(1, n) - 1,
                    (None, KeyCode::Char('l')) => (showing + 1) % n,
                    _ => (showing + n - 1) % n,
                };
                self.look_at(views[to]);
            }
            (_, KeyCode::Char('t')) if ctrl => self.tabpick = Some(tabpick::State::new()),
            // Close the tab, by the same path as `gc` and `:tabclose`: unsaved work is asked about.
            (None, KeyCode::Char('w')) if ctrl => self.run_excmd("tabclose".into()),
            // The workbench from anywhere in the diagram. Up and pinned with the keys over
            // here, it is gone to rather than hidden: that is the way back to it by key.
            (Some(Prefix::Leader), KeyCode::Char('w')) => match &mut self.workbench {
                Some(st) if st.blurred => st.blurred = false,
                _ => self.toggle_workbench(),
            },
            (Some(Prefix::Z), KeyCode::Char('Z')) => self.run_excmd("wq".into()),
            (Some(Prefix::Z), KeyCode::Char('Q')) => self.run_excmd("q!".into()),
            (Some(Prefix::Zz), KeyCode::Char('z')) => self.center_camera(),
            (Some(Prefix::Zz), KeyCode::Char('o')) => self.zoom_by(true, None),
            (Some(Prefix::Zz), KeyCode::Char('i')) => self.zoom_by(false, None),
            (Some(Prefix::Zz), KeyCode::Char('v')) => self.viewing = true,
            (Some(Prefix::Zz), KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l' | 'H' | 'J' | 'K' | 'L'))) => {
                if let Some((dx, dy)) = self.pan_step(c, c.is_ascii_uppercase(), count) {
                    self.pan(dx, dy);
                }
            }
            (_, KeyCode::Left) if shift => self.pan(-PAN_X * count as f64, 0.0),
            (_, KeyCode::Right) if shift => self.pan(PAN_X * count as f64, 0.0),
            (_, KeyCode::Up) if shift => self.pan(0.0, -PAN_Y * count as f64),
            (_, KeyCode::Down) if shift => self.pan(0.0, PAN_Y * count as f64),
            (_, KeyCode::Char('T')) => self.start_placing(),
            (_, KeyCode::Char('P')) => self.open_props(),
            (_, KeyCode::Char('W')) => self.toggle_workbench(),
            (None, KeyCode::Char('e')) => self.open_expand(),
            // ^-direction on a shape: a linked shape that way, exactly as from inside it.
            (_, KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l' | 'y' | 'u' | 'b' | 'n'))) if ctrl => {
                if let Some(port) = palette::dir_of(c) {
                    self.open_off(Some(port));
                }
            }
            (_, KeyCode::Char('h')) | (_, KeyCode::Left) if !ctrl => self.navigate(-1.0, 0.0, count),
            (_, KeyCode::Char('l')) | (_, KeyCode::Right) if !ctrl => self.navigate(1.0, 0.0, count),
            (_, KeyCode::Char('k')) | (_, KeyCode::Up) if !ctrl => self.navigate(0.0, -1.0, count),
            (_, KeyCode::Char('j')) | (_, KeyCode::Down) if !ctrl => self.navigate(0.0, 1.0, count),
            (_, KeyCode::Char('G')) => {
                if let Some(last) = self.ordered().last().copied() {
                    self.set_cursor(last);
                }
            }
            (_, KeyCode::Char('f')) => self.pending_prefix = Some(Prefix::F),
            (_, KeyCode::Char('/')) => self.cmdline = Some(cmdline::State::new('/')),
            (_, KeyCode::Char('n')) => self.search_step(true),
            (_, KeyCode::Char('N')) => self.search_step(false),
            // On a relation, tab walks its three nodes; on a shape, it steps onto its
            // relations one by one — the way to reach one the walk would not land on.
            (_, KeyCode::Tab) | (_, KeyCode::BackTab) if self.focus > 0 => {
                let fwd = k.code == KeyCode::Tab;
                self.node = match (self.node, fwd) {
                    (Node::Tail, true) | (Node::Head, false) => Node::Centre,
                    (Node::Centre, true) => Node::Head,
                    (Node::Centre, false) => Node::Tail,
                    (Node::Head, true) => Node::Tail,
                    (Node::Tail, false) => Node::Head,
                };
            }
            (_, KeyCode::Tab) | (_, KeyCode::BackTab) => {
                let n = self.cursor.map_or(0, |id| self.doc.incident(id).len());
                if n > 0 {
                    self.focus = if k.code == KeyCode::Tab { 1 } else { n };
                    self.node = Node::Centre;
                }
            }
            (_, KeyCode::Char('o')) if ctrl => self.jump_back(),
            (_, KeyCode::Char('i')) if ctrl => self.jump_forward(),
            (_, KeyCode::Enter) => {
                if self.holding.is_some() {
                    self.drop_relation();
                } else if let Some(r) = self.focused_relation() {
                    if let Some(rel) = self.doc.relation(r).cloned() {
                        self.relpick = Some(relpick::State::new(&self.doc, rel.from, rel.to, Some(r)));
                    }
                } else if let Some(id) = self.cursor {
                    self.holding = Some(id);
                }
            }
            (_, KeyCode::Char('r')) if ctrl => self.redo(),
            (_, KeyCode::Char('r')) => {
                if let Some(r) = self.focused_relation()
                    && let Some(rel) = self.doc.relation(r).cloned()
                {
                    self.relpick = Some(relpick::State::new(&self.doc, rel.from, rel.to, Some(r)));
                }
            }
            // Bare: ^b is a linked shape at a corner, and comes later.
            (_, KeyCode::Char('b')) if !ctrl => self.start_bend(),
            (None, KeyCode::Char('0')) => self.reset_line(),
            (_, KeyCode::Char('s')) if !ctrl => self.cycle_route(),
            // Delete and backspace on a line are x: the table lets them through only there.
            (_, KeyCode::Char('x') | KeyCode::Delete | KeyCode::Backspace) if k.code == KeyCode::Char('x') || self.focused_relation().is_some() => {
                if let Some(r) = self.focused_relation() {
                    self.checkpoint();
                    self.doc.remove_relation(r);
                    self.focus = 0;
                    self.say("removed", Tone::Note);
                }
            }
            (_, KeyCode::Char('t')) => {
                if let Some(target) = self.target() {
                    if form::locked(&self.doc, target) {
                        self.say(form::LOCKED, Tone::Bad);
                    } else {
                        self.start_insert(target);
                    }
                }
            }
            (_, KeyCode::Char('c')) => match &mut self.sheet {
                Some(sh) => sh.focused = true,
                None => self.sheet = Some(sheet::State::open(&self.doc, self.sheet_target(), &self.selection)),
            },
            (_, KeyCode::Char('d') | KeyCode::Delete | KeyCode::Backspace) => {
                if self.visual {
                    self.ask(Confirm::DeletePicked);
                } else if let Some(id) = self.cursor {
                    if self.doc.element_locked(id) {
                        self.say(form::LOCKED, Tone::Bad);
                    } else {
                        self.ask(Confirm::DeleteElement(id));
                    }
                }
            }
            // Shift+ctrl: the same move, four cells at a time.
            (_, KeyCode::Char('H')) if ctrl => self.nudge(-(count as f64) * BIG_STEP, 0.0),
            (_, KeyCode::Char('L')) if ctrl => self.nudge(count as f64 * BIG_STEP, 0.0),
            (_, KeyCode::Char('K')) if ctrl => self.nudge(0.0, -(count as f64) * BIG_STEP),
            (_, KeyCode::Char('J')) if ctrl => self.nudge(0.0, count as f64 * BIG_STEP),
            (_, KeyCode::Char('H')) => self.nudge(-(count as f64), 0.0),
            (_, KeyCode::Char('L')) => self.nudge(count as f64, 0.0),
            (_, KeyCode::Char('K')) => self.nudge(0.0, -(count as f64)),
            (_, KeyCode::Char('J')) => self.nudge(0.0, count as f64),
            (_, KeyCode::Char('<')) => self.skew(-(count as f64), 0.0),
            (_, KeyCode::Char('>')) => self.skew(count as f64, 0.0),
            (_, KeyCode::Char('{')) => self.skew(0.0, -(count as f64)),
            (_, KeyCode::Char('}')) => self.skew(0.0, count as f64),
            // One shape: its own size. A picked set: the whole set, stretched.
            (_, KeyCode::Char('-')) if self.visual => self.stretch(-(count as f64) * BIG_STEP, 0.0),
            (_, KeyCode::Char('=')) if self.visual => self.stretch(count as f64 * BIG_STEP, 0.0),
            (_, KeyCode::Char('_')) if self.visual => self.stretch(0.0, -(count as f64) * BIG_STEP / 2.0),
            (_, KeyCode::Char('+')) if self.visual => self.stretch(0.0, count as f64 * BIG_STEP / 2.0),
            (_, KeyCode::Char('-')) => self.resize(-(count as f64), 0.0),
            (_, KeyCode::Char('=')) => self.resize(count as f64, 0.0),
            (_, KeyCode::Char('_')) => self.resize(0.0, -(count as f64)),
            (_, KeyCode::Char('+')) => self.resize(0.0, count as f64),
            (_, KeyCode::Char('V')) => self.preview(),
            (_, KeyCode::Char('\\')) => {
                self.present = !self.present;
                if self.present {
                    // Framed like the rendering: the diagram's own top-left, a margin in.
                    if let Some((bx, by, _, _)) = self.doc.bounds() {
                        self.camera = ((bx - 2.0).floor(), (by - 2.0).floor());
                    }
                }
            }
            (_, KeyCode::Char('i')) => self.reshape = Some(Reshape { handle: 3, held: false, moving: None }),
            (_, KeyCode::Char('o')) => self.open_off(None),
            (_, KeyCode::Char('u')) => self.undo(),
            (_, KeyCode::Char('y')) => self.yank(),
            (_, KeyCode::Char('p')) => self.paste(),
            (_, KeyCode::Char('v')) => {
                if self.visual {
                    self.visual = false;
                    self.selection.clear();
                } else {
                    self.visual = true;
                    self.focus = 0;
                    if let Some(id) = self.cursor {
                        self.selection = vec![id];
                    }
                }
            }
            (_, KeyCode::Char(' ')) => {
                if let Some(id) = self.cursor {
                    match self.selection.iter().position(|&s| s == id) {
                        Some(i) => {
                            self.selection.remove(i);
                        }
                        None => self.selection.push(id),
                    }
                }
            }
            (_, KeyCode::Char(':')) => self.cmdline = Some(cmdline::State::new(':')),
            (_, KeyCode::Char('?')) => self.help = Some(help::State::new()),
            (_, KeyCode::Esc) => {
                if self.present {
                    self.present = false;
                } else if self.holding.is_some() {
                    self.holding = None;
                } else if self.visual {
                    self.visual = false;
                    self.selection.clear();
                } else if self.focus > 0 {
                    self.focus = 0;
                    self.node = Node::Centre;
                }
            }
            _ => {}
        }
        self.follow_camera();
    }

    /// What the cursor is on, as a thing that can be labelled or configured.
    fn target(&self) -> Option<Target> {
        match self.focused_relation() {
            Some(r) => Some(Target::Relation(r, self.node)),
            None => self.cursor.map(Target::Element),
        }
    }

    /// What the sheet shows: what the cursor is on, or, on an empty diagram, the diagram.
    fn sheet_target(&self) -> Option<Target> {
        if self.visual && !self.selection.is_empty() {
            return Some(Target::Picked);
        }
        self.target().or(Some(Target::Diagram))
    }

    /// `P` / `:props`: the property browser on the cursor's shape, when it is a kind with rows.
    fn open_props(&mut self) {
        let Some(e) = self.cursor_element() else {
            self.say("put the cursor on an object type, an interface or an action type", Tone::Bad);
            return;
        };
        if !e.takes_rows() {
            self.say(format!("a {} has no rows — properties belong to an object type, an interface or an action type", e.kind.name().to_ascii_lowercase()), Tone::Bad);
            return;
        }
        if self.doc.element_locked(e.id) {
            self.say(form::LOCKED, Tone::Bad);
            return;
        }
        self.props = Some(props::State::new(e.id));
    }

    /// The property browser's keys.
    fn props_key(&mut self, k: KeyEvent) {
        let Some(st) = &mut self.props else { return };
        let target = st.target;
        if let Some((what, buf)) = &mut st.editing {
            match k.code {
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => buf.push(c),
                KeyCode::Esc => st.editing = None,
                KeyCode::Enter => {
                    let (what, text) = (*what, buf.clone());
                    st.editing = None;
                    let sel = st.sel;
                    self.checkpoint();
                    let Some(e) = self.doc.element_mut(target) else { return };
                    match props::typed(e, sel, what, &text) {
                        Ok(at) => {
                            if let Some(st) = &mut self.props {
                                st.sel = at;
                            }
                        }
                        Err(why) => {
                            self.undo.pop();
                            self.say(why, Tone::Bad);
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let n = self.doc.element(target).map_or(0, |e| e.properties.len());
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('P') => self.props = None,
            KeyCode::Char(':') => {
                self.props = None;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('?') => self.help = Some(help::State::new()),
            KeyCode::Char('j') | KeyCode::Down => st.move_by(1, n),
            KeyCode::Char('k') | KeyCode::Up => st.move_by(-1, n),
            KeyCode::Char('n') => st.editing = Some((props::Typing::New, String::new())),
            KeyCode::Char('r') | KeyCode::Char('i') => {
                let name = self.doc.element(target).and_then(|e| e.properties.get(st.sel)).map(|p| p.name.clone()).unwrap_or_default();
                st.editing = Some((props::Typing::Name, name));
            }
            KeyCode::Char('T') => st.editing = Some((props::Typing::Type, String::new())),
            // A foreign key that came in with a Foundry export backs a link: expand it — the
            // same connection `e` on the diagram offers for this object type — and go to the
            // object type at its far end.
            KeyCode::Char('e') => {
                let Some(edge) = self.props_fk_edge() else {
                    self.say("not a foreign key a Foundry import brought in — nothing to expand", Tone::Bad);
                    return;
                };
                // Asked of the one list, so a link already drawn is not drawn twice.
                if !self.expand_rows(target).iter().any(|r| r.edge.from == edge.from && r.edge.to == edge.to && r.edge.via == edge.via) {
                    self.say("the link this key backs is already on the diagram", Tone::Note);
                    return;
                }
                self.props = None;
                self.checkpoint();
                if let Some(far) = self.add_ontology_connection(target, &edge) {
                    self.set_cursor(far);
                    self.follow_camera();
                }
            }
            // A key that belongs to the other layer's rows says so, before anything opens.
            KeyCode::Char(c @ ('v' | 'a')) if self.doc.element(target).and_then(|e| props::refuses(e, c)).is_some() => {
                let why = self.doc.element(target).and_then(|e| props::refuses(e, c)).unwrap_or_default();
                self.say(why, Tone::Bad);
            }
            KeyCode::Char('v') => {
                let vt = self.doc.element(target).and_then(|e| e.properties.get(st.sel)).and_then(|p| p.value_type.clone()).unwrap_or_default();
                st.editing = Some((props::Typing::ValueType, vt));
            }
            KeyCode::Char('a') => {
                let api = self.doc.element(target).and_then(|e| e.properties.get(st.sel)).and_then(|p| p.api_name.clone()).unwrap_or_default();
                st.editing = Some((props::Typing::ApiName, api));
            }
            KeyCode::Char('J') | KeyCode::Char('K') => {
                // J moves the row down, K up.
                let down = k.code == KeyCode::Char('J');
                if n < 2 {
                    return;
                }
                let sel = st.sel.min(n - 1);
                let to = if down { (sel + 1).min(n - 1) } else { sel.saturating_sub(1) };
                if to == sel {
                    return;
                }
                self.checkpoint();
                if let Some(e) = self.doc.element_mut(target) {
                    e.properties.swap(sel, to);
                }
                if let Some(st) = &mut self.props {
                    st.sel = to;
                }
            }
            KeyCode::Char(c @ ('p' | 'f' | 'u' | 'l' | 's' | '[' | '*' | 't' | 'd')) => {
                let sel = st.sel;
                self.checkpoint();
                let Some(e) = self.doc.element_mut(target) else { return };
                match props::apply(e, sel, c) {
                    Ok(said) => {
                        let left = e.properties.len();
                        if let Some(st) = &mut self.props {
                            st.sel = st.sel.min(left.saturating_sub(1));
                        }
                        if let Some(m) = said {
                            self.say(m, Tone::Note);
                        }
                    }
                    Err(why) => {
                        self.undo.pop();
                        self.say(why, Tone::Bad);
                    }
                }
            }
            _ => {}
        }
    }

    /// The layer browser's keys.
    fn layers_key(&mut self, k: KeyEvent) {
        let Some(st) = &mut self.layers else { return };
        if let Some((naming, buf)) = &mut st.editing {
            match k.code {
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => buf.push(c),
                KeyCode::Esc => st.editing = None,
                KeyCode::Enter => {
                    let name = buf.trim().to_string();
                    let naming = *naming;
                    st.editing = None;
                    if name.is_empty() {
                        return;
                    }
                    self.checkpoint();
                    match naming {
                        layers::Naming::New => {
                            let id = self.doc.add_layer(&name);
                            if let Some(st) = &mut self.layers {
                                st.select(id, &self.doc);
                            }
                            self.say(format!("new layer {name:?} — current: new shapes go on it"), Tone::Good);
                        }
                        layers::Naming::Rename => {
                            if let Some(id) = self.layers.as_ref().and_then(|s| s.selected(&self.doc))
                                && let Some(l) = self.doc.layers.iter_mut().find(|l| l.id == id)
                            {
                                l.name = name;
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(id) = st.selected(&self.doc) else {
            if k.code == KeyCode::Esc {
                self.layers = None;
            }
            return;
        };
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.layers = None,
            KeyCode::Char(':') => {
                self.layers = None;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('j') | KeyCode::Down => st.move_by(1, &self.doc),
            KeyCode::Char('k') | KeyCode::Up => st.move_by(-1, &self.doc),
            KeyCode::Char(' ') => {
                self.checkpoint();
                if let Some(l) = self.doc.layers.iter_mut().find(|l| l.id == id) {
                    l.visible = !l.visible;
                }
                self.ensure_cursor();
            }
            KeyCode::Char('l') => {
                self.checkpoint();
                if let Some(l) = self.doc.layers.iter_mut().find(|l| l.id == id) {
                    l.locked = !l.locked;
                }
            }
            KeyCode::Enter => {
                self.checkpoint();
                self.doc.metadata.layer = id;
                let name = self.doc.layer(id).map(|l| l.name.clone()).unwrap_or_default();
                self.say(format!("{name:?} is current — new shapes and relations go on it"), Tone::Note);
            }
            // Move the cursor's thing — or the picked set — onto this layer.
            KeyCode::Char('m') => {
                let ids: Vec<ElementId> = if self.selection.is_empty() { self.cursor.into_iter().collect() } else { self.selection.clone() };
                let rel = self.focused_relation();
                if ids.is_empty() && rel.is_none() {
                    self.say("nothing under the cursor to move", Tone::Bad);
                    return;
                }
                self.checkpoint();
                match rel {
                    Some(r) => {
                        if let Some(r) = self.doc.relation_mut(r) {
                            r.layer = id;
                        }
                    }
                    None => {
                        for eid in ids {
                            if let Some(e) = self.doc.element_mut(eid) {
                                e.layer = id;
                            }
                        }
                    }
                }
                self.say("moved", Tone::Note);
            }
            // The drawing order of the cursor's shape, as in the diagram: ] [ a step, and
            // after g all the way.
            KeyCode::Char('g') => st.g = !st.g,
            KeyCode::Char(c @ (']' | '[')) => {
                let all = std::mem::take(&mut st.g);
                self.order(match (c, all) {
                    (']', true) => Order::Front,
                    (']', false) => Order::Forward,
                    (_, true) => Order::Back,
                    (_, false) => Order::Backward,
                });
            }
            KeyCode::Char('n') => st.editing = Some((layers::Naming::New, String::new())),
            KeyCode::Char('r') | KeyCode::Char('i') => {
                let name = self.doc.layer(id).map(|l| l.name.clone()).unwrap_or_default();
                st.editing = Some((layers::Naming::Rename, name));
            }
            KeyCode::Char('J') => {
                self.checkpoint();
                self.doc.shift_layer(id, -1);
                if let Some(st) = &mut self.layers {
                    st.select(id, &self.doc);
                }
            }
            KeyCode::Char('K') => {
                self.checkpoint();
                self.doc.shift_layer(id, 1);
                if let Some(st) = &mut self.layers {
                    st.select(id, &self.doc);
                }
            }
            KeyCode::Char('d') => {
                let (els, rels) = self.doc.layer_count(id);
                self.checkpoint();
                match self.doc.remove_layer(id) {
                    Ok(()) => {
                        if let Some(st) = &mut self.layers {
                            st.sel = st.sel.min(self.doc.layers.len() - 1);
                        }
                        self.say(format!("layer removed — {els} shapes and {rels} relations moved to the layer beneath"), Tone::Note);
                    }
                    Err(why) => {
                        self.undo.pop();
                        self.say(why, Tone::Bad);
                    }
                }
            }
            _ => {}
        }
    }

    /// The sheet's keys. Stepped into a field, the letters are the value; out of one, they
    /// are the sheet's own commands.
    fn sheet_key(&mut self, k: KeyEvent) {
        let Some(sh) = &mut self.sheet else { return };
        if let Some(buf) = &mut sh.editing {
            match k.code {
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => buf.push(c),
                // Enter commits and stays on an invalid value; esc commits, or reverts one
                // that will not go — leaving is always allowed.
                KeyCode::Enter | KeyCode::Esc => {
                    let value = buf.clone();
                    let (Some(target), Some(f)) = (sh.target, sh.field()) else {
                        sh.editing = None;
                        return;
                    };
                    let name = f.name;
                    if value.trim() == f.value.trim() {
                        sh.editing = None;
                        return;
                    }
                    self.checkpoint();
                    match form::apply_for(&mut self.doc, target, name, &value, &self.selection) {
                        Ok(()) => {
                            if let Some(sh) = &mut self.sheet {
                                sh.editing = None;
                                sh.refresh(&self.doc);
                            }
                        }
                        Err(why) => {
                            self.undo.pop();
                            self.say(why, Tone::Bad);
                            if k.code == KeyCode::Esc
                                && let Some(sh) = &mut self.sheet
                            {
                                sh.editing = None;
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        match k.code {
            // A dialog is asked for, used and gone.
            KeyCode::Esc | KeyCode::Char('q') => self.sheet = None,
            KeyCode::Char(':') => {
                self.sheet = None;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('?') => self.help = Some(help::State::new()),
            KeyCode::Tab => sh.next_tab(true),
            KeyCode::BackTab => sh.next_tab(false),
            KeyCode::Char('j') | KeyCode::Down => sh.move_by(1),
            KeyCode::Char('k') | KeyCode::Up => sh.move_by(-1),
            KeyCode::Char('i') => sh.step_in(),
            KeyCode::Char('t') => sh.step_into_text(),
            KeyCode::Enter => {
                match sh.field().map(|f| (f.unit, f.name)) {
                    Some((form::Unit::Action, name)) => {
                        if let Some(target) = sh.target {
                            self.checkpoint();
                            match form::apply_for(&mut self.doc, target, name, "", &self.selection) {
                                Ok(()) => {
                                    self.say(format!("{name} — done"), Tone::Note);
                                    self.ensure_cursor();
                                    if let Some(sh) = &mut self.sheet {
                                        sh.refresh(&self.doc);
                                    }
                                }
                                Err(why) => {
                                    self.undo.pop();
                                    self.say(why, Tone::Bad);
                                }
                            }
                        }
                    }
                    Some((unit @ (form::Unit::Colour | form::Unit::Fill), name)) => {
                        if let Some(target) = sh.target {
                            let current = sh.field().and_then(|f| Colour::parse(&f.value));
                            let blank = if unit == form::Unit::Fill { "auto — the layer's own" } else { "none — the default look" };
                            self.colour = Some(colour::State::open(target, name, current, &self.recent_colours, blank));
                        }
                    }
                    Some(_) => sh.step_in(),
                    None => {}
                }
            }
            KeyCode::Char('h' | 'H' | 'l' | 'L') | KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') => {
                // Space flips a yes/no and is otherwise the same as l.
                let delta = if matches!(k.code, KeyCode::Char('h' | 'H') | KeyCode::Left) { -1 } else { 1 };
                // H/L on a number are ten single steps rather than one of ten, so a big step
                // stops at the limit — `apply`'s — instead of being refused short of it. On a
                // choice they are h/l: ten choices along is nowhere anyone is aiming for.
                let number = sh.field().is_some_and(|f| f.unit.is_number());
                let times = if matches!(k.code, KeyCode::Char('H' | 'L')) && number { form::Unit::BIG_STEP } else { 1 };
                let (Some(target), Some(name)) = (sh.target, sh.field().map(|f| f.name)) else { return };
                self.checkpoint();
                let mut moved = 0;
                for _ in 0..times {
                    let Some(value) = self.sheet.as_ref().and_then(|sh| sh.cycled(delta, &self.doc)) else { break };
                    match form::apply_for(&mut self.doc, target, name, &value, &self.selection) {
                        Ok(()) => {
                            moved += 1;
                            if let Some(sh) = &mut self.sheet {
                                sh.refresh(&self.doc);
                            }
                        }
                        Err(why) => {
                            if moved == 0 {
                                self.say(why, Tone::Bad);
                            }
                            break;
                        }
                    }
                }
                if moved == 0 {
                    self.undo.pop();
                }
            }
            _ => {}
        }
    }

    /// The colour picker's keys: it moves like the sheet, and what it picks goes through
    /// the same write as typing the name would.
    fn colour_key(&mut self, k: KeyEvent) {
        let Some(pk) = &mut self.colour else { return };
        let outcome = pk.key(k);
        self.colour_decided(outcome);
    }

    /// What a key or a click in the colour picker came to: still up, let go, or a colour
    /// taken — which is written through the form, as one undo step, like any other field.
    fn colour_decided(&mut self, outcome: colour::Outcome) {
        let Some(pk) = &mut self.colour else { return };
        match outcome {
            colour::Outcome::Open => {}
            colour::Outcome::Cancel => self.colour = None,
            colour::Outcome::Pick(c) => {
                let (target, field) = (pk.target, pk.field);
                self.colour = None;
                self.checkpoint();
                let value = c.map(Colour::name).unwrap_or_default();
                match form::apply_for(&mut self.doc, target, field, &value, &self.selection) {
                    Ok(()) => {
                        if let Some(c) = c {
                            self.recent_colours.retain(|r| *r != c);
                            self.recent_colours.insert(0, c);
                            self.recent_colours.truncate(colour::RECENT);
                        }
                        if let Some(sh) = &mut self.sheet {
                            sh.refresh(&self.doc);
                        }
                    }
                    Err(why) => {
                        self.undo.pop();
                        self.say(why, Tone::Bad);
                    }
                }
            }
        }
    }

    fn insert_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Esc | KeyCode::Enter => self.commit_insert(),
            KeyCode::Backspace => {
                if let Some(ins) = &mut self.insert {
                    ins.buf.pop();
                }
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(ins) = &mut self.insert {
                    ins.buf.push(c);
                }
            }
            _ => {}
        }
    }

    /// Ask: raise the question dialog, standing on the answer the question opens on.
    fn ask(&mut self, c: Confirm) {
        self.asking = ask::State::open(&self.question(&c));
        self.confirm = Some(c);
    }

    /// What a question says: its title, its answers and their letters, and the one the
    /// dialog opens on. The one place it is said — the draw, a key and a click all read it.
    ///
    /// The dialog opens on the answer that loses nothing wherever there is one: saving,
    /// over unsaved work, and keeping, for what is deleted from disk. A delete on the
    /// diagram opens on deleting — `u` puts it back, and `d` then enter is two keys.
    fn question(&self, c: &Confirm) -> ask::Question {
        let rows = |rows: &[(char, &str)]| rows.iter().map(|(key, what)| (*key, what.to_string())).collect::<Vec<_>>();
        let (title, detail, rows, open) = match c {
            Confirm::DeleteElement(id) => {
                let name = self.doc.element(*id).map(|e| e.display()).unwrap_or_default();
                let n = self.doc.incident(*id).len();
                (format!("delete {name:?} and {n} relation{}", if n == 1 { "" } else { "s" }), None, rows(&[('y', "delete"), (ask::NO, "keep it")]), 0)
            }
            Confirm::DeletePicked => (format!("delete {} picked elements and their relations", self.selection.len()), None, rows(&[('y', "delete"), (ask::NO, "keep them")]), 0),
            Confirm::CloseTab => (format!("close {:?} — unsaved changes", self.tab_name()), None, rows(&[('s', "save and close"), ('y', "close without saving"), (ask::NO, "keep it open")]), 0),
            Confirm::Discard(p) => {
                let verb = p.verb();
                (format!("{verb} — unsaved changes"), None, vec![('s', format!("save all, then {verb}")), ('y', format!("{verb} without saving")), (ask::NO, "keep working".to_string())], 0)
            }
            Confirm::DeleteWorkbenchEntry(entry) => {
                let title = match entry.kind {
                    crate::workbench::NodeKind::Folder => format!("delete the folder {:?} and everything in it, from disk", entry.name),
                    crate::workbench::NodeKind::Diagram => format!("delete {:?} from disk", entry.name),
                };
                (title, None, rows(&[('y', "delete from disk"), (ask::NO, "keep it")]), 1)
            }
            Confirm::DeleteDraft(_) => ("delete the draft".to_string(), Some("It is the only copy of that work.".to_string()), rows(&[('y', "delete"), (ask::NO, "keep it")]), 1),
            Confirm::Recover { said, .. } => (said.clone(), None, rows(&[('r', "restore it"), ('d', "delete it"), (ask::NO, "keep it for later")]), 0),
        };
        ask::Question { title, detail, rows, open }
    }

    fn confirm_key(&mut self, k: KeyEvent) {
        let Some(c) = self.confirm.take() else { return };
        // `dd` deletes the picked set: the second d is the yes.
        let again = c == Confirm::DeletePicked && matches!(k.code, KeyCode::Char('d') | KeyCode::Delete | KeyCode::Backspace);
        let key = if again { Some('y') } else { self.asking.key(&self.question(&c), k) };
        match key {
            Some(key) => self.answered(c, key),
            // A key that is no answer leaves the question standing.
            None => self.confirm = Some(c),
        }
    }

    /// What a question was answered, carried out — whether a key answered it or a click.
    /// Where saving is the answer it comes first, and what was asked about happens only if
    /// the save went through, so nothing is closed or quit on a write that failed.
    fn answered(&mut self, c: Confirm, key: char) {
        if key == ask::NO {
            let kept = match c {
                Confirm::CloseTab => "kept open",
                Confirm::Recover { .. } => "draft kept — :recover",
                _ => "cancelled",
            };
            self.say(kept, Tone::Note);
            return;
        }
        match (c, key) {
            (Confirm::DeleteElement(id), 'y') => self.delete_element(id),
            (Confirm::DeletePicked, 'y') => self.delete_picked(),
            (Confirm::CloseTab, 's') => {
                if self.write("") {
                    self.close_tab();
                }
            }
            (Confirm::CloseTab, 'y') => self.close_tab(),
            (Confirm::Discard(p), 's') => {
                if self.write_all() {
                    self.discard_then(p);
                }
            }
            (Confirm::Discard(p), 'y') => self.discard_then(p),
            (Confirm::DeleteWorkbenchEntry(entry), 'y') => self.workbench_delete(entry),
            (Confirm::DeleteDraft(file), 'y') => {
                crate::draft::delete(&file);
                // The next one, if there is one; the status line is this one's either way.
                self.offer_drafts();
                self.say("draft deleted", Tone::Note);
            }
            (Confirm::Recover { file, .. }, 'r') if self.dirty() => self.ask(Confirm::Discard(Pending::Restore(file))),
            (Confirm::Recover { file, .. }, 'r') => self.restore_draft(&file),
            (Confirm::Recover { file, .. }, 'd') => self.ask(Confirm::DeleteDraft(file)),
            _ => {}
        }
    }

    fn discard_then(&mut self, p: Pending) {
        match p {
            Pending::Quit => self.should_quit = true,
            Pending::Restore(file) => self.restore_draft(&file),
            Pending::New => self.new_document(),
            Pending::Open(path) => {
                if let Err(e) = self.open_path(path) {
                    self.say(e, Tone::Bad);
                }
            }
            Pending::Import(path) => {
                if let Err(e) = self.import_path(path) {
                    self.say(e, Tone::Bad);
                }
            }
        }
    }

    fn help_key(&mut self, k: KeyEvent) {
        let w = self.whereami();
        if self.help.as_ref().is_some_and(|h| h.searching()) {
            let h = self.help.as_mut().expect("open");
            match k.code {
                KeyCode::Esc => h.filter = None,
                KeyCode::Backspace => h.retype(|f| {
                    f.pop();
                }),
                KeyCode::Char(c) => h.retype(|f| f.push(c)),
                KeyCode::Down => h.move_by(1, &w),
                KeyCode::Up => h.move_by(-1, &w),
                KeyCode::Enter => self.run_picked(&w),
                _ => {}
            }
            return;
        }
        match k.code {
            KeyCode::Esc | KeyCode::Char('?') => self.help = None,
            KeyCode::Char('/') => {
                if let Some(h) = &mut self.help {
                    h.filter = Some(String::new());
                }
            }
            KeyCode::Char('j') | KeyCode::Down => {
                if let Some(h) = &mut self.help {
                    h.move_by(1, &w);
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                if let Some(h) = &mut self.help {
                    h.move_by(-1, &w);
                }
            }
            KeyCode::Enter => self.run_picked(&w),
            _ => {
                if let Some(cmd) = keymap::COMMANDS.iter().find(|c| c.prefix.is_none() && c.on.iter().any(|s| s.matches(&k))) {
                    self.run_cmd(cmd, (cmd.avail)(&w));
                }
            }
        }
    }

    fn run_picked(&mut self, w: &Where) {
        if let Some((cmd, avail)) = self.help.as_ref().and_then(|h| h.picked(w)) {
            self.run_cmd(cmd, avail);
        }
    }

    /// Run a command from the menu by replaying its keystrokes into the dispatcher, so there
    /// stays exactly one path through which anything happens.
    fn run_cmd(&mut self, cmd: &'static keymap::Cmd, avail: Avail) {
        match avail {
            Avail::No(why) => self.say(why, Tone::Bad),
            Avail::Yes if !cmd.runnable() => self.say(format!("{} — press it in the diagram", cmd.keys), Tone::Note),
            Avail::Yes => {
                self.help = None;
                for s in cmd.run {
                    self.on_key(s.event());
                }
            }
        }
    }

    fn palette_key(&mut self, k: KeyEvent) {
        let Some(p) = &mut self.palette else { return };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        // Opened out of a handle, the direction can still change: the same ^-chord that
        // opened it, or tab onto the compass and use the bare keys.
        if p.dir.is_some() {
            if let KeyCode::Char(c) = k.code
                && (ctrl || p.compass)
                && let Some(d) = palette::dir_of(c)
            {
                p.dir = Some(d);
                self.pending_port = Some(d);
                return;
            }
            if k.code == KeyCode::Tab || k.code == KeyCode::BackTab {
                p.compass = !p.compass;
                return;
            }
            if p.compass && k.code == KeyCode::Esc {
                p.compass = false;
                return;
            }
        }
        match k.code {
            KeyCode::Esc => {
                self.palette = None;
                self.pending_port = None;
                self.add_at = None;
            }
            KeyCode::Down | KeyCode::Tab => p.move_by(1),
            KeyCode::Up | KeyCode::BackTab => p.move_by(-1),
            KeyCode::Backspace => p.retype(|f| {
                f.pop();
            }),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => p.retype(|f| f.push(c)),
            KeyCode::Enter => {
                let (picked, via) = (p.picked(), p.via());
                let purpose = p.purpose;
                self.palette = None;
                match (picked, purpose) {
                    (Some(kind), palette::Purpose::Add) => {
                        let at = self.add_at.take();
                        self.add_kind(kind, at);
                    }
                    (Some(kind), palette::Purpose::Relate(_)) => {
                        if let Some(from) = self.cursor {
                            self.open_off_finish(from, kind, via);
                        }
                    }
                    (None, _) => {}
                }
            }
            _ => {}
        }
    }

    fn relpick_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char(':') {
            self.relpick = None;
            self.pending_label = None;
            self.cmdline = Some(cmdline::State::new(':'));
            return;
        }
        let Some(p) = &mut self.relpick else { return };
        match k.code {
            KeyCode::Esc => {
                self.relpick = None;
                self.pending_port = None;
                self.pending_ends = None;
                // Opened off a shape and not related after all: the shape stays, unlinked.
                if let Some(id) = self.pending_label.take() {
                    self.set_cursor(id);
                    self.start_insert(Target::Element(id));
                }
            }
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => p.move_by(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => p.move_by(-1),
            KeyCode::Enter => {
                if let Some((kind, verdict)) = p.picked() {
                    self.apply_relpick(kind, verdict);
                }
            }
            _ => {}
        }
    }

    /// The workbenches dialog's keys: what is typed goes into the field the keys are on,
    /// tab and the arrows go to the other, and enter sets the two — from the first field
    /// it goes on to the second, so two paths are two enters. Esc leaves them as they were;
    /// on the dialog a run started with, which is required, a second esc quits instead.
    fn prefs_key(&mut self, k: KeyEvent) {
        let Some(p) = &mut self.prefs else { return };
        match k.code {
            KeyCode::Esc if !p.required => self.prefs = None,
            KeyCode::Esc if p.leaving => self.should_quit = true,
            KeyCode::Esc => {
                p.leaving = true;
                p.error = Some("both workbenches are required — esc again quits".into());
            }
            KeyCode::Tab | KeyCode::Down => p.move_by(1),
            KeyCode::BackTab | KeyCode::Up => p.move_by(-1),
            KeyCode::Enter if p.sel == 0 && p.paths[1].trim().is_empty() => p.move_by(1),
            KeyCode::Enter => self.submit_workbenches(),
            KeyCode::Backspace => p.retype(None),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => p.retype(Some(c)),
            _ => {}
        }
    }

    /// The two paths on the dialog, set — or said, on the dialog, to be no good.
    fn submit_workbenches(&mut self) {
        let Some(p) = &self.prefs else { return };
        let (paths, required) = (p.paths.clone(), p.required);
        match self.set_workbenches(&paths[0], &paths[1]) {
            Ok(()) => {
                self.prefs = None;
                // The run that was waiting for them goes where it would have gone.
                if required {
                    self.open_home();
                    self.offer_drafts();
                }
            }
            Err(why) => {
                if let Some(p) = &mut self.prefs {
                    p.error = Some(why);
                }
            }
        }
    }

    /// The two workbenches as the config file had them when the app started — home, then
    /// personal — and as the environment has them (`HOME_WORKBENCH`, `PERSONAL_WORKBENCH`):
    /// taken as arguments, not read here, so that a test need not set a variable the whole
    /// process shares. Empty is unset, for all four.
    pub fn remember_workbench_pair(&mut self, config: [Option<String>; 2], env: [Option<String>; 2]) {
        let folder = |s: Option<String>| s.filter(|h| !h.trim().is_empty()).map(PathBuf::from);
        let ([home, personal], [home_env, personal_env]) = (config.map(folder), env.map(folder));
        (self.home, self.personal, self.home_env, self.personal_env) = (home, personal, home_env, personal_env);
    }

    /// Where the home workbench is: the environment's, before the config file's — it is
    /// the more deliberate of the two, set for this shell.
    fn home_workbench(&self) -> Option<&Path> {
        self.home_env.as_deref().or(self.home.as_deref())
    }

    /// Where the personal workbench is, the same way.
    fn personal_workbench(&self) -> Option<&Path> {
        self.personal_env.as_deref().or(self.personal.as_deref())
    }

    /// Which of the two workbenches a folder is, if it is one of them.
    fn which_workbench(&self, root: &Path) -> Option<&'static str> {
        let is = |w: Option<&Path>| w.is_some_and(|w| w == root || w.canonicalize().is_ok_and(|c| c == root));
        if is(self.home_workbench()) {
            Some("home")
        } else if is(self.personal_workbench()) {
            Some("personal")
        } else {
            None
        }
    }

    /// What stands between the app and its two workbenches, if anything does: one not set,
    /// or one whose folder is not there now — a drive not mounted, a checkout moved. Said
    /// on the dialog that asks for them. (A folder that has gone is not quietly made again
    /// here: an empty folder conjured where the team's workbench should be would look like
    /// the work was gone. Typed on the dialog, it is made, because it was asked for.)
    fn workbenches_wanting(&self) -> Option<String> {
        for (name, at, var, from_env) in [
            ("home", self.home_workbench(), crate::config::HOME_WORKBENCH, self.home_env.is_some()),
            ("personal", self.personal_workbench(), crate::config::PERSONAL_WORKBENCH, self.personal_env.is_some()),
        ] {
            match at {
                None => return Some(format!("select a {name} workbench")),
                Some(p) if !p.is_dir() && from_env => return Some(format!("{name} workbench folder not found: {} — change {var} in the environment", p.display())),
                Some(p) if !p.is_dir() => return Some(format!("{name} workbench folder not found: {} — type its path", p.display())),
                Some(_) => {}
            }
        }
        None
    }

    /// Started with nothing named: to the home workbench, if both workbenches are set and
    /// there — past the title screen, its panel up, what was left open in it open again.
    /// `false` when either is wanting, and nothing is opened.
    pub fn open_home(&mut self) -> bool {
        if self.workbenches_wanting().is_some() {
            return false;
        }
        let Some(home) = self.home_workbench().map(Path::to_path_buf) else { return false };
        self.loading = false;
        self.open_workbench(home);
        true
    }

    /// What a run started with nothing named does first: open to the home workbench — or,
    /// while either workbench is wanting, raise the dialog that asks for the two and cannot
    /// be closed without them. There is no start dialog any more: there is nothing to
    /// choose before the two workbenches are known, and nothing to ask once they are.
    pub fn boot(&mut self) {
        if self.open_home() {
            self.offer_drafts();
            return;
        }
        self.loading = false;
        self.open_prefs(true);
    }

    /// Raise the workbenches dialog on the two paths as the config file has them — or, for
    /// one not set yet, on somewhere sensible to put it — saying what is wanting.
    fn open_prefs(&mut self, required: bool) {
        let shown = |p: &Option<PathBuf>, suggest: &str| p.as_ref().map_or_else(|| suggest.to_string(), |p| p.display().to_string());
        let mut st = prefs::State::new([shown(&self.home, "~/shapes/home"), shown(&self.personal, "~/shapes/personal")], required);
        // A path suggested is not a path set: the keys start on the first one still to say.
        st.sel = if self.home.is_none() { 0 } else if self.personal.is_none() { 1 } else { 0 };
        st.env = [self.home_env.clone(), self.personal_env.clone()];
        st.error = self.workbenches_wanting();
        self.prefs = Some(st);
    }

    /// Set the two workbenches from two paths as typed: a `~` is the home folder, a folder
    /// not there is made, and both are kept in the config file as their canonical paths.
    /// The one place they are changed. Refused, with what to do instead, when one is
    /// blank, when they are the same folder, or when one is inside the other — the panel
    /// lists everything under its folder, so a workbench inside a workbench would show
    /// one's diagrams as the other's.
    fn set_workbenches(&mut self, home: &str, personal: &str) -> Result<(), String> {
        let here = std::env::current_dir().unwrap_or_default();
        let mut made = Vec::new();
        for (name, typed) in [("home", home), ("personal", personal)] {
            if typed.trim().is_empty() {
                return Err(format!("type a folder path for the {name} workbench"));
            }
            let path = crate::workbench::typed_folder(typed, &here, crate::workbench::home());
            if path.is_file() {
                return Err(format!("{} is a file — type a folder path for the {name} workbench", path.display()));
            }
            std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            made.push(path.canonicalize().unwrap_or(path));
        }
        let (home, personal) = (made.remove(0), made.remove(0));
        if home == personal {
            return Err("choose two different folders".into());
        }
        if home.starts_with(&personal) || personal.starts_with(&home) {
            return Err("one folder is inside the other — choose two separate folders".into());
        }
        crate::config::set_workbenches(&home, &personal).map_err(|why| format!("not kept: {why}"))?;
        self.say(format!("workbenches saved — home: {}  personal: {}", home.display(), personal.display()), Tone::Good);
        (self.home, self.personal) = (Some(home), Some(personal));
        // The panel that is up says which of the two it is, by where they now are.
        let which = self.workbench_root.clone().and_then(|root| self.which_workbench(&root));
        if let Some(st) = &mut self.workbench {
            st.which = which;
        }
        Ok(())
    }

    /// `:home` and `:personal`: switch to that workbench — its panel up, what was left open
    /// in it open again, as opening any workbench does.
    fn go_workbench(&mut self, personal: bool) {
        let (name, at) = if personal { ("personal", self.personal_workbench()) } else { ("home", self.home_workbench()) };
        match at.map(Path::to_path_buf) {
            Some(path) => self.open_workbench(path),
            None => self.say(format!("no {name} workbench is set — select one in :preferences"), Tone::Bad),
        }
    }

    /// `U` on a row of the personal workbench: promote it into home — the diagram, or the
    /// folder and all in it, moved to the same place under home's folder, so that what was
    /// worked out in private becomes part of the shared model and is no longer in two
    /// places to drift apart. A tab open on it follows it, as with any move. Refused where
    /// home already has one of that name: promoting must never write over the model of
    /// record.
    fn workbench_promote(&mut self, entry: crate::workbench::Entry) {
        let (Some(home), Some(personal)) = (self.home_workbench().map(Path::to_path_buf), self.personal_workbench().map(Path::to_path_buf)) else {
            self.say("select a home and a personal workbench in :preferences before promoting", Tone::Bad);
            return;
        };
        let root = self.workbench_root.clone().unwrap_or_default();
        if self.which_workbench(&root) != Some("personal") {
            self.say("promote from the personal workbench — :personal switches to it", Tone::Bad);
            return;
        }
        // The same folders under home as it is under here.
        let personal = personal.canonicalize().unwrap_or(personal);
        let within = entry.path.parent().and_then(|dir| dir.strip_prefix(&personal).ok()).map(Path::to_path_buf).unwrap_or_default();
        let dest = home.join(within);
        if let Err(e) = std::fs::create_dir_all(&dest) {
            self.say(format!("{}: {e}", dest.display()), Tone::Bad);
            return;
        }
        self.workbench_move_saying(entry, dest, "promoted to home — :home switches to it");
    }

    fn tabpick_key(&mut self, k: KeyEvent) {
        let Some(p) = &mut self.tabpick else { return };
        // `:` still reaches the command line from here, as it does from every dialog — but
        // only before a name is begun: after that it is a character of the name.
        if k.code == KeyCode::Char(':') && p.name.is_empty() {
            self.tabpick = None;
            self.cmdline = Some(cmdline::State::new(':'));
            return;
        }
        p.error = None;
        match k.code {
            KeyCode::Esc => self.tabpick = None,
            // The letters are the name's, so the kind is the arrows' and tab's.
            KeyCode::Down | KeyCode::Tab => p.move_by(1),
            KeyCode::Up | KeyCode::BackTab => p.move_by(-1),
            KeyCode::Enter => {
                // The name is required here: nothing is made, and so nothing is left
                // called "diagram N", until it is typed.
                let Some(name) = p.named().map(str::to_string) else {
                    p.error = Some("type a name".into());
                    return;
                };
                let view = p.picked();
                let into = match &p.makes {
                    tabpick::Makes::Tab => None,
                    tabpick::Makes::File => Some(None),
                    tabpick::Makes::FileIn(dir) => Some(Some(dir.clone())),
                };
                if let Some(into) = into {
                    // A name the folder already has is said on the dialog, which stays
                    // up for another.
                    match self.new_diagram_file(&name, view, into) {
                        Ok(()) => self.tabpick = None,
                        Err(why) => {
                            if let Some(p) = &mut self.tabpick {
                                p.error = Some(why);
                            }
                        }
                    }
                    return;
                }
                self.tabpick = None;
                self.new_tab(view);
                self.tabs[self.tab].name = name;
                self.say(format!("new {} tab: {}", view.badge(), self.tab_name()), Tone::Good);
            }
            KeyCode::Backspace => p.retype(None),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => p.retype(Some(c)),
            _ => {}
        }
    }

    fn cmdline_key(&mut self, k: KeyEvent) {
        let Some(cl) = &mut self.cmdline else { return };
        match k.code {
            KeyCode::Esc => self.cmdline = None,
            KeyCode::Backspace => {
                if cl.backspace() {
                    self.cmdline = None;
                }
            }
            KeyCode::Up => cl.recall_prev(&self.cmd_history),
            KeyCode::Down => cl.recall_next(&self.cmd_history),
            KeyCode::Tab | KeyCode::BackTab => {
                if cl.prompt == ':' {
                    let list = excmd::candidates(cl.tab_prefix());
                    cl.cycle_to(&list, k.code == KeyCode::Tab);
                }
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => cl.push(c),
            KeyCode::Enter => {
                let prompt = cl.prompt;
                let line = cl.submit();
                self.cmdline = None;
                match prompt {
                    '/' => {
                        if !line.trim().is_empty() {
                            self.search = Some(line.trim().to_string());
                            self.search_step(true);
                            self.follow_camera();
                        }
                    }
                    _ => {
                        if !line.trim().is_empty() {
                            self.cmd_history.retain(|h| h != &line);
                            self.cmd_history.push(line.clone());
                            if self.cmd_history.len() > cmdline::MAX_HISTORY {
                                self.cmd_history.remove(0);
                            }
                            self.run_excmd(line);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // ─── drafts ─────────────────────────────────────────────────────────────

    /// How long the loop may wait for a key before a draft is due — `None` when there is
    /// nothing to write, and the loop waits as long as it likes. Called once a turn of the
    /// loop, and it is where a change is noticed: by comparing, as dirtiness is, so that an
    /// undo back to what the last draft held is not a change.
    pub fn draft_wait(&mut self, now: Instant) -> Option<Duration> {
        self.drafts.as_ref()?;
        let is = self.serialized();
        // Nothing to keep: the session is as its files are, and has no draft to bring up
        // to date. A session that has one keeps it current until it is cleared, clean or
        // not — `saved` is reset by saving a single file (see `draft_seen`).
        let wanted = is != self.saved || self.draft.as_ref().is_some_and(|d| d.written());
        if is != self.draft_seen {
            self.draft_seen = is;
            let first = self.draft_pending.map_or(now, |(first, _)| first);
            self.draft_pending = Some((first, now));
        }
        if !wanted {
            self.draft_pending = None;
        }
        let (first, last) = self.draft_pending?;
        Some((last + DRAFT_PAUSE).min(first + DRAFT_LONGEST).saturating_duration_since(now))
    }

    /// Write the session's draft, as it stands. The loop calls this when [`Self::draft_wait`]
    /// runs out with no key pressed.
    pub fn write_draft(&mut self) {
        self.draft_pending = None;
        let Some(dir) = self.drafts.clone() else { return };
        let draft = crate::draft::Draft::of(&self.workspace(), self.path.clone(), self.workbench_root.clone(), self.tabs.iter().map(|t| t.source.clone()).collect());
        let written = match &self.draft {
            Some(session) => session.write(&draft),
            None => crate::draft::Session::begin(&dir).and_then(|session| {
                let written = session.write(&draft);
                self.draft = Some(session);
                written
            }),
        };
        if let Err(e) = written
            && !self.draft_refused
        {
            self.draft_refused = true;
            self.say(format!("draft not written to {}: {e} — save with :w", dir.display()), Tone::Bad);
        }
    }

    /// The draft written one last time, as the app goes down some way other than a quit —
    /// a panic, a terminal that has gone. Whether a draft is on disk to be restored.
    pub fn keep_draft(&mut self) -> bool {
        if self.drafts.is_some() && (self.dirty() || self.draft.as_ref().is_some_and(|d| d.written())) {
            self.write_draft();
        }
        self.draft.as_ref().is_some_and(|d| d.written())
    }

    /// Take this session's draft away: what it held is in its files, or was thrown away
    /// by choice.
    fn clear_draft(&mut self) {
        if let Some(session) = &self.draft {
            session.clear();
        }
        self.draft_pending = None;
    }

    /// A quit: nothing is left to restore, and the session lets go of its name.
    pub fn end_draft(&mut self) {
        self.clear_draft();
        self.draft = None;
    }

    /// After a save that leaves the draft in place: write it again. The draft records when
    /// each file was last changed on disk, to say which have changed since, and a save has
    /// just changed one — left alone, the draft would call the user's own save a change.
    fn redraft(&mut self) {
        if self.draft.as_ref().is_some_and(|d| d.written()) {
            self.draft_seen.clear();
        }
    }

    /// Ask about the newest draft that no running session is writing: restore it, delete
    /// it, or leave it. `false` when there is none.
    pub fn offer_drafts(&mut self) -> bool {
        let Some(dir) = &self.drafts else { return false };
        let Some((file, draft)) = crate::draft::orphans(dir).into_iter().next() else { return false };
        let tabs = draft.tabs();
        let stale = draft.stale();
        let changed = if stale.is_empty() { String::new() } else { format!(", {} changed on disk since", stale.join(", ")) };
        let said = format!("draft from {}: {tabs} tab{}{changed}", draft.age(), if tabs == 1 { "" } else { "s" });
        self.ask(Confirm::Recover { file, said });
        true
    }

    /// Put a draft back as the session: its tabs, the file each belongs to, the workbench
    /// it was in. Nothing is written to a diagram's file — what comes back is unsaved, and
    /// `:w` is still the only thing that saves it.
    fn restore_draft(&mut self, file: &Path) {
        let read = std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|text| serde_json::from_str::<crate::draft::Draft>(&text).map_err(|e| e.to_string()));
        let draft = match read {
            Ok(draft) => draft,
            Err(why) => return self.say(format!("draft not restored: {why}"), Tone::Bad),
        };
        let ws = match persistence::from_value(draft.workspace.clone(), "diagram 1".into()) {
            Ok((ws, _)) => ws,
            Err(why) => return self.say(format!("draft not restored: {why}"), Tone::Bad),
        };
        let stale = draft.stale();
        if let Some(root) = draft.workbench.as_ref().filter(|root| self.workbench_root.as_ref() != Some(*root) && root.is_dir()) {
            self.open_workbench(root.clone());
        }
        self.load_workspace(ws);
        for (slot, source) in self.tabs.iter_mut().zip(draft.sources) {
            slot.source = source;
        }
        self.path = draft.path;
        // None of it is on disk: whatever the session is compared against, it differs.
        self.saved = String::new();
        // This session's own draft first, and the one restored is deleted only once that
        // is on disk — there is no moment with the work in memory alone.
        self.write_draft();
        if self.draft.as_ref().is_some_and(|d| d.written()) {
            crate::draft::delete(file);
        }
        match stale.as_slice() {
            [] => self.say("draft restored — not saved until :w", Tone::Note),
            names => self.say(format!("draft restored — {} changed on disk since: :w replaces what is there", names.join(", ")), Tone::Note),
        }
    }

    // ─── ex-commands ────────────────────────────────────────────────────────

    pub fn run_excmd(&mut self, line: String) {
        let (word, bang, arg) = excmd::parse(&line);
        if word.is_empty() {
            return;
        }
        let Some(cmd) = excmd::resolve(&word) else {
            self.say(format!("not a command: {word} — :help commands"), Tone::Bad);
            return;
        };
        match cmd.op {
            excmd::Op::Write => {
                self.write(&arg);
            }
            excmd::Op::WriteAll => {
                self.write_all();
            }
            excmd::Op::WqAll => {
                if self.write_all() {
                    self.should_quit = true;
                }
            }
            excmd::Op::Wq => {
                if self.write(&arg) {
                    self.should_quit = true;
                }
            }
            excmd::Op::Quit => {
                if self.dirty() && !bang {
                    self.ask(Confirm::Discard(Pending::Quit));
                } else {
                    self.should_quit = true;
                }
            }
            excmd::Op::Recover => {
                if !self.offer_drafts() {
                    self.say("no drafts to recover", Tone::Note);
                }
            }
            excmd::Op::New => {
                if self.dirty() && !bang {
                    self.ask(Confirm::Discard(Pending::New));
                } else {
                    self.new_document();
                }
            }
            excmd::Op::NewDiagram => {
                if let Err(why) = self.new_diagram_file(arg.trim(), View::default(), None) {
                    self.say(why, Tone::Bad);
                }
            }
            excmd::Op::Open => {
                if arg.is_empty() {
                    self.say("usage: :open <path>", Tone::Bad);
                    return;
                }
                let path = PathBuf::from(arg);
                if self.dirty() && !bang {
                    self.ask(Confirm::Discard(Pending::Open(path)));
                } else if let Err(e) = self.open_path(path) {
                    self.say(e, Tone::Bad);
                }
            }
            excmd::Op::Import => {
                // No path yet: a folder to find one in.
                if arg.is_empty() {
                    self.importdlg = Some(importdlg::State::new());
                    return;
                }
                let path = PathBuf::from(arg);
                // An ontology export replaces nothing that is open, so there is nothing
                // unsaved for it to ask about.
                if self.dirty() && !bang && !is_ontology_export(&path) {
                    self.ask(Confirm::Discard(Pending::Import(path)));
                } else if let Err(e) = self.import_path(path) {
                    self.say(e, Tone::Bad);
                }
            }
            excmd::Op::Add => {
                if arg.is_empty() {
                    self.palette = Some(palette::State::new(self.doc.metadata.view));
                } else {
                    match ShapeKind::parse(&arg) {
                        Some(kind) => self.add_kind(kind, None),
                        None => self.say(format!("no such kind: {arg} — tab completes them, :help layers lists them"), Tone::Bad),
                    }
                }
            }
            excmd::Op::Idiom => {
                let view = self.doc.metadata.view;
                if arg.is_empty() {
                    // An idiom is drawn in a layer's lines, so the list is this layer's.
                    let names: Vec<&str> = idiom::IDIOMS.iter().filter(|i| i.view == view).map(|i| i.name).collect();
                    if names.is_empty() {
                        self.say(format!("no idioms on a {} diagram — idioms are for the layers of an architecture tab; :help idioms", view.name()), Tone::Note);
                    } else {
                        self.say(format!("idioms on the {} layer: {} — :idiom <name>, or :help idioms", view.name(), names.join(", ")), Tone::Note);
                    }
                    return;
                }
                match idiom::find(&arg) {
                    // An idiom is its layer's lines, so it is stamped on its layer: asking for
                    // one from another layer goes there first. A whiteboard has no layers to
                    // go to.
                    Some(i) if !self.layers().0.contains(&i.view) => {
                        self.say(format!("{} is drawn on the {} layer of an architecture tab — :tabnew architecture", i.name, i.view.name()), Tone::Bad);
                    }
                    Some(i) => {
                        // Each layer the idiom draws on gets its part, as one undo step on
                        // that layer; then, with everything in place, the references
                        // between them — part of the same step on the layer that makes them.
                        let views = self.layers().0;
                        let index = |l: crate::ontology::Layer| views.iter().position(|v| *v == View::of(l));
                        let mut placed = Vec::new();
                        for layer in i.layers() {
                            let Some(at) = index(layer) else { continue };
                            self.switch_layer(at);
                            let origin = match self.doc.bounds() {
                                Some((bx, _, _, bb)) => (bx, bb + layout::GUT_Y * 2.0),
                                None => (2.0, 2.0),
                            };
                            self.checkpoint();
                            placed.extend(idiom::stamp(&mut self.doc, i, origin));
                        }
                        for layer in i.layers() {
                            let Some(at) = index(layer) else { continue };
                            self.switch_layer(at);
                            idiom::refer(&mut self.doc, i, &placed);
                            // And room for them, as when `R` makes one — in this layer's
                            // one undo step, with the shapes it gives room to.
                            let rooms: Vec<(ElementId, Vec<String>)> = {
                                let said = self.referred();
                                self.doc.elements.iter().filter(|e| !e.refs.is_empty()).map(|e| (e.id, said.iter().filter(|r| r.from == e.id).map(|r| r.name.clone().unwrap_or_default()).collect())).collect()
                            };
                            for (id, names) in rooms {
                                self.doc.make_room(id, &names);
                            }
                        }
                        // And end on the layer the idiom is named for, on its first shape.
                        if let Some(at) = self.layers().0.iter().position(|v| *v == i.view) {
                            self.switch_layer(at);
                        }
                        let here = self.doc.metadata.view.layer();
                        if let Some((_, first)) = placed.iter().find(|(_, r)| Some(r.layer) == here) {
                            self.set_cursor(first.id);
                        }
                        self.follow_camera();
                        let across = match i.layers().len() {
                            1 => String::new(),
                            n => format!(" — on {n} layers; gl turns through them"),
                        };
                        self.say(format!("stamped {} — {}{across}", i.name, i.tagline), Tone::Good);
                    }
                    None => self.say(format!("no such idiom: {arg} — :idiom lists them"), Tone::Bad),
                }
            }
            excmd::Op::Layout => {
                if self.doc.elements.is_empty() {
                    self.say("nothing to arrange yet", Tone::Bad);
                    return;
                }
                match arg.as_str() {
                    "" | "flow" => {
                        let pos = layout::flow(&self.doc);
                        self.apply_layout(pos);
                        self.say("arranged by flow", Tone::Good);
                    }
                    "kinds" => {
                        let pos = layout::kinds(&self.doc);
                        self.apply_layout(pos);
                        self.say("arranged by kind", Tone::Good);
                    }
                    other => self.say(format!("unknown layout: {other} — flow or kinds"), Tone::Bad),
                }
            }
            excmd::Op::Lint => self.lint(),
            excmd::Op::Refer => self.open_refpick(),
            excmd::Op::Trace => self.open_trace(),
            excmd::Op::Frame => self.frame_of_cursor(arg.trim()),
            excmd::Op::Problems => self.open_problems(),
            excmd::Op::Planes => self.planes_preview_of(&arg),
            excmd::Op::Legend => self.toggle_legend(),
            excmd::Op::Layer => {
                let (views, showing) = self.layers();
                if arg.is_empty() {
                    let v = views[showing];
                    let rest: Vec<&str> = views.iter().filter(|o| **o != v).map(|o| o.name()).collect();
                    self.say(
                        match rest.is_empty() {
                            true => format!("a {} tab — {}", v.name(), v.tagline()),
                            false => format!("on {} — {}; :view {}", v.name(), v.tagline(), rest.join(" / ")),
                        },
                        Tone::Note,
                    );
                    return;
                }
                match View::parse(&arg) {
                    Some(v) => self.look_at(v),
                    None => self.say(format!("no such layer: {arg} — {}", View::FIVE.iter().map(|v| v.name()).collect::<Vec<_>>().join(", ")), Tone::Bad),
                }
            }
            excmd::Op::Title => {
                self.checkpoint();
                self.doc.metadata.title = if arg.is_empty() { None } else { Some(arg.clone()) };
                self.say(if arg.is_empty() { "title cleared".to_string() } else { format!("titled {arg:?}") }, Tone::Good);
            }
            excmd::Op::Export => {
                // Bare, the dialog; with a path, the format its extension names, at the
                // defaults — the way :w with a path skips the question.
                if arg.is_empty() {
                    self.export = Some(exportdlg::State::new(self.tab_name(), self.doc.metadata.page.grid, &self.renders_folder()));
                    return;
                }
                let path = PathBuf::from(&arg);
                let Some(format) = crate::export::Format::of_path(&path) else {
                    self.say("which format? name the file .png, .svg, .pdf, .drawio or .html — or :export alone for the dialog", Tone::Bad);
                    return;
                };
                let o = crate::export::Options { format, grid: self.doc.metadata.page.grid, ..crate::export::Options::default() };
                self.export_now(&o, &path);
            }
            excmd::Op::TabNew => {
                let (kind, name) = match arg.split_once(char::is_whitespace) {
                    Some((k, n)) => (k.trim(), n.trim()),
                    None => (arg.as_str(), ""),
                };
                let view = match kind {
                    "" => {
                        self.tabpick = Some(tabpick::State::new());
                        return;
                    }
                    "freeform" | "f" => View::Freeform,
                    "frame" | "fr" => View::Frame,
                    "architecture" | "a" | "arch" => View::Data,
                    other => {
                        self.say(format!("a tab is architecture, frame or freeform, not {other:?}"), Tone::Bad);
                        return;
                    }
                };
                self.new_tab(view);
                if !name.is_empty() {
                    self.tabs[self.tab].name = name.to_string();
                }
                self.say(format!("new {} tab: {}", view.kind(), self.tab_name()), Tone::Good);
            }
            excmd::Op::TabRename => {
                if arg.is_empty() {
                    self.say("usage: :tabrename <name>", Tone::Bad);
                    return;
                }
                self.tabs[self.tab].name = arg.clone();
                self.say(format!("tab renamed to {arg:?}"), Tone::Good);
            }
            excmd::Op::TabClose => {
                // Anything drawn on any of the tab's layers, not only the one on screen: an
                // architecture tab turned to an empty layer used to close without a word.
                let drawn = self.layer_docs().iter().any(|d| !d.elements.is_empty());
                if self.tabs.len() > 1 && drawn && self.dirty() && !bang {
                    self.ask(Confirm::CloseTab);
                } else {
                    self.close_tab();
                }
            }
            excmd::Op::Tab => match arg.parse::<usize>() {
                Ok(n) if n >= 1 && n <= self.tabs.len() => self.switch_tab(n - 1),
                _ => self.say(format!("which tab? 1 to {}", self.tabs.len()), Tone::Bad),
            },
            excmd::Op::Tabs => {
                let list: Vec<String> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| format!("{}{} {}", i + 1, if i == self.tab { "*" } else { "" }, t.name))
                    .collect();
                self.say(format!("tabs: {} — :tab N, gt / gT", list.join(" · ")), Tone::Note);
            }
            excmd::Op::Grid => {
                let on = match arg.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => !self.doc.metadata.page.grid,
                };
                self.checkpoint();
                self.doc.metadata.page.grid = on;
                self.say(if on { "grid on" } else { "grid off — :diagram has the diagram's other settings" }, Tone::Note);
            }
            excmd::Op::Render => {
                let mut words = arg.split_whitespace();
                let Some(out) = words.next() else {
                    self.say("usage: :render <out.png> [px] [font path]", Tone::Bad);
                    return;
                };
                let px: f32 = words.next().and_then(|p| p.parse().ok()).unwrap_or(20.0);
                let font = words.next();
                let o = crate::export::Options { grid: self.doc.metadata.page.grid, font: font.map(str::to_string), ..crate::export::Options::default() };
                match crate::render::to_png(&self.doc, &o, px, std::path::Path::new(out)) {
                    Ok((cw, ch, w, h)) => self.say(format!("rendered {cw}x{ch} cells → {w}x{h} px → {out}"), Tone::Good),
                    Err(e) => self.say(e, Tone::Bad),
                }
            }
            excmd::Op::Props => match self.props.take() {
                Some(_) => {}
                None => self.open_props(),
            },
            excmd::Op::Preferences => self.open_prefs(false),
            excmd::Op::Home => self.go_workbench(false),
            excmd::Op::Personal => self.go_workbench(true),
            excmd::Op::Stack => {
                self.layers = match self.layers.take() {
                    Some(_) => None,
                    None => Some(layers::State::new(&self.doc)),
                };
            }
            excmd::Op::Sheet => {
                self.sheet = match self.sheet.take() {
                    Some(_) => None,
                    None => Some(sheet::State::open(&self.doc, self.sheet_target(), &self.selection)),
                };
            }
            excmd::Op::Diagram => {
                let mut sh = sheet::State::open(&self.doc, Some(Target::Diagram), &[]);
                sh.pinned = true;
                self.sheet = Some(sh);
            }
            excmd::Op::Ink => {
                let word = arg.trim().to_ascii_lowercase();
                match (word.as_str(), wire::Ink::parse(&word)) {
                    ("", _) => self.say(format!("ink {} — :ink lines / braille", wire::ink().name()), Tone::Note),
                    (_, Some(i)) => {
                        wire::set_ink(i);
                        match crate::config::save(|c| c.ink = Some(i.name().into())) {
                            Ok(()) => self.say(format!("ink {} — kept in the config file", i.name()), Tone::Note),
                            Err(why) => self.say(format!("ink {} for this run — not kept: {why}", i.name()), Tone::Bad),
                        }
                    }
                    (other, None) => self.say(format!("ink is lines or braille, not {other:?}"), Tone::Bad),
                }
            }
            excmd::Op::Glyphs => {
                let word = arg.trim().to_ascii_lowercase();
                // `auto` is not a tier but a question, asked of the terminal now and again
                // at every start: the config keeps the word, not the answer.
                let chosen = match word.as_str() {
                    "" => None,
                    "auto" => Some((wire::Glyphs::detect(|k| std::env::var(k).ok()), wire::Said::Terminal, "auto")),
                    w => match wire::Glyphs::parse(w) {
                        Some(g) => Some((g, wire::Said::Command, g.name())),
                        None => return self.say(format!("glyphs is basic, rich or auto, not {w:?}"), Tone::Bad),
                    },
                };
                match chosen {
                    None => self.say(format!("glyphs {} — from {} — :glyphs basic / rich / auto", wire::glyphs().name(), wire::glyphs_said().name()), Tone::Note),
                    Some((g, said, keep)) => {
                        wire::set_glyphs(g, said);
                        let lines = if wire::ink() == wire::Ink::Lines { "" } else { " (it shows in :ink lines)" };
                        match crate::config::save(|c| c.glyphs = Some(keep.into())) {
                            Ok(()) => self.say(format!("glyphs {}{lines} — kept in the config file", g.name()), Tone::Note),
                            Err(why) => self.say(format!("glyphs {} for this run — not kept: {why}", g.name()), Tone::Bad),
                        }
                    }
                }
            }
            excmd::Op::Theme => {
                let word = arg.trim().to_ascii_lowercase();
                match word.as_str() {
                    "" => self.say(format!("theme {} — from {}; :theme dark / light / auto", theme::mode().name(), theme::source().name()), Tone::Note),
                    "dark" | "light" | "auto" => {
                        let (mode, from) = match theme::Mode::parse(&word) {
                            Some(m) => (m, theme::Source::Command),
                            None => theme::choose(None, None, std::env::var("COLORFGBG").ok().as_deref()),
                        };
                        theme::set_mode(mode, from);
                        match crate::config::save(|c| c.theme = Some(word.clone())) {
                            Ok(()) => self.say(format!("theme {} — kept in the config file", mode.name()), Tone::Note),
                            Err(why) => self.say(format!("theme {} for this run — not kept: {why}", mode.name()), Tone::Bad),
                        }
                    }
                    other => self.say(format!("theme is dark, light or auto, not {other:?}"), Tone::Bad),
                }
            }
            excmd::Op::Tree => {
                if self.model_tree.is_empty() {
                    self.say("no model tree — :import a Foundry ontology export first; it lists what the export holds", Tone::Bad);
                } else {
                    self.tree = match self.tree.take() {
                        Some(_) => None,
                        None => Some(tree::State::new()),
                    };
                }
            }
            excmd::Op::Workbench => {
                if arg.is_empty() {
                    self.toggle_workbench();
                } else {
                    let here = std::env::current_dir().unwrap_or_default();
                    self.open_workbench(crate::workbench::typed_folder(&arg, &here, crate::workbench::home()));
                }
            }
            excmd::Op::Debug => {
                self.debug = !self.debug;
                self.say(if self.debug { "debug panel on — :debug closes it" } else { "debug panel off" }, Tone::Note);
            }
            excmd::Op::Help => {
                let mut m = manual::State::new();
                if !arg.is_empty() && !m.goto_topic(&arg) {
                    self.say(format!("no help for {arg:?} — :help lists the topics"), Tone::Bad);
                    return;
                }
                self.manual = Some(m);
            }
        }
    }

    fn export_now(&mut self, o: &crate::export::Options, path: &std::path::Path) {
        let title = self.doc.metadata.title.clone().unwrap_or_else(|| self.tab_name().to_string());
        // An export is of one layer; what it refers to is on the others, so it is told.
        let o = &crate::export::Options { referred: self.referred(), ..o.clone() };
        match self.ready_for_render(path).and_then(|()| crate::export::write(&self.doc, &title, o, path)) {
            Ok(said) => self.say(format!("exported {said}"), Tone::Good),
            Err(e) => self.say(e, Tone::Bad),
        }
    }

    /// `V`: the tab as a PNG, in a scratch file, opened with whatever opens pictures here.
    /// The diagram sets the size, each shape its font; nothing is asked.
    fn preview(&mut self) {
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-preview-{}.png", exportdlg_slug(self.tab_name())));
        let o = crate::export::Options { referred: self.referred(), ..crate::export::Options::preview() };
        match crate::export::write(&self.doc, self.tab_name(), &o, &path) {
            Ok(said) => match crate::export::open_with_system(&path) {
                Ok(()) => self.say(format!("preview {said}"), Tone::Good),
                Err(e) => self.say(format!("rendered {said} — but {e}"), Tone::Bad),
            },
            Err(e) => self.say(e, Tone::Bad),
        }
    }

    fn export_key(&mut self, k: KeyEvent) {
        let Some(d) = &mut self.export else { return };
        if let Some(buf) = &mut d.editing {
            match k.code {
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => buf.push(c),
                KeyCode::Enter | KeyCode::Esc => {
                    let text = buf.clone();
                    if let Err(why) = d.commit(&text, &self.doc) {
                        if k.code == KeyCode::Esc {
                            d.editing = None;
                        }
                        self.say(why, Tone::Bad);
                    }
                }
                _ => {}
            }
            return;
        }
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.export = None,
            KeyCode::Char(':') => {
                self.export = None;
                self.cmdline = Some(cmdline::State::new(':'));
            }
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => d.move_by(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => d.move_by(-1),
            KeyCode::Char('i') => d.step_in(&self.doc),
            KeyCode::Char('h') | KeyCode::Left => d.cycle(-1),
            KeyCode::Char('l') | KeyCode::Right => d.cycle(1),
            KeyCode::Enter => {
                let (o, path) = (d.options.clone(), d.file.clone());
                self.export = None;
                self.export_now(&o, &path);
            }
            _ => {}
        }
    }

    fn write(&mut self, arg: &str) -> bool {
        // A bare `:w` on a tab the workbench opened (or made) knows where it belongs: back
        // in its own file, as a diagram opened any other way goes back to `self.path`.
        if arg.is_empty()
            && let Some(source) = self.tabs[self.tab].source.clone()
        {
            return self.write_workbench_source(&source);
        }
        let path = if arg.is_empty() { self.path.clone() } else { Some(PathBuf::from(arg)) };
        let Some(path) = path else {
            self.say("no file name — :w <path>", Tone::Bad);
            return false;
        };
        match persistence::save(&self.workspace(), &path) {
            Ok(()) => {
                self.saved = self.serialized();
                self.path = Some(path.clone());
                self.redraft();
                // A file written into the workbench's folder is the disk changing under it,
                // as much as one the panel made: what it draws is the workbench's from now.
                if self.workbench_root.as_ref().is_some_and(|root| path.canonicalize().is_ok_and(|p| p.starts_with(root))) {
                    self.rescan_workbench();
                }
                self.say(format!("saved {}", path.display()), Tone::Good);
                true
            }
            Err(e) => {
                self.say(format!("could not save {}: {e}", path.display()), Tone::Bad);
                false
            }
        }
    }

    /// `:wall`: every open diagram back in its own file. A workbench's tabs each belong to
    /// a file — `:w` saves the one on screen's — and the tabs that belong to none are the
    /// session's own file, if it has one. Says what could not be saved, and is `false`
    /// then, so that nothing quits on the strength of it.
    fn write_all(&mut self) -> bool {
        let mut sources: Vec<PathBuf> = Vec::new();
        for src in self.tabs.iter().filter_map(|t| t.source.clone()) {
            if !sources.contains(&src) {
                sources.push(src);
            }
        }
        let mut saved = 0;
        for src in &sources {
            if !self.write_workbench_source(src) {
                return false;
            }
            saved += 1;
        }
        // The tabs no file of the workbench's holds: the session's own file has them.
        let loose = (0..self.tabs.len()).any(|i| self.tabs[i].source.is_none() && !self.tab_is_blank(i));
        if loose {
            let Some(path) = self.path.clone() else {
                self.say(format!("saved {saved} — but {:?} has no file yet: :w <path> on it", self.tabs.iter().find(|t| t.source.is_none()).map_or("a tab", |t| t.name.as_str())), Tone::Bad);
                return false;
            };
            if let Err(e) = persistence::save(&self.workspace(), &path) {
                self.say(format!("could not save {}: {e}", path.display()), Tone::Bad);
                return false;
            }
            saved += 1;
        }
        self.saved = self.serialized();
        // Every open diagram is in its file: there is nothing left for a draft to hold.
        self.clear_draft();
        self.say(if saved == 0 { "nothing to save".to_string() } else { format!("saved {saved} file{}", if saved == 1 { "" } else { "s" }) }, Tone::Good);
        true
    }

    /// Every tab that came out of `source` — the whole family a file of several tabs was
    /// opened as, not only the one on screen — saved back into that file, showing whichever
    /// of them is in front. Saving the tab on screen alone would drop the others from the
    /// file on disk.
    fn write_workbench_source(&mut self, source: &Path) -> bool {
        let family: Vec<usize> = self.tabs.iter().enumerate().filter(|(_, t)| t.source.as_deref() == Some(source)).map(|(i, _)| i).collect();
        let current = family.iter().position(|&i| i == self.tab).unwrap_or(0);
        let all = self.workspace();
        let tabs: Vec<Tab> = family.iter().map(|&i| all.tabs[i].clone()).collect();
        // The mark is the file's and not the session's: what is on disk has it, and saving
        // the diagram again does not take it off.
        let deprecated = self.registry.as_ref().is_some_and(|r| r.deprecated.contains(source));
        match persistence::save(&Workspace { current, tabs, deprecated, ..all }, source) {
            Ok(()) => {
                // Saving one workbench file does not put every other tab of the session on
                // disk too. Calling the session settled all the same is what a plain `:w`
                // does, and what opening a workbench tab without asking already assumed.
                self.saved = self.serialized();
                self.redraft();
                // What is on disk under the root is what the registry is compiled from: an
                // element deleted from this file, or added to it, is in or out of the
                // workbench's elements from now, not from the next time the panel is raised.
                self.rescan_workbench();
                self.say(format!("saved {}", source.display()), Tone::Good);
                true
            }
            Err(e) => {
                self.say(format!("could not save {}: {e}", source.display()), Tone::Bad);
                false
            }
        }
    }

    // ─── drawing ────────────────────────────────────────────────────────────

    pub fn draw(&mut self, f: &mut Frame) {
        // The app owns its ground: every cell starts as the palette's, so a light palette is
        // light everywhere and not light text on whatever the terminal had.
        let whole = f.area();
        f.buffer_mut().set_style(whole, Style::new().bg(theme::t().ground));
        self.dialog_area = None;
        if self.loading {
            f.render_widget(splash::Splash, f.area());
            return;
        }
        if self.present {
            // The diagram alone: no header, no footer, no grid, no cursor — the picture as
            // `:render` writes it, at the terminal's own size.
            let refused: Vec<RelationId> = self.doc.lint().into_iter().map(|p| p.relation).collect();
            let chips = self.chips();
            f.render_widget(
                canvas::Scene {
                    doc: &self.doc,
                    cursor: None,
                    focus_rel: None,
                    focus_node: Node::Centre,
                    holding: None,
                    pulled: None,
                    picked: &[],
                    camera: self.camera,
                    zoom: self.z(),
                    letters: None,
                    insert: None,
                    refused: &refused,
                    reshape: None,
                    labels: true,
                    grid: false,
                    ink: wire::ink(),
                    glyphs: wire::glyphs(),
                    refs: &chips,
                    open_schema: None,
                    fills: true,
                },
                f.area(),
            );
            return;
        }
        // The header is a row, and a row more each time its tabs wrap; the diagram has what
        // is left.
        // Laid out once a frame, for the layout here and the drawing below: it counts what
        // the rules refuse, which is not something to do twice.
        let plan = self.header_plan(f.area().width);
        let header = plan.rows.min(f.area().height.saturating_sub(2).max(1));
        let [top, full, foot] = Layout::vertical([Constraint::Length(header), Constraint::Min(0), Constraint::Length(1)]).areas(f.area());
        // The workbench is a column down the left, and how it sits there says how long it
        // is staying. Pinned, it is part of the layout: the diagram and everything laid
        // over it have what is left, and nothing is hidden behind it. Not pinned, it was
        // raised to fetch something and lies over the diagram, which stays exactly where it
        // was — a panel that comes and goes must not shove the picture aside and back each
        // time. Either way it is clamped to the screen and never floats elsewhere.
        self.bench_room = full.width;
        let dock = self.workbench.as_ref().map(|_| Rect { width: self.bench_width.min(full.width), ..full });
        self.workbench_area = dock;
        let pinned = self.workbench.as_ref().is_some_and(|st| st.pinned);
        let full = dock.filter(|_| pinned).map_or(full, |d| Rect { x: d.right(), width: full.width - d.width, ..full });
        if let (Some(st), Some(area), true) = (&self.workbench, dock, pinned) {
            f.render_widget(workbench::Browser { state: st, registry: self.registry.as_ref() }, area);
        }
        // The sheet follows the cursor: point it at whatever is under the cursor now.
        let target = self.sheet_target();
        if let Some(sh) = &mut self.sheet
            && (sh.target != target || (target == Some(Target::Picked) && sh.picked != self.selection))
            && !(sh.pinned && sh.focused)
        {
            sh.pinned = false;
            sh.retarget(&self.doc, target, &self.selection);
        }
        // The drawing layers' browser docks on the right when there is room; on a narrow
        // terminal it floats over the diagram. A shape's schema and its properties are
        // dialogs by the shape, and take no room from the diagram.
        let docked = self.layers.is_some() && full.width >= sheet::DOCK_MIN;
        let body = if docked { Rect { width: full.width - sheet::DOCK_WIDTH, ..full } } else { full };
        self.view_origin = (body.x, body.y);
        if self.view_size != (body.width, body.height) {
            self.view_size = (body.width, body.height);
            self.follow_camera();
        }
        self.draw_header(f, top, plan);

        if let Some(m) = &mut self.manual {
            m.view = body.height.saturating_sub(2) as usize;
            // The pointer is the manual's while it is up — unless the command line is over it.
            let pointer = self.pointer.filter(|_| self.cmdline.is_none());
            f.render_widget(manual::Manual { state: m, pointer }, body);
            self.draw_footer(f, foot);
            return;
        }

        let refused: Vec<RelationId> = self.doc.lint().into_iter().map(|p| p.relation).collect();
        let chips = self.chips();
        let letters = if self.pending_prefix == Some(Prefix::F) { Some(self.letters()) } else { None };
        let insert = self.insert.as_ref().map(|i| (i.target, i.buf.as_str()));
        let pulled = self.pulled_route();
        f.render_widget(
            canvas::Scene {
                doc: &self.doc,
                cursor: self.cursor,
                focus_rel: self.focused_relation(),
                focus_node: self.node,
                holding: self.holding,
                pulled: pulled.as_deref(),
                picked: &self.selection,
                camera: self.camera,
                zoom: self.z(),
                letters: letters.as_deref(),
                insert,
                refused: &refused,
                reshape: self.cursor.zip(self.reshape).map(|(id, r)| (id, r.handle, r.held)),
                labels: true,
                grid: self.doc.metadata.page.grid,
                ink: wire::ink(),
                glyphs: wire::glyphs(),
                refs: &chips,
                open_schema: self.props.as_ref().map(|p| p.target),
                fills: true,
            },
            body,
        );
        // The shape under the pointer wears an arrow off each side: click one for a new
        // shape that way, already related, or pull it to another shape to join the two.
        if let Some(id) = self.hover.filter(|_| self.mode() == Mode::Normal && !self.modal() && !matches!(self.drag, Some(Drag::Arrow { moved: true, .. }))) {
            for (_, at, glyph) in self.hover_arrows(id) {
                let (col, row) = (at.0 - self.camera.0 + body.x as f64, at.1 - self.camera.1 + body.y as f64);
                if col >= body.x as f64 && row >= body.y as f64 && col < body.right() as f64 && row < body.bottom() as f64 {
                    f.buffer_mut().set_string(col as u16, row as u16, glyph, Style::new().fg(theme::t().aqua).bold());
                }
            }
        }
        // A box being pulled out to pick with: its cells tinted, as whatever a click would
        // take is tinted, and what is drawn under it left to be read.
        if let Some(Drag::Band { from, to, moved: true }) = self.drag {
            let (x0, x1, y0, y1) = (from.0.min(to.0), from.0.max(to.0), from.1.min(to.1), from.1.max(to.1));
            for row in body.y..body.bottom() {
                for col in body.x..body.right() {
                    let (x, y) = (self.camera.0 + (col - body.x) as f64, self.camera.1 + (row - body.y) as f64);
                    if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                        f.buffer_mut()[(col, row)].set_bg(theme::t().hover);
                    }
                }
            }
        }
        // And where a line would be attached, marked on the outline: under the pointer,
        // while it rests anywhere on a shape's edge — press there and pull, and the line
        // made is attached there — and, while a line pulled from an edge is over another
        // shape, the place on that shape's outline it would land if let go.
        let attach = match self.drag {
            Some(Drag::Arrow { from, moved: true, anchored: Some(_), to, .. }) => {
                self.cursor.filter(|id| *id != from).and_then(|id| self.doc.element(id)).and_then(|e| self.port_near(e, to)).map(|(p, _)| p)
            }
            Some(_) => None,
            None => self
                .hover
                .filter(|_| self.mode() == Mode::Normal && !self.modal())
                .and(self.pointer)
                .and_then(|(col, row)| self.world_at(col, row))
                .and_then(|at| self.pull_at(at))
                .and_then(|(id, port)| Some(self.doc.element(id)?.port_point(port))),
        };
        if let Some(at) = attach.filter(|_| self.zoom == 1) {
            let at = Self::cell_of(at);
            let (col, row) = (at.0 - self.camera.0 + body.x as f64, at.1 - self.camera.1 + body.y as f64);
            if col >= body.x as f64 && row >= body.y as f64 && col < body.right() as f64 && row < body.bottom() as f64 {
                f.buffer_mut().set_string(col as u16, row as u16, "×", Style::new().fg(theme::t().aqua).bg(theme::t().hover).bold());
            }
        }
        // A reference under the pointer, or a schema's marker: lit, as a link is. A click
        // there goes to what it names, and until now nothing on the diagram said so — the
        // words looked like a caption. The tint is the one a dialog's row wears; the
        // underline is what says "this goes somewhere" on a ground that is not a panel's.
        if let Some(((x, y), len)) = self.pointed_words().filter(|_| self.zoom == 1) {
            let (col, row) = (x - self.camera.0 + body.x as f64, y - self.camera.1 + body.y as f64);
            if row >= body.y as f64 && row < body.bottom() as f64 {
                for i in 0..len {
                    let c = col + i as f64;
                    if c >= body.x as f64 && c < body.right() as f64 {
                        let cell = &mut f.buffer_mut()[(c as u16, row as u16)];
                        cell.set_style(cell.style().bg(theme::t().hover).add_modifier(Modifier::BOLD | Modifier::UNDERLINED));
                    }
                }
            }
        }
        // The focused line's bends, marked where they are: rings, and the one in hand
        // solid — so a line that turns shows what it turns at, and what hjkl is dragging.
        if let Some(r) = self.focused_relation().and_then(|id| self.doc.relation(id)) {
            let in_hand = self.bend_in_hand().map(|(_, at)| at);
            for (i, b) in r.bends.iter().enumerate() {
                let (col, row) = (((b.0 - self.camera.0) / self.z()).floor() + body.x as f64, ((b.1 - self.camera.1) / self.z()).floor() + body.y as f64);
                if col < body.x as f64 || row < body.y as f64 || col >= body.right() as f64 || row >= body.bottom() as f64 {
                    continue;
                }
                let (mark, style) = match in_hand == Some(i) {
                    true => ("●", Style::new().fg(theme::t().yellow).bold()),
                    false => ("○", Style::new().fg(theme::t().bright)),
                };
                f.buffer_mut().set_string(col as u16, row as u16, mark, style);
            }
        }
        // The legend, over the diagram's bottom-right corner and under every panel.
        let stack = self.legend_layers();
        let legend = legend::Legend { layers: &stack, showing: self.tabs[self.tab].layer, open: self.legend_open, frame: self.doc.metadata.view.is_frame() };
        self.legend_area = legend.area(body);
        if let Some(area) = self.legend_area {
            // Only while a click there would be the legend's: with a dialog up, or a label
            // being typed, the mouse is theirs and the legend shows nothing.
            // The add dialog is the one exception: it leaves the legend its clicks.
            let live = (!self.modal() || self.adding()) && self.mode() == Mode::Normal && self.ctx.is_none() && self.props.is_none() && self.issues.is_none() && self.sheet.is_none() && self.colour.is_none();
            legend.draw(area, f.buffer_mut(), self.pointer.filter(|_| live));
        }
        self.draw_counts(f, body);
        self.draw_peek(f, body);
        // Not pinned, the workbench lies over the diagram: drawn after it and after what is
        // marked on it, and before every dialog, which lie over the panel in turn.
        if let (Some(st), Some(area), false) = (&self.workbench, dock, pinned) {
            f.render_widget(workbench::Browser { state: st, registry: self.registry.as_ref() }, area);
        }
        if let Some(p) = &self.tabpick {
            let area = chrome::centered(body, tabpick::WIDTH, tabpick::HEIGHT);
            f.render_widget(tabpick::Picker { state: p }, area);
        }
        let layers_h = self.layers.as_ref().map_or(0, |st| layers::height(st, &self.doc).min(full.height));
        let props_h = self.props.as_ref().map_or(0, |p| props::height(self.doc.element(p.target).map_or(0, |e| e.properties.len()), full.height.saturating_sub(layers_h)));

        if let Some(st) = &self.layers {
            let cursor_layer = match self.target() {
                Some(Target::Relation(r, _)) => self.doc.relation(r).map(|r| r.layer),
                Some(Target::Element(e)) => self.doc.element(e).map(|e| e.layer),
                Some(Target::Diagram) | Some(Target::Picked) | None => None,
            };
            let area = if docked {
                Rect { x: body.right(), y: full.y, width: sheet::DOCK_WIDTH, height: layers_h }
            } else {
                chrome::centered(body, layers::WIDTH.max(48), layers_h)
            };
            f.render_widget(layers::Browser { state: st, doc: &self.doc, cursor_layer, cursor: self.cursor.filter(|_| self.focused_relation().is_none()), picked: &self.selection }, area);
            self.dialog_area = Some(area);
        }
        if let Some(st) = &self.props {
            // Hanging from the shape it is the schema of.
            let area = props::place(body, self.on_screen(Some(Target::Element(st.target)), body), props::WIDTH, props_h);
            f.render_widget(props::Browser { state: st, doc: &self.doc }, area);
        }
        // The properties dialog, right beside what it is about.
        if let Some(sh) = &self.sheet {
            let area = sheet::place(full, self.on_screen(sh.target, body), sheet::WIDTH, sheet::height(sh, full.height));
            self.sheet_area = Some(area);
            f.render_widget(sheet::Sheet { state: sh, doc: &self.doc }, area);
        }
        if let Some(pk) = &self.colour {
            let area = chrome::centered(body, colour::WIDTH, colour::height());
            f.render_widget(colour::Picker { state: pk }, area);
        }
        if let Some(d) = &self.export {
            let area = chrome::centered(body, exportdlg::WIDTH, exportdlg::HEIGHT);
            f.render_widget(exportdlg::Dialog { state: d, doc: &self.doc }, area);
            self.dialog_area = Some(area);
        }
        if let Some(d) = &self.planesdlg {
            let area = chrome::centered(body, planesdlg::WIDTH, planesdlg::height(d));
            // What the choice has come to is worked out from the stack itself, each frame:
            // the dialog only chooses, and cannot come to disagree with what is drawn.
            let docs = self.layer_docs();
            let linked = crate::planes::compose(&docs).only(&d.chosen()).risers.iter().filter(|r| !r.through.is_empty()).count();
            f.render_widget(planesdlg::Dialog { state: d, linked, pointer: self.pointer }, area);
        }
        if let Some(st) = &self.tree {
            let area = chrome::centered(body, tree::WIDTH, tree::height(body.height));
            f.render_widget(tree::Browser { state: st, nodes: &self.model_tree }, area);
            self.dialog_area = Some(area);
        }
        if let Some(st) = &self.grep {
            let area = chrome::centered(body, grep::WIDTH, grep::height(body.height));
            f.render_widget(grep::Browser { state: st, registry: self.registry.as_ref(), root: self.workbench_root.as_deref() }, area);
            self.dialog_area = Some(area);
        }
        if let Some(d) = &self.expandpick {
            let area = chrome::centered(body, expandpick::WIDTH, expandpick::height(d.rows.len()));
            f.render_widget(expandpick::Dialog { state: d }, area);
            self.dialog_area = Some(area);
        }
        if let Some(d) = &self.importdlg {
            let area = chrome::centered(body, importdlg::WIDTH, importdlg::HEIGHT);
            f.render_widget(importdlg::Dialog { state: d }, area);
            self.dialog_area = Some(area);
        }
        // Over the tree its import opened: it is answered first.
        if let Some(d) = &self.conflictpick {
            let area = chrome::centered(body, conflictpick::WIDTH, conflictpick::HEIGHT);
            f.render_widget(conflictpick::Dialog { state: d }, area);
            self.dialog_area = Some(area);
        }
        if self.debug {
            let rows = self.debug_rows();
            let w = debug::WIDTH.min(body.width);
            let area = Rect { x: body.right() - w, width: w, ..body };
            f.render_widget(debug::Panel { rows: &rows, keys: &self.keys }, area);
        }
        if let Some(st) = &self.start {
            // Always the same size, however big the terminal: a dialog that changed shape with
            // the window would be a different dialog every time.
            let area = chrome::centered(body, start::WIDTH, start::HEIGHT);
            f.render_widget(start::Dialog { state: st }, area);
            self.dialog_area = Some(area);
        }

        if let Some(p) = &self.palette {
            let area = chrome::centered(body, palette::WIDTH, palette::height(body.height));
            // Adding, the legend stays in use: a dialog that would lie over it is centred
            // in the rows above it instead, so the bars can be seen and clicked.
            let area = match self.legend_area.filter(|l| self.adding() && l.intersects(area)) {
                Some(l) => {
                    let above = Rect { height: l.y.saturating_sub(body.y), ..body };
                    chrome::centered(above, palette::WIDTH, palette::height(above.height))
                }
                None => area,
            };
            f.render_widget(palette::Palette { state: p }, area);
            self.dialog_area = Some(area);
        }
        if let Some(p) = &self.relpick {
            let area = chrome::centered(body, relpick::WIDTH, relpick::height(p, body.height));
            f.render_widget(relpick::Picker { state: p, doc: &self.doc }, area);
        }
        if let Some(p) = &self.refpick {
            let area = chrome::centered(body, refpick::WIDTH, refpick::height(p, body.height));
            f.render_widget(refpick::Picker { state: p, doc: &self.doc }, area);
            self.dialog_area = Some(area);
        }
        if let Some(t) = &self.trace {
            let area = chrome::centered(body, trace::WIDTH, trace::height(t, body.height));
            f.render_widget(trace::Panel { state: t }, area);
            self.dialog_area = Some(area);
        }
        if let Some(p) = &self.issues {
            let area = chrome::centered(body, problems::WIDTH, problems::height(p, body.height));
            f.render_widget(problems::Panel { state: p }, area);
        }
        if let Some(h) = &self.help {
            let w = self.whereami();
            let area = chrome::centered(body, help::WIDTH, help::height(body.height));
            f.render_widget(help::Menu { state: h, w: &w, here: self.here_label() }, area);
            self.dialog_area = Some(area);
        }
        if let Some(p) = &self.prefs {
            // On the whole screen, not the diagram's part: it is the app's, not a diagram's.
            let area = chrome::centered(whole, prefs::WIDTH, prefs::height(p, whole.height));
            f.render_widget(prefs::Dialog { state: p }, area);
        }
        if let Some(c) = &self.confirm {
            let question = self.question(c);
            let width = question.width(whole.width);
            let area = chrome::centered(whole, width, question.height(width));
            f.render_widget(ask::Dialog { state: &self.asking, question: &question }, area);
        }
        // A menu is over everything: drawn after every panel and dialog, whichever is up,
        // and placed on the whole screen above the footer, not on the diagram's part of it.
        // Kept inside the diagram, the app's own was pushed down below the tabs once they
        // wrapped to a second row — away from the name it hangs from — and to the right of
        // a pinned workbench; drawn where it used to be, a dialog open with it lay over it.
        if let Some(menu) = &self.ctx {
            let over = Rect { x: whole.x, y: whole.y, width: whole.width, height: full.bottom().saturating_sub(whole.y) };
            // Under the app's own menu the app is faded: a bar across the header and menus
            // hanging from it are the whole program's, and what is behind them is not what
            // the next key or click is for. A menu raised on a shape fades nothing — it is
            // about the shape, which has to stay as plain as it was.
            if menu.across {
                chrome::fade(f.buffer_mut(), over);
            }
            f.render_widget(ctxmenu::Menu { state: menu }, over);
        }
        // What the pointer is resting on, tinted — after every dialog has drawn, since each
        // draw is what says where its rows are.
        if let Some(rect) = self.pointed() {
            chrome::hover(f.buffer_mut(), rect);
        }
        self.draw_footer(f, foot);

        // The wildmenu opens upward from just above the command line.
        if let Some(cl) = &self.cmdline
            && cl.prompt == ':'
        {
            let cands = excmd::candidates(cl.tab_prefix());
            let show = !cands.is_empty() && !(cands.len() == 1 && cands[0] == cl.buf);
            if show {
                let menu = wildmenu::WildMenu { candidates: &cands, current: &cl.buf };
                let h = menu.height(body.height);
                let w = menu.width(body.width);
                let area = Rect { x: body.x + 1, y: foot.y.saturating_sub(h), width: w, height: h };
                f.render_widget(menu, area);
            }
        }
    }

    /// What the debugging panel shows: the app's state, in words, live.
    fn debug_rows(&self) -> Vec<debug::Row> {
        let w = self.whereami();
        let on = match self.cursor_element() {
            Some(e) => format!("#{} {} ({})", e.id, e.display(), e.kind.slug()),
            None => "—".into(),
        };
        let rel = match self.focused_relation().and_then(|r| self.doc.relation(r)) {
            Some(r) => format!("#{} {} {}→{} port {:?}/{:?} · {}", r.id, r.kind.name(), r.from, r.to, r.from_port, r.to_port, self.node.name()),
            None => "—".into(),
        };
        let reshape = match self.reshape {
            Some(r) => format!("handle {} held {} moving {:?}", r.handle, r.held, r.moving.map(|m| m.0)),
            None => "—".into(),
        };
        let panels: Vec<&str> = [
            (self.palette.is_some(), "palette"),
            (self.relpick.is_some(), "relpick"),
            (self.refpick.is_some(), "refpick"),
            (self.trace.is_some(), "trace"),
            (self.issues.is_some(), "problems"),
            (self.ctx.is_some(), "menu"),
            (self.sheet.is_some(), "sheet"),
            (self.layers.is_some(), "layers"),
            (self.props.is_some(), "props"),
            (self.workbench.is_some(), "workbench"),
            (self.grep.is_some(), "grep"),
            (self.tree.is_some(), "tree"),
            (self.expandpick.is_some(), "expand"),
            (self.conflictpick.is_some(), "conflicts"),
            (self.importdlg.is_some(), "import"),
            (self.help.is_some(), "help"),
            (self.manual.is_some(), "manual"),
            (self.export.is_some(), "export"),
            (self.planesdlg.is_some(), "planes"),
            (self.tabpick.is_some(), "tabpick"),
            (self.prefs.is_some(), "preferences"),
            (self.start.is_some(), "start"),
            (self.confirm.is_some(), "confirm"),
            (self.cmdline.is_some(), "cmdline"),
            (self.insert.is_some(), "insert"),
        ]
        .iter()
        .filter(|(up, _)| *up)
        .map(|(_, n)| *n)
        .collect();
        vec![
            ("mode", format!("{:?}{}", w.mode, if self.present { " (present)" } else { "" })),
            ("keys", if self.enhanced_keys { "kitty protocol — shift+ctrl distinct".into() } else { "plain — shift+ctrl arrives as ctrl; ^hjkl move".into() }),
            ("theme", format!("{} — from {}", theme::mode().name(), theme::source().name())),
            ("ink", wire::ink().name().to_string()),
            ("glyphs", format!("{} — from {}", wire::glyphs().name(), wire::glyphs_said().name())),
            ("panels", if panels.is_empty() { "—".into() } else { panels.join(" ") }),
            ("last key", self.last_resolved.clone()),
            ("prefix", format!("{:?}  count {:?}", self.pending_prefix, self.count)),
            ("", String::new()),
            ("cursor", on),
            ("relation", rel),
            ("inside", reshape),
            ("holding", format!("{:?}  carrying {}  picked {}", self.holding, self.clip.is_some(), self.selection.len())),
            ("", String::new()),
            ("tab", format!("{} of {} · {}", self.tab + 1, self.tabs.len(), self.tab_name())),
            ("file", self.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "—".into())),
            ("dirty", format!("{}  undo {}  redo {}", self.dirty(), self.undo.len(), self.redo.len())),
            ("jumps", format!("back {}  fwd {}", self.back.len(), self.forward.len())),
            ("camera", format!("({}, {})  view {}x{}  zoom 1:{}", self.camera.0, self.camera.1, self.view_size.0, self.view_size.1, self.zoom)),
            ("", String::new()),
            ("diagram", format!("{} shapes  {} relations  {} refused  view {}", self.doc.elements.len(), self.doc.relations.len(), self.doc.lint().len(), self.doc.metadata.view.name())),
            ("ids", format!("next shape {}  next relation {}", self.doc.next_element_id, self.doc.next_relation_id)),
            ("fonts", format!("{} families · {}", crate::fonts::families().len(), crate::render::find_font(None).unwrap_or_else(|| "none found".into()))),
        ]
    }

    /// The header laid out for a screen `width` wide: what is on it, and where.
    ///
    /// The app's name, the workbench's button and the file's name lead the first row and
    /// are never moved. What follows — a tab each, the `+`, the word for a freeform tab — is
    /// set down left to right and goes onto a row of its own when the next would not fit:
    /// on the first row that is before the run on the right (the ⚠ and the layer of what
    /// the cursor is on), which the tabs used to run under; on the rows after, the edge of
    /// the screen. So the header is as many rows as its tabs need, and the diagram has the
    /// rest — worked out here, once, for the layout and the drawing both.
    fn header_plan(&self, width: u16) -> HeaderPlan {
        let badge = |text: String, bg: Color| Span::styled(text, Style::new().fg(theme::t().inverse).bg(bg).bold());
        let live = !self.modal() && self.mode() == Mode::Normal;
        // The right-hand run first: the first row ends where it starts.
        let mut right: Vec<Span<'static>> = Vec::new();
        let problems = self.problems();
        if problems > 0 {
            right.push(badge(format!(" ⚠ {problems} "), theme::t().red));
            right.push(Span::raw(" "));
        }
        // The ⚠ is first on the right, so it starts where the right-hand run does.
        let badge_w = right.first().filter(|_| problems > 0).map_or(0, |s| s.width() as u16);
        // How much is drawn is not said here: it ran over the tabs. It is at the foot of the
        // diagram, bottom left ([`App::draw_counts`]).
        if let Some(e) = self.cursor_element() {
            right.push(badge(format!(" {} ", e.kind.layer().name()), theme::layer_color(e.kind.layer())));
        }
        let right_w: u16 = right.iter().map(|s| s.width() as u16).sum();
        let right_x = (right_w < width).then(|| width - right_w);

        // The first row is the menu bar's, and its first word the app's name. Everything
        // else of the header starts on the row under it, at the left-hand edge: the
        // workbench's button directly under the name.
        let brand_w = " shapes ".chars().count() as u16;
        // The workbench's button: a click is `W`. Solid while the panel is up, as the tab
        // you are on is — the button says which way the next click goes.
        let button = Span::raw(" ≡ workbench ");
        let bench = Rect { x: 0, y: 1, width: button.width() as u16, height: 1 };
        let over = |r: Rect| live && self.pointer.is_some_and(|(col, row)| row == r.y && col >= r.x && col < r.right());
        let button = button.style(if self.workbench.is_some() {
            Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold()
        } else if over(bench) {
            Style::new().fg(theme::t().ink).bg(theme::t().hover)
        } else {
            Style::new().fg(theme::t().yellow)
        });
        let name = match (&self.doc.metadata.title, &self.path) {
            (Some(t), _) => t.clone(),
            (None, Some(p)) => p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            (None, None) => "[no name]".into(),
        };
        // Unsaved work is a dot, as an editor's tab wears one: a `+` here read as something
        // to click, and the `+` that is one is after the tabs.
        let name = Span::styled(format!("{name}{}", if self.dirty() { " ●" } else { "" }), Style::new().fg(theme::t().bright));
        let lead = bench.right() + 1 + name.width() as u16 + 2;
        let fixed = vec![(bench.x, button), (bench.right() + 1, name)];

        // What wraps. The tabs begin on the workbench button's row, after the file's name,
        // and a row after that starts under the button. The right-hand run is at the end
        // of that first row of theirs — the menu bar has the whole of the row above — so
        // the tabs on it stop short of the run, and the rows after have the whole width.
        let indent = bench.x;
        let (mut x, mut row) = (lead, bench.y);
        let mut place = |gap: u16, w: u16| {
            x = x.saturating_add(gap);
            let limit = if row == bench.y { right_x.map_or(width, |r| r.saturating_sub(1)) } else { width };
            let start = if row == bench.y { lead } else { indent };
            if x + w > limit && x > start && row + 1 < HEADER_ROWS {
                row += 1;
                x = indent;
            }
            let limit = if row == bench.y { right_x.map_or(width, |r| r.saturating_sub(1)) } else { width };
            // Cut at the row's end: a name is only as clickable as it is visible.
            let at = Rect { x, y: row, width: limit.saturating_sub(x).min(w), height: 1 };
            x = x.saturating_add(w);
            at
        };
        // The tabs, numbered in `:tab N`'s order: the one you are on is a solid block, the
        // others plain text. Each is also something to click, and the one under the pointer
        // is tinted, as whatever a click would take is in a dialog.
        let mut tabs = Vec::with_capacity(self.tabs.len());
        for (i, t) in self.tabs.iter().enumerate() {
            let text = format!(" {} {} ", i + 1, t.name);
            let at = place(0, Span::raw(text.as_str()).width() as u16);
            let style = if i == self.tab {
                Style::new().fg(theme::t().inverse).bg(theme::t().ink).bold()
            } else if over(at) {
                Style::new().fg(theme::t().ink).bg(theme::t().hover)
            } else {
                Style::new().fg(theme::t().dim)
            };
            tabs.push((at, Span::styled(text, style)));
        }
        // After the last tab, where a new one goes: a click is `:newdiagram`, the line
        // open for the name.
        let new_at = place(0, 3);
        let plus = Span::styled(" + ", if over(new_at) { Style::new().fg(theme::t().ink).bg(theme::t().hover).bold() } else { Style::new().fg(theme::t().aqua).bold() });
        // Which layer this is is the legend's to say, bottom right — the header was too
        // full with it. A freeform tab has no legend, so it says what it is here, in a word;
        // and a frame, whose legend names no layer it is on, says so here too.
        let freeform = (!self.doc.metadata.view.is_architecture()).then(|| {
            let word = Span::styled(format!(" {} ", self.doc.metadata.view.kind()), Style::new().fg(theme::t().inverse).bg(theme::t().sand).bold());
            (place(1, word.width() as u16), word)
        });
        HeaderPlan { rows: row + 1, fixed, bench, brand_w, tabs, plus: (new_at, plus), freeform, right, right_x, badge_w }
    }

    fn draw_header(&self, f: &mut Frame, area: Rect, plan: HeaderPlan) {
        let buf = f.buffer_mut();
        let mut put = |at: Rect, span: &Span| {
            let (x, y) = (area.x + at.x, area.y + at.y);
            if at.width > 0 && y < area.bottom() && x < area.right() {
                buf.set_stringn(x, y, span.content.as_ref(), at.width.min(area.right() - x) as usize, span.style);
            }
        };
        for (x, span) in &plan.fixed {
            put(Rect { x: *x, y: plan.bench.y, width: span.width() as u16, height: 1 }, span);
        }
        for (at, span) in &plan.tabs {
            put(*at, span);
        }
        put(plan.plus.0, &plan.plus.1);
        if let Some((at, span)) = &plan.freeform {
            put(*at, span);
        }
        // Where each thing a click takes was put, on the screen: only the draw knows.
        let on_screen = |r: Rect| Rect { x: area.x + r.x, y: area.y + r.y, ..r };
        self.brand_at.set(on_screen(Rect { x: 0, y: 0, width: plan.brand_w.min(area.width), height: 1 }));
        // The menu bar, along the first row — unless a menu of it is open, when the open
        // bar is drawn in its place, last of all, over whatever else is up. Its name is
        // the app's, and wears the app's colour while nothing is open.
        let closed = Self::closed_bar((area.x, area.y));
        let row = Rect { height: 1.min(area.height), ..area };
        if !self.ctx.as_ref().is_some_and(|m| m.across) {
            f.render_widget(ctxmenu::Menu { state: &closed }, row);
            let brand = self.brand_at.get().intersection(row);
            f.buffer_mut().set_style(brand, Style::new().bold());
        }
        let words: Vec<Rect> = (0..closed.entries.len()).filter_map(|i| closed.word_at(i, row)).collect();
        // The word under the pointer is tinted, as anything a click would take is.
        if self.ctx.is_none()
            && self.cmdline.is_none()
            && let Some((col, r)) = self.pointer
            && let Some(word) = words.iter().find(|w| r == w.y && col >= w.x && col < w.right())
        {
            // As the open word is drawn: dark, with the bar's colour for ink.
            f.buffer_mut().set_style(*word, Style::new().fg(theme::t().aqua).bg(theme::t().inverse));
        }
        *self.bar_at.borrow_mut() = words;
        self.bench_at.set(Some(on_screen(plan.bench)).filter(|r| r.right() <= area.right()));
        *self.tabs_at.borrow_mut() = plan.tabs.iter().map(|(at, _)| on_screen(*at)).collect();
        self.new_at.set(Some(on_screen(plan.plus.0)).filter(|r| r.width > 0));
        self.problems_at.set(None);
        if let Some(x) = plan.right_x {
            // On the row under the menu bar, which has the whole of the first.
            let r = Rect { x: area.x + x, y: area.y + plan.bench.y, width: area.width - x, height: 1 };
            if plan.badge_w > 0 {
                self.problems_at.set(Some(Rect { width: plan.badge_w, ..r }));
            }
            f.render_widget(Paragraph::new(Line::from(plan.right)), r);
        }
    }

    /// How much is drawn on the diagram on screen, on the diagram's last row, bottom left —
    /// just above the footer, across from the legend. It was in the header, where it ran
    /// over the tabs once there were a few. Not drawn on a body too short to spare the row.
    fn draw_counts(&self, f: &mut Frame, body: Rect) {
        if body.height < 3 || body.width < 4 {
            return;
        }
        let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let text = format!(" {} · {} ", plural(self.doc.elements.len(), "element"), plural(self.doc.relations.len(), "relation"));
        f.buffer_mut().set_stringn(body.x, body.bottom() - 1, text, body.width as usize, Style::new().fg(theme::t().dim).bg(theme::t().ground));
    }

    fn draw_footer(&self, f: &mut Frame, foot: Rect) {
        let strip = |text: String, bg: Color| Line::styled(text, Style::new().fg(theme::t().inverse).bg(bg).bold());
        // A question is asked by its dialog, over the diagram: the footer is left as it is.
        let line = if let Some(cl) = &self.cmdline {
            Line::from(vec![
                Span::styled(format!("{}{}", cl.prompt, cl.buf), Style::new().fg(theme::t().ink)),
                Span::styled("█", Style::new().fg(theme::t().aqua)),
            ])
        } else if let Some(ins) = &self.insert {
            let what = match ins.target {
                Target::Element(_) => "LABEL",
                Target::Diagram => "TITLE",
                Target::Picked => "LABELS",
                Target::Relation(_, node) => match node {
                    Node::Tail => "TAIL LABEL",
                    Node::Centre => "LABEL",
                    Node::Head => "HEAD LABEL",
                },
            };
            strip(format!(" {what}   type, then esc or enter "), theme::t().green)
        } else if let Some((msg, tone)) = &self.status {
            match tone {
                Tone::Good => strip(format!(" {msg} "), theme::t().green),
                Tone::Bad => strip(format!(" {msg} "), theme::t().red),
                Tone::Note => Line::styled(format!(" {msg} "), Style::new().fg(theme::t().bright)),
                Tone::Layer(l) => strip(format!(" {msg} "), theme::layer_color(*l)),
            }
        } else if let Some(r) = self.reshape {
            if r.moving.is_some() {
                strip(" END IN HAND   hjkl to an open handle   enter place it   esc put it back ".into(), theme::t().aqua)
            } else if r.held {
                strip(" DRAGGING   hjkl a cell   ^hjkl or HJKL four   enter or esc let go ".into(), theme::t().green)
            } else {
                let patched = self.cursor.is_some_and(|id| !self.doc.at_port(id, r.handle).is_empty());
                let here = if patched { "enter pick up the relation   x disconnect" } else { "enter take hold to drag" };
                strip(format!(" INSIDE   hjkl between the handles   {here}   o or ^hjkl/^yubn open a linked shape   esc out "), theme::t().yellow)
            }
        } else if self.pending_prefix == Some(Prefix::F) {
            strip(" jump: press an element's letter ".into(), theme::t().yellow)
        } else if self.zoom > 1 && !self.visual && self.holding.is_none() {
            strip(format!(" {}%   click stand on a shape   drag move the view   double click 100% there   ctrl+scroll, zi zo zoom ", 100 / self.zoom as u16), theme::t().aqua)
        } else if self.visual {
            strip(format!(" PICKING  {} picked   space pick   H J K L move   c sheet   y copy   dd delete   esc ", self.selection.len()), theme::t().green)
        } else if let Some(from) = self.holding {
            let name = self.doc.element(from).map(|e| e.display()).unwrap_or_default();
            strip(format!(" relation from {name}: hjkl or f to another element, enter drops it   esc lets go "), theme::t().yellow)
        } else {
            let mut hints = String::new();
            for c in keymap::footer(&self.whereami()) {
                let item = format!("{} {}", c.keys, c.short);
                if hints.chars().count() + item.chars().count() + 4 > foot.width as usize {
                    break;
                }
                if !hints.is_empty() {
                    hints.push_str("  ");
                }
                hints.push_str(&item);
            }
            if let Some(n) = self.count {
                hints.push_str(&format!("   {n}"));
            }
            Line::styled(format!(" {hints} "), Style::new().fg(theme::t().dim))
        };
        f.render_widget(Paragraph::new(line), foot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Node as LinkNode;
    use crate::ontology::ShapeKind::*;
    use crate::ontology::{End, LineStyle};
    use keymap::Stroke;

    /// Held by every test that points the config file somewhere of its own. The place is
    /// one environment variable for the whole process, so two such tests at once write and
    /// read each other's file: each said "this test alone touches the variable", and there
    /// were two of them. It failed about one run in six once the second read its file back
    /// late enough to meet the first.
    fn config_home() -> std::sync::MutexGuard<'static, ()> {
        static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        HOME.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// An app on the application layer — where `two`'s service and API belong, so the
    /// palette and the picker offer what the tests go on to pick.
    fn app() -> App {
        let mut a = App::new();
        a.loading = false;
        on_layer(&mut a, View::Application);
        // Still a fresh, clean diagram: the layer it starts on is not unsaved work.
        a.saved = a.serialized();
        a
    }

    /// Turn to a layer of the tab without the status line saying so.
    fn on_layer(a: &mut App, view: View) {
        let at = a.layers().0.iter().position(|v| *v == view).expect("the tab has that layer");
        a.switch_layer(at);
    }

    fn press(a: &mut App, keys: &str) {
        for c in keys.chars() {
            a.on_key(Stroke::k(c).event());
        }
    }

    fn key(a: &mut App, code: KeyCode) {
        a.on_key(Stroke::code(code).event());
    }

    fn two(a: &mut App) -> (ElementId, ElementId) {
        let x = a.doc.add(Service, "CRM", 2.0, 2.0);
        let y = a.doc.add(Api, "Contacts API", 30.0, 2.0);
        a.set_cursor(x);
        (x, y)
    }

    /// Every question is the dialog's: the footer is where a hand that knows vim looks, and
    /// the mouse cannot answer a line of it.
    #[test]
    fn quitting_over_unsaved_work_raises_a_dialog_to_save_and_quit_quit_without_saving_or_keep_working() {
        let mut a = app();
        two(&mut a);
        a.run_excmd("quit".into());
        assert_eq!(a.confirm, Some(Confirm::Discard(Pending::Quit)));
        let out = drawn(&mut a);
        for said in ["quit — unsaved changes", "▸s  save all, then quit", "y  quit without saving", "n  keep working"] {
            assert!(out.contains(said), "{said}");
        }
        assert!(!out.contains("y/n"), "and nothing of it on the footer");
        // A key that is no answer leaves it standing; esc keeps working.
        press(&mut a, "x");
        assert!(a.confirm.is_some() && !a.should_quit);
        key(&mut a, KeyCode::Esc);
        assert!(a.confirm.is_none() && !a.should_quit && a.dirty());
        // A click on the second answer quits without saving; one off the dialog does not.
        a.run_excmd("quit".into());
        drawn(&mut a);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 0, 0);
        assert!(a.confirm.is_none() && !a.should_quit, "off it, as esc");
        a.run_excmd("quit".into());
        drawn(&mut a);
        let (row, _) = a.asking.drawn.borrow()[1];
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), row.x + 2, row.y);
        assert!(a.should_quit && a.dirty(), "quit, and nothing written");

        // Saving first: with no file to save to it says so and does not quit…
        let mut a = app();
        two(&mut a);
        a.run_excmd("quit".into());
        key(&mut a, KeyCode::Enter);
        assert!(!a.should_quit && matches!(&a.status, Some((_, Tone::Bad))), "{:?}", a.status);
        // …and with one, enter — the answer it opens on — writes the file and quits.
        let file = std::env::temp_dir().join(format!("shapes-quit-save-{}.json", std::process::id()));
        a.path = Some(file.clone());
        a.run_excmd("quit".into());
        key(&mut a, KeyCode::Enter);
        assert!(a.should_quit && !a.dirty() && file.is_file());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_delete_is_asked_by_a_dialog_that_a_key_or_a_click_answers() {
        let mut a = app();
        let (crm, api) = two(&mut a);
        press(&mut a, "d");
        let out = drawn(&mut a);
        for said in ["delete \"CRM\" and 0 relations", "▸y  delete", "n  keep it"] {
            assert!(out.contains(said), "{said}");
        }
        // A click on keeping it keeps it; a click on deleting deletes, as one undo step.
        let (keep, _) = a.asking.drawn.borrow()[1];
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), keep.x + 2, keep.y);
        assert!(a.confirm.is_none() && a.doc.element(crm).is_some());
        press(&mut a, "d");
        drawn(&mut a);
        let (delete, _) = a.asking.drawn.borrow()[0];
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), delete.x + 2, delete.y);
        assert!(a.confirm.is_none() && a.doc.element(crm).is_none());
        press(&mut a, "u");
        assert!(a.doc.element(crm).is_some());
        // The picked set the same, and the second d is still its yes.
        a.set_cursor(crm);
        press(&mut a, "vl ");
        assert_eq!(a.selection.len(), 2);
        press(&mut a, "d");
        assert_eq!(a.confirm, Some(Confirm::DeletePicked));
        assert!(drawn(&mut a).contains("picked elements and their relations"));
        press(&mut a, "d");
        assert!(a.confirm.is_none() && a.doc.element(api).is_none());
    }

    /// The screen lays the fills — `canvas::Scene.fills` is the app's to say, and a scene
    /// that left it off would draw every test of the canvas green and the app in outlines.
    #[test]
    fn the_screen_fills_a_shape_whose_fill_is_auto_and_leaves_one_set_to_none_open() {
        use ratatui::{backend::TestBackend, Terminal};
        let _mode = theme::test_lock();
        let mut a = app();
        let (_, api) = two(&mut a);
        let grounds = |a: &mut App| -> Vec<Color> {
            let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            term.backend().buffer().content.iter().map(|c| c.bg).collect()
        };
        let filled = grounds(&mut a);
        a.doc.element_mut(api).unwrap().fill = crate::model::Fill::None;
        let open = grounds(&mut a);
        let differ = filled.iter().zip(&open).filter(|(f, o)| f != o).count();
        assert!(differ > 20, "the shape's cells had a ground of their own: {differ}");
        assert!(filled.iter().zip(&open).all(|(f, o)| f == o || *o == theme::t().ground), "and with none they are the diagram's");
    }

    #[test]
    fn the_first_key_takes_the_splash_down_and_asks_new_or_open() {
        let mut a = App::new();
        assert!(a.loading);
        press(&mut a, ":");
        assert!(!a.loading);
        assert!(a.cmdline.is_none(), "the key that dismissed the splash did nothing else");
        assert!(a.start.is_some(), "with no file asked for, the start dialog is up");
        key(&mut a, KeyCode::Esc);
        assert!(a.start.is_none(), "esc goes on with an unnamed diagram");
        assert!(a.path.is_none());
    }

    #[test]
    fn the_debug_panel_toggles_and_says_what_the_last_key_did() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        two(&mut a);
        a.run_excmd("debug".into());
        assert!(a.debug);
        press(&mut a, "u");
        assert_eq!(a.last_resolved, "nothing to undo".to_string().replace("nothing", "refused: nothing"));
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("debug") && out.contains("refused: nothing to undo") && out.contains("CRM"));
        assert!(a.keys.ends_with(&["u".to_string()]));
        a.run_excmd("debug".into());
        assert!(!a.debug);
    }

    #[test]
    fn export_opens_a_dialog_bare_and_writes_by_extension_with_a_path() {
        let mut a = app();
        two(&mut a);
        a.run_excmd("export".into());
        assert!(a.export.is_some());
        press(&mut a, "l");
        assert_eq!(a.export.as_ref().unwrap().options.format, crate::export::Format::Svg);
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-dlg-{}.svg", std::process::id()));
        press(&mut a, "jji");
        // The field starts with the renders folder and the tab's name: all of it goes.
        for _ in 0..a.export.as_ref().unwrap().file.display().to_string().chars().count() {
            key(&mut a, KeyCode::Backspace);
        }
        press(&mut a, &path.display().to_string());
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter);
        assert!(a.export.is_none());
        assert!(matches!(a.status, Some((ref m, Tone::Good)) if m.starts_with("exported")), "{:?}", a.status);
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("<svg"));
        std::fs::remove_file(&path).ok();
        // A path names its format outright.
        let mut p2 = std::env::temp_dir();
        p2.push(format!("shapes-dlg-{}.html", std::process::id()));
        a.run_excmd(format!("export {}", p2.display()));
        assert!(std::fs::read_to_string(&p2).unwrap().starts_with("<!doctype html>"));
        std::fs::remove_file(&p2).ok();
        a.run_excmd("export nothing.txt".into());
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.contains("which format")));
    }

    #[test]
    fn the_command_line_is_reachable_from_every_mode_and_panel() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        let line_open = |a: &App| a.cmdline.as_ref().is_some_and(|c| c.prompt == ':');
        // visual
        press(&mut a, "v:");
        assert!(line_open(&a), "from picking");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Esc);
        // reshape
        press(&mut a, "i:");
        assert!(line_open(&a) && a.reshape.is_none(), "from reshaping, which it leaves");
        key(&mut a, KeyCode::Esc);
        // present
        press(&mut a, "\\:");
        assert!(line_open(&a) && !a.present, "from presenting, which it leaves so the line can be seen");
        key(&mut a, KeyCode::Esc);
        // the config panel, the relation picker, the tab picker, the manual
        press(&mut a, "c:");
        assert!(line_open(&a) && a.sheet.is_none(), "from the properties dialog, which closes for it");
        key(&mut a, KeyCode::Esc);
        a.sheet = None;
        press(&mut a, ":");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Tab);
        press(&mut a, "r:");
        assert!(line_open(&a) && a.relpick.is_none(), "from the picker");
        key(&mut a, KeyCode::Esc);
        a.on_key(Stroke::ctrl('t').event());
        press(&mut a, ":");
        assert!(line_open(&a) && a.tabpick.is_none(), "from the tab picker");
        key(&mut a, KeyCode::Esc);
        a.run_excmd("help".into());
        press(&mut a, ":");
        assert!(line_open(&a) && a.manual.is_none(), "from the manual");
        key(&mut a, KeyCode::Esc);
        // the start dialog, when not typing a name
        let mut b = App::new();
        press(&mut b, " ");
        press(&mut b, ":");
        assert!(b.start.is_none() && b.cmdline.is_some(), "from the start dialog");
        // the import browser
        a.run_excmd("import".into());
        press(&mut a, ":");
        assert!(line_open(&a) && a.importdlg.is_none(), "from the import browser, which closes for it");
        // …but not from a label being typed: there the colon is text
        key(&mut a, KeyCode::Esc);
        press(&mut a, "t:");
        assert!(a.cmdline.is_none() && a.insert.as_ref().unwrap().buf.ends_with(':'));
    }

    #[test]
    fn the_start_dialog_makes_a_named_diagram_of_the_kind_picked() {
        let mut a = App::new();
        press(&mut a, " ");
        let dir = std::env::temp_dir();
        a.start.as_mut().unwrap().folder.dir = dir.clone();
        key(&mut a, KeyCode::Tab);
        press(&mut a, "shapes-start-app");
        key(&mut a, KeyCode::Tab);
        a.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
        assert!(a.start.is_none());
        assert_eq!(a.path, Some(dir.join("shapes-start-app.json")));
        assert_eq!(a.tab_name(), "shapes-start-app");
        assert_eq!(a.doc.metadata.view, View::Data, "the first kind offered is architecture, and it opens on its first layer");
        assert_eq!(a.layers().0, View::FIVE, "with all five of them there");
        assert!(!a.dirty(), "nothing typed yet, nothing to save");
        assert!(!a.path.as_ref().unwrap().exists(), "not written until :w");
    }

    #[test]
    fn hjkl_hops_between_elements_and_a_count_hops_further() {
        let mut a = app();
        let x = a.doc.add(Node, "", 0.0, 0.0);
        let y = a.doc.add(Node, "", 20.0, 0.0);
        let z = a.doc.add(Node, "", 40.0, 0.0);
        a.set_cursor(x);
        press(&mut a, "l");
        assert_eq!(a.cursor, Some(y));
        press(&mut a, "h");
        assert_eq!(a.cursor, Some(x));
        press(&mut a, "2l");
        assert_eq!(a.cursor, Some(z));
        press(&mut a, "h");
        assert_eq!(a.cursor, Some(y));
    }

    #[test]
    fn a_relation_is_drawn_in_two_moves_and_the_picker_offers_the_best_kind_first() {
        let mut a = app();
        let (x, y) = two(&mut a);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.holding, Some(x));
        press(&mut a, "l");
        assert_eq!(a.cursor, Some(y));
        key(&mut a, KeyCode::Enter);
        assert!(a.relpick.is_some(), "dropping asks which kind");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.relations.len(), 1);
        assert_eq!(a.doc.relations[0].kind, RelationKind::Request);
        assert_eq!(a.doc.relations[0].from, x);
        assert_eq!(a.doc.relations[0].to, y);
        assert!(a.holding.is_none());
        assert!(a.focused_relation().is_some(), "the cursor lands on the new relation");
        assert!(a.doc.lint().is_empty());
    }

    #[test]
    fn a_refused_kind_is_still_drawn_and_marked() {
        let mut a = app();
        let (x, y) = two(&mut a);
        key(&mut a, KeyCode::Enter);
        press(&mut a, "l");
        key(&mut a, KeyCode::Enter);
        // Up from the first row wraps to the last, and the refused are last.
        press(&mut a, "k");
        let (kind, verdict) = a.relpick.as_ref().unwrap().picked().unwrap();
        assert!(verdict.is_err(), "{kind:?} should be a refused row");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.relations.len(), 1);
        assert_eq!(a.doc.lint().len(), 1);
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.contains("refuse")));
        let _ = (x, y);
    }

    #[test]
    fn escape_lets_go_of_a_relation_and_nothing_is_drawn() {
        let mut a = app();
        two(&mut a);
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Esc);
        assert!(a.holding.is_none());
        assert!(a.doc.relations.is_empty());
    }

    #[test]
    fn tab_walks_relations_and_x_removes_the_focused_one() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        assert!(a.focused_relation().is_some());
        press(&mut a, "x");
        assert!(a.doc.relations.is_empty());
        assert_eq!(a.focus, 0);
        press(&mut a, "u");
        assert_eq!(a.doc.relations.len(), 1, "undo brings it back");
    }

    #[test]
    fn gd_follows_a_relation_and_ctrl_o_comes_back() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        press(&mut a, "gd");
        assert_eq!(a.cursor, Some(y));
        a.on_key(Stroke::ctrl('o').event());
        assert_eq!(a.cursor, Some(x));
        a.on_key(Stroke::ctrl('i').event());
        assert_eq!(a.cursor, Some(y));
    }

    #[test]
    fn a_refused_key_prints_the_reason_the_menu_shows() {
        let mut a = app();
        press(&mut a, "u");
        assert_eq!(a.status, Some(("nothing to undo".into(), Tone::Bad)));
        two(&mut a);
        press(&mut a, "x");
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.contains("tab walks them")));
    }

    #[test]
    fn add_via_the_command_line_places_beside_the_cursor_and_starts_the_label() {
        let mut a = app();
        let (x, _) = two(&mut a);
        a.run_excmd("add node".into());
        assert_eq!(a.doc.elements.len(), 3);
        assert!(a.insert.is_some(), "the label is being typed");
        let new = a.cursor.unwrap();
        let (e, first) = (a.doc.element(new).unwrap().clone(), a.doc.element(x).unwrap().clone());
        assert!(e.x >= first.right(), "beside, not on top");
        press(&mut a, "db01");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(new).unwrap().label, "db01");
        assert!(a.undo.len() >= 2, "adding and labelling are separate undo steps");
    }

    #[test]
    fn the_palette_is_a_search_and_enter_adds_what_it_found() {
        let mut a = app();
        a.run_excmd("view infrastructure".into());
        press(&mut a, ":");
        press(&mut a, "add");
        key(&mut a, KeyCode::Enter);
        assert!(a.palette.is_some());
        press(&mut a, "server");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.elements[0].kind, Node, "typing server finds Node");
    }

    #[test]
    fn the_command_line_completes_and_a_bang_skips_the_question() {
        let mut a = app();
        two(&mut a);
        press(&mut a, ":");
        press(&mut a, "lay");
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.cmdline.as_ref().unwrap().buf, "layout");
        key(&mut a, KeyCode::Esc);
        a.run_excmd("q".into());
        assert!(!a.should_quit, "unsaved work: it asks");
        assert!(matches!(a.confirm, Some(Confirm::Discard(Pending::Quit))));
        press(&mut a, "n");
        assert!(!a.should_quit);
        a.run_excmd("q!".into());
        assert!(a.should_quit);
    }

    #[test]
    fn dirtiness_is_a_comparison_so_undo_makes_it_clean_again() {
        let mut a = app();
        assert!(!a.dirty());
        a.run_excmd("add service".into());
        key(&mut a, KeyCode::Esc);
        assert!(a.dirty());
        press(&mut a, "u");
        assert!(!a.dirty(), "back to the saved state is clean");
    }

    /// A folder to keep a test's drafts in, empty, and never the one beside the config.
    fn drafts(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shapes-drafts-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The files in a drafts folder that are drafts.
    fn drafts_in(dir: &Path) -> usize {
        std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "draft")).count()
    }

    #[test]
    fn a_draft_is_written_a_pause_after_an_edit_and_a_quit_takes_it_away() {
        let dir = drafts("pause");
        let mut a = app();
        a.drafts = Some(dir.clone());
        let t = Instant::now();
        assert_eq!(a.draft_wait(t), None, "a clean session has nothing to write: the loop waits as long as it likes");
        a.run_excmd("add service".into());
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.draft_wait(t), Some(DRAFT_PAUSE), "an edit: due a pause from now");
        assert_eq!(a.draft_wait(t + Duration::from_secs(1)), Some(Duration::from_secs(1)), "and nothing has changed since, so the pause runs down");
        // Edits that keep coming put it off — but only so long.
        let mut now = t;
        while now < t + DRAFT_LONGEST - Duration::from_secs(1) {
            now += Duration::from_secs(1);
            press(&mut a, "L");
            assert!(a.draft_wait(now).is_some_and(|wait| wait > Duration::ZERO), "{:?} in", now - t);
        }
        press(&mut a, "L");
        assert_eq!(a.draft_wait(t + DRAFT_LONGEST), Some(Duration::ZERO), "half a minute of edits with no pause is long enough");
        assert_eq!(drafts_in(&dir), 0, "nothing is written until the loop says the wait ran out");
        a.write_draft();
        assert_eq!(drafts_in(&dir), 1);
        assert_eq!(a.draft_wait(now), None, "written: nothing is due until the next change");
        assert!(crate::workbench::scan(&dir).is_empty(), "and no draft is a row, were the folder ever raised as a workbench");
        // Undo all the way back: clean, but the draft is of the edit, so it is brought up to date.
        while a.dirty() {
            press(&mut a, "u");
        }
        assert!(a.draft_wait(now).is_some(), "the draft on disk is not what the session holds");
        a.write_draft();
        // A quit — asked about, and answered — leaves nothing to restore.
        a.run_excmd("add service".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("q".into());
        press(&mut a, "y");
        assert!(a.should_quit);
        a.end_draft();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "neither the draft nor its lock");
        let mut b = app();
        b.drafts = Some(dir);
        assert!(!b.offer_drafts() && b.confirm.is_none());
    }

    #[test]
    fn a_restored_draft_is_unsaved_until_it_is_written() {
        let dir = drafts("restore");
        let file = dir.join("orders.json");
        let mut a = app();
        a.drafts = Some(dir.clone());
        two(&mut a);
        a.run_excmd(format!("w {}", file.display()));
        a.run_excmd("add service".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("tabnew freeform notes".into());
        assert!(a.draft_wait(Instant::now()).is_some());
        a.write_draft();
        let held = a.workspace();
        // A running session's draft is its own: a second shapes started beside it is not asked.
        let mut b = app();
        b.drafts = Some(dir.clone());
        assert!(!b.offer_drafts(), "the session that wrote it is still running");
        // The session ends with no quit — as a crash ends it: the lock goes, the draft stays.
        drop(a);
        assert!(b.offer_drafts());
        let Some(Confirm::Recover { said, .. }) = &b.confirm else { panic!("{:?}", b.confirm) };
        assert_eq!(said, "draft from less than a minute ago: 2 tabs");
        press(&mut b, "r");
        assert_eq!(serde_json::to_value(b.workspace()).unwrap(), serde_json::to_value(&held).unwrap(), "every tab, as it was");
        assert_eq!(b.path.as_deref(), Some(file.as_path()), "and the file it belongs to");
        assert!(b.dirty(), "none of it is on disk");
        assert!(matches!(&b.status, Some((m, Tone::Note)) if m == "draft restored — not saved until :w"), "{:?}", b.status);
        assert_eq!(persistence::load(&file).unwrap().tabs.len(), 1, "restoring wrote nothing to the diagram's file");
        assert_eq!(drafts_in(&dir), 1, "the draft is this session's now, and the one restored is gone");
        let mut c = app();
        c.drafts = Some(dir.clone());
        assert!(!c.offer_drafts(), "it is b's, and b is running");
        // :w saves it, and the draft stays until everything open is saved.
        b.run_excmd("w".into());
        assert_eq!(persistence::load(&file).unwrap().tabs.len(), 2);
        assert_eq!(drafts_in(&dir), 1);
        b.run_excmd("wa".into());
        assert_eq!(drafts_in(&dir), 0, "every open diagram is in its file");
    }

    #[test]
    fn a_draft_names_the_files_saved_since_and_is_deleted_only_on_a_second_answer() {
        let dir = drafts("stale");
        let file = dir.join("orders.json");
        let mut a = app();
        a.drafts = Some(dir.clone());
        two(&mut a);
        a.run_excmd(format!("w {}", file.display()));
        a.run_excmd("add service".into());
        key(&mut a, KeyCode::Esc);
        a.write_draft();
        // The app's own save is not a change: the draft is written again after it.
        a.run_excmd("w".into());
        assert!(a.draft_wait(Instant::now()).is_some(), "the draft still says the file is as it was before the save");
        a.write_draft();
        drop(a);
        let mut b = app();
        b.drafts = Some(dir.clone());
        assert!(b.offer_drafts());
        assert!(matches!(&b.confirm, Some(Confirm::Recover { said, .. }) if !said.contains("changed on disk")), "{:?}", b.confirm);
        // Somebody else saves the file.
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap();
        key(&mut b, KeyCode::Esc);
        assert!(b.confirm.is_none() && matches!(&b.status, Some((m, _)) if m == "draft kept — :recover"), "{:?}", b.status);
        b.run_excmd("recover".into());
        assert!(matches!(&b.confirm, Some(Confirm::Recover { said, .. }) if said.ends_with("1 tab, orders.json changed on disk since")), "{:?}", b.confirm);
        // d asks again; anything but y keeps it.
        press(&mut b, "d");
        assert!(matches!(b.confirm, Some(Confirm::DeleteDraft(_))));
        press(&mut b, "n");
        assert_eq!(drafts_in(&dir), 1);
        b.run_excmd("recover".into());
        press(&mut b, "dy");
        assert_eq!(drafts_in(&dir), 0);
        assert!(matches!(&b.status, Some((m, _)) if m == "draft deleted"), "{:?}", b.status);
        b.run_excmd("recover".into());
        assert!(matches!(&b.status, Some((m, _)) if m == "no drafts to recover"), "{:?}", b.status);
    }

    #[test]
    fn restoring_a_draft_over_unsaved_work_asks_first() {
        let dir = drafts("over");
        let mut a = app();
        a.drafts = Some(dir.clone());
        two(&mut a);
        a.write_draft();
        drop(a);
        let mut b = app();
        b.drafts = Some(dir);
        b.run_excmd("add service".into());
        key(&mut b, KeyCode::Esc);
        b.run_excmd("recover".into());
        press(&mut b, "r");
        assert!(matches!(b.confirm, Some(Confirm::Discard(Pending::Restore(_)))), "{:?}", b.confirm);
        assert_eq!(b.doc.elements.len(), 1, "not yet");
        press(&mut b, "y");
        assert_eq!(b.doc.elements.len(), 2, "the draft's two shapes, in place of the one");
    }

    #[test]
    fn save_then_open_round_trips_through_the_command_line() {
        let mut a = app();
        two(&mut a);
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-app-{}.json", std::process::id()));
        a.run_excmd(format!("w {}", path.display()));
        assert!(!a.dirty());
        assert!(matches!(a.status, Some((ref m, Tone::Good)) if m.starts_with("saved")));
        let mut b = app();
        b.run_excmd(format!("o {}", path.display()));
        std::fs::remove_file(&path).ok();
        assert_eq!(b.doc, a.doc);
        assert!(b.cursor.is_some());
    }

    #[test]
    fn delete_asks_in_a_dialog_and_y_answers() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        press(&mut a, "d");
        assert!(matches!(a.confirm, Some(Confirm::DeleteElement(id)) if id == x));
        press(&mut a, "y");
        assert_eq!(a.doc.elements.len(), 1);
        assert!(a.doc.relations.is_empty());
        assert_eq!(a.cursor, Some(y), "the cursor lands somewhere real");
    }

    #[test]
    fn a_picked_set_takes_the_near_bends_of_a_line_that_leaves_it_and_one_shape_moved_alone_takes_none() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Service, "Billing", 2.0, 30.0);
        let (among, leaving) = (a.doc.connect(RelationKind::Request, x, y).unwrap(), a.doc.connect(RelationKind::Request, y, z).unwrap());
        a.doc.relation_mut(among).unwrap().bends = vec![(20.0, 10.0)];
        a.doc.relation_mut(leaving).unwrap().bends = vec![(40.0, 12.0), (40.0, 20.0), (10.0, 26.0)];
        // Not picking: the one shape moves, and a bend is a place on the page.
        a.set_cursor(y);
        press(&mut a, "J");
        assert_eq!(a.doc.relation(leaving).unwrap().bends, [(40.0, 12.0), (40.0, 20.0), (10.0, 26.0)]);
        press(&mut a, "K");
        // Picked, x and y: the line between them goes whole; the one that leaves for z takes
        // the two bends on y's half — the middle of three with them — and leaves z's.
        a.set_cursor(x);
        press(&mut a, "v");
        a.set_cursor(y);
        press(&mut a, " LL");
        assert_eq!(a.selection, vec![x, y]);
        assert_eq!(a.doc.relation(among).unwrap().bends, [(22.0, 10.0)]);
        assert_eq!(a.doc.relation(leaving).unwrap().bends, [(42.0, 12.0), (42.0, 20.0), (10.0, 26.0)], "the tail's half, by their order along the line");
        // And from the other end: z alone picked takes the last of them.
        key(&mut a, KeyCode::Esc);
        a.set_cursor(z);
        press(&mut a, "vJ");
        assert_eq!(a.doc.relation(leaving).unwrap().bends, [(42.0, 12.0), (42.0, 21.0), (10.0, 27.0)], "the head's half, the middle one with it");
        press(&mut a, "u");
        assert_eq!(a.doc.relation(leaving).unwrap().bends[2], (10.0, 26.0), "one undo step with the move");
    }

    #[test]
    fn each_picked_shape_is_tinted_and_named_in_reverse_and_a_line_between_two_is_the_set_s() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Service, "Billing", 60.0, 2.0);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        a.camera = (0.0, 0.0);
        press(&mut a, "v");
        a.set_cursor(y);
        press(&mut a, " ");
        assert_eq!(a.selection, vec![x, y]);
        let mut term = Terminal::new(TestBackend::new(110, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        // Where the diagram starts on the screen: found by the first shape's own name.
        let cells: Vec<(u16, u16)> = (0..buf.area.height).flat_map(|r| (0..buf.area.width).map(move |c| (c, r))).collect();
        let inside = |id: ElementId| {
            let e = a.doc.element(id).unwrap();
            let name: Vec<char> = e.label.chars().collect();
            let at = cells.iter().copied().find(|&(c, r)| name.iter().enumerate().all(|(i, ch)| c + (i as u16) < buf.area.width && buf[(c + i as u16, r)].symbol() == ch.to_string())).expect("the name is on the screen");
            (buf[at].fg, buf[at].bg, buf[(at.0, at.1 + 1)].bg)
        };
        let tint = theme::fade(theme::t().green, 28, theme::t().ground);
        assert_eq!(inside(x), (theme::t().inverse, theme::t().green, tint), "picked: its name reversed on green, its inside tinted");
        assert_eq!(inside(y).0, theme::t().inverse, "the cursor's is still the cursor's");
        assert_eq!(inside(y).1, theme::t().yellow);
        assert_ne!(inside(z).2, tint, "one not picked is as it was");
        assert!(cells.iter().any(|&at| buf[at].fg == theme::t().green && matches!(buf[at].symbol().chars().next(), Some(c) if ('\u{2800}'..='\u{28ff}').contains(&c) || "─│╌╎┄┆".contains(c))), "the line between the two picked is green");
    }

    #[test]
    fn picking_moves_copies_and_deletes_together() {
        let mut a = app();
        let (x, y) = two(&mut a);
        press(&mut a, "vl ");
        assert_eq!(a.selection, vec![x, y]);
        press(&mut a, "L");
        assert_eq!(a.doc.element(x).unwrap().x, 3.0);
        assert_eq!(a.doc.element(y).unwrap().x, 31.0);
        press(&mut a, "y");
        assert!(!a.visual);
        press(&mut a, "p");
        assert_eq!(a.doc.elements.len(), 4);
        press(&mut a, "vd");
        press(&mut a, "y");
        assert_eq!(a.doc.elements.len(), 3);
    }

    #[test]
    fn shift_ctrl_hjkl_moves_the_element_a_bigger_step() {
        let mut a = app();
        let (x, _) = two(&mut a);
        let before = a.doc.element(x).unwrap().clone();
        a.on_key(Stroke::ctrl('L').event());
        a.on_key(Stroke::ctrl('J').event());
        let e = a.doc.element(x).unwrap();
        assert_eq!((e.x, e.y), (before.x + BIG_STEP, before.y + BIG_STEP));
        press(&mut a, "2");
        a.on_key(Stroke::ctrl('H').event());
        assert_eq!(a.doc.element(x).unwrap().x, before.x + BIG_STEP - 2.0 * BIG_STEP, "a count multiplies the fours");
    }

    #[test]
    fn a_grouping_moves_with_what_is_inside_it() {
        let mut a = app();
        let g = a.doc.add(Grouping, "CRM", 0.0, 0.0);
        let inside = a.doc.add(Service, "", 2.0, 2.0);
        a.set_cursor(g);
        press(&mut a, "J");
        assert_eq!(a.doc.element(inside).unwrap().y, 3.0);
        assert_eq!(a.doc.element(g).unwrap().y, 1.0);
    }

    #[test]
    fn f_jumps_by_letter_and_search_finds_a_label() {
        let mut a = app();
        let (x, y) = two(&mut a);
        press(&mut a, "fb");
        assert_eq!(a.cursor, Some(y), "b is the second element in reading order");
        press(&mut a, "/");
        press(&mut a, "crm");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.cursor, Some(x));
    }

    #[test]
    fn lint_jumps_to_the_first_refused_relation() {
        let mut a = app();
        let p = a.doc.add(Task, "Pay", 0.0, 0.0);
        let n = a.doc.add(Node, "db", 40.0, 0.0);
        let bad = a.doc.connect(RelationKind::Sequence, p, n).unwrap();
        a.set_cursor(n);
        a.run_excmd("lint".into());
        assert_eq!(a.cursor, Some(p));
        assert_eq!(a.focused_relation(), Some(bad));
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.starts_with("1 refused")));
    }

    #[test]
    fn layout_and_idiom_are_one_undo_step_each() {
        let mut a = app();
        a.run_excmd("idiom request".into());
        assert_eq!(a.doc.elements.len(), 4);
        assert_eq!(a.undo.len(), 1);
        a.run_excmd("layout flow".into());
        assert_eq!(a.undo.len(), 2);
        press(&mut a, "uu");
        assert!(a.doc.elements.is_empty());
    }

    #[test]
    fn the_menu_runs_a_command_by_replaying_its_keys() {
        let mut a = app();
        two(&mut a);
        press(&mut a, "?");
        assert!(a.help.is_some());
        press(&mut a, "v");
        assert!(a.help.is_none());
        assert!(a.visual, "v from the menu did what v does");
    }

    #[test]
    fn the_manual_opens_at_a_topic_and_q_closes_it() {
        let mut a = app();
        a.run_excmd("help service".into());
        assert_eq!(a.manual.as_ref().unwrap().page_name(), "service");
        press(&mut a, "q");
        assert!(a.manual.is_none());
        a.run_excmd("help nonsense-topic".into());
        assert!(a.manual.is_none());
    }

    #[test]
    fn o_opens_a_related_shape_off_the_cursor_on_an_architecture_tab() {
        // On the infrastructure layer, where no line is specific enough to be suggested from
        // a node — a link or a route reaches everything — so picking a kind asks which line.
        let mut a = app();
        on_layer(&mut a, View::Infrastructure);
        let x = a.doc.add(Node, "web", 2.0, 2.0);
        a.doc.add(Gateway, "edge", 30.0, 2.0);
        a.set_cursor(x);
        press(&mut a, "o");
        assert!(matches!(a.palette.as_ref().map(|p| p.purpose), Some(palette::Purpose::Relate(ShapeKind::Node))));
        press(&mut a, "database");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.elements.len(), 3);
        assert!(a.relpick.is_some(), "an architecture tab asks the kind of relation");
        key(&mut a, KeyCode::Enter);
        let new = a.doc.elements[2].id;
        let r = a.doc.relations.iter().find(|r| r.from == x && r.to == new).expect("related from the cursor's shape");
        assert_eq!(r.kind, RelationKind::NetworkLink, "the first of the layer's lines the rules allow");
        assert_eq!(a.cursor, Some(new));
        assert!(a.insert.is_some(), "and the label is the next thing typed");
        press(&mut a, "Contacts v2");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(new).unwrap().label, "Contacts v2");
    }

    #[test]
    fn a_suggested_line_off_an_object_type_is_drawn_without_the_picker() {
        let mut a = app();
        a.run_excmd("view ontology".into());
        a.run_excmd("add object_type".into());
        press(&mut a, "Truck");
        key(&mut a, KeyCode::Esc);
        let truck = a.cursor.unwrap();
        press(&mut a, "o");
        let p = a.palette.as_ref().unwrap();
        assert_eq!(p.via(), Some(RelationKind::LinkType), "the palette opens on the first suggested line");
        press(&mut a, "implements");
        key(&mut a, KeyCode::Enter);
        assert!(a.relpick.is_none(), "the line was the answer: no picker");
        let r = a.doc.relations.iter().find(|r| r.from == truck).expect("drawn from the object type");
        assert_eq!((r.kind, a.doc.element(r.to).unwrap().kind), (RelationKind::Implements, ShapeKind::Interface));
        assert!(a.insert.is_some(), "and the new interface's label is next");
        press(&mut a, "Vehicle");
        key(&mut a, KeyCode::Esc);
        assert!(a.doc.lint().is_empty());
    }

    #[test]
    fn o_on_a_freeform_tab_draws_a_plain_link_and_asks_nothing() {
        let mut a = app();
        a.run_excmd("tabnew freeform sketch".into());
        a.run_excmd("add box".into());
        press(&mut a, "start");
        key(&mut a, KeyCode::Esc);
        let first = a.cursor.unwrap();
        press(&mut a, "o");
        press(&mut a, "circle");
        key(&mut a, KeyCode::Enter);
        assert!(a.relpick.is_none(), "no kinds of relation on a freeform tab");
        assert!(a.insert.is_some());
        press(&mut a, "end");
        key(&mut a, KeyCode::Esc);
        let r = &a.doc.relations[0];
        assert_eq!((r.kind, r.from), (RelationKind::Link, first));
        assert!(a.doc.lint().is_empty());
        // The link's look is configured on the sheet: tab onto it, c, the style tab, cycle.
        key(&mut a, KeyCode::Tab);
        press(&mut a, "c");
        let sh = a.sheet.as_ref().unwrap();
        assert_eq!((sh.tab, sh.field().unwrap().name), (form::Tab::Text, "label"), "opened from the centre node, on its label");
        key(&mut a, KeyCode::BackTab);
        press(&mut a, "jjjjjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "head");
        press(&mut a, "l");
        assert_eq!(a.doc.relations[0].notation().head, End::Open, "arrow → open-arrow");
        press(&mut a, "kkk");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "line");
        press(&mut a, "l");
        assert_eq!(a.doc.relations[0].notation().line, LineStyle::Dashed);
    }

    #[test]
    fn a_link_has_three_nodes_each_with_its_own_label() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Link, x, y).unwrap();
        // The walk lands on the relation between the two shapes, then tab walks its nodes.
        press(&mut a, "l");
        assert_eq!(a.focused_relation(), Some(r), "l from the left shape reaches the link before the right shape");
        assert_eq!(a.node, LinkNode::Centre);
        key(&mut a, KeyCode::BackTab);
        assert_eq!(a.node, LinkNode::Tail);
        press(&mut a, "t");
        press(&mut a, "1");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.node, LinkNode::Head);
        press(&mut a, "t");
        press(&mut a, "n");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.node, LinkNode::Centre, "tab wraps round the three nodes");
        press(&mut a, "t");
        press(&mut a, "has");
        key(&mut a, KeyCode::Esc);
        let rel = a.doc.relation(r).unwrap();
        assert_eq!((rel.tail_label.as_deref(), rel.label.as_deref(), rel.head_label.as_deref()), (Some("1"), Some("has"), Some("n")));
        // Walking on: l again reaches the right shape; h from there is the link again.
        press(&mut a, "l");
        assert_eq!((a.cursor, a.focused_relation()), (Some(y), None));
        press(&mut a, "h");
        assert_eq!(a.focused_relation(), Some(r));
        // gd from an end goes to that end.
        key(&mut a, KeyCode::Tab);
        press(&mut a, "gd");
        assert_eq!(a.cursor, Some(y));
        press(&mut a, "gT");
        assert_eq!(a.cursor, Some(y), "gT with one tab is refused and does nothing");
    }

    #[test]
    fn diagram_pins_the_sheet_on_the_diagram_and_enter_on_a_colour_opens_the_picker() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, _) = two(&mut a);
        a.run_excmd("diagram".into());
        let sh = a.sheet.as_ref().unwrap();
        assert_eq!((sh.target, sh.pinned, sh.focused), (Some(Target::Diagram), true, true));
        assert_eq!(sh.field().unwrap().name, "rounded");
        press(&mut a, " ");
        assert!(a.doc.metadata.page.rounded, "space flips a yes/no on the diagram");
        // Down to the background and enter: the picker, over the sheet.
        press(&mut a, "jjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "background");
        key(&mut a, KeyCode::Enter);
        assert!(a.colour.is_some(), "the picker is up");
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("colour · background") && out.contains("swatches") && out.contains("palette"), "{out}");
        assert_eq!(a.sheet.as_ref().unwrap().target, Some(Target::Diagram), "pinned: drawing did not retarget it to the cursor's shape");
        // Pick a swatch: written through the form, remembered as recent, the sheet refreshed.
        press(&mut a, "jjl");
        key(&mut a, KeyCode::Enter);
        assert!(a.colour.is_none());
        let bg = a.doc.metadata.page.background.expect("a background was set");
        assert!(matches!(bg, Colour::Hex(_)));
        assert_eq!(a.recent_colours, vec![bg]);
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().value, bg.hex());
        // A colour picked on a shape goes the same way, and the recent row offers it.
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.metadata.page.background, None, "one undo step");
        assert!(a.sheet.is_none(), "esc closes the dialog");
        press(&mut a, "c");
        assert_eq!(a.sheet.as_ref().unwrap().target, Some(Target::Element(x)), "and c opens it on the shape under the cursor");
        press(&mut a, "jjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "colour");
        key(&mut a, KeyCode::Enter);
        let pk = a.colour.as_ref().unwrap();
        assert_eq!(pk.rows[1].title, "recent");
        press(&mut a, "x");
        assert!(a.colour.is_none() && a.doc.element(x).unwrap().color.is_none(), "x picks none");
    }

    #[test]
    fn shift_ctrl_moves_the_shape_whatever_the_terminal_and_its_relations_follow() {
        // The kitty protocol: shift+ctrl+j arrives as `j` with both modifiers; ctrl+j alone
        // is the linked shape.
        let mut a = app();
        a.enhanced_keys = true;
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        a.doc.relation_mut(r).unwrap().from_port = Some(Port::Handle(5));
        let before = a.doc.element(x).unwrap().clone();
        let ends = a.doc.end_points(a.doc.relation(r).unwrap()).unwrap();
        a.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL | KeyModifiers::SHIFT));
        assert!(a.palette.is_none(), "not the add dialog");
        assert_eq!(a.doc.element(x).unwrap().y, before.y + BIG_STEP, "moved four down");
        let after = a.doc.end_points(a.doc.relation(r).unwrap()).unwrap();
        assert_eq!(after.0, (ends.0.0, ends.0.1 + BIG_STEP), "the relation's end at the port moved with it");
        assert_eq!(after.1.0, ends.1.0, "the far end, unported, still sits on the other shape's edge");
        a.on_key(Stroke::ctrl('j').event());
        assert!(a.palette.is_some(), "ctrl alone: the linked shape");
        key(&mut a, KeyCode::Esc);
        // A plain terminal: ctrl+j is all that arrives, and it moves; the linked shape
        // keeps its corners.
        let mut a = app();
        let (x, _) = two(&mut a);
        let before = a.doc.element(x).unwrap().clone();
        a.on_key(Stroke::ctrl('j').event());
        assert!(a.palette.is_none(), "no dialog on a plain terminal");
        assert_eq!(a.doc.element(x).unwrap().y, before.y + BIG_STEP);
        a.on_key(Stroke::ctrl('h').event());
        assert_eq!(a.doc.element(x).unwrap().x, before.x - BIG_STEP, "and ctrl+h, which arrives as itself");
        a.on_key(Stroke::ctrl('u').event());
        assert!(a.palette.is_some(), "a corner still opens a linked shape");
        key(&mut a, KeyCode::Esc);
        // Inside the shape, ctrl+hjkl keep their reshape meaning on a plain terminal.
        press(&mut a, "i");
        a.on_key(Stroke::ctrl('j').event());
        assert!(a.palette.is_some(), "inside: a linked shape on that side");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Esc);
        let w = a.whereami();
        assert!(w.plain_keys);
        assert_eq!(keymap::resolve(&Stroke::ctrl('H').event(), None, &w), keymap::Resolved::Allow, "the table sees the move");
        let linked = keymap::COMMANDS.iter().find(|c| c.keys == "^h ^j ^k ^l" && c.section == keymap::Section::Relate).unwrap();
        assert!(matches!((linked.avail)(&w), keymap::Avail::No(why) if why.contains("shift+ctrl as ctrl")), "the menu says why the side chords are not the linked shape here");
    }

    #[test]
    fn a_adds_a_shape_on_its_own_from_anywhere_on_the_diagram() {
        let mut a = app();
        press(&mut a, "a");
        assert!(a.palette.is_some(), "on an empty diagram too");
        assert_eq!(a.palette.as_ref().unwrap().dir, None, "unconnected: no direction");
        press(&mut a, "topic");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.elements.len(), 1);
        assert!(a.doc.relations.is_empty());
        key(&mut a, KeyCode::Esc);
        press(&mut a, "a");
        assert!(a.palette.is_some(), "and with the cursor on a shape");
    }

    #[test]
    fn the_picker_on_a_fill_calls_blank_auto_and_a_look_dresses_the_shape() {
        let mut a = app();
        let (x, _) = two(&mut a);
        press(&mut a, "c");
        press(&mut a, "j");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "fill");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.colour.as_ref().unwrap().blank, "auto — the layer's own");
        press(&mut a, "jjl");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.doc.element(x).unwrap().fill, crate::model::Fill::Colour(_)));
        key(&mut a, KeyCode::Enter);
        press(&mut a, "x");
        assert_eq!(a.doc.element(x).unwrap().fill, crate::model::Fill::Auto, "x on a fill is auto");
        press(&mut a, "k");
        press(&mut a, "l");
        assert_eq!(a.doc.element(x).unwrap().look(), "paper", "l on the look cycles the eight");
        press(&mut a, "lll");
        assert_eq!(a.doc.element(x).unwrap().look(), "green");
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let e = a.doc.element(x).unwrap().clone();
        // The inside of a filled shape is tinted: a cell inside it is not the ground.
        let inside = &buf[((e.x + 2.0) as u16, (e.y + 2.0) as u16 + 1)];
        assert!(matches!(inside.bg, Color::Rgb(..)), "tinted inside: {:?}", inside.bg);
    }

    #[test]
    fn the_sheet_shows_the_diagram_when_the_cursor_is_on_nothing() {
        let mut a = app();
        press(&mut a, "c");
        assert_eq!(a.sheet.as_ref().unwrap().target, Some(Target::Diagram));
        press(&mut a, "t");
        press(&mut a, "Shop");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.metadata.title.as_deref(), Some("Shop"), "t on the diagram is its title");
    }

    #[test]
    fn presenting_shows_the_diagram_alone_and_esc_comes_back() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        let mut a = app();
        two(&mut a);
        press(&mut a, "\\");
        assert!(a.present);
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("CRM") && !out.contains("shapes") && !out.contains("·"), "no chrome, no grid");
        press(&mut a, "l");
        assert!(a.present, "editing keys are refused while presenting");
        key(&mut a, KeyCode::Esc);
        assert!(!a.present);
    }

    #[test]
    fn render_writes_a_png_when_a_font_is_on_this_machine() {
        let mut a = app();
        two(&mut a);
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-render-{}.png", std::process::id()));
        a.run_excmd(format!("render {} 12", path.display()));
        match &a.status {
            Some((m, Tone::Good)) => {
                assert!(m.starts_with("rendered"), "{m}");
                let bytes = std::fs::read(&path).unwrap();
                std::fs::remove_file(&path).ok();
                assert!(bytes.starts_with(b"\x89PNG"), "a real PNG");
            }
            Some((m, _)) => {
                assert!(m.contains("no monospace font"), "the only acceptable failure is a fontless machine: {m}");
            }
            None => panic!("render said nothing"),
        }
    }

    #[test]
    fn c_opens_the_sheet_and_a_field_is_stepped_into_typed_and_left() {
        let mut a = app();
        let (x, _) = two(&mut a);
        press(&mut a, "c");
        assert!(a.sheet.as_ref().is_some_and(|s| s.focused));
        assert_eq!(a.whereami().mode, Mode::Sheet);
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.sheet.as_ref().unwrap().tab, form::Tab::Arrange);
        press(&mut a, "jjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "width");
        press(&mut a, "i");
        key(&mut a, KeyCode::Backspace);
        key(&mut a, KeyCode::Backspace);
        press(&mut a, "24");
        key(&mut a, KeyCode::Esc);
        assert!(a.sheet.as_ref().unwrap().editing.is_none(), "esc leaves the field");
        assert_eq!(a.doc.element(x).unwrap().w, 24.0);
        // A value that will not go: enter says why and stays; esc gives up on it.
        press(&mut a, "i");
        press(&mut a, "x");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.contains("whole number")));
        assert!(a.sheet.as_ref().unwrap().editing.is_some());
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(x).unwrap().w, 24.0, "nothing was written");
        // The kind cycles with h/l, and the picture behind follows at once.
        press(&mut a, "kkk");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "kind");
        press(&mut a, "l");
        assert_eq!(a.doc.element(x).unwrap().kind, ShapeKind::Microservice, "the next kind along from a service");
        // t is the text key here too: the text tab, on the label.
        press(&mut a, "t");
        assert_eq!(a.sheet.as_ref().unwrap().tab, form::Tab::Text);
        press(&mut a, " v2");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(x).unwrap().label, "CRM v2");
        // esc closes it: a dialog is asked for, used and gone.
        key(&mut a, KeyCode::Esc);
        assert!(a.sheet.is_none());
        assert_eq!(a.whereami().mode, Mode::Normal);
        // On the next shape it is the same dialog, in the middle, with a tab for each sort
        // of property — and it takes no columns from the diagram.
        press(&mut a, "l");
        press(&mut a, "c");
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let sh = a.sheet.as_ref().unwrap();
        assert_eq!(sh.target, Some(Target::Element(1)), "on the shape the cursor moved to");
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains(" style ") && out.contains(" text ") && out.contains(" arrange "), "with its tabs: {out}");
        assert_eq!(a.view_size.0, 120, "the diagram keeps its columns");
        // Right beside the shape it is about: level with its top, a gap to its right.
        let (area, e) = (a.sheet_area.unwrap(), a.doc.element(1).unwrap().clone());
        assert_eq!((area.x, area.y, area.width), (e.right() as u16 + 3, e.y as u16 + 2, sheet::WIDTH), "{area:?}");
        let title: String = (area.x..area.right()).map(|x| term.backend().buffer()[(x, area.y)].symbol().to_string()).collect();
        assert!(title.trim_start().starts_with("Contacts API"), "named for the shape, and nothing more: {title:?}");
        assert!(area.height <= 12, "and no taller than its fields: {area:?}");
        assert_eq!(a.whereami().mode, Mode::Sheet, "and it has the keyboard");
        press(&mut a, "q");
        assert!(a.sheet.is_none());
        press(&mut a, "uuu");
        let e = a.doc.element(x).unwrap();
        assert_eq!((e.w, e.kind, e.label.as_str()), (16.0, ShapeKind::Service, "CRM"), "one undo step per field");
    }

    #[test]
    fn h_and_l_step_a_number_on_the_sheet_as_they_cycle_a_choice() {
        let mut a = app();
        let (x, _) = two(&mut a);
        a.set_cursor(x);
        press(&mut a, "c");
        while a.sheet.as_ref().unwrap().tab != form::Tab::Arrange {
            key(&mut a, KeyCode::Tab);
        }
        while a.sheet.as_ref().unwrap().field().unwrap().name != "width" {
            press(&mut a, "j");
        }
        let w = a.doc.element(x).unwrap().w;
        press(&mut a, "ll");
        assert_eq!(a.doc.element(x).unwrap().w, w + 2.0, "l steps up by one, each press");
        press(&mut a, "h");
        assert_eq!(a.doc.element(x).unwrap().w, w + 1.0);
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().value, format!("{}", w + 1.0), "the sheet shows it at once");
        // Past the floor, apply's own words, and nothing changes.
        a.doc.element_mut(x).unwrap().w = 4.0;
        a.sheet.as_mut().unwrap().refresh(&a.doc);
        press(&mut a, "h");
        assert_eq!(a.doc.element(x).unwrap().w, 4.0);
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().w, w + 2.0, "each step is one undo — the refused one left none");
        // H/L: ten at a time, one undo, and a big step stops at the limit rather than short of it.
        press(&mut a, "c");
        while a.sheet.as_ref().unwrap().tab != form::Tab::Arrange {
            key(&mut a, KeyCode::Tab);
        }
        while a.sheet.as_ref().unwrap().field().unwrap().name != "width" {
            press(&mut a, "j");
        }
        press(&mut a, "L");
        assert_eq!(a.doc.element(x).unwrap().w, w + 12.0);
        a.doc.element_mut(x).unwrap().w = 7.0;
        a.sheet.as_mut().unwrap().refresh(&a.doc);
        press(&mut a, "H");
        assert_eq!(a.doc.element(x).unwrap().w, 4.0, "7 less ten stops at width's floor of 4");
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().w, 7.0, "the whole big step is one undo");
        // On a choice, H/L are h/l: one along.
        press(&mut a, "c");
        while a.sheet.as_ref().unwrap().tab != form::Tab::Arrange {
            key(&mut a, KeyCode::Tab);
        }
        while a.sheet.as_ref().unwrap().field().unwrap().name != "kind" {
            press(&mut a, "k");
        }
        let kind = a.doc.element(x).unwrap().kind;
        press(&mut a, "L");
        let next = ShapeKind::ALL[(ShapeKind::ALL.iter().position(|k| *k == kind).unwrap() + 1) % ShapeKind::ALL.len()];
        assert_eq!(a.doc.element(x).unwrap().kind, next);
    }

    #[test]
    fn the_layer_browser_makes_hides_locks_and_moves_between_layers() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.run_excmd("stack".into());
        assert!(a.layers.is_some());
        // A new layer, named; it becomes current, and the next shape lands on it.
        press(&mut a, "n");
        press(&mut a, "notes");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.layers.len(), 2);
        let notes = a.doc.layers[1].id;
        assert_eq!(a.doc.metadata.layer, notes);
        key(&mut a, KeyCode::Esc);
        a.run_excmd("add text".into());
        press(&mut a, "hi");
        key(&mut a, KeyCode::Esc);
        let t = a.cursor.unwrap();
        assert_eq!(a.doc.element(t).unwrap().layer, notes);
        // Move the cursor's shape down to layer 1 with m on that row.
        a.run_excmd("stack".into());
        press(&mut a, "j");
        assert_eq!(a.layers.as_ref().unwrap().selected(&a.doc), Some(0));
        press(&mut a, "m");
        assert_eq!(a.doc.element(t).unwrap().layer, 0);
        // Hide the top layer: nothing on it; hide layer 1: the cursor has nowhere to be.
        press(&mut a, "k ");
        assert!(!a.doc.layers[1].visible);
        assert!(a.cursor.is_some(), "still on layer 1, which shows");
        press(&mut a, "j ");
        assert!(!a.doc.layers[0].visible);
        assert!(a.cursor.is_none(), "every shape is hidden, so the cursor is on nothing");
        press(&mut a, " ");
        assert_eq!(a.cursor, Some(x), "shown again: the first shape in reading order");
        // Lock layer 1: its shapes refuse to move.
        press(&mut a, "l");
        assert!(a.doc.layers[0].locked);
        key(&mut a, KeyCode::Esc);
        press(&mut a, "L");
        assert_eq!(a.doc.element(x).unwrap().x, 2.0, "did not move");
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.starts_with("locked")));
        let _ = y;
        // Rename, reorder, delete — on layer 1, the bottom row.
        a.run_excmd("stack".into());
        press(&mut a, "j");
        press(&mut a, "r");
        for _ in 0..8 {
            key(&mut a, KeyCode::Backspace);
        }
        press(&mut a, "base");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.layers[0].name, "base");
        press(&mut a, "K");
        assert_eq!(a.doc.layers[1].name, "base", "moved up the stack");
        assert_eq!(a.layers.as_ref().unwrap().selected(&a.doc), Some(0), "the browser follows the layer it moved");
        press(&mut a, "d");
        assert_eq!(a.doc.layers.len(), 1);
        press(&mut a, "d");
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.contains("only layer")));
    }

    #[test]
    fn the_arrange_tab_reorders_within_a_layer_from_the_sheet() {
        let mut a = app();
        let (x, y) = two(&mut a);
        press(&mut a, "c");
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Tab);
        press(&mut a, "jjjjjjjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "to front");
        key(&mut a, KeyCode::Enter);
        let order: Vec<ElementId> = a.doc.elements_in_order().iter().map(|e| e.id).collect();
        assert_eq!(order, vec![y, x]);
        press(&mut a, "jjjjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "locked");
        press(&mut a, " ");
        assert!(a.doc.element(x).unwrap().locked, "space flips a yes/no");
        press(&mut a, "kkkkkkkkkk");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "width");
        press(&mut a, "i9");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.starts_with("locked")));
    }

    #[test]
    fn on_a_narrow_terminal_the_sheet_floats_only_while_it_has_the_keys() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        two(&mut a);
        press(&mut a, "c");
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        assert_eq!(a.view_size.0, 80, "no dock on a narrow terminal");
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("arrange"), "floating while focused");
        key(&mut a, KeyCode::Esc);
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(!out.contains("arrange"), "and out of the way when the diagram has the keys");
    }

    #[test]
    fn a_relation_is_configured_the_same_way_and_reversed_from_its_arrange_tab() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        press(&mut a, "c");
        let sh = a.sheet.as_ref().unwrap();
        assert_eq!((sh.tab, sh.field().unwrap().name), (form::Tab::Text, "label"), "from the centre node, the centre label");
        key(&mut a, KeyCode::BackTab);
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "kind");
        press(&mut a, "l");
        assert_eq!(a.doc.relation(r).unwrap().kind, RelationKind::Publishes);
        press(&mut a, "t");
        press(&mut a, "uses");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.relation(r).unwrap().label.as_deref(), Some("uses"));
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.sheet.as_ref().unwrap().tab, form::Tab::Arrange);
        press(&mut a, "l");
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::Handle(0)), "auto → tl");
        press(&mut a, "jjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "reverse");
        key(&mut a, KeyCode::Enter);
        let rel = a.doc.relation(r).unwrap();
        assert_eq!((rel.from, rel.to), (y, x), "reversed");
        assert_eq!(a.cursor, Some(x), "the cursor's shape is unchanged");
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.relation(r).unwrap().from, x, "one undo step");
    }

    #[test]
    fn inside_a_shape_a_ctrl_direction_opens_a_linked_shape_that_way_anchored_at_the_ports() {
        let mut a = app();
        on_layer(&mut a, View::Infrastructure);
        // A gateway and a database are the same height, so "level" is exact.
        let x = a.doc.add(Gateway, "edge", 20.0, 20.0);
        a.set_cursor(x);
        press(&mut a, "i");
        a.on_key(Stroke::ctrl('l').event());
        assert!(matches!(a.palette.as_ref().map(|p| p.purpose), Some(palette::Purpose::Relate(_))), "the add dialog, relating");
        press(&mut a, "database");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter); // the best kind of relation
        let new = a.doc.elements[1].clone();
        let from = a.doc.element(x).unwrap().clone();
        assert!(new.x >= from.right(), "to the right");
        assert_eq!(new.y, from.y, "level with it");
        let r = a.doc.relations[0].clone();
        assert_eq!((r.from, r.to, r.from_port, r.to_port), (x, new.id, Some(Port::Handle(3)), Some(Port::Handle(7))), "anchored right handle → left handle");
        assert!(a.insert.is_some(), "and the label is next");
        key(&mut a, KeyCode::Esc);
        // A corner: ^n opens down-right, anchored at the bottom-right handle.
        a.set_cursor(x);
        press(&mut a, "i");
        a.on_key(Stroke::ctrl('n').event());
        press(&mut a, "storage");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter);
        let corner = a.doc.elements[2].clone();
        assert!(corner.x >= from.right() && corner.y >= from.bottom(), "down and right: {:?}", (corner.x, corner.y));
        assert_eq!(a.doc.relations[1].from_port, Some(Port::Handle(4)));
        key(&mut a, KeyCode::Esc);
        // `o` on a handle opens out of that handle: walk to the top handle first.
        a.set_cursor(x);
        press(&mut a, "i");
        press(&mut a, "kh");
        assert_eq!(a.reshape.unwrap().handle, 1, "the top handle");
        press(&mut a, "o");
        press(&mut a, "node");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter);
        let above = a.doc.elements[3].clone();
        assert!(above.bottom() <= from.y, "above");
        assert_eq!(a.doc.relations[2].from_port, Some(Port::Handle(1)));
    }

    #[test]
    fn the_direction_can_change_in_the_dialog_before_the_shape_is_added() {
        let mut a = app();
        let x = a.doc.add(Service, "CRM", 20.0, 20.0);
        a.set_cursor(x);
        press(&mut a, "i");
        a.on_key(Stroke::ctrl('l').event());
        assert_eq!(a.palette.as_ref().unwrap().dir, Some(3), "opened to the right");
        // Change of mind: ^k while the dialog is up.
        a.on_key(Stroke::ctrl('k').event());
        assert_eq!(a.palette.as_ref().unwrap().dir, Some(1));
        // …or tab onto the compass and press a bare key — a diagonal this time.
        key(&mut a, KeyCode::Tab);
        assert!(a.palette.as_ref().unwrap().compass);
        press(&mut a, "n");
        assert_eq!(a.palette.as_ref().unwrap().dir, Some(4));
        assert_eq!(a.palette.as_ref().unwrap().filter, "", "the compass took the key, not the search");
        key(&mut a, KeyCode::Tab);
        press(&mut a, "api");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter);
        let from = a.doc.element(x).unwrap().clone();
        let new = a.doc.elements[1].clone();
        assert!(new.x >= from.right() && new.y >= from.bottom(), "down-right, as finally chosen");
        assert_eq!(a.doc.relations[0].from_port, Some(Port::Handle(4)));
    }

    #[test]
    fn from_the_diagram_a_ctrl_direction_opens_a_linked_shape_without_stepping_in() {
        let mut a = app();
        a.enhanced_keys = true;
        on_layer(&mut a, View::Infrastructure);
        let x = a.doc.add(Node, "web", 20.0, 20.0);
        a.set_cursor(x);
        a.on_key(Stroke::ctrl('j').event());
        assert!(a.palette.is_some(), "the add dialog, from nav mode");
        assert_eq!(a.palette.as_ref().unwrap().dir, Some(5), "below");
        press(&mut a, "database");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter);
        let from = a.doc.element(x).unwrap().clone();
        let new = a.doc.elements[1].clone();
        assert!(new.y >= from.bottom(), "below it");
        assert_eq!(a.doc.relations[0].from_port, Some(Port::Handle(5)));
        key(&mut a, KeyCode::Esc);
        a.set_cursor(x);
        a.on_key(Stroke::ctrl('u').event());
        assert_eq!(a.palette.as_ref().unwrap().dir, Some(2), "up-right, a corner");
        key(&mut a, KeyCode::Esc);
        // On a relation it is refused with the reason, not silently ignored.
        key(&mut a, KeyCode::Tab);
        a.on_key(Stroke::ctrl('l').event());
        assert!(a.palette.is_none());
        assert!(matches!(a.status, Some((_, Tone::Bad))), "refused, with a reason: {:?}", a.status);
    }

    #[test]
    fn a_patched_handle_can_be_disconnected_or_its_end_picked_up_and_moved() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        press(&mut a, "i");
        assert_eq!(a.reshape.unwrap().handle, 3, "the right handle, where the relation leaves");
        assert!(a.whereami().patched);
        // Pick it up, walk to the top handle, place it.
        key(&mut a, KeyCode::Enter);
        assert!(a.reshape.unwrap().moving.is_some());
        press(&mut a, "kh");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::Handle(1)), "re-anchored at the top");
        assert!(a.reshape.unwrap().moving.is_none());
        assert!(a.doc.at_port(x, 3).is_empty() && a.doc.at_port(x, 1) == vec![r]);
        // Pick it up again and esc: back where it was.
        key(&mut a, KeyCode::Enter);
        press(&mut a, "jl");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::Handle(1)));
        assert_eq!(a.reshape.unwrap().handle, 1, "the cursor went back to the handle it took the end from");
        // x disconnects.
        press(&mut a, "x");
        assert!(a.doc.relations.is_empty());
        assert!(matches!(a.status, Some((ref m, _)) if m == "disconnected"));
        press(&mut a, "x");
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.contains("nothing is attached")));
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.relations.len(), 1, "undo brings the relation back");
    }

    #[test]
    fn reshaping_walks_the_handles_and_drags_the_one_in_hand() {
        let mut a = app();
        let (x, _) = two(&mut a);
        let before = a.doc.element(x).unwrap().clone();
        press(&mut a, "i");
        assert!(matches!(a.reshape, Some(Reshape { handle: 3, held: false, moving: None })), "starts on the right handle");
        press(&mut a, "j");
        assert_eq!(a.reshape.unwrap().handle, 4, "down from the right handle is the bottom-right corner");
        press(&mut a, "h");
        assert_eq!(a.reshape.unwrap().handle, 5, "left along the bottom is the bottom handle");
        press(&mut a, "jj");
        assert_eq!(a.doc.element(x).unwrap().h, before.h, "walking never resizes");
        key(&mut a, KeyCode::Enter);
        assert!(a.reshape.unwrap().held);
        press(&mut a, "jj");
        a.on_key(Stroke::ctrl('j').event());
        let e = a.doc.element(x).unwrap().clone();
        assert_eq!(e.h, before.h + 2.0 + BIG_STEP, "the bottom edge moved, one cell twice and four once");
        assert_eq!(e.y, before.y, "the top edge stayed");
        key(&mut a, KeyCode::Esc);
        assert!(!a.reshape.unwrap().held, "esc lets go");
        press(&mut a, "kkkk");
        assert_eq!(a.reshape.unwrap().handle, 1, "up from the bottom reaches the top");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "K");
        let e = a.doc.element(x).unwrap().clone();
        assert_eq!(e.y, before.y - BIG_STEP, "the top edge moved up four");
        assert_eq!(e.bottom(), before.bottom() + 2.0 + BIG_STEP, "the bottom edge stayed where it was");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Esc);
        assert!(a.reshape.is_none(), "a second esc leaves");
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().y, before.y, "each grab is one undo step");
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().h, before.h);
    }

    #[test]
    fn a_box_never_shrinks_past_its_minimum_and_corners_move_two_edges() {
        let mut a = app();
        let (x, _) = two(&mut a);
        press(&mut a, "i");
        press(&mut a, "khh");
        assert_eq!(a.reshape.unwrap().handle, 0, "top-left: up to the corner, then along the top");
        key(&mut a, KeyCode::Enter);
        for _ in 0..30 {
            press(&mut a, "l");
            press(&mut a, "j");
        }
        let e = a.doc.element(x).unwrap().clone();
        assert_eq!(e.w, MIN_W);
        assert_eq!(e.h, MIN_H);
        press(&mut a, "hk");
        let e = a.doc.element(x).unwrap().clone();
        assert_eq!((e.w, e.h), (MIN_W + 1.0, MIN_H + 1.0), "a corner grows both ways");
    }

    #[test]
    fn reshaping_is_the_same_gesture_on_a_freeform_tab() {
        let mut a = app();
        a.run_excmd("tabnew freeform sketch".into());
        a.run_excmd("add circle".into());
        key(&mut a, KeyCode::Esc);
        let id = a.cursor.unwrap();
        let before = a.doc.element(id).unwrap().clone();
        press(&mut a, "i");
        key(&mut a, KeyCode::Enter);
        a.on_key(Stroke::ctrl('l').event());
        press(&mut a, "l");
        assert_eq!(a.doc.element(id).unwrap().w, before.w + BIG_STEP + 1.0, "the right edge moved");
        assert_eq!(a.doc.element(id).unwrap().x, before.x, "the left edge stayed");
        assert!(a.doc.lint().is_empty());
    }

    #[test]
    fn an_architecture_tab_is_five_layers_and_gl_turns_to_the_next() {
        let mut a = App::new();
        a.loading = false;
        assert_eq!(a.layers(), (&View::FIVE[..], 0), "a new diagram is architecture, on its first layer");
        assert_eq!(a.doc.metadata.view, View::Data);
        press(&mut a, "gl");
        assert_eq!(a.doc.metadata.view, View::Infrastructure);
        assert!(matches!(&a.status, Some((m, Tone::Layer(crate::ontology::Layer::Infrastructure))) if m.starts_with("infrastructure — what it runs on")), "what the layer is, in the layer's colour: {:?}", a.status);
        press(&mut a, "gL");
        assert_eq!(a.doc.metadata.view, View::Data);
        press(&mut a, "gL");
        assert_eq!(a.doc.metadata.view, View::Business, "and round the other way");
        press(&mut a, "3gl");
        assert_eq!(a.doc.metadata.view, View::Ontology, "a count names the layer");
        a.run_excmd("view app".into());
        assert_eq!(a.doc.metadata.view, View::Application, ":view by name, or a prefix of it");
        a.run_excmd("layer business".into());
        assert_eq!(a.doc.metadata.view, View::Business, ":layer is the same command");
        a.run_excmd("view".into());
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.starts_with("on business") && m.contains("data / infrastructure")), "{:?}", a.status);
        a.run_excmd("view nowhere".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no such layer")));
        assert_eq!(a.doc.metadata.view, View::Business, "a refusal changes nothing");
    }

    #[test]
    fn each_layer_keeps_its_own_shapes_cursor_camera_and_undo() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("add entity".into());
        press(&mut a, "customer");
        key(&mut a, KeyCode::Esc);
        a.run_excmd("add entity".into());
        press(&mut a, "order");
        key(&mut a, KeyCode::Esc);
        let (order, depth, camera) = (a.cursor, a.undo.len(), a.camera);
        press(&mut a, "gl");
        assert!(a.doc.elements.is_empty(), "the infrastructure layer is its own diagram");
        assert!(a.cursor.is_none() && a.undo.is_empty(), "with nothing to stand on and nothing to undo");
        a.run_excmd("add database".into());
        press(&mut a, "orders-pg");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.elements.len(), 1);
        // u here undoes this layer's edits and stops: it cannot reach into the data layer.
        press(&mut a, "uuuuuu");
        assert!(a.doc.elements.is_empty());
        a.camera = (300.0, 200.0);
        press(&mut a, "gL");
        assert_eq!(a.doc.elements.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["customer", "order"], "the entities were never touched");
        assert_eq!((a.cursor, a.undo.len(), a.camera), (order, depth, camera), "and you are back where you were, looking where you were");
        // A selection or a relation in hand does not come along to another layer.
        press(&mut a, "v");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Enter);
        assert!(a.holding.is_some());
        a.run_excmd("view business".into());
        assert!(a.holding.is_none() && a.selection.is_empty());
    }

    #[test]
    fn a_layer_offers_its_own_kinds_and_lines_and_marks_a_stranger() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("view business".into());
        a.run_excmd("add".into());
        let rows = a.palette.as_ref().unwrap().rows();
        assert_eq!(rows.len(), 7, "five kinds and two annotations: {rows:?}");
        assert!(rows.contains(&Task) && !rows.contains(&Service) && !rows.contains(&ShapeKind::Box));
        key(&mut a, KeyCode::Esc);
        // Asked for by name, a kind of another layer is still added — and listed.
        a.run_excmd("add service".into());
        assert!(matches!(&a.status, Some((m, _)) if m.contains("outside")), "{:?}", a.status);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.out_of_view().len(), 1);
    }

    #[test]
    fn a_freeform_tab_has_no_layers_and_says_why() {
        let mut a = app();
        a.run_excmd("tabnew freeform notes".into());
        assert_eq!(a.layers(), (&[View::Freeform][..], 0));
        let w = a.whereami();
        let gl = keymap::COMMANDS.iter().find(|c| c.keys == "gl / gL").expect("gl is in the table");
        assert!(matches!((gl.avail)(&w), keymap::Avail::No(why) if why.contains("freeform")), "refused by the table, with the reason");
        press(&mut a, "gl");
        assert_eq!(a.doc.metadata.view, View::Freeform);
        a.run_excmd("view data".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no layers") && m.contains(":tabnew architecture")), "{:?}", a.status);
        // And the other way: an architecture tab does not turn into a whiteboard.
        press(&mut a, "gT");
        a.run_excmd("view freeform".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no freeform layer") && m.contains(":tabnew freeform")), "{:?}", a.status);
        assert_eq!(a.doc.metadata.view, View::Application);
    }

    #[test]
    fn every_layer_round_trips_through_the_file_and_it_opens_on_the_one_that_was_showing() {
        let mut a = App::new();
        a.loading = false;
        for (view, kind) in [("data", "entity"), ("infrastructure", "node"), ("ontology", "object_type"), ("application", "service"), ("business", "task")] {
            a.run_excmd(format!("view {view}"));
            a.run_excmd(format!("add {kind}"));
            press(&mut a, view);
            key(&mut a, KeyCode::Esc);
        }
        a.run_excmd("view ontology".into());
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-layers-{}.json", std::process::id()));
        a.run_excmd(format!("w {}", path.display()));
        assert!(!a.dirty());
        let mut b = App::new();
        b.loading = false;
        b.run_excmd(format!("o {}", path.display()));
        std::fs::remove_file(&path).ok();
        assert_eq!(b.doc.metadata.view, View::Ontology, "the layer that was showing");
        assert_eq!(b.workspace(), a.workspace(), "and every other layer with it");
        for view in View::FIVE {
            b.run_excmd(format!("view {}", view.name()));
            assert_eq!(b.doc.elements.len(), 1, "{}", view.name());
            assert_eq!(b.doc.elements[0].label, view.name());
            assert!(b.doc.out_of_view().is_empty(), "each shape is on its own layer");
        }
    }

    #[test]
    fn a_file_from_before_layers_opens_with_its_diagram_on_the_layer_it_was() {
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-v3-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{ "version": 3, "current": 1, "tabs": [
                { "name": "types", "diagram": { "version": 2, "metadata": { "view": "ontology" }, "elements": [
                    { "id": 0, "kind": "object_type", "label": "Airport", "x": 2.0, "y": 2.0, "w": 22.0, "h": 6.0 } ] } },
                { "name": "old stack", "diagram": { "version": 2, "metadata": { "view": "layered" }, "elements": [
                    { "id": 0, "kind": "application_component", "label": "CRM", "x": 2.0, "y": 2.0, "w": 16.0, "h": 5.0 },
                    { "id": 1, "kind": "node", "label": "db01", "x": 2.0, "y": 20.0, "w": 16.0, "h": 5.0 } ],
                  "relations": [ { "id": 0, "kind": "serving", "from": 1, "to": 0 } ] } } ] }"#,
        )
        .unwrap();
        let mut a = App::new();
        a.loading = false;
        let opened = a.open_path(path.clone());
        std::fs::remove_file(&path).ok();
        opened.expect("an older file still opens");
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("3 shapes and lines")), "said once, on opening: {:?}", a.status);
        // The old architecture tab is a sketch now: the same picture, nothing refused.
        assert_eq!((a.tab_name(), a.layers().0), ("old stack", &[View::Freeform][..]));
        assert_eq!(a.doc.elements.iter().map(|e| e.kind).collect::<Vec<_>>(), [ShapeKind::Box, ShapeKind::Box]);
        assert!(a.doc.lint().is_empty());
        // The ontology tab is an architecture tab, its types on the ontology layer.
        press(&mut a, "gT");
        assert_eq!((a.tab_name(), a.layers()), ("types", (&View::FIVE[..], 2)));
        assert_eq!(a.doc.elements[0].kind, ObjectType);
        press(&mut a, "gL");
        assert!(a.doc.elements.is_empty(), "and the other layers there, empty, to be drawn on");
    }

    #[test]
    fn the_add_dialog_stays_up_while_the_legend_turns_the_layer_and_lists_that_layer_s_kinds() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.loading = false;
        let draw = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
        };
        a.run_excmd("view data".into());
        press(&mut a, "a");
        press(&mut a, "e");
        draw(&mut a);
        // The dialog is clear of the legend, which is where it always is.
        let (legend, dialog) = (a.legend_area.expect("the legend"), a.dialog_area.expect("the dialog"));
        assert!(!legend.intersects(dialog) && legend.height > 1, "{legend:?} {dialog:?}");
        // The top bar is business: the diagram turns to it, and the dialog with it.
        click(&mut a, legend.x + 4, legend.y + 1);
        let p = a.palette.as_ref().expect("still up");
        assert_eq!((a.doc.metadata.view, p.view, p.filter.as_str(), p.sel), (View::Business, View::Business, "e", 0));
        assert!(p.rows().iter().all(|k| View::Business.shows(*k)));
        // Each bar in turn, and each time the kinds are that layer's.
        for (row, view) in [(5, View::Data), (4, View::Infrastructure), (3, View::Ontology), (2, View::Application)] {
            draw(&mut a);
            let legend = a.legend_area.unwrap();
            click(&mut a, legend.x + 4, legend.y + row);
            assert_eq!(a.palette.as_ref().map(|p| p.view), Some(view));
        }
        // Enter adds to the layer turned to.
        key(&mut a, KeyCode::Backspace);
        press(&mut a, "service");
        key(&mut a, KeyCode::Enter);
        assert!(a.palette.is_none() && a.doc.metadata.view == View::Application);
        assert!(a.doc.elements.iter().any(|e| e.kind == Service), "added where the legend turned to");
        key(&mut a, KeyCode::Esc);
        // The button under the bars is not pressed over the dialog, and a click beside
        // both still closes it.
        press(&mut a, "a");
        draw(&mut a);
        let legend = a.legend_area.unwrap();
        click(&mut a, legend.x + 4, legend.bottom() - 2);
        assert!(a.palette.is_some() && a.planesdlg.is_none());
        click(&mut a, 0, legend.y);
        assert!(a.palette.is_none(), "off the dialog and off the legend");
        // Opening a shape off another, the legend is not in use: the dialog lies where it
        // always did, and a click where a bar is turns nothing.
        press(&mut a, "o");
        assert!(matches!(a.palette.as_ref().map(|p| p.purpose), Some(palette::Purpose::Relate(_))));
        draw(&mut a);
        let legend = a.legend_area.unwrap();
        click(&mut a, legend.x + 4, legend.y + 1);
        assert_eq!((a.doc.metadata.view, a.palette.as_ref().map(|p| p.view)), (View::Application, Some(View::Application)));
    }

    #[test]
    fn the_legend_says_which_layer_this_is_and_the_header_no_longer_does() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("add entity".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("view application".into());
        let screen = |a: &mut App, w: u16, h: u16| {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>()
        };
        let rows = screen(&mut a, 120, 30);
        for name in ["data", "infrastructure", "ontology", "application", "business"] {
            assert!(!rows[0].contains(name), "the header is the file, the tabs and the counts: {}", rows[0]);
        }
        // Bottom right, over the diagram: the stack, business on top, this layer marked.
        let area = a.legend_area.expect("an architecture tab has a legend");
        assert_eq!((area.right(), area.bottom()), (119, 29), "in the corner, above the footer");
        let stack: Vec<String> = rows[area.y as usize..area.bottom() as usize].iter().map(|r| r.chars().skip(area.x as usize).collect::<String>().trim().to_string()).collect();
        assert!(stack[0].starts_with(legend::TITLE), "{stack:?}");
        assert!(stack[1].contains("business") && stack[5].contains("data") && stack[5].ends_with('1'), "{stack:?}");
        assert!(stack[2].starts_with('▸') && stack[2].contains("application"), "{stack:?}");
        // gk folds it to a chip that still says where you are; gk again opens it.
        press(&mut a, "gk");
        let rows = screen(&mut a, 120, 30);
        assert!(rows[28].trim_end().ends_with("▸ application"), "{:?}", rows[28]);
        assert!(!rows.iter().any(|r| r.contains(legend::TITLE)));
        press(&mut a, "gl");
        assert!(screen(&mut a, 120, 30)[28].trim_end().ends_with("▸ business"), "and follows the layer");
        a.run_excmd("legend".into());
        assert!(screen(&mut a, 120, 30).iter().any(|r| r.contains(legend::TITLE)), ":legend is the same switch");
        // A click on a bar turns to its layer; a click on the title folds it.
        let area = a.legend_area.unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), area.x + 6, area.y + 5);
        assert_eq!(a.doc.metadata.view, View::Data, "the bottom bar is data");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), area.x + 6, area.y);
        assert!(!a.legend_open);
        screen(&mut a, 120, 30);
        let chip = a.legend_area.unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), chip.x + 2, chip.y);
        assert!(a.legend_open, "and a click on the chip opens it");
        // A freeform tab has no layers: no legend, the word in the header, and gk says why.
        a.run_excmd("tabnew freeform".into());
        let rows = screen(&mut a, 120, 30);
        assert!(a.legend_area.is_none() && rows[1].contains(" freeform "), "{}", rows[1]);
        press(&mut a, "gk");
        assert!(a.legend_open, "refused by the table, so nothing changed");
    }

    #[test]
    fn an_idiom_is_stamped_on_its_own_layer_wherever_you_ask_for_it() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom".into());
        assert!(matches!(&a.status, Some((m, _)) if m.contains("erd") && !m.contains("network")), "bare lists this layer's: {:?}", a.status);
        a.run_excmd("idiom events".into());
        assert_eq!(a.doc.metadata.view, View::Application, "it went to the application layer to draw it");
        assert_eq!(a.doc.elements.len(), 4);
        assert!(a.doc.lint().is_empty() && a.doc.out_of_view().is_empty());
        press(&mut a, "u");
        assert!(a.doc.elements.is_empty(), "one undo step, on that layer");
        a.run_excmd("tabnew freeform".into());
        a.run_excmd("idiom erd".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("architecture")), "{:?}", a.status);
        assert!(a.doc.elements.is_empty());
    }

    #[test]
    fn the_drawing_layers_are_reached_by_stack_and_layers_now_means_the_five() {
        let mut a = app();
        a.run_excmd("stack".into());
        assert!(a.layers.is_some(), "the drawing-layer browser");
        key(&mut a, KeyCode::Esc);
        assert_eq!(excmd::resolve("layers").map(|c| c.op), None, "no command is called :layers any more");
        assert_eq!(excmd::resolve("layer").map(|c| c.op), Some(excmd::Op::Layer));
    }

    /// A model to refer across: a database and a node on the infrastructure layer, and two
    /// related entities on the data layer, where it leaves you, on `order`.
    /// Two related entities on the data layer, an object type on the ontology layer, and on
    /// the infrastructure layer a node and a database — with the cursor on the database, which
    /// is what refers: to the entities it stores, on the layer beneath it.
    fn modelled() -> (App, ElementId, Ref, Ref) {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("view data".into());
        for name in ["customer", "order"] {
            a.run_excmd("add entity".into());
            press(&mut a, name);
            key(&mut a, KeyCode::Esc);
        }
        let data = crate::ontology::Layer::Data;
        let (customer, order) = (Ref { layer: data, id: a.doc.elements[0].id }, Ref { layer: data, id: a.doc.elements[1].id });
        a.doc.connect(RelationKind::NonIdentifying, customer.id, order.id).unwrap();
        a.run_excmd("view ontology".into());
        a.run_excmd("add object_type".into());
        press(&mut a, "Order");
        key(&mut a, KeyCode::Esc);
        a.run_excmd("view infrastructure".into());
        for (kind, name) in [("node", "k8s"), ("database", "orders-pg")] {
            a.run_excmd(format!("add {kind}"));
            press(&mut a, name);
            key(&mut a, KeyCode::Esc);
        }
        let db = a.doc.elements.iter().find(|e| e.label == "orders-pg").unwrap().id;
        a.set_cursor(db);
        a.saved = a.serialized();
        (a, db, customer, order)
    }

    #[test]
    fn two_entities_relate_to_each_other_and_one_database_stores_them_both() {
        let (mut a, db, customer, order) = modelled();
        press(&mut a, "R");
        let p = a.refpick.as_ref().expect("R opens the reference picker");
        assert_eq!(p.picked().map(|r| (r.name.as_str(), r.says)), Some(("customer", Ok("stores"))), "what it may refer to comes first");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.element(db).unwrap().refs, [customer]);
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m == "orders-pg stores customer"), "{:?}", a.status);
        assert!(a.refpick.as_ref().is_some_and(|p| p.picked().is_some_and(|r| r.on)), "the list stays up, the row now ticked");
        press(&mut a, "j");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(db).unwrap().refs, [customer, order], "the same database, both entities");
        // One relationship between the entities, on their layer; nothing drawn to the database.
        assert_eq!(a.layer_docs()[0].relations.len(), 1);
        assert!(a.doc.relations.is_empty());
        assert_eq!(a.problems(), 0);
        assert!(a.dirty(), "a reference is part of the model, and of the file");
        // On the canvas the database wears them underneath, and each entity knows who refers to it.
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("⇢ customer") && out.contains("⇢ order"), "{out}");
        // gr follows it to the layer beneath; gR comes back to where it was pressed.
        press(&mut a, "gr");
        assert_eq!(a.doc.metadata.view, View::Data);
        assert_eq!(a.cursor_element().map(|e| e.label.as_str()), Some("customer"));
        assert!(matches!(&a.status, Some((m, _)) if m.contains("gR goes back")), "{:?}", a.status);
        press(&mut a, "R");
        let by: Vec<&str> = a.refpick.as_ref().unwrap().by.iter().map(|(_, n, _)| n.as_str()).collect();
        assert_eq!(by, ["orders-pg"], "seen from the entity: what refers to it");
        key(&mut a, KeyCode::Esc);
        press(&mut a, "gR");
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Infrastructure, Some(db)));
        // Enter again takes a reference away, and each change is one undo step.
        press(&mut a, "R");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.element(db).unwrap().refs, [order]);
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("no longer refers")), "{:?}", a.status);
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.element(db).unwrap().refs, [customer, order]);
    }

    /// The cross-layer idiom in an app, the cursor on the thing called `label` on `layer`.
    fn stacked(layer: &str, label: &str) -> App {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("tabnew architecture".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("idiom stack".into());
        a.run_excmd(format!("view {layer}"));
        let id = a.doc.elements.iter().find(|e| e.label == label).unwrap_or_else(|| panic!("no {label} on {layer}")).id;
        a.set_cursor(id);
        a.saved = a.serialized();
        a
    }

    #[test]
    fn a_shape_drawn_in_a_box_says_so_in_the_trace_and_a_refused_place_is_counted_and_gone_to() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("tabnew architecture".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("view infrastructure".into());
        let account = a.doc.add(Account, "AWS Account", 0.0, 0.0);
        let e = a.doc.element_mut(account).unwrap();
        (e.w, e.h) = (80.0, 30.0);
        let vpc = a.doc.add(Network, "prod VPC", 4.0, 3.0);
        a.set_cursor(vpc);
        press(&mut a, "gs");
        let t = a.trace.as_ref().expect("gs opens the trace on a shape that is in a box");
        assert!(t.rows.iter().any(|r| r.says == Ok("is provisioned in") && r.name == "AWS Account" && r.half == trace::Half::Within), "{:?}", t.rows.iter().map(|r| (r.says, &r.name)).collect::<Vec<_>>());
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("where it is") && out.contains("is provisioned in"), "{out}");
        key(&mut a, KeyCode::Esc);
        // From the box: what is in it, read from the other shape.
        a.set_cursor(account);
        press(&mut a, "gs");
        let t = a.trace.as_ref().expect("and on the box");
        assert!(t.rows.iter().any(|r| r.name == "prod VPC" && r.half == trace::Half::Holds));
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("in it") && out.contains("is provisioned in it"), "{out}");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.problems(), 0);
        // Somebody else's network inside the account: drawn, counted, and :lint goes to it.
        let internet = a.doc.add(External, "Internet", 40.0, 3.0);
        assert!(a.doc.element(internet).is_some(), "it is drawn all the same");
        assert_eq!(a.problems(), 1);
        a.set_cursor(vpc);
        a.run_excmd("lint".into());
        assert_eq!(a.cursor, Some(internet));
        assert!(matches!(a.status, Some((ref m, Tone::Bad)) if m.starts_with("Internet in AWS Account")), "{:?}", a.status);
    }

    #[test]
    fn gs_traces_a_shape_through_the_stack_and_enter_goes_to_the_other_end_and_gr_comes_back() {
        let mut a = stacked("infrastructure", "orders-pg");
        press(&mut a, "gs");
        let t = a.trace.as_ref().expect("gs opens the trace");
        let said: Vec<(&str, &str, bool, bool)> = t.rows.iter().map(|r| (r.says.unwrap(), r.name.as_str(), r.derived, r.half == trace::Half::Down)).collect();
        // The database stores its entities — said, one layer down — and from above it is what
        // embodies the object types, and what the software over them uses: that last derived.
        assert!(said.contains(&("stores", "customer", false, true)) && said.contains(&("stores", "order", false, true)), "{said:?}");
        assert!(said.contains(&("embodies", "Customer", false, false)) && said.contains(&("embodies", "Order", false, false)), "{said:?}");
        assert!(said.contains(&("is used by", "Orders API", true, false)), "{said:?}");
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("it rests on") && out.contains("resting on it") && out.contains("embodies") && out.contains("derived"), "{out}");
        // Down to the row for the Customer object type, and go there.
        for _ in 0..12 {
            if a.trace.as_ref().unwrap().picked().map(|r| r.name.as_str()) == Some("Customer") {
                break;
            }
            press(&mut a, "j");
        }
        key(&mut a, KeyCode::Enter);
        assert!(a.trace.is_none());
        assert_eq!(a.doc.metadata.view, View::Ontology);
        assert_eq!(a.cursor_element().map(|e| e.label.as_str()), Some("Customer"));
        // From the object type the same riser reads the other way.
        press(&mut a, "gs");
        let back: Vec<(&str, &str)> = a.trace.as_ref().unwrap().rows.iter().map(|r| (r.says.unwrap(), r.name.as_str())).collect();
        assert!(back.contains(&("is embodied by", "orders-pg")) && back.contains(&("is backed by", "customer")), "{back:?}");
        key(&mut a, KeyCode::Esc);
        press(&mut a, "gR");
        assert_eq!(a.doc.metadata.view, View::Infrastructure);
        assert_eq!(a.cursor_element().map(|e| e.label.as_str()), Some("orders-pg"));
        assert!(!a.dirty(), "a trace is a reading: nothing was changed by any of it");
    }

    #[test]
    fn a_shape_with_nothing_under_or_over_it_says_so_and_a_freeform_tab_has_no_stack() {
        let mut a = stacked("business", "Order received");
        press(&mut a, "gs");
        assert!(a.trace.is_none(), "no empty panel");
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("rests on nothing")), "{:?}", a.status);
        a.run_excmd("trace".into());
        assert!(a.trace.is_none(), ":trace is the same");
        // On a freeform tab the table refuses the key, so the dispatcher does nothing.
        let mut f = App::new();
        f.loading = false;
        f.run_excmd("tabnew freeform notes".into());
        f.run_excmd("add box".into());
        key(&mut f, KeyCode::Esc);
        press(&mut f, "gs");
        assert!(f.trace.is_none());
        assert!(f.planes_picture().is_none(), "and has no planes to stand");
    }

    #[test]
    fn the_planes_are_every_layer_s_own_picture_on_a_sheet_and_a_riser_for_every_reference() {
        use crate::export::Item;
        let a = stacked("data", "customer");
        let p = a.planes_picture().expect("an architecture tab has planes");
        let texts: Vec<&str> = p.items.iter().filter_map(|i| match i { Item::Text { text, .. } => Some(text.as_str()), _ => None }).collect();
        for layer in crate::ontology::Layer::FIVE {
            assert!(texts.contains(&layer.name()), "no sheet named {}", layer.name());
        }
        for name in ["customer", "orders-pg", "Customer", "Orders API", "Fulfil order"] {
            assert!(texts.contains(&name), "{name} is on no sheet");
        }
        // A caption a riser, for what was said: one layer down each. What follows from it is
        // not in the picture until it is asked for.
        let docs = a.layer_docs();
        let stack = crate::planes::compose(&docs);
        let verbs = |v: &str| texts.iter().filter(|t| **t == v).count();
        assert_eq!((verbs("realizes"), verbs("applies"), verbs("is embodied by"), verbs("stores")), (1, 2, 2, 2));
        let direct = stack.risers.iter().filter(|r| !r.derived).count();
        assert_eq!(texts.iter().filter(|t| stack.risers.iter().any(|r| r.says == Ok(**t))).count(), direct, "one caption a reference, no more");
        assert!(stack.risers.iter().any(|r| r.derived), "though there is more that follows");
        assert_eq!(verbs("is backed by") + verbs("uses") + verbs("concerns") + verbs("reads and writes"), 0, "and none of it drawn");
        let all = crate::planes::picture(&stack, &docs, true, &crate::export::Options::preview());
        let captions = all.items.iter().filter(|i| matches!(i, Item::Text { text, .. } if stack.risers.iter().any(|r| r.says == Ok(text.as_str())))).count();
        assert_eq!(captions, stack.risers.len(), "asked for, every riser is there");
        // The whole thing is on the page.
        let on_page = |q: &(f64, f64)| q.0 >= 0.0 && q.1 >= 0.0 && q.0 <= p.width as f64 && q.1 <= p.height as f64;
        assert!(p.items.iter().all(|i| match i { Item::Polygon { pts, .. } | Item::Polyline { pts, .. } => pts.iter().all(on_page), _ => true }), "something is drawn off the page");
    }

    #[test]
    fn a_reference_the_rules_refuse_is_kept_and_marked_and_lint_goes_to_it_from_any_layer() {
        let (mut a, db, ..) = modelled();
        press(&mut a, "R");
        // A database stores entities, on the layer beneath it; it does not refer up to an
        // object type. That row is refused, and dimmed.
        for _ in 0..8 {
            if a.refpick.as_ref().unwrap().picked().map(|r| r.name.as_str()) == Some("Order") {
                break;
            }
            press(&mut a, "j");
        }
        assert_eq!(a.refpick.as_ref().unwrap().picked().map(|r| r.name.as_str()), Some("Order"));
        assert!(a.refpick.as_ref().unwrap().picked().unwrap().says.is_err());
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.element(db).unwrap().refs.len(), 1, "kept: the rules advise");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("kept, and marked") && m.contains("data layer")), "{:?}", a.status);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.problems(), 1, "and counted");
        assert!(a.chips().iter().any(|c| c.on == db && c.broken));
        // The header's count is the whole tab's: it is there on a layer that has nothing wrong.
        a.run_excmd("view business".into());
        assert!(a.doc.lint().is_empty() && a.doc.elements.is_empty());
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(140, 20)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        // On the row under the menu bar, which has the whole of the first.
        let top: String = (0..140).map(|x| term.backend().buffer()[(x, 1)].symbol().to_string()).collect();
        assert!(top.contains("⚠ 1"), "{top}");
        // And :lint, from here, turns to the layer that has the problem and stands on it.
        a.run_excmd("lint".into());
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Infrastructure, Some(db)));
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.starts_with("orders-pg → Order (ontology)") && m.contains("data layer")), "{:?}", a.status);
    }

    /// The model with two things wrong in it, on two layers: the database refers up to an
    /// object type, and the object type refers to a node. The cursor ends on the database.
    fn broken() -> (App, ElementId) {
        let (mut a, db, ..) = modelled();
        let order = Ref { layer: crate::ontology::Layer::Ontology, id: a.layer_docs()[2].elements[0].id };
        let k8s = Ref { layer: crate::ontology::Layer::Infrastructure, id: a.doc.elements.iter().find(|e| e.label == "k8s").unwrap().id };
        a.doc.toggle_ref(db, order);
        a.run_excmd("view ontology".into());
        a.doc.toggle_ref(order.id, k8s);
        a.run_excmd("view infrastructure".into());
        a.set_cursor(db);
        (a, db)
    }

    /// Draw the app at 140 by 30, so that what a click reads back has been written.
    fn drawn(a: &mut App) -> String {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(140, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        term.backend().buffer().content.iter().map(|c| c.symbol()).collect()
    }

    #[test]
    fn a_click_on_a_tab_s_name_in_the_header_turns_to_that_tab() {
        let mut a = app();
        two(&mut a);
        a.run_excmd("tabnew freeform second".into());
        a.run_excmd("tabnew freeform third".into());
        assert_eq!((a.tabs.len(), a.tab), (3, 2));
        drawn(&mut a);
        let at = a.tabs_at.borrow().clone();
        assert_eq!(at.len(), 3, "a place a tab, in the tabs' own order");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at[0].x + 1, at[0].y);
        assert_eq!(a.tab, 0, "a click on the first name is :tab 1");
        assert_eq!(a.doc.elements.len(), 2, "and its diagram is the one on screen");
        // The names moved nowhere, so the same places still answer; the last cell of a
        // name is the name, and the cell after it is the next one's.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at[1].right() - 1, at[1].y);
        assert_eq!(a.tab, 1);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at[1].right(), at[1].y);
        assert_eq!(a.tab, 2);
        // A click on the tab you are on changes nothing, and nor does one under a dialog.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at[2].x + 1, at[2].y);
        assert_eq!(a.tab, 2);
        press(&mut a, "a");
        assert!(a.palette.is_some());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at[0].x + 1, at[0].y);
        assert_eq!(a.tab, 2, "the palette has the mouse while it is up");
    }

    #[test]
    fn a_right_click_on_a_tab_offers_rename_and_close_and_close_asks_to_save_what_is_unsaved() {
        let mut a = app();
        let wb = bench("tabmenu");
        let file = wb.root.join("work.json");
        two(&mut a);
        a.run_excmd(format!("w {}", file.display()));
        a.run_excmd("tabnew freeform second".into());
        a.run_excmd("w".into());
        assert!(!a.dirty());
        drawn(&mut a);
        let at = a.tabs_at.borrow().clone();
        // On the first tab's name: turned to, and the menu of what can be done to a tab.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), at[0].x + 1, at[0].y);
        assert_eq!(a.tab, 0);
        let labels: Vec<String> = a.ctx.as_ref().expect("the menu").entries.iter().map(|e| e.label.clone()).collect();
        assert_eq!(labels, ["Rename…", "Close"]);
        // Rename: the command line, open on the command that does it.
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.cmdline.as_ref().map(|c| c.buf.as_str()), Some("tabrename "));
        press(&mut a, "first");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.tab_name(), "first");
        // Close, with nothing unsaved but the name just given: it asks, and s saves first.
        assert!(a.dirty());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), at[0].x + 1, at[0].y);
        press(&mut a, "j");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)), "unsaved changes: asked first");
        press(&mut a, "s");
        assert_eq!(a.tabs.len(), 1, "closed");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(on_disk.contains("first"), "after the save, which has the tab as it was closed");
        // n keeps it; with nothing unsaved there is nothing to ask.
        a.run_excmd("tabnew freeform third".into());
        two(&mut a);
        press(&mut a, "gc");
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)));
        press(&mut a, "n");
        assert_eq!(a.tabs.len(), 2);
        a.run_excmd("w".into());
        press(&mut a, "gc");
        assert!(a.confirm.is_none());
        assert_eq!(a.tabs.len(), 1);
        // ^w is the same key by another name: it closes a saved tab, asks about an unsaved
        // one, and is refused on the last tab with the reason gc gives.
        a.run_excmd("tabnew freeform fourth".into());
        a.run_excmd("w".into());
        a.on_key(Stroke::ctrl('w').event());
        assert_eq!(a.tabs.len(), 1, "closed");
        a.run_excmd("tabnew freeform fifth".into());
        two(&mut a);
        a.on_key(Stroke::ctrl('w').event());
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)), "unsaved changes: asked first");
        press(&mut a, "y");
        assert_eq!(a.tabs.len(), 1);
        a.on_key(Stroke::ctrl('w').event());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("the only tab")), "{:?}", a.status);
    }

    #[test]
    fn the_manual_is_read_with_the_mouse_and_nothing_reaches_the_diagram_under_it() {
        let mut a = app();
        let (x, _) = two(&mut a);
        let before = a.doc.clone();
        a.run_excmd("help".into());
        drawn(&mut a);
        let at = |a: &App, want: manual::Hit| a.manual.as_ref().unwrap().drawn.borrow().iter().find(|(_, h)| *h == want).map(|(r, _)| *r);
        // A click and a drag where a shape lies under the page: the page's, and nothing's.
        let (sx, sy) = (a.doc.element(x).unwrap().x as u16 + 3, a.doc.element(x).unwrap().y as u16 + 3);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), sx, sy);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), sx + 9, sy + 4);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), sx + 9, sy + 4);
        mouse(&mut a, MouseEventKind::ScrollDown, sx, sy);
        assert!(a.manual.is_some() && a.doc == before, "still reading, and the diagram as it was");
        // A link, by a click; then back and close, on the strip.
        mouse(&mut a, MouseEventKind::ScrollUp, sx, sy);
        drawn(&mut a);
        let link = at(&a, manual::Hit::Link(0)).expect("a link on the contents page");
        click(&mut a, link.x, link.y);
        assert_eq!(a.manual.as_ref().unwrap().page_name(), "intro");
        drawn(&mut a);
        let back = at(&a, manual::Hit::Back).expect("back, once a link has been followed");
        click(&mut a, back.x, back.y);
        assert_eq!(a.manual.as_ref().unwrap().page_name(), "help.txt");
        let close = at(&a, manual::Hit::Close).unwrap();
        click(&mut a, close.x, close.y);
        assert!(a.manual.is_none() && a.doc == before);
    }

    #[test]
    fn delete_and_backspace_remove_what_d_and_x_remove() {
        for code in [KeyCode::Delete, KeyCode::Backspace] {
            // One shape: asked first, as d asks, and it has not been shoved left meanwhile.
            let mut a = app();
            let (x, y) = two(&mut a);
            let r = a.doc.connect(RelationKind::Link, x, y).unwrap();
            let before = a.doc.element(x).unwrap().x;
            key(&mut a, code);
            assert_eq!(a.confirm, Some(Confirm::DeleteElement(x)), "{code:?}");
            assert_eq!(a.doc.element(x).unwrap().x, before, "{code:?} is not a move");
            press(&mut a, "y");
            assert!(a.doc.element(x).is_none() && a.doc.relation(r).is_none(), "{code:?}");
            press(&mut a, "u");
            // A line: gone, as x takes it, and the shapes stay.
            a.set_cursor(x);
            key(&mut a, KeyCode::Tab);
            assert!(a.focused_relation().is_some());
            key(&mut a, code);
            assert!(a.doc.relations.is_empty() && a.doc.elements.len() == 2, "{code:?}");
            // A picked set: the key, and the key again for the yes — dd.
            key(&mut a, KeyCode::Esc);
            a.set_cursor(x);
            press(&mut a, "vl ");
            assert_eq!(a.selection.len(), 2);
            key(&mut a, code);
            assert_eq!(a.confirm, Some(Confirm::DeletePicked), "{code:?}");
            key(&mut a, code);
            assert!(a.doc.elements.is_empty(), "{code:?}");
            // On nothing, it says what d says.
            key(&mut a, code);
            let said = a.last_resolved.clone();
            press(&mut a, "d");
            assert_eq!(said, a.last_resolved, "{code:?}");
        }
    }

    #[test]
    fn the_app_s_menu_opens_with_the_workbench_up_and_hangs_from_its_name_over_wrapped_tabs() {
        let mut a = app();
        let wb = in_bench(&mut a, "appmenuover");
        for i in 0..14 {
            let name = format!("a-diagram-with-a-long-name-{i}");
            crate::workbench::new_diagram(&wb.root, &name, View::default()).unwrap();
            a.rescan_workbench();
            a.workbench_open_diagram(wb.root.join(format!("{name}.json")));
        }
        drawn(&mut a);
        assert!(a.tabs_at.borrow().iter().any(|t| t.y > 0), "the tabs have wrapped to a second row");
        let at = a.brand_at.get();
        for pinned in [false, true] {
            if a.workbench.is_none() {
                press(&mut a, "W");
            }
            a.workbench.as_mut().expect("the workbench is up").pinned = pinned;
            drawn(&mut a);
            click(&mut a, at.x + 1, at.y);
            assert!(a.workbench.is_some(), "the panel is not hidden by it");
            let menu = a.ctx.as_ref().expect("the app's menu, panel or no panel");
            assert!(menu.across && menu.entries[0].label == "shapes");
            drawn(&mut a);
            let (bar, own) = (a.ctx.as_ref().unwrap().drawn.get(), a.ctx.as_ref().unwrap().sub.as_ref().expect("its own menu, open").drawn.get());
            assert_eq!((bar.x, bar.y), (at.x, at.y), "the bar starts on the name, over the tabs beside it (pinned: {pinned})");
            assert_eq!((own.x, own.y), (at.x, at.bottom()), "and its menu is under the name: over the tabs' second row and over the panel (pinned: {pinned})");
            key(&mut a, KeyCode::Esc);
        }
    }

    #[test]
    fn a_run_with_no_workbenches_set_asks_for_both_and_then_opens_to_home() {
        // The config folder and a place for the two, kept apart from any other test's.
        let wb = bench("boot");
        let (home, personal) = (wb.root.join("team"), wb.root.join("mine"));
        let mut a = App::new();
        a.remember_workbench_pair([None, None], [None, None]);
        a.boot();
        // Not the title screen and not the start dialog: the two workbenches, required.
        assert!(!a.loading && a.start.is_none() && a.workbench.is_none());
        let p = a.prefs.as_ref().expect("the dialog that asks for them");
        assert!(p.required && p.sel == 0 && p.error.as_deref().is_some_and(|e| e.contains("select a home workbench")), "{:?}", p.error);
        assert!(drawn(&mut a).contains("please select your workbenches"));
        // It cannot be walked away from: a click beside it, a key that is not a path's.
        click(&mut a, 0, 29);
        assert!(a.prefs.is_some());
        key(&mut a, KeyCode::Esc);
        assert!(a.prefs.as_ref().is_some_and(|p| p.leaving) && !a.should_quit, "one esc warns");
        // Typing is the paths': the suggestion is cleared a character at a time, as text is.
        let retype = |a: &mut App, text: &str| {
            let n = a.prefs.as_ref().unwrap().paths[a.prefs.as_ref().unwrap().sel].chars().count();
            for _ in 0..n {
                key(a, KeyCode::Backspace);
            }
            press(a, text);
        };
        retype(&mut a, &home.display().to_string());
        assert!(a.prefs.as_ref().is_some_and(|p| !p.leaving), "typing takes the warning back");
        // The same folder twice is refused, and one inside the other.
        key(&mut a, KeyCode::Tab);
        retype(&mut a, &home.display().to_string());
        key(&mut a, KeyCode::Enter);
        assert!(a.prefs.as_ref().unwrap().error.as_deref().is_some_and(|e| e.contains("two different folders")));
        retype(&mut a, &home.join("inner").display().to_string());
        key(&mut a, KeyCode::Enter);
        assert!(a.prefs.as_ref().unwrap().error.as_deref().is_some_and(|e| e.contains("inside the other")));
        assert!(crate::config::load().home_workbench.is_none(), "nothing kept until both are good");
        // Two folders, neither there yet: made, kept, and the app opens to home.
        retype(&mut a, &personal.display().to_string());
        key(&mut a, KeyCode::Enter);
        assert!(a.prefs.is_none(), "{:?}", a.status);
        let (home, personal) = (home.canonicalize().unwrap(), personal.canonicalize().unwrap());
        let c = crate::config::load();
        assert_eq!((c.home_workbench.map(PathBuf::from), c.personal_workbench.map(PathBuf::from)), (Some(home.clone()), Some(personal.clone())));
        assert_eq!(a.workbench_root.as_deref(), Some(home.as_path()));
        assert!(drawn(&mut a).contains(" workbench — home: "), "the panel says which of the two it is");

        // The next run: straight to home, nothing asked.
        let mut next = App::new();
        let c = crate::config::load();
        next.remember_workbench_pair([c.home_workbench, c.personal_workbench], [None, None]);
        next.boot();
        assert!(next.prefs.is_none() && next.start.is_none() && !next.loading);
        assert_eq!(next.workbench_root.as_deref(), Some(home.as_path()));

        // One of the two gone — the folder, here — and the run asks again, saying which.
        std::fs::remove_dir_all(&personal).unwrap();
        let mut lost = App::new();
        let c = crate::config::load();
        lost.remember_workbench_pair([c.home_workbench.clone(), c.personal_workbench.clone()], [None, None]);
        lost.boot();
        let p = lost.prefs.as_ref().expect("asked again");
        assert!(p.required && p.error.as_deref().is_some_and(|e| e.contains("personal workbench folder not found")), "{:?}", p.error);
        assert!(lost.workbench.is_none() && !personal.exists(), "and it is not made behind the reader's back");
        // Two escapes on the required dialog quit.
        key(&mut lost, KeyCode::Esc);
        key(&mut lost, KeyCode::Esc);
        assert!(lost.should_quit);

        // The environment's come first, and an empty one is as good as unset.
        let other = wb.root.join("env-home");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::create_dir_all(&personal).unwrap();
        let mut env = App::new();
        env.remember_workbench_pair([c.home_workbench, c.personal_workbench], [Some(other.display().to_string()), Some("  ".into())]);
        env.boot();
        assert_eq!(env.workbench_root, Some(other.canonicalize().unwrap()));
        env.run_excmd("preferences".into());
        assert!(drawn(&mut env).contains("HOME_WORKBENCH is set and is used instead"));
        // From preferences the dialog is not required: esc leaves things as they were.
        key(&mut env, KeyCode::Esc);
        assert!(env.prefs.is_none() && !env.should_quit);
    }

    #[test]
    fn the_personal_workbench_is_switched_to_and_a_diagram_promoted_from_it_into_home() {
        let wb = bench("promote");
        let (home, personal) = (wb.root.join("team"), wb.root.join("mine"));
        let mut a = app();
        a.set_workbenches(&home.display().to_string(), &personal.display().to_string()).unwrap();
        let (home, personal) = (home.canonicalize().unwrap(), personal.canonicalize().unwrap());
        // Both are on the Workbench menu, and each is a command.
        let menu: Vec<String> = App::app_menu(excmd::Menu::Workbench).iter().map(|e| format!("{} [{}]", e.label, e.keys())).collect();
        assert!(menu.contains(&"Home [:home]".to_string()) && menu.contains(&"Personal [:personal]".to_string()), "{menu:?}");
        // W with no workbench yet this run is home; :personal switches, :home comes back.
        press(&mut a, "W");
        assert_eq!(a.workbench_root.as_deref(), Some(home.as_path()));
        a.run_excmd("personal".into());
        assert_eq!(a.workbench_root.as_deref(), Some(personal.as_path()));
        assert!(drawn(&mut a).contains(" workbench — personal: "));
        // Something worked on in private, in a folder of its own, and open as a tab.
        std::fs::create_dir_all(personal.join("drafts")).unwrap();
        crate::workbench::new_diagram(&personal.join("drafts"), "billing", View::default()).unwrap();
        crate::workbench::new_diagram(&personal, "scratch", View::default()).unwrap();
        a.rescan_workbench();
        a.workbench_open_diagram(personal.join("drafts").join("billing.json"));
        if a.workbench.is_none() {
            press(&mut a, "W");
        }
        // U on its row promotes it: to the same place under home, and gone from here.
        walk_to(&mut a, "drafts");
        if a.workbench.as_ref().unwrap().selected(a.registry.as_ref()).is_some_and(|r| matches!(r.kind, workbench::RowKind::Folder { expanded: false })) {
            key(&mut a, KeyCode::Enter);
        }
        walk_to(&mut a, "billing.json");
        press(&mut a, "U");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("promoted to home")), "{:?}", a.status);
        assert!(home.join("drafts").join("billing.json").is_file() && !personal.join("drafts").join("billing.json").exists());
        assert!(a.tabs.iter().any(|t| t.source.as_deref() == Some(home.join("drafts").join("billing.json").as_path())), "the tab open on it follows it");
        // Home already having one of that name is never written over.
        crate::workbench::new_diagram(&home, "scratch", View::default()).unwrap();
        walk_to(&mut a, "scratch.json");
        press(&mut a, "U");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("already has one of that name")), "{:?}", a.status);
        assert!(personal.join("scratch.json").is_file());
        // It is on the row's menu here, and not in home, where there is nowhere to promote to.
        let labels = |a: &App| a.ctx.as_ref().expect("the menu").entries.iter().map(|e| e.label.clone()).collect::<Vec<_>>();
        a.open_bench_ctx((0, 0));
        assert!(labels(&a).contains(&"Promote to home".to_string()), "{:?}", labels(&a));
        a.ctx = None;
        a.run_excmd("home".into());
        walk_to(&mut a, "scratch.json");
        a.open_bench_ctx((0, 0));
        assert!(!labels(&a).contains(&"Promote to home".to_string()));
        a.ctx = None;
        press(&mut a, "U");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("promote from the personal workbench")), "{:?}", a.status);
        assert!(home.join("scratch.json").is_file());
    }

    #[test]
    fn the_app_is_faded_under_its_own_menu_and_not_under_a_shape_s() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        // The second of the two: the first lies under where the app's own menu drops.
        let (_, x) = two(&mut a);
        let look = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(140, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            term.backend().buffer().clone()
        };
        let plain = look(&mut a);
        let brand = a.brand_at.get();
        // A cell of the shape's outline, and one of empty canvas far from any menu.
        let e = a.doc.element(x).unwrap().clone();
        let shape = cell(&a, (e.x, e.y + 1.0));
        let empty = (120, 20);
        click(&mut a, brand.x + 1, brand.y);
        let under = look(&mut a);
        assert_ne!(under[shape].fg, plain[shape].fg, "the diagram's ink is faded");
        assert_eq!(under[empty].bg, plain[empty].bg, "toward the ground, which stays the ground");
        assert_eq!(under[shape].symbol(), plain[shape].symbol(), "and nothing is taken away");
        // The bar is in front, at full strength, the width of the screen: the open word
        // dark with the bar's colour for ink, every other cell the bar's colour.
        let bar = a.ctx.as_ref().unwrap().drawn.get();
        assert_eq!((under[(bar.x + 1, bar.y)].bg, under[(bar.x + 1, bar.y)].fg), (theme::t().inverse, theme::t().aqua));
        assert!((9..140).all(|x| under[(x, bar.y)].bg == theme::t().aqua && under[(x, bar.y)].fg == theme::t().inverse), "the other words are not faded with what is behind");
        assert_eq!(plain[(139, 0)].bg, theme::t().aqua, "and closed, it is the same strip");
        let own = a.ctx.as_ref().unwrap().sub.as_ref().unwrap().drawn.get();
        assert_eq!(under[(own.x + 2, own.y + 1)].fg, theme::t().ink);
        // Closed, everything is as it was; and a shape's own menu fades nothing.
        key(&mut a, KeyCode::Esc);
        assert_eq!(look(&mut a)[shape].fg, plain[shape].fg);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), shape.0 + 2, shape.1);
        assert!(a.ctx.as_ref().is_some_and(|m| !m.across));
        assert_eq!(look(&mut a)[empty], plain[empty]);
    }

    #[test]
    fn a_click_on_the_app_s_name_offers_another_workbench_saving_everything_and_quitting() {
        let mut a = app();
        let wb = in_bench(&mut a, "appmenu");
        for name in ["one", "two"] {
            crate::workbench::new_diagram(&wb.root, name, View::default()).unwrap();
        }
        a.rescan_workbench();
        a.workbench_open_diagram(wb.root.join("one.json"));
        two(&mut a);
        a.workbench_open_diagram(wb.root.join("two.json"));
        two(&mut a);
        drawn(&mut a);
        let at = a.brand_at.get();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 2, at.y);
        let bar = a.ctx.as_ref().expect("the app's menu");
        let labels: Vec<String> = bar.sub.as_ref().expect("its own menu, open under its name").entries.iter().map(|e| format!("{} [{}]", e.label, e.keys())).collect();
        assert_eq!(labels, ["Open workbench… [:wb]", "Save all [:wa]", "Save all and quit [:wqa]", "Quit [:q]"]);
        let words: Vec<&str> = bar.entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(words, ["shapes", "File", "Tabs", "View", "Shapes", "Diagram", "Workbench", "Help"], "and along the bar to the right of it, the menus the commands are filed in");
        // A dropdown: under the name and in line with it, wherever on the name the click was.
        drawn(&mut a);
        let own = |a: &App| a.ctx.as_ref().unwrap().sub.as_ref().unwrap().drawn.get();
        let menu = own(&a);
        assert_eq!((menu.x, menu.y), (at.x, at.bottom()));
        key(&mut a, KeyCode::Esc);
        assert!(a.ctx.is_none(), "esc closes the bar and what hangs from it");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.right() - 1, at.y);
        drawn(&mut a);
        assert_eq!(own(&a), menu, "the same place from the other end of the name");
        // Another workbench: the command line, open on the command, for the folder.
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.cmdline.as_ref().map(|c| c.buf.as_str()), Some("workbench "));
        key(&mut a, KeyCode::Esc);
        // Save all: both files, not only the one on screen.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 2, at.y);
        press(&mut a, "j");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m == "saved 2 files"), "{:?}", a.status);
        for name in ["one.json", "two.json"] {
            let ws = persistence::load(&wb.root.join(name)).unwrap();
            assert_eq!(ws.tabs[0].current().elements.len(), 2, "{name} has what was drawn in its tab");
        }
        assert!(!a.dirty() && !a.should_quit);
        // Quit asks when there is unsaved work, as :q does; save all and quit does not need to.
        two(&mut a);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 2, at.y);
        press(&mut a, "jjj");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.confirm, Some(Confirm::Discard(Pending::Quit))) && !a.should_quit);
        press(&mut a, "n");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 2, at.y);
        press(&mut a, "jj");
        key(&mut a, KeyCode::Enter);
        assert!(a.should_quit);
        assert_eq!(persistence::load(&wb.root.join("two.json")).unwrap().tabs[0].current().elements.len(), 4);
    }

    #[test]
    fn the_app_s_menu_has_a_menu_for_each_sort_of_command_read_off_the_command_table() {
        let mut a = app();
        two(&mut a);
        drawn(&mut a);
        let at = a.brand_at.get();
        let said = |m: &ctxmenu::State| m.entries.iter().map(|e| format!("{} [{}]", e.label, e.keys())).collect::<Vec<_>>();
        // The menu, and the menu `name` opened beside its entry: what that one lists.
        let open = |a: &mut App, name: &str| {
            a.ctx = None;
            mouse(a, MouseEventKind::Down(MouseButton::Left), at.x + 2, at.y);
            let i = a.ctx.as_ref().unwrap().entries.iter().position(|e| e.label == name).unwrap_or_else(|| panic!("no menu {name}"));
            a.run_ctx(i);
            let menu = a.ctx.as_ref().expect("the menu stays, with one open within it");
            assert_eq!((menu.across, menu.sel), (true, i));
            said(menu.sub.as_ref().expect("opened under its word"))
        };
        // A menu lists its commands by a word or a few, each beside the command it is.
        let tabs = open(&mut a, "Tabs");
        assert_eq!(tabs, ["New [▸]", "Rename… [:tabrename]", "Close [:tabclose]", "Go to… [:tab]", "List [:tabs]"]);
        // It hangs under the word it was opened from, in line with it, and is only as wide
        // as its own words; the bar is a row, on the header's.
        drawn(&mut a);
        let (menu, sub) = (a.ctx.as_ref().unwrap().drawn.get(), a.ctx.as_ref().unwrap().sub.as_ref().unwrap().drawn.get());
        // Where a word of the bar starts: each is its letters and a space either side.
        let word = |a: &App, name: &str| -> u16 {
            let bar = a.ctx.as_ref().unwrap();
            bar.drawn.get().x + bar.entries.iter().take_while(|e| e.label != name).map(|e| e.label.chars().count() as u16 + 2).sum::<u16>()
        };
        assert_eq!((menu.y, menu.height), (at.y, 1));
        assert_eq!((sub.x, sub.y), (word(&a, "Tabs"), menu.bottom()));
        let widest = |m: &ctxmenu::State| m.entries.iter().map(|e| e.label.chars().count() + e.keys().chars().count()).max().unwrap() as u16;
        assert_eq!(sub.width, widest(a.ctx.as_ref().unwrap().sub.as_ref().unwrap()) + 6, "as wide as its longest entry needs, and no wider");
        assert_eq!(menu.width, 140, "the bar is the width of the screen");
        assert!(word(&a, "Help") + 6 <= 60, "and its words fit a small terminal");
        // A command that takes a word from a short list is a menu of the words: → opens it.
        key(&mut a, KeyCode::Right);
        let words = said(a.ctx.as_ref().unwrap().sub.as_ref().unwrap().sub.as_ref().expect("a menu within the menu within the menu"));
        assert_eq!(words, ["architecture [:tabnew architecture]", "frame [:tabnew frame]", "freeform [:tabnew freeform]"]);
        // The keys are the innermost one's: j walks it, ← closes it and then the one before.
        press(&mut a, "j");
        assert_eq!(a.ctx.as_ref().unwrap().sub.as_ref().unwrap().sub.as_ref().unwrap().sel, 1);
        key(&mut a, KeyCode::Left);
        assert!(a.ctx.as_ref().is_some_and(|m| m.sub.as_ref().is_some_and(|s| s.sub.is_none())), "one menu at a time");
        // From the menu under a word, ← and → are along the bar: the next menu, open.
        let open_under = |a: &App| a.ctx.as_ref().map(|m| (m.entries[m.sel].label.clone(), m.depth()));
        key(&mut a, KeyCode::Left);
        assert_eq!(open_under(&a), Some(("File".into(), 1)), "the menu before it on the bar");
        key(&mut a, KeyCode::Right);
        assert_eq!(open_under(&a), Some(("Tabs".into(), 1)));
        // → on an entry that is not a menu is along the bar too; on one that is, it opens.
        press(&mut a, "j");
        key(&mut a, KeyCode::Right);
        assert_eq!(open_under(&a), Some(("View".into(), 1)));
        // The pointer over another word of the bar opens that menu in place of this one.
        let x = word(&a, "Diagram");
        mouse(&mut a, MouseEventKind::Moved, x + 1, menu.y);
        assert_eq!(open_under(&a), Some(("Diagram".into(), 1)), "hovering a word opens its menu");
        drawn(&mut a);
        assert_eq!(a.ctx.as_ref().unwrap().sub.as_ref().unwrap().drawn.get().x, x, "under its own word");
        // A click on the word whose menu is open closes it, and the bar is still there to
        // click: on another word, that menu. Esc closes everything too.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), x + 1, menu.y);
        assert!(a.ctx.is_none(), "closed by a click on its own word");
        assert!(drawn(&mut a).starts_with(" shapes  File  Tabs  View  Shapes  Diagram  Workbench  Help "), "the bar is the header's first row, menu or no menu");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), x + 1, menu.y);
        assert_eq!(open_under(&a), Some(("Diagram".into(), 1)), "a click on a word of the bar opens its menu");
        key(&mut a, KeyCode::Esc);
        assert!(a.ctx.is_none());
        // A word of a command's is run by a click on it, and every menu goes.
        open(&mut a, "Tabs");
        key(&mut a, KeyCode::Right);
        drawn(&mut a);
        let words = a.ctx.as_ref().unwrap().sub.as_ref().unwrap().sub.as_ref().unwrap().drawn.get();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), words.x + 3, words.y);
        assert!(a.ctx.is_none(), "all three menus go");
        assert_eq!(a.tabs.len(), 2);
        // One that wants something typed after it is put on the line to be finished.
        let tabs = open(&mut a, "Tabs");
        press(&mut a, &"j".repeat(tabs.iter().position(|l| l.starts_with("Rename")).unwrap()));
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.cmdline.as_ref().map(|c| c.buf.as_str()), Some("tabrename "));
        key(&mut a, KeyCode::Esc);
        // The layers are a menu too, top of the stack first.
        open(&mut a, "View");
        let layer = a.ctx.as_ref().unwrap().sub.as_ref().unwrap().entries.iter().position(|e| e.label == "Layer").unwrap();
        press(&mut a, &"j".repeat(layer));
        key(&mut a, KeyCode::Enter);
        assert_eq!(said(a.ctx.as_ref().unwrap().sub.as_ref().unwrap().sub.as_ref().unwrap())[0], "business [:view business]");
        // Every command of the command line is in exactly one menu, by a name of at most
        // four words — and most by one.
        let mut listed = 0;
        for menu in excmd::Menu::ALL {
            assert!(!open(&mut a, menu.name()).is_empty(), "{} has something in it", menu.name());
            listed += excmd::COMMANDS.iter().filter(|c| c.op.menu().0 == menu).count();
        }
        assert_eq!(listed, excmd::COMMANDS.len());
        let words: Vec<usize> = excmd::COMMANDS.iter().map(|c| c.op.label().split_whitespace().count()).collect();
        assert!(words.iter().all(|n| (1..=4).contains(n)), "{words:?}");
        assert!(words.iter().filter(|n| **n == 1).count() * 2 > words.len(), "most are one word: {words:?}");
    }

    #[test]
    fn a_click_on_the_plus_after_the_tabs_asks_for_a_name_and_makes_a_diagram_in_the_workbench_s_folder() {
        let mut a = app();
        let wb = in_bench(&mut a, "plus");
        two(&mut a);
        drawn(&mut a);
        let at = a.new_at.get().expect("the header drew a +");
        assert_eq!(at.x, a.tabs_at.borrow().last().unwrap().right(), "straight after the last tab");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 1, at.y);
        assert!(a.cmdline.is_none() && a.tabpick.as_ref().is_some_and(|p| p.makes == tabpick::Makes::File), "the new tab's own dialog, asking for a file");
        assert!(drawn(&mut a).contains("new diagram file"));
        // No name, no file: enter says what to type, and esc is still a way out.
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.tabpick.as_ref().and_then(|p| p.error.as_deref()), Some("type a name"));
        assert_eq!(a.tabs.len(), 1);
        press(&mut a, "Orders");
        key(&mut a, KeyCode::Enter);
        let file = wb.root.canonicalize().unwrap().join("Orders.json");
        assert!(file.is_file(), "the file is made in the workbench's folder");
        assert!(a.tabpick.is_none());
        assert_eq!(a.tabs.len(), 2, "beside what was open, which is still there");
        assert_eq!((a.tabs[a.tab].name.as_str(), a.tabs[a.tab].source.as_deref()), ("Orders", Some(file.as_path())));
        assert!(a.doc.elements.is_empty());
        a.switch_tab(0);
        assert_eq!(a.doc.elements.len(), 2, "what was drawn before was not replaced");
        // The kind selected is the kind of diagram the file holds.
        drawn(&mut a);
        let at = a.new_at.get().unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 1, at.y);
        key(&mut a, KeyCode::Down);
        // A name the folder already has is refused on the dialog, which stays for another.
        press(&mut a, "Orders");
        key(&mut a, KeyCode::Enter);
        assert!(a.tabpick.as_ref().and_then(|p| p.error.as_deref()).is_some_and(|m| m.contains("already there")));
        assert_eq!(a.tabs.len(), 2);
        press(&mut a, "2");
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("Orders2.json").is_file() && a.tabpick.is_none(), "{:?}", a.status);
        assert_eq!((a.tabs.len(), a.doc.metadata.view, a.tab_name()), (3, View::Frame, "Orders2"));
        a.switch_tab(0);
        // The same name again is someone's diagram, and is not written over.
        a.run_excmd("newdiagram Orders".into());
        assert_eq!(a.tabs.len(), 3);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("already there")), "{:?}", a.status);
        a.run_excmd("newdiagram".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("usage")), "{:?}", a.status);
    }

    #[test]
    fn a_click_on_the_header_s_workbench_button_raises_the_panel_and_another_hides_it() {
        let mut a = app();
        let wb = in_bench(&mut a, "button");
        assert!(a.workbench.is_none());
        let out = drawn(&mut a);
        assert!(out.contains("≡ workbench"), "{}", out.chars().take(140).collect::<String>());
        let at = a.bench_at.get().expect("the header drew the button");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 1, at.y);
        assert_eq!(a.workbench.as_ref().and_then(|st| st.root.clone()), Some(wb.root.canonicalize().unwrap()), "a click is W");
        drawn(&mut a);
        let at = a.bench_at.get().unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 1, at.y);
        assert!(a.workbench.is_none(), "and W again");
        // While a name is being typed in the panel, W is a letter and the click is nothing.
        press(&mut a, "WN");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 1, at.y);
        assert!(a.workbench.as_ref().is_some_and(|st| st.editing.is_some()));
    }

    #[test]
    fn tabs_that_do_not_fit_wrap_onto_a_row_of_their_own_and_never_run_under_the_right_hand_end() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, _) = two(&mut a);
        for name in ["customer onboarding", "billing and invoicing", "order fulfilment", "identity and access", "reporting"] {
            a.run_excmd(format!("tabnew architecture {name}"));
        }
        a.switch_tab(0);
        a.set_cursor(x);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        let row = |y: u16| (0..100).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
        let tabs = a.tabs_at.borrow().clone();
        assert_eq!(tabs.len(), 6);
        assert!(tabs.iter().any(|t| t.y == 1) && tabs.iter().any(|t| t.y == 2), "they begin under the menu bar, and some went onto a row of their own: {tabs:?}");
        // The menu bar has the whole of the first row, to the right-hand edge.
        assert!(row(0).starts_with(" shapes  File  Tabs ") && row(0).trim_end().ends_with("Help"), "{:?}", row(0));
        assert!((0..100).all(|x| buf[(x, 0)].bg == theme::t().aqua), "a strip the width of the screen");
        // The layer of what the cursor is on is whole, at the end of the row under it, and
        // no tab on that row reaches it.
        let layer = row(1).rfind("application").expect("the layer, at the right of the tabs' first row") as u16;
        assert!(tabs.iter().all(|t| t.y >= 1), "{tabs:?}");
        assert!(tabs.iter().filter(|t| t.y == 1).all(|t| t.right() < layer), "{tabs:?} / {layer}");
        // Every name is written whole, and is where a click finds it.
        for (i, t) in a.tabs.iter().enumerate() {
            let at = tabs[i];
            let shown: String = (at.x..at.right()).map(|x| buf[(x, at.y)].symbol().to_string()).collect();
            assert_eq!(shown, format!(" {} {} ", i + 1, t.name));
        }
        let plus = a.new_at.get().unwrap();
        assert_eq!(buf[(plus.x + 1, plus.y)].symbol(), "+", "the + follows the last of them, wherever that is");
        // The diagram starts under the header, however many rows that is — and a click on
        // a name on the second row turns to that tab.
        let rows = tabs.iter().map(|t| t.y).max().unwrap() + 1;
        assert_eq!(a.view_origin.1, rows);
        let second = tabs.iter().position(|t| t.y == 2).unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), tabs[second].x + 2, 2);
        assert_eq!(a.tab, second);
        // With room for them all they are on one row, under the bar.
        let mut wide = Terminal::new(TestBackend::new(220, 30)).unwrap();
        wide.draw(|f| a.draw(f)).unwrap();
        assert!(a.tabs_at.borrow().iter().all(|t| t.y == 1) && a.view_origin.1 == 2);
    }

    #[test]
    fn a_long_label_on_a_line_is_cut_short_on_screen_and_shown_whole_when_pointed_at_or_stood_on() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().x = 70.0;
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        let long = "Associates a Check Refund Event with the BRM Reason Code configuration via the event's reason_code_key foreign key";
        a.doc.relation_mut(r).unwrap().label = Some(long.into());
        a.cursor = None;
        let screen = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            (0..30).map(|y| (0..120).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>()
        };
        // Written short: thirty-two cells, the last of them the mark that there is more.
        let rows = screen(&mut a);
        let shown = "Associates a Check Refund Event…";
        assert_eq!(shown.chars().count(), canvas::LINE_LABEL);
        let row = rows.iter().position(|l| l.contains(shown)).expect("the label, cut short");
        assert!(!rows.iter().any(|l| l.contains("Reason Code configuration")), "and no more of it than that: {rows:#?}");
        // The pointer resting on it: the whole of it, wrapped, in a panel under the words.
        // Its column, in cells: what is drawn before it on the row is not one byte a cell.
        let col = rows[row].find(shown).map(|bytes| rows[row][..bytes].chars().count()).unwrap() as u16;
        mouse(&mut a, MouseEventKind::Moved, col + 3, row as u16);
        let rows = screen(&mut a);
        for (i, line) in ["Associates a Check Refund Event with the BRM", "Reason Code configuration via the event's", "reason_code_key foreign key"].into_iter().enumerate() {
            assert!(rows[row + 1 + i].contains(line), "every word, a line under the next, under the label: {:?}", rows[row + 1 + i]);
        }
        // A row above the words, or below them, is not on them: nothing comes up.
        for off in [row as u16 - 1, row as u16 + 1] {
            mouse(&mut a, MouseEventKind::Moved, col + 3, off);
            assert!(!screen(&mut a).iter().any(|l| l.contains("Reason Code configuration")), "the look came up from row {off}, and the words are on {row}");
        }
        // Nor is the cell before their first, or after their last.
        mouse(&mut a, MouseEventKind::Moved, col - 1, row as u16);
        assert!(!screen(&mut a).iter().any(|l| l.contains("Reason Code configuration")));
        mouse(&mut a, MouseEventKind::Moved, col + canvas::LINE_LABEL as u16, row as u16);
        assert!(!screen(&mut a).iter().any(|l| l.contains("Reason Code configuration")));
        mouse(&mut a, MouseEventKind::Moved, col + canvas::LINE_LABEL as u16 - 1, row as u16);
        assert!(screen(&mut a).iter().any(|l| l.contains("Reason Code configuration")), "the last cell of them, the mark that there is more, is");
        // Off it, the panel is gone; standing on the line by key brings it back.
        mouse(&mut a, MouseEventKind::Moved, 5, 25);
        assert!(!screen(&mut a).iter().any(|l| l.contains("Reason Code configuration")));
        a.set_cursor(x);
        key(&mut a, KeyCode::Tab);
        assert!(screen(&mut a).iter().any(|l| l.contains("Reason Code configuration")), "the cursor on the line shows it too");
        // A click on the short label still takes hold of the label, where it is written.
        key(&mut a, KeyCode::Esc);
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col + 3, row as u16);
        assert!(matches!(a.drag, Some(Drag::Label { .. })), "{:?}", a.drag);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), col + 3, row as u16);
        // What is saved and exported has every word.
        assert_eq!(a.doc.relation(r).unwrap().label.as_deref(), Some(long));
        let picture = crate::clean::picture(&a.doc, &crate::export::Options::preview());
        assert!(picture.items.iter().any(|i| matches!(i, crate::export::Item::Text { text, .. } if text == long)));
    }

    #[test]
    fn an_experimental_type_keeps_its_outline_and_says_so_under_it_and_a_row_wears_a_mark() {
        use crate::model::{Property, Status};
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("view ontology".into());
        a.run_excmd("add object-type".into());
        key(&mut a, KeyCode::Esc);
        let id = a.cursor.unwrap();
        let screen = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            (0..30).map(|y| (0..120).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>()
        };
        let active = screen(&mut a);
        assert!(!active.iter().any(|l| l.contains("experimental")));
        let e = a.doc.element_mut(id).unwrap();
        e.status = Status::Experimental;
        let mut settled = Property::new("id");
        settled.status = Status::Active;
        let mut trying = Property::new("score");
        trying.status = Status::Experimental;
        e.properties = vec![settled, trying];
        assert_eq!(a.doc.element(id).unwrap().drawn_line(), crate::ontology::LineStyle::Solid, "the outline is the shape's own");
        // Right under the shape, the word — and under that, the schema's marker.
        let rows = screen(&mut a);
        let word = rows.iter().position(|l| l.contains("experimental")).expect("the word");
        assert!(rows[word + 1].contains("▸ schema · 2") && !rows[word].contains("schema"), "{rows:#?}");
        assert_eq!(rows[word].find("experimental"), rows[word + 1].find("▸ schema"), "set under each other");
        // The outline itself is drawn as it was: nothing above the row of the word changed.
        let before = active.iter().position(|l| l.contains("▸ schema")).unwrap();
        assert_eq!(word, before, "the word has the row the marker had");
        assert_eq!(rows[..word], active[..before], "the same picture, down to the row under the shape");
        // The marker is still what a click opens, where it now is.
        let col = rows[word + 1].find("▸ schema").map(|b| rows[word + 1][..b].chars().count()).unwrap() as u16;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col + 2, word as u16 + 1);
        assert!(a.props.is_some(), "a click on the marker opens the schema");
        key(&mut a, KeyCode::Esc);
        // In its schema, the row that is experimental wears the mark, and the legend names it.
        press(&mut a, "P");
        let rows = screen(&mut a);
        assert!(rows.iter().any(|l| l.contains("~ experimental")), "the legend: {rows:#?}");
        assert!(rows.iter().any(|l| l.contains("~ score")), "the row: {rows:#?}");
        assert!(rows.iter().any(|l| l.contains("  id")) && !rows.iter().any(|l| l.contains("~ id")));
    }

    #[test]
    fn how_much_is_drawn_is_said_at_the_foot_of_the_diagram_and_not_over_the_tabs() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        two(&mut a);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let row = |y: u16| (0..100).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
        assert!(!row(0).contains("elements"), "not in the header: {}", row(0));
        assert!(row(28).starts_with(" 2 elements · 0 relations "), "bottom left, the row above the footer: {:?}", row(28));
    }

    #[test]
    fn unsaved_work_is_marked_with_a_dot_so_it_is_not_taken_for_the_plus_to_click() {
        let mut a = app();
        // The header: the menu bar's row and the row of the file's name and the tabs.
        let header = |a: &mut App| drawn(a).chars().take(280).collect::<String>();
        assert!(!header(&mut a).contains('●'));
        two(&mut a);
        assert!(header(&mut a).contains('●'), "{}", header(&mut a));
    }

    #[test]
    fn a_click_on_the_header_s_count_lists_what_is_refused_and_a_double_click_goes_to_one() {
        let (mut a, db) = broken();
        assert_eq!(a.problems(), 2);
        drawn(&mut a);
        // The ⚠ is where the header drew it, and a click there is g!.
        let at = a.problems_at.get().expect("the header drew a ⚠");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 1, at.y);
        let p = a.issues.as_ref().expect("a click on the count opens the list");
        assert_eq!(p.rows.len(), a.problems(), "a row a problem: the count and the list are one list");
        assert_eq!(p.picked().map(|r| r.who.as_str()), Some("orders-pg → Order (ontology)"), "it opens on the one on the layer in front");
        // The picked row's reason is on the panel in full; the other's is not.
        let out = drawn(&mut a);
        assert!(out.contains("2 things the rules refuse") && out.contains("── infrastructure") && out.contains("── ontology"), "{out}");
        assert!(out.contains("refers to the entities it stores"), "{out}");
        assert!(!out.contains("embodied by what keeps it"), "one reason at a time: {out}");
        // A click on the other row picks it, and its reason takes the place of the first.
        let (rect, _) = *a.issues.as_ref().unwrap().drawn.borrow().iter().find(|(_, i)| *i == 1).unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), rect.x + 4, rect.y);
        assert_eq!(a.issues.as_ref().unwrap().sel, 1);
        let out = drawn(&mut a);
        assert!(out.contains("embodied by what keeps it") && !out.contains("refers to the entities it stores"), "{out}");
        // A second click there goes to it: its layer, the cursor on what made it, its reason said.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), rect.x + 4, rect.y);
        assert!(a.issues.is_none());
        assert_eq!(a.doc.metadata.view, View::Ontology);
        assert_eq!(a.cursor_element().map(|e| e.label.as_str()), Some("Order"));
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.starts_with("Order → k8s (infrastructure):") && m.contains("database")), "{:?}", a.status);
        // And gR comes back from it, as from a reference followed.
        press(&mut a, "gR");
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Infrastructure, Some(db)));
    }

    /// Every dialog `App::plain_dialog` names, raised and then clicked off. The click is by
    /// `on_mouse`, after a draw, since the draw is what says where the dialog is.
    #[test]
    fn a_click_off_any_dialog_backs_out_of_it_and_a_click_on_it_does_not() {
        type Open = fn(&mut App);
        type Up = fn(&App) -> bool;
        let dialogs: [(&str, Open, Up); 12] = [
            ("add", |a| press(a, "a"), |a| a.palette.is_some()),
            ("references", |a| press(a, "R"), |a| a.refpick.is_some()),
            ("commands", |a| press(a, "?"), |a| a.help.is_some()),
            ("drawing layers", |a| a.run_excmd("stack".into()), |a| a.layers.is_some()),
            ("export", |a| a.run_excmd("export".into()), |a| a.export.is_some()),
            ("import", |a| a.run_excmd("import".into()), |a| a.importdlg.is_some()),
            // The rest are raised by an export, a search or a model that a test would have
            // to build first; where they are put and what closes them is the same.
            ("start", |a| a.start = Some(start::State::new()), |a| a.start.is_some()),
            ("model tree", |a| a.tree = Some(tree::State::new()), |a| a.tree.is_some()),
            ("search", |a| a.grep = Some(grep::State::new()), |a| a.grep.is_some()),
            ("expand", |a| a.expandpick = Some(expandpick::State::new(Vec::new())), |a| a.expandpick.is_some()),
            ("trace", |a| a.trace = Some(trace::State::new(&crate::planes::compose(&a.layer_docs()), crate::ontology::Layer::Application, 1, &[])), |a| a.trace.is_some()),
            ("conflict", |a| a.conflictpick = Some(conflictpick::State::new(Default::default(), Vec::new())), |a| a.conflictpick.is_some()),
        ];
        for (name, open, up) in dialogs {
            let mut a = app();
            let (x, _) = two(&mut a);
            open(&mut a);
            assert!(up(&a), "{name}: raised");
            drawn(&mut a);
            let area = a.dialog_area.unwrap_or_else(|| panic!("{name}: the draw says where it is"));
            click(&mut a, area.x + 1, area.y);
            assert!(up(&a), "{name}: a click on its title strip is a click on it");
            drawn(&mut a);
            let off = if area.x > 0 { (area.x - 1, area.y + 1) } else { (area.right(), area.y + 1) };
            click(&mut a, off.0, off.1);
            assert!(!up(&a), "{name}: a click off it backs out");
            assert!(!a.modal(), "{name}: and nothing else is left up");
            assert_eq!((a.cursor, a.doc.elements.len()), (Some(x), 2), "{name}: and it was not a click on the diagram");
        }
        // Where esc first steps out of something inside the dialog, the click still means
        // the whole dialog: the palette's compass, the command list's search.
        let mut a = app();
        two(&mut a);
        press(&mut a, "?/re");
        assert!(a.help.as_ref().unwrap().searching());
        drawn(&mut a);
        click(&mut a, 0, 12);
        assert!(a.help.is_none(), "the search and the list, both");
    }

    #[test]
    fn the_problems_open_by_key_and_by_name_close_on_a_click_off_them_and_have_nothing_to_list_when_clean() {
        let (mut a, db) = broken();
        press(&mut a, "g!");
        assert!(a.issues.is_some(), "g! is the key");
        press(&mut a, "j");
        assert_eq!(a.issues.as_ref().unwrap().sel, 1);
        key(&mut a, KeyCode::Esc);
        a.run_excmd("problems".into());
        assert!(a.issues.is_some(), ":problems is the same list");
        // The wheel moves through it; a click off the panel closes it and is not a click on the diagram.
        drawn(&mut a);
        mouse(&mut a, MouseEventKind::ScrollDown, 70, 15);
        assert_eq!(a.issues.as_ref().unwrap().sel, 0, "the wheel moves the list, not what is picked");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 1, 28);
        assert!(a.issues.is_none());
        assert_eq!(a.cursor, Some(db), "the cursor stayed where it was");
        // Enter goes, as a double click does — here to a problem on the layer in front.
        press(&mut a, "g!");
        key(&mut a, KeyCode::Enter);
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Infrastructure, Some(db)));
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.starts_with("orders-pg → Order (ontology):")), "{:?}", a.status);
        // With nothing refused there is no ⚠ to click, and the table refuses the key and says why.
        let (mut clean, ..) = modelled();
        drawn(&mut clean);
        assert!(clean.problems_at.get().is_none(), "no count, nothing to click");
        press(&mut clean, "g!");
        assert!(clean.issues.is_none());
        let cmd = keymap::COMMANDS.iter().find(|c| c.keys == "g!").unwrap();
        assert!(matches!((cmd.avail)(&clean.whereami()), keymap::Avail::No(why) if why.contains("nothing the rules refuse")));
    }

    #[test]
    fn a_refused_line_is_in_the_list_beside_the_references_and_going_to_it_stands_on_the_line() {
        let (mut a, ..) = broken();
        // A line the rules refuse, on the data layer: draw it anyway, as the app allows.
        a.run_excmd("view data".into());
        let (customer, order) = (a.doc.elements[0].id, a.doc.elements[1].id);
        let refused = RelationKind::ALL.into_iter().find(|k| crate::ontology::allowed(*k, ShapeKind::Entity, ShapeKind::Entity).is_err()).expect("some line two entities may not have");
        let line = a.doc.connect(refused, order, customer).unwrap();
        assert_eq!(a.problems(), 3);
        a.run_excmd("view business".into());
        press(&mut a, "g!");
        let rows = &a.issues.as_ref().unwrap().rows;
        let at = rows.iter().position(|r| r.what == problems::What::Line(line)).expect("the line is listed");
        assert_eq!((rows[at].who.as_str(), rows[at].kind.as_str()), ("order → customer", refused.name()));
        for _ in 0..at {
            press(&mut a, "j");
        }
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.metadata.view, View::Data);
        assert_eq!(a.cursor, Some(order));
        assert!(a.focus > 0, "on the line, not the shape");
    }

    #[test]
    fn deleting_what_is_referred_to_leaves_a_marked_reference_and_undo_mends_it() {
        let (mut a, db, ..) = modelled();
        press(&mut a, "R");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.problems(), 0);
        // On the layer beneath, delete the entity. That layer knows nothing of who refers to it.
        press(&mut a, "gr");
        press(&mut a, "vd");
        press(&mut a, "y");
        assert!(!a.doc.elements.iter().any(|e| e.label == "customer"));
        assert_eq!(a.problems(), 1, "the reference is still there, pointing at nothing");
        a.run_excmd("lint".into());
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Infrastructure, Some(db)), "lint finds it on the layer that made it");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no longer there")), "{:?}", a.status);
        assert!(a.chips().iter().any(|c| c.text == "(gone)" && c.broken));
        // gr on it says so rather than going nowhere.
        press(&mut a, "gr");
        assert_eq!(a.doc.metadata.view, View::Infrastructure);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no longer there")));
        // Undo, on the layer where the deletion was, and the model is whole again.
        a.run_excmd("view data".into());
        press(&mut a, "u");
        assert_eq!(a.problems(), 0);
        // Asked from the layer that made the reference: the data layer has advice of its own
        // to give, about attributes, which is not what this is about.
        a.run_excmd("view infrastructure".into());
        a.run_excmd("lint".into());
        assert!(matches!(&a.status, Some((_, Tone::Good))), "{:?}", a.status);
    }

    #[test]
    fn references_belong_to_an_architecture_tab_and_to_a_shape_and_the_table_says_so() {
        let mut a = app();
        let cmd = |keys: &str| keymap::COMMANDS.iter().find(|c| c.keys == keys).unwrap_or_else(|| panic!("{keys} is in the table"));
        // Nothing under the cursor, nothing to follow, nowhere to go back to.
        let w = a.whereami();
        assert!(matches!((cmd("R").avail)(&w), keymap::Avail::No(why) if why.contains("shape")));
        assert!(matches!((cmd("gr").avail)(&w), keymap::Avail::No(why) if why.contains("refers to nothing")));
        assert!(matches!((cmd("gR").avail)(&w), keymap::Avail::No(why) if why.contains("nowhere")));
        press(&mut a, "R");
        assert!(a.refpick.is_none(), "the table refused it, so the dispatcher did nothing");
        two(&mut a);
        assert!((cmd("R").avail)(&a.whereami()).ok());
        a.run_excmd("refer".into());
        assert!(a.refpick.is_some(), ":refer is the same picker");
        key(&mut a, KeyCode::Esc);
        // A whiteboard has no other layers.
        a.run_excmd("tabnew freeform".into());
        a.run_excmd("add box".into());
        key(&mut a, KeyCode::Esc);
        assert!(matches!((cmd("R").avail)(&a.whereami()), keymap::Avail::No(why) if why.contains("freeform")));
        a.run_excmd("refer".into());
        assert!(a.refpick.is_none());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("freeform")), "{:?}", a.status);
    }

    #[test]
    fn references_are_in_the_file_and_come_back_with_it() {
        let (mut a, db, ..) = modelled();
        press(&mut a, "R");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Esc);
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-refs-{}.json", std::process::id()));
        a.run_excmd(format!("w {}", path.display()));
        let text = std::fs::read_to_string(&path).unwrap();
        let mut b = App::new();
        b.loading = false;
        b.run_excmd(format!("o {}", path.display()));
        std::fs::remove_file(&path).ok();
        assert!(text.contains("\"refs\"") && text.contains("\"layer\": \"data\""), "a reference names its layer: {text}");
        assert_eq!(b.workspace(), a.workspace());
        assert_eq!(b.doc.element(db).unwrap().refs.len(), 1);
        assert_eq!(b.referred()[0].says, Ok("stores"));
        assert_eq!(b.problems(), 0);
    }

    #[test]
    fn the_stack_idiom_draws_on_every_layer_and_its_references_all_hold() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom stack".into());
        assert_eq!(a.doc.metadata.view, View::Business, "it ends on the layer it is named for");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("on 5 layers")), "{:?}", a.status);
        assert!(a.cursor.is_some());
        assert_eq!(a.problems(), 0, "nothing refused, on any layer");
        for view in View::FIVE {
            a.run_excmd(format!("view {}", view.name()));
            assert_eq!(a.doc.elements.len(), 2, "{}", view.name());
            assert_eq!(a.doc.relations.len(), 1, "{}", view.name());
            assert_eq!(a.undo.len(), 1, "one undo step on each layer it drew on: {}", view.name());
        }
        // From the task, by reference, down to the data: business → application → ontology →
        // infrastructure → data, a layer at a time, and never a line between two of them.
        a.run_excmd("view business".into());
        let task = a.doc.elements.iter().find(|e| e.kind == Task).unwrap().id;
        a.set_cursor(task);
        press(&mut a, "gr");
        assert_eq!(a.cursor_element().map(|e| e.kind), Some(Api));
        press(&mut a, "gr");
        assert_eq!(a.cursor_element().map(|e| e.kind), Some(ObjectType));
        press(&mut a, "gr");
        assert_eq!(a.cursor_element().map(|e| (e.kind, e.label.as_str())), Some((Database, "orders-pg")));
        press(&mut a, "gr");
        assert_eq!(a.cursor_element().map(|e| e.kind), Some(Entity));
        press(&mut a, "gRgRgRgR");
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Business, Some(task)), "and all the way back");
    }

    /// A mouse event at a screen cell.
    fn mouse(a: &mut App, kind: MouseEventKind, col: u16, row: u16) {
        a.on_mouse(MouseEvent { kind, column: col, row, modifiers: KeyModifiers::NONE });
    }

    #[test]
    fn a_right_click_adds_a_shape_where_it_was_clicked() {
        let mut a = app();
        let (x, _) = two(&mut a);
        a.camera = (10.0, 4.0);
        // A right click on the empty canvas raises the menu of what can be done with the
        // diagram; its first entry is `a`, with the place clicked.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 60, 17);
        let labels: Vec<String> = a.ctx.as_ref().expect("the menu").entries.iter().map(|e| format!("{} [{}]", e.label, e.keys())).collect();
        assert_eq!(labels, ["Add a shape here… [a]", "Render a preview [V]", "Render the planes [gV]", "Export planes… [gx]"]);
        assert!(a.palette.is_none(), "nothing is added by the click alone");
        key(&mut a, KeyCode::Enter);
        assert!(a.palette.is_some(), "add is `a`: the palette");
        assert_eq!(a.cursor, Some(x), "and nothing has moved yet");
        press(&mut a, "topic");
        key(&mut a, KeyCode::Enter);
        let new = a.doc.elements.last().unwrap().clone();
        assert_eq!(new.kind, Topic);
        // The cell clicked is column 60, and row 16 less the header's one: on a view whose
        // corner is at (10, 4) that is (70, 19) on the diagram, and the shape is centred on it.
        assert_eq!((new.x + new.w / 2.0, (new.y + new.h / 2.0).floor()), (70.0, 19.0), "{:?}", (new.x, new.y, new.w, new.h));
        assert!(a.doc.relations.is_empty(), "on its own, as `a` adds it");
        assert!(a.insert.is_some(), "and its label is the next thing typed");
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.elements.len(), 2, "one undo step");
    }

    #[test]
    fn the_legend_s_button_opens_the_planes_exporter_which_writes_the_layers_ticked_joined_through_the_rest() {
        let mut a = App::new();
        a.loading = false;
        let wb = in_bench(&mut a, "planesdlg");
        // Home is the bench's own folder here, so what is rendered goes with it when it is
        // dropped: `<home>/shapes/<the workbench's name>`.
        a.user_home = Some(wb.root.clone());
        let renders = wb.root.join("shapes").join(wb.root.file_name().unwrap());
        a.tabs[0] = TabSlot::of(crate::ontology::idiom::build(crate::ontology::idiom::find("stack").unwrap()));
        a.unpark();
        // The button is on the legend, under the layers; a click on it raises the exporter.
        let rows: Vec<String> = drawn(&mut a).chars().collect::<Vec<_>>().chunks(140).map(|r| r.iter().collect()).collect();
        let row = rows.iter().position(|l| l.contains(legend::EXPORT)).expect("the legend has the button") as u16;
        let col = rows[row as usize].find(legend::EXPORT).map(|b| rows[row as usize][..b].chars().count()).unwrap() as u16;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col + 2, row);
        let d = a.planesdlg.as_ref().expect("the exporter");
        assert_eq!(d.chosen().len(), 5, "every layer of the idiom has something on it");
        assert!(a.modal(), "and it has the keys");
        // gx is the same, and a freeform tab has nothing to export this way.
        key(&mut a, KeyCode::Esc);
        assert!(a.planesdlg.is_none());
        press(&mut a, "gx");
        assert!(a.planesdlg.is_some());
        // Off with the business, the application and the infrastructure: ontology and data
        // are left, and the dialog says what is kept between them.
        press(&mut a, " j jj ");
        assert_eq!(a.planesdlg.as_ref().unwrap().chosen(), [Layer::Ontology, Layer::Data]);
        assert_eq!(a.planesdlg.as_ref().unwrap().folder, renders, "it starts out in the renders folder, under the workbench's name");
        let said = drawn(&mut a);
        assert!(said.contains("2 planes — ") && said.contains("kept through hidden layers"), "what choosing has come to");
        // As an svg, into a folder picked by walking to it — and the Export button, pressed
        // and let go with the mouse, writes it and the dialog goes.
        std::fs::create_dir_all(renders.join("pictures")).unwrap();
        press(&mut a, "jjl");
        press(&mut a, "j ");
        assert!(a.planesdlg.as_ref().unwrap().picking.is_some(), "the folder row opens the walk");
        press(&mut a, "j");
        key(&mut a, KeyCode::Enter);
        press(&mut a, " ");
        assert_eq!(a.planesdlg.as_ref().unwrap().folder, renders.join("pictures"));
        let shown: Vec<String> = drawn(&mut a).chars().collect::<Vec<_>>().chunks(140).map(|r| r.iter().collect()).collect();
        let y = shown.iter().position(|l| l.contains("Export ")).expect("the button") as u16;
        let x = shown[y as usize].find("Export ").map(|b| shown[y as usize][..b].chars().count()).unwrap() as u16;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), x, y);
        assert!(a.planesdlg.as_ref().is_some_and(|d| d.pressed.is_some()), "held: pushed in, and not done yet");
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), x, y);
        assert!(a.planesdlg.is_none(), "written: {:?}", a.status);
        let name = format!("{}-planes.svg", exportdlg_slug(a.tab_name()));
        let svg = std::fs::read_to_string(renders.join("pictures").join(&name)).expect("in the folder picked");
        assert!(svg.contains("linked through infrastructure") && !svg.contains(">business<"), "the two planes, joined through the one between");
        // With nothing ticked there is nothing to write, and it says so and stays.
        press(&mut a, "gx");
        press(&mut a, "a");
        assert!(a.planesdlg.as_ref().unwrap().chosen().is_empty(), "all were ticked, so a is none");
        key(&mut a, KeyCode::Enter);
        assert!(a.planesdlg.is_some());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no layer is ticked")), "{:?}", a.status);
    }

    #[test]
    fn gf_makes_a_frame_of_a_shape_with_what_it_rests_on_and_what_rests_on_it_each_reference_a_line() {
        let mut a = stacked("infrastructure", "orders-pg");
        let tabs = a.tabs.len();
        press(&mut a, "gf");
        assert_eq!((a.tabs.len(), a.tab), (tabs + 1, tabs), "a tab of its own, in front");
        assert_eq!((a.doc.metadata.view, a.layers().0), (View::Frame, &[View::Frame][..]));
        assert_eq!(a.tab_name(), "orders-pg frame");
        assert_eq!(a.cursor_element().map(|e| e.display()).as_deref(), Some("orders-pg"), "the cursor on the shape it was made of");
        // Down the stack and up it, through every layer: and not what it only has a line to.
        let mut names: Vec<String> = a.doc.elements.iter().map(|e| e.display()).collect();
        names.sort();
        assert_eq!(names, ["Customer", "Fulfil order", "Order", "Orders API", "Orders service", "customer", "order", "orders-pg"]);
        assert!(a.doc.elements.iter().all(|e| e.refs.is_empty()), "a reference is a line here, and kept nowhere else");
        // Each reference is a line, labelled by what its two ends say — asked, not stored.
        let name = |id| a.doc.element(id).unwrap().display();
        let said: Vec<(String, String, String)> = a
            .doc
            .relations
            .iter()
            .filter(|r| r.kind == RelationKind::Refers)
            .map(|r| (name(r.from), a.doc.caption(r, crate::model::Node::Centre).unwrap(), name(r.to)))
            .collect();
        for (from, verb, to) in [("orders-pg", "stores", "customer"), ("Customer", "is embodied by", "orders-pg"), ("Orders API", "applies", "Order"), ("Fulfil order", "realizes", "Orders API")] {
            assert!(said.contains(&(from.into(), verb.into(), to.into())), "{from} {verb} {to}: {said:?}");
        }
        assert!(a.doc.relations.iter().filter(|r| r.kind == RelationKind::Refers).all(|r| r.label.is_none()), "the verb is not written on the line");
        // The layers' own lines between two things that are both here came too.
        let own: Vec<RelationKind> = a.doc.relations.iter().filter(|r| r.kind.layer().is_some()).map(|r| r.kind).collect();
        assert!(own.contains(&RelationKind::NonIdentifying) && own.contains(&RelationKind::LinkType) && own.contains(&RelationKind::Request), "{own:?}");
        assert!(a.doc.lint().is_empty() && a.problems() == 0, "and the rules refuse none of it: {:?}", a.doc.lint());
        // A layer to a row, the business at the top; every shape says which layer it is of.
        let y = |n: &str| a.doc.elements.iter().find(|e| e.label == n).unwrap().y;
        assert!(y("Fulfil order") < y("Orders API") && y("Orders API") < y("Customer") && y("Customer") < y("orders-pg") && y("orders-pg") < y("customer"));
        assert!(a.doc.elements.iter().all(|e| a.doc.layer_mark(e) == Some(e.kind.layer())), "each marked with its own layer");
        let out = drawn(&mut a);
        for word in [" infra ", " frame "] {
            assert!(out.contains(word), "{word:?} is not on screen");
        }
        // The legend is the key to the colours here: five bars, the count of each, no planes.
        assert_eq!(a.legend_layers(), [(Layer::Data, 2), (Layer::Infrastructure, 1), (Layer::Ontology, 2), (Layer::Application, 2), (Layer::Business, 1)]);
        assert!(out.contains(legend::TITLE) && !out.contains(legend::EXPORT));
        // On paper the layer is written after the kind, and draw.io gets the verb as the
        // line's text — which comes back as a frame, the verb asked again and not kept.
        assert_eq!(a.doc.kind_tag(a.cursor_element().unwrap()), "database · infra");
        let xml = crate::drawio_export::to_xml(&a.doc);
        assert!(xml.contains("database · infra") && xml.contains("value=\"stores\""), "{xml}");
        let Ok(crate::drawio_import::Imported { doc: back, .. }) = crate::drawio_import::from_xml(&xml) else { panic!("it reads its own file") };
        assert_eq!(back.metadata.view, View::Frame, "shapes of several layers on one diagram");
        assert!(back.relations.iter().filter(|r| r.kind == RelationKind::Refers).all(|r| r.label.is_none()) && back.lint().is_empty());
        // The five layers were read, and are as they were; and a frame has none to turn to.
        press(&mut a, "gf");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("a frame already")), "{:?}", a.status);
        press(&mut a, "R");
        assert!(a.refpick.is_none() && matches!(&a.status, Some((m, Tone::Bad)) if m.contains("as a line")), "{:?}", a.status);
        press(&mut a, "gT");
        assert_eq!(a.doc.metadata.view, View::Infrastructure);
        assert_eq!(a.doc.elements.iter().find(|e| e.label == "orders-pg").unwrap().refs.len(), 2, "still referring, on its own layer");
        // The file holds the frame as a tab of one diagram, and opens again as one.
        let ws = a.workspace();
        persistence::validate_workspace(&ws).expect("a frame is a tab a file may hold");
        let back: Workspace = serde_json::from_str(&serde_json::to_string(&ws).unwrap()).unwrap();
        assert_eq!(back.tabs.last().map(|t| (t.layers.len(), t.layers[0].metadata.view)), Some((1, View::Frame)));
    }

    /// `cargo test eyeball_a_frame -- --ignored --nocapture`: `gf` on the stack idiom's
    /// database — a frame of it, with its layer chips, its lines and the legend, as text.
    #[test]
    #[ignore]
    fn eyeball_a_frame() {
        use ratatui::{backend::TestBackend, Terminal};
        wire::set_ink(wire::Ink::Lines);
        let mut a = stacked("infrastructure", "orders-pg");
        press(&mut a, "gf");
        a.camera = (0.0, 0.0);
        let mut term = Terminal::new(TestBackend::new(110, 62)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let cells: Vec<&str> = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        for row in cells.chunks(110) {
            eprintln!("{}", row.concat().trim_end());
        }
        wire::set_ink(wire::Ink::Braille);
    }

    #[test]
    fn on_a_frame_a_line_across_layers_is_a_reference_or_derived_and_one_within_a_layer_is_that_layer_s() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("tabnew frame Checkout".into());
        assert_eq!((a.doc.metadata.view, a.tab_name()), (View::Frame, "Checkout"));
        let service = a.doc.add(Service, "Orders", 2.0, 2.0);
        let database = a.doc.add(Database, "orders-pg", 40.0, 2.0);
        let object = a.doc.add(ObjectType, "Order", 2.0, 14.0);
        let api = a.doc.add(Api, "Orders API", 40.0, 14.0);
        let join = |a: &mut App, from: ElementId, to: ElementId| {
            a.set_cursor(from);
            a.holding = Some(from);
            a.set_cursor(to);
            a.drop_relation();
            a.relpick.as_ref().expect("the picker asks").rows.clone()
        };
        // A service and a database: the object type between them is not drawn, so what the
        // two have to do with each other is derived — first, and the reference refused.
        let rows = join(&mut a, service, database);
        assert_eq!(rows.iter().map(|(k, v)| (*k, v.is_ok())).collect::<Vec<_>>(), [(RelationKind::Derived, true), (RelationKind::Link, true), (RelationKind::Refers, false)]);
        key(&mut a, KeyCode::Enter);
        let r = a.doc.relations.last().unwrap();
        assert_eq!((r.kind, a.doc.caption(r, crate::model::Node::Centre).as_deref()), (RelationKind::Derived, Some("uses")));
        // A service and an object type: said outright — and drawn from the object type, read
        // from its end.
        let rows = join(&mut a, object, service);
        assert_eq!(rows[0], (RelationKind::Refers, Ok(())));
        key(&mut a, KeyCode::Enter);
        let r = a.doc.relations.last().unwrap();
        assert_eq!((r.kind, a.doc.caption(r, crate::model::Node::Centre).as_deref()), (RelationKind::Refers, Some("is applied by")));
        // Two things of one layer: that layer's lines, and neither of the two that cross.
        let rows = join(&mut a, api, service);
        assert!(rows.iter().all(|(k, _)| k.layer() == Some(Layer::Application) || *k == RelationKind::Link), "{rows:?}");
        assert_eq!(rows[0].0, RelationKind::Request);
        key(&mut a, KeyCode::Enter);
        assert!(a.doc.lint().is_empty(), "{:?}", a.doc.lint());
        // A label of its own is what the line says instead; and a line the rules have no
        // verb for is drawn bare, and marked.
        let derived = a.doc.relations[0].id;
        a.doc.relation_mut(derived).unwrap().label = Some("reads".into());
        assert_eq!(a.doc.caption(a.doc.relation(derived).unwrap(), crate::model::Node::Centre).as_deref(), Some("reads"));
        let task = a.doc.add(Task, "Ship", 80.0, 2.0);
        let bad = a.doc.connect(RelationKind::Refers, task, database).unwrap();
        assert_eq!(a.doc.caption(a.doc.relation(bad).unwrap(), crate::model::Node::Centre), None);
        assert_eq!(a.doc.lint().iter().map(|p| p.relation).collect::<Vec<_>>(), [bad], "still drawn, and marked");
        // A box around things of one layer is that layer's; around two layers, a plain one.
        a.doc.remove_relation(bad);
        a.selection = vec![api, service];
        a.group_picked();
        assert!(a.doc.elements.iter().any(|e| e.kind == System) && !a.doc.elements.iter().any(|e| e.kind == Grouping), "{:?}", a.status);
        a.selection = vec![object, database];
        a.group_picked();
        assert!(a.doc.elements.iter().any(|e| e.kind == Grouping), "{:?}", a.status);
        assert!(a.doc.out_of_view().is_empty(), "and nothing on it is outside a frame's view");
    }

    #[test]
    fn a_shape_brought_onto_a_frame_is_joined_to_what_is_there_as_the_workbench_s_layers_have_it() {
        let mut a = app();
        let wb = in_bench(&mut a, "frames");
        key(&mut a, KeyCode::Esc);
        // The model: the stack, in a file of the workbench. And a frame beside it, in its own.
        let model = Workspace { tabs: vec![crate::ontology::idiom::build(crate::ontology::idiom::find("stack").unwrap())], ..Workspace::new() };
        persistence::save(&model, &wb.root.join("model.json")).unwrap();
        a.rescan_workbench();
        press(&mut a, "W");
        // F raises the new tab's dialog with the frame selected.
        press(&mut a, "F");
        assert_eq!(a.tabpick.as_ref().map(|p| p.picked()), Some(View::Frame));
        press(&mut a, "overview");
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("overview.json").is_file(), "F in the panel makes a frame's file");
        assert_eq!(a.doc.metadata.view, View::Frame, "and opens it: {:?}", a.status);
        // Each row says what kind of diagram its file is.
        press(&mut a, "W");
        let rows: Vec<String> = drawn(&mut a).chars().collect::<Vec<_>>().chunks(140).map(|r| r.iter().collect()).collect();
        let row = |name: &str| rows.iter().find(|l| l.contains(name)).unwrap_or_else(|| panic!("no row {name}")).clone();
        assert!(row("model.json").contains(" arch") && row("overview.json").contains(" frame"), "{}\n{}", row("model.json"), row("overview.json"));
        key(&mut a, KeyCode::Esc);
        let key_of = |a: &App, name: &str| a.registry.as_ref().unwrap().entries.values().find(|e| e.name == name).unwrap_or_else(|| panic!("no {name}")).key.clone();
        // The service, then the object type it applies: the reference between them is a line.
        a.place_registry_resource(&key_of(&a, "Orders service"));
        a.place_registry_resource(&key_of(&a, "Order"));
        let name = |a: &App, id| a.doc.element(id).unwrap().display();
        let lines = |a: &App| a.doc.relations.iter().map(|r| (r.kind, name(a, r.from), name(a, r.to))).collect::<Vec<_>>();
        assert_eq!(lines(&a), [(RelationKind::Refers, "Orders service".to_string(), "Order".to_string())], "{:?}", a.status);
        // An entity: nothing here says anything of it outright, and the service reads and
        // writes it by way of the object type and the database — but the object type is on
        // the frame, and is backed by it; so that is the line, and the longer one is left
        // to follow from the two.
        a.place_registry_resource(&key_of(&a, "order"));
        assert_eq!(lines(&a)[1..], [(RelationKind::Derived, "Order".to_string(), "order".to_string())]);
        let backed = a.doc.relations.last().unwrap();
        assert_eq!(a.doc.caption(backed, crate::model::Node::Centre).as_deref(), Some("is backed by"));
        assert!(a.doc.lint().is_empty());
        // e on the object type: what it refers to that is not here, as a line to add.
        let order = a.doc.elements.iter().find(|e| e.label == "Order").unwrap().id;
        a.set_cursor(order);
        let offered: Vec<(Via, &str, String)> = a.expand_rows(order).iter().map(|r| (r.edge.via, r.verb, r.other_label.clone())).collect();
        assert!(offered.contains(&(Via::Reference, "is embodied by", "orders-pg".to_string())), "{offered:?}");
        assert!(offered.contains(&(Via::Derived, "concerns", "Fulfil order".to_string())) || offered.iter().any(|(v, verb, _)| *v == Via::Derived && *verb == "is the concern of"), "{offered:?}");
        press(&mut a, "e");
        let at = a.expandpick.as_ref().expect("e lists them").rows.iter().position(|r| r.other_label == "orders-pg").unwrap();
        a.expand_decided(expandpick::Outcome::One(at));
        assert!(lines(&a).contains(&(RelationKind::Refers, "Order".to_string(), "orders-pg".to_string())), "{:?}", lines(&a));
        assert!(a.doc.elements.iter().any(|e| e.label == "orders-pg" && e.kind == Database), "on the frame, not on a layer of its own");
        // :lint — the rules refuse nothing, and the workbench's layers say all of it.
        a.run_excmd("lint".into());
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("nothing the rules refuse")), "{:?}", a.status);
        // A line the layers do not bear out is said, and counted as no problem; so is a
        // shape the workbench does not have.
        let task = a.doc.add(Task, "Audit", 90.0, 2.0);
        let service = a.doc.elements.iter().find(|e| e.label == "Orders service").unwrap().id;
        a.doc.connect(RelationKind::Refers, task, service).unwrap();
        a.run_excmd("lint".into());
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("1 shape here is not in the workbench")), "{:?}", a.status);
        let entry = a.registry.as_ref().unwrap().entries.get(&key_of(&a, "Fulfil order")).unwrap().clone();
        let fulfil = crate::registry::Registry::place(&mut a.doc, &entry);
        a.doc.connect(RelationKind::Refers, fulfil, service).unwrap();
        a.run_excmd("lint".into());
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("no layer in the workbench says Fulfil order → Orders service")), "{:?}", a.status);
        assert_eq!(a.problems(), 0, "it is not a refusal, and the header counts none");
        // Saved, the frame adds nothing to the workbench's model: no entry for what only it
        // draws, no edge for what only it says — and it is listed as a diagram that draws
        // what the layers have.
        a.run_excmd("w".into());
        a.rescan_workbench();
        let reg = a.registry.as_ref().unwrap();
        assert!(reg.entries.values().all(|e| e.name != "Audit"), "a shape sketched on a frame is no element of the workbench");
        let token = |name: &str| reg.entries.values().find(|e| e.name == name).unwrap().key.token();
        assert!(!reg.edges.iter().any(|e| e.from == token("Fulfil order") && e.to == token("Orders service")), "nor is its line an edge");
        assert!(reg.entries.values().find(|e| e.name == "Order" && e.key.kind == ObjectType).unwrap().seen_paths.contains(&wb.root.join("overview.json")));
        assert_eq!(reg.kinds.get(&wb.root.join("overview.json")).map(Vec::as_slice), Some(&["frame"][..]));
    }

    #[test]
    fn a_click_on_a_tile_of_the_new_tab_question_selects_that_kind_and_a_click_off_it_backs_out() {
        let mut a = app();
        a.on_key(Stroke::ctrl('t').event());
        let out = drawn(&mut a);
        for view in View::KINDS {
            assert!(out.contains(view.kind()) && out.contains(view.kind_tagline()), "{}", view.kind());
        }
        let tiles = a.tabpick.as_ref().expect("the question").drawn.borrow().clone();
        assert_eq!(tiles.len(), 3);
        // Off the panel: gone, and no tab made.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 0, 29);
        assert!(a.tabpick.is_none() && a.tabs.len() == 1);
        // On the frame's tile — its picture, as much as its words: the frame is selected,
        // and nothing is made until enter, with a name.
        a.on_key(Stroke::ctrl('t').event());
        drawn(&mut a);
        let (frame, _) = tiles[1];
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), frame.x + 3, frame.y + 2);
        assert_eq!((a.tabpick.as_ref().map(|p| p.sel), a.tabs.len()), (Some(1), 1), "{:?}", a.status);
        press(&mut a, "Checkout");
        key(&mut a, KeyCode::Enter);
        assert!(a.tabpick.is_none() && a.cmdline.is_none(), "{:?}", a.status);
        assert_eq!((a.tabs.len(), a.doc.metadata.view, a.tab_name()), (2, View::Frame, "Checkout"));
    }

    /// `cargo test eyeball_the_new_tab_question -- --ignored --nocapture`: the tiles, as text.
    #[test]
    #[ignore]
    fn eyeball_the_new_tab_question() {
        let mut a = app();
        a.on_key(Stroke::ctrl('t').event());
        press(&mut a, "j");
        let out: Vec<char> = drawn(&mut a).chars().collect();
        for row in out.chunks(140) {
            let row: String = row.iter().collect();
            if !row.trim().is_empty() {
                eprintln!("{}", row.trim_end());
            }
        }
    }

    #[test]
    fn a_render_is_saved_under_shapes_in_the_home_folder_by_the_workbench_s_name_unless_told_otherwise() {
        let mut a = app();
        let wb = in_bench(&mut a, "renders");
        key(&mut a, KeyCode::Esc);
        a.user_home = Some(wb.root.join("home"));
        let renders = wb.root.join("home").join("shapes").join(wb.root.file_name().unwrap());
        assert_eq!(a.renders_folder(), renders);
        two(&mut a);
        // The export dialog starts there, and the folder is made when the file is written.
        a.run_excmd("export".into());
        let file = a.export.as_ref().expect("the dialog").file.clone();
        assert_eq!(file.parent(), Some(renders.as_path()), "{file:?}");
        assert!(!renders.exists(), "nothing is made by asking");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.starts_with("exported")), "{:?}", a.status);
        assert!(file.is_file(), "written where it said");
        // A path that is typed is where it goes, and no folder is made for it.
        a.run_excmd(format!("export {}", wb.root.join("nowhere").join("x.svg").display()));
        assert!(matches!(&a.status, Some((_, Tone::Bad))) && !wb.root.join("nowhere").exists(), "{:?}", a.status);
        // With no workbench it is ~/shapes itself; with no home, beside the work as before.
        assert_eq!(App::renders_under(Some("/home/me".into()), None), Some("/home/me/shapes".into()));
        assert_eq!(App::renders_under(Some("/home/me".into()), Some(Path::new("/team/architecture"))), Some("/home/me/shapes/architecture".into()));
        assert_eq!(App::renders_under(None, Some(Path::new("/team/architecture"))), None);
    }

    #[test]
    fn the_planes_of_some_layers_are_named_by_layer_and_a_name_that_is_no_layer_is_refused() {
        let mut a = App::new();
        a.loading = false;
        a.tabs[0] = TabSlot::of(crate::ontology::idiom::build(crate::ontology::idiom::find("stack").unwrap()));
        a.unpark();
        // Drawn, of two layers with one between them left out: the two planes, and what
        // joins them through the third.
        let p = a.planes_picture_of(&[Layer::Ontology, Layer::Data]).expect("an architecture tab has planes");
        let words: Vec<&str> = p.items.iter().filter_map(|i| match i { crate::export::Item::Text { text, .. } => Some(text.as_str()), _ => None }).collect();
        assert!(words.contains(&"ontology") && words.contains(&"data") && !words.contains(&"infrastructure"), "{words:?}");
        assert!(words.iter().any(|w| w.ends_with("linked through infrastructure")), "{words:?}");
        let whole = a.planes_picture_of(&[]).unwrap();
        assert!(whole.height > p.height, "all five stand taller than two");
        // Named with a file, they are written there — an export to keep — in the format its
        // ending asks for, and not opened.
        let out = std::env::temp_dir().join(format!("shapes-some-planes-{}.svg", std::process::id()));
        a.run_excmd(format!("planes onto data {}", out.display()));
        let svg = std::fs::read_to_string(&out).expect("written where it was asked for");
        assert!(svg.contains("linked through infrastructure") && svg.contains("<svg"), "the two planes and what joins them, as an svg");
        std::fs::remove_file(&out).ok();
        // A word that is no layer is refused, with the layers there are — and nothing is rendered.
        a.run_excmd("planes ontology clouds".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("\"clouds\" is not a layer") && m.contains("infrastructure")), "{:?}", a.status);
    }

    #[test]
    fn a_right_click_is_gated_by_the_command_table_as_the_a_key_is() {
        let mut a = app();
        two(&mut a);
        key(&mut a, KeyCode::Enter);
        assert!(a.holding.is_some());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 60, 16);
        // The menu opens on the first thing that can be done, which is not adding: chosen
        // all the same, it says why not.
        assert!(!a.ctx.as_ref().unwrap().entries[0].avail.ok());
        a.run_ctx(0);
        assert!(a.palette.is_none(), "refused where `a` is refused");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("put the relation down first")), "with the same reason: {:?}", a.status);
        key(&mut a, KeyCode::Esc);
        // Off the diagram — on the header — it is not a place to add anything.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 60, 0);
        assert!(a.palette.is_none());
        // And a place chosen by a click is for the palette that click opened, nothing after.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 70, 18);
        key(&mut a, KeyCode::Esc);
        assert!(a.palette.is_none());
        a.run_excmd("add topic".into());
        key(&mut a, KeyCode::Esc);
        let e = a.doc.elements.last().unwrap();
        assert_ne!((e.x + e.w / 2.0, (e.y + e.h / 2.0).floor()), (a.camera.0 + 70.0, a.camera.1 + 17.0), "a later :add goes where it always did");
    }

    #[test]
    fn a_left_click_stands_on_the_shape_under_it_and_the_wheel_moves_the_view() {
        let mut a = app();
        let (x, y) = two(&mut a);
        // `y` is at (30, 2), sixteen by five; the view starts a row below the header.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 36, 6);
        assert_eq!(a.cursor, Some(y));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 70, 19);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 70, 19);
        assert_eq!(a.cursor, None, "a click on the empty canvas takes the cursor off everything");
        press(&mut a, "l");
        assert_eq!(a.cursor, Some(y), "and a key puts it back where it was");
        // A shape inside a box is the shape, not the box around it.
        a.selection = vec![x, y];
        press(&mut a, "v");
        a.selection = vec![x, y];
        press(&mut a, "g");
        key(&mut a, KeyCode::Esc);
        let g = a.cursor.unwrap();
        assert!(a.doc.element(g).unwrap().kind.is_composite());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 6, 6);
        assert_eq!(a.cursor, Some(x));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 24, 6);
        assert_eq!(a.cursor, Some(g), "between them, only the box is under the pointer");
        press(&mut a, "");
        a.on_key(Stroke::ctrl('o').event());
        assert_eq!(a.cursor, Some(x), "a click is a jump, so ^o goes back");
        // The wheel — two fingers on a trackpad — moves the view: a row a notch, two
        // columns across, and with shift the up-and-down wheel goes across.
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 24, 6);
        let before = a.camera;
        for (kind, by) in [(MouseEventKind::ScrollDown, (0.0, 1.0)), (MouseEventKind::ScrollUp, (0.0, -1.0)), (MouseEventKind::ScrollLeft, (-2.0, 0.0)), (MouseEventKind::ScrollRight, (2.0, 0.0))] {
            a.camera = before;
            mouse(&mut a, kind, 10, 10);
            assert_eq!(a.camera, (before.0 + by.0, before.1 + by.1), "{kind:?}");
        }
        a.camera = before;
        a.on_mouse(MouseEvent { kind: MouseEventKind::ScrollDown, column: 10, row: 10, modifiers: KeyModifiers::SHIFT });
        assert_eq!(a.camera, (before.0 + 2.0, before.1), "shift: across");
        // With the button down the view stays: what is in hand stays under the pointer.
        a.camera = before;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 6, 6);
        mouse(&mut a, MouseEventKind::ScrollDown, 10, 10);
        assert_eq!(a.camera, before);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 6, 6);
        a.set_cursor(x);
        // While something else has the keyboard, the mouse is not the diagram's either.
        a.run_excmd("add".into());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 36, 6);
        mouse(&mut a, MouseEventKind::ScrollDown, 10, 11);
        assert_eq!((a.cursor, a.camera), (Some(x), before));
    }

    /// Draw the app once, so that whatever is on screen knows where it was drawn.
    fn shown(a: &mut App) {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
    }

    fn click(a: &mut App, col: u16, row: u16) {
        mouse(a, MouseEventKind::Down(MouseButton::Left), col, row);
        mouse(a, MouseEventKind::Up(MouseButton::Left), col, row);
    }

    #[test]
    fn a_double_click_on_a_kind_submits_the_new_diagram_form_once_it_has_a_name() {
        let mut a = App::new();
        press(&mut a, " ");
        let dir = std::env::temp_dir();
        a.start.as_mut().unwrap().folder.dir = dir.clone();
        shown(&mut a);
        let kinds: Vec<_> = a.start.as_ref().unwrap().drawn.borrow().iter().filter(|(_, h)| matches!(h, start::Hit::Kind(_))).copied().collect();
        assert_eq!(kinds.len(), 3, "all three kinds are on screen");
        let (freeform, _) = kinds[2];
        // No name yet: the double click is the submit, and the submit says what is missing.
        click(&mut a, freeform.x + 3, freeform.y + 2);
        assert_eq!(a.start.as_ref().map(|s| s.kind), Some(2), "one click picks the kind");
        click(&mut a, freeform.x + 3, freeform.y + 2);
        assert!(a.start.as_ref().is_some_and(|s| s.error.as_deref().is_some_and(|e| e.contains("file name"))), "still up, asking for a name");
        // With a name, it is the form's submit.
        key(&mut a, KeyCode::BackTab);
        for c in "shapes-dblclick".chars() {
            a.start.as_mut().unwrap().name.push(c);
        }
        a.last_click = None;
        let (architecture, _) = kinds[0];
        click(&mut a, architecture.x + 3, architecture.y + 2);
        assert!(a.start.is_some(), "a single click only picks");
        click(&mut a, architecture.x + 3, architecture.y + 2);
        assert!(a.start.is_none(), "the second submits");
        assert_eq!(a.path, Some(dir.join("shapes-dblclick.json")));
        assert_eq!(a.layers().0, View::FIVE, "of the kind double-clicked");
    }

    /// The frame, drawn: for reading back what colour a cell came out.
    fn frame(a: &mut App) -> ratatui::buffer::Buffer {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        term.backend().buffer().clone()
    }

    #[test]
    fn a_row_under_the_pointer_in_the_palette_is_tinted_and_the_picked_row_keeps_its_accent() {
        let mut a = app();
        a.run_excmd("add".into());
        shown(&mut a);
        let rows = a.palette.as_ref().unwrap().drawn.borrow().clone();
        let (picked, _) = *rows.iter().find(|(_, i)| *i == a.palette.as_ref().unwrap().sel).unwrap();
        let (other, entry) = *rows.iter().find(|(_, i)| *i != a.palette.as_ref().unwrap().sel).unwrap();
        // Nothing is tinted until the pointer is somewhere.
        let before = frame(&mut a);
        assert!(before.content.iter().all(|c| c.bg != theme::t().hover), "no pointer, no tint");
        mouse(&mut a, MouseEventKind::Moved, other.x + 4, other.y);
        let buf = frame(&mut a);
        assert!((other.x..other.right()).all(|x| buf[(x, other.y)].bg == theme::t().hover), "the whole row under the pointer is tinted");
        assert_eq!(buf.content.iter().filter(|c| c.bg == theme::t().hover).count(), other.width as usize, "and nothing else is");
        assert_ne!(a.palette.as_ref().unwrap().sel, entry, "resting on a row does not pick it: the pick is the keyboard's, or a click's");
        // On the picked row the accent stays: the pointer never paints over the pick.
        mouse(&mut a, MouseEventKind::Moved, picked.x + 2, picked.y);
        let buf = frame(&mut a);
        assert_eq!(buf[(picked.x + 2, picked.y)].bg, before[(picked.x + 2, picked.y)].bg);
        // Off every row — on the title — nothing is tinted again.
        mouse(&mut a, MouseEventKind::Moved, 0, 0);
        assert!(frame(&mut a).content.iter().all(|c| c.bg != theme::t().hover));
    }

    #[test]
    fn every_dialog_that_takes_a_click_tints_what_the_pointer_is_on() {
        // The properties: a tab and a field alike.
        let mut a = app();
        two(&mut a);
        press(&mut a, "c");
        shown(&mut a);
        let hits = a.sheet.as_ref().expect("c opens the properties").drawn.borrow().clone();
        assert!(hits.iter().any(|(_, h)| matches!(h, sheet::Hit::Tab(_))) && hits.iter().any(|(_, h)| matches!(h, sheet::Hit::Field(_))));
        let mut tinted = 0;
        for (rect, _) in &hits {
            mouse(&mut a, MouseEventKind::Moved, rect.x + 1, rect.y);
            assert_eq!(a.pointed(), Some(*rect), "what the pointer is on is what a click there would take");
            let buf = frame(&mut a);
            tinted += usize::from((rect.x..rect.right()).any(|x| buf[(x, rect.y)].bg == theme::t().hover));
        }
        // All of them but the tab that is showing and the field the keyboard is on, which keep their own.
        assert!(tinted >= hits.len() - 2, "{tinted} of {} tabs and fields were tinted", hits.len());
        // The start dialog: the two choices, the kinds, and — turned to `open` — the folder's rows.
        let mut a = App::new();
        press(&mut a, " ");
        a.start.as_mut().unwrap().folder.dir = std::env::temp_dir();
        shown(&mut a);
        let hits = a.start.as_ref().unwrap().drawn.borrow().clone();
        let (open, _) = *hits.iter().find(|(_, h)| *h == start::Hit::Choice(start::Choice::Open)).expect("open is a row");
        mouse(&mut a, MouseEventKind::Moved, open.x + 2, open.y);
        assert_eq!(frame(&mut a)[(open.x + 2, open.y)].bg, theme::t().hover, "the choice not taken is tinted under the pointer");
        let (kind, _) = *hits.iter().find(|(_, h)| *h == start::Hit::Kind(1)).unwrap();
        mouse(&mut a, MouseEventKind::Moved, kind.x + 1, kind.y + 1);
        assert_eq!(frame(&mut a)[(kind.x + 1, kind.bottom() - 1)].bg, theme::t().hover, "the picture not chosen, and its caption with it");
    }

    #[test]
    fn the_start_dialog_s_choices_and_its_folder_take_a_click_as_they_take_a_key() {
        let dir = std::env::temp_dir().join(format!("shapes-start-click-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        let mut a = App::new();
        press(&mut a, " ");
        // In the folder inside, so that one step up reads the folder made for this.
        a.start.as_mut().unwrap().folder.dir = dir.join("inner");
        shown(&mut a);
        let (open, _) = *a.start.as_ref().unwrap().drawn.borrow().iter().find(|(_, h)| *h == start::Hit::Choice(start::Choice::Open)).unwrap();
        click(&mut a, open.x + 2, open.y);
        assert_eq!(a.start.as_ref().map(|s| s.choice), Some(start::Choice::Open), "a click on open turns to it");
        // The folder is listed now, and its rows are there to click.
        key(&mut a, KeyCode::Tab);
        press(&mut a, "h");
        shown(&mut a);
        let st = a.start.as_ref().unwrap();
        assert_eq!(st.folder.dir, dir, "set up: standing in the folder made for this");
        let inner = st.folder.entries.iter().position(|e| e.name == "inner").expect("the folder inside is listed");
        let (row, _) = *st.drawn.borrow().iter().find(|(_, h)| *h == start::Hit::Entry(inner)).expect("and drawn");
        a.last_click = None;
        click(&mut a, row.x + 2, row.y);
        assert_eq!(a.start.as_ref().map(|s| (s.folder.sel, s.side)), Some((inner, start::Side::Right)), "one click stands on the row");
        click(&mut a, row.x + 2, row.y);
        assert_eq!(a.start.as_ref().map(|s| s.folder.dir.clone()), Some(dir.join("inner")), "a second goes into the folder, as enter does");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_palette_scrolls_with_the_wheel_picks_on_a_click_and_adds_on_a_double_click() {
        let mut a = app();
        a.run_excmd("add".into());
        shown(&mut a);
        assert_eq!(a.palette.as_ref().unwrap().sel, 0);
        // The wheel moves the list — which here fits, and has nowhere to go — and picks
        // nothing: the selection is where it was.
        mouse(&mut a, MouseEventKind::ScrollDown, 60, 20);
        mouse(&mut a, MouseEventKind::ScrollDown, 60, 20);
        mouse(&mut a, MouseEventKind::ScrollUp, 60, 20);
        assert_eq!(a.palette.as_ref().unwrap().sel, 0, "the wheel does not pick");
        key(&mut a, KeyCode::Down);
        assert_eq!(a.palette.as_ref().unwrap().sel, 1);
        assert_eq!(a.camera, (0.0, 0.0), "and the diagram behind stays where it is");
        // A click picks the row under it; where the rows are is what the draw last knew.
        shown(&mut a);
        let rows = a.palette.as_ref().unwrap().drawn.borrow().clone();
        let (at, entry) = *rows.iter().find(|(_, i)| a.palette.as_ref().unwrap().rows().get(*i) == Some(&Topic)).expect("topic is listed");
        click(&mut a, at.x + 4, at.y);
        assert_eq!(a.palette.as_ref().unwrap().sel, entry);
        assert!(a.doc.elements.is_empty(), "a single click adds nothing");
        click(&mut a, at.x + 4, at.y);
        assert!(a.palette.is_none(), "a double click is enter");
        assert_eq!(a.doc.elements.iter().map(|e| e.kind).collect::<Vec<_>>(), [Topic]);
        // A click beside the list — on the description, on a heading — is not a pick.
        key(&mut a, KeyCode::Esc);
        a.run_excmd("add".into());
        shown(&mut a);
        let strip = a.dialog_area.unwrap();
        click(&mut a, strip.x + 1, strip.y);
        assert_eq!(a.palette.as_ref().map(|p| p.sel), Some(0));
    }

    #[test]
    fn a_new_shape_asks_for_its_label_and_a_click_elsewhere_leaves_it_without_one() {
        let mut a = app();
        a.run_excmd("add service".into());
        let id = a.cursor.unwrap();
        assert!(a.insert.is_some(), "added, and asking for its label");
        press(&mut a, "Or");
        // A click on the shape itself is not a click away: the typing goes on.
        let (x, y) = (a.doc.element(id).unwrap().x as u16 + 3, a.doc.element(id).unwrap().y as u16 + 1 + 2);
        click(&mut a, x, y);
        assert!(a.insert.is_some());
        key(&mut a, KeyCode::Backspace);
        key(&mut a, KeyCode::Backspace);
        // A click off it is done with the label — none, here — and the shape stays.
        a.last_click = None;
        click(&mut a, 70, 20);
        assert!(a.insert.is_none(), "no longer asking");
        assert_eq!(a.doc.element(id).map(|e| e.label.as_str()), Some(""), "added, unnamed");
        assert_eq!(a.cursor, None, "and, the click being on the empty canvas, no longer selected");
        // And a click off it onto another shape finishes the label and stands on that one.
        let (other, _) = two(&mut a);
        a.set_cursor(id);
        press(&mut a, "t");
        press(&mut a, "Orders");
        click(&mut a, 6, 5);
        assert_eq!(a.doc.element(id).map(|e| e.label.as_str()), Some("Orders"), "what was typed is kept");
        assert_eq!(a.cursor, Some(other));
    }

    #[test]
    fn a_double_click_on_a_shape_types_its_label() {
        let mut a = app();
        let (x, y) = two(&mut a);
        click(&mut a, 36, 5);
        assert!(a.insert.is_none() && a.cursor == Some(y), "one click stands on it");
        click(&mut a, 36, 5);
        assert!(matches!(a.insert.as_ref().map(|i| (i.target, i.buf.as_str())), Some((Target::Element(id), "Contacts API")) if id == y), "the second types its label, starting from what it says");
        press(&mut a, " v2");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.element(y).unwrap().label, "Contacts API v2");
        // Two clicks on two different shapes are two clicks.
        a.last_click = None;
        click(&mut a, 6, 5);
        click(&mut a, 36, 5);
        assert!(a.insert.is_none());
        assert_eq!(a.cursor, Some(y));
        let _ = x;
    }

    #[test]
    fn a_double_click_on_a_line_s_node_types_that_node_s_label() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        let marks = a.doc.node_marks(a.doc.relation(r).unwrap()).unwrap();
        for (node, at) in marks {
            a.last_click = None;
            let (c, row) = cell(&a, (at.0.round(), at.1.round()));
            click(&mut a, c, row);
            assert!(a.insert.is_none() && a.focused_relation() == Some(r), "one click stands on the line");
            click(&mut a, c, row);
            assert_eq!(a.insert.as_ref().map(|i| i.target), Some(Target::Relation(r, node)), "the second types on the node clicked");
            assert!(a.drag.is_none(), "and holds nothing to drag");
            press(&mut a, node.name());
            key(&mut a, KeyCode::Enter);
            assert_eq!(a.doc.relation(r).unwrap().label_at(node), Some(node.name()));
        }
        // A click off the line while typing keeps what was typed, and then is a click:
        // here on the other shape, which the cursor goes to.
        a.last_click = None;
        let (c, row) = cell(&a, (marks[1].1.0.round(), marks[1].1.1.round()));
        click(&mut a, c, row);
        click(&mut a, c, row);
        press(&mut a, " more");
        click(&mut a, c, row);
        assert!(a.insert.is_some(), "a click on the line itself is not a click off it");
        click(&mut a, 36, 5);
        assert!(a.insert.is_none());
        assert!(a.doc.relation(r).unwrap().label_at(LinkNode::Centre).unwrap().ends_with(" more"), "what was typed is kept");
        assert_eq!(a.cursor, Some(y));
        press(&mut a, "u");
        assert!(!a.doc.relation(r).unwrap().label_at(LinkNode::Centre).unwrap().ends_with(" more"), "and is one undo step");
        // What is there already is what the typing starts from.
        a.last_click = None;
        let (c, row) = cell(&a, (marks[1].1.0.round(), marks[1].1.1.round()));
        click(&mut a, c, row);
        click(&mut a, c, row);
        assert_eq!(a.insert.as_ref().map(|i| i.buf.as_str()), Some(LinkNode::Centre.name()));
    }

    #[test]
    fn a_label_the_app_placed_is_dragged_from_where_it_stands_and_not_from_half_way() {
        // Three links into one gateway along a rail: half way along each is on the rail,
        // so the app slides each label to a stretch of its own.
        let mut a = app();
        a.run_excmd("tabnew architecture".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("view infrastructure".into());
        let gw = a.doc.add(Gateway, "gw", 100.0, 20.0);
        let mut lines = Vec::new();
        for (x, bend) in [(10.0, 18.0), (40.0, 48.0), (70.0, 78.0)] {
            let n = a.doc.add(Node, "n", x, 0.0);
            let id = a.doc.connect(RelationKind::NetworkLink, gw, n).unwrap();
            let r = a.doc.relation_mut(id).unwrap();
            r.bends = vec![(108.0, 12.0), (bend, 12.0)];
            r.facts.insert("medium".into(), "service insertion".into());
            lines.push(id);
        }
        let r = lines[0];
        let was = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap();
        let half_way = crate::shapes::along(&a.doc.route(a.doc.relation(r).unwrap()).unwrap(), 0.5);
        assert_ne!(was, half_way, "the app moved it off the rail's shared stretch");
        let words = canvas::line_label_at(was, 17.0);
        let from = ((words.0 + 8.0).round(), words.1.round());
        drag(&mut a, from, (from.0 + 3.0, from.1 - 2.0));
        assert_eq!(a.target(), Some(Target::Relation(r, LinkNode::Centre)));
        let now = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap();
        assert!((now.0 - (was.0 + 3.0)).abs() < 1e-9 && (now.1 - (was.1 - 2.0)).abs() < 1e-9, "it went with the pointer from where it stood: {was:?} → {now:?}");
        // And it is the user's now: the app does not place it again.
        assert!(a.doc.relation(r).unwrap().label_at.is_some());
        press(&mut a, "u");
        assert_eq!(a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap(), was, "the drag is one undo step");
        assert_eq!(a.doc.relation(r).unwrap().label_at, None);
    }

    #[test]
    fn a_line_s_label_is_dragged_by_its_words_and_the_line_stays_where_it_is() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        a.doc.relation_mut(r).unwrap().set_label_at(LinkNode::Head, "reads");
        let route = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        let was = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Head).unwrap();
        // The words sit a row above their point on the line; take them by their middle.
        let words = canvas::line_label_at(was, 5.0);
        let from = ((words.0 + 2.0).round(), words.1.round());
        drag(&mut a, from, (from.0 + 6.0, from.1 + 9.0));
        assert_eq!(a.target(), Some(Target::Relation(r, LinkNode::Head)), "standing on the line, at the node whose label it is");
        assert_eq!(a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Head).unwrap(), (was.0 + 6.0, was.1 + 9.0), "the label went with the pointer");
        assert_eq!(a.doc.route(a.doc.relation(r).unwrap()).unwrap(), route, "and the line did not bend");
        // Where it is now is where it is taken hold of next — well off the line.
        let from = (from.0 + 6.0, from.1 + 9.0);
        drag(&mut a, from, (from.0 - 2.0, from.1));
        assert_eq!(a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Head).unwrap(), (was.0 + 4.0, was.1 + 9.0));
        press(&mut a, "uu");
        assert_eq!(a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Head).unwrap(), was, "each drag is one undo step");
        // A locked line's label stays put, and says why.
        a.doc.relation_mut(r).unwrap().locked = true;
        let from = ((words.0 + 2.0).round(), words.1.round());
        drag(&mut a, from, (from.0 + 3.0, from.1));
        assert_eq!(a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Head).unwrap(), was);
    }

    #[test]
    fn b_bends_a_line_and_hjkl_drag_the_bend() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.focused_relation(), Some(r));
        let straight = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        assert_eq!(straight.len(), 2, "end to end");
        press(&mut a, "b");
        assert_eq!(a.whereami().mode, Mode::Bend);
        assert_eq!(a.doc.relation(r).unwrap().bends.len(), 1, "a break, where the cursor was on the line");
        let was = a.doc.relation(r).unwrap().bends[0];
        press(&mut a, "jjj");
        press(&mut a, "L");
        assert_eq!(a.doc.relation(r).unwrap().bends[0], (was.0 + BIG_STEP, was.1 + 3.0), "hjkl a cell, HJKL four");
        let route = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        assert_eq!((route.len(), route[1]), (3, (was.0 + BIG_STEP, was.1 + 3.0)), "the line now runs through it");
        // The ends leave their shapes toward the bend, not toward each other.
        assert_ne!(route[0], straight[0]);
        // b again: another, half way on to the head; tab walks them; x takes one out.
        press(&mut a, "b");
        assert_eq!((a.doc.relation(r).unwrap().bends.len(), a.bending), (2, Some(1)));
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.bending, Some(0), "round to the first");
        press(&mut a, "x");
        assert_eq!((a.doc.relation(r).unwrap().bends.len(), a.bending), (1, Some(0)));
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.whereami().mode, Mode::Normal);
        assert_eq!(a.focused_relation(), Some(r), "still on the line");
        // b on a line that has a bend picks that one up rather than adding another.
        press(&mut a, "b");
        assert_eq!((a.doc.relation(r).unwrap().bends.len(), a.bending), (1, Some(0)));
        press(&mut a, "0");
        assert!(a.doc.relation(r).unwrap().bends.is_empty(), "0 straightens");
        assert_eq!(a.whereami().mode, Mode::Normal);
        assert_eq!(a.doc.route(a.doc.relation(r).unwrap()).unwrap(), straight);
        press(&mut a, "u");
        assert_eq!(a.doc.relation(r).unwrap().bends.len(), 1, "each change is an undo step");
    }

    #[test]
    fn a_leg_dragged_beside_a_shape_takes_the_line_s_end_along_the_shape_s_edge() {
        let mut a = app();
        let (x, y) = two(&mut a);
        // `x` is at (2, 2), sixteen by five; `y` goes well to the right and down.
        let e = a.doc.element_mut(y).unwrap();
        (e.x, e.y) = (70.0, 14.0);
        let r = a.doc.connect(RelationKind::Link, x, y).unwrap();
        form::apply(&mut a.doc, Target::Relation(r, LinkNode::Centre), "route", "orthogonal").unwrap();
        // Held at the middle of each facing side, as a line pulled between two points is.
        let rel = a.doc.relation_mut(r).unwrap();
        (rel.from_port, rel.to_port) = (Some(Port::Handle(3)), Some(Port::Handle(7)));
        let (tail, _) = a.doc.end_points(a.doc.relation(r).unwrap()).unwrap();
        assert_eq!(tail, (18.0, 4.5), "the middle of x's right-hand side");
        // The first leg, pressed a little out from x and pulled down a row and up one: the
        // tail lets go of its port and leaves x level with the leg, each time.
        let (col, row) = (24, tail.1.floor() as u16 + 2);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col, row);
        assert!(matches!(a.drag, Some(Drag::Line { .. })), "{:?}", a.drag);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), col, row + 2);
        let rel = a.doc.relation(r).unwrap();
        assert_eq!((rel.from_port, rel.to_port), (None, Some(Port::Handle(7))), "the end beside the leg in hand is let go; the far one is held");
        let (tail, head) = a.doc.end_points(rel).unwrap();
        assert_eq!(tail, (18.0, rel.bends[0].1), "out of the same side, level with the leg");
        assert_eq!(head, a.doc.element(y).unwrap().handles()[7]);
        let route = a.doc.route(rel).unwrap();
        assert_eq!(route[0].1, route[1].1, "straight out of the shape: no jog to reach the leg");
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), col, row - 1);
        let rel = a.doc.relation(r).unwrap();
        assert_eq!(a.doc.end_points(rel).unwrap().0, (18.0, rel.bends[0].1), "and it slides along the edge as the leg is dragged");
        // Pulled past the shape's corner, it leaves from the corner's side as a line does.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), col, row + 12);
        let rel = a.doc.relation(r).unwrap();
        let (tail, _) = a.doc.end_points(rel).unwrap();
        assert!(tail.1 <= a.doc.element(x).unwrap().bottom() && tail.0 <= 18.0, "still on the shape: {tail:?}");
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), col, row + 12);
        // The whole of it — the bend made, the end let go — is one undo step.
        press(&mut a, "u");
        let rel = a.doc.relation(r).unwrap();
        assert_eq!((rel.from_port, rel.bends.len()), (Some(Port::Handle(3)), 0));
    }

    #[test]
    fn a_bend_is_marked_on_the_line_and_moves_with_it_when_both_ends_move() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        press(&mut a, "bjjj");
        let bend = a.doc.relation(r).unwrap().bends[0];
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let cell = &term.backend().buffer()[(bend.0 as u16, bend.1 as u16 + 2)];
        assert_eq!((cell.symbol(), cell.fg), ("●", theme::t().yellow), "the bend in hand, solid, where it is");
        key(&mut a, KeyCode::Esc);
        term.draw(|f| a.draw(f)).unwrap();
        assert_eq!(term.backend().buffer()[(bend.0 as u16, bend.1 as u16 + 2)].symbol(), "○", "let go, a ring — while the cursor is on the line");
        key(&mut a, KeyCode::Esc);
        // One end moved: the bend is a place on the page, and stays.
        press(&mut a, "J");
        assert_eq!(a.doc.relation(r).unwrap().bends[0], bend);
        // Both moved together: it goes with them.
        press(&mut a, "v");
        a.selection = vec![x, y];
        press(&mut a, "JJ");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.relation(r).unwrap().bends[0], (bend.0, bend.1 + 2.0));
        // Reversed, the bends turn round with the ends; arranged, the line starts again.
        a.doc.relation_mut(r).unwrap().bends.push((90.0, 9.0));
        form::apply(&mut a.doc, Target::Relation(r, LinkNode::Centre), "reverse", "").unwrap();
        assert_eq!(a.doc.relation(r).unwrap().bends[0], (90.0, 9.0));
        let json = serde_json::to_string(&a.doc).unwrap();
        assert!(json.contains("\"bends\":[[90.0,9.0],"), "{json}");
        assert_eq!(serde_json::from_str::<crate::model::Document>(&json).unwrap(), a.doc);
        a.run_excmd("layout".into());
        assert!(a.doc.relation(r).unwrap().bends.is_empty());
        assert!(!serde_json::to_string(&a.doc).unwrap().contains("bends"), "nothing written for a line with none");
    }

    #[test]
    fn s_turns_a_line_straight_orthogonal_curved_and_round_again() {
        use crate::ontology::Route;
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().y = 20.0;
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        let route = |a: &App| a.doc.relation(r).unwrap().notation().route;
        assert_eq!(route(&a), Route::Straight);
        press(&mut a, "s");
        assert_eq!(route(&a), Route::Orthogonal);
        assert!(matches!(&a.status, Some((m, _)) if m.starts_with("orthogonal")), "{:?}", a.status);
        assert_eq!(a.doc.route(a.doc.relation(r).unwrap()).unwrap().len(), 4, "three legs at right angles");
        press(&mut a, "s");
        assert_eq!(route(&a), Route::Curved);
        press(&mut a, "s");
        assert_eq!(route(&a), Route::Straight);
        press(&mut a, "uuu");
        assert_eq!(a.doc.relation(r).unwrap().style, None, "three undo steps back to the kind's own look");
        // Off a line, the table says where the key belongs.
        key(&mut a, KeyCode::Esc);
        let s = keymap::COMMANDS.iter().find(|c| c.keys == "s").unwrap();
        assert!(matches!((s.avail)(&a.whereami()), keymap::Avail::No(_)));
    }

    /// The screen cell a place on the diagram is drawn at.
    fn cell(a: &App, at: (f64, f64)) -> (u16, u16) {
        ((at.0 - a.camera.0) as u16 + a.view_origin.0, (at.1 - a.camera.1) as u16 + a.view_origin.1)
    }

    /// Press the left button at one place on the diagram, drag to another, let go.
    fn drag(a: &mut App, from: (f64, f64), to: (f64, f64)) {
        let (c, r) = cell(a, from);
        mouse(a, MouseEventKind::Down(MouseButton::Left), c, r);
        let (c, r) = cell(a, to);
        mouse(a, MouseEventKind::Drag(MouseButton::Left), c, r);
        mouse(a, MouseEventKind::Up(MouseButton::Left), c, r);
        a.last_click = None;
    }

    /// Two services with a line between them, in a network that is in a larger network.
    fn nested(a: &mut App) -> (ElementId, ElementId, ElementId, ElementId, RelationId) {
        let (x, y) = (a.doc.add(Node, "web", 20.0, 12.0), a.doc.add(Node, "db", 60.0, 12.0));
        let r = a.doc.connect(RelationKind::Link, x, y).unwrap();
        // The inner one first, so that the outer is drawn after it and over it.
        let (inner, outer) = (a.doc.add(Network, "subnet", 14.0, 8.0), a.doc.add(Network, "vpc", 6.0, 4.0));
        for (id, w, h) in [(inner, 70.0, 14.0), (outer, 100.0, 30.0)] {
            let e = a.doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        }
        a.camera = (0.0, 0.0);
        a.set_cursor(x);
        (x, y, inner, outer, r)
    }

    #[test]
    fn a_click_on_a_line_inside_a_grouping_is_on_the_line_and_of_two_groupings_the_inner_is_meant() {
        let mut a = app();
        let (x, y, inner, outer, r) = nested(&mut a);
        let route = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        let on_line = ((route[0].0 + route[route.len() - 1].0) / 2.0, route[0].1);
        assert_eq!(a.element_at(on_line), Some(inner), "the grouping is under the line there");
        let (c, row) = cell(&a, on_line);
        click(&mut a, c, row);
        assert_eq!(a.focused_relation(), Some(r), "and the click is the line's");
        // The same with the right button: the line's menu, not the network's.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), c, row);
        assert_eq!(a.ctx.as_ref().expect("a menu").title, RelationKind::Link.name());
        key(&mut a, KeyCode::Esc);
        // Off the line, inside both: the smaller, though the larger was drawn after it.
        let (c, row) = cell(&a, (40.0, 19.0));
        click(&mut a, c, row);
        assert_eq!((a.cursor, a.focused_relation()), (Some(inner), None));
        let (c, row) = cell(&a, (9.0, 12.0));
        click(&mut a, c, row);
        assert_eq!(a.cursor, Some(outer));
        let _ = (x, y);
    }

    #[test]
    fn the_diagram_zooms_out_in_steps_about_the_pointer_and_is_walked_not_edited_there() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y, inner, _, r) = nested(&mut a);
        let ctrl_wheel = |a: &mut App, kind, at: (u16, u16)| a.on_mouse(MouseEvent { kind, column: at.0, row: at.1, modifiers: KeyModifiers::CONTROL });
        // Ctrl+scroll down, the pointer over the first service: out a step, and the place
        // under the pointer is still under it.
        let over = a.doc.element(x).unwrap().center();
        let at = cell(&a, over);
        ctrl_wheel(&mut a, MouseEventKind::ScrollDown, at);
        assert_eq!(a.zoom, 2);
        let under = a.world_at(at.0, at.1).unwrap();
        assert!((under.0 - over.0).abs() <= 2.0 && (under.1 - over.1).abs() <= 2.0, "{under:?} is where {over:?} was");
        assert!(matches!(&a.status, Some((m, _)) if m.starts_with("50%")), "{:?}", a.status);
        ctrl_wheel(&mut a, MouseEventKind::ScrollDown, at);
        ctrl_wheel(&mut a, MouseEventKind::ScrollDown, at);
        assert_eq!(a.zoom, 4, "25% is as far out as it goes");
        // Drawn smaller: the names are there, the kinds and the line's label are not.
        a.doc.relation_mut(r).unwrap().label = Some("replicates".into());
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        let screen: String = (0..buf.area.height).map(|r| (0..buf.area.width).map(|c| buf[(c, r)].symbol().to_string()).collect::<String>() + "\n").collect();
        assert!(screen.contains("web") && screen.contains("subnet"), "{screen}");
        assert!(!screen.contains("replicates") && !screen.contains(" node "), "{screen}");
        assert!(screen.contains("25%"), "the footer says the size and what the mouse does at it: {screen}");
        // A click stands on what is under it; a drag on a shape moves the view, not the shape.
        let was = a.doc.clone();
        let on_y = a.doc.element(y).unwrap().center();
        let (c, row) = ((((on_y.0 - a.camera.0) / 4.0) as u16) + a.view_origin.0, (((on_y.1 - a.camera.1) / 4.0) as u16) + a.view_origin.1);
        click(&mut a, c, row);
        a.last_click = None;
        assert_eq!(a.cursor, Some(y));
        let camera = a.camera;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), c + 3, row + 1);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), c + 3, row + 1);
        a.last_click = None;
        assert_eq!(a.doc, was, "nothing of the diagram moved");
        assert_eq!(a.camera, (camera.0 - 12.0, camera.1 - 4.0), "the view did: four cells of the diagram to one of the screen");
        // The keys still do what they do, in the diagram's own cells.
        press(&mut a, "L");
        assert_eq!(a.doc.element(y).unwrap().x, on_y.0 - a.doc.element(y).unwrap().w / 2.0 + 1.0);
        press(&mut a, "u");
        // zi comes in a step; typing a label is done at 100%, with the shape in view.
        press(&mut a, "zi");
        assert_eq!(a.zoom, 2);
        press(&mut a, "t");
        assert_eq!((a.zoom, a.whereami().mode), (1, Mode::Insert));
        let e = a.doc.element(y).unwrap();
        assert!(a.camera.0 <= e.x && a.camera.1 <= e.y, "the shape being typed on is in view: {:?}", a.camera);
        key(&mut a, KeyCode::Esc);
        // A double click, zoomed out, is 100% there.
        press(&mut a, "zo");
        let at = cell(&a, (a.camera.0 + 20.0, a.camera.1 + 8.0));
        let there = a.world_at(10 + a.view_origin.0, 4 + a.view_origin.1).unwrap();
        let _ = at;
        let (c, row) = (10 + a.view_origin.0, 4 + a.view_origin.1);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), c, row);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(a.zoom, 1);
        assert_eq!(a.world_at(c, row), Some(there), "and the place clicked is still under the pointer");
        press(&mut a, "zi");
        assert!(matches!(&a.status, Some((m, _)) if m.starts_with("100%")), "{:?}", a.status);
        let _ = inner;
    }

    /// `cargo test eyeball_the_zoom -- --ignored --nocapture`: a diagram at 50% and 25%.
    #[test]
    #[ignore]
    fn eyeball_the_zoom() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        nested(&mut a);
        for _ in 0..2 {
            press(&mut a, "zo");
            let mut term = Terminal::new(TestBackend::new(110, 26)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            for r in 0..buf.area.height {
                println!("{}", (0..buf.area.width).map(|c| buf[(c, r)].symbol().to_string()).collect::<String>().trim_end());
            }
        }
    }

    #[test]
    fn a_grouping_is_dragged_by_its_name_and_a_drag_inside_it_moves_the_view() {
        let mut a = app();
        let (x, _, inner, outer, _) = nested(&mut a);
        let was = a.doc.clone();
        // Inside the outer one, on nothing: the view goes, the diagram stays as it is.
        drag(&mut a, (9.0, 12.0), (11.0, 14.0));
        assert_eq!(a.doc, was, "nothing moved");
        assert_eq!(a.camera, (-2.0, -2.0), "the view did, by as far as the pointer went");
        assert_eq!(a.cursor, Some(outer), "and the grouping pressed on is stood on");
        assert!(matches!(&a.status, Some((m, _)) if m.contains("by its name")), "{:?}", a.status);
        assert!(a.undo.is_empty());
        // A click there is a click on the grouping: the cursor stays on it.
        a.camera = (0.0, 0.0);
        let (c, row) = cell(&a, (9.0, 12.0));
        click(&mut a, c, row);
        assert_eq!(a.cursor, Some(outer));
        // By its name, it moves, and what is inside it with it.
        drag(&mut a, (10.0, 5.0), (13.0, 7.0));
        assert_eq!((a.doc.element(outer).unwrap().x, a.doc.element(outer).unwrap().y), (9.0, 6.0));
        assert_eq!((a.doc.element(inner).unwrap().x, a.doc.element(x).unwrap().x), (17.0, 23.0));
        assert_eq!(a.undo.len(), 1);
    }

    #[test]
    fn ctrl_drag_inside_a_grouping_boxes_what_it_holds_and_ctrl_click_there_picks_the_grouping() {
        let mut a = app();
        let (x, y, inner, outer, _) = nested(&mut a);
        let ctrl = |a: &mut App, kind, at: (f64, f64)| {
            let (column, row) = cell(a, at);
            a.on_mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::CONTROL });
        };
        // A box pulled round the first service, begun and ended inside the inner network.
        let e = a.doc.element(x).unwrap().clone();
        ctrl(&mut a, MouseEventKind::Down(MouseButton::Left), (e.x - 2.0, e.y - 1.0));
        ctrl(&mut a, MouseEventKind::Drag(MouseButton::Left), (e.right() + 2.0, e.bottom() + 1.0));
        ctrl(&mut a, MouseEventKind::Up(MouseButton::Left), (e.right() + 2.0, e.bottom() + 1.0));
        assert_eq!(a.selection, vec![x], "the shape in the box, and not the grouping the box was pulled in");
        // Pressed and let go in one place: the grouping there is picked.
        ctrl(&mut a, MouseEventKind::Down(MouseButton::Left), (9.0, 12.0));
        ctrl(&mut a, MouseEventKind::Up(MouseButton::Left), (9.0, 12.0));
        assert_eq!(a.selection, vec![x, outer]);
        let _ = (y, inner);
    }

    #[test]
    fn brackets_step_a_shape_through_the_drawing_order_and_g_takes_it_all_the_way() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Service, "Billing", 60.0, 2.0);
        let order = |a: &App| a.doc.elements.iter().map(|e| e.id).collect::<Vec<_>>();
        a.set_cursor(x);
        press(&mut a, "]");
        assert_eq!(order(&a), [y, x, z], "forward one");
        press(&mut a, "g]");
        assert_eq!(order(&a), [y, z, x], "to the front");
        let depth = a.undo.len();
        press(&mut a, "]");
        assert_eq!((order(&a), a.undo.len()), (vec![y, z, x], depth), "at the front already: nothing to undo");
        assert!(matches!(&a.status, Some((m, _)) if m.contains("at the front")), "{:?}", a.status);
        press(&mut a, "g[");
        assert_eq!(order(&a), [x, y, z], "to the back");
        // The front one is what a click takes where two overlap.
        a.doc.element_mut(y).unwrap().x = 4.0;
        a.camera = (0.0, 0.0);
        let over = (8.0, 4.0);
        assert_eq!(a.element_at(over), Some(y));
        press(&mut a, "g]");
        assert_eq!(a.element_at(over), Some(x));
        // A picked set steps together and keeps its own order; a step stays on its drawing layer.
        press(&mut a, "g[v");
        a.set_cursor(y);
        press(&mut a, " ]");
        key(&mut a, KeyCode::Esc);
        assert_eq!(order(&a), [z, x, y]);
        let notes = a.doc.add_layer("notes");
        a.doc.element_mut(y).unwrap().layer = notes;
        a.set_cursor(z);
        press(&mut a, "]]");
        assert_eq!(order(&a), [x, z, y], "past x, and not past y, which is on another drawing layer");
        // On a line there is no order to change, and the table says so.
        a.doc.connect(RelationKind::Request, x, z).unwrap();
        a.set_cursor(x);
        key(&mut a, KeyCode::Tab);
        let w = a.whereami();
        let cmd = keymap::COMMANDS.iter().find(|c| c.keys == "]").unwrap();
        assert!(!(cmd.avail)(&w).ok());
    }

    #[test]
    fn the_stack_lists_what_is_on_the_layer_front_first_and_orders_the_cursor_s_shape() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        a.set_cursor(x);
        a.run_excmd("stack".into());
        let rows = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            (0..buf.area.height).map(|r| (0..buf.area.width).map(|c| buf[(c, r)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>()
        };
        let at = |rows: &[String], what: &str| rows.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what:?} is not listed: {rows:#?}"));
        let shown = rows(&mut a);
        assert!(at(&shown, "Contacts API") < at(&shown, "CRM ←"), "the front shape first, the cursor's marked");
        assert!(at(&shown, "CRM → Contacts API") > at(&shown, "CRM ←"), "and the layer's lines after its shapes");
        // ] in the panel is ] in the diagram, on the cursor's shape.
        press(&mut a, "]");
        let shown = rows(&mut a);
        assert!(at(&shown, "CRM ←") < at(&shown, "api      Contacts API"), "{shown:#?}");
        press(&mut a, "g[");
        assert_eq!(a.doc.elements[0].id, x, "g then [ sends it to the back");
    }

    /// Whether every leg of a line runs straight across or straight up and down.
    fn square(route: &[(f64, f64)]) -> bool {
        route.windows(2).all(|w| w[0].0 == w[1].0 || w[0].1 == w[1].1)
    }

    /// Two shapes a long way apart, down and across, joined by a right-angled line.
    fn right_angled() -> (App, RelationId) {
        let mut a = app();
        let (x, y) = two(&mut a);
        let e = a.doc.element_mut(y).unwrap();
        (e.x, e.y) = (60.0, 16.0);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        key(&mut a, KeyCode::Tab);
        press(&mut a, "s");
        key(&mut a, KeyCode::Esc);
        a.camera = (0.0, 0.0);
        a.undo.clear();
        (a, r)
    }

    #[test]
    fn the_middle_leg_of_a_right_angled_line_is_dragged_across_and_the_angles_stay_square() {
        let (mut a, r) = right_angled();
        let route = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        assert!(route.len() == 4 && square(&route), "three legs at right angles: {route:?}");
        let mid = ((route[1].0 + route[2].0) / 2.0, (route[1].1 + route[2].1) / 2.0);
        drag(&mut a, mid, (mid.0 + 9.0, mid.1));
        let after = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        assert_eq!(after[1].0, mid.0 + 9.0, "the leg is where it was dragged to: {after:?}");
        assert!(after.len() == 4 && square(&after), "and still three legs, still square");
        assert_eq!((after[0], after[3]), (route[0], route[3]), "the ends have not moved");
        assert!(a.doc.relation(r).unwrap().bends.is_empty(), "no bend was needed: it is the line's own elbow");
        assert_eq!(a.focused_relation(), Some(r), "and the cursor is on the line");
        assert_eq!(a.undo.len(), 1, "the whole drag is one undo step");
        press(&mut a, "u");
        assert_eq!(a.doc.route(a.doc.relation(r).unwrap()).unwrap(), route);
    }

    #[test]
    fn dragging_a_line_anywhere_else_breaks_it_there_and_a_right_angled_one_stays_right_angled() {
        let (mut a, r) = right_angled();
        let route = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        // Take hold of the first leg, part of the way along, and pull it down.
        let at = (((route[0].0 + route[1].0) / 2.0).round(), route[0].1.round());
        drag(&mut a, at, (at.0, at.1 + 6.0));
        let rel = a.doc.relation(r).unwrap();
        assert_eq!(rel.bends, [(at.0, at.1 + 6.0)], "a bend, made where it was pressed and left where it was dragged");
        let after = a.doc.route(rel).unwrap();
        assert!(square(&after), "every leg still across or up and down: {after:?}");
        assert!(after.contains(&(at.0, at.1 + 6.0)), "and the line passes through the bend");
        assert_eq!(a.undo.len(), 1);
        // Take the bend itself and move it: it is the same bend, not another.
        drag(&mut a, (at.0, at.1 + 6.0), (at.0 + 5.0, at.1 + 8.0));
        assert_eq!(a.doc.relation(r).unwrap().bends, [(at.0 + 5.0, at.1 + 8.0)]);
        assert!(square(&a.doc.route(a.doc.relation(r).unwrap()).unwrap()));
        // A click on a line that goes nowhere only stands on it.
        let depth = a.undo.len();
        let p = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.focused_relation(), None);
        drag(&mut a, p[1], p[1]);
        assert_eq!((a.focused_relation(), a.undo.len(), a.doc.relation(r).unwrap().bends.len()), (Some(r), depth, 1));
        // A straight line dragged is led through the place it was dragged to, straight.
        press(&mut a, "ss");
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.doc.route(a.doc.relation(r).unwrap()).unwrap().len(), 3, "end, bend, end");
    }

    #[test]
    fn a_shape_is_dragged_with_the_mouse_and_takes_what_is_inside_it() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let from = (a.doc.element(y).unwrap().x + 4.0, a.doc.element(y).unwrap().y + 2.0);
        drag(&mut a, from, (from.0 + 10.0, from.1 + 4.0));
        let e = a.doc.element(y).unwrap();
        assert_eq!((e.x, e.y), (40.0, 6.0), "by as far as the pointer went");
        assert_eq!((a.cursor, a.undo.len()), (Some(y), 1), "stood on, and one undo step for the whole drag");
        press(&mut a, "u");
        assert_eq!(a.doc.element(y).unwrap().x, 30.0);
        // A click that does not move is a click: nothing to undo.
        drag(&mut a, from, from);
        assert!(a.undo.is_empty());
        // A box around things carries them.
        press(&mut a, "v");
        a.selection = vec![x, y];
        press(&mut a, "g");
        key(&mut a, KeyCode::Esc);
        let g = a.cursor.unwrap();
        let corner = (a.doc.element(g).unwrap().x, a.doc.element(g).unwrap().y);
        drag(&mut a, (corner.0 + 20.0, corner.1), (corner.0 + 20.0, corner.1 + 5.0));
        assert_eq!(a.doc.element(g).unwrap().y, corner.1 + 5.0);
        assert_eq!(a.doc.element(x).unwrap().y, 7.0, "what is inside goes with it");
        // A locked shape stays, and says why.
        a.doc.element_mut(g).unwrap().locked = true;
        drag(&mut a, (corner.0 + 20.0, corner.1 + 5.0), (corner.0 + 20.0, corner.1 + 9.0));
        assert_eq!(a.doc.element(g).unwrap().y, corner.1 + 5.0);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("locked")), "{:?}", a.status);
    }

    #[test]
    fn a_hovered_shape_wears_an_arrow_on_each_side_and_a_click_on_one_opens_a_connected_shape() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, _) = two(&mut a);
        let glyph = |a: &mut App, col: u16, row: u16| {
            let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            term.backend().buffer()[(col, row)].symbol().to_string()
        };
        assert_ne!(glyph(&mut a, 20, 6), "▶", "nothing, until the pointer is over it");
        // `x` is at (2, 2), sixteen by five: the pointer over it, two rows below the top — the header's.
        mouse(&mut a, MouseEventKind::Moved, 6, 6);
        assert_eq!(a.hover, Some(x));
        assert_eq!((glyph(&mut a, 20, 6), glyph(&mut a, 0, 6), glyph(&mut a, 10, 3), glyph(&mut a, 10, 10)), ("▶".into(), "◀".into(), "▲".into(), "▼".into()), "one off each side");
        // The arrows are outside the shape, so it stays hovered on the way to one.
        mouse(&mut a, MouseEventKind::Moved, 20, 6);
        assert_eq!(a.hover, Some(x));
        // A click on the right arrow: a new shape to the right, already related.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 20, 6);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 20, 6);
        let p = a.palette.as_ref().expect("the palette, to pick what kind of shape");
        assert!(matches!(p.purpose, palette::Purpose::Relate(Service)));
        assert_eq!(p.dir, Some(3), "opening to the right");
        press(&mut a, "topic");
        key(&mut a, KeyCode::Enter);
        let new = a.doc.elements.last().unwrap().clone();
        assert_eq!(new.kind, Topic);
        let r = a.doc.relations.iter().find(|r| r.from == x && r.to == new.id).expect("related from the shape hovered");
        assert_eq!((r.kind, r.from_port), (RelationKind::Publishes, Some(Port::Handle(3))), "out of its right side");
        assert!(a.doc.lint().is_empty());
        key(&mut a, KeyCode::Esc);
        // A key is the keyboard taking over: the arrows go until the pointer moves again.
        mouse(&mut a, MouseEventKind::Moved, 6, 6);
        assert!(a.hover.is_some());
        press(&mut a, "j");
        assert_eq!(a.hover, None);
        // Far from any shape, nothing is hovered; and a box around things never is.
        mouse(&mut a, MouseEventKind::Moved, 6, 6);
        mouse(&mut a, MouseEventKind::Moved, 90, 26);
        assert_eq!(a.hover, None);
        let g = a.doc.add(System, "", 60.0, 14.0);
        a.last_click = None;
        let (c, r) = cell(&a, (62.0, 14.0));
        mouse(&mut a, MouseEventKind::Moved, c, r);
        assert_eq!(a.hover, None, "it takes no lines, so it offers none: {g}");
    }

    #[test]
    fn an_arrow_dragged_to_another_shape_is_a_line_in_hand_that_joins_the_two() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().x = 60.0;
        mouse(&mut a, MouseEventKind::Moved, 6, 6);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 20, 6);
        // Pulled out over nothing: a relation in hand, drawn from the shape to the pointer.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 40, 13);
        assert_eq!((a.holding, a.cursor), (Some(x), Some(x)));
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let inked = |c: u16, r: u16| buf[(c, r)].fg == theme::t().yellow && buf[(c, r)].symbol() != " ";
        assert!((39..=41).any(|c| (12..=14).any(|r| inked(c, r))), "the end of the line is under the pointer");
        assert!((21..38).all(|c| (6..14).any(|r| inked(c, r))), "and the line leads back to the shape, with no gap in it");
        // Over the other shape, and let go: the same drop enter makes — which kind of line?
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 66, 6);
        assert_eq!(a.cursor, Some(y), "the line follows the pointer onto it");
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 66, 6);
        let p = a.relpick.as_ref().expect("dropped: the picker asks which kind");
        assert_eq!((p.from, p.to), (x, y));
        key(&mut a, KeyCode::Enter);
        assert!(a.holding.is_none());
        assert_eq!(a.doc.relations.iter().map(|r| (r.kind, r.from, r.to)).collect::<Vec<_>>(), [(RelationKind::Request, x, y)]);
        // Pulled out and let go over nothing: nothing is drawn, and nothing is left in hand.
        a.last_click = None;
        a.set_cursor(x);
        mouse(&mut a, MouseEventKind::Moved, 6, 6);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 20, 6);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 40, 21);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 40, 21);
        assert!(a.holding.is_none() && a.relpick.is_none() && a.palette.is_none());
        assert_eq!((a.doc.relations.len(), a.cursor), (1, Some(x)));
    }

    #[test]
    fn a_line_pulled_from_anywhere_on_an_outline_to_anywhere_on_another_is_attached_at_both() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().x = 60.0;
        let frame = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            term.backend().buffer().clone()
        };
        // `x` is at (2, 2), sixteen by five, under the header's two rows. Its outline is
        // marked under the pointer, wherever on it the pointer is — and nowhere else: not
        // inside the shape, which is what moves it, nor on a corner, which resizes it.
        let marks = |a: &mut App| frame(a).content.iter().filter(|c| c.symbol() == "×").count();
        assert_eq!(marks(&mut a), 0);
        for inside_or_corner in [(6, 6), (2, 4), (18, 9)] {
            mouse(&mut a, MouseEventKind::Moved, inside_or_corner.0, inside_or_corner.1);
            assert_eq!(marks(&mut a), 0, "{inside_or_corner:?}");
        }
        for at in [(5, 4), (10, 4), (18, 5), (18, 6), (13, 9), (2, 7)] {
            mouse(&mut a, MouseEventKind::Moved, at.0, at.1);
            let buf = frame(&mut a);
            assert_eq!((buf[at].symbol(), buf[at].fg, buf[at].bg), ("×", theme::t().aqua, theme::t().hover), "{at:?}");
            assert_eq!(marks(&mut a), 1, "only where the pointer is: {at:?}");
        }
        // Pressed and let go on it: a click on the shape, and nothing made.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 18, 6);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 18, 6);
        assert!(a.palette.is_none() && a.relpick.is_none() && a.holding.is_none() && a.doc.relations.is_empty());
        assert_eq!(a.cursor, Some(x));
        // Pulled from the middle of the right-hand side — the cell a line from the middle of
        // a side five high is drawn in: a line in hand, leaving from that point.
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 18, 7);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 40, 7);
        assert_eq!((a.holding, a.cursor), (Some(x), Some(x)));
        let buf = frame(&mut a);
        // Dashed, so not every cell of it is inked — but most are, and all on the one row.
        // On the row a line made at that point is drawn on: the middle of a side five high
        // is between two rows, and a line there is drawn on the lower.
        assert!((20..40).filter(|c| buf[(*c, 7)].fg == theme::t().yellow && buf[(*c, 7)].symbol() != " ").count() >= 12, "straight out of the point it was pulled from, to the pointer");
        assert_eq!(a.doc.element(x).unwrap().x, 2.0, "and the shape was not moved by it");
        // Over the other shape, where on its outline the line would land is marked.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 60, 7);
        assert_eq!(a.cursor, Some(y));
        let buf = frame(&mut a);
        assert_eq!((buf[(60, 7)].symbol(), buf[(60, 7)].bg), ("×", theme::t().hover), "under the pointer");
        assert_eq!(marks(&mut a), 1);
        // Dropped on it: the picker asks which kind, and the line is attached at both places.
        // The middle of a side is its handle, as a line opened out of that side has it.
        let shown = a.pulled_route().unwrap();
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 60, 7);
        assert!(a.relpick.is_some(), "the same drop enter makes");
        key(&mut a, KeyCode::Enter);
        let r = &a.doc.relations[0];
        assert_eq!(a.doc.route(r).unwrap(), shown, "what was in the hand is what was made");
        assert_eq!((r.from, r.to, r.from_port, r.to_port), (x, y, Some(Port::Handle(3)), Some(Port::Handle(7))), "right-hand point to left-hand point");
        // From anywhere else on the outline — three cells along the top — and dropped inside
        // the other shape: attached where it was pressed, and at the place on the other
        // outline nearest where it was let go, which is its top edge, under the pointer.
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 5, 4);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 66, 5);
        assert_eq!(frame(&mut a)[(66, 4)].symbol(), "×", "where it would land");
        let shown = a.pulled_route().unwrap();
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 66, 5);
        key(&mut a, KeyCode::Enter);
        let r = a.doc.relations[1].clone();
        assert_eq!(a.doc.route(&r).unwrap(), shown, "what was in the hand is what was made");
        assert_eq!((r.from_port, r.to_port), (Some(Port::At(0.188, 0.0)), Some(Port::At(0.375, 0.0))));
        let (tail, head) = a.doc.end_points(&r).unwrap();
        assert_eq!(((tail.0.floor(), tail.1), (head.0.floor(), head.1)), ((5.0, 2.0), (66.0, 2.0)), "in the cells pressed and dropped over");
        // The place is the shape's: it goes where the shape goes, and keeps its share of a
        // side that grows.
        let e = a.doc.element_mut(x).unwrap();
        (e.x, e.y, e.w) = (12.0, 5.0, 32.0);
        let (tail, _) = a.doc.end_points(&r).unwrap();
        assert_eq!(tail, (12.0 + 0.188 * 32.0, 5.0));
        let e = a.doc.element_mut(x).unwrap();
        (e.x, e.y, e.w) = (2.0, 2.0, 16.0);
        // Backed out of at the picker: nothing is made, and nothing is left for the next line.
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 10, 4);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 66, 5);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 66, 5);
        key(&mut a, KeyCode::Esc);
        assert_eq!((a.doc.relations.len(), a.pending_port, a.pending_ends), (2, None, None));
    }

    #[test]
    fn a_line_in_the_hand_is_the_line_it_would_be_leaving_and_arriving_squarely() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().x = 60.0;
        // `x` is at (2, 2) and `y` at (60, 2), each sixteen by five. Pulled from the middle
        // of `x`'s right side to the top of `y`: out of the side, up in the middle of the
        // gap, across above `y`, and down into its top — not along the top edge, and not
        // up into it from inside.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 18, 7);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 66, 5);
        let shown = a.pulled_route().unwrap();
        assert_eq!(shown, [(18.0, 4.5), (39.0, 4.5), (39.0, 0.0), (66.0, 0.0), (66.0, 2.0)]);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let inked = |c: u16, r: u16| buf[(c, r)].fg == theme::t().yellow && buf[(c, r)].symbol() != " ";
        // Dashed, so not every cell of it is inked — but most are. The middle of a side five
        // high is between two rows, and a line there is drawn on the lower.
        assert!((20..38).filter(|c| inked(*c, 7)).count() >= 10, "out of the side");
        assert!((3..7).filter(|r| inked(39, *r)).count() >= 3, "up, in the middle of the gap");
        assert!((41..65).filter(|c| inked(*c, 2)).count() >= 14, "across, above the other shape");
        // On the way there, over nothing, it is a line to the pointer: out of the side, and
        // one step down, half way across.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 40, 13);
        assert_eq!(a.pulled_route().unwrap(), [(18.0, 4.5), (29.0, 4.5), (29.0, 11.0), (40.0, 11.0)]);
        // Let go on the shape, it is made as it was shown, at right angles.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 66, 5);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 66, 5);
        key(&mut a, KeyCode::Enter);
        let r = &a.doc.relations[0];
        assert_eq!(r.notation().route, crate::ontology::Route::Orthogonal);
        assert_eq!(a.doc.route(r).unwrap(), shown, "what was in the hand is what was made");
        // And it stays square when the shapes are moved: the other way about, with `y` to
        // the left of `x`, it goes round to come down into the same place.
        a.doc.element_mut(y).unwrap().x = 2.0;
        a.doc.element_mut(x).unwrap().x = 60.0;
        let round = a.doc.route(&a.doc.relations[0]).unwrap();
        assert_eq!((round[0], round[1].1, round[round.len() - 2].0, round[round.len() - 1]), ((76.0, 4.5), 4.5, 8.0, (8.0, 2.0)));
        assert!(round[1].0 > 76.0 && round[round.len() - 2].1 < 2.0, "out of the right side first, and into the top from above: {round:?}");
    }

    #[test]
    fn the_relation_picker_takes_the_wheel_and_a_click_on_a_kind_draws_it() {
        let mut a = app();
        let (x, y) = two(&mut a);
        // A relation in hand, dropped: the picker.
        a.set_cursor(x);
        key(&mut a, KeyCode::Enter);
        a.set_cursor(y);
        key(&mut a, KeyCode::Enter);
        drawn(&mut a);
        let p = a.relpick.as_ref().expect("dropping asks which kind");
        let rows = p.drawn.borrow().clone();
        assert_eq!(rows.iter().map(|(_, i)| *i).collect::<Vec<_>>(), (0..p.rows.len()).collect::<Vec<_>>(), "every kind has a row, and no heading is one");
        // The wheel moves the list and picks nothing.
        mouse(&mut a, MouseEventKind::ScrollDown, 50, 10);
        mouse(&mut a, MouseEventKind::ScrollUp, 50, 10);
        assert_eq!(a.relpick.as_ref().unwrap().sel, 0);
        // The row under the pointer is tinted; a click inside the panel but on no row is nothing.
        let (second, which) = rows[1];
        mouse(&mut a, MouseEventKind::Moved, second.x + 3, second.y);
        assert_eq!(a.pointed(), Some(second));
        let panel = a.relpick.as_ref().unwrap().area.get().unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), panel.x + 3, panel.y);
        assert!(a.relpick.is_some());
        // A click on a kind draws that kind.
        let kind = a.relpick.as_ref().unwrap().rows[which].0;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), second.x + 3, second.y);
        assert!(a.relpick.is_none() && a.holding.is_none());
        assert_eq!(a.doc.relations.iter().map(|r| (r.kind, r.from, r.to)).collect::<Vec<_>>(), [(kind, x, y)]);
        // And a click off the panel backs out, as esc does: nothing more is drawn.
        a.last_click = None;
        key(&mut a, KeyCode::Esc);
        a.set_cursor(x);
        a.focus = 0;
        key(&mut a, KeyCode::Enter);
        a.set_cursor(y);
        key(&mut a, KeyCode::Enter);
        drawn(&mut a);
        assert!(a.relpick.is_some());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 0, 29);
        assert!(a.relpick.is_none());
        assert_eq!(a.doc.relations.len(), 1);
    }

    #[test]
    fn the_end_of_a_selected_line_is_dragged_anywhere_along_the_outline_of_its_shape() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().x = 60.0;
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        let other = a.doc.connect(RelationKind::Request, x, y).unwrap();
        a.doc.relation_mut(other).unwrap().from_port = Some(Port::Handle(1));
        // `x` is at (2, 2), sixteen by five; the line leaves its right-hand side. Not
        // selected, a press on that end is a press on the shape's outline: a new line to pull.
        let (tail, _) = a.doc.end_points(a.doc.relation(r).unwrap()).unwrap();
        // The cell that end is drawn in: half way down a side five high, the lower row.
        let (col, row) = (tail.0.round() as u16, tail.1.round() as u16 + 2);
        assert_eq!(a.doc.port_on(a.doc.relation(r).unwrap(), x), Some(3));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col, row);
        assert!(matches!(a.drag, Some(Drag::Arrow { anchored: Some(_), .. })), "{:?}", a.drag);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), col, row);
        // Selected, the same press takes hold of the end.
        a.set_cursor(x);
        a.focus = a.doc.incident(x).iter().position(|id| *id == r).unwrap() + 1;
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col, row);
        assert_eq!(a.drag, Some(Drag::End { rel: r, from: true, moved: false, off: (0.0, 0.0) }));
        // Pressed and not moved, nothing changed.
        assert!(a.undo.is_empty() && a.doc.relation(r).unwrap().from_port.is_none());
        // Dragged under the middle of the shape: attached in the middle of its bottom side.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 10, 10);
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::Handle(5)));
        // Along the bottom, and round to the top: wherever on the outline the pointer is
        // nearest — a place another line is attached at included.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 14, 10);
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::At(0.75, 1.0)));
        assert_eq!(a.doc.end_points(a.doc.relation(r).unwrap()).unwrap().0, (14.0, 7.0), "in the column the pointer is in");
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 5, 3);
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::At(0.188, 0.0)));
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 10, 3);
        assert_eq!(a.doc.relation(r).unwrap().from_port, Some(Port::Handle(1)));
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 1, 7);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 1, 7);
        assert_eq!((a.doc.relation(r).unwrap().from_port, a.doc.relation(r).unwrap().to_port), (Some(Port::Handle(7)), None), "the left-hand point, and the other end as it was");
        assert!(a.drag.is_none());
        assert_eq!(a.undo.len(), 1, "the whole drag is one step");
        press(&mut a, "u");
        assert_eq!(a.doc.relation(r).unwrap().from_port, None);
    }

    #[test]
    fn a_dragged_end_is_in_the_cell_the_pointer_is_in_or_as_far_from_it_as_it_was_taken_hold_of() {
        let mut a = app();
        let (x, y) = two(&mut a);
        a.doc.element_mut(y).unwrap().x = 60.0;
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        // `x` is at (2, 2), sixteen by five, under the header's two rows. The line's tail is
        // on its bottom edge, at (10, 7) — the cell (10, 9) of the screen.
        a.doc.relation_mut(r).unwrap().from_port = Some(Port::At(0.5, 1.0));
        a.focus = a.doc.incident(x).iter().position(|id| *id == r).unwrap() + 1;
        let tail = |a: &App| a.doc.end_points(a.doc.relation(r).unwrap()).unwrap().0;
        // The cell the lines ink draws a place in, which is where the pointer has to be.
        let drawn_in = |p: (f64, f64)| (p.0.round() as u16, p.1.round() as u16 + 2);
        // Taken hold of where it is and dragged along the edge: at every step the end is in
        // the pointer's own column — not the one beside it — and round a corner, in its row.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 10, 9);
        for col in [11, 12, 15, 7, 4] {
            mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), col, 9);
            assert_eq!(drawn_in(tail(&a)), (col, 9), "under the pointer");
        }
        for row in [5, 6, 8] {
            mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 18, row);
            assert_eq!(drawn_in(tail(&a)), (18, row), "under the pointer, on the side");
        }
        // Let go, it stays there.
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 12, 9);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 12, 9);
        assert_eq!(tail(&a), (12.0, 7.0));
        // Taken hold of a cell to the right of the end: the end stays that one cell behind
        // the pointer the whole way, and does not jump under it.
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 13, 9);
        assert_eq!(a.drag, Some(Drag::End { rel: r, from: true, moved: false, off: (1.0, 0.0) }));
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 14, 9);
        assert_eq!(drawn_in(tail(&a)), (13, 9), "one step of the pointer is one step of the end");
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 9, 9);
        assert_eq!(drawn_in(tail(&a)), (8, 9));
    }

    #[test]
    fn turning_to_a_layer_says_what_it_is_in_that_layer_s_colour() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("add entity".into());
        key(&mut a, KeyCode::Esc);
        for layer in [crate::ontology::Layer::Ontology, crate::ontology::Layer::Business, crate::ontology::Layer::Data] {
            a.run_excmd(format!("view {}", layer.name()));
            assert!(matches!(&a.status, Some((m, Tone::Layer(l))) if *l == layer && m.contains(layer.tagline())), "{:?}", a.status);
            let mut term = Terminal::new(TestBackend::new(140, 20)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer();
            let foot: String = (0..140).map(|x| buf[(x, 19)].symbol().to_string()).collect();
            assert!(foot.contains(layer.tagline()), "{foot}");
            // In either mode: the mode is one global, and the tests that switch it run beside this
            // one — reading it again here raced them, and failed one run in a few.
            assert!(theme::layer_colors(layer).contains(&buf[(3, 19)].bg), "the description is on the layer's own colour: {:?}", buf[(3, 19)].bg);
        }
        assert!(matches!(&a.status, Some((m, _)) if m.ends_with("· 1 element")), "and says what is drawn there: {:?}", a.status);
    }

    #[test]
    fn a_click_on_the_empty_canvas_deselects_and_the_shape_is_its_own_colour_again() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        let (x, y) = two(&mut a);
        let colours = |a: &mut App| {
            let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer();
            // The top-left corner of `x`'s outline, and every cell inside it.
            (buf[(2, 4)].fg, (3..18).flat_map(|c| (5..9).map(move |r| (c, r))).map(|at| buf[at].bg).collect::<Vec<_>>())
        };
        let (outline, label) = colours(&mut a);
        assert_eq!(outline, theme::t().yellow, "selected: the cursor's yellow");
        assert!(label.contains(&theme::t().yellow), "and its label on the cursor's block");
        // Well clear of the shapes — and of the legend, bottom right, which is not canvas.
        click(&mut a, 50, 15);
        assert_eq!(a.cursor, None);
        let (outline, label) = colours(&mut a);
        assert_eq!(outline, theme::layer_color(crate::ontology::Layer::Application), "deselected: the layer's own colour");
        assert!(!label.contains(&theme::t().yellow) && !label.contains(&theme::t().hilite), "and nothing tinted");
        assert!(a.whereami().on.is_none(), "nothing is under the cursor, as far as the keys are concerned");
        // The keyboard has to stand somewhere: the first key goes back to where it was.
        press(&mut a, "l");
        assert_eq!(a.cursor, Some(x), "back, and that was the whole of the move");
        press(&mut a, "l");
        assert_eq!(a.cursor, Some(y), "then it moves as ever");
        // Any other key comes back and then does what it does.
        a.last_click = None;
        click(&mut a, 50, 15);
        press(&mut a, "t");
        assert!(matches!(a.insert.as_ref().map(|i| i.target), Some(Target::Element(id)) if id == y));
        key(&mut a, KeyCode::Esc);
        // If the shape it was on has gone, the first one will do.
        a.last_click = None;
        click(&mut a, 50, 15);
        a.doc.remove_element(y);
        press(&mut a, "j");
        assert_eq!(a.cursor, Some(x));
    }

    /// A mouse event at a place on the diagram, with ctrl held.
    fn ctrl_mouse(a: &mut App, kind: MouseEventKind, at: (f64, f64)) {
        let (column, row) = cell(a, at);
        a.on_mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::CONTROL });
        a.last_click = None;
    }

    /// The middle of a shape, on the diagram.
    fn middle(a: &App, id: ElementId) -> (f64, f64) {
        let e = a.doc.element(id).unwrap();
        (e.x + (e.w / 2.0).floor(), e.y + (e.h / 2.0).floor())
    }

    #[test]
    fn ctrl_click_picks_a_shape_with_the_one_the_cursor_was_on_and_a_second_puts_it_back() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Topic, "invoice", 2.0, 12.0);
        // The cursor is on x: ctrl+click on y starts picking, with both.
        let at = middle(&a, y);
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at);
        ctrl_mouse(&mut a, MouseEventKind::Up(MouseButton::Left), at);
        assert_eq!(a.whereami().mode, Mode::Visual);
        assert_eq!((a.selection.clone(), a.cursor), (vec![x, y], Some(y)));
        // Another is added, and a second ctrl+click on one puts it back.
        let at = middle(&a, z);
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at);
        assert_eq!(a.selection, vec![x, y, z]);
        let at = middle(&a, x);
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at);
        assert_eq!(a.selection, vec![y, z]);
        assert!(a.undo.is_empty(), "picking is not an edit");
        // With the cursor off everything, only the shape clicked is picked.
        press(&mut a, "v");
        a.last_click = None;
        click(&mut a, 50, 15);
        assert_eq!(a.cursor, None);
        let at = middle(&a, y);
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at);
        assert_eq!(a.selection, vec![y]);
    }

    #[test]
    fn a_box_pulled_with_ctrl_picks_what_is_wholly_inside_it_and_the_view_stays_put() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Topic, "invoice", 2.0, 12.0);
        let camera = a.camera;
        let (ex, ey) = (a.doc.element(x).unwrap().clone(), a.doc.element(y).unwrap().clone());
        // Right round x, and through the middle of y: x is picked and y is not.
        let (from, to) = ((ex.x - 1.0, ex.y - 1.0), (middle(&a, y).0, ex.bottom() + 1.0));
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), from);
        ctrl_mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), to);
        assert_eq!(a.drag, Some(Drag::Band { from, to, moved: true }));
        assert!(!a.visual, "nothing is picked until the box is let go");
        ctrl_mouse(&mut a, MouseEventKind::Up(MouseButton::Left), to);
        assert_eq!((a.whereami().mode, a.selection.clone()), (Mode::Visual, vec![x]));
        // A second box, pulled backwards round y, adds to the set.
        let (from, to) = ((ey.right() + 1.0, ey.bottom() + 1.0), (ey.x - 1.0, ey.y - 1.0));
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), from);
        ctrl_mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), to);
        ctrl_mouse(&mut a, MouseEventKind::Up(MouseButton::Left), to);
        assert_eq!(a.selection, vec![x, y]);
        assert!(!a.selection.contains(&z));
        assert_eq!(a.camera, camera, "the view does not follow the cursor from shape to shape");
        assert!(a.undo.is_empty(), "picking is not an edit");
        // A box round nothing picks nothing, and says so.
        press(&mut a, "v");
        ctrl_mouse(&mut a, MouseEventKind::Down(MouseButton::Left), (60.0, 10.0));
        ctrl_mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), (70.0, 14.0));
        ctrl_mouse(&mut a, MouseEventKind::Up(MouseButton::Left), (70.0, 14.0));
        assert!(!a.visual && a.selection.is_empty());
        assert!(a.status.as_ref().is_some_and(|(said, _)| said.contains("no shape is inside the box")), "{:?}", a.status);
    }

    #[test]
    fn while_picking_a_picked_shape_dragged_takes_the_set_and_a_click_on_nothing_stops_the_picking() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Topic, "invoice", 2.0, 12.0);
        press(&mut a, "vl ");
        assert_eq!(a.selection, vec![x, y]);
        let place = |a: &App, id| a.doc.element(id).map(|e| (e.x, e.y)).unwrap();
        let (px, py, pz) = (place(&a, x), place(&a, y), place(&a, z));
        // A shape that is not picked: stood on, and a drag of it moves nothing.
        let from = middle(&a, z);
        drag(&mut a, from, (from.0 + 5.0, from.1));
        assert_eq!((a.cursor, place(&a, z), place(&a, x)), (Some(z), pz, px));
        assert!(a.undo.is_empty());
        // A picked one: the set goes with it, in one undo step.
        let from = middle(&a, x);
        drag(&mut a, from, (from.0 + 5.0, from.1 + 3.0));
        assert_eq!((place(&a, x), place(&a, y), place(&a, z)), ((px.0 + 5.0, px.1 + 3.0), (py.0 + 5.0, py.1 + 3.0), pz));
        assert_eq!(a.selection, vec![x, y], "still picked");
        press(&mut a, "u");
        assert_eq!((place(&a, x), place(&a, y)), (px, py), "one undo step — last key: {}", a.last_resolved);
        // The empty canvas dragged still moves the view, and the picking goes on.
        let before = a.camera;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 70, 20);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 66, 20);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 66, 20);
        assert_eq!((a.camera, a.visual), ((before.0 + 4.0, before.1), true));
        // Clicked, it stops the picking and takes the cursor off everything.
        a.last_click = None;
        click(&mut a, 70, 20);
        assert_eq!((a.visual, a.selection.len(), a.cursor), (false, 0, None));
    }

    #[test]
    fn a_cloud_is_moved_by_its_inside_and_a_line_is_pulled_only_from_the_outline_that_shows() {
        let mut a = app();
        on_layer(&mut a, View::Infrastructure);
        let c = a.doc.add(External, "", 20.0, 4.0);
        let e = a.doc.element_mut(c).unwrap();
        (e.w, e.h) = (22.0, 6.0);
        let e = e.clone();
        // Away from the name, a third of the way along and half way down: inside the cloud.
        let from = (e.x + 7.0, e.y + 3.0);
        assert_eq!(a.pull_at(from), None, "no outline shows here");
        let (c0, r0) = cell(&a, from);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c0, r0);
        assert_eq!(a.drag, Some(Drag::Shape { last: from, moved: false }));
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), c0 + 6, r0 + 2);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), c0 + 6, r0 + 2);
        let moved = a.doc.element(c).unwrap();
        assert_eq!((moved.x, moved.y), (e.x + 6.0, e.y + 2.0));
        assert!(a.holding.is_none() && a.relpick.is_none(), "and no line was pulled out of it");
        // The outline that shows still takes a line: somewhere along its top.
        let e = moved.clone();
        let top = (0..e.w as i64).map(|i| (e.x + i as f64, e.y)).chain((0..e.w as i64).map(|i| (e.x + i as f64, e.y + 1.0))).find(|at| a.pull_at(*at).is_some());
        assert!(top.is_some(), "nowhere along the top of the cloud takes a line");
    }

    #[test]
    fn dragging_the_empty_canvas_moves_the_view_and_the_diagram_stays_under_the_pointer() {
        let mut a = app();
        let (x, _) = two(&mut a);
        let before = a.camera;
        let under = a.world_at(50, 15).unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 50, 15);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 44, 18);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 38, 20);
        assert_eq!(a.camera, (before.0 + 12.0, before.1 - 5.0), "pulled left and down: the view goes right and up");
        assert_eq!(a.world_at(38, 20), Some(under), "what was under the pointer still is");
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 38, 20);
        assert_eq!(a.cursor, Some(x), "a drag is not a click: nothing was deselected");
        assert!(a.undo.is_empty(), "and moving the view is not an edit: nothing to undo");
        // Dragged further with the button up: nothing.
        mouse(&mut a, MouseEventKind::Moved, 20, 10);
        assert_eq!(a.camera, (before.0 + 12.0, before.1 - 5.0));
        // A press and release in one place is the click, and that deselects.
        a.last_click = None;
        click(&mut a, 50, 15);
        assert_eq!(a.cursor, None);
    }

    #[test]
    fn a_right_click_on_a_shape_raises_a_menu_of_what_can_be_done_to_it() {
        let mut a = app();
        let (x, y) = two(&mut a);
        // `y` is at (30, 2): a right-click on it stands on it and raises the menu there.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 36, 5);
        assert_eq!(a.cursor, Some(y));
        assert!(a.palette.is_none(), "not the add palette: that is a right-click on the empty canvas");
        let menu = a.ctx.as_ref().expect("the context menu");
        assert_eq!(menu.title, "Contacts API");
        let labels: Vec<&str> = menu.entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["Properties…", "Edit label", "New connected shape…", "Refers to…", "Frame of this shape", "Bring to front", "Bring forward", "Send backward", "Send to back", "Handles: resize, connect", "Copy", "Delete"]);
        assert!(menu.entries.iter().all(|e| e.avail.ok()), "all of them possible here");
        assert_eq!(a.whereami().mode, Mode::Normal);
        // Drawn at the pointer; a click on an entry does it. Properties, first.
        shown(&mut a);
        let area = a.ctx.as_ref().unwrap().drawn.get();
        assert_eq!((area.x, area.y), (37, 5), "down and right of where it was clicked");
        click(&mut a, area.x + 4, area.y + 1);
        assert!(a.ctx.is_none(), "the menu goes");
        assert_eq!(a.sheet.as_ref().map(|s| s.target), Some(Some(Target::Element(y))), "and the properties come");
        key(&mut a, KeyCode::Esc);
        // From the keyboard it is a list like any other — and an entry's own key does it too.
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 6, 5);
        assert_eq!(a.cursor, Some(x));
        press(&mut a, "j");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.insert.as_ref().map(|i| i.target), Some(Target::Element(id)) if id == x), "edit label");
        key(&mut a, KeyCode::Esc);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 6, 5);
        press(&mut a, "d");
        assert!(a.ctx.is_none() && a.confirm.is_some(), "d is delete, here as everywhere — and still asks first");
        press(&mut a, "n");
        // A click off it, or esc, and it is gone with nothing done.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 6, 5);
        shown(&mut a);
        click(&mut a, 90, 30);
        assert!(a.ctx.is_none());
        assert_eq!((a.doc.elements.len(), a.cursor), (2, Some(x)), "nothing changed, and the click did not land on the diagram");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), 6, 5);
        key(&mut a, KeyCode::Esc);
        assert!(a.ctx.is_none());
    }

    #[test]
    fn a_shape_grows_to_hold_what_it_refers_to_in_the_step_that_makes_the_reference_and_never_shrinks() {
        let (mut a, db, ..) = modelled();
        // More tables for the database to store than its five rows have room to name.
        a.run_excmd("view data".into());
        for name in ["order_line", "product", "invoice", "shipment"] {
            a.run_excmd("add entity".into());
            press(&mut a, name);
            key(&mut a, KeyCode::Esc);
        }
        a.run_excmd("view infrastructure".into());
        a.set_cursor(db);
        let was = a.doc.element(db).unwrap().h;
        press(&mut a, "R");
        // The first fits as it is: a cylinder has its type under the cap, its name, and a line.
        key(&mut a, KeyCode::Enter);
        let mut heights = vec![a.doc.element(db).unwrap().h];
        let mut told = false;
        for _ in 0..5 {
            press(&mut a, "j");
            key(&mut a, KeyCode::Enter);
            let h = a.doc.element(db).unwrap().h;
            // When it grows it says so, with what it now stores.
            if h > *heights.last().unwrap() {
                assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("stores") && m.contains("taller")), "{:?}", a.status);
                told = true;
            }
            heights.push(h);
        }
        assert!(told);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(db).unwrap().refs.len(), 6);
        assert!(heights.windows(2).all(|w| w[1] >= w[0]), "it only ever grows: {heights:?}");
        assert!(*heights.last().unwrap() > was, "six names do not fit in a shape sized for none: {heights:?}");
        // And it is drawn whole: every name inside, none counted instead.
        let o = crate::export::Options { referred: a.referred(), ..crate::export::Options::preview() };
        let p = crate::clean::picture(&a.doc, &o);
        let texts: Vec<&str> = p.items.iter().filter_map(|i| match i { crate::export::Item::Text { text, .. } => Some(text.as_str()), _ => None }).collect();
        for name in ["customer", "order", "order_line", "product", "invoice", "shipment"] {
            assert!(texts.iter().any(|t| *t == name || *t == format!(", {name}")), "{name} is left out: {texts:?}");
        }
        assert!(!texts.iter().any(|t| t.starts_with(" +")), "{texts:?}");
        // The growing is part of the step that made the reference: one undo takes both back.
        let tall = a.doc.element(db).unwrap().h;
        press(&mut a, "u");
        assert_eq!(a.doc.element(db).unwrap().refs.len(), 5);
        assert!(a.doc.element(db).unwrap().h <= tall);
        // Taking a reference away leaves the height alone: it is the drawer's now.
        let before = a.doc.element(db).unwrap().h;
        press(&mut a, "R");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(db).unwrap().refs.len(), 4);
        assert_eq!(a.doc.element(db).unwrap().h, before);
    }

    #[test]
    fn a_click_on_a_shape_s_schema_marker_opens_its_schema_under_the_shape_and_another_closes_it() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("view data".into());
        a.run_excmd("add entity".into());
        press(&mut a, "order");
        key(&mut a, KeyCode::Esc);
        let order = a.doc.elements[0].id;
        press(&mut a, "P");
        for name in ["id", "customer_id", "placed_at"] {
            press(&mut a, "n");
            press(&mut a, name);
            key(&mut a, KeyCode::Enter);
        }
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(order).unwrap().properties.len(), 3);
        a.run_excmd("add entity".into());
        press(&mut a, "customer");
        key(&mut a, KeyCode::Esc);
        // Closed, the marker is under the shape, says how many, and points at it.
        let out = drawn(&mut a);
        assert!(out.contains("▸ schema · 3") && out.contains("▸ schema "), "{out}");
        assert!(!out.contains("▾"), "nothing is open");
        let e = a.doc.element(order).unwrap().clone();
        let marker = (e.x + 3.0, canvas::schema_row(&e));
        assert_eq!(a.schema_chip_at(marker), Some(order));
        // A click on it: the cursor is on the shape, and its schema hangs open under it.
        let (c, row) = cell(&a, marker);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(a.cursor, Some(order), "it stands on the shape whose schema it is");
        assert_eq!(a.props.as_ref().map(|p| p.target), Some(order));
        let out = drawn(&mut a);
        assert!(out.contains("▾ schema · 3"), "open, the marker points down: {out}");
        assert!(out.contains("order — schema: 3 attributes") && out.contains("customer_id") && out.contains("placed_at"), "the whole schema is in it: {out}");
        let area = a.props.as_ref().unwrap().area.get();
        let (shape_col, shape_row) = cell(&a, (e.x, e.bottom()));
        assert!(area.y > shape_row, "the dialog is under the shape, not at the top of the screen: {area:?}");
        assert_eq!(area.x, shape_col, "and hangs from its left edge");
        // Its keys fit along its foot: none is cut off.
        assert!(out.contains("d delete  esc"), "{out}");
        // An object type's are longer, and fit too.
        {
            let mut o = App::new();
            o.loading = false;
            o.run_excmd("view ontology".into());
            o.run_excmd("add object_type".into());
            key(&mut o, KeyCode::Esc);
            press(&mut o, "P");
            assert!(drawn(&mut o).contains("d del  esc"), "an object type's keys are cut off");
        }
        // The wheel moves through the rows, and a click on a row stands on it.
        mouse(&mut a, MouseEventKind::ScrollDown, area.x + 2, area.y + 2);
        assert_eq!(a.props.as_ref().unwrap().sel, 1);
        let (rect, _) = *a.props.as_ref().unwrap().drawn.borrow().iter().find(|(_, i)| *i == 2).unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), rect.x + 3, rect.y);
        assert_eq!(a.props.as_ref().unwrap().sel, 2);
        // The marker again — off the dialog — closes it, and does not open it anew.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert!(a.props.is_none(), "collapsed");
        assert!(drawn(&mut a).contains("▸ schema · 3"));
        // P is the same dialog, in the same place.
        press(&mut a, "P");
        drawn(&mut a);
        assert_eq!(a.props.as_ref().unwrap().area.get(), area);
        key(&mut a, KeyCode::Esc);
        // A shape that takes rows and has none still has the marker: it is how the first is added.
        let bare = a.doc.elements.iter().find(|e| e.label == "customer").unwrap().clone();
        assert_eq!(canvas::schema_chip(&bare, false).as_deref(), Some("▸ schema"));
        // And one that takes none has no marker.
        a.run_excmd("view infrastructure".into());
        a.run_excmd("add node".into());
        key(&mut a, KeyCode::Esc);
        assert_eq!(canvas::schema_chip(&a.doc.elements[0], false), None);
        assert!(!drawn(&mut a).contains("schema"));
    }

    #[test]
    fn import_brings_a_draw_io_file_in_as_a_workspace_of_its_own_and_asks_before_losing_work() {
        // What this app exported comes back as the layer it was, every kind its own.
        let mut a = app();
        two(&mut a);
        let dir = std::env::temp_dir().join(format!("shapes-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ours = dir.join("ours.drawio");
        std::fs::write(&ours, crate::drawio_export::to_xml(&a.doc)).unwrap();
        let (kinds, lines): (Vec<ShapeKind>, usize) = (a.doc.elements.iter().map(|e| e.kind).collect(), a.doc.relations.len());
        // There is unsaved work on screen: it asks, and `n` keeps it.
        a.run_excmd(format!("import {}", ours.display()));
        assert!(matches!(a.confirm, Some(Confirm::Discard(Pending::Import(_)))), "{:?}", a.confirm);
        press(&mut a, "n");
        assert!(a.path.is_none() && a.doc.elements.len() == kinds.len());
        a.run_excmd(format!("import! {}", ours.display()));
        assert_eq!(a.doc.elements.iter().map(|e| e.kind).collect::<Vec<_>>(), kinds);
        assert_eq!(a.doc.relations.len(), lines);
        assert_eq!(a.doc.metadata.view, View::Application);
        assert_eq!(a.tabs[a.tab].layers.len(), 5, "an architecture tab, with its other four layers");
        assert_eq!(a.tabs[a.tab].name, "ours", "named after the file");
        assert!(a.path.is_none(), "the file imported is not this app's to write back to");
        assert!(!a.dirty(), "and what came in is not unsaved work until it is changed");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("imported") && m.contains("2 shapes")), "{:?}", a.status);

        // Someone else's: plain shapes, a freeform tab, and the loose line said.
        let theirs = dir.join("theirs.drawio");
        std::fs::write(
            &theirs,
            r#"<mxfile><diagram><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
            <mxCell id="2" value="A" style="" vertex="1" parent="1"><mxGeometry x="0" y="0" width="120" height="60" as="geometry"/></mxCell>
            <mxCell id="3" edge="1" parent="1" source="2"><mxGeometry as="geometry"/></mxCell>
            </root></mxGraphModel></diagram></mxfile>"#,
        )
        .unwrap();
        a.run_excmd(format!("import {}", theirs.display()));
        assert_eq!((a.doc.metadata.view, a.tabs[a.tab].layers.len()), (View::Freeform, 1));
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("1 with a loose end left out")), "{:?}", a.status);

        // This app's own file is not an import, and the reason says what to do instead.
        let own = dir.join("own.json");
        a.run_excmd(format!("w {}", own.display()));
        a.run_excmd(format!("import {}", own.display()));
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains(":open")), "{:?}", a.status);
        // With no path it is not refused: there is a folder to find the file in.
        a.run_excmd("import".into());
        assert!(a.importdlg.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_reference_under_the_pointer_is_lit_and_it_is_the_one_a_click_would_follow() {
        let (mut a, db, customer, order) = modelled();
        a.doc.toggle_ref(db, customer);
        a.doc.toggle_ref(db, order);
        drawn(&mut a);
        let words = |a: &App, nth: usize| {
            let chips = a.chips();
            let mine: Vec<&canvas::Chip> = chips.iter().filter(|c| c.on == db).collect();
            let p = &canvas::place_chips(a.doc.element(db).unwrap(), &mine)[nth];
            (cell(a, (p.x, p.y)), p.text.chars().count() as u16)
        };
        let lit = |buf: &ratatui::buffer::Buffer| -> Vec<(u16, u16)> {
            let area = buf.area;
            (area.y..area.bottom()).flat_map(|y| (area.x..area.right()).map(move |x| (x, y))).filter(|p| buf[*p].bg == theme::t().hover && buf[*p].modifier.contains(Modifier::UNDERLINED)).collect()
        };
        assert!(lit(&frame(&mut a)).is_empty(), "no pointer, nothing lit");
        // On the second reference: its words, the whole of them, and nothing else.
        let ((c, row), len) = words(&a, 1);
        mouse(&mut a, MouseEventKind::Moved, c + 3, row);
        assert_eq!(lit(&frame(&mut a)), (c..c + len).map(|x| (x, row)).collect::<Vec<_>>());
        // It is what a click there follows: the pointer and the click ask the one search.
        let at = a.world_at(c + 3, row).unwrap();
        assert_eq!(a.chip_at(at), Some((db, 2)));
        // The first, and then off them both.
        let ((c0, row0), len0) = words(&a, 0);
        mouse(&mut a, MouseEventKind::Moved, c0, row0);
        assert_eq!(lit(&frame(&mut a)), (c0..c0 + len0).map(|x| (x, row0)).collect::<Vec<_>>());
        mouse(&mut a, MouseEventKind::Moved, c0, row0 + 6);
        assert!(lit(&frame(&mut a)).is_empty(), "off the words, nothing");
        // With something else holding the mouse a click there is not the diagram's, and
        // nothing says it would be.
        mouse(&mut a, MouseEventKind::Moved, c0, row0);
        press(&mut a, ":");
        assert!(lit(&frame(&mut a)).is_empty(), "the command line has the keyboard: {:?}", a.mode());
    }

    #[test]
    fn ctrl_o_and_ctrl_i_go_back_and_forward_through_clicks_layers_and_tabs() {
        let (mut a, db, customer, order) = modelled();
        a.doc.toggle_ref(db, customer);
        a.doc.toggle_ref(db, order);
        let k8s = a.doc.elements.iter().find(|e| e.label == "k8s").unwrap().id;
        a.set_cursor(k8s);
        a.back.clear();
        let (back, fwd) = (Stroke::ctrl('o').event(), Stroke::ctrl('i').event());
        let at = |a: &App| (a.tab, a.doc.metadata.view, a.cursor_element().map(|e| e.label.clone()));
        let on = |tab: usize, view: View, label: &str| (tab, view, Some(label.to_string()));
        // A click on a reference under the database: onto the database, and through to the
        // entity on the data layer. Two steps, and ^o takes them back one at a time.
        drawn(&mut a);
        let chips = a.chips();
        let mine: Vec<&canvas::Chip> = chips.iter().filter(|c| c.on == db).collect();
        let p = &canvas::place_chips(a.doc.element(db).unwrap(), &mine)[1];
        let (c, row) = cell(&a, (p.x + 3.0, p.y));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(at(&a), on(0, View::Data, "order"));
        // On to another layer by its key, and to another tab.
        press(&mut a, "gl");
        let further = a.doc.metadata.view;
        assert_ne!(further, View::Data);
        a.run_excmd("tabnew freeform".into());
        assert_eq!(a.tab, 1);
        // Back: the layer turned to, the entity, the database, where it all began.
        a.on_key(back);
        assert_eq!((a.tab, a.doc.metadata.view), (0, further));
        a.on_key(back);
        assert_eq!(at(&a), on(0, View::Data, "order"));
        a.on_key(back);
        assert_eq!(at(&a), on(0, View::Infrastructure, &a.doc.element(db).unwrap().label.clone()), "the layer the reference was followed from, on the shape it was under");
        a.on_key(back);
        assert_eq!(at(&a), on(0, View::Infrastructure, "k8s"));
        a.on_key(back);
        assert_eq!(at(&a), on(0, View::Infrastructure, "k8s"), "nowhere further back: it stays");
        // Forward again, the same way, to the tab it ended on.
        a.on_key(fwd);
        a.on_key(fwd);
        assert_eq!(at(&a), on(0, View::Data, "order"));
        a.on_key(fwd);
        a.on_key(fwd);
        assert_eq!(a.tab, 1);
        // Going somewhere new from the middle forgets the way forward, as in vim.
        a.on_key(back);
        a.on_key(back);
        assert_eq!(at(&a), on(0, View::Data, "order"));
        assert!(!a.forward.is_empty());
        press(&mut a, "gl");
        assert!(a.forward.is_empty());
        // The app's own errands to another layer are not somewhere the reader went.
        let n = a.back.len();
        let other = a.layers().0.iter().position(|v| *v == View::Business).unwrap();
        a.visiting(other, |_| ());
        assert_eq!(a.back.len(), n);
        // A tab closed is nowhere to go back to, and ^o does not land on the wrong one.
        a.switch_tab(1);
        a.switch_tab(0);
        a.switch_tab(1);
        a.close_tab();
        assert!(a.back.iter().chain(&a.forward).all(|p| p.tab == 0), "{:?}", a.back);
        a.on_key(back);
        assert_eq!(a.tab, 0);
    }

    #[test]
    fn a_click_on_a_reference_under_a_shape_follows_it_to_its_layer_and_gr_comes_back() {
        let (mut a, db, customer, order) = modelled();
        a.doc.toggle_ref(db, customer);
        a.doc.toggle_ref(db, order);
        // Stand somewhere else first: the click is what puts the cursor on the database.
        let k8s = a.doc.elements.iter().find(|e| e.label == "k8s").unwrap().id;
        a.set_cursor(k8s);
        drawn(&mut a);
        let place = |a: &App, nth: usize| {
            let chips = a.chips();
            let mine: Vec<&canvas::Chip> = chips.iter().filter(|c| c.on == db).collect();
            let p = &canvas::place_chips(a.doc.element(db).unwrap(), &mine)[nth];
            (p.x + 3.0, p.y)
        };
        // The second of them — "order" — which is on a row of its own under the first.
        let at = place(&a, 1);
        assert_eq!(a.chip_at(at), Some((db, 2)));
        let (c, row) = cell(&a, at);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(a.doc.metadata.view, View::Data, "it turned to the layer the reference is on");
        assert_eq!(a.cursor_element().map(|e| e.label.as_str()), Some("order"), "and stands on what was clicked, not the first");
        assert!(a.drag.is_none(), "a reference is followed, not dragged");
        press(&mut a, "gR");
        assert_eq!((a.doc.metadata.view, a.cursor), (View::Infrastructure, Some(db)), "gR comes back to the shape it was under");
        // The first, the same way.
        let (c, row) = cell(&a, place(&a, 0));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(a.cursor_element().map(|e| e.label.as_str()), Some("customer"));
        press(&mut a, "gR");
        // A click beside them, on the same row, is a click on the canvas and follows nothing.
        let far = (a.doc.element(db).unwrap().right() + 20.0, place(&a, 0).1);
        assert_eq!(a.chip_at(far), None);
        let (c, row) = cell(&a, far);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(a.doc.metadata.view, View::Infrastructure);
        // A reference to something deleted says so, and stays where it is.
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), c, row);
        a.run_excmd("view data".into());
        let gone = a.doc.elements.iter().find(|e| e.label == "customer").unwrap().id;
        a.doc.remove_element(gone);
        a.run_excmd("view infrastructure".into());
        let (c, row) = cell(&a, place(&a, 0));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        assert_eq!(a.doc.metadata.view, View::Infrastructure);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no longer there")), "{:?}", a.status);
    }

    #[test]
    fn zero_on_a_line_and_ctrl_click_on_one_put_it_back_where_it_puts_itself_in_one_step() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        let own = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        let cmd = keymap::COMMANDS.iter().find(|c| c.keys == "0" && c.section == keymap::Section::Relate).expect("0 on a line is in the table");
        // Stand on the line. It runs its own way, so there is nothing to reset, and the table says so.
        let mid = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap();
        let (c, row) = cell(&a, (mid.0.round(), mid.1.round()));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), c, row);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), c, row);
        assert_eq!(a.focused_relation(), Some(r));
        assert!(matches!((cmd.avail)(&a.whereami()), keymap::Avail::No(why) if why.contains("already runs its own way")));
        let lead = |a: &mut App| {
            let rel = a.doc.relation_mut(r).unwrap();
            rel.bends = vec![(20.0, 30.0), (26.0, 30.0)];
            rel.from_port = Some(Port::Handle(3));
            rel.to_port = Some(Port::Handle(1));
            rel.elbow = Some(5);
        };
        let led = |a: &App| {
            let rel = a.doc.relation(r).unwrap();
            (rel.bends.len(), rel.from_port, rel.to_port, rel.elbow)
        };
        // Led about — bent, its ends moved to ports, its elbow dragged — 0 undoes all of it.
        lead(&mut a);
        assert!((cmd.avail)(&a.whereami()).ok());
        let (kind, label) = (a.doc.relation(r).unwrap().kind, a.doc.relation(r).unwrap().label.clone());
        let before = a.undo.len();
        press(&mut a, "0");
        assert_eq!(led(&a), (0, None, None, None));
        assert_eq!(a.doc.route(a.doc.relation(r).unwrap()).unwrap(), own, "it runs where it ran before it was touched");
        assert_eq!((a.doc.relation(r).unwrap().kind, a.doc.relation(r).unwrap().label.clone()), (kind, label), "what it is is not where it is");
        assert_eq!(a.undo.len(), before + 1, "one step");
        press(&mut a, "u");
        assert_eq!(led(&a), (2, Some(Port::Handle(3)), Some(Port::Handle(1)), Some(5)), "and undo leads it back");
        press(&mut a, "0");
        // Ctrl+click on it is the same, from anywhere: it stands on the line and resets it.
        lead(&mut a);
        key(&mut a, KeyCode::Esc);
        let at = a.doc.route(a.doc.relation(r).unwrap()).unwrap();
        let on = ((at[0].0 + at[1].0) / 2.0, (at[0].1 + at[1].1) / 2.0);
        let (c, row) = cell(&a, (on.0.round(), on.1.round()));
        a.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: c, row, modifiers: KeyModifiers::CONTROL });
        assert_eq!(a.focused_relation(), Some(r));
        assert_eq!(led(&a), (0, None, None, None));
        assert!(a.drag.is_none(), "and it is not held to be dragged");
        // Ctrl+click on a line with nothing to reset says so, and changes nothing.
        let steps = a.undo.len();
        let (c, row) = cell(&a, (mid.0.round(), mid.1.round()));
        a.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: c, row, modifiers: KeyModifiers::CONTROL });
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("already runs its own way")), "{:?}", a.status);
        assert_eq!(a.undo.len(), steps);
    }

    #[test]
    fn the_menu_is_about_what_was_clicked_a_line_an_entity_a_shape_on_a_whiteboard() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        let labels = |a: &App| a.ctx.as_ref().map(|m| m.entries.iter().map(|e| e.label.clone()).collect::<Vec<_>>()).unwrap_or_default();
        // On a line: the line's own things.
        let mid = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap();
        let (c, row) = cell(&a, (mid.0.round(), mid.1.round()));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), c, row);
        assert_eq!(a.focused_relation(), Some(r), "it stands on the line");
        assert_eq!(a.ctx.as_ref().map(|m| m.title.as_str()), Some("request"));
        assert_eq!(labels(&a), ["Properties…", "Label", "Change its kind…", "Bend it", "Reset its route", "Straight / right-angled / curved", "Remove"]);
        press(&mut a, "b");
        assert_eq!(a.whereami().mode, Mode::Bend, "bend it");
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Esc);
        // On an entity: its attributes are on the menu.
        a.run_excmd("view data".into());
        a.run_excmd("add entity".into());
        press(&mut a, "order");
        key(&mut a, KeyCode::Esc);
        let e = a.doc.elements[0].clone();
        let (c, row) = cell(&a, (e.x + 3.0, e.y + 2.0));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), c, row);
        assert!(labels(&a).contains(&"Attributes…".to_string()), "{:?}", labels(&a));
        key(&mut a, KeyCode::Esc);
        // On a whiteboard there are no other layers, so nothing to refer to is offered.
        a.run_excmd("tabnew freeform".into());
        a.run_excmd("add box".into());
        key(&mut a, KeyCode::Esc);
        let e = a.doc.elements[0].clone();
        let (c, row) = cell(&a, (e.x + 3.0, e.y + 2.0));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), c, row);
        assert!(!labels(&a).iter().any(|l| l.starts_with("Refers")), "{:?}", labels(&a));
    }

    #[test]
    fn a_corner_of_a_shape_is_dragged_to_resize_it_and_the_opposite_corner_stays() {
        let mut a = app();
        let (x, _) = two(&mut a);
        let was = a.doc.element(x).unwrap().clone();
        // The bottom-right corner, out and down.
        drag(&mut a, (was.right(), was.bottom()), (was.right() + 6.0, was.bottom() + 3.0));
        let e = a.doc.element(x).unwrap().clone();
        assert_eq!((e.x, e.y, e.w, e.h), (was.x, was.y, was.w + 6.0, was.h + 3.0), "wider and taller, from where it stood");
        assert_eq!(a.undo.len(), 1, "one undo step for the whole drag");
        // The top-left corner, in: the bottom-right corner is what stays.
        drag(&mut a, (e.x, e.y), (e.x + 4.0, e.y + 1.0));
        let f = a.doc.element(x).unwrap().clone();
        assert_eq!((f.right(), f.bottom()), (e.right(), e.bottom()));
        assert_eq!((f.x, f.y, f.w, f.h), (e.x + 4.0, e.y + 1.0, e.w - 4.0, e.h - 1.0));
        // Pulled in past the smallest a shape can be, it stops there.
        drag(&mut a, (f.right(), f.bottom()), (f.x - 20.0, f.y - 20.0));
        let g = a.doc.element(x).unwrap().clone();
        assert_eq!((g.w, g.h, g.x, g.y), (MIN_W, MIN_H, f.x, f.y));
        // Anywhere but a corner it is the shape that moves, not its size.
        press(&mut a, "uuu");
        let h = a.doc.element(x).unwrap().clone();
        assert_eq!((h.w, h.h), (was.w, was.h));
        drag(&mut a, (h.x + 6.0, h.y + 2.0), (h.x + 9.0, h.y + 2.0));
        let i = a.doc.element(x).unwrap().clone();
        assert_eq!((i.x, i.w, i.h), (h.x + 3.0, h.w, h.h));
        // A locked shape keeps its size, and says why.
        a.doc.element_mut(x).unwrap().locked = true;
        drag(&mut a, (i.right(), i.bottom()), (i.right() + 5.0, i.bottom() + 2.0));
        assert_eq!(a.doc.element(x).unwrap().w, i.w);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("locked")), "{:?}", a.status);
    }

    #[test]
    fn the_properties_are_a_small_dialog_beside_the_shape_and_a_click_away_closes_it() {
        let mut a = app();
        let (x, _) = two(&mut a);
        press(&mut a, "c");
        shown(&mut a);
        let (area, e) = (a.sheet_area.unwrap(), a.doc.element(x).unwrap().clone());
        assert_eq!((area.x, area.y), (e.right() as u16 + 3, e.y as u16 + 2), "to the right of the shape, level with its top");
        assert!(area.width <= 40 && area.height <= 12, "lean: {area:?}");
        // A click on a tab turns to it; on a field, stands on it; a double click steps in.
        let hits = a.sheet.as_ref().unwrap().drawn.borrow().clone();
        let (text_tab, _) = *hits.iter().find(|(_, h)| *h == sheet::Hit::Tab(form::Tab::Text)).unwrap();
        click(&mut a, text_tab.x + 1, text_tab.y);
        assert_eq!(a.sheet.as_ref().unwrap().tab, form::Tab::Text);
        shown(&mut a);
        let hits = a.sheet.as_ref().unwrap().drawn.borrow().clone();
        let (row, _) = *hits.iter().find(|(_, h)| *h == sheet::Hit::Field(1)).unwrap();
        a.last_click = None;
        click(&mut a, row.x + 2, row.y);
        assert_eq!((a.sheet.as_ref().unwrap().sel, a.sheet.as_ref().unwrap().editing.is_some()), (1, false));
        click(&mut a, row.x + 2, row.y);
        assert!(a.sheet.as_ref().unwrap().editing.is_some(), "a double click steps into the field");
        key(&mut a, KeyCode::Esc);
        // The wheel moves through the fields.
        mouse(&mut a, MouseEventKind::ScrollDown, row.x, row.y);
        assert_eq!(a.sheet.as_ref().unwrap().sel, 2);
        // And a click anywhere off it is done with it: gone, and nothing else happened.
        a.last_click = None;
        click(&mut a, 100, 30);
        assert!(a.sheet.is_none());
        assert_eq!(a.cursor, Some(x), "the click that closed it did not also land on the diagram");
        // Near the right edge there is no room beside the shape on that side: it goes left.
        a.doc.element_mut(x).unwrap().x = 100.0;
        a.camera = (0.0, 0.0);
        press(&mut a, "c");
        shown(&mut a);
        let area = a.sheet_area.unwrap();
        assert!(area.right() <= 100 - 2 && area.right() + 3 >= 100, "to its left: {area:?}");
    }

    #[test]
    fn ctrl_t_asks_the_kind_and_the_name_and_makes_no_tab_without_a_name() {
        let mut a = app();
        two(&mut a);
        a.on_key(Stroke::ctrl('t').event());
        assert!(a.tabpick.is_some(), "asked which kind");
        key(&mut a, KeyCode::Down);
        key(&mut a, KeyCode::Down);
        // Enter with no name, or with spaces for one, makes nothing and says what to type.
        for blank in ["", "  "] {
            press(&mut a, blank);
            key(&mut a, KeyCode::Enter);
            assert_eq!(a.tabs.len(), 1, "no tab without a name");
            assert_eq!(a.tabpick.as_ref().and_then(|p| p.error.as_deref()), Some("type a name"));
            assert!(drawn(&mut a).contains("type a name"));
        }
        // The letters are the name's — j and k among them — and the kind stays chosen.
        key(&mut a, KeyCode::Backspace);
        key(&mut a, KeyCode::Backspace);
        press(&mut a, "jk:Payments");
        assert_eq!(a.tabpick.as_ref().map(|p| (p.sel, p.name.as_str(), p.error.as_deref())), Some((2, "jk:Payments", None)));
        for _ in 0.."jk:Payments".len() {
            key(&mut a, KeyCode::Backspace);
        }
        press(&mut a, "Payments");
        key(&mut a, KeyCode::Enter);
        assert!(a.tabpick.is_none() && a.cmdline.is_none(), "made, and no line left to fill in");
        assert_eq!(a.tabs.len(), 2);
        assert_eq!(a.tab, 1);
        assert_eq!(a.doc.metadata.view, View::Freeform, "the third row is the whiteboard");
        assert_eq!(a.layers().0, [View::Freeform], "which has no layers");
        assert!(a.doc.elements.is_empty(), "a fresh diagram");
        assert_eq!(a.tab_name(), "Payments");
        // The first tab kept its diagram, cursor and undo.
        press(&mut a, "gT");
        assert_eq!(a.tab, 0);
        assert_eq!(a.doc.elements.len(), 2);
        assert!(a.cursor.is_some());
        press(&mut a, "gt");
        assert_eq!(a.tab_name(), "Payments");
    }

    #[test]
    fn a_freeform_tab_offers_only_plain_shapes_and_refuses_nothing() {
        let mut a = app();
        a.run_excmd("tabnew freeform sketch".into());
        assert_eq!(a.tab_name(), "sketch");
        a.run_excmd("add".into());
        let rows = a.palette.as_ref().unwrap().rows();
        assert!(rows.iter().all(|k| k.is_sketch()), "{rows:?}");
        key(&mut a, KeyCode::Esc);
        a.run_excmd("add box".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("add circle".into());
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Enter);
        press(&mut a, "h");
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.relations.len(), 1);
        assert!(a.doc.lint().is_empty());
    }

    #[test]
    fn tabs_round_trip_through_the_file_and_the_last_tab_cannot_close() {
        let mut a = app();
        two(&mut a);
        a.run_excmd("tabnew freeform notes".into());
        a.run_excmd("grid on".into());
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-tabs-{}.json", std::process::id()));
        a.run_excmd(format!("w {}", path.display()));
        let mut b = app();
        b.run_excmd(format!("o {}", path.display()));
        std::fs::remove_file(&path).ok();
        assert_eq!(b.tabs.len(), 2);
        assert_eq!(b.tab, 1, "opens on the tab that was open");
        assert_eq!(b.tab_name(), "notes");
        assert!(b.doc.metadata.page.grid, "the grid setting is part of the file, on the diagram");
        b.run_excmd("tabclose".into());
        assert_eq!(b.tabs.len(), 1);
        assert_eq!(b.doc.elements.len(), 2, "back on the first tab, diagram intact");
        b.run_excmd("tabclose".into());
        assert_eq!(b.tabs.len(), 1, "the only tab stays");
        assert!(!b.doc.metadata.page.grid, "each diagram has its own grid: the first was never turned on, and off is the default");
        b.run_excmd("grid".into());
        assert!(b.doc.metadata.page.grid, ":grid toggles");
    }

    #[test]
    fn closing_a_tab_with_unsaved_work_asks_first() {
        let mut a = app();
        a.run_excmd("tabnew architecture".into());
        a.run_excmd("add node".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("tabclose".into());
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)));
        press(&mut a, "y");
        assert_eq!(a.tabs.len(), 1);
    }

    #[test]
    fn the_camera_follows_the_cursor_off_the_edge() {
        let mut a = app();
        let x = a.doc.add(Node, "", 0.0, 0.0);
        let far = a.doc.add(Node, "", 200.0, 100.0);
        a.set_cursor(x);
        a.view_size = (80, 24);
        press(&mut a, "l");
        assert_eq!(a.cursor, Some(far));
        let (cx, cy) = a.camera;
        assert!(cx > 100.0 && cy > 70.0, "camera moved: {:?}", a.camera);
    }

    #[test]
    fn t_drags_a_label_anywhere_and_zero_puts_it_back_in_one_undo_step() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let r = a.doc.connect(RelationKind::Request, x, y).unwrap();
        a.doc.relation_mut(r).unwrap().label = Some("uses".into());
        let place = |a: &App| { let l = &canvas::label_lines(a.doc.element(x).unwrap(), "CRM")[0]; (l.0, l.1) };
        let before = place(&a);
        press(&mut a, "T");
        assert_eq!(a.whereami().mode, Mode::Text);
        press(&mut a, "jjl");
        press(&mut a, "L");
        a.on_key(Stroke::ctrl('k').event());
        assert_eq!(a.doc.element(x).unwrap().text.offset, (1.0 + BIG_STEP, 2.0 - BIG_STEP), "last key: {}", a.last_resolved);
        let after = place(&a);
        assert_eq!((after.0 - before.0, after.1 - before.1), (1.0 + BIG_STEP, 2.0 - BIG_STEP), "the label's place follows");
        press(&mut a, "3j");
        assert_eq!(a.doc.element(x).unwrap().text.offset.1, 2.0 - BIG_STEP + 3.0, "a count");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.whereami().mode, Mode::Normal);
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().text.offset, (0.0, 0.0), "the whole drag is one undo step");
        // A relation node's label drags the same way, and 0 puts it back.
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.target(), Some(Target::Relation(r, LinkNode::Centre)));
        let at = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap();
        press(&mut a, "T");
        press(&mut a, "hhk");
        let moved = a.doc.label_point(a.doc.relation(r).unwrap(), LinkNode::Centre).unwrap();
        assert_eq!((moved.0 - at.0, moved.1 - at.1), (-2.0, -1.0));
        press(&mut a, "0");
        assert_eq!(a.doc.relation(r).unwrap().offsets, [(0.0, 0.0); 3]);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.whereami().mode, Mode::Normal);
        // Written to the file only once set.
        a.doc.element_mut(x).unwrap().text.offset = (3.0, -2.0);
        let json = serde_json::to_string(&a.doc).unwrap();
        assert!(json.contains("\"offset\":[3.0,-2.0]") && !json.contains("offsets"), "{json}");
        assert_eq!(serde_json::from_str::<crate::model::Document>(&json).unwrap(), a.doc);
    }

    #[test]
    fn the_view_pans_with_z_shift_arrows_and_a_view_mode_and_stays_until_the_cursor_moves() {
        let mut a = app();
        let (x, _) = two(&mut a);
        a.view_size = (80, 24);
        a.camera = (0.0, 0.0);
        press(&mut a, "zl");
        assert_eq!(a.camera, (PAN_X, 0.0));
        press(&mut a, "2zj");
        assert_eq!(a.camera, (PAN_X, 2.0 * PAN_Y), "a count multiplies");
        press(&mut a, "zH");
        assert_eq!(a.camera, (PAN_X - 40.0, 2.0 * PAN_Y), "half the view");
        a.on_key(Stroke::shifted(KeyCode::Up).event());
        assert_eq!(a.camera, (PAN_X - 40.0, PAN_Y), "shift+arrow");
        assert_eq!(a.cursor, Some(x), "the cursor did not move");
        // A draw does not pull the view back to the cursor: the pan was on purpose.
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(80, 26)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        assert_eq!(a.camera.0, PAN_X - 40.0, "still where it was panned");
        // View mode: hjkl pan, the cursor stays; esc leaves the view where it is.
        press(&mut a, "zv");
        assert_eq!(a.whereami().mode, Mode::View);
        press(&mut a, "llj");
        assert_eq!(a.camera, (PAN_X - 40.0 + 2.0 * PAN_X, 2.0 * PAN_Y));
        press(&mut a, "K");
        assert_eq!(a.camera.1, 2.0 * PAN_Y - 11.0);
        assert_eq!(a.cursor, Some(x));
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.whereami().mode, Mode::Normal);
        press(&mut a, "l");
        assert_ne!(a.cursor, Some(x));
        assert!(!a.panned, "moving the cursor lets the view follow it again");
        a.pan(200.0, 0.0);
        press(&mut a, "h");
        assert!(a.camera.0 < 100.0, "and it does follow, once the cursor is off the screen: {:?}", a.camera);
    }

    #[test]
    fn visual_mode_picks_shapes_configures_what_they_share_moves_them_together_and_dd_deletes() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let z = a.doc.add(Topic, "invoice", 2.0, 20.0);
        let r = a.doc.connect(RelationKind::Publishes, x, z).unwrap();
        a.set_cursor(x);
        press(&mut a, "v");
        press(&mut a, "l ");
        assert_eq!(a.whereami().mode, Mode::Visual);
        assert_eq!(a.selection, vec![x, y]);
        // c: the sheet on the set, what they share, mixed where they differ.
        press(&mut a, "c");
        let sh = a.sheet.as_ref().unwrap();
        assert_eq!((sh.target, sh.picked.clone()), (Some(Target::Picked), vec![x, y]));
        press(&mut a, "jjj");
        assert_eq!(a.sheet.as_ref().unwrap().field().unwrap().name, "colour");
        press(&mut a, "l");
        assert!([x, y].iter().all(|&id| a.doc.element(id).unwrap().color.is_some()), "one l painted both");
        press(&mut a, "t");
        let f = a.sheet.as_ref().unwrap();
        assert!(f.field().unwrap().mixed && f.editing.as_deref() == Some(""), "mixed labels: typing starts blank");
        press(&mut a, "same");
        key(&mut a, KeyCode::Enter);
        assert!([x, y].iter().all(|&id| a.doc.element(id).unwrap().label == "same"));
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().label, "CRM", "one undo step for the set — last key: {}", a.last_resolved);
        assert_eq!(a.whereami().mode, Mode::Visual, "still picking");
        // The dialog on a picked set says so, and says where the shapes differ.
        press(&mut a, "c");
        key(&mut a, KeyCode::Tab);
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("2 shapes picked") && out.contains("mixed"), "{out}");
        key(&mut a, KeyCode::Esc);
        // HJKL move the set; the relation to the unpicked shape follows its moved end.
        let before = a.doc.end_points(a.doc.relation(r).unwrap()).unwrap();
        press(&mut a, "J");
        assert!([x, y].iter().all(|&id| a.doc.element(id).unwrap().y == 3.0));
        let after = a.doc.end_points(a.doc.relation(r).unwrap()).unwrap();
        assert_ne!(after.0, before.0, "the end on the moved shape moved");
        assert_eq!(a.doc.element(z).unwrap().y, 20.0, "the unpicked shape stayed");
        // dd deletes the set.
        press(&mut a, "d");
        assert!(matches!(a.confirm, Some(Confirm::DeletePicked)));
        press(&mut a, "d");
        assert_eq!(a.doc.elements.len(), 1);
        assert!(a.doc.relations.is_empty(), "and the relations on them");
    }

    #[test]
    fn angle_brackets_lean_a_shape_on_the_diagram_and_inside_it_and_the_sheet_has_the_field() {
        let mut a = app();
        let (x, _) = two(&mut a);
        press(&mut a, ">>");
        assert_eq!(a.doc.element(x).unwrap().skew, 2.0);
        press(&mut a, "3<");
        assert_eq!(a.doc.element(x).unwrap().skew, -1.0, "a count");
        press(&mut a, "}}");
        press(&mut a, "{");
        assert_eq!(a.doc.element(x).unwrap().skew_y, 1.0, "down and up");
        press(&mut a, "i");
        press(&mut a, ">");
        press(&mut a, "{");
        assert_eq!((a.doc.element(x).unwrap().skew, a.doc.element(x).unwrap().skew_y), (0.0, 0.0), "inside the shape too");
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().skew_y, 1.0, "each lean is one undo step");
        form::apply(&mut a.doc, Target::Element(x), "skew x", "4").unwrap();
        form::apply(&mut a.doc, Target::Element(x), "skew y", "0").unwrap();
        let e = a.doc.element(x).unwrap();
        let prims = crate::shapes::drawn(&a.doc.metadata.page, e, 0.0);
        let crate::shapes::CurvePrimitive::Lines(ls) = &prims[0] else { panic!() };
        assert_eq!(ls[0].0, (e.x - 2.0, e.y), "the outline leans: top-left two cells left");
        let json = serde_json::to_string(&a.doc).unwrap();
        assert!(json.contains("\"skew\":4.0") && !json.contains("skew_y"));
    }

    #[test]
    fn in_visual_mode_the_resize_keys_stretch_the_picked_set_places_and_sizes_together() {
        let mut a = app();
        let x = a.doc.add(Box, "a", 0.0, 0.0);
        let y = a.doc.add(Box, "b", 40.0, 10.0);
        let z = a.doc.add(Box, "c", 100.0, 0.0);
        a.set_cursor(x);
        let (w, h) = (a.doc.element(x).unwrap().w, a.doc.element(x).unwrap().h);
        press(&mut a, "v");
        a.selection = vec![x, y];
        // The set spans 0..40+w across; = grows that by four, scaling every place and size.
        press(&mut a, "=");
        let gw = 40.0 + w;
        let fx = (gw + BIG_STEP) / gw;
        let (ex, ey) = (a.doc.element(x).unwrap().clone(), a.doc.element(y).unwrap().clone());
        assert_eq!((ex.x, ex.w), (0.0, (w * fx).round()), "the first stays at the box's edge and widens");
        assert_eq!((ey.x, ey.w), ((40.0 * fx).round(), (w * fx).round()), "the second moves out and widens");
        assert_eq!((ex.y, ey.y, ex.h), (0.0, 10.0, h), "nothing changed down");
        assert_eq!(a.doc.element(z).unwrap().x, 100.0, "the unpicked shape stayed");
        press(&mut a, "2+");
        let gh = 10.0 + h;
        let fy = (gh + BIG_STEP) / gh;
        assert_eq!((a.doc.element(y).unwrap().y, a.doc.element(x).unwrap().h), ((10.0 * fy).round(), (h * fy).round()), "a count, down");
        press(&mut a, "u");
        press(&mut a, "u");
        assert_eq!((a.doc.element(y).unwrap().x, a.doc.element(y).unwrap().y), (40.0, 10.0), "each stretch is one undo step");
        for _ in 0..30 {
            press(&mut a, "-");
        }
        assert!(a.doc.element(x).unwrap().w >= 4.0 && a.doc.element(y).unwrap().x >= 0.0, "it stops before folding");
    }

    #[test]
    fn theme_switches_the_palette_keeps_the_choice_in_the_config_file_and_says_why() {
        let _theme = theme::test_lock();
        let _home = config_home();
        let dir = std::env::temp_dir().join(format!("shapes-theme-{}", std::process::id()));
        // SAFETY: `config_home` is held, so nothing else sets the variable or reads the
        // config through it while this does.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
        let mut a = app();
        two(&mut a);
        a.run_excmd("theme light".into());
        assert_eq!(theme::mode(), theme::Mode::Light);
        assert_eq!(theme::source(), theme::Source::Command);
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("kept")), "{:?}", a.status);
        assert_eq!(crate::config::load_from(&dir.join("shapes").join("config.json")).theme.as_deref(), Some("light"));
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(40, 20)].bg, theme::LIGHT.ground, "an empty cell is the palette's ground, not the terminal's");
        let label = buf.content.iter().find(|c| c.bg == theme::LIGHT.yellow).expect("the cursor's label sits on the light yellow");
        assert_eq!(label.fg, theme::LIGHT.inverse);
        assert!(buf.content.iter().any(|c| c.fg == theme::LIGHT.ink), "ordinary text is the light ink");
        assert!(!buf.content.iter().any(|c| c.fg == theme::DARK.ink || c.bg == theme::DARK.panel || c.fg == theme::DARK.dim), "nothing dark left on screen");
        a.run_excmd("theme".into());
        assert!(matches!(&a.status, Some((m, _)) if m.contains("light") && m.contains(":theme")), "{:?}", a.status);
        a.run_excmd("theme sideways".into());
        assert!(matches!(&a.status, Some((_, Tone::Bad))));
        a.run_excmd("theme dark".into());
        assert_eq!(theme::mode(), theme::Mode::Dark);
        assert!(a.debug_rows().iter().any(|(k, v)| *k == "theme" && v.contains("dark")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn p_opens_the_property_browser_and_its_keys_shape_an_object_type_s_rows() {
        let _theme = theme::test_lock();
        let mut a = app();
        on_layer(&mut a, View::Ontology);
        let x = a.doc.add(ShapeKind::ObjectType, "Airport", 2.0, 2.0);
        let plain = a.doc.add(ShapeKind::Box, "note", 40.0, 2.0);
        a.set_cursor(plain);
        press(&mut a, "P");
        assert!(a.props.is_none(), "a plain box has no rows");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("no rows")));
        a.set_cursor(x);
        let h0 = a.doc.element(x).unwrap().h;
        press(&mut a, "P");
        assert!(a.props.is_some());
        press(&mut a, "n");
        press(&mut a, "code");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "n");
        press(&mut a, "name");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "k");
        press(&mut a, "p");
        press(&mut a, "j");
        press(&mut a, "l");
        press(&mut a, "T");
        press(&mut a, "str");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "n");
        press(&mut a, "location");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "t");
        let e = a.doc.element(x).unwrap().clone();
        assert_eq!(e.properties.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["code", "name", "location"]);
        assert!(e.properties[0].primary_key && e.properties[1].title);
        assert_eq!(e.properties[2].base_type, crate::model::BaseType::Integer, "t cycles the type once");
        assert_eq!(e.h, h0, "the shape is the size it was: its schema is data, and is not drawn in it");
        press(&mut a, "K");
        assert_eq!(a.doc.element(x).unwrap().properties[1].name, "location", "K moves the row up");
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("Airport — schema: 3 properties") && out.contains("▾ schema · 3") && out.contains("⚿ code") && out.contains("✎ name"), "the schema dialog shows the rows, and the marker points down at it: {out}");
        // The rows are in the dialog and nowhere else: closed, none of them is on the screen.
        key(&mut a, KeyCode::Esc);
        assert!(a.props.is_none());
        term.draw(|f| a.draw(f)).unwrap();
        let closed: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(closed.contains("▸ schema · 3") && !closed.contains("⚿ code") && !closed.contains("location"), "the marker says there is a schema; the shape does not spell it out: {closed}");
        press(&mut a, "u");
        assert_eq!(a.doc.element(x).unwrap().properties[1].name, "name", "each change is one undo step");
        a.run_excmd("props".into());
        assert!(a.props.is_some(), ":props opens it too");
        a.run_excmd("lint".into());
        assert!(matches!(&a.status, Some((_, Tone::Good))), "a keyed, titled object type passes: {:?}", a.status);
        let f = a.doc.add(ShapeKind::ObjectType, "Flight", 40.0, 20.0);
        a.doc.connect(RelationKind::LinkType, x, f).unwrap();
        a.run_excmd("lint".into());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("Flight has no properties") && m.contains("1 more")), "the schema's checks reach :lint, counted: {:?}", a.status);
    }

    #[test]
    fn an_ontology_exports_its_reference_and_its_definition_and_lands_in_draw_io_as_its_shapes() {
        let mut a = app();
        on_layer(&mut a, View::Ontology);
        let x = a.doc.add(ShapeKind::ObjectType, "Airport", 2.0, 2.0);
        let y = a.doc.add(ShapeKind::Interface, "Place", 40.0, 2.0);
        let mut code = crate::model::Property::new("code");
        code.primary_key = true;
        a.doc.element_mut(x).unwrap().properties = vec![code];
        a.doc.element_mut(x).unwrap().status = crate::model::Status::Deprecated;
        a.doc.element_mut(y).unwrap().status = crate::model::Status::Experimental;
        a.doc.connect(RelationKind::Implements, x, y).unwrap();
        let dir = std::env::temp_dir().join(format!("shapes-ontology-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        a.run_excmd(format!("export {}", dir.join("o.md").display()));
        let md = std::fs::read_to_string(dir.join("o.md")).unwrap();
        assert!(md.contains("### Airport *(deprecated)*") && md.contains("| `code` | string | ⚿ |"), "{md}");
        a.run_excmd(format!("export {}", dir.join("o.json").display()));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("o.json")).unwrap()).unwrap();
        assert_eq!(v["objectTypes"][0]["primaryKey"], "code");
        assert_eq!(v["interfaces"][0]["status"], "experimental");
        let xml = crate::drawio_export::to_xml(&a.doc);
        // In a picture — draw.io's too — a type is its shape: the schema is in the reference
        // and the definition above, not spelled out in the box.
        assert!(!xml.contains("swimlane") && !xml.contains("code: string") && !xml.contains("parent=\"e0\""), "{xml}");
        assert!(xml.contains("Airport") && xml.contains("Place"), "the types are there: {xml}");
        assert!(xml.contains("opacity=50;"), "a deprecated type fades");
        let e = a.doc.element(x).unwrap();
        assert_eq!((e.tag(), e.tag_marked(true)), ("object ✗".into(), "object x".into()));
        assert_eq!(a.doc.element(y).unwrap().drawn_line(), crate::ontology::LineStyle::Solid, "an experimental type keeps its own outline");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_deprecated_type_and_row_wear_a_red_x_and_nothing_else_is_red() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = app();
        on_layer(&mut a, View::Ontology);
        let x = a.doc.add(ShapeKind::ObjectType, "Airport", 2.0, 2.0);
        let mut old = crate::model::Property::new("iata");
        old.status = crate::model::Status::Deprecated;
        let e = a.doc.element_mut(x).unwrap();
        e.properties = vec![crate::model::Property::new("code"), old];
        e.status = crate::model::Status::Deprecated;
        e.h = 10.0;
        a.cursor = None;
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let marks: Vec<_> = buf.content.iter().filter(|c| c.symbol() == "✗").collect();
        assert_eq!(marks.len(), 1, "on the diagram: one, on the type's tag — its rows are not drawn there");
        assert!(marks.iter().all(|c| c.fg == theme::t().red), "and red");
        assert!(!buf.content.iter().any(|c| c.symbol() == "†"), "the dagger is gone");
        // The deprecated row wears its own in the schema dialog, which is where rows are.
        a.set_cursor(x);
        press(&mut a, "P");
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let marks: Vec<_> = buf.content.iter().filter(|c| c.symbol() == "✗").collect();
        assert!(marks.len() >= 2, "the tag's, and the row's in the dialog: {}", marks.len());
        assert!(marks.iter().all(|c| c.fg == theme::t().red), "all red");
    }

    #[test]
    fn ink_switches_between_line_art_and_braille_and_keeps_the_choice() {
        let _home = config_home();
        let dir = std::env::temp_dir().join(format!("shapes-ink-{}", std::process::id()));
        // SAFETY: `config_home` is held, so nothing else sets the variable or reads the
        // config through it while this does.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
        let mut a = app();
        two(&mut a);
        a.run_excmd("ink lines".into());
        assert_eq!(wire::ink(), wire::Ink::Lines);
        assert_eq!(crate::config::load_from(&dir.join("shapes").join("config.json")).ink.as_deref(), Some("lines"));
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("┌") && out.contains("┘") && !out.chars().any(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch)), "line art, no braille: {out}");
        a.run_excmd("ink braille".into());
        assert_eq!(wire::ink(), wire::Ink::Braille);
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.chars().any(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch)), "braille again");
        a.run_excmd("ink".into());
        assert!(matches!(&a.status, Some((m, _)) if m.contains("braille")));
        a.run_excmd("ink crayon".into());
        assert!(matches!(&a.status, Some((_, Tone::Bad))));
        a.run_excmd("ink lines".into());
        // The glyph tier is kept the same way. Only `basic` is asked for here: the tier is
        // one setting for the whole process, and every other test's screen is drawn with it.
        a.run_excmd("glyphs basic".into());
        assert_eq!((wire::glyphs(), wire::glyphs_said()), (wire::Glyphs::Basic, wire::Said::Command));
        assert_eq!(crate::config::load_from(&dir.join("shapes").join("config.json")).glyphs.as_deref(), Some("basic"));
        a.run_excmd("glyphs".into());
        assert!(matches!(&a.status, Some((m, _)) if m.contains("basic") && m.contains(":glyphs")), "which, and who said so: {:?}", a.status);
        a.run_excmd("glyphs fancy".into());
        assert!(matches!(&a.status, Some((_, Tone::Bad))));
        assert_eq!(crate::config::load_from(&dir.join("shapes").join("config.json")).glyphs.as_deref(), Some("basic"), "a word that is not a tier changes nothing");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn g_wraps_a_picked_set_gp_goes_up_to_it_and_gu_dissolves_it() {
        let mut a = app();
        let (x, y) = two(&mut a);
        let outside = a.doc.add(Topic, "invoice", 90.0, 40.0);
        press(&mut a, "v");
        a.selection = vec![x, y];
        press(&mut a, "g");
        assert!(!a.visual && a.selection.is_empty(), "picking is over");
        let g = a.cursor.expect("the cursor is on the new grouping");
        assert_eq!(a.doc.element(g).unwrap().kind, ShapeKind::System, "on the application layer, the box is a system");
        assert_eq!(a.whereami().mode, Mode::Insert, "type its name");
        press(&mut a, "Sales");
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.doc.element(g).unwrap().label, "Sales");
        // It holds what it was drawn round, and nothing else.
        let mut members = a.doc.members(g);
        members.sort();
        assert_eq!(members, vec![x, y]);
        assert!(!members.contains(&outside));
        assert_eq!(a.doc.elements_in_order()[0].id, g, "the box is behind what it holds");
        // It moves them with it.
        let before = a.doc.element(x).unwrap().y;
        press(&mut a, "J");
        assert_eq!(a.doc.element(x).unwrap().y, before + 1.0);
        assert_eq!(a.doc.element(outside).unwrap().y, 40.0, "and nothing else");
        // gp goes up to it from a member; gu dissolves it and leaves them.
        a.set_cursor(x);
        assert!(a.whereami().in_group);
        press(&mut a, "gp");
        assert_eq!(a.cursor, Some(g));
        let (px, py) = (a.doc.element(x).unwrap().x, a.doc.element(x).unwrap().y);
        press(&mut a, "gu");
        assert!(a.doc.element(g).is_none());
        assert_eq!(a.doc.elements.len(), 3, "what was inside stays");
        assert_eq!((a.doc.element(x).unwrap().x, a.doc.element(x).unwrap().y), (px, py), "where it was");
        press(&mut a, "u");
        assert!(a.doc.element(g).is_some(), "one undo step");
        a.set_cursor(outside);
        assert!(!a.whereami().in_group);
        press(&mut a, "gu");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("on a grouping")));
    }

    #[test]
    fn a_frame_renders_every_surface_without_panicking() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let mut a = App::new();
        term.draw(|f| a.draw(f)).unwrap();
        a.loading = false;
        a.run_excmd("idiom stack".into());
        a.run_excmd("idiom motivation".into());
        term.draw(|f| a.draw(f)).unwrap();
        press(&mut a, "?");
        term.draw(|f| a.draw(f)).unwrap();
        key(&mut a, KeyCode::Esc);
        press(&mut a, ":add");
        term.draw(|f| a.draw(f)).unwrap();
        key(&mut a, KeyCode::Enter);
        term.draw(|f| a.draw(f)).unwrap();
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Enter);
        press(&mut a, "l");
        key(&mut a, KeyCode::Enter);
        term.draw(|f| a.draw(f)).unwrap();
        key(&mut a, KeyCode::Esc);
        a.run_excmd("help".into());
        term.draw(|f| a.draw(f)).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("contents"));
    }

    // ─── the workbench ──────────────────────────────────────────────────────

    /// A workbench for one test: a scratch folder to be it, and the config file pointed at
    /// another — opening a workbench remembers it, and without this that would be written
    /// into the config of whoever runs the tests. `config_home` is held for as long as this
    /// lives, since where the config file is is one variable for the whole process; both
    /// folders go when it is dropped.
    struct Bench {
        root: PathBuf,
        config: PathBuf,
        _home: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.root).ok();
            std::fs::remove_dir_all(&self.config).ok();
        }
    }

    fn bench(tag: &str) -> Bench {
        let _home = config_home();
        let config = std::env::temp_dir().join(format!("shapes-wb-{tag}-config-{}", std::process::id()));
        let root = std::env::temp_dir().join(format!("shapes-wb-{tag}-{}", std::process::id()));
        for dir in [&config, &root] {
            std::fs::remove_dir_all(dir).ok();
        }
        std::fs::create_dir_all(&root).unwrap();
        // SAFETY: `config_home` is held, so nothing else sets the variable or reads the
        // config through it while this test does.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &config) };
        // As the app has it once it is open: with every link on the way to it followed.
        Bench { root: root.canonicalize().unwrap(), config, _home }
    }

    /// A file of one tab in a workbench: an ontology diagram holding these object types.
    fn diagram_of(path: &std::path::Path, types: &[&str]) {
        let mut doc = crate::model::Document::on(View::Ontology);
        for (i, name) in types.iter().enumerate() {
            doc.add(ObjectType, *name, i as f64 * 20.0, 0.0);
        }
        persistence::save(&Workspace::single("as saved".into(), doc), path).unwrap();
    }

    /// `j` until the workbench's cursor is on the row of this name.
    fn walk_to(a: &mut App, name: &str) {
        for _ in 0..a.workbench.as_ref().unwrap().count(a.registry.as_ref()) {
            if a.workbench.as_ref().unwrap().selected(a.registry.as_ref()).is_some_and(|r| r.name == name) {
                return;
            }
            press(a, "j");
        }
        panic!("no row named {name} in the workbench");
    }

    /// The app drawn at a size, a string a row.
    fn rows_on_screen(a: &mut App, w: u16, h: u16) -> Vec<String> {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer();
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect()).collect()
    }

    #[test]
    fn the_start_dialog_offers_a_remembered_workbench_and_opens_it() {
        let wb = bench("start");
        let mut a = App::new();
        // What `main` hands over from the config file, before the first key.
        a.remember_workbenches(vec![wb.root.display().to_string()]);
        press(&mut a, ":");
        assert_eq!(a.start.as_ref().unwrap().workbenches, vec![wb.root.clone()], "the dialog is given what the app remembers");
        press(&mut a, "w");
        assert_eq!(a.start.as_ref().unwrap().choice, start::Choice::Workbench);
        key(&mut a, KeyCode::Enter); // into the right half
        key(&mut a, KeyCode::Enter); // the one remembered workbench
        assert!(a.start.is_none(), "picking a workbench closes the dialog, as any other choice does");
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(wb.root.clone()), "and opens it");
    }

    #[test]
    fn a_colon_typed_into_the_start_dialog_s_folder_is_the_folder_s_and_not_the_command_line() {
        let _wb = bench("startcolon");
        let mut a = App::new();
        press(&mut a, ":");
        press(&mut a, "w");
        key(&mut a, KeyCode::Enter);
        // A Windows path, on whatever machine the test runs.
        press(&mut a, "C:\\team");
        assert!(a.cmdline.is_none(), "the command line is not raised");
        assert_eq!(a.start.as_ref().expect("the dialog stays").bench, "C:\\team");
        // Off the field, `:` is the command line as before.
        key(&mut a, KeyCode::Tab);
        press(&mut a, ":");
        assert!(a.start.is_none() && a.cmdline.is_some());
    }

    #[test]
    fn a_folder_typed_at_the_start_dialog_is_made_opened_as_the_workbench_and_remembered() {
        let wb = bench("startnew");
        let new = wb.root.join("team").join("architecture");
        let mut a = App::new();
        press(&mut a, ":");
        press(&mut a, "w");
        key(&mut a, KeyCode::Enter); // into the right half: nothing opened before, so the folder
        assert_eq!(a.start.as_ref().unwrap().bench_focus, start::BenchFocus::Folder);
        // Nothing typed: it says what is wanted, and the dialog stays.
        key(&mut a, KeyCode::Enter);
        assert!(a.start.as_ref().is_some_and(|s| s.error.as_deref().is_some_and(|e| e.contains("type a folder"))));
        press(&mut a, &new.display().to_string());
        assert!(!new.exists(), "typing makes nothing");
        // What the pointer rests on in the dialog is what a click takes: the folder is one.
        let buf = frame(&mut a);
        let (rect, _) = a.start.as_ref().unwrap().drawn.borrow().iter().copied().find(|(_, h)| *h == start::Hit::BenchFolder).expect("the folder is drawn, and can be clicked");
        let line = |y: u16| -> String { (rect.x..rect.right()).map(|x| buf[(x, y)].symbol().to_string()).collect() };
        assert!(line(rect.y).contains("folder") && line(rect.y).trim_end().ends_with("architecture█"), "however long the path, its end and the cursor are on the row: {:?}", line(rect.y));
        assert!(line(rect.y + 1).trim_end().ends_with("architecture — new"), "and under it, that the folder is not there yet: {:?}", line(rect.y + 1));
        key(&mut a, KeyCode::Enter);
        assert!(a.start.is_none(), "the dialog closes, as on any other choice");
        assert!(new.is_dir(), "the folder is made, and those on the way to it");
        let root = new.canonicalize().unwrap();
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(root.clone()), "and is the workbench, docked");
        assert_eq!(crate::config::load().workbenches, vec![root.display().to_string()], "and remembered: next time it is on the list");
        // And next time it is: the keyboard comes in on the ones opened before.
        let mut b = App::new();
        b.remember_workbenches(crate::config::load().workbenches);
        press(&mut b, ":");
        press(&mut b, "w");
        key(&mut b, KeyCode::Enter);
        assert_eq!(b.start.as_ref().unwrap().bench_focus, start::BenchFocus::Opened);
        key(&mut b, KeyCode::Enter);
        assert_eq!(b.workbench.as_ref().unwrap().root, Some(root));
    }

    #[test]
    fn workbench_with_a_tilde_goes_home_rather_than_making_a_folder_called_tilde() {
        // The reading of what was typed is `workbench::typed_folder`, and has its own test
        // with a home given to it; this is that `:workbench` asks it at all.
        let wb = bench("typed");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.join("made").display()));
        assert!(wb.root.join("made").is_dir(), "a path is made as before");
        assert!(!std::env::current_dir().unwrap().join("~").exists(), "and nothing here is called ~");
    }

    #[test]
    fn workbench_on_an_existing_file_says_so_clearly_instead_of_a_raw_os_error() {
        let wb = bench("file");
        let file = wb.root.join("diagram.json");
        std::fs::write(&file, "{}").unwrap();
        let mut a = app();
        a.run_excmd(format!("workbench {}", file.display()));
        assert!(a.workbench.is_none(), "refused, not opened as if it were an empty folder of that name");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("is a file") && m.contains(":open")), "{:?}", a.status);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}", "and the file itself is untouched");
        assert!(!wb.config.exists(), "nor is a file remembered as a workbench");
    }

    #[test]
    fn closing_and_reopening_the_workbench_panel_returns_to_the_same_one_without_asking() {
        let wb = bench("onesession");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(wb.root.clone()));
        a.run_excmd("workbench".into());
        assert!(a.workbench.is_none(), "bare, it hides the panel");
        // A session that had never been in one would be shown the list to pick from here;
        // one session, one workbench means it goes straight back in.
        a.run_excmd("wb".into());
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(wb.root.clone()), "the same one again, and no list to pick from");
    }

    #[test]
    fn shift_w_toggles_the_workbench_open_and_closed_the_same_as_bare_workbench() {
        let wb = bench("shiftw");
        let mut a = app();
        // No workbench this session and none remembered: the refusal a bare :workbench gives.
        press(&mut a, "W");
        assert!(a.workbench.is_none());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("usage")), "{:?}", a.status);

        a.run_excmd(format!("workbench {}", wb.root.display()));
        press(&mut a, "W");
        assert!(a.workbench.is_none(), "W hides it, from inside it");
        press(&mut a, "W");
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(wb.root.clone()), "and W, from the diagram, brings the same one back");

        // A later session, with none of its own yet, is offered the ones opened before.
        let mut b = app();
        b.remember_workbenches(crate::config::load().workbenches);
        press(&mut b, "W");
        let st = b.workbench.as_ref().unwrap();
        assert_eq!((st.root.clone(), st.recents.clone()), (None, vec![wb.root.clone()]), "a list to pick from, not a folder yet");
        key(&mut b, KeyCode::Enter);
        assert_eq!(b.workbench.as_ref().unwrap().root, Some(wb.root.clone()), "enter opens the one picked");
    }

    #[test]
    fn w_toggling_the_workbench_keeps_the_cursor_open_folders_and_filter_where_they_were() {
        let wb = bench("remember");
        std::fs::create_dir_all(wb.root.join("Billing")).unwrap();
        crate::workbench::new_diagram(&wb.root.join("Billing"), "Overview", View::default()).unwrap();
        crate::workbench::new_diagram(&wb.root.join("Billing"), "Invoices", View::default()).unwrap();
        crate::workbench::new_diagram(&wb.root, "Top Level", View::default()).unwrap();

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        // Billing sorts before the diagram beside it: unfold it, narrow to one of the two
        // inside, and stand on that — the place coming back has to be, not the top.
        key(&mut a, KeyCode::Right);
        press(&mut a, "/over");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "j");
        assert_eq!(a.workbench.as_ref().unwrap().selected(a.registry.as_ref()).map(|r| r.name), Some("Overview.json".into()));

        press(&mut a, "W");
        assert!(a.workbench.is_none());
        // Something made on disk while the panel was hidden is there when it comes back.
        crate::workbench::new_diagram(&wb.root.join("Billing"), "Overdue", View::default()).unwrap();
        press(&mut a, "W");
        let st = a.workbench.as_ref().unwrap();
        assert_eq!(st.filter, "over", "the search is still narrowing it");
        let names: Vec<String> = st.rows(a.registry.as_ref()).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Billing", "Overdue.json", "Overview.json"], "and the folder was read again");
        assert_eq!(st.sel, 1, "the cursor is where it was, not back at the top");
        // With the search cleared, Billing is open because it was unfolded, not because a
        // search forces every folder on the way to a match open.
        key(&mut a, KeyCode::Esc);
        let rows = a.workbench.as_ref().unwrap().rows(a.registry.as_ref());
        assert!(matches!(rows[0].kind, workbench::RowKind::Folder { expanded: true }), "Billing is still unfolded");
        assert_eq!(rows.len(), 5, "its three diagrams under it, and the one beside it");
    }

    #[test]
    fn opening_a_diagram_from_the_workbench_opens_a_tab_closes_the_panel_and_shows_its_real_shapes() {
        let wb = bench("openclose");
        // A real saved diagram: two object types and the link between them — the shapes
        // this has to see after opening it, not a count.
        let mut doc = crate::model::Document::on(View::Ontology);
        let asset = doc.add(ObjectType, "Asset", 0.0, 0.0);
        let location = doc.add(ObjectType, "Asset Location", 20.0, 0.0);
        doc.connect(RelationKind::LinkType, location, asset).unwrap();
        persistence::save(&Workspace::single("as saved".into(), doc), &wb.root.join("assets.json")).unwrap();

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        walk_to(&mut a, "assets.json");
        key(&mut a, KeyCode::Enter);

        // A tab named after the file — the name a one-tab file carries inside is not what
        // matters. The tab the session started with was still blank, so it is replaced
        // rather than left under a second one.
        assert_eq!(a.tabs.len(), 1, "the blank starting tab is replaced, not added to");
        assert_eq!(a.tab_name(), "assets");
        assert!(a.workbench.is_none(), "the panel closes once there is something to look at");
        assert_eq!(a.doc.metadata.view, View::Ontology, "on the layer that was showing when it was saved");
        let drawn: Vec<(String, ShapeKind)> = a.doc.elements.iter().map(|e| (e.display(), e.kind)).collect();
        assert_eq!(drawn, [("Asset".to_string(), ObjectType), ("Asset Location".to_string(), ObjectType)]);
        assert_eq!(a.doc.relations.iter().map(|r| r.kind).collect::<Vec<_>>(), [RelationKind::LinkType]);
        assert!(!a.dirty(), "what was opened is what is on disk: there is nothing unsaved to ask about on the way out");
        assert!(a.path.is_none(), "and it is the tab that knows its file, not the session");
    }

    #[test]
    fn opening_from_the_workbench_adds_to_unsaved_work_without_asking_and_leaves_it_unsaved() {
        let wb = bench("additive");
        diagram_of(&wb.root.join("assets.json"), &["Asset"]);
        let mut a = app();
        let (crm, _) = two(&mut a);
        assert!(a.dirty());
        a.run_excmd(format!("workbench {}", wb.root.display()));
        walk_to(&mut a, "assets.json");
        key(&mut a, KeyCode::Enter);
        assert!(a.confirm.is_none(), "nothing is replaced, so there is nothing to ask");
        assert_eq!((a.tabs.len(), a.tab_name()), (2, "assets"), "beside the tab with work on it, which is not blank and stays");
        assert!(a.dirty(), "and the work that was unsaved still is");
        a.switch_tab(0);
        assert!(a.doc.element(crm).is_some(), "the first tab is as it was left");
    }

    #[test]
    fn a_search_narrows_the_workbench_and_esc_backs_off_one_step_at_a_time() {
        let wb = bench("search");
        std::fs::create_dir_all(wb.root.join("Billing")).unwrap();
        diagram_of(&wb.root.join("Billing").join("invoice.json"), &[]);
        diagram_of(&wb.root.join("readme.json"), &[]);

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        assert_eq!(a.workbench.as_ref().unwrap().count(a.registry.as_ref()), 2, "Billing folded to one row, and the diagram beside it");

        // While it is typed, letters are the search's: `n` here is not a new diagram.
        press(&mut a, "/inv");
        assert!(a.workbench.as_ref().unwrap().editing.is_none());
        press(&mut a, "oice");
        key(&mut a, KeyCode::Enter);
        let names: Vec<String> = a.workbench.as_ref().unwrap().rows(a.registry.as_ref()).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Billing", "invoice.json"], "Billing opened on the way to the match, the match, and readme.json gone");
        // Kept, the keys are commands again, on the narrowed list.
        press(&mut a, "j");
        assert_eq!(a.workbench.as_ref().unwrap().sel, 1);

        // A row in hand, then the search, then the panel: esc lets go of one at a time.
        press(&mut a, "m");
        key(&mut a, KeyCode::Esc);
        let st = a.workbench.as_ref().unwrap();
        assert!(st.grabbed.is_none() && st.filter == "invoice", "the first esc only lets go of the row");
        key(&mut a, KeyCode::Esc);
        assert!(a.workbench.as_ref().is_some_and(|st| st.filter.is_empty()), "the second clears the search, and the panel stays");
        key(&mut a, KeyCode::Esc);
        assert!(a.workbench.is_none(), "and with nothing left to back out of, esc closes it");
    }

    #[test]
    fn ctrl_d_and_u_page_the_workbench_a_screen_at_a_time_clamped_not_wrapped() {
        let wb = bench("page");
        for i in 0..40 {
            diagram_of(&wb.root.join(format!("diagram-{i:02}.json")), &[]);
        }
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        let n = a.workbench.as_ref().unwrap().count(a.registry.as_ref());
        assert_eq!(n, 40);

        rows_on_screen(&mut a, 120, 30);
        let page = a.workbench.as_ref().unwrap().page_size(a.workbench_area.unwrap());
        assert_eq!(page, 25, "the terminal's thirty rows, less the header's two and the footer and the panel's title and hint");

        a.on_key(Stroke::ctrl('d').event());
        assert_eq!(a.workbench.as_ref().unwrap().sel, page, "one screen down");
        assert!(a.confirm.is_none(), "^d is the page, not d — nothing is being deleted");
        a.on_key(Stroke::ctrl('u').event());
        assert_eq!(a.workbench.as_ref().unwrap().sel, 0, "and back to the top");
        a.on_key(Stroke::ctrl('u').event());
        assert_eq!(a.workbench.as_ref().unwrap().sel, 0, "where it stops");
        for _ in 0..(n / page + 2) {
            a.on_key(Stroke::ctrl('d').event());
        }
        assert_eq!(a.workbench.as_ref().unwrap().sel, n - 1, "stopped at the last row, not come round as j does");
        press(&mut a, "j");
        assert_eq!(a.workbench.as_ref().unwrap().sel, 0, "which j does");
    }

    #[test]
    fn quitting_with_two_workbench_diagrams_open_restores_both_and_the_current_one_next_time_but_never_on_a_mere_reopen() {
        let wb = bench("restore");
        diagram_of(&wb.root.join("a.json"), &["Order"]);
        diagram_of(&wb.root.join("b.json"), &["Customer"]);

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        walk_to(&mut a, "a.json");
        key(&mut a, KeyCode::Enter);
        assert!(a.workbench.is_none(), "opening from the workbench closes the panel");
        // Raising the panel on the same workbench must leave the tabs alone.
        press(&mut a, "W");
        walk_to(&mut a, "b.json");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.tabs.len(), 2, "both open, the second beside the first rather than in its place");
        press(&mut a, "gT");
        assert_eq!(a.tab_name(), "a", "standing on a — the one that should come back in front");

        a.persist_workbench_session();
        let session = crate::config::workbench_session(&wb.root).expect("something was open at quit");
        assert_eq!(session.tabs, [wb.root.join("a.json").display().to_string(), wb.root.join("b.json").display().to_string()]);
        assert_eq!(session.current, Some(wb.root.join("a.json").display().to_string()));

        // A fresh process, later: opening this workbench for the first time in the session
        // restores both and lands on the one that was in front — asked for, since this is
        // the :workbench command, and said on the status line.
        let mut b = app();
        b.run_excmd(format!("workbench {}", wb.root.display()));
        assert_eq!(b.tabs.len(), 2, "the session's blank starting tab gave way to the first one restored");
        assert!(b.workbench.is_some(), "the panel is up: coming into a workbench is coming to its folder");
        assert_eq!(b.tab_name(), "a");
        assert!(matches!(&b.status, Some((m, Tone::Good)) if m.contains("restored 2 diagrams")), "{:?}", b.status);
        assert!(!b.dirty(), "and what came back is what is on disk");
        press(&mut b, "W");

        // Raising the panel on this same workbench again — W, a bare :workbench — must not
        // restore again: it would put a back in front after b had been turned to.
        press(&mut b, "gt");
        press(&mut b, "WW");
        assert!(b.workbench.is_none());
        assert_eq!(b.tabs.len(), 2, "no second copy of either");
        assert_eq!(b.tab_name(), "b", "standing on b survived the panel coming and going");

        // Quitting with every one of them closed is remembered too: nothing comes back.
        b.run_excmd("tabclose!".into());
        b.run_excmd("new!".into());
        b.persist_workbench_session();
        assert_eq!(crate::config::workbench_session(&wb.root), None);
        let mut c = app();
        c.run_excmd(format!("workbench {}", wb.root.display()));
        assert!(c.workbench.is_some() && c.tabs.len() == 1, "the panel, and the tab the session started with");
    }

    #[test]
    fn a_diagram_deleted_since_the_last_quit_is_not_said_to_have_come_back() {
        let wb = bench("gone");
        diagram_of(&wb.root.join("a.json"), &["Order"]);
        crate::config::save_workbench_session(&wb.root, vec![wb.root.join("a.json").display().to_string()], None).unwrap();
        std::fs::remove_file(wb.root.join("a.json")).unwrap();
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        assert!(a.workbench.is_some(), "the panel stays up: there is nothing to land on");
        assert_eq!(a.tabs.len(), 1);
        assert!(matches!(&a.status, Some((m, _)) if m.contains("no longer there") && !m.contains("restored")), "{:?}", a.status);
    }

    #[test]
    fn bare_w_on_a_workbench_tab_saves_back_to_its_own_file_without_asking_and_keeps_its_siblings() {
        let wb = bench("savepath");
        // A file of two tabs: "diagram 1", empty, and "Asset", holding one — the second the
        // one that was showing.
        let mut asset = crate::model::Document::on(View::Ontology);
        asset.add(ObjectType, "Asset", 0.0, 0.0);
        let path = wb.root.join("oneos.json");
        let ws = Workspace { current: 1, tabs: vec![Tab::new("diagram 1", View::default()), Tab::holding("Asset", asset)], ..Workspace::new() };
        persistence::save(&ws, &path).unwrap();

        let mut a = app();
        // A tab of the session's own, with work on it, that is not the file's to keep.
        two(&mut a);
        a.run_excmd(format!("workbench {}", wb.root.display()));
        walk_to(&mut a, "oneos.json");
        key(&mut a, KeyCode::Enter);
        assert_eq!((a.tabs.len(), a.tab_name()), (3, "Asset"), "both of its tabs, beside the session's, on the one that was showing");

        // Something new on the tab in front, then a bare :w.
        a.run_excmd("add object-type".into());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("w".into());
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("saved") && m.contains("oneos.json")), "saved with no path asked for — the tab knew where it came from: {:?}", a.status);

        let reloaded = persistence::load(&path).unwrap();
        assert_eq!(reloaded.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["diagram 1", "Asset"], "its empty sibling is still there, and the session's own tab is not");
        assert_eq!(reloaded.tabs[1].current().elements.len(), 2, "Asset, and the one just drawn");
        assert_eq!(reloaded.current, 1, "showing the tab that was in front");
    }

    #[test]
    fn opening_a_multi_tab_workbench_file_whose_first_tab_is_named_diagram_1_still_loads_its_real_content() {
        // The bug this guards: a file whose first tab has the name every fresh session's
        // blank tab has. Finding the file's tabs by name found that blank tab and turned to
        // it, and the file was never read.
        let wb = bench("multitab");
        let mut asset = crate::model::Document::on(View::Ontology);
        asset.add(ObjectType, "Asset", 0.0, 0.0);
        let ws = Workspace { current: 1, tabs: vec![Tab::new("diagram 1", View::Freeform), Tab::holding("Asset", asset)], ..Workspace::new() };
        persistence::save(&ws, &wb.root.join("oneos_arch_workbench.json")).unwrap();

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        assert_eq!((a.tabs.len(), a.tab_name()), (1, "diagram 1"), "only the tab the session started with so far");
        walk_to(&mut a, "oneos_arch_workbench.json");
        key(&mut a, KeyCode::Enter);

        assert_eq!(a.tabs.len(), 2, "the file's two tabs — the blank one the session started with gave way to them");
        assert_eq!(a.tab_name(), "Asset", "on the second of them, which was the one showing");
        assert_eq!(a.doc.elements.iter().map(|e| e.display()).collect::<Vec<_>>(), ["Asset"], "what the file holds, not nothing");
        press(&mut a, "gT");
        assert_eq!((a.tab_name(), a.layers().0.len()), ("diagram 1", 1), "and its own diagram 1, a whiteboard, beside it");
    }

    #[test]
    fn the_workbench_s_right_edge_is_dragged_to_set_its_width_and_the_width_is_kept_in_the_config() {
        let wb = bench("width");
        let config = wb.root.join("config.json");
        let mut a = app();
        a.config_file = Some(config.clone());
        a.run_excmd(format!("workbench {}", wb.root.display()));
        drawn(&mut a);
        let area = a.workbench_area.unwrap();
        assert_eq!(area.width, workbench::WIDTH, "its width until it is dragged");
        let edge = area.right() - 1;
        // Over the edge the pointer asks to be a resizer, and the whole edge is tinted.
        assert_eq!(a.pointer_shape(), Pointer::Plain);
        mouse(&mut a, MouseEventKind::Moved, edge, 10);
        assert_eq!(a.pointer_shape(), Pointer::Resize);
        assert_eq!(a.pointed(), Some(Rect { x: edge, y: area.y + 1, width: 1, height: area.height - 1 }));
        mouse(&mut a, MouseEventKind::Moved, edge - 1, 10);
        assert_eq!(a.pointer_shape(), Pointer::Plain, "and beside it, it does not");
        // Dragged, the panel is as wide as where the pointer is; nothing is written yet.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), edge, 10);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 59, 12);
        drawn(&mut a);
        assert_eq!(a.workbench_area.map(|r| r.width), Some(60));
        assert_eq!(a.pointer_shape(), Pointer::Resize, "in hand, wherever the pointer has got to");
        assert!(a.workbench.is_some() && !config.exists(), "the panel stays, and a drag half done writes nothing");
        // Let go, it is kept — and only the width: what else the file holds is as it was.
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 59, 12);
        assert_eq!(crate::config::load_from(&config).workbench_width, Some(60));
        assert_eq!(a.pointer_shape(), Pointer::Resize, "the pointer is still on the edge");
        // No narrower than its rows can be read in, and the diagram beside it keeps some room.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 59, 10);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 2, 10);
        assert_eq!(a.bench_width, workbench::MIN_WIDTH);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 139, 10);
        assert_eq!(a.bench_width, 140 - workbench::LEAVES);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 139, 10);
        assert_eq!(crate::config::load_from(&config).workbench_width, Some(140 - workbench::LEAVES));
        // The next run starts at the width the file has.
        let mut b = app();
        b.remember_bench_width(crate::config::load_from(&config).workbench_width);
        b.run_excmd(format!("workbench {}", wb.root.display()));
        drawn(&mut b);
        assert_eq!(b.workbench_area.map(|r| r.width), Some(140 - workbench::LEAVES));
        // With no config file named, nothing is written anywhere.
        let mut c = app();
        c.run_excmd(format!("workbench {}", wb.root.display()));
        drawn(&mut c);
        mouse(&mut c, MouseEventKind::Down(MouseButton::Left), edge, 10);
        mouse(&mut c, MouseEventKind::Drag(MouseButton::Left), 50, 10);
        mouse(&mut c, MouseEventKind::Up(MouseButton::Left), 50, 10);
        assert!(c.bench_width == 51 && !matches!(c.status, Some((_, Tone::Bad))), "{:?}", c.status);
    }

    #[test]
    fn the_workbench_is_down_the_left_docked_only_when_pinned_and_opening_the_same_diagram_twice_switches_instead_of_duplicating() {
        let wb = bench("key");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));

        // A new diagram, named as typed — opened at once, in front, the panel closed: not
        // left for a second enter on its row.
        // It is asked for on the new tab's dialog, and nothing is made without a name.
        press(&mut a, "n");
        assert!(a.tabpick.as_ref().is_some_and(|p| matches!(p.makes, tabpick::Makes::FileIn(_))) && a.workbench.as_ref().unwrap().editing.is_none());
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.tabpick.as_ref().and_then(|p| p.error.as_deref()), Some("type a name"));
        press(&mut a, "Checkout Flow");
        key(&mut a, KeyCode::Enter);
        assert!(a.tabpick.is_none(), "{:?}", a.status);
        assert!(wb.root.join("Checkout Flow.json").exists());
        assert_eq!(a.tabs.len(), 1, "the blank starting tab is replaced, not added to");
        assert_eq!(a.tab_name(), "Checkout Flow");
        assert!(a.workbench.is_none(), "the panel closes — go and draw on it");
        assert_eq!(a.tabs[a.tab].source, Some(wb.root.join("Checkout Flow.json")), "and it knows where :w puts it back");

        // The panel again, and enter on the same row: the tab already open, not another.
        a.run_excmd("workbench".into());
        walk_to(&mut a, "Checkout Flow.json");
        key(&mut a, KeyCode::Enter);
        assert_eq!((a.tabs.len(), a.tab_name()), (1, "Checkout Flow"), "still the one");
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("already open")), "{:?}", a.status);
        assert!(a.workbench.is_none());

        // Not pinned, the panel lies over the diagram, which stays where it was: a panel
        // that comes and goes does not shove the picture aside and back.
        a.run_excmd("workbench".into());
        let rows = rows_on_screen(&mut a, 120, 30);
        assert_eq!((a.view_origin.0, a.view_size.0), (0, 120), "the diagram has the whole width, under the panel");
        assert!(rows[2].starts_with(" workbench — "), "{}", rows[2]);
        assert_eq!(a.workbench_area.map(|r| (r.x, r.width)), Some((0, workbench::WIDTH)), "down the left, over it");
        // Pinned, it holds its own column, whatever the terminal's width, and the diagram
        // has what is left.
        press(&mut a, "P");
        let rows = rows_on_screen(&mut a, 120, 30);
        assert_eq!(a.view_origin.0, workbench::WIDTH, "the diagram starts where the workbench's column ends");
        assert_eq!(a.view_size.0, 120 - workbench::WIDTH, "and has what is left");
        assert!(rows[2].starts_with(" workbench — "), "{}", rows[2]);
        rows_on_screen(&mut a, 30, 20);
        assert_eq!((a.workbench_area.map(|r| r.width), a.view_size.0), (Some(30), 0), "narrower than the panel, it is the diagram that gives way");
        // And the panel is named among what is up, for a bug report.
        assert!(a.debug_rows().iter().any(|(name, value)| *name == "panels" && value.contains("workbench")));
    }

    #[test]
    fn a_workbench_path_with_redundant_components_is_remembered_canonically() {
        // `:workbench .` was once remembered as ".", which means another folder every time
        // the app is started somewhere else.
        let wb = bench("canon");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.join("sub").join("..").display()));
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(wb.root.clone()), "made absolute, not kept as typed");
        assert_eq!(crate::config::load().workbenches, [wb.root.display().to_string()], "and remembered that way");
        assert_eq!(a.workbenches, std::slice::from_ref(&wb.root), "by the app as by the file");
        // Opened again by another spelling, it is the same workbench: once in the list, and
        // the session is still in it rather than switching to it.
        a.run_excmd(format!("workbench {}/", wb.root.display()));
        assert_eq!(crate::config::load().workbenches.len(), 1);
    }

    #[test]
    fn the_workbench_makes_renames_moves_and_deletes_on_disk_and_asks_before_it_deletes() {
        let wb = bench("crud");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));

        // N: a folder, in the root while nothing is selected. A name is needed.
        press(&mut a, "N");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("needs a name")), "{:?}", a.status);
        press(&mut a, "NBilling");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "NArchive");
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("Billing").is_dir() && wb.root.join("Billing").join("Archive").is_dir(), "the second went into the folder the cursor was on");
        assert!(a.workbench.is_some(), "a new folder leaves the panel up: there is nothing to go and look at");

        // n: a diagram, in the folder under the cursor — and it is opened, so W to come back.
        press(&mut a, "nInvoice");
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("Billing").join("Invoice.json").is_file());
        press(&mut a, "W");

        // r: the name as it stands is there to edit, without the .json a diagram keeps.
        key(&mut a, KeyCode::Right);
        walk_to(&mut a, "Invoice.json");
        press(&mut a, "r");
        assert_eq!(a.workbench.as_ref().unwrap().editing, Some((workbench::Typing::Rename, "Invoice".into())));
        for _ in 0.."Invoice".len() {
            key(&mut a, KeyCode::Backspace);
        }
        press(&mut a, "Receipt");
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("Billing").join("Receipt.json").is_file() && !wb.root.join("Billing").join("Invoice.json").exists());

        // m and p: grabbed, carried to a folder, put. Not onto a diagram, and not into itself.
        walk_to(&mut a, "Receipt.json");
        press(&mut a, "mp");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("lands on a folder")), "{:?}", a.status);
        walk_to(&mut a, "Archive");
        press(&mut a, "p");
        assert!(wb.root.join("Billing").join("Archive").join("Receipt.json").is_file(), "moved on disk");
        let st = a.workbench.as_ref().unwrap();
        assert!(st.grabbed.is_none() && st.rows(a.registry.as_ref()).iter().any(|r| r.name == "Receipt.json"), "let go of, and the folder it went into opened to show it");
        walk_to(&mut a, "Billing");
        press(&mut a, "m");
        walk_to(&mut a, "Archive");
        press(&mut a, "p");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("into itself")), "{:?}", a.status);
        key(&mut a, KeyCode::Esc);
        assert!(a.workbench.as_ref().is_some_and(|st| st.grabbed.is_none()), "esc lets go of it, and the panel stays");

        // d: asked first, by a dialog saying it is the disk's and standing on keeping it —
        // and n leaves it be.
        walk_to(&mut a, "Billing");
        press(&mut a, "d");
        let rows = rows_on_screen(&mut a, 120, 30);
        for said in ["delete the folder \"Billing\" and everything in it, from disk", "y  delete from disk", "▸n  keep it"] {
            assert!(rows.iter().any(|r| r.contains(said)), "{said}: {rows:#?}");
        }
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("Billing").is_dir() && a.confirm.is_none(), "enter, unread, deletes nothing");
        press(&mut a, "d");
        press(&mut a, "n");
        assert!(wb.root.join("Billing").is_dir() && a.workbench.as_ref().unwrap().editing.is_none(), "n answered the question; it did not start a new diagram");
        press(&mut a, "dy");
        assert!(!wb.root.join("Billing").exists(), "y deletes it, and everything in it");
        assert_eq!(a.workbench.as_ref().unwrap().count(a.registry.as_ref()), 0);
        assert!(rows_on_screen(&mut a, 120, 30).iter().any(|r| r.contains("n adds a diagram")), "and the empty panel says how to fill it");
    }

    #[test]
    fn a_click_on_a_workbench_row_is_enter_on_it_and_the_wheel_walks_the_rows() {
        let wb = bench("mouse");
        std::fs::create_dir_all(wb.root.join("Billing")).unwrap();
        diagram_of(&wb.root.join("Billing").join("invoice.json"), &["Invoice"]);
        diagram_of(&wb.root.join("readme.json"), &[]);
        let mut a = app();
        let (crm, _) = two(&mut a);
        a.run_excmd(format!("workbench {}", wb.root.display()));
        let rows = rows_on_screen(&mut a, 120, 30);
        let row_of = |rows: &[String], name: &str| rows.iter().position(|r| r.chars().take(workbench::WIDTH as usize).collect::<String>().contains(name)).unwrap() as u16;

        // The pointer resting on a row tints it: a click there would take it.
        let billing = row_of(&rows, "Billing");
        mouse(&mut a, MouseEventKind::Moved, 5, billing);
        assert_eq!(a.pointed().map(|r| (r.y, r.height)), Some((billing, 1)));
        // A click on a folder unfolds it, as enter does; the wheel steps and stops.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 5, billing);
        let names: Vec<String> = a.workbench.as_ref().unwrap().rows(a.registry.as_ref()).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Billing", "invoice.json", "readme.json", "", "shapes"], "unfolded — over the gap and what the files draw, still folded");
        // The wheel moves the list; the cursor stays on the row it was on.
        mouse(&mut a, MouseEventKind::ScrollUp, 5, billing);
        mouse(&mut a, MouseEventKind::ScrollDown, 5, billing);
        assert_eq!(a.workbench.as_ref().unwrap().sel, 0);
        press(&mut a, "j");

        // The diagram beside the panel is not clicked through to while it is up: the click
        // hides the panel, which is not pinned, and does nothing else.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 100, 20);
        assert_eq!(a.cursor, Some(crm), "a click on the empty canvas would have taken the cursor off");
        assert!(a.workbench.is_none());
        press(&mut a, "W");

        // While a name is typed the rows are the keyboard's, and no row is tinted.
        let rows = rows_on_screen(&mut a, 120, 30);
        let invoice = row_of(&rows, "invoice.json");
        press(&mut a, "r");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 5, invoice);
        assert!(a.workbench.as_ref().is_some_and(|st| st.editing.is_some()) && a.pointed().is_none());
        key(&mut a, KeyCode::Esc);
        // While a delete is asked about, the mouse is the question's: a click off the
        // dialog answers no, and the row under it is neither deleted nor opened.
        press(&mut a, "d");
        assert!(a.confirm.is_some());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 5, invoice);
        assert!(a.confirm.is_none() && a.workbench.is_some() && a.tabs.len() == 1);
        assert!(matches!(&a.status, Some((m, _)) if m == "cancelled") && wb.root.join("Billing").join("invoice.json").is_file(), "{:?}", a.status);

        // A click on a diagram stands on it, and nothing more; the second of a double
        // opens it and closes the panel — when the button comes up where it went down:
        // until then the row is in hand, to be dragged to a folder.
        a.last_click = None;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 5, invoice);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 5, invoice);
        assert!(a.workbench.is_some() && a.tabs.len() == 1, "one click only selects");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 5, invoice);
        assert!(a.workbench.is_some() && a.tabs.len() == 1);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 5, invoice);
        assert!(a.workbench.is_none());
        assert_eq!((a.tabs.len(), a.tab_name()), (2, "invoice"));
    }

    #[test]
    fn the_workbench_s_keys_are_its_own_and_colon_leaves_it_for_the_command_line() {
        let wb = bench("modal");
        diagram_of(&wb.root.join("a.json"), &[]);
        let mut a = app();
        let (crm, _) = two(&mut a);
        a.run_excmd(format!("workbench {}", wb.root.display()));
        // x deletes a shape on the diagram; here it is not a key at all.
        press(&mut a, "x?");
        assert!(a.doc.element(crm).is_some() && a.confirm.is_none() && a.help.is_none());
        press(&mut a, ":");
        assert!(a.workbench.is_none() && a.cmdline.is_some(), "the panel gives way to the line");
        key(&mut a, KeyCode::Esc);
        // Hidden, not gone: a tab opened from it earlier still saves, and W is back in it.
        press(&mut a, "W");
        assert_eq!(a.workbench.as_ref().unwrap().root, Some(wb.root.clone()));
        // In visual mode W is refused by the table, with the table's reason.
        press(&mut a, "qvW");
        assert!(a.workbench.is_none());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("esc first")), "{:?}", a.status);
    }

    // ─── the registry, the model tree and expand ────────────────────────────

    /// An app in a workbench of its own, the panel hidden again: the panel up would take
    /// every plain key (`e`, `P`) for itself. Hiding it keeps the registry, as `W` does.
    fn in_bench(a: &mut App, tag: &str) -> Bench {
        let wb = bench(tag);
        a.run_excmd(format!("workbench {}", wb.root.display()));
        a.run_excmd("workbench".into());
        wb
    }

    #[test]
    fn a_click_on_a_shape_found_by_a_search_still_being_typed_selects_it_and_ctrl_click_opens_it() {
        let mut a = app();
        // Kept to the end: letting go of it deletes the folder.
        let _wb = in_bench(&mut a, "searchclick");
        import_export(&mut a, "searchclick", &foundry_fixture_json(""));
        key(&mut a, KeyCode::Esc);
        press(&mut a, "W/cust");
        assert!(a.workbench.as_ref().unwrap().filtering, "the search is still being typed");
        drawn(&mut a);
        let st = a.workbench.as_ref().unwrap();
        let rows = st.rows(a.registry.as_ref());
        let i = rows.iter().position(|r| r.name == "Customer").expect("the search found it");
        let at = st.drawn.borrow().iter().find(|(_, row)| *row == i).map(|(r, _)| *r).expect("and drew it");
        // A click stands on it, and that is all: the search kept, the typing over.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 4, at.y);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), at.x + 4, at.y);
        let st = a.workbench.as_ref().expect("a click only selects: the panel is still up");
        assert_eq!((st.sel, st.filter.as_str(), st.filtering), (i, "cust", false));
        assert!(a.doc.elements.is_empty() && a.tabs.len() == 1, "nothing was opened or put anywhere");
        // Ctrl held, it is opened in a tab of its own, and the panel hides.
        a.last_click = None;
        a.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: at.x + 4, row: at.y, modifiers: KeyModifiers::CONTROL });
        assert!(a.workbench.is_none(), "enter on a shape opens it and hides the panel");
        assert_eq!(a.doc.elements.iter().map(|e| e.display()).collect::<Vec<_>>(), ["Customer"], "in a tab of its own");
        // The search is kept for when the panel comes back.
        press(&mut a, "W");
        let st = a.workbench.as_ref().unwrap();
        assert_eq!((st.filter.as_str(), st.filtering), ("cust", false));
    }

    #[test]
    fn a_click_on_the_diagram_hides_the_workbench_unless_it_is_pinned() {
        let mut a = app();
        let _wb = in_bench(&mut a, "pin");
        two(&mut a);
        let on = a.cursor;
        assert!(on.is_some());
        press(&mut a, "W");
        drawn(&mut a);
        // On the empty diagram, to the right of the panel: the panel goes, and that is all
        // the click does — on its own it would have taken the cursor off everything.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 100, 20);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 100, 20);
        assert!(a.workbench.is_none(), "not pinned: a click beside it hides it");
        assert_eq!(a.cursor, on, "and the click was spent on that");
        // Pinned by its own control, at the end of the title strip, it stays.
        press(&mut a, "W");
        drawn(&mut a);
        let pin = a.workbench.as_ref().unwrap().pin_at.get().expect("the title strip has the pin");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), pin.x + 1, pin.y);
        assert!(a.workbench.as_ref().unwrap().pinned);
        assert!(drawn(&mut a).chars().skip(280).take(140).any(|c| c == '●'), "the circle is filled while it holds");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 100, 20);
        assert!(a.workbench.is_some(), "pinned: the click beside it is nothing");
        // Hidden and raised again it is still pinned; P lets it go.
        press(&mut a, "WW");
        assert!(a.workbench.as_ref().unwrap().pinned);
        press(&mut a, "P");
        assert!(!a.workbench.as_ref().unwrap().pinned);
        // A name half typed is not walked away from by a click.
        press(&mut a, "N");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 100, 20);
        assert!(a.workbench.as_ref().is_some_and(|st| st.editing.is_some()));
    }

    #[test]
    fn a_pinned_workbench_stays_up_while_the_diagram_beside_it_is_used() {
        let mut a = app();
        let wb = in_bench(&mut a, "beside");
        crate::workbench::new_diagram(&wb.root, "Plain", View::default()).unwrap();
        a.rescan_workbench();
        let (x, _) = two(&mut a);
        a.set_cursor(x);
        press(&mut a, "WP");
        drawn(&mut a);
        // Pinned and with the keys: the pointer over the diagram lights nothing yet.
        mouse(&mut a, MouseEventKind::Moved, 60, 10);
        assert_eq!(a.hover, None);
        // A click on the empty diagram is the diagram's: the cursor comes off, as it does
        // with no panel — and the panel is still there, its keys handed over.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 100, 20);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 100, 20);
        assert!(a.workbench.as_ref().is_some_and(|st| st.blurred), "up, and left for the diagram");
        assert_eq!(a.cursor, None, "the click reached the diagram");
        assert!(!a.modal(), "and the diagram is not held off by it");
        // The keys are the diagram's too: a is the palette, not a letter lost on the panel.
        press(&mut a, "a");
        assert!(a.palette.is_some());
        key(&mut a, KeyCode::Esc);
        assert!(drawn(&mut a).contains("click here for its keys"));
        // A click on the panel takes them back, and is the panel's own: on a diagram's row
        // it opens the diagram — and, pinned, the panel stays beside what it opened.
        let st = a.workbench.as_ref().unwrap();
        let i = st.rows(a.registry.as_ref()).iter().position(|r| r.name == "Plain.json").unwrap();
        let at = st.drawn.borrow().iter().find(|(_, row)| *row == i).map(|(r, _)| *r).unwrap();
        a.last_click = None;
        for _ in 0..2 {
            mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 4, at.y);
            mouse(&mut a, MouseEventKind::Up(MouseButton::Left), at.x + 4, at.y);
        }
        assert_eq!(a.tab_name(), "Plain");
        assert!(a.workbench.as_ref().is_some_and(|st| st.blurred), "still up, and the diagram just opened has the keys");
        // W hides it; raised again it has the keys, and is still pinned.
        press(&mut a, "W");
        assert!(a.workbench.is_none());
        press(&mut a, "W");
        assert!(a.workbench.as_ref().is_some_and(|st| st.pinned && !st.blurred));
    }

    #[test]
    fn space_w_raises_the_workbench_and_goes_back_to_one_left_pinned_beside_the_diagram() {
        let mut a = app();
        let wb = in_bench(&mut a, "leader");
        two(&mut a);
        assert!(a.workbench.is_none());
        press(&mut a, " w");
        assert_eq!(a.workbench.as_ref().and_then(|st| st.root.clone()), Some(wb.root.clone()), "space w raises it");
        // Pinned and left for the diagram, space w goes back to it instead of hiding it.
        press(&mut a, "P");
        drawn(&mut a);
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 100, 20);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 100, 20);
        assert!(a.workbench.as_ref().is_some_and(|st| st.blurred));
        press(&mut a, " w");
        assert!(a.workbench.as_ref().is_some_and(|st| !st.blurred), "the keys are the panel's again");
        // Space alone does nothing, and a key that is not led by it is itself again after.
        press(&mut a, "W");
        let before = a.doc.elements.len();
        press(&mut a, " ");
        key(&mut a, KeyCode::Esc);
        assert!(a.workbench.is_none() && a.pending_prefix.is_none() && a.doc.elements.len() == before);
        // While picking, space is still the pick.
        press(&mut a, "v ");
        assert!(a.visual && a.workbench.is_none());
    }

    /// Where the workbench's panel drew the row of this name.
    fn bench_row(a: &mut App, name: &str) -> Rect {
        drawn(a);
        let st = a.workbench.as_ref().expect("the panel is up");
        let i = st.rows(a.registry.as_ref()).iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no row {name}"));
        st.drawn.borrow().iter().find(|(_, row)| *row == i).map(|(r, _)| *r).unwrap_or_else(|| panic!("{name} is not on screen"))
    }

    #[test]
    fn a_double_click_on_a_shape_in_the_workbench_puts_it_in_the_diagram_joined_to_what_it_belongs_with() {
        let mut a = app();
        let _wb = in_bench(&mut a, "bringin");
        import_export(&mut a, "bringin", &foundry_fixture_json(""));
        key(&mut a, KeyCode::Esc);
        a.run_excmd("view ontology".into());
        press(&mut a, "W");
        for row in ["shapes", "ontology", "Object Type", "CRM"] {
            walk_to(&mut a, row);
            key(&mut a, KeyCode::Enter);
        }
        // One click stands on a shape and brings nothing in.
        let customer = bench_row(&mut a, "Customer");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), customer.x + 8, customer.y);
        assert!(a.workbench.is_some() && a.doc.elements.is_empty());
        // The second puts it in the diagram that is open, and the panel gives way.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), customer.x + 8, customer.y);
        assert_eq!(a.doc.elements.iter().map(|e| e.display()).collect::<Vec<_>>(), ["Customer"]);
        assert!(a.workbench.is_none() && a.tabs.len() == 1 && a.doc.relations.is_empty());
        // The next one brought in is joined to it as the export joins them — the link type,
        // the way round it means, in the same undo step as the shape.
        press(&mut a, "W");
        a.last_click = None;
        let order = bench_row(&mut a, "Order");
        for _ in 0..2 {
            mouse(&mut a, MouseEventKind::Down(MouseButton::Left), order.x + 8, order.y);
        }
        let name = |a: &App, id| a.doc.element(id).unwrap().display();
        let lines: Vec<(RelationKind, String, String)> = a.doc.relations.iter().map(|r| (r.kind, name(&a, r.from), name(&a, r.to))).collect();
        assert_eq!(lines, [(RelationKind::LinkType, "Customer".to_string(), "Order".to_string())], "{:?}", a.status);
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("joined to 1 shape")), "{:?}", a.status);
        press(&mut a, "u");
        assert_eq!((a.doc.elements.len(), a.doc.relations.len()), (1, 0), "one step: the shape and its line together");
    }

    #[test]
    fn a_diagram_dragged_onto_a_folder_in_the_workbench_is_moved_into_it() {
        let mut a = app();
        let wb = in_bench(&mut a, "dragrow");
        crate::workbench::new_folder(&wb.root, "Billing").unwrap();
        crate::workbench::new_diagram(&wb.root, "invoice", View::default()).unwrap();
        crate::workbench::new_diagram(&wb.root.join("Billing"), "ledger", View::default()).unwrap();
        a.rescan_workbench();
        // Open in a tab first: where it is saved to has to follow it.
        a.workbench_open_diagram(wb.root.join("invoice.json"));
        press(&mut a, "W");
        let (from, to) = (bench_row(&mut a, "invoice.json"), bench_row(&mut a, "Billing"));
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), from.x + 4, from.y);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), to.x + 4, to.y);
        assert!(a.workbench.as_ref().unwrap().grabbed.is_some(), "carried: the row is shown in hand");
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), to.x + 4, to.y);
        let moved = wb.root.join("Billing").join("invoice.json");
        assert!(moved.is_file() && !wb.root.join("invoice.json").exists(), "{:?}", a.status);
        assert!(a.workbench.as_ref().is_some_and(|st| st.grabbed.is_none()), "the panel is still up, and nothing is left in hand");
        assert_eq!(a.tabs.len(), 1, "a drag is not a click: nothing was opened by it");
        assert_eq!(a.tabs[0].source.as_deref(), Some(moved.as_path()), "the open tab is saved to where the file now is");
        // Dragged onto a diagram, it goes into that diagram's folder; below the rows, into
        // the workbench's own. One of its own name already there is not written over.
        crate::workbench::new_diagram(&wb.root, "ledger", View::default()).unwrap();
        a.rescan_workbench();
        let (from, to) = (bench_row(&mut a, "ledger.json"), bench_row(&mut a, "invoice.json"));
        let from = if from.y > to.y { from } else { bench_row(&mut a, "ledger.json") };
        let _ = from;
        let rows = a.workbench.as_ref().unwrap().rows(a.registry.as_ref());
        let top_level = rows.iter().position(|r| r.name == "ledger.json" && r.depth == 0).unwrap();
        let at = a.workbench.as_ref().unwrap().drawn.borrow().iter().find(|(_, row)| *row == top_level).map(|(r, _)| *r).unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), at.x + 4, at.y);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), to.x + 4, to.y);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), to.x + 4, to.y);
        assert!(wb.root.join("ledger.json").is_file(), "refused: Billing has a ledger already");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("already has one of that name")), "{:?}", a.status);
        let inner = bench_row(&mut a, "invoice.json");
        let area = a.workbench_area.unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), inner.x + 6, inner.y);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), inner.x + 6, area.bottom() - 3);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), inner.x + 6, area.bottom() - 3);
        assert!(wb.root.join("invoice.json").is_file(), "below the rows is the workbench's own folder: {:?}", a.status);
        // Let go off the panel, it is put back.
        let row = bench_row(&mut a, "invoice.json");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), row.x + 4, row.y);
        mouse(&mut a, MouseEventKind::Drag(MouseButton::Left), 100, 20);
        mouse(&mut a, MouseEventKind::Up(MouseButton::Left), 100, 20);
        assert!(wb.root.join("invoice.json").is_file() && a.workbench.as_ref().is_some_and(|st| st.grabbed.is_none()));
    }

    #[test]
    fn a_right_click_in_the_workbench_raises_what_can_be_done_to_the_row_and_a_diagram_can_be_marked_deprecated() {
        let mut a = app();
        let wb = in_bench(&mut a, "benchmenu");
        crate::workbench::new_folder(&wb.root, "Billing").unwrap();
        crate::workbench::new_diagram(&wb.root, "invoice", View::default()).unwrap();
        a.rescan_workbench();
        press(&mut a, "W");
        let labels = |a: &App| a.ctx.as_ref().expect("the menu").entries.iter().map(|e| format!("{} [{}]", e.label, e.keys())).collect::<Vec<_>>();
        // On a folder: what goes in it, and what can be done to it.
        let folder = bench_row(&mut a, "Billing");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), folder.x + 4, folder.y);
        assert_eq!(labels(&a), ["New diagram here… [n]", "New frame here… [F]", "New folder here… [N]", "Rename… [r]", "Move: then p on a folder [m]", "Delete… [d]"]);
        // New folder: the panel's own N, so the name is typed where it always is.
        press(&mut a, "jj");
        key(&mut a, KeyCode::Enter);
        assert!(matches!(a.workbench.as_ref().unwrap().editing, Some((workbench::Typing::NewFolder, _))));
        press(&mut a, "Archive");
        key(&mut a, KeyCode::Enter);
        assert!(wb.root.join("Billing").join("Archive").is_dir(), "made in the folder that was clicked");
        // On a diagram: its whole life, from opening it to deleting it.
        let row = bench_row(&mut a, "invoice.json");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), row.x + 4, row.y);
        assert_eq!(labels(&a), ["Open [enter]", "Rename… [r]", "Move: then p on a folder [m]", "Mark deprecated [D]", "Delete… [d]", "New diagram here… [n]", "New frame here… [F]", "New folder here… [N]"]);
        press(&mut a, "D");
        assert!(a.ctx.is_none(), "an entry's own key does it");
        let file = wb.root.join("invoice.json");
        assert!(persistence::load(&file).unwrap().deprecated);
        assert!(drawn(&mut a).contains("invoice.json (deprecated)"), "and its row says so");
        // It still opens, and saving it does not take the mark off.
        a.workbench_open_diagram(file.clone());
        two(&mut a);
        a.run_excmd("w".into());
        assert!(persistence::load(&file).unwrap().deprecated, "the mark is the file's, and a save keeps it");
        // The same entry takes it off again; a folder has no such mark.
        let row = bench_row(&mut a, "invoice.json");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), row.x + 4, row.y);
        assert!(labels(&a).contains(&"Unmark deprecated [D]".to_string()));
        key(&mut a, KeyCode::Esc);
        press(&mut a, "D");
        assert!(!persistence::load(&file).unwrap().deprecated);
        let folder = bench_row(&mut a, "Billing");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), folder.x + 4, folder.y);
        press(&mut a, "D");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("only a diagram")), "{:?}", a.status);
        // Delete from the menu is the panel's d: it asks first.
        let row = bench_row(&mut a, "invoice.json");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), row.x + 4, row.y);
        press(&mut a, "d");
        assert!(matches!(a.confirm, Some(Confirm::DeleteWorkbenchEntry(_))));
        press(&mut a, "n");
        assert!(file.is_file());
    }

    #[test]
    fn a_folder_named_on_the_command_line_is_a_workbench_and_its_panel_is_up() {
        let wb = bench("given");
        let mut a = App::new();
        a.loading = false;
        a.open_given(wb.root.clone()).unwrap();
        let root = wb.root.canonicalize().unwrap();
        assert_eq!(a.workbench.as_ref().and_then(|st| st.root.clone()), Some(root.clone()), "the panel is up, on that folder");
        assert_eq!(a.workbench_root, Some(root));
        // And a file is still a diagram, with no panel raised over it.
        let file = crate::workbench::new_diagram(&wb.root, "Plain", View::default()).unwrap();
        let mut b = App::new();
        b.loading = false;
        b.open_given(file).unwrap();
        assert!(b.workbench.is_none() && b.path.is_some());
    }

    /// A small Foundry export: two object types in one group, the one-to-many link between
    /// them, and the dataset that backs the first. `padding` goes in the first object type,
    /// to push everything after it as far down the file as a real export has it.
    fn foundry_fixture_json(padding: &str) -> String {
        format!(
            r#"{{
                "version": 2,
                "typeGroups": [{{"rid": "g.crm", "displayMetadata": {{"displayName": "CRM"}}}}],
                "objectTypes": [
                    {{"id": "ot.customer", "apiName": "Customer", "displayMetadata": {{"displayName": "Customer", "description": "{padding}"}},
                     "status": {{"type": "active"}}, "typeGroups": ["g.crm"], "interfaces": [],
                     "primaryKeys": [], "titlePropertyId": null, "properties": [],
                     "datasources": [{{"backingResourceRid": "ri.foundry.main.dataset.customers"}}]}},
                    {{"id": "ot.order", "apiName": "Order", "displayMetadata": {{"displayName": "Order"}},
                     "status": {{"type": "active"}}, "typeGroups": ["g.crm"], "interfaces": [],
                     "primaryKeys": [], "titlePropertyId": null, "properties": [], "datasources": []}}
                ],
                "interfaces": [], "actionTypes": [], "sharedProperties": [],
                "relations": [{{"description": null, "definition": {{"type": "oneToMany", "oneToMany": {{
                    "objectTypeIdOneSide": "ot.customer", "objectTypeIdManySide": "ot.order",
                    "oneToManyLinkMetadata": {{"apiName": "orders"}}, "manyToOneLinkMetadata": {{"apiName": "customer"}}
                }}}}}}]
            }}"#
        )
    }

    /// An export written beside the workbench — not in it, where it would be a row — and
    /// imported; the file is gone again by the time this returns.
    fn import_export(a: &mut App, tag: &str, json: &str) {
        let path = std::env::temp_dir().join(format!("shapes-ontology-{tag}-{}.json", std::process::id()));
        std::fs::write(&path, json).unwrap();
        a.run_excmd(format!("import {}", path.display()));
        std::fs::remove_file(&path).ok();
    }

    /// The model tree's cursor put on the row of this name, its group unfolded first.
    fn tree_on(a: &mut App, label: &str) {
        key(a, KeyCode::Right);
        let rows = tree::rows(&a.model_tree, "");
        let at = rows.iter().position(|r| r.label == label).unwrap_or_else(|| panic!("no {label} in the tree"));
        a.tree.as_mut().unwrap().sel = at;
    }

    /// The expand picker's cursor put on the row whose connection crosses this way.
    fn expand_on(a: &mut App, via: Via) {
        press(a, "e");
        let st = a.expandpick.as_mut().expect("e opened the list");
        st.sel = st.rows.iter().position(|r| r.edge.via == via).unwrap_or_else(|| panic!("nothing offered {via:?}"));
    }

    fn screen(a: &mut App) -> String {
        rows_on_screen(a, 120, 34).join("\n")
    }

    #[test]
    fn import_leaves_the_diagram_empty_and_the_tree_lists_resources_by_group() {
        let mut a = app();
        let _wb = in_bench(&mut a, "group");
        // A real export's `actionTypes` key comes after the entire, often many-megabyte,
        // `objectTypes` array — nowhere near a cheap read of the start of the file. The
        // padding pushes it (and `interfaces` and `relations`) well past 4 KB, so this would
        // catch a content sniff that wanted `actionTypes` in reach and so took every real
        // export for something else.
        import_export(&mut a, "group", &foundry_fixture_json(&"x".repeat(8192)));
        assert!(a.ontology.is_some(), "the export is kept, not drawn");
        assert!(!a.model_tree.is_empty(), "the tree lists resources by group");
        assert!(a.tabs.iter().all(|t| t.layers.iter().all(|p| p.doc.elements.is_empty())) && a.doc.elements.is_empty(), "nothing is placed, on any layer, until a resource is picked");
        assert_eq!(a.tab_name(), "diagram 1");
        assert!(a.tree.is_some(), "the tree opens on its own — nothing else to do yet but pick a resource");
        assert!(!a.dirty(), "and an export read is not unsaved work");

        let rows = tree::rows(&a.model_tree, "");
        assert!(matches!(&rows[0].kind, tree::RowKind::Folder { .. }));
        assert_eq!(rows[0].label, "CRM");
        // CRM, opened, holds Customer and Order as resources to pick, each on its own.
        key(&mut a, KeyCode::Right);
        let opened = tree::rows(&a.model_tree, "");
        let customer = opened.iter().find(|r| r.label == "Customer").expect("Customer is a resource of its own");
        assert!(matches!(&customer.kind, tree::RowKind::Resource { .. }));
        assert!(screen(&mut a).contains("model tree"), "and the tree is drawn");

        // The tree closes and comes back by name. It is the workbench's export it lists, not
        // the workspace's: starting something else closes the browser and keeps the export.
        a.run_excmd("tree".into());
        assert!(a.tree.is_none());
        a.run_excmd("tree".into());
        assert!(a.tree.is_some());
        a.run_excmd("new".into());
        assert!(a.tree.is_none(), "the browser goes with what it was open over");
        a.run_excmd("tree".into());
        assert!(a.tree.is_some() && a.ontology.is_some(), "and the export is still there to pick from");
    }

    #[test]
    fn picking_a_resource_starts_a_fresh_tab_and_e_expands_its_real_connections() {
        let mut a = app();
        let wb = in_bench(&mut a, "expand");
        import_export(&mut a, "expand", &foundry_fixture_json(""));
        assert!(a.tree.is_some(), "the tree opens on its own after a Foundry import");

        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);
        assert!(a.tree.is_none(), "picking a resource closes the tree");
        assert_eq!((a.tabs.len(), a.tab_name()), (1, "Customer"), "a fresh tab, named after it — and the blank one it was read into gives way");
        assert_eq!(a.doc.elements.len(), 1, "just the one resource — not the group it came from");
        assert_eq!((a.doc.metadata.view, a.layers().0.len()), (View::Ontology, 5), "an architecture tab, on the layer a Foundry type belongs on");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("e to expand")), "{:?}", a.status);

        expand_on(&mut a, Via::Line(RelationKind::LinkType));
        assert!(screen(&mut a).contains("what this connects to"), "the expand picker draws its own dialog");
        key(&mut a, KeyCode::Enter);
        assert!(a.expandpick.is_none(), "adding one closes the list");
        assert_eq!(a.doc.elements.len(), 2, "Order is now on the diagram too");
        assert!(a.doc.elements.iter().any(|e| e.display() == "Order"));
        let link = a.doc.relations.iter().find(|r| r.kind == RelationKind::LinkType).expect("and the link between them");
        assert_eq!((link.tail_label.as_deref(), link.head_label.as_deref()), (Some("orders"), Some("customer")), "with the API name on each side");
        assert_eq!(a.problems(), 0, "and what an export says is nothing the rules refuse");
        // One step: undo takes Order and the link back together.
        press(&mut a, "u");
        assert_eq!((a.doc.elements.len(), a.doc.relations.len()), (1, 0));
        key(&mut a, KeyCode::Char('r'));
        a.on_key(Stroke::ctrl('r').event());
        assert_eq!((a.doc.elements.len(), a.doc.relations.len()), (2, 1));

        // Order's own edge back to Customer is already on the diagram, and it has no other.
        let order = a.doc.elements.iter().find(|e| e.display() == "Order").unwrap().id;
        a.set_cursor(order);
        press(&mut a, "e");
        assert!(a.expandpick.is_none(), "nothing left to expand — the key is refused, not opened empty");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("left to add")), "{:?}", a.status);

        // Saved into the workbench's folder, what was grown here is drawn there: the
        // registry, which knew both types only from the export, now knows a diagram of them.
        let seen = |a: &App| a.registry.as_ref().unwrap().entries.values().filter(|e| e.key.kind == ObjectType).map(|e| e.seen_in).collect::<Vec<_>>();
        assert_eq!(seen(&a), [0, 0], "known, drawn nowhere");
        a.run_excmd(format!("w {}", wb.root.join("crm.json").display()));
        assert_eq!(seen(&a), [1, 1], "the folder was read again when the file went into it");
    }

    #[test]
    fn a_datasource_is_a_storage_on_the_layer_beneath_and_the_object_type_refers_to_it_with_no_line_drawn() {
        let mut a = app();
        let _wb = in_bench(&mut a, "datasource");
        import_export(&mut a, "datasource", &foundry_fixture_json(""));
        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);
        let customer = a.cursor.unwrap();
        let infra = View::FIVE.iter().position(|v| *v == View::Infrastructure).unwrap();

        // The verb is the ontology's, and this only works because the ontology says an
        // object type refers to a storage: nothing here knows the words.
        let verb = crate::ontology::refers(ObjectType, Storage).expect("an object type refers to a storage");
        expand_on(&mut a, Via::Reference);
        assert!(screen(&mut a).contains(&format!("{verb} customers (Storage)")), "listed by the reference's verb: {}", screen(&mut a));
        key(&mut a, KeyCode::Enter);

        assert_eq!(a.doc.metadata.view, View::Ontology, "the view is left where it is");
        assert_eq!((a.doc.elements.len(), a.doc.relations.len()), (1, 0), "nothing is drawn on the ontology layer: no storage, and no line to one");
        let storage = &a.tabs[a.tab].layers[infra].doc;
        assert_eq!(storage.elements.iter().map(|e| (e.kind, e.display())).collect::<Vec<_>>(), [(Storage, "customers".to_string())], "the dataset is a storage, on the infrastructure layer");
        let to = Ref { layer: crate::ontology::Layer::Infrastructure, id: storage.elements[0].id };
        assert_eq!(a.doc.element(customer).unwrap().refs, [to], "and the object type refers to it");
        let said: Vec<_> = a.referred().into_iter().map(|r| (r.name, r.says)).collect();
        assert_eq!(said, [(Some("customers".to_string()), Ok(verb))], "by the path R makes a reference by: looked up, and judged good");
        assert_eq!(a.problems(), 0);
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains(verb) && m.contains("not a line")), "{:?}", a.status);

        // Made, it is not offered again; the link to Order still is.
        press(&mut a, "e");
        assert_eq!(a.expandpick.as_ref().unwrap().rows.iter().map(|r| r.edge.via).collect::<Vec<_>>(), [Via::Line(RelationKind::LinkType)]);
        key(&mut a, KeyCode::Esc);

        // Each layer has its own undo: here it takes the reference back, and the storage is
        // the infrastructure layer's to take back.
        press(&mut a, "u");
        assert!(a.doc.element(customer).unwrap().refs.is_empty());
        assert_eq!(a.tabs[a.tab].layers[infra].doc.elements.len(), 1);

        // From the storage's end the same connection reads the other way, and adding it
        // finds the object type that is already there rather than drawing a second.
        on_layer(&mut a, View::Infrastructure);
        assert_eq!(a.cursor, Some(to.id));
        press(&mut a, "e");
        let rows = &a.expandpick.as_ref().expect("the storage knows what it embodies").rows;
        assert_eq!(rows.iter().map(|r| (r.verb, r.other_label.as_str(), r.other_kind)).collect::<Vec<_>>(), [(crate::ontology::read_back(verb).unwrap(), "Customer", ObjectType)]);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.metadata.view, View::Infrastructure, "the view is left where it is, this way too");
        on_layer(&mut a, View::Ontology);
        assert_eq!((a.doc.elements.len(), a.doc.element(customer).unwrap().refs.clone()), (1, vec![to]), "the one Customer, referring again");
    }

    #[test]
    fn a_adds_everything_expand_offers_a_line_here_and_a_reference_beneath_in_one_step() {
        let mut a = app();
        let _wb = in_bench(&mut a, "all");
        import_export(&mut a, "all", &foundry_fixture_json(""));
        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);
        // By the menu a right-click raises, which lists it for a shape that has something.
        shown(&mut a);
        let (col, row) = cell(&a, a.doc.element(a.cursor.unwrap()).unwrap().center());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Right), col, row);
        let at = a.ctx.as_ref().expect("the context menu").entries.iter().position(|e| e.label.starts_with("Expand")).expect("expand is on it");
        a.run_ctx(at);
        assert_eq!(a.expandpick.as_ref().unwrap().rows.len(), 2);
        press(&mut a, "a");
        assert_eq!((a.doc.elements.len(), a.doc.relations.len()), (2, 1), "Order and its link, here");
        assert_eq!(a.doc.element(a.cursor.unwrap()).unwrap().refs.len(), 1, "and the storage, referred to");
        press(&mut a, "u");
        assert_eq!((a.doc.elements.len(), a.doc.relations.len(), a.doc.elements[0].refs.len()), (1, 0, 0), "one undo step for all of it");
    }

    #[test]
    fn the_tree_nests_an_object_type_s_own_actions_and_links_under_it_and_picking_a_link_places_both_ends() {
        let mut a = app();
        let _wb = in_bench(&mut a, "nest");
        import_export(&mut a, "nest", &foundry_fixture_json(""));

        tree_on(&mut a, "Customer");
        let rows = tree::rows(&a.model_tree, "");
        assert!(matches!(&rows[a.tree.as_ref().unwrap().sel].kind, tree::RowKind::Resource { expandable: true, .. }), "Customer has its own link to expand");
        key(&mut a, KeyCode::Right); // reveal Customer's own children, without picking it
        assert!(a.tree.is_some(), "→ only expands — it never picks");
        assert_eq!(a.doc.elements.len(), 0);

        let opened = tree::rows(&a.model_tree, "");
        let link = opened.iter().position(|r| r.label == "→ Order").expect("Customer's link to Order, nested under it");
        assert!(matches!(&opened[link].kind, tree::RowKind::Link { .. }));
        a.tree.as_mut().unwrap().sel = link;
        key(&mut a, KeyCode::Enter);

        assert!(a.tree.is_none(), "picking the link closes the tree");
        assert_eq!(a.tab_name(), "Customer", "started from the link's own object type");
        assert_eq!(a.doc.elements.len(), 2, "both ends, in one move");
        assert!(a.doc.elements.iter().any(|e| e.display() == "Order"));
        assert!(a.doc.relations.iter().any(|r| r.kind == RelationKind::LinkType), "and the line between them");
        assert_eq!(a.problems(), 0);
    }

    #[test]
    fn the_tree_is_searched_by_typing_and_a_click_on_a_row_is_enter_on_it() {
        let mut a = app();
        let _wb = in_bench(&mut a, "treemouse");
        import_export(&mut a, "treemouse", &foundry_fixture_json(""));
        // Every letter is the search — j and k included — and it reaches under a fold.
        press(&mut a, "ord");
        let labels: Vec<String> = tree::rows(&a.model_tree, "ord").into_iter().map(|r| r.label).collect();
        assert_eq!(labels, ["CRM", "Customer", "→ Order", "Order"], "the group, and every path down to a match — Customer for the link under it");
        key(&mut a, KeyCode::Backspace);
        key(&mut a, KeyCode::Backspace);
        key(&mut a, KeyCode::Backspace);

        let rows = rows_on_screen(&mut a, 120, 34);
        let crm = rows.iter().position(|r| r.contains("▸ CRM")).expect("the group is drawn, folded") as u16;
        let col = rows[crm as usize].chars().position(|c| c == '▸').unwrap() as u16;
        mouse(&mut a, MouseEventKind::Moved, col, crm);
        assert_eq!(a.pointed().map(|r| r.y), Some(crm), "the row under the pointer is the one a click would take");
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col, crm);
        assert_eq!(tree::rows(&a.model_tree, "").len(), 3, "a click on a group unfolds it, as enter does");
        let on = a.tree.as_ref().unwrap().sel;
        mouse(&mut a, MouseEventKind::ScrollDown, col, crm);
        assert_eq!(a.tree.as_ref().unwrap().sel, on, "and the wheel moves the list, not the cursor");
        // A click on the tree that is on no row is nothing, and nothing under it is clicked
        // through to.
        let strip = a.dialog_area.unwrap();
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), strip.x + 1, strip.y);
        assert!(a.tree.is_some() && a.modal());
        let rows = rows_on_screen(&mut a, 120, 34);
        let order = rows.iter().position(|r| r.contains("●▸ Order")).expect("Order, with its own link folded under it") as u16;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col + 4, order);
        assert!(a.tree.is_none());
        assert_eq!((a.tab_name(), a.doc.elements.len()), ("Order", 1), "a click on a resource starts its tab");

        // The expand picker takes a click the same way.
        press(&mut a, "e");
        let rows = rows_on_screen(&mut a, 120, 34);
        let row = rows.iter().position(|r| r.contains("Customer (Object Type)")).expect("the one connection is listed") as u16;
        let col = rows[row as usize].find("Customer").unwrap() as u16;
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), col, row);
        assert!(a.expandpick.is_none());
        assert_eq!(a.doc.elements.len(), 2, "a click on a connection adds it");
    }

    #[test]
    fn a_link_with_a_long_api_name_is_placed_below_not_beside_and_its_description_is_on_its_sheet() {
        let mut a = app();
        let _wb = in_bench(&mut a, "vertical");
        import_export(
            &mut a,
            "vertical",
            r#"{
                "version": 2,
                "typeGroups": [{"rid": "g.assets", "displayMetadata": {"displayName": "Assets"}}],
                "objectTypes": [
                    {"id": "ot.asset", "apiName": "Asset", "displayMetadata": {"displayName": "Asset"},
                     "status": {"type": "active"}, "typeGroups": ["g.assets"], "interfaces": [],
                     "primaryKeys": [], "titlePropertyId": null, "properties": [], "datasources": []},
                    {"id": "ot.location", "apiName": "AssetLocation", "displayMetadata": {"displayName": "Asset Location"},
                     "status": {"type": "active"}, "typeGroups": ["g.assets"], "interfaces": [],
                     "primaryKeys": [], "titlePropertyId": null, "properties": [], "datasources": []}
                ],
                "interfaces": [], "actionTypes": [], "sharedProperties": [],
                "relations": [{"description": "Connects an operational location to the physical assets currently placed there.",
                    "definition": {"type": "oneToMany", "oneToMany": {
                    "objectTypeIdOneSide": "ot.location", "objectTypeIdManySide": "ot.asset",
                    "oneToManyLinkMetadata": {"apiName": "locatedAssets"}, "manyToOneLinkMetadata": {"apiName": "currentLocation"}
                }}}]
            }"#,
        );
        tree_on(&mut a, "Asset");
        key(&mut a, KeyCode::Enter); // Asset alone

        let asset = a.cursor.unwrap();
        let (ax, ay) = (a.doc.element(asset).unwrap().x, a.doc.element(asset).unwrap().y);
        press(&mut a, "e");
        key(&mut a, KeyCode::Enter); // the one connection: its long-described link to Asset Location

        let location = a.doc.elements.iter().find(|e| e.display() == "Asset Location").unwrap();
        assert_eq!(location.x, ax, "straight below, not off to the side, so the API names have room");
        assert!(location.y > ay, "and under it, not on top of it");
        // The description came with the link, and is not written on it.
        let link = a.doc.relations.iter().find(|r| r.kind == RelationKind::LinkType).unwrap();
        assert_eq!((link.label.as_deref(), link.tail_label.as_deref(), link.head_label.as_deref()), (None, Some("locatedAssets"), Some("currentLocation")));
        assert!(link.facts["description"].starts_with("Connects an operational location"));
        let sheet = form::fields(&a.doc, Target::Relation(link.id, crate::model::Node::Centre)).unwrap();
        assert!(sheet.iter().any(|f| f.name == "description" && f.tab == form::Tab::Text && f.value.starts_with("Connects")), "a field of the line's properties");
    }

    #[test]
    fn e_on_a_foreign_key_row_in_props_expands_its_link_and_focuses_the_far_end() {
        let mut a = app();
        let _wb = in_bench(&mut a, "fk");
        import_export(
            &mut a,
            "fk",
            r#"{
                "version": 2,
                "typeGroups": [{"rid": "g.crm", "displayMetadata": {"displayName": "CRM"}}],
                "objectTypes": [
                    {"id": "ot.customer", "apiName": "Customer", "displayMetadata": {"displayName": "Customer"},
                     "status": {"type": "active"}, "typeGroups": ["g.crm"], "interfaces": [],
                     "primaryKeys": [], "titlePropertyId": null, "properties": [], "datasources": []},
                    {"id": "ot.order", "apiName": "Order", "displayMetadata": {"displayName": "Order"},
                     "status": {"type": "active"}, "typeGroups": ["g.crm"], "interfaces": [],
                     "primaryKeys": ["p.oid"], "titlePropertyId": null,
                     "properties": [
                        {"id": "p.oid", "apiName": "id", "displayMetadata": {"displayName": "Id", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}},
                        {"id": "p.custfk", "apiName": "customerId", "displayMetadata": {"displayName": "Customer Id", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}
                     ],
                     "datasources": []}
                ],
                "interfaces": [], "actionTypes": [], "sharedProperties": [],
                "relations": [{"description": null, "definition": {"type": "oneToMany", "oneToMany": {
                    "objectTypeIdOneSide": "ot.customer", "objectTypeIdManySide": "ot.order",
                    "oneToManyLinkMetadata": {"apiName": "orders"}, "manyToOneLinkMetadata": {"apiName": "customer"},
                    "manySideForeignKeyPropertyId": "p.custfk"
                }}}]
            }"#,
        );
        tree_on(&mut a, "Order");
        key(&mut a, KeyCode::Enter); // Order, alone
        assert_eq!(a.doc.elements.len(), 1);
        let order = a.cursor.unwrap();

        press(&mut a, "P");
        assert!(a.props.is_some());
        // id, then customerId — the foreign key.
        press(&mut a, "j");
        assert!(a.props_fk_edge().is_some(), "customerId backs the link to Customer");

        press(&mut a, "e");
        assert!(a.props.is_none(), "expanding closes the property browser");
        assert_eq!(a.doc.elements.len(), 2, "Customer is now on the diagram too");
        let customer = a.doc.elements.iter().find(|e| e.display() == "Customer").unwrap();
        assert_eq!(a.cursor, Some(customer.id), "the cursor on what it just expanded to");
        assert_eq!(a.doc.relations.iter().filter(|r| r.kind == RelationKind::LinkType).count(), 1);

        // The link is drawn now: the same key on the same row does not draw it twice.
        a.set_cursor(order);
        press(&mut a, "Pje");
        assert!(a.props.is_some() && a.doc.relations.len() == 1, "{:?}", a.status);
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("already on the diagram")), "{:?}", a.status);
    }

    #[test]
    fn e_on_an_ordinary_property_row_in_props_says_so_and_changes_nothing() {
        let mut a = app();
        let _wb = in_bench(&mut a, "fk-plain");
        import_export(&mut a, "fk-plain", &foundry_fixture_json(""));
        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);

        press(&mut a, "P");
        assert!(a.props.is_some());
        press(&mut a, "e");
        assert!(a.props.is_some(), "not a foreign key — the panel stays open");
        assert_eq!(a.doc.elements.len(), 1, "nothing was added");
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("not a foreign key")), "{:?}", a.status);
    }

    #[test]
    fn importing_a_foundry_export_with_no_workbench_open_is_refused() {
        let mut a = app();
        import_export(&mut a, "no-wb", &foundry_fixture_json(""));
        assert!(a.ontology.is_none(), "refused, not imported");
        assert!(a.tree.is_none());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains(":workbench <dir> first")), "{:?}", a.status);
        // And with no export there is no tree to raise.
        a.run_excmd("tree".into());
        assert!(a.tree.is_none());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains(":import")), "{:?}", a.status);
    }

    #[test]
    fn importing_a_foundry_export_into_an_open_workbench_registers_its_new_object_types_immediately() {
        let mut a = app();
        let wb = in_bench(&mut a, "registers");
        assert_eq!(a.registry.as_ref().unwrap().entries.len(), 0, "an empty workbench starts with nothing known");

        import_export(&mut a, "registers", &foundry_fixture_json(""));
        assert!(a.conflictpick.is_none(), "nothing was already known, so nothing conflicts");
        // By RID — which, in an export that gives an object type none, is its id.
        let customer = crate::registry::Key { kind: ObjectType, ident: crate::registry::Ident::Rid("ot.customer".into()) };
        let order = crate::registry::Key { kind: ObjectType, ident: crate::registry::Ident::Rid("ot.order".into()) };
        let reg = a.registry.as_ref().unwrap();
        assert!(reg.entries.contains_key(&customer), "registered the moment the export was read — nothing drawn yet");
        assert!(reg.entries.contains_key(&order));
        assert_eq!(a.doc.elements.len(), 0, "still nothing drawn — absorbing is not placing");

        // And they are in the workbench's elements, to pick: known, though drawn nowhere.
        key(&mut a, KeyCode::Esc);
        press(&mut a, "W");
        // Filed as the export files them: under its type group.
        for row in ["shapes", "ontology", "Object Type", "CRM"] {
            walk_to(&mut a, row);
            key(&mut a, KeyCode::Enter);
        }
        let names: Vec<String> = a.workbench.as_ref().unwrap().rows(a.registry.as_ref()).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["shapes", "ontology", "Object Type", "CRM", "Customer", "Order"]);
        // Reading the folder again — a diagram made in it — does not drop what the export
        // defined: the export is still resident, and `:tree` still offers it.
        crate::workbench::new_diagram(&wb.root, "Scratch", View::default()).unwrap();
        a.rescan_workbench();
        assert!(a.registry.as_ref().unwrap().entries.contains_key(&customer));
    }

    #[test]
    fn an_import_that_says_a_drawn_type_differently_asks_and_taking_it_rewrites_the_file_that_draws_it() {
        let wb = bench("conflict");
        // Two diagrams already in the workbench, each drawing a Customer with no properties.
        // One carries the RID the export knows it by. The other was drawn by hand: the same
        // name, the same API name, the same kind — and it is not the export's to rewrite.
        let customer_file = |file: &str, rid: Option<&str>| {
            let mut doc = crate::model::Document::on(View::Ontology);
            let cust = doc.add(ObjectType, "Customer", 0.0, 0.0);
            let el = doc.element_mut(cust).unwrap();
            el.api_name = Some("customer".into());
            el.rid = rid.map(str::to_string);
            persistence::save(&Workspace::single(file.into(), doc), &wb.root.join(format!("{file}.json"))).unwrap();
        };
        customer_file("customers", Some("ri.customer"));
        customer_file("by-hand", None);
        let rows_of = |file: &str| -> Vec<(String, &'static str)> {
            let ws = persistence::load(&wb.root.join(format!("{file}.json"))).unwrap();
            ws.tabs[0].layers.iter().flat_map(|d| &d.elements).flat_map(|e| &e.properties).map(|p| (p.name.clone(), p.base_type.name())).collect()
        };

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        a.run_excmd("workbench".into());
        assert_eq!(a.registry.as_ref().unwrap().entries.len(), 2, "a RID is never matched to a name: they are two things");

        // An export defining Customer with two properties.
        let export = |name_is: &str| {
            format!(
                r#"{{
                "version": 2,
                "objectTypes": [
                    {{
                        "rid": "ri.customer", "id": "ot.customer", "apiName": "customer",
                        "displayMetadata": {{"displayName": "Customer"}},
                        "status": {{"type": "active"}}, "typeGroups": [], "interfaces": [],
                        "primaryKeys": ["p.id"], "titlePropertyId": null,
                        "properties": [
                            {{"id": "p.id", "apiName": "id", "displayMetadata": {{"displayName": "Id", "visibility": "NORMAL"}}, "status": {{"type": "active"}}, "baseType": {{"type": "STRING"}}}},
                            {{"id": "p.name", "apiName": "name", "displayMetadata": {{"displayName": "Name", "visibility": "NORMAL"}}, "status": {{"type": "active"}}, "baseType": {{"type": "{name_is}"}}}}
                        ],
                        "datasources": []
                    }}
                ],
                "interfaces": [], "relations": [], "actionTypes": [], "sharedProperties": []
            }}"#
            )
        };
        import_export(&mut a, "conflict", &export("STRING"));
        let st = a.conflictpick.as_ref().expect("the customer that carries the RID is drawn without the rows the export gives it");
        assert!(!st.reading, "a first import has no export before it to have changed from: straight to the question");
        assert_eq!(st.conflicts.len(), 1, "one resource, and the hand-drawn Customer is not it");
        assert_eq!((st.current().unwrap().name.as_str(), st.current().unwrap().files.len()), ("Customer", 1));
        let drawn = screen(&mut a);
        assert!(drawn.contains("resolve conflict 1 of 1") && drawn.contains("+ Name: string") && drawn.contains("1 file not open"), "the resolver draws its own dialog, over the tree: {drawn}");
        // It has the keyboard before the tree under it, and nothing under it takes a click.
        assert!(a.tree.is_some() && a.modal() && a.pointed().is_none());
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 60, 12);
        assert!(a.conflictpick.is_some() && a.tree.is_some());

        // k keeps it as it is drawn: nothing is written, and the next import asks again.
        press(&mut a, "k");
        assert!(a.conflictpick.is_none(), "the only conflict is answered, so the dialog closes itself");
        assert!(a.tree.is_some(), "and the tree it was over is still there to pick from");
        assert!(rows_of("customers").is_empty());
        assert!(matches!(&a.status, Some((m, Tone::Note)) if m.contains("kept as drawn")), "{:?}", a.status);
        // esc keeps it too, by leaving.
        import_export(&mut a, "conflict", &export("STRING"));
        assert!(a.conflictpick.as_ref().is_some_and(|st| !st.reading), "the same export again changed nothing, and the question still stands");
        key(&mut a, KeyCode::Esc);
        assert!(a.conflictpick.is_none() && a.tree.is_some(), "esc leaves the resolver, not the tree under it");
        assert!(rows_of("customers").is_empty(), "and what was left unanswered is kept");

        // I takes every one that is left — and taking is rewriting: the file that draws it,
        // on disk, since it is not open to be changed where it is.
        import_export(&mut a, "conflict", &export("STRING"));
        press(&mut a, "I");
        assert!(a.conflictpick.is_none());
        assert_eq!(rows_of("customers"), [("Id".to_string(), "string"), ("Name".to_string(), "string")]);
        assert!(rows_of("by-hand").is_empty(), "no RID, no match: the one drawn by hand is as it was");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("1 shape in 1 file rewritten")), "{:?}", a.status);
        let known = a.registry.as_ref().unwrap().by_token("ri.customer").unwrap();
        assert_eq!(known.properties.len(), 2, "and the registry, compiled from the disk, has it as it is now drawn");
        // Taken, it is up to date: the same export again has nothing to ask.
        import_export(&mut a, "conflict", &export("STRING"));
        assert!(a.conflictpick.is_none(), "an answer that was carried out is not asked for twice");

        // A newer export: what changed is said first, by name, and then asked about.
        import_export(&mut a, "conflict", &export("INTEGER"));
        let st = a.conflictpick.as_ref().unwrap();
        assert!(st.reading && st.changes.changed == ["Customer · Object Type"], "{:?}", st.changes);
        let drawn = screen(&mut a);
        assert!(drawn.contains("what the import changed") && drawn.contains("~ Customer"), "{drawn}");
        press(&mut a, "i");
        assert!(a.conflictpick.as_ref().is_some_and(|st| st.reading), "nothing is answered from the page that only says what changed");
        key(&mut a, KeyCode::Enter);
        assert!(screen(&mut a).contains("~ Name: string → integer"));
        press(&mut a, "i");
        assert_eq!(rows_of("customers")[1], ("Name".to_string(), "integer"));
    }

    /// `foundry_fixture_json` as a later export has it: Customer has gained a row, Order is
    /// gone — and the link to it with it — and an Invoice has come.
    fn later_export_json() -> String {
        foundry_fixture_json("")
            .replacen(
                r#""properties": [],"#,
                r#""properties": [{"id": "p.email", "apiName": "email", "displayMetadata": {"displayName": "Email", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}],"#,
                1,
            )
            .replace(r#""id": "ot.order", "apiName": "Order", "displayMetadata": {"displayName": "Order"}"#, r#""id": "ot.invoice", "apiName": "Invoice", "displayMetadata": {"displayName": "Invoice"}"#)
    }

    #[test]
    fn a_second_import_keeps_what_is_open_says_what_changed_and_marks_what_is_gone() {
        let mut a = app();
        let _wb = in_bench(&mut a, "update");
        import_export(&mut a, "update", &foundry_fixture_json(""));
        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);
        expand_on(&mut a, Via::Line(RelationKind::LinkType));
        key(&mut a, KeyCode::Enter);
        let (customer, order) = (a.doc.elements[0].id, a.doc.elements[1].id);
        assert_eq!(a.problems(), 0);
        assert!(a.dirty(), "a diagram being drawn, and not saved yet");

        // The ontology moved on in Foundry. Importing it again asks nothing about unsaved
        // work, because it takes nothing away: the diagram is still here, as it was drawn.
        import_export(&mut a, "update", &later_export_json());
        assert!(a.confirm.is_none());
        assert_eq!((a.tab_name(), a.doc.elements.len(), a.doc.relations.len()), ("Customer", 2, 1));
        let st = a.conflictpick.as_ref().expect("there was an export before, and this one differs");
        assert!(st.reading);
        assert_eq!((st.changes.added.as_slice(), st.changes.changed.as_slice(), st.changes.removed.as_slice()), (["Invoice · Object Type".to_string()].as_slice(), ["Customer · Object Type".to_string()].as_slice(), ["Order · Object Type".to_string()].as_slice()));
        assert_eq!((st.changes.connections_added, st.changes.connections_removed), (0, 1), "the link went with the type at its far end");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("1 new, 1 changed, 1 gone") && m.contains("1 type is drawn differently")), "{:?}", a.status);
        let drawn = screen(&mut a);
        assert!(drawn.contains("+ Invoice") && drawn.contains("- Order") && drawn.contains(":lint goes to it"), "{drawn}");

        // On to the one type drawn differently; taken, it is an edit like any other — made
        // where the diagram is open, one undo step, and nothing written behind its back.
        key(&mut a, KeyCode::Enter);
        assert!(screen(&mut a).contains("all of them open here"));
        press(&mut a, "i");
        assert!(a.conflictpick.is_none());
        let rows = |a: &App| a.doc.element(customer).unwrap().properties.len();
        assert_eq!(rows(&a), 1, "Customer has the row the export gained");
        assert!(matches!(&a.status, Some((m, Tone::Good)) if m.contains("1 shape in what is open")), "{:?}", a.status);
        key(&mut a, KeyCode::Esc);
        press(&mut a, "u");
        assert_eq!(rows(&a), 0, "u takes it back");
        a.on_key(Stroke::ctrl('r').event());
        assert_eq!(rows(&a), 1);

        // Order is gone from Foundry. It is still drawn — the app draws what it is asked —
        // and marked: the header counts it, :lint goes to it and says what to do.
        assert_eq!(a.doc.elements.len(), 2);
        assert_eq!(a.problems(), 1);
        a.set_cursor(customer);
        a.run_excmd("lint".into());
        assert_eq!(a.cursor, Some(order));
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.starts_with("Order: ") && m.contains("no longer defines")), "{:?}", a.status);
        a.run_excmd("problems".into());
        let listed = a.issues.as_ref().expect("and the problems panel lists it");
        assert_eq!((listed.rows.len(), listed.rows[0].what, listed.rows[0].kind.as_str()), (1, problems::What::Thing(order), "not in the export"));
        key(&mut a, KeyCode::Esc);
        // Deleted here too, the model is clean again.
        press(&mut a, "dy");
        assert_eq!((a.doc.elements.len(), a.problems()), (1, 0));
    }

    #[test]
    fn a_diagram_saved_and_opened_in_another_session_is_still_known_by_its_rids() {
        let mut a = app();
        let wb = in_bench(&mut a, "reopen");
        import_export(&mut a, "reopen", &foundry_fixture_json(""));
        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);
        let file = wb.root.join("crm.json");
        a.run_excmd(format!("w {}", file.display()));
        // The export is kept in the workbench — a copy, and not a row: it is not a diagram.
        assert!(wb.root.join(crate::workbench::EXPORT).is_file());
        assert_eq!(crate::registry::diagram_files(&wb.root), std::slice::from_ref(&file));
        // And the RID is in the file, on the shape: that, and nothing the session knew.
        let saved = persistence::load(&file).unwrap();
        let rids: Vec<Option<&str>> = saved.tabs[0].layers.iter().flat_map(|d| &d.elements).map(|e| e.rid.as_deref()).collect();
        assert_eq!(rids, [Some("ot.customer")]);

        // Another day. Nothing is imported: opening the workbench reads the export back.
        let mut b = app();
        b.run_excmd(format!("workbench {}", wb.root.display()));
        b.run_excmd("workbench".into());
        assert!(b.ontology.is_some(), "the workbench's own export, with no :import");
        b.run_excmd("tree".into());
        assert!(b.tree.is_some(), "and :tree lists it");
        key(&mut b, KeyCode::Esc);
        b.run_excmd(format!("open {}", file.display()));
        assert_eq!(b.doc.elements.len(), 1);
        b.set_cursor(b.doc.elements[0].id);
        // The shape from the file is the export's Customer — by its RID — so e offers what
        // the export connects it to. (It did nothing here once: what a shape was, was kept in
        // memory, and did not outlive the session that placed it.)
        expand_on(&mut b, Via::Line(RelationKind::LinkType));
        key(&mut b, KeyCode::Enter);
        let order = b.doc.elements.iter().find(|e| e.display() == "Order").expect("Order, from the export");
        assert_eq!(order.rid.as_deref(), Some("ot.order"));
        let link = b.doc.relations.iter().find(|r| r.kind == RelationKind::LinkType).expect("and the link, as the export has it");
        assert_eq!((link.tail_label.as_deref(), link.head_label.as_deref()), (Some("orders"), Some("customer")));

        // A shape nobody imported can be said to be a resource: its RID, in the properties.
        b.run_excmd("add object_type".into());
        key(&mut b, KeyCode::Esc);
        let by_hand = b.cursor.unwrap();
        press(&mut b, "e");
        assert!(b.expandpick.is_none(), "drawn by hand, it is nothing the export knows");
        form::apply(&mut b.doc, Target::Element(by_hand), "rid", "ot.customer").unwrap();
        assert_eq!(b.doc.element(by_hand).unwrap().rid.as_deref(), Some("ot.customer"));
    }

    #[test]
    fn grep_searches_every_diagram_s_contents_not_just_names_on_screen_and_opens_a_hit() {
        let wb = bench("grep");
        // Two files sharing one real element (the same API name), neither named anything
        // like the query below — it has to be found by what is drawn inside.
        for file in ["a.json", "unrelated_name.json"] {
            let mut doc = crate::model::Document::on(View::Ontology);
            let id = doc.add(ObjectType, "Customer", 0.0, 0.0);
            doc.element_mut(id).unwrap().api_name = Some("customer".into());
            persistence::save(&Workspace::single("t".into(), doc), &wb.root.join(file)).unwrap();
        }

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        assert!(a.workbench.is_some());

        // A `g` that is not followed by `/` is dropped, and the next key is its own again.
        press(&mut a, "gj");
        assert!(a.grep.is_none() && a.workbench.as_ref().unwrap().sel == 0, "the chord's second key is spent on the chord");
        press(&mut a, "g/customer");
        assert!(a.grep.is_some(), "g/ opens the content search");
        assert!(a.workbench.is_some(), "the workbench stays up under it");
        let drawn = screen(&mut a);
        assert!(drawn.contains("Customer — Object Type") && drawn.contains("unrelated_name.json"), "a row for each file it is drawn in: {drawn}");
        // The second hit, by a click: the search and the workbench under it both close.
        let rows = rows_on_screen(&mut a, 120, 34);
        let row = rows.iter().position(|r| r.contains("unrelated_name.json") && r.contains("Customer —")).unwrap() as u16;
        let col = rows[row as usize].find("Customer").unwrap() as u16;
        mouse(&mut a, MouseEventKind::Moved, col, row);
        assert_eq!(a.pointed().map(|r| r.y), Some(row));
        key(&mut a, KeyCode::Esc);
        assert!(a.grep.is_none() && a.workbench.is_some(), "esc backs out to the tree, not to the diagram");

        press(&mut a, "g/customer");
        key(&mut a, KeyCode::Enter);
        assert!(a.grep.is_none(), "picking a hit closes the search");
        assert!(a.workbench.is_none(), "and the workbench it was searching");
        assert_eq!(a.tab_name(), "a", "the first of the two files this one shape is seen in");
    }

    #[test]
    fn deleting_an_element_s_last_diagram_drops_it_from_the_registry_as_soon_as_it_is_saved() {
        let wb = bench("stale");
        diagram_of(&wb.root.join("assets.json"), &["Asset"]);

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        let known = |a: &App| a.registry.as_ref().unwrap().entries.values().any(|e| e.name == "Asset");
        assert!(known(&a), "compiled fresh on open");

        // Open the diagram — which hides the panel — delete its only element, and save.
        walk_to(&mut a, "assets.json");
        key(&mut a, KeyCode::Enter);
        assert!(a.workbench.is_none(), "the panel is hidden for the whole of this");
        press(&mut a, "dy");
        assert!(a.doc.elements.is_empty());
        assert!(known(&a), "not yet: the registry is what is on disk, and the file still draws it");
        a.run_excmd("w".into());

        // Gone at once — with no need to raise the panel for it to catch up.
        assert!(!known(&a), "dropped from the last diagram that had it, dropped from the registry");
    }

    /// A workbench with one diagram: a location, a datacenter in it, and in the datacenter
    /// two networks side by side.
    fn nested_bench(tag: &str) -> Bench {
        let wb = bench(tag);
        let mut zone = crate::model::Document::on(View::Infrastructure);
        let boxed = |d: &mut crate::model::Document, kind, name: &str, (x, y, w, h): (f64, f64, f64, f64)| {
            let id = d.add(kind, name, x, y);
            let e = d.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        };
        boxed(&mut zone, ShapeKind::Location, "Chicago", (0.0, 0.0, 120.0, 40.0));
        boxed(&mut zone, ShapeKind::Datacenter, "ORD", (4.0, 4.0, 110.0, 30.0));
        boxed(&mut zone, ShapeKind::Network, "ORD network", (8.0, 8.0, 40.0, 14.0));
        boxed(&mut zone, ShapeKind::Network, "ORD backup", (56.0, 8.0, 40.0, 14.0));
        persistence::save(&Workspace::single("zone".into(), zone), &wb.root.join("zone.json")).unwrap();
        wb
    }

    /// The rows `e` offers on the shape of this name, as they are read.
    fn offered(a: &mut App, name: &str) -> Vec<String> {
        let id = a.doc.elements.iter().find(|e| e.display() == name).unwrap_or_else(|| panic!("no {name}")).id;
        a.set_cursor(id);
        press(a, "e");
        let rows = a.expandpick.as_ref().map(|st| st.rows.iter().map(|r| format!("{} {}", r.verb, r.other_label)).collect()).unwrap_or_default();
        if a.expandpick.is_some() {
            key(a, KeyCode::Esc);
        }
        rows
    }

    /// `e` on the shape of this name, and enter on the row that reads so.
    fn expand_to(a: &mut App, name: &str, row: &str) {
        let id = a.doc.elements.iter().find(|e| e.display() == name).unwrap_or_else(|| panic!("no {name}")).id;
        a.set_cursor(id);
        press(a, "e");
        let st = a.expandpick.as_mut().unwrap_or_else(|| panic!("e on {name} offers nothing"));
        st.sel = st.rows.iter().position(|r| format!("{} {}", r.verb, r.other_label) == row).unwrap_or_else(|| panic!("{name} is not offered {row:?}"));
        key(a, KeyCode::Enter);
    }

    #[test]
    fn e_draws_the_box_a_shape_is_in_around_it_and_the_box_that_one_is_in_around_both() {
        let wb = nested_bench("nest-out");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        for row in ["shapes", "infrastructure", "Network"] {
            walk_to(&mut a, row);
            key(&mut a, KeyCode::Enter);
        }
        walk_to(&mut a, "ORD network");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.doc.elements.len(), 1);
        // One step at a time: the network is in the datacenter, and the location is the
        // datacenter's to say.
        assert_eq!(offered(&mut a, "ORD network"), ["is hosted in ORD"]);
        expand_to(&mut a, "ORD network", "is hosted in ORD");
        let said = |a: &App| -> Vec<(String, String, &'static str)> {
            let name = |id| a.doc.element(id).unwrap().display();
            a.doc.held().into_iter().map(|h| (name(h.thing), name(h.boundary), h.says.unwrap())).collect()
        };
        assert_eq!(said(&a), [("ORD network".to_string(), "ORD".to_string(), "is hosted in")], "the datacenter is drawn around it");
        assert!(a.doc.relations.is_empty(), "and no line: where it is drawn is what says it");
        assert_eq!(a.doc.elements[0].display(), "ORD", "the box is under what it was drawn around");
        assert!(offered(&mut a, "ORD network").is_empty(), "drawn, it is not offered again");

        // The datacenter is in the location, and holds a second network.
        let mut rows = offered(&mut a, "ORD");
        rows.sort();
        assert_eq!(rows, ["holds ORD backup", "is located in Chicago"]);
        expand_to(&mut a, "ORD", "is located in Chicago");
        let mut now = said(&a);
        now.sort();
        assert!(now.contains(&("ORD".to_string(), "Chicago".to_string(), "is located in")), "{now:?}");
        assert!(now.contains(&("ORD network".to_string(), "ORD".to_string(), "is hosted in")), "the first nesting is as it was: {now:?}");
        assert_eq!(a.problems(), 0);

        // What the datacenter holds is put in it, beside what is there — and the datacenter
        // and the location around it are grown to hold it.
        expand_to(&mut a, "ORD", "holds ORD backup");
        let nested = |a: &App, thing: &str, boundary: &str| said(a).iter().any(|(t, b, _)| t == thing && b == boundary);
        assert!(nested(&a, "ORD backup", "ORD") && nested(&a, "ORD network", "ORD") && nested(&a, "ORD", "Chicago"), "{:?}", said(&a));
        let at = |name: &str| a.doc.elements.iter().find(|e| e.display() == name).map(|e| (e.x, e.y, e.right(), e.bottom())).unwrap();
        let (one, two) = (at("ORD network"), at("ORD backup"));
        assert!(one.2 <= two.0 || two.2 <= one.0 || one.3 <= two.1 || two.3 <= one.1, "the two networks do not lie on each other: {one:?} {two:?}");
        assert!(offered(&mut a, "ORD").is_empty() && offered(&mut a, "Chicago").is_empty(), "nothing is left to add");
        // One step each: undo takes the second network out and the boxes back to size.
        press(&mut a, "u");
        assert_eq!(a.doc.elements.len(), 3);
        assert!(nested(&a, "ORD", "Chicago"));
    }

    #[test]
    fn e_puts_what_a_box_holds_inside_it_and_a_shape_drawn_beside_its_box_is_moved_in() {
        let wb = nested_bench("nest-in");
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        for row in ["shapes", "infrastructure", "Datacenter"] {
            walk_to(&mut a, row);
            key(&mut a, KeyCode::Enter);
        }
        walk_to(&mut a, "ORD");
        key(&mut a, KeyCode::Enter);
        // Everything the datacenter holds, at once.
        let id = a.doc.elements[0].id;
        a.set_cursor(id);
        press(&mut a, "ea");
        let held = a.doc.held();
        // Five things said by position: the datacenter in the location, and each network in
        // the datacenter and so in the location.
        assert_eq!((a.doc.elements.len(), held.len()), (4, 5), "the location around it, the two networks in it: {held:?}");
        assert!(held.iter().all(|h| h.says.is_ok()));
        assert!(a.doc.relations.is_empty());

        // A network dragged out of the datacenter is offered its place again, and goes back.
        let net = a.doc.elements.iter().find(|e| e.display() == "ORD backup").unwrap().id;
        a.doc.element_mut(net).unwrap().x += 400.0;
        assert_eq!(offered(&mut a, "ORD backup"), ["is hosted in ORD"]);
        expand_to(&mut a, "ORD backup", "is hosted in ORD");
        let (n, dc) = (a.doc.element(net).unwrap(), a.doc.elements.iter().find(|e| e.display() == "ORD").unwrap());
        assert!(n.inside(dc), "moved into the box it is in");
        assert_eq!(a.doc.elements.len(), 4, "and nothing drawn twice");
    }

    #[test]
    fn closing_a_tab_with_unsaved_changes_raises_a_dialog_that_keys_and_clicks_answer() {
        let mut a = app();
        two(&mut a);
        a.run_excmd("tabnew freeform second".into());
        two(&mut a);
        press(&mut a, "gc");
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)));
        let shown = screen(&mut a);
        for what in ["close \"second\" — unsaved changes", "s  save and close", "y  close without saving", "n  keep it open"] {
            assert!(shown.contains(what), "{what}: {shown}");
        }
        // A key that is no answer leaves it up, and nothing reaches the diagram under it.
        let shapes = a.doc.elements.len();
        press(&mut a, "x");
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)));
        assert_eq!(a.doc.elements.len(), shapes);
        // A click off it keeps the tab open, as esc does.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), 0, 10);
        assert!(a.confirm.is_none());
        assert_eq!((a.tabs.len(), a.doc.elements.len()), (2, shapes));
        // The rows are walked, and a click on one is its answer.
        press(&mut a, "gcj");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.tabs.len(), 1, "enter on the second row closes without saving");
        a.run_excmd("tabnew freeform third".into());
        two(&mut a);
        press(&mut a, "gc");
        drawn(&mut a);
        let (row, _) = a.asking.drawn.borrow()[1];
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), row.x + 2, row.y);
        assert!(a.confirm.is_none());
        assert_eq!(a.tabs.len(), 1, "closed by the click");
        // An architecture tab turned to an empty layer still has work on its other layers.
        a.run_excmd("tabnew architecture fourth".into());
        two(&mut a);
        let (views, showing) = a.layers();
        a.switch_layer((showing + 1) % views.len());
        assert!(a.doc.elements.is_empty());
        press(&mut a, "gc");
        assert!(matches!(a.confirm, Some(Confirm::CloseTab)), "asked, though nothing is drawn on the layer on screen");
    }

    #[test]
    fn enter_opens_a_registry_element_in_a_new_tab_and_expands_its_real_relation_while_i_inserts_into_the_open_one() {
        let wb = bench("registry-key");
        // One diagram has Order linked to Customer; a second, unrelated one draws Customer
        // again on its own — the shared object type the registry has to merge, and the real
        // relation only the first diagram knows of.
        let mut orders = crate::model::Document::on(View::Ontology);
        let order = orders.add(ObjectType, "Order", 0.0, 0.0);
        orders.element_mut(order).unwrap().api_name = Some("order".into());
        let customer = orders.add(ObjectType, "Customer", 20.0, 0.0);
        orders.element_mut(customer).unwrap().api_name = Some("customer".into());
        orders.connect(RelationKind::LinkType, order, customer).unwrap();
        persistence::save(&Workspace::single("orders".into(), orders), &wb.root.join("orders.json")).unwrap();
        let mut customers = crate::model::Document::on(View::Ontology);
        let again = customers.add(ObjectType, "Customer", 0.0, 0.0);
        customers.element_mut(again).unwrap().api_name = Some("customer".into());
        persistence::save(&Workspace::single("customers".into(), customers), &wb.root.join("customers.json")).unwrap();

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        for row in ["shapes", "ontology", "Object Type"] {
            walk_to(&mut a, row);
            key(&mut a, KeyCode::Enter);
        }
        let drawn = screen(&mut a);
        assert!(drawn.contains("◆ Customer (2)") && drawn.contains("◆ Order") && !drawn.contains("◆ Order ("), "two diagrams draw Customer, one draws Order: {drawn}");
        walk_to(&mut a, "Order");

        // Enter starts a fresh tab holding just this one element — not the diagram already
        // open; that is `i`, below. The tab count does not grow only because the session's
        // starting tab was still blank, and gives way.
        let tabs_before = a.tabs.len();
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.tabs.len(), tabs_before, "the blank starting tab is replaced by the fresh one, not added to");
        assert_eq!((a.tab_name(), a.doc.metadata.view, a.layers().0.len()), ("Order", View::Ontology, 5), "an architecture tab, on the element's own layer");
        assert_eq!(a.doc.elements.iter().map(|e| (e.display(), e.api_name.clone())).collect::<Vec<_>>(), [("Order".to_string(), Some("order".to_string()))]);
        assert!(a.workbench.is_none(), "opening an element hides the panel, as picking a tree resource does — so the diagram's keys (e) work right after");

        press(&mut a, "e");
        assert!(a.expandpick.is_some(), "Order's real link to Customer, from the other diagram, is offered");
        assert!(screen(&mut a).contains("what this connects to"), "the expand picker draws its own dialog");
        key(&mut a, KeyCode::Enter);
        assert!(a.expandpick.is_none());
        assert_eq!(a.doc.elements.len(), 2, "Customer is now on this diagram too");
        assert!(a.doc.elements.iter().any(|e| e.display() == "Customer"));
        assert!(a.doc.relations.iter().any(|r| r.kind == RelationKind::LinkType));

        // `i`, by contrast, inserts into the tab already open — on the layer the element
        // belongs on, turned to if another was showing.
        on_layer(&mut a, View::Data);
        press(&mut a, "W");
        walk_to(&mut a, "Customer");
        let tabs_before = a.tabs.len();
        press(&mut a, "i");
        assert_eq!((a.tabs.len(), a.tab_name()), (tabs_before, "Order"), "no new tab — inserted into this one");
        assert_eq!(a.doc.metadata.view, View::Ontology, "on its own layer, not the one that happened to be showing");
        assert_eq!(a.doc.elements.len(), 3);
        assert!(a.workbench.is_none(), "hides the panel too, as enter does");
        assert_eq!(a.problems(), 0);

        // On a row that is not an element, `i` says what it is for.
        press(&mut a, "W");
        walk_to(&mut a, "orders.json");
        press(&mut a, "i");
        assert!(a.workbench.is_some());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("stand on one under shapes")), "{:?}", a.status);
    }

    #[test]
    fn a_reference_drawn_in_one_diagram_is_offered_by_e_in_another_and_made_as_a_reference() {
        let wb = bench("registry-ref");
        // An architecture file: Customer on the ontology layer, embodied by a database on
        // the infrastructure layer that stores an entity on the data layer.
        let mut tab = Tab::new("model", View::Ontology);
        let at = |view| View::FIVE.iter().position(|v| *v == view).unwrap();
        let entity = tab.layers[at(View::Data)].add(Entity, "customer", 0.0, 0.0);
        let db = tab.layers[at(View::Infrastructure)].add(Database, "CRM DB", 0.0, 0.0);
        tab.layers[at(View::Infrastructure)].toggle_ref(db, Ref { layer: crate::ontology::Layer::Data, id: entity });
        let customer = tab.layers[at(View::Ontology)].add(ObjectType, "Customer", 0.0, 0.0);
        tab.layers[at(View::Ontology)].toggle_ref(customer, Ref { layer: crate::ontology::Layer::Infrastructure, id: db });
        persistence::save(&Workspace { tabs: vec![tab], ..Workspace::new() }, &wb.root.join("model.json")).unwrap();

        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        for row in ["shapes", "infrastructure", "Database", "CRM DB"] {
            walk_to(&mut a, row);
            key(&mut a, KeyCode::Enter);
        }
        assert_eq!((a.tab_name(), a.doc.metadata.view), ("CRM DB", View::Infrastructure), "a tab of its own, on the layer a database is on");

        // The database stores an entity beneath it and embodies an object type above it:
        // both are references in the file it was read from, and both are offered — neither
        // as a line, each by the ontology's verb read from this end.
        press(&mut a, "e");
        let mut offered: Vec<(Via, &str, String)> = a.expandpick.as_ref().unwrap().rows.iter().map(|r| (r.edge.via, r.verb, r.other_label.clone())).collect();
        offered.sort_by(|x, y| x.2.cmp(&y.2));
        let stores = crate::ontology::refers(Database, Entity).unwrap();
        let embodies = crate::ontology::read_back(crate::ontology::refers(ObjectType, Database).unwrap()).unwrap();
        assert_eq!(offered, [(Via::Reference, embodies, "Customer".to_string()), (Via::Reference, stores, "customer".to_string())]);
        press(&mut a, "a");

        assert_eq!((a.doc.elements.len(), a.doc.relations.len()), (1, 0), "nothing is drawn beside the database: what crosses layers is not a line");
        let db = a.cursor.unwrap();
        let layers = &a.tabs[a.tab].layers;
        let (entity, customer) = (&layers[at(View::Data)].doc.elements, &layers[at(View::Ontology)].doc.elements);
        assert_eq!((entity.len(), customer.len()), (1, 1), "each on its own layer");
        assert_eq!(a.doc.element(db).unwrap().refs, [Ref { layer: crate::ontology::Layer::Data, id: entity[0].id }], "the database refers down, to the entity");
        assert_eq!(customer[0].refs, [Ref { layer: crate::ontology::Layer::Infrastructure, id: db }], "and the object type, on its own layer, refers down to the database");
        assert_eq!(a.problems(), 0, "all of it as the rules have it");
        press(&mut a, "e");
        assert!(a.expandpick.is_none(), "and nothing is left to add");
    }

    #[test]
    fn the_file_keys_are_refused_among_the_elements_with_what_to_do_instead() {
        let wb = bench("notafile");
        diagram_of(&wb.root.join("assets.json"), &["Asset"]);
        let mut a = app();
        a.run_excmd(format!("workbench {}", wb.root.display()));
        walk_to(&mut a, "shapes");
        for (keys, on) in [("n", "shapes"), ("N", "shapes"), ("r", "shapes"), ("m", "shapes"), ("d", "shapes")] {
            a.status = None;
            press(&mut a, keys);
            let st = a.workbench.as_ref().unwrap();
            assert!(st.editing.is_none() && st.grabbed.is_none() && a.confirm.is_none(), "{keys} did something on {on}");
            assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("a shape is not a file") && m.contains("enter opens it")), "{keys}: {:?}", a.status);
        }
        // Folded and unfolded by the arrows, as a folder is.
        key(&mut a, KeyCode::Right);
        assert_eq!(a.workbench.as_ref().unwrap().count(a.registry.as_ref()), 4, "the file, the gap, elements, and the one layer under it");
        key(&mut a, KeyCode::Left);
        assert_eq!(a.workbench.as_ref().unwrap().count(a.registry.as_ref()), 3);
        // On a file the same keys are the file's, as they were.
        walk_to(&mut a, "assets.json");
        press(&mut a, "m");
        assert!(a.workbench.as_ref().unwrap().grabbed.is_some());
    }

    #[test]
    fn e_is_refused_with_a_reason_on_a_shape_nothing_was_imported_for_and_the_table_lists_the_panels() {
        let mut a = app();
        two(&mut a);
        press(&mut a, "e");
        assert!(a.expandpick.is_none());
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains("left to add") && m.contains("o opens")), "{:?}", a.status);
        assert!(a.last_resolved.starts_with("refused"), "and :debug's last key says the table refused it: {}", a.last_resolved);

        // Every new surface is in :debug's list while it is up, and has the mouse.
        a.saved = a.serialized();
        let _wb = in_bench(&mut a, "panels");
        let panels = |a: &App| a.debug_rows().into_iter().find(|(name, _)| *name == "panels").map(|(_, v)| v).unwrap();
        a.run_excmd("import!".into());
        assert_eq!(panels(&a), "import");
        assert!(a.modal());
        key(&mut a, KeyCode::Esc);
        import_export(&mut a, "panels", &foundry_fixture_json(""));
        assert_eq!(panels(&a), "tree");
        tree_on(&mut a, "Customer");
        key(&mut a, KeyCode::Enter);
        press(&mut a, "e");
        assert_eq!(panels(&a), "expand");
        assert!(a.modal());
        // The command line is a colon away from it, as from the tree; both close for it.
        press(&mut a, ":");
        assert!(a.expandpick.is_none() && a.cmdline.is_some());
        key(&mut a, KeyCode::Esc);
        a.run_excmd("tree".into());
        press(&mut a, ":");
        assert!(a.tree.is_none() && a.cmdline.is_some());
        key(&mut a, KeyCode::Esc);
        press(&mut a, "Wg/");
        assert_eq!(panels(&a), "workbench grep");
    }

    #[test]
    fn import_with_no_path_opens_a_browser_that_walks_and_imports_a_file() {
        let dir = std::env::temp_dir().join(format!("shapes-importdlg-app-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.json"), foundry_fixture_json("")).unwrap();

        let mut a = app();
        let _wb = in_bench(&mut a, "browser");
        a.run_excmd("import".into());
        assert!(a.importdlg.is_some(), "no path opens the browser instead of an error");
        a.importdlg.as_mut().unwrap().folder.dir = dir.clone();
        a.importdlg.as_mut().unwrap().folder.read();
        assert!(screen(&mut a).contains("shapes — import"), "and it is drawn");
        key(&mut a, KeyCode::Down); // "sub"
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.importdlg.as_ref().unwrap().folder.dir, dir.join("sub"), "enter walks into a folder");
        press(&mut a, "h");
        assert_eq!(a.importdlg.as_ref().unwrap().folder.dir, dir, "h comes back up");
        // The file, by the mouse: one click stands on it, a second imports it.
        let (row, at) = {
            shown(&mut a);
            let st = a.importdlg.as_ref().unwrap();
            let at = st.folder.entries.iter().position(|e| e.name == "a.json").unwrap();
            let (row, _) = *st.drawn.borrow().iter().find(|(_, i)| *i == at).expect("the file is a row");
            (row, at)
        };
        a.last_click = None;
        click(&mut a, row.x + 2, row.y);
        assert_eq!(a.importdlg.as_ref().map(|s| s.folder.sel), Some(at), "one click stands on the row");
        assert_eq!(a.pointed().map(|r| r.y), Some(row.y), "which is the one the pointer is on");
        click(&mut a, row.x + 2, row.y);
        std::fs::remove_dir_all(&dir).ok();

        assert!(a.importdlg.is_none(), "picking a file closes the dialog");
        assert!(a.ontology.is_some());
        assert_eq!(a.doc.elements.len(), 0, "empty until a resource is picked from :tree, as with :import <path>");
    }

    #[test]
    fn import_asks_first_when_there_is_unsaved_work_it_would_replace() {
        let dir = std::env::temp_dir().join(format!("shapes-importdlg-dirty-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();

        let mut a = app();
        two(&mut a);
        // A draw.io file comes in as a workspace of its own, in place of this one.
        std::fs::write(dir.join("a.drawio"), crate::drawio_export::to_xml(&a.doc)).unwrap();
        std::fs::write(dir.join("b.json"), foundry_fixture_json("")).unwrap();
        let pick = |a: &mut App, down: usize| {
            a.run_excmd("import".into());
            a.importdlg.as_mut().unwrap().folder.dir = dir.clone();
            a.importdlg.as_mut().unwrap().folder.read();
            for _ in 0..down {
                key(a, KeyCode::Down); // ".." is first
            }
            key(a, KeyCode::Enter);
        };
        pick(&mut a, 1);
        assert!(a.importdlg.is_none());
        assert!(matches!(a.confirm, Some(Confirm::Discard(Pending::Import(_)))), "unsaved work is asked about first, as with :import <path>");
        press(&mut a, "n");
        assert_eq!(a.doc.elements.len(), 2, "and n keeps it");

        // An ontology export replaces nothing, so it has nothing to ask about — here it is
        // only refused, for want of a workbench to keep it in.
        pick(&mut a, 2);
        std::fs::remove_dir_all(&dir).ok();
        assert!(a.confirm.is_none(), "{:?}", a.confirm);
        assert!(matches!(&a.status, Some((m, Tone::Bad)) if m.contains(":workbench <dir> first")), "{:?}", a.status);
        assert_eq!(a.doc.elements.len(), 2);
    }

    #[test]
    fn esc_cancels_the_import_browser_with_nothing_changed() {
        let mut a = app();
        let (crm, _) = two(&mut a);
        a.run_excmd("import".into());
        assert!(a.importdlg.is_some());
        // The walk's letters are the dialog's while it is up, not the diagram's.
        press(&mut a, "x");
        key(&mut a, KeyCode::Esc);
        assert!(a.importdlg.is_none());
        assert_eq!((a.doc.elements.len(), a.cursor), (2, Some(crm)));
    }
}

#[cfg(test)]
mod eyeball {
    //! Eyeball the screen: cargo test eyeball -- --ignored --nocapture
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn dump(term: &Terminal<TestBackend>) -> String {
        let buf = term.backend().buffer();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    #[ignore]
    fn render_the_general_palette() {
        let mut term = Terminal::new(TestBackend::new(118, 44)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("tabnew freeform gallery".into());
        a.run_excmd("grid off".into());
        let kinds = [
            ShapeKind::Triangle, ShapeKind::PredefinedProcess, ShapeKind::Document, ShapeKind::InternalStorage, ShapeKind::Cube, ShapeKind::Step,
            ShapeKind::Trapezoid, ShapeKind::Tape, ShapeKind::Note, ShapeKind::Card, ShapeKind::Callout, ShapeKind::StickFigure,
            ShapeKind::DataStorage, ShapeKind::Delay, ShapeKind::Display, ShapeKind::ManualInput, ShapeKind::OffPage, ShapeKind::BlockArrow,
            ShapeKind::DoubleArrow, ShapeKind::And, ShapeKind::Or, ShapeKind::Square, ShapeKind::Ellipse,
        ];
        let (mut x, mut y) = (1.0, 1.0);
        for (i, k) in kinds.iter().enumerate() {
            let (w, _) = k.default_size();
            a.doc.add(*k, k.short(), x, y);
            x += w + 3.0;
            if (i + 1) % 6 == 0 {
                x = 1.0;
                y += 8.0;
            }
        }
        a.set_cursor(0);
        a.cursor = None;
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_the_compass_in_the_add_dialog() {
        let mut term = Terminal::new(TestBackend::new(110, 30)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("add component".into());
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        a.on_key(keymap::Stroke::k('i').event());
        a.on_key(keymap::Stroke::ctrl('n').event());
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn write_every_export_of_the_stack_idiom() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom stack".into());
        let dir = std::env::temp_dir();
        for ext in ["svg", "pdf", "html", "png"] {
            a.run_excmd(format!("export {}", dir.join(format!("stack.{ext}")).display()));
            println!("{:?}", a.status);
        }
        a.run_excmd("export".into());
        let mut term = Terminal::new(TestBackend::new(90, 20)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_the_layer_browser() {
        let mut term = Terminal::new(TestBackend::new(120, 24)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom service".into());
        a.run_excmd("stack".into());
        a.on_key(keymap::Stroke::k('n').event());
        for c in "annotations".chars() {
            a.on_key(keymap::Stroke::k(c).event());
        }
        a.on_key(keymap::Stroke::code(KeyCode::Enter).event());
        a.on_key(keymap::Stroke::k('l').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_the_debug_panel() {
        let mut term = Terminal::new(TestBackend::new(120, 28)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom service".into());
        a.run_excmd("debug".into());
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        a.on_key(keymap::Stroke::k('u').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    /// `cargo test eyeball_the_start_workbench -- --ignored --nocapture`: the start dialog's
    /// workbench side — a folder being typed, over the ones opened before.
    #[test]
    #[ignore]
    fn eyeball_the_start_workbench() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.remember_workbenches(vec!["/Users/me/architecture/team".into(), "/Users/me/personal".into()]);
        a.on_key(keymap::Stroke::k(':').event());
        a.on_key(keymap::Stroke::k('w').event());
        a.on_key(keymap::Stroke::code(KeyCode::Enter).event());
        a.on_key(keymap::Stroke::k('k').event());
        for c in "retail/order-to-cash".chars() {
            a.on_key(keymap::Stroke::k(c).event());
        }
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        eprintln!("{}", dump(&term));
    }

    /// `cargo test eyeball_the_wire -- --ignored`: a mixed diagram in the wireframe ink, as text.
    #[test]
    #[ignore]
    fn eyeball_the_wire() {
        use ratatui::{backend::TestBackend, Terminal};
        wire::set_ink(wire::Ink::Lines);
        let mut a = App::new();
        a.loading = false;
        let x = a.doc.add(ShapeKind::Service, "Order service", 2.0, 2.0);
        let y = a.doc.add(ShapeKind::Api, "Orders API", 34.0, 2.0);
        let z = a.doc.add(ShapeKind::Node, "db host", 2.0, 12.0);
        let c = a.doc.add(ShapeKind::Cloud, "internet", 34.0, 12.0);
        let e = a.doc.add(ShapeKind::Ellipse, "customer", 62.0, 3.0);
        let d = a.doc.add(ShapeKind::Cylinder, "orders db", 62.0, 13.0);
        let dm = a.doc.add(ShapeKind::Diamond, "ok?", 20.0, 22.0);
        a.doc.connect(RelationKind::Request, x, y).unwrap();
        let r = a.doc.connect(RelationKind::Link, z, x).unwrap();
        a.doc.relation_mut(r).unwrap().label = Some("serves".into());
        a.doc.connect(RelationKind::Link, c, e).unwrap();
        let l = a.doc.connect(RelationKind::Link, y, d).unwrap();
        let mut n = a.doc.relation(l).unwrap().notation();
        n.route = crate::ontology::Route::Orthogonal;
        n.tail = crate::ontology::End::Bar;
        n.head = crate::ontology::End::Crow;
        a.doc.relation_mut(l).unwrap().style = Some(n);
        a.doc.connect(RelationKind::Link, z, dm).unwrap();
        a.set_cursor(x);
        let mut term = Terminal::new(TestBackend::new(90, 32)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        eprintln!("{}", dump(&term));
    }

    /// `cargo test eyeball_the_ruled_grid -- --ignored`: the screen with a ruled grid, as text.
    #[test]
    #[ignore]
    fn eyeball_the_ruled_grid() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.loading = false;
        let x = a.doc.add(ShapeKind::Box, "order", 4.0, 2.0);
        let y = a.doc.add(ShapeKind::Ellipse, "customer", 30.0, 4.0);
        a.doc.connect(RelationKind::Link, x, y).unwrap();
        a.doc.metadata.page.grid_style = crate::model::GridStyle::Lines;
        a.set_cursor(x);
        let mut term = Terminal::new(TestBackend::new(64, 14)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        eprintln!("{}", dump(&term));
    }

    /// `cargo test eyeball_branching -- --ignored --nocapture`: `o` off an object type — the
    /// palette with its suggested lines on top — and then the picker, grouped by family.
    #[test]
    #[ignore]
    fn eyeball_branching() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("view ontology".into());
        let t = a.doc.add(ShapeKind::ObjectType, "Truck", 4.0, 2.0);
        a.set_cursor(t);
        a.on_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
        let mut term = Terminal::new(TestBackend::new(110, 34)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        eprintln!("{}\n", dump(&term));
        a.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        let i = a.doc.add(ShapeKind::Interface, "Vehicle", 40.0, 2.0);
        a.relpick = Some(relpick::State::new(&a.doc, t, i, None));
        term.draw(|f| a.draw(f)).unwrap();
        eprintln!("{}", dump(&term));
    }

    /// `cargo test eyeball_both_themes -- --ignored`: the same screen in each palette, with
    /// the sheet up, to look at.
    #[test]
    #[ignore]
    fn eyeball_both_themes() {
        use ratatui::{backend::TestBackend, Terminal};
        for mode in [theme::Mode::Dark, theme::Mode::Light] {
            theme::set_mode(mode, theme::Source::Flag);
            let mut a = App::new();
            a.loading = false;
            let x = a.doc.add(ShapeKind::Service, "Order service", 2.0, 2.0);
            let y = a.doc.add(ShapeKind::Api, "Contacts API", 34.0, 2.0);
            let z = a.doc.add(ShapeKind::Node, "db host", 2.0, 12.0);
            a.doc.connect(RelationKind::Request, x, y).unwrap();
            let r = a.doc.connect(RelationKind::Link, z, x).unwrap();
            a.doc.relation_mut(r).unwrap().label = Some("serves".into());
            a.doc.element_mut(y).unwrap().color = Some(crate::ontology::Paint::Purple.into());
            a.set_cursor(x);
            a.on_key(keymap::Stroke::k('c').event());
            let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let light = mode == theme::Mode::Light;
            let o = crate::export::Options { appearance: if light { crate::export::Appearance::Light } else { crate::export::Appearance::Dark }, ..crate::export::Options::default() };
            let img = crate::render::rasterize_with(term.backend().buffer(), 18.0, crate::render::FONT_PATHS[0], None, &o).unwrap();
            let out = std::env::var("EYEBALL_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
            let path = std::path::PathBuf::from(out).join(format!("theme-{}.png", mode.name()));
            img.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        }
        theme::set_mode(theme::Mode::Dark, theme::Source::Default);
    }

    #[test]
    #[ignore]
    fn write_the_clean_preview() {
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("tabnew freeform sketch".into());
        let x = a.doc.add(ShapeKind::Box, "test", 2.0, 2.0);
        let y = a.doc.add(ShapeKind::Box, "test", 40.0, 2.0);
        a.doc.connect(RelationKind::Link, x, y).unwrap();
        let c = a.doc.add(ShapeKind::Cloud, "internet", 2.0, 12.0);
        let d = a.doc.add(ShapeKind::Cylinder, "db", 40.0, 12.0);
        let r = a.doc.connect(RelationKind::Link, c, d).unwrap();
        let mut n = a.doc.relation(r).unwrap().notation();
        n.line = crate::ontology::LineStyle::Dashed;
        n.head = crate::ontology::End::Triangle;
        a.doc.relation_mut(r).unwrap().style = Some(n);
        let mut path = std::path::PathBuf::from("/private/tmp/claude-501/-Users-circuits-code-offgriddev-shapes/f7dc6f1a-b208-4bd7-9a3b-d2dd0f5427f4/scratchpad");
        path.push("clean.png");
        let o = crate::export::Options::preview();
        println!("{:?}", crate::export::write(&a.doc, "t", &o, &path));
        path.set_extension("svg");
        let o2 = crate::export::Options { format: crate::export::Format::Svg, ..crate::export::Options::preview() };
        println!("{:?}", crate::export::write(&a.doc, "t", &o2, &path));
        path.set_extension("pdf");
        let o3 = crate::export::Options { format: crate::export::Format::Pdf, ..crate::export::Options::preview() };
        println!("{:?}", crate::export::write(&a.doc, "t", &o3, &path));
    }

    #[test]
    #[ignore]
    fn render_the_start_dialog() {
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let mut a = App::new();
        a.on_key(keymap::Stroke::k(' ').event());
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        for c in "claims".chars() {
            a.on_key(keymap::Stroke::k(c).event());
        }
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_a_link_with_erd_ends_and_three_labels() {
        let mut term = Terminal::new(TestBackend::new(80, 14)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("tabnew freeform erd".into());
        let x = a.doc.add(ShapeKind::Box, "Customer", 2.0, 3.0);
        let y = a.doc.add(ShapeKind::Box, "Order", 40.0, 3.0);
        let r = a.doc.connect(RelationKind::Link, x, y).unwrap();
        {
            let rel = a.doc.relation_mut(r).unwrap();
            rel.style = Some(crate::ontology::Notation { line: crate::ontology::LineStyle::Solid, tail: crate::ontology::End::Bar, head: crate::ontology::End::Crow, width: 1, color: None, route: crate::ontology::Route::Straight, end_size: crate::ontology::EndSize::Normal, opacity: 100 });
            rel.tail_label = Some("1".into());
            rel.label = Some("places".into());
            rel.head_label = Some("n".into());
        }
        a.set_cursor(x);
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_the_config_panel() {
        let mut term = Terminal::new(TestBackend::new(90, 16)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom service".into());
        a.on_key(keymap::Stroke::k('c').event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::k('i').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_reshape_handles() {
        let mut term = Terminal::new(TestBackend::new(70, 16)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("add circle".into());
        a.on_key(keymap::Stroke::k('d').event());
        a.on_key(keymap::Stroke::k('b').event());
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        a.on_key(keymap::Stroke::k('i').event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::code(KeyCode::Enter).event());
        a.on_key(keymap::Stroke::k('j').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_two_tabs_with_the_grid() {
        let mut term = Terminal::new(TestBackend::new(100, 18)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom service".into());
        a.run_excmd("tabrename claims".into());
        a.run_excmd("tabnew freeform whiteboard".into());
        a.run_excmd("add box".into());
        a.on_key(keymap::Stroke::k('p').event());
        a.on_key(keymap::Stroke::k('l').event());
        a.on_key(keymap::Stroke::k('a').event());
        a.on_key(keymap::Stroke::k('n').event());
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_basic_shapes() {
        let mut term = Terminal::new(TestBackend::new(100, 26)).unwrap();
        let mut a = App::new();
        a.loading = false;
        let mut x = 2.0;
        for k in [ShapeKind::Box, ShapeKind::Circle, ShapeKind::Diamond, ShapeKind::Cylinder, ShapeKind::Cloud, ShapeKind::Text] {
            let id = a.doc.add(k, k.name(), x, 3.0);
            x += k.default_size().0 + 4.0;
            a.set_cursor(id);
        }
        let c = a.doc.add(ShapeKind::Service, "Billing", 2.0, 14.0);
        a.doc.connect(RelationKind::Link, 0, c).unwrap();
        a.doc.connect(RelationKind::Link, 5, 1).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    /// `cargo test eyeball_the_pointer -- --ignored --nocapture`: what the mouse raises —
    /// the arrows on a hovered shape, the menu a right-click brings, and the properties
    /// dialog beside the shape.
    #[test]
    #[ignore]
    fn eyeball_the_pointer() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        wire::set_ink(wire::Ink::Lines);
        let mut term = Terminal::new(TestBackend::new(110, 20)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom request".into());
        a.camera = (0.0, 0.0);
        let at = |kind, col, row| MouseEvent { kind, column: col, row, modifiers: KeyModifiers::NONE };
        a.on_mouse(at(MouseEventKind::Moved, 8, 6));
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}\n", dump(&term));
        a.on_mouse(at(MouseEventKind::Down(MouseButton::Right), 8, 6));
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}\n", dump(&term));
        a.on_key(keymap::Stroke::code(KeyCode::Enter).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    /// `cargo test eyeball_the_five_layers -- --ignored --nocapture`: the stack idiom, one
    /// screen a layer, then the reference picker on a database — to read what the header's
    /// strip, a layer's lines and a shape's references look like.
    #[test]
    #[ignore]
    fn eyeball_the_five_layers() {
        wire::set_ink(wire::Ink::Lines);
        let mut term = Terminal::new(TestBackend::new(124, 22)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom stack".into());
        for view in View::FIVE {
            a.run_excmd(format!("view {}", view.name()));
            term.draw(|f| a.draw(f)).unwrap();
            println!("{}\n", dump(&term));
        }
        a.run_excmd("view infrastructure".into());
        if let Some(db) = a.doc.elements.iter().find(|e| e.kind == ShapeKind::Database).map(|e| e.id) {
            a.set_cursor(db);
        }
        a.on_key(keymap::Stroke::k('R').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}\n", dump(&term));
        // And from a shape that does refer: an entity, with the database it is stored in.
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        a.run_excmd("idiom network".into());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}\n", dump(&term));
        a.run_excmd("view data".into());
        a.on_key(keymap::Stroke::k('R').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }

    #[test]
    #[ignore]
    fn render_the_stack_idiom() {
        let mut term = Terminal::new(TestBackend::new(110, 42)).unwrap();
        let mut a = App::new();
        a.loading = false;
        a.run_excmd("idiom request".into());
        a.on_key(keymap::Stroke::code(KeyCode::Tab).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
        a.on_key(keymap::Stroke::k('?').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        a.run_excmd("add".into());
        a.on_key(keymap::Stroke::k('d').event());
        a.on_key(keymap::Stroke::k('a').event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        a.on_key(keymap::Stroke::code(KeyCode::Esc).event());
        a.on_key(keymap::Stroke::code(KeyCode::Enter).event());
        a.on_key(keymap::Stroke::k('j').event());
        a.on_key(keymap::Stroke::code(KeyCode::Enter).event());
        term.draw(|f| a.draw(f)).unwrap();
        println!("{}", dump(&term));
    }
}
