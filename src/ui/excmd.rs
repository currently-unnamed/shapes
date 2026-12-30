//! The `:` line's vocabulary — what a typed word names, and which one a typed *prefix* of it
//! means. What each one actually **does** lives in `App::run_excmd`: a table describes,
//! `mod.rs` acts.
//!
//! Resolution is vim's own rule: an exact alias wins outright, then a unique prefix of the
//! canonical name. `:h` is registered as help's alias rather than inferred, so it can never
//! collide with another `h…` command added later.

use super::manual;
use crate::ontology::{idiom, ShapeKind, View};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Write,
    Wq,
    WriteAll,
    WqAll,
    Open,
    Import,
    Image,
    New,
    Recover,
    NewDiagram,
    Quit,
    Add,
    Idiom,
    Layout,
    Lint,
    Layer,
    Refer,
    Trace,
    Frame,
    Problems,
    Registry,
    Convert,
    Planes,
    Legend,
    Title,
    TitleBlock,
    Review,
    Export,
    Portfolio,
    PortfolioReview,
    Markdown,
    Toolbox,
    Details,
    Help,
    About,
    Upgrade,
    Updates,
    TabNew,
    TabRename,
    TabClose,
    TabOnly,
    Tab,
    Tabs,
    Grid,
    Theme,
    Ink,
    Glyphs,
    Render,
    Debug,
    Sheet,
    Stack,
    Props,
    Diagram,
    Workbench,
    Tree,
    Preferences,
    Lists,
    Home,
    Switch,
    MoveTo,
}

/// The menus the app's own menu — a click on its name, top left — files the commands under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    File,
    Tabs,
    View,
    Shapes,
    Diagram,
    Workbench,
    Help,
}

impl Menu {
    pub const ALL: [Menu; 7] = [Menu::File, Menu::Tabs, Menu::View, Menu::Shapes, Menu::Diagram, Menu::Workbench, Menu::Help];

    pub fn name(self) -> &'static str {
        match self {
            Menu::File => "File",
            Menu::Tabs => "Tabs",
            Menu::View => "View",
            Menu::Shapes => "Shapes",
            Menu::Diagram => "Diagram",
            Menu::Workbench => "Workbench",
            Menu::Help => "Help",
        }
    }
}

impl Op {
    /// Which menu a command is filed under, and whether it does something useful typed
    /// with nothing after it — if not, choosing it puts it on the command line to be
    /// finished. Every command has an answer: a new one will not compile without.
    pub fn menu(self) -> (Menu, bool) {
        match self {
            Op::Write | Op::Wq | Op::WriteAll | Op::WqAll | Op::New | Op::Quit | Op::Import | Op::Export | Op::Portfolio | Op::PortfolioReview | Op::Preferences | Op::Recover => (Menu::File, true),
            Op::TitleBlock | Op::Review => (Menu::Tabs, true),
            Op::Open | Op::NewDiagram | Op::Render | Op::Markdown => (Menu::File, false),
            Op::TabNew | Op::TabClose | Op::TabOnly | Op::Tabs => (Menu::Tabs, true),
            Op::TabRename | Op::Tab => (Menu::Tabs, false),
            Op::Legend | Op::Grid | Op::Stack | Op::Debug | Op::Planes | Op::Toolbox | Op::Details => (Menu::View, true),
            Op::Layer | Op::Theme | Op::Ink | Op::Glyphs => (Menu::View, false),
            Op::Image => (Menu::Shapes, false),
            Op::Add | Op::Idiom | Op::Sheet | Op::Props | Op::Refer | Op::Trace | Op::Frame | Op::Convert => (Menu::Shapes, true),
            Op::Layout | Op::Lint | Op::Problems | Op::Diagram => (Menu::Diagram, true),
            Op::Title => (Menu::Diagram, false),
            Op::Workbench | Op::Tree | Op::Home | Op::Switch | Op::MoveTo | Op::Registry | Op::Lists => (Menu::Workbench, true),
            Op::Help | Op::About | Op::Upgrade | Op::Updates => (Menu::Help, true),
        }
    }
}

impl Op {
    /// What a command is called on a menu: a word, where a word will do, and never more
    /// than four — a menu is read at a glance, and in a small terminal there is no room
    /// for the sentence the command list has. Every command has one: a new one will not
    /// compile without. A command that takes a word from a short list is a menu of those
    /// words, so its name here is only what the words are of ("Grid" — on, off).
    pub fn label(self) -> &'static str {
        match self {
            Op::Write => "Save",
            Op::Wq => "Save and quit",
            Op::WriteAll => "Save all",
            Op::WqAll => "Save all and quit",
            Op::Open => "Open",
            Op::Import => "Import",
            Op::Image => "Image",
            Op::New => "New",
            Op::Recover => "Recover drafts",
            Op::NewDiagram => "New diagram",
            Op::Quit => "Quit",
            Op::Export => "Export blueprint",
            Op::Portfolio => "Export portfolio",
            Op::PortfolioReview => "Review portfolio",
            Op::Markdown => "Markdown",
            Op::Render => "Terminal PNG",
            Op::TabNew => "New",
            Op::TabRename => "Rename",
            Op::TabClose => "Close",
            Op::TabOnly => "Close others",
            Op::Tab => "Go to",
            Op::Tabs => "List",
            Op::Layer => "Layer",
            Op::Legend => "Legend",
            Op::Toolbox => "Palette",
            Op::Details => "Details",
            Op::Grid => "Grid",
            Op::Ink => "Ink",
            Op::Glyphs => "Glyphs",
            Op::Theme => "Theme",
            Op::Planes => "Planes",
            Op::Stack => "Drawing layers",
            Op::Debug => "Debug",
            Op::Add => "Add",
            Op::Idiom => "Idioms",
            Op::Sheet => "Properties",
            Op::Props => "Schema",
            Op::Refer => "References",
            Op::Trace => "Trace",
            Op::Frame => "Frame",
            Op::Layout => "Layout",
            Op::Lint => "Lint",
            Op::Problems => "Problems",
            Op::Registry => "Registry",
            Op::Convert => "Take registry's",
            Op::Diagram => "Page",
            Op::Title => "Title",
            Op::TitleBlock => "Settings",
            Op::Review => "Review",
            Op::Workbench => "Show or hide",
            Op::Tree => "Model tree",
            Op::Help => "Manual",
            Op::About => "About",
            Op::Upgrade => "Upgrade",
            Op::Updates => "Update checks",
            Op::Preferences => "Preferences",
            Op::Lists => "Lists",
            Op::Home => "Home",
            Op::Switch => "Switch",
            Op::MoveTo => "Move to workbench",
        }
    }
}

impl ExCmd {
    /// The words a command's argument is one of, when it is one of a few: its verbs, or
    /// the five layers. Each is an entry of the menu the command opens.
    pub fn words(&self) -> Vec<&'static str> {
        match self.arg {
            Arg::Verb(words) => words.to_vec(),
            Arg::View => crate::ontology::Layer::FIVE.iter().rev().map(|l| l.name()).collect(),
            _ => Vec::new(),
        }
    }
}

/// What shape a command's argument takes — enough for Tab to complete helpfully.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arg {
    None,
    Path,
    /// A kind of shape, as `:add` takes.
    Kind,
    /// A layer of the architecture, as `:view` takes.
    View,
    /// One of a small fixed set of words.
    Verb(&'static [&'static str]),
    Idiom,
    /// A manual topic.
    Topic,
    /// Free text.
    Text,
}

pub struct ExCmd {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub op: Op,
    pub arg: Arg,
    /// One line for the manual's command list.
    pub what: &'static str,
}

pub static COMMANDS: &[ExCmd] = &[
    ExCmd { name: "write", aliases: &["w"], op: Op::Write, arg: Arg::Path, what: "save — to the file opened, or to the path given" },
    ExCmd { name: "wq", aliases: &["x"], op: Op::Wq, arg: Arg::Path, what: "save and quit" },
    ExCmd { name: "wall", aliases: &["wa"], op: Op::WriteAll, arg: Arg::None, what: "save every open diagram, each to its own file — all of a workbench's that are open, not only the one on screen" },
    ExCmd { name: "wqall", aliases: &["wqa", "qwa", "xa", "xall"], op: Op::WqAll, arg: Arg::None, what: "save every open diagram, then quit — stays open if a save fails" },
    ExCmd { name: "image", aliases: &[], op: Op::Image, arg: Arg::Path, what: "place a clipboard image on a freeform diagram, or give a PNG or JPEG path" },
    ExCmd { name: "import", aliases: &["im"], op: Op::Import, arg: Arg::Path, what: "import a draw.io file as a new workspace — best-effort: a shape it does not know is a box, a line with a loose end is left out and counted — or a Foundry ontology export, which draws nothing, is kept in the workbench (it needs one open) and opens :tree to pick from; a newer export says what changed and asks about each type drawn differently, by RID; bare, opens a folder to find the file in" },
    ExCmd { name: "open", aliases: &["o", "e", "edit"], op: Op::Open, arg: Arg::Path, what: "open a diagram file" },
    ExCmd { name: "new", aliases: &["n"], op: Op::New, arg: Arg::None, what: "start an empty diagram" },
    ExCmd { name: "recover", aliases: &[], op: Op::Recover, arg: Arg::None, what: "list the drafts — the unsaved work of each file from a session that ended without a quit: check them, r restores the checked as unsaved work, d deletes them; asked at startup when there are any" },
    ExCmd { name: "newdiagram", aliases: &["nd"], op: Op::NewDiagram, arg: Arg::Text, what: "a new diagram file, named, opened as a tab beside what is open — in the workbench's folder, or with no workbench the folder the app was started in (the + after the tabs)" },
    ExCmd { name: "quit", aliases: &["q"], op: Op::Quit, arg: Arg::None, what: "quit — with unsaved work a dialog asks: save all and quit, quit without saving, or keep working; :q! does not ask" },
    ExCmd { name: "add", aliases: &["a"], op: Op::Add, arg: Arg::Kind, what: "add an element — bare opens the palette, :add <kind> skips it" },
    ExCmd { name: "idiom", aliases: &["i"], op: Op::Idiom, arg: Arg::Idiom, what: "stamp a worked shape into the diagram — bare lists them" },
    ExCmd { name: "layout", aliases: &["l"], op: Op::Layout, arg: Arg::Verb(&["flow", "kinds"]), what: "arrange everything: by flow (default) — what leads to what — or in rows by kind" },
    // `li` is lint's own, as it was while lint was the only name it began: `lists` begins so too.
    ExCmd { name: "lint", aliases: &["li"], op: Op::Lint, arg: Arg::None, what: "list every relation the rules refuse, and jump to the first — then a refused reference, then a shape inside a box that cannot hold its kind" },
    // Canonically `view`, so `:lay…` still means layout; `:layer` reaches it as an alias.
    ExCmd { name: "view", aliases: &["layer"], op: Op::Layer, arg: Arg::View, what: "look at another layer of this tab — data, infrastructure, ontology, application, business; bare, says which this is (^u / ^d step through them)" },
    ExCmd { name: "refer", aliases: &["ref"], op: Op::Refer, arg: Arg::None, what: "what the cursor's shape refers to on the other layers — pick, enter makes or takes away (R); gr follows one" },
    ExCmd { name: "problems", aliases: &[], op: Op::Problems, arg: Arg::None, what: "every line, reference and place in a box the rules refuse on this tab, listed with its reason — enter goes to one (g!, or a click on the header's ⚠)" },
    ExCmd { name: "registry", aliases: &[], op: Op::Registry, arg: Arg::None, what: "the workbench's registry: every shape its diagrams draw, with what is recorded of it and the files that draw it, those drawn differently first — u updates the diagrams that draw one, U all of them, enter opens one" },
    ExCmd { name: "convert", aliases: &[], op: Op::Convert, arg: Arg::None, what: "make the cursor's shape say what the workbench's registry says of its kind and name: its properties, facts, tags, status, RID and API name — for a shape :problems lists as drawn differently" },
    ExCmd { name: "trace", aliases: &[], op: Op::Trace, arg: Arg::None, what: "the boxes the cursor's shape is in, what it rests on, and what rests on it, through every layer — enter goes there (gs)" },
    ExCmd { name: "frame", aliases: &["fr"], op: Op::Frame, arg: Arg::Text, what: "a frame of the cursor's shape: a new tab with the shape, what it rests on and what rests on it on every layer, and each reference between them as a line (gf); with no shape under the cursor, an empty frame; :frame <name> names the tab" },
    ExCmd { name: "planes", aliases: &[], op: Op::Planes, arg: Arg::Text, what: "the tab's layers stood one over another as planes, with what crosses between them — rendered to a PNG and opened (gV). :planes data ontology business draws only the layers named, and what is joined by way of one left out says linked through it; a file name after them (out.svg, .png, .pdf, .html) writes it there" },
    ExCmd { name: "palette", aliases: &["toolbox"], op: Op::Toolbox, arg: Arg::None, what: "show or hide the palette down the left of the diagram: the kinds of shape of the layer on screen, each with its picture — click one to add it, or drag it onto the diagram and let go where it goes" },
    ExCmd { name: "details", aliases: &[], op: Op::Details, arg: Arg::None, what: "write every shape's details under it — its schema's marker, its status, what it refers to — or only under the shape the pointer is on (gi)" },
    ExCmd { name: "legend", aliases: &[], op: Op::Legend, arg: Arg::None, what: "fold the legend of the architecture's layers, bottom right, to one chip — or open it again (gk)" },
    ExCmd { name: "title", aliases: &["t"], op: Op::Title, arg: Arg::Text, what: "name the diagram" },
    ExCmd { name: "markdown", aliases: &["md"], op: Op::Markdown, arg: Arg::Path, what: "open a markdown file to read: j/k, the wheel and ^d/^u scroll it; i turns to its source to edit — NORMAL moves, INSERT types, v marks; :w saves and :q closes; a file not there yet is made by :w" },
    ExCmd { name: "portfolio", aliases: &[], op: Op::Portfolio, arg: Arg::Path, what: "export a folder of diagrams as a portfolio — every sheet of every diagram under it, written to a new folder named after it and numbered as evidence, 3 of 12, each diagram's top layer first; as a pdf the dialog's collate row puts a diagram's sheets, or all of them, in one file; bare, the folder of the file on screen; :portfolio <folder> names one; the dialog asks the format and the folder to make it in, ~/shapes unless another is typed" },
    ExCmd { name: "portfolioreview", aliases: &["prv"], op: Op::PortfolioReview, arg: Arg::Path, what: "the review of a folder's portfolio — of every diagram under the folder: the reviewer, the decision, a summary, findings each with a weight, recommendations each with the findings it answers, the reviews before it, and whether the review is exported as the portfolio's last sheet; kept in the folder as portfolio.review; bare, the folder of the file on screen; :portfolioreview <folder> names one" },
    ExCmd { name: "export", aliases: &["E"], op: Op::Export, arg: Arg::Path, what: "export the tab as blueprints — the clean picture on its sheet, one file a layer that has anything drawn, named <file>-<layer>, numbered from the top layer down; bare opens the dialog (png, svg, pdf, html, light or dark, draft or final, a pdf's sheets collated in one file); :export <file.ext> writes them outright; .drawio, .md and .json write the layer on screen" },
    ExCmd { name: "help", aliases: &["h"], op: Op::Help, arg: Arg::Topic, what: "the manual — :help <topic> jumps to a page" },
    ExCmd { name: "about", aliases: &[], op: Op::About, arg: Arg::None, what: "the version, the day it was released, whose it is, its licence, and its repository — c copies the repository's address" },
    ExCmd { name: "upgrade", aliases: &[], op: Op::Upgrade, arg: Arg::None, what: "quit and install the newest release, the way this copy was installed — by brew, or by the installer's updater; with unsaved work a dialog asks first, and :upgrade! does not; with no newer release known, asks for one and says what it found (|upgrade|)" },
    ExCmd { name: "updates", aliases: &[], op: Op::Updates, arg: Arg::Verb(&["on", "off", "check"]), what: "whether a newer release is asked for at startup and every few hours — on or off, kept in the config file; check asks once now; bare, says which" },
    ExCmd { name: "tabnew", aliases: &["tn"], op: Op::TabNew, arg: Arg::Verb(&["architecture", "frame", "summary", "freeform"]), what: "a new tab — architecture, frame, summary or freeform, then its name; with no name the dialog asks for it (^t)" },
    ExCmd { name: "tabrename", aliases: &["tr"], op: Op::TabRename, arg: Arg::Text, what: "rename this tab" },
    ExCmd { name: "settings", aliases: &["titleblock", "tb"], op: Op::TitleBlock, arg: Arg::None, what: "the tab's diagram settings — the title block drawn on every sheet: title, description, project, revision, drawn by, and where the block is put" },
    ExCmd { name: "review", aliases: &["rv"], op: Op::Review, arg: Arg::None, what: "the tab's review — the reviewer, who drafted it, the decision, a summary, findings each with a weight, recommendations each with the findings it answers, the reviews before it, and whether the review sheet is exported after the diagrams" },
    ExCmd { name: "tabclose", aliases: &["tc"], op: Op::TabClose, arg: Arg::None, what: "close this tab (a dialog asks if it is the only copy of work; :tabclose! does not); closing the last tab leaves the canvas blank and opens the new diagram dialog" },
    ExCmd { name: "tabonly", aliases: &["to"], op: Op::TabOnly, arg: Arg::None, what: "close every tab but this one (a dialog lists the files with unsaved changes: the checked are saved first; :tabonly! closes without asking)" },
    ExCmd { name: "tab", aliases: &[], op: Op::Tab, arg: Arg::Text, what: "go to tab N" },
    ExCmd { name: "tabs", aliases: &[], op: Op::Tabs, arg: Arg::None, what: "list the tabs" },
    ExCmd { name: "grid", aliases: &["g"], op: Op::Grid, arg: Arg::Verb(&["on", "off"]), what: "the dots that mark the canvas — toggle, or on / off" },
    ExCmd { name: "ink", aliases: &[], op: Op::Ink, arg: Arg::Verb(&["lines", "braille"]), what: "how the diagram is drawn: lines (box drawing — reads on a screenshare) or braille (dots) — kept in the config file" },
    ExCmd { name: "glyphs", aliases: &[], op: Op::Glyphs, arg: Arg::Verb(&["basic", "rich", "auto"]), what: "which characters the line ink may use: basic (what every terminal draws), rich (adds diagonal segments, so a slanted line is one line — only some terminals draw them), or auto (ask the terminal) — kept in the config file" },
    ExCmd { name: "theme", aliases: &[], op: Op::Theme, arg: Arg::Verb(&["dark", "light", "auto"]), what: "the palette: dark, light, or auto (the terminal's hint) — kept in the config file; bare, says which and why" },
    ExCmd { name: "render", aliases: &["r"], op: Op::Render, arg: Arg::Path, what: "write the layer on screen as a PNG of the terminal's cells, drawn through a monospace font, on its sheet (:render <out.png> [px] [font]); :export writes the blueprint" },
    ExCmd { name: "debug", aliases: &["dbg"], op: Op::Debug, arg: Arg::None, what: "the debugging panel — the app's state, live, and what the last keys did" },
    ExCmd { name: "sheet", aliases: &[], op: Op::Sheet, arg: Arg::None, what: "the properties dialog, beside whatever the cursor is on — as c opens it; again closes it" },
    ExCmd { name: "diagram", aliases: &["dia", "page"], op: Op::Diagram, arg: Arg::None, what: "the properties of the diagram itself: rounded, sketch, shadow, background, grid, paper" },
    ExCmd { name: "props", aliases: &["properties", "params"], op: Op::Props, arg: Arg::None, what: "the property browser on the cursor's object type, interface or action type (P): its rows, typed" },
    ExCmd { name: "workbench", aliases: &["wb"], op: Op::Workbench, arg: Arg::Path, what: "the architecture workbench, docked on the left: a live folder of diagrams — open, new, rename, move, delete; bare, shows or hides it, or offers the folders opened before (W)" },
    ExCmd { name: "tree", aliases: &[], op: Op::Tree, arg: Arg::None, what: "the model tree: what the workbench's Foundry ontology export holds, by type group — fold, search, enter starts a tab from an object type or an action, or from a link with both its ends" },
    ExCmd { name: "preferences", aliases: &["prefs"], op: Op::Preferences, arg: Arg::None, what: "the settings kept in the config file: the workbenches, each a name and a folder — the first is home, which opens at startup; the dialog opens at startup until home is set" },
    ExCmd { name: "lists", aliases: &[], op: Op::Lists, arg: Arg::None, what: "the lists of the workbench the session is in: its data classifications and its criticality tiers — a adds a level, enter renames, K and J move it up and down, d deletes, D puts the defaults back, s saves (|lists|)" },
    ExCmd { name: "home", aliases: &[], op: Op::Home, arg: Arg::None, what: "switch to the home workbench — the first in :preferences, which opens at startup" },
    ExCmd { name: "moveto", aliases: &[], op: Op::MoveTo, arg: Arg::Text, what: "move the diagram or folder the workbench's cursor is on to the workbench of that name (:moveto <name>), to the same folder there — asked first; bare, lists the workbenches to choose from, as U in the workbench" },
    ExCmd { name: "switch", aliases: &[], op: Op::Switch, arg: Arg::Text, what: "switch to the workbench of that name (:switch <name>) — :preferences names them; bare, lists them to choose from, as gw" },
    ExCmd { name: "stack", aliases: &[], op: Op::Stack, arg: Arg::None, what: "the drawing-layer browser: show, hide, lock, reorder and rename the drawing layers of this diagram, and move things between them" },
];

/// The command a typed name means, if any.
pub fn resolve(name: &str) -> Option<&'static ExCmd> {
    if let Some(c) = COMMANDS.iter().find(|c| c.name == name || c.aliases.contains(&name)) {
        return Some(c);
    }
    let mut hits = COMMANDS.iter().filter(|c| c.name.starts_with(name));
    let first = hits.next()?;
    hits.next().map_or(Some(first), |_| None)
}

/// Split a line into its command word, whether it carried a `!`, and its argument.
pub fn parse(line: &str) -> (String, bool, String) {
    let line = line.trim();
    let (word, rest) = match line.split_once(char::is_whitespace) {
        Some((w, r)) => (w, r.trim()),
        None => (line, ""),
    };
    let (word, bang) = match word.strip_suffix('!') {
        Some(w) => (w, true),
        None => (word, false),
    };
    (word.to_string(), bang, rest.to_string())
}

/// Every full line the buffer could become, for the word under the cursor.
pub fn candidates(buf: &str) -> Vec<String> {
    let (word, _, rest) = parse(buf);
    if !buf.contains(char::is_whitespace) {
        // Completing the command name.
        let mut v: Vec<String> = COMMANDS
            .iter()
            .filter(|c| c.name.starts_with(&word))
            .map(|c| c.name.to_string())
            .collect();
        v.sort();
        return v;
    }
    let Some(cmd) = resolve(&word) else { return Vec::new() };
    let mut args: Vec<String> = match cmd.arg {
        Arg::None | Arg::Text => Vec::new(),
        Arg::Path => paths(&rest),
        Arg::Kind => ShapeKind::ALL.iter().map(|k| k.slug().to_string()).filter(|s| s.starts_with(&rest)).collect(),
        Arg::View => View::FIVE.iter().map(|v| v.name().to_string()).filter(|s| s.starts_with(&rest)).collect(),
        Arg::Verb(list) => list.iter().map(|s| s.to_string()).filter(|s| s.starts_with(&rest)).collect(),
        Arg::Idiom => idiom::IDIOMS.iter().map(|i| i.name.to_string()).filter(|s| s.starts_with(&rest)).collect(),
        Arg::Topic => manual::tags().into_iter().filter(|t| t.to_ascii_lowercase().starts_with(&rest.to_ascii_lowercase())).collect(),
    };
    if matches!(cmd.arg, Arg::Kind | Arg::View | Arg::Verb(_) | Arg::Idiom) {
        args.sort();
    }
    args.into_iter().map(|a| format!("{word} {a}")).collect()
}

/// Filesystem completion, the way a shell does it: split on the last `/`, list what matches,
/// and give a directory its own trailing `/` so a second Tab walks deeper.
fn paths(partial: &str) -> Vec<String> {
    let (dir, stem) = match partial.rsplit_once('/') {
        Some((d, s)) => (format!("{d}/"), s.to_string()),
        None => (String::new(), partial.to_string()),
    };
    // `~/` is the home folder here as it is when the command is run: what is listed is
    // under it, and what is put on the line keeps the `~` that was typed.
    let read_dir = if dir.is_empty() { std::path::PathBuf::from(".") } else { crate::workbench::typed_folder(&dir, std::path::Path::new("."), crate::workbench::home()) };
    let Ok(entries) = std::fs::read_dir(read_dir) else { return Vec::new() };
    let mut v: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with(&stem) || (stem.is_empty() && name.starts_with('.')) {
                return None;
            }
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            Some(format!("{dir}{name}{}", if is_dir { "/" } else { "" }))
        })
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alias_wins_and_a_unique_prefix_resolves() {
        assert_eq!(resolve("w").map(|c| c.op), Some(Op::Write));
        assert_eq!(resolve("wr").map(|c| c.op), Some(Op::Write));
        assert_eq!(resolve("wb").map(|c| c.op), Some(Op::Workbench), "and wb is the workbench's, not a prefix to guess at");
        assert_eq!(resolve("wo").map(|c| c.op), Some(Op::Workbench));
        assert_eq!(resolve("lay").map(|c| c.op), Some(Op::Layout));
        assert_eq!(resolve("l").map(|c| c.op), Some(Op::Layout), "l is layout's own alias");
        assert!(resolve("zz").is_none());
    }

    #[test]
    fn a_bang_is_split_off_the_word() {
        assert_eq!(parse("q!"), ("q".into(), true, String::new()));
        assert_eq!(parse("w  out.json"), ("w".into(), false, "out.json".into()));
    }

    #[test]
    fn completion_knows_the_shape_of_each_argument() {
        assert_eq!(candidates("la"), vec!["layout"]);
        assert_eq!(candidates("layout "), vec!["layout flow", "layout kinds"]);
        assert!(candidates("add gate").contains(&"add gateway".to_string()));
        assert!(candidates("view infra").contains(&"view infrastructure".to_string()));
        assert_eq!(resolve("layer").map(|c| c.op), Some(Op::Layer), "and :layer is the same command");
        assert!(candidates("idiom v").contains(&"idiom value-chain".to_string()));
        assert!(candidates("new ").is_empty());
        assert_eq!(candidates("tabnew "), vec!["tabnew architecture", "tabnew frame", "tabnew freeform", "tabnew summary"]);
        assert_eq!(resolve("tr").map(|c| c.op), Some(Op::TabRename));
    }

    #[test]
    fn every_ex_command_has_a_description() {
        for c in COMMANDS {
            assert!(!c.what.is_empty(), "{} has no description", c.name);
        }
    }
}
