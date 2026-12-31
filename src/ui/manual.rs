//! The in-app manual — `:help`, made to read like vim's own help files.
//!
//! `:help` opens at the contents page; `:help {topic}` jumps to a page — an exact tag wins,
//! otherwise a unique prefix. Inside it is a read-only buffer: `j`/`k` and `^d`/`^u` scroll,
//! `gg`/`G` jump the ends, `Tab` moves between the `|links|`, `Enter` follows one, `^o` walks
//! back the way you came. And all of it by the mouse: the wheel scrolls, a click on a link
//! follows it, and the title strip has contents, back and close to click.
//!
//! The prose pages are authored below; the layer, element and relation pages are generated
//! from the ontology, so `:help service` can never describe a kind the app does not have —
//! and a test asserts every `|link|` resolves to a real tag.

use super::{chrome, excmd, theme};
use crate::ontology::{self, idiom, ShapeKind, Layer, RelationKind, View, RULES};
use ratatui::prelude::*;
use ratatui::widgets::{Clear, Paragraph, Widget};
use std::fmt::Write as _;

pub struct Page {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Text,
    Tag,
    Link,
    Head,
    Dim,
}

type Seg = (String, Kind);

/// What a click in the manual takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// A link on the page, by its place among the page's links.
    Link(usize),
    Contents,
    Back,
    Close,
}

/// How many lines one notch of the wheel scrolls: a page is prose, read a few lines on.
const WHEEL: isize = 3;

pub struct State {
    pages: Vec<Page>,
    tags: Vec<(String, usize)>,
    cur: usize,
    scroll: usize,
    sel_link: usize,
    history: Vec<(usize, usize, usize)>,
    /// Rows the text area had last frame, so half-page scrolling has a page to measure.
    pub view: usize,
    pending_g: bool,
    lines: Vec<Vec<Seg>>,
    /// `(line, segment index)` of every link on the page, in reading order.
    links: Vec<(usize, usize)>,
    /// Where each link on screen and each button of the title strip was drawn: written by
    /// the draw, which is the only thing that knows, and read back by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl State {
    pub fn new() -> State {
        let pages = build_pages();
        let tags = build_tags(&pages);
        let mut s = State {
            pages,
            tags,
            cur: 0,
            scroll: 0,
            sel_link: 0,
            history: Vec::new(),
            view: 20,
            pending_g: false,
            lines: Vec::new(),
            links: Vec::new(),
            drawn: Default::default(),
        };
        s.reparse();
        s
    }

    fn reparse(&mut self) {
        self.lines = self.pages[self.cur].text.lines().map(parse_line).collect();
        self.links = self
            .lines
            .iter()
            .enumerate()
            .flat_map(|(li, segs)| segs.iter().enumerate().filter(|(_, (_, k))| *k == Kind::Link).map(move |(si, _)| (li, si)))
            .collect();
        self.sel_link = 0;
    }

    pub fn resolve(&self, topic: &str) -> Option<usize> {
        let want = topic.trim();
        if want.is_empty() {
            return self.tags.iter().find(|(t, _)| t == "help.txt").map(|(_, i)| *i);
        }
        if let Some((_, i)) = self.tags.iter().find(|(t, _)| t == want) {
            return Some(*i);
        }
        let low = want.to_ascii_lowercase();
        if let Some((_, i)) = self.tags.iter().find(|(t, _)| t.to_ascii_lowercase() == low) {
            return Some(*i);
        }
        self.tags.iter().find(|(t, _)| t.to_ascii_lowercase().starts_with(&low)).map(|(_, i)| *i)
    }

    pub fn goto_topic(&mut self, topic: &str) -> bool {
        match self.resolve(topic) {
            Some(i) => {
                self.jump_to(i);
                true
            }
            None => false,
        }
    }

    fn jump_to(&mut self, idx: usize) {
        if idx != self.cur {
            self.history.push((self.cur, self.scroll, self.sel_link));
        }
        self.cur = idx;
        self.scroll = 0;
        self.reparse();
    }

    pub fn back(&mut self) {
        if let Some((p, s, l)) = self.history.pop() {
            self.cur = p;
            self.reparse();
            self.scroll = s;
            self.sel_link = l.min(self.links.len().saturating_sub(1));
        }
    }

    pub fn page_name(&self) -> &str {
        &self.pages[self.cur].name
    }

    fn max_scroll(&self) -> usize {
        self.lines.len().saturating_sub(self.view.max(1))
    }

    pub fn scroll_by(&mut self, delta: isize) {
        let want = self.scroll as isize + delta;
        self.scroll = want.clamp(0, self.max_scroll() as isize) as usize;
    }

    pub fn next_link(&mut self, forward: bool) {
        let n = self.links.len();
        if n == 0 {
            return;
        }
        self.sel_link = if forward { (self.sel_link + 1) % n } else { (self.sel_link + n - 1) % n };
        // Keep the link on screen.
        let (line, _) = self.links[self.sel_link];
        if line < self.scroll || line >= self.scroll + self.view {
            self.scroll = line.saturating_sub(self.view / 2).min(self.max_scroll());
        }
    }

    /// Follow the highlighted link. Returns false if there is none or it does not resolve.
    pub fn follow(&mut self) -> bool {
        let Some(&(line, seg)) = self.links.get(self.sel_link) else { return false };
        let target = self.lines[line][seg].0.clone();
        self.goto_topic(&target)
    }

    /// What is under the pointer that a click would take, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// A click. A link is followed — it becomes the one `tab` is on, and `enter`'s own
    /// path takes it — and the strip's buttons do what their keys do. Returns true when
    /// the manual should close; a click on the prose is nothing, so that reading with a
    /// hand on the mouse never shuts the page.
    pub fn click(&mut self, col: u16, row: u16) -> bool {
        match self.hovered(col, row) {
            Some((_, Hit::Link(i))) => {
                self.sel_link = i;
                self.follow();
            }
            Some((_, Hit::Contents)) => {
                self.goto_topic("");
            }
            Some((_, Hit::Back)) => self.back(),
            Some((_, Hit::Close)) => return true,
            None => {}
        }
        false
    }

    /// The wheel scrolls the page.
    pub fn wheel(&mut self, down: bool) {
        self.scroll_by(if down { WHEEL } else { -WHEEL });
    }

    /// One key, the reader's way. Returns true when the manual should close.
    pub fn key(&mut self, k: crossterm::event::KeyEvent) -> bool {
        use crossterm::event::{KeyCode, KeyModifiers};
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let was_g = self.pending_g;
        self.pending_g = false;
        match (k.code, ctrl) {
            (KeyCode::Esc, _) | (KeyCode::Char('q'), false) => return true,
            (KeyCode::Char('j'), false) | (KeyCode::Down, _) => self.scroll_by(1),
            (KeyCode::Char('k'), false) | (KeyCode::Up, _) => self.scroll_by(-1),
            (KeyCode::Char('d'), true) | (KeyCode::PageDown, _) => self.scroll_by((self.view / 2) as isize),
            (KeyCode::Char('u'), true) | (KeyCode::PageUp, _) => self.scroll_by(-((self.view / 2) as isize)),
            (KeyCode::Char('G'), false) => self.scroll = self.max_scroll(),
            (KeyCode::Char('g'), false) => {
                if was_g {
                    self.scroll = 0;
                } else {
                    self.pending_g = true;
                }
            }
            (KeyCode::Tab, _) => self.next_link(true),
            (KeyCode::BackTab, _) => self.next_link(false),
            (KeyCode::Enter, _) | (KeyCode::Char(']'), true) => {
                self.follow();
            }
            (KeyCode::Char('o'), true) => self.back(),
            _ => {}
        }
        false
    }
}

/// Every tag in the manual — what `:help` completes against.
pub fn tags() -> Vec<String> {
    let pages = build_pages();
    let mut v: Vec<String> = build_tags(&pages).into_iter().map(|(t, _)| t).collect();
    v.sort();
    v.dedup();
    v
}

fn build_tags(pages: &[Page]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        for line in p.text.lines() {
            for (s, k) in parse_line(line) {
                if k == Kind::Tag {
                    out.push((s, i));
                }
            }
        }
    }
    out
}

/// The little markup: `*tag*` defines a tag, `|link|` links to one, a line starting `#` is a
/// heading, a line starting `>` is dim.
fn parse_line(line: &str) -> Vec<Seg> {
    if let Some(h) = line.strip_prefix('#') {
        return vec![(h.trim().to_string(), Kind::Head)];
    }
    if let Some(d) = line.strip_prefix('>') {
        return vec![(d.to_string(), Kind::Dim)];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '*' || c == '|' {
            // A tag or link is a single token between two of the same delimiter, no spaces.
            if let Some(end) = chars[i + 1..].iter().position(|&d| d == c)
                && end > 0
                && !chars[i + 1..i + 1 + end].iter().any(|d| d.is_whitespace())
            {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), Kind::Text));
                }
                let word: String = chars[i + 1..i + 1 + end].iter().collect();
                out.push((word, if c == '*' { Kind::Tag } else { Kind::Link }));
                i += end + 2;
                continue;
            }
        }
        cur.push(c);
        i += 1;
    }
    if !cur.is_empty() {
        out.push((cur, Kind::Text));
    }
    out
}

pub struct Manual<'a> {
    pub state: &'a State,
    /// Where the pointer is, for the tint under what a click would take.
    pub pointer: Option<(u16, u16)>,
}

impl Widget for Manual<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        Clear.render(area, buf);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                buf[(x, y)].set_symbol(" ");
                buf[(x, y)].set_bg(theme::t().panel);
            }
        }
        let head = format!(" help — {}", self.state.page_name());
        buf.set_stringn(area.x, area.y, &head, area.width as usize, Style::new().fg(theme::t().bright).bg(theme::t().panel).bold());
        let mut drawn: Vec<(Rect, Hit)> = Vec::new();
        // The strip's buttons, from the right-hand end: what ^o and q do, and the way home.
        // Back is there only when there is somewhere to go back to. None is drawn over
        // the page's name on a strip too narrow for both.
        let mut right = area.right();
        let buttons = [(" ✕ close ", Hit::Close, true), (" ‹ back ", Hit::Back, !self.state.history.is_empty()), (" ≡ contents ", Hit::Contents, true)];
        for (text, hit, shown) in buttons {
            let w = text.chars().count() as u16;
            if !shown || area.height == 0 || right < area.x + head.chars().count() as u16 + w {
                continue;
            }
            right -= w;
            buf.set_string(right, area.y, text, Style::new().fg(theme::t().aqua).bg(theme::t().panel));
            drawn.push((Rect { x: right, y: area.y, width: w, height: 1 }, hit));
        }
        let body = Rect { y: area.y + 1, height: area.height.saturating_sub(1), ..area };
        let body = chrome::hint(buf, body, " j/k or the wheel scroll   ^d/^u page   tab next link   enter or a click follows   ^o back   q close");
        let mut lines: Vec<Line> = Vec::new();
        for (row, (li, segs)) in self.state.lines.iter().enumerate().skip(self.state.scroll).take(body.height as usize).enumerate() {
            let mut spans = vec![Span::raw(" ")];
            for (si, (s, k)) in segs.iter().enumerate() {
                let selected = self.state.links.get(self.state.sel_link) == Some(&(li, si));
                // Where this link is on screen, as far as it shows: the line is not wrapped.
                if *k == Kind::Link
                    && let Some(at) = self.state.links.iter().position(|l| *l == (li, si))
                {
                    let x = body.x.saturating_add(spans.iter().map(|sp| sp.width() as u16).sum());
                    let w = (Span::raw(s.as_str()).width() as u16).min(body.right().saturating_sub(x));
                    if w > 0 {
                        drawn.push((Rect { x, y: body.y + row as u16, width: w, height: 1 }, Hit::Link(at)));
                    }
                }
                spans.push(match k {
                    Kind::Text => Span::styled(s.clone(), Style::new().fg(theme::t().muted)),
                    Kind::Tag => Span::styled(s.clone(), Style::new().fg(theme::t().yellow).bold()),
                    Kind::Link if selected => Span::styled(s.clone(), Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold()),
                    Kind::Link => Span::styled(s.clone(), Style::new().fg(theme::t().aqua).underlined()),
                    Kind::Head => Span::styled(s.clone(), Style::new().fg(theme::t().bright).bold()),
                    Kind::Dim => Span::styled(s.clone(), Style::new().fg(theme::t().dim)),
                });
            }
            lines.push(Line::from(spans));
        }
        Paragraph::new(lines).render(body, buf);
        if let Some((rect, _)) = self.pointer.and_then(|(c, r)| chrome::hit(&drawn, c, r)) {
            chrome::hover(buf, rect);
        }
        *self.state.drawn.borrow_mut() = drawn;
    }
}

// ─── the pages ──────────────────────────────────────────────────────────────

fn page(name: &str, text: String) -> Page {
    Page { name: name.to_string(), text }
}

fn build_pages() -> Vec<Page> {
    let mut pages = vec![
        page(
            "help.txt",
            "*help.txt*  shapes — architecture diagrams in five layers, in the terminal\n\
             \n\
             # contents\n\
             \n\
             |intro|        what this is, in a page\n\
             |moving|       getting around the diagram\n\
             |relations|    drawing a line between two elements\n\
             |references|   what a shape on one layer has to do with one on another\n\
             |editing|      labels, moving, sizing, undo, picking\n\
             |layers|       the five layers, and the kinds of shapes on each\n\
             |relation-kinds| the ways two elements join, by family\n\
             |views|        which layer a diagram is looking at\n\
             |tabs|         several diagrams in one file, and the layers of each\n\
             |frame|        some of a model on one diagram, a reference drawn as a line\n\
             |summary|      the model at a high level: a box for what is in it\n\
             |stack|        drawing layers: show, hide, lock, and the drawing order\n\
             |idioms|       worked shapes to start from\n\
             |rules|        the rules, in words\n\
             |review-rules|  what a review is held to\n\
             |standards|    a workbench's own principles and standards, and what they ask\n\
             |portfolio-review-rules|  what a portfolio's review is held to\n\
             |files|        saving, opening, exporting\n\
             |workbench|    a folder of diagrams, docked on the left, kept as it is on disk\n\
             |registry|     what the workbench says of each shape, and the diagrams held to it\n\
             |markdown|     a markdown file: read it, scroll it, edit it\n\
             |tree|         what a Foundry ontology export holds, to start a diagram from\n\
             |conflicts|    a newer export: what changed, and what is drawn differently\n\
             |render|       the diagram as a picture\n\
             |ink|          how the diagram is drawn on screen, and with which characters\n\
             |palette|      the ten colours\n\
             |ontology-kind| the ontology layer: object types, properties, links, actions\n\
             |upgrade|      a newer release: when it is asked for, and how it is installed\n\
             |commands|     every : command\n\
             \n\
             Press ? anywhere for the command menu — every key, and whether it works\n\
             where you are standing. :help <topic> jumps to a page; :help service\n\
             describes a kind, :help request a relation.\n\
             \n\
             :about (About, on the Help menu) shows the version, the day it was\n\
             released, whose it is, its licence and its repository. c, or the copy\n\
             button after the repository, copies its address; j/k and the wheel\n\
             move the licence a line, space a page, g and G to its start and end;\n\
             esc closes.\n\
             \n\
             The diagram is drawn in LINE ART by default — box drawing, arc corners,\n\
             diagonals — which stays legible on a screenshare. :ink braille draws it in\n\
             dots, and :ink lines switches back. The choice is kept with the theme. See\n\
             |ink|, and :glyphs for a terminal that can draw a slanted line whole.\n\
             \n\
             When something looks wrong, :debug opens a panel of the app's state down the\n\
             right-hand side — the mode, what the cursor is on, the tab, the camera, the\n\
             last keys pressed and what the command table made of each. It updates as\n\
             you press keys. :debug again closes it.\n"
                .to_string(),
        ),
        page(
            "intro",
            "*intro*  what this is\n\
             \n\
             A diagram here is a model. Every box is a kind of thing — an entity, a\n\
             node, a service, a process — and every line is a kind of relationship.\n\
             There are five |layers|: data, infrastructure, ontology, application,\n\
             business. Each has a handful of kinds and its own kinds of line; the\n\
             |rules| say which line may join which boxes. The layers never connect: a\n\
             line joins two things on one layer.\n\
             \n\
             A line the rules refuse is still drawn. It is marked ⚠, and :lint lists\n\
             it.\n\
             \n\
             # starting\n\
             \n\
             Opened with no file, the title screen gives way to a dialog: NEW, OPEN, or\n\
             WORKBENCH. j/k or n/o/w choose; tab walks into the half that choice needs.\n\
             New asks a file name and which kind of diagram — architecture, frame, summary or\n\
             freeform,\n\
             drawn as pictures, h/l to pick; open walks the working directory like any\n\
             open dialog, enter into a folder, h up, enter on a file; workbench asks\n\
             for a FOLDER — a name, a path, or one from ~ — which is made if it is\n\
             not there and opened as the |workbench|, and under it lists every folder\n\
             one has been opened on before, most recent first: j/k pick, k off the top\n\
             goes up to the folder, and down from the folder comes back. ^enter confirms from anywhere once everything is valid;\n\
             esc goes on with an unnamed diagram. shapes <file> skips all of it.\n\
             \n\
             # the first minute\n\
             \n\
             >  :add            the palette — type what you mean, enter adds it; the picked\n\
             >                  kind is drawn beside the list, in braille, in its colour\n\
             >  type a label    then esc — t types text again later\n\
             >  o               a NEW shape off this one, already related: pick its kind,\n\
             >                  then (architecture) the kind of relation, then type its label\n\
             >  ^u  ^d          the layer above / below — the legend, bottom right, says which\n\
             >  R               what this shape refers to on the other layers\n\
             >  :w out.json     save\n\
             \n\
             To join two existing shapes: enter takes hold of a relation,\n\
             hjkl carries it to the other shape, enter drops it and the picker asks\n\
             which kind. :idiom stack stamps a small model on all five layers to look\n\
             round in.\n\
             \n\
             See |moving|, |relations|, |editing|. Press ? for the keys that work here.\n"
                .to_string(),
        ),
        page(
            "moving",
            "*moving*  getting around\n\
             \n\
             The cursor is always ON an element, and hjkl hops to the\n\
             nearest element in that direction — a count hops further: 3l. (A click on\n\
             the empty canvas takes it off everything; any key puts it back.)\n\
             \n\
             >  h j k l     the nearest element that way\n\
             >  gg G        the first / last element, reading top to bottom\n\
             >  f           every element wears a letter; press one to jump there\n\
             >  /           search labels; n and N walk the matches\n\
             >  tab         on a shape: its first relation; on a relation: its next node\n\
             >  gd          on a relation: go to its other end\n\
             >  ^o ^i       back and forward along where the cursor has been:\n\
             >              every jump (gd, /, f, a click on a shape) and every\n\
             >              turn to another layer or tab — by a key, the legend, a\n\
             >              tab's name or a reference followed. One list for the\n\
             >              whole app, so ^o comes back across layers and tabs. A\n\
             >              terminal without the kitty protocol sends ^i as tab,\n\
             >              which walks a shape's lines: there, only ^o (:debug\n\
             >              says which you have)\n\
             >  zz          centre the view on the cursor\n\
             >  zh zj zk zl pan the view a step; zH zJ zK zL half a screen; shift+arrows too\n\
             >  zv          pan freely: hjkl move the view, esc comes back — the cursor stays\n\
             >  zo zi       zoom out / in a step: 100%, 50%, 25%. Zoomed out, a shape is\n\
             >              drawn smaller with its name only, and the labels of lines\n\
             >              are left out. Every key does what it does at 100%. Typing\n\
             >              a label, i and b go back to 100% with the shape in view\n\
             \n\
             The view follows the cursor, moving as little as it can. A diagram can be\n\
             bigger than the terminal.\n\
             \n\
             A shape wider or taller than the view keeps its kind and its name on\n\
             screen: they are written at the edge of the view, inside the shape, until\n\
             the last of the shape has gone. The names of boxes drawn one inside\n\
             another are written one under the other.\n\
             \n\
             # the mouse\n\
             \n\
             Everything can be done from the keyboard. The mouse does this:\n\
             \n\
             >  a button       press it and it turns grey; let go on it and it does\n\
             >                 what it says. Move off it before letting go and\n\
             >                 nothing happens. This is every button: a question's\n\
             >                 answers, a dialog's (OK, Cancel, Export, Close), the\n\
             >                 manual's, the ✕ of a tab, + and the workbench button\n\
             >  the top row    its buttons — ≡ workbench, ◀ ▶, +, settings, and ▾ with\n\
             >                 the workbench's name — are tinted under the pointer.\n\
             >                 ◀ or ▶ with nowhere to go is not\n\
             >  a tab's ✕      turns grey under the pointer, on a diagram's tab and a\n\
             >                 page's; red while pressed. Let go on it to close the tab\n\
             >  ≡ workbench    first on the diagram's top row: show or hide the\n\
             >                 workbench, as W. Solid while it is shown\n\
             >  ◀  ▶           after it on that row: back and forward\n\
             >                 along where the cursor has been (^o, ^i). Green while\n\
             >                 there is somewhere to go that way.\n\
             >  settings       on the same row, after ◀ ▶ and the +: the diagram\n\
             >                 settings of the tab (:settings).\n\
             >  the palette    the column down the left of the diagram: the kinds of\n\
             >                 shape of the layer on screen, each with its picture.\n\
             >                 Drag a kind onto the diagram and let go where it\n\
             >                 goes. Then type its label. While the button is down\n\
             >                 the footer shows PLACING and the kind's name. Let go\n\
             >                 on the palette or anywhere off the diagram, or press\n\
             >                 esc, to put it back: nothing is added.\n\
             >                 Turn the wheel over it to see\n\
             >                 the kinds that do not fit. The ✕ at the end of its\n\
             >                 title hides it; hidden, a + after ◀ ▶ at the diagram's\n\
             >                 top left corner shows it. Its bars are the layer's colour and\n\
             >                 turn toward white every twenty seconds. :palette (or Palette on the View\n\
             >                 menu) does either; the choice is kept in the config\n\
             >                 file\n\
             >  rest on …      a name, a path or a label cut to fit ends in … — rest\n\
             >                 the pointer on it for a second and the whole of it is\n\
             >                 written beside it. Move straight onto another cut\n\
             >                 one and that is written at once. A key or a press\n\
             >                 puts it away\n\
             >  any press      close the command line (: or /) if it is open, as esc\n\
             >                 does, and then do what the press does where it landed\n\
             >  click          stand on the shape or the line under the pointer (^o goes\n\
             >                 back); on the legend, turn to the layer clicked; on a\n\
             >                 tab's name in the header, turn to that tab; on the\n\
             >                 ✕ at the end of a tab, close it, as :tabclose; on the\n\
             >                 menu bar — the header's first row, the width of the\n\
             >                 screen, in the colour of the layer on screen (the\n\
             >                 app's own on a frame or a freeform tab), the open\n\
             >                 word shown dark — always there, the\n\
             >                 app's name its first word — the menu under that word,\n\
             >                 over everything else, which is faded behind it while\n\
             >                 it is open (a click on the word again closes it; the\n\
             >                 tabs are on the row under the bar): under the name, open\n\
             >                 a workbench, save all (:wa), save all and quit (:wqa),\n\
             >                 quit — and to the right of it File, Tabs, View,\n\
             >                 Shapes, Diagram, Workbench and Help, each a menu that\n\
             >                 drops under its word: every : command, by a word or a\n\
             >                 few, with the command beside it. ← and → or the\n\
             >                 pointer go along the bar. One that takes a word from\n\
             >                 a short list — Grid, Theme, Layer — is a menu of the\n\
             >                 words beside it (→ or the pointer opens one, ←\n\
             >                 closes it). It opens with the workbench up, too; on the\n\
             >                 workbench button, first on the diagram's top row, show\n\
             >                 or hide it, as W; on the +\n\
             >                 after the tabs, the new diagram file's name and kind; on the\n\
             >                 empty canvas, take the cursor off everything — every shape\n\
             >                 is its own colour again, and the next key brings it back\n\
             >  hover          a shape under the pointer wears an arrow off each side\n\
             >  rest on an arrow  after half a second, three kinds are offered beside\n\
             >                 it. Click one: a NEW shape of that kind that way. On a freeform\n\
             >                 tab it is joined by a plain link; on any other the\n\
             >                 picker asks which kind of line. Then type its label\n\
             >  click an arrow a NEW shape that way, already related — as o does:\n\
             >                 the add dialog lists every kind\n\
             >  drag an arrow  a line in hand, following the pointer: let go on another\n\
             >                 shape to join the two (the picker asks which kind). The\n\
             >                 line shown while it is pulled is the line that is made\n\
             >  drag an end    of the line the cursor is on, where it meets its shape:\n\
             >                 it goes along the shape's outline, in the cell the\n\
             >                 pointer is in — or the nearest of the outline to it —\n\
             >                 and is attached there. Pressed beside the end, it stays\n\
             >                 that far from the pointer. Click the line first, to say\n\
             >                 which\n\
             >  the picker     asked which kind of line: the wheel moves through the\n\
             >                 kinds, a click on one draws it, a click off it backs out\n\
             >  drag an edge   press anywhere on a shape's outline — the place under\n\
             >                 the pointer is marked × — and pull to another shape: the\n\
             >                 line is attached where it was pressed, and at the place\n\
             >                 on the other shape's outline nearest where it is let go,\n\
             >                 marked × while the line is over that shape. The line is\n\
             >                 made at right angles, and is shown while it is pulled as\n\
             >                 it will be made: straight out of the side it leaves and\n\
             >                 straight into the side it arrives at. Each end keeps its\n\
             >                 place on its shape when the shape is moved or resized.\n\
             >                 To make it straight or curved, set route on its sheet.\n\
             >                 Not a corner: a corner resizes\n\
             >  double click   type the shape's label, with all of it selected: the\n\
             >                 first character typed replaces it, backspace clears\n\
             >                 it, → keeps it to add to. On a line, the label of the\n\
             >                 node nearest the pointer — its tail, middle or head.\n\
             >                 Double click a label being typed to select it again.\n\
             >                 t from the keyboard adds to the end of the label.\n\
             >                 On the empty canvas: add a text there and type its\n\
             >                 words; esc twice to finish\n\
             >  click a line  stand on it — inside a grouping too, where the line is\n\
             >                 over the grouping\n\
             >  drag a shape   by its inside: move it\n\
             >  drag a grouping  by its name or its top edge: move it, and whatever is\n\
             >                 drawn inside it. A drag anywhere else inside it moves\n\
             >                 the view, as on the empty canvas; a click there stands\n\
             >                 on the grouping — on the smallest, where they nest\n\
             On a freeform diagram, drop a PNG or JPEG file from your file manager.\n\
             To paste a copied image or screenshot, press ctrl+v or enter :image.\n\
             If your terminal types the path, open :image first and enter the path there.\n\
             A workspace file holds up to 64 MiB, 256 tabs, and 8192 shapes and lines\n\
             in total. Its embedded images may total up to 32 megapixels (33,554,432 pixels).\n\
             The diagram stores the image. Drag its body to move it or a corner to resize.\n\
             Run shapes directly in Ghostty or kitty for full-resolution images.\n\
             In tmux, screen or an unrecognized terminal you see colored blocks.\n\
             If detection fails in a terminal with Kitty Unicode placeholders,\n\
             run SHAPES_GRAPHICS=kitty shapes. For blocks, run SHAPES_GRAPHICS=blocks shapes.\n\
             If the image exceeds 297 columns or rows, zoom out or resize it.\n\
             >  drag a corner  resize it: the corner follows the pointer, and the\n\
             >                 opposite corner stays where it is\n\
             >  ctrl+click     on a shape: pick it, or put it back — as v and space do\n\
             >                 (see |editing|). The first one starts picking, and the\n\
             >                 shape the cursor is on is picked with it\n\
             >  shift+click    the same on a shape; on a line, pick the line — the two\n\
             >                 shapes it joins — or put it back. Drag a picked shape\n\
             >                 or a picked line to move everything picked together.\n\
             >                 Many terminals keep shift+click for selecting text and\n\
             >                 do not pass it on: use ctrl+click on the shapes there\n\
             >  ctrl+drag      on the empty canvas, or inside a grouping: a box. Let go,\n\
             >                 and every shape wholly inside it is picked, added to\n\
             >                 what is picked\n\
             >  while picking  click a shape to stand on it; drag a picked shape to\n\
             >                 move the picked set; drag the empty canvas to move the\n\
             >                 view; click the empty canvas to stop picking\n\
             >  rest on a label  a line's label longer than 32 cells is cut short and\n\
             >                 ends in …: the pointer resting on it, or the cursor on\n\
             >                 that node of the line, shows all of it in a panel under it\n\
             >  rest on a shape  a shape under four rows tall has its kind on its top\n\
             >                 edge, in the middle; on a frame the layer is after it.\n\
             >                 A shape too narrow for that has no room for its kind:\n\
             >                 the pointer resting on it shows the kind, and the fact\n\
             >                 its tag would say, in a panel under it\n\
             >  drag a label   a line's label, by its words: it goes where the pointer\n\
             >                 does, as T and hjkl take it, and the line stays put\n\
             >  drag a line    bend it — see |relations|: a right-angled line's middle\n\
             >                 leg slides across; anywhere else a bend is made and\n\
             >                 follows the pointer; a bend already there is moved\n\
             >  right click    on a shape or a line, a MENU of what can be done to it —\n\
             >                 properties, label, a connected shape, what it refers to,\n\
             >                 copy, delete — each with the key that does the same; on\n\
             >                 the empty canvas, a menu for the diagram: add a shape\n\
             >                 THERE, as a does; render a preview (V); render the\n\
             >                 planes (gV); or export planes (gx) — the exporter: tick\n\
             >                 the layers to stand together, choose a format, a folder\n\
             >                 (its row opens the folder walk: enter into one, h up,\n\
             >                 space for the one shown) and a name, then look (p) or\n\
             >                 write the file (enter). Its buttons light under the\n\
             >                 pointer and are done when the mouse lets go on them. Two things\n\
             >                 joined by way of a layer left out are still joined, by\n\
             >                 a dashed riser that says linked through it. The same\n\
             >                 button is on the legend, under the layers\n\
             >  drag the canvas  move the view: press on the empty canvas and pull, and\n\
             >                 the diagram comes with the pointer\n\
             >  ctrl+wheel     zoom, a step a notch, about the pointer: down is out, up\n\
             >                 is in — zo and zi. A terminal keeps a pinch for itself\n\
             >                 and does not send it; hold ctrl and move two fingers\n\
             >  zoomed out     click a shape or a line to stand on it; drag anywhere to\n\
             >                 move the view; double click for 100% at that place. Click\n\
             >                 a layer in the legend to turn to it. Move, resize and\n\
             >                 connect shapes with the mouse at 100%\n\
             >  the wheel      on the diagram, two fingers on a trackpad: move the view,\n\
             >                 a row a notch up or down and two columns across. Hold\n\
             >                 shift to turn an up-and-down wheel across. Not while the\n\
             >                 button is down. In a list it moves the list, three rows a\n\
             >                 notch, and leaves the selection on its row: a click, or\n\
             >                 a key, picks another\n\
             \n\
             While a label is being typed, a click anywhere off that shape — or, for\n\
             a line's label, off that line — finishes it and keeps what was typed, as\n\
             esc does — so a shape just added can be left unnamed by clicking away.\n\
             In the palette the wheel moves through the list, a click picks a row and a\n\
             double click adds it; a click on a layer in the legend lists that layer's\n\
             kinds. In the start dialog a click on new, open or\n\
             workbench turns to it, a click picks the kind of diagram and a double click\n\
             submits the form; in its folder a click stands on a row, a double click\n\
             goes into the folder or opens the file, and the wheel moves through the\n\
             rows — and its workbenches are the same: a click stands on one, a double\n\
             click opens it. In the |workbench| panel a click on a row is enter on it —\n\
             a folder folds or unfolds, a diagram opens — and the wheel moves through\n\
             the rows; the diagram beside it is not clicked through to while it is up.\n\
             The lists a pick is made from are the same: in the model |tree| and\n\
             among a g/ search's hits a click on a row is enter on it and the wheel\n\
             moves through them. In what |expand| offers a click picks the row. The :import browser is the start\n\
             dialog's folder: a click stands on a row, a double click goes in or imports.\n\
             A click off a dialog closes it, as esc does. The workbenches dialog\n\
             stays up until both are set. Off the properties, a value half typed is\n\
             kept first.\n\
             In any dialog, whatever a click would take is tinted while the pointer is\n\
             on it — a row, a tab, a field, a swatch, a picture — and so is a bar of\n\
             the architecture layers, down in the corner. The tint is not the\n\
             pick: the row the keyboard is on keeps its own colour until you click.\n\
             On the diagram a reference written under a shape, and a schema's marker,\n\
             light and underline under the pointer: a click there follows the\n\
             reference to its layer, as gr does, or opens the schema, as P does.\n\
             A shape's details — its schema's marker, its status, what it refers\n\
             to — are written under the shape the pointer is on. gi (:details), or a\n\
             click on the details box at the foot of the diagram, writes them under\n\
             every shape; again, and they are the pointer's shape's only. The\n\
             setting is kept in the config file.\n\
             In this manual the wheel scrolls the page, a click on a link follows\n\
             it, and the title strip has contents, back and close to click.\n\
             A whole drag is one undo step.\n\
             \n\
             The mouse works the same inside tmux as out of it. To select text with\n\
             the mouse, hold shift (option, in some terminals) while dragging.\n"
                .to_string(),
        ),
        page(
            "relations",
            "*relations*  drawing a line between two elements\n\
             \n\
             A relation is drawn in two moves. Enter on an element takes hold of one;\n\
             hjkl carries it to another element — the line follows, dashed; enter drops\n\
             it. Esc lets go.\n\
             \n\
             Dropping opens the PICKER: the ones the rules allow between these two\n\
             elements first and lit, the rest dimmed with the reason.\n\
             It lists the lines of the layer the diagram is looking at — relationships\n\
             on the data layer, networking on the infrastructure — and the plain |link|;\n\
             another layer's lines are not listed. The first lit row is the most\n\
             specific line the rules permit, and enter twice draws it.\n\
             A dimmed row can still be chosen: the relation is drawn,\n\
             marked ⚠, and listed by :lint. See |relation-kinds|.\n\
             \n\
             # a shape and its relation, in one move\n\
             \n\
             ^hjkl on a shape opens a linked shape on that side, ^y ^b ^n at that corner —\n\
             from the diagram, without stepping in — and the same chords work from inside\n\
             the shape, out of its handles. The up-right corner is ^u from inside the\n\
             shape (i): on the diagram ^u is the layer above.\n\
             \n\
             o on a shape OPENS a new shape off it, already related: the palette asks\n\
             which kind of shape (the ones that can take a specific relation from here\n\
             lit, the rest dimmed — they can still be plainly linked), then on an\n\
             architecture tab the picker asks which kind of relation, and then you are\n\
             typing the new shape's label. On a freeform tab there is no picker: the\n\
             two are joined by a plain |link|, and you type the label at once.\n\
             \n\
             On an architecture tab the palette opens with SUGGESTED LINES on top: a\n\
             relation and a kind together — implements → Interface, calls → Function —\n\
             grouped by family. A relation is suggested when it can reach only a few\n\
             kinds from here; one that reaches a whole layer (a network link) is\n\
             reached through the kinds below and the picker. Enter on a suggested\n\
             line draws it with no picker. Every kind of shape is listed underneath,\n\
             and typing searches both — a relation's name finds its lines.\n\
             \n\
             # e — what it is connected to\n\
             \n\
             *expand*  for a shape an import or the workbench put here\n\
             \n\
             A shape picked from the model |tree|, or from the shapes of the\n\
             |workbench|, already has connections — in the\n\
             workbench's Foundry export, or in the other diagrams under the\n\
             workbench's folder. e on it lists the ones that are not on this tab yet,\n\
             each named by its verb. What a shape is, is saved with it — its RID,\n\
             for anything out of an export — so e works the same on a diagram opened\n\
             from a file as on one just drawn:\n\
             \n\
             >  j / k        the row (g and G: the first and the last)\n\
             >  space        pick the row, or put it back — its box is ticked\n\
             >  J / K        pick the rows gone over (shift+j, shift+k, shift+arrows)\n\
             >  enter        OK: add the rows picked — with none picked, the row\n\
             >               the cursor is on\n\
             >  a            Expand all: add everything listed\n\
             >  esc          Cancel: add nothing\n\
             \n\
             With the mouse: click a row to pick it, and again to put it back;\n\
             shift+click picks every row from the last one clicked to this one,\n\
             where the terminal passes shift to the app. Click OK, Expand all or\n\
             Cancel at the foot of the dialog.\n\
             \n\
             Each row has a square in the colour of the layer its far end is of:\n\
             the layer it is drawn on when it is added.\n\
             \n\
             A connection to something on this layer is a LINE: the far end is drawn\n\
             beside the shape — under it, when the line's label is long enough to want\n\
             the room — and joined, a link type with its cardinality and the API name\n\
             on each side. The link's description is a field of the line's properties\n\
             (c), not a label. Where the workbench's diagrams draw the far end in a\n\
             box that is on this diagram — a task in a role's lane — it is put in\n\
             that box. Otherwise it is put clear of every box, in none; e on it then\n\
             lists the box it is in. A connection to something on another layer is a REFERENCE,\n\
             and no line is drawn for it (|references|): the far end is put on the\n\
             layer it belongs on, the reference is made as R makes one, and the view\n\
             stays where it is — gr goes to it. So the dataset a Foundry object type\n\
             is backed by becomes a dataset on the infrastructure layer, which the\n\
             object type is embodied by; and a database met in one diagram offers the\n\
             entities it stores and the object types it embodies. What is added here\n\
             is one undo step however many; what is put on another layer is that\n\
             layer's own to undo.\n\
             \n\
             A connection said by where a shape is drawn is a NESTING: a network in a\n\
             datacenter, a datacenter in a location. No line is drawn for it. On the\n\
             shape inside, e lists the box it is directly in: enter draws that box\n\
             around the shape. On a box, e lists what is directly in it, each as\n\
             holds: enter puts that shape inside the box, beside what is there. A\n\
             shape already on the diagram and not in its box is moved into it. A box\n\
             with no room is made larger, and so are the boxes around it. Nesting is\n\
             listed a step at a time: e on the network draws the datacenter, and e on\n\
             the datacenter draws the location.\n\
             \n\
             On a shape that came from neither, or with nothing left to add, e says\n\
             so. What a shape came from is remembered for the session, not written\n\
             to the file.\n\
             \n\
             # the three nodes of a link\n\
             \n\
             A relation is a stop on the walk like any shape: hjkl land on it, at the\n\
             middle of its line, and carry on from it. (tab on a shape steps onto its\n\
             first relation directly, for the one the walk would not reach.) On one,\n\
             the cursor is on one of its three NODES — the tail, the centre, the head —\n\
             and each can carry a label of its own: a cardinality, a role, a port at the\n\
             ends, the name in the middle.\n\
             \n\
             >  tab          the next node: tail, centre, head (shift-tab: back)\n\
             >  t            label this node\n\
             >  enter or r   change its kind\n\
             >  x            remove it — delete and backspace do the same\n\
             >  c            its properties: its kind, look, three labels, ports, reverse\n\
             >  gd           go to the element at this end (from the centre: the far end)\n\
             >  esc          back to the element\n\
             \n\
             # where the centre label sits *label-place*\n\
             \n\
             The centre label sits half way along its line. Where that puts it on\n\
             another line, another label or a shape, it sits at the nearest clear\n\
             place along its own line. Where several lines run along one path, each\n\
             label goes on the part only its own line runs along, if there is one.\n\
             \n\
             >  c, LABEL AT   a per cent keeps the label there; auto places it again\n\
             >  T             drag the label; it stays where it is put; 0 puts it back\n\
             \n\
             # lines that join *junction*\n\
             \n\
             Two lines of one kind that go to the same shape and run along one path\n\
             are drawn as one line there. A dot marks each place one of them turns\n\
             off. A line that crosses another has no dot.\n\
             \n\
             To run several lines into one shape along a rail, give each a bend on the\n\
             rail (b on the line adds one): the dots appear where the lines part.\n\
             \n\
             # a link's look\n\
             \n\
             c on any relation opens its configuration: its kind, then its look — the\n\
             line solid, dashed or dotted; its width, 1, 2 or 3 dots; either end\n\
             nothing, an arrow, an open arrow, a triangle, a diamond, a hollow diamond,\n\
             a dot, or an entity-relationship end; and its colour from the |palette| —\n\
             then its three labels. h/l cycle each. A kind gives\n\
             the look its default, and a setting made here becomes the relation's own;\n\
             changing the kind puts it back to the kind's. The rules judge a relation\n\
             by its kind, never by its look.\n\
             \n\
             # the shape of a line, and its bends\n\
             \n\
             A line is drawn ORTHOGONAL: at right angles, three legs with two elbows.\n\
             Where a shape or the name of a box lies between its ends the line goes\n\
             round it, turning as often as it has to. It crosses the edge of a box — a\n\
             network, an account, a grouping. A straight line, a curved one and a line\n\
             with bends go where they are put.\n\
             \n\
             On a relation, s turns its ROUTE: curved, then straight, then orthogonal\n\
             again. (It is the route field of its properties.)\n\
             \n\
             b BENDS it: a break is put in the line where the cursor is on it, and is\n\
             in hand.\n\
             \n\
             >  h j k l      drag the bend a cell; H J K L four\n\
             >  b            another bend, half way on to the next point\n\
             >  tab          the next bend (shift: the one before)\n\
             >  x            take this bend out\n\
             >  0            straighten: take them all out\n\
             >  esc          done — the line stays as it now runs\n\
             \n\
             A line is led through its bends, tail to head. A right-angled line stays\n\
             right-angled while it is: each stretch between two bends is one corner, so\n\
             moving a bend moves two legs and every angle stays square. Any other line\n\
             runs straight from bend to bend. A line's bends are marked on it — rings,\n\
             and the one in hand solid — while the cursor is on the line.\n\
             \n\
             With the mouse, press on a line and\n\
             pull. On the middle leg of a right-angled line with no bends, the leg\n\
             slides across and nothing else changes; anywhere else on any line, a bend\n\
             is made where it was pressed and follows the pointer; on a bend, that bend\n\
             moves. The end beside the bend in hand comes along: it lets go of its\n\
             handle and, on a right-angled line, leaves its shape level with the bend,\n\
             sliding along the edge as the bend is dragged — so a leg pulled level with\n\
             a shape runs straight out of it. (Drag the end itself to put it back on a\n\
             handle.) Bends move with a line when both its shapes move together, turn\n\
             round when it is reversed, and are dropped by :layout, which puts\n\
             everything somewhere new.\n\
             \n\
             # cardinality\n\
             \n\
             On the data layer a relationship's ENDS are its cardinality, in crow's-foot\n\
             notation, and there is no other field for it. Each end is two marks: the one\n\
             nearest the entity says how many at most — a bar for one, a crow's foot for\n\
             many — and the one behind it how few — a bar for one, a ring for none.\n\
             \n\
             >  exactly-one    two bars                 zero-or-one    a ring and a bar\n\
             >  one-or-many    a bar and a crow's foot  zero-or-many   a ring and a crow's foot\n\
             \n\
             A relationship runs from the parent to the child and starts as exactly one\n\
             parent to zero or many children; c, then tail or head, changes an end.\n\
             \n\
             A SUBTYPE line has no cardinality. It runs from the child to the parent —\n\
             the entity the child is a kind of — with a hollow triangle at the parent,\n\
             and its ends are set by its kind. Draw it for a supertype and its subtype,\n\
             or for a table that inherits another (PostgreSQL's INHERITS).\n\
             \n\
             # what a line carries\n\
             \n\
             Some lines carry facts: a network link its BANDWIDTH,\n\
             a route its protocol and port, a request its protocol, method and path. They\n\
             are fields on the facts tab of the relation's properties (c), and each\n\
             kind's page lists its own. A line with no label of its own is labelled by\n\
             what it carries — a link reads \"10 Gbps\" — and :lint asks for a network\n\
             link's bandwidth. A peering or an attachment has no bandwidth of its own:\n\
             give it its MEDIUM, and :lint asks for nothing more. A route table's entry\n\
             is a route from the network to the gateway it sends traffic to, with the\n\
             addresses it is for as its DESTINATION. A link type carries its DESCRIPTION, its FOREIGN KEY and\n\
             its RID: these are read on the sheet and are not written along the line.\n\
             \n\
             The kinds are described in |relation-kinds|.\n\
             A line never crosses layers. A |service| is not joined to the\n\
             |entity| it reads or the |node| it runs on — those live on other layers,\n\
             and the picker says so. It REFERS to them: see |references|, and |rules|.\n"
                .to_string(),
        ),
        page(
            "editing",
            "*editing*  labels, moving, sizing, undo, picking\n\
             \n\
             >  a            add a shape on its own — the palette, as :add\n\
             >  g            in visual mode: wrap what you picked into a grouping, named\n\
             >  gp  gu       up to the grouping this is inside; dissolve the one you are on\n\
             >  t            type the label — text (esc or enter when done). A\n\
             >               cursor blinks where the next letter goes: ← → home end\n\
             >               move it, option+← → (or ctrl) a word at a time, delete\n\
             >               takes the letter under it, a click puts\n\
             >               it on a letter, a double click marks a word, a triple\n\
             >               click all of the line, and a drag a stretch — what is\n\
             >               typed then takes its place. A\n\
             >               name opened by a double click is selected, with the\n\
             >               cursor after it: type to replace it.\n\
             >               Every line typed into has the same cursor: a field of\n\
             >               a dialog (the properties, the export, the review, a\n\
             >               new diagram's name, the workbenches, the planes'\n\
             >               file), the command line, a search, a name typed in\n\
             >               the workbench, the drawing layers or the schema, and\n\
             >               a colour's hex. ← → home end move it, option+← →\n\
             >               (or ctrl) a word at a time, delete takes the letter\n\
             >               under it, a click puts it on a letter, a double click\n\
             >               marks a word and a triple click all of it.\n\
             >               A line longer than its field: turn the wheel sideways\n\
             >               over it, or up and down with shift held, to move the\n\
             >               line along — in any field, the cursor in it or not. The\n\
             >               cursor stays where it is; the next key that moves it or\n\
             >               types brings it back into view.\n\
             >               In the tree's search ← and → fold the tree: home, end,\n\
             >               delete and the mouse move the cursor there.\n\
             >               On a NOTE or a TEXT the label is edited as text, over\n\
             >               several lines. It opens in INSERT: type, enter is a new\n\
             >               line, esc is NORMAL. In NORMAL: h j k l, w b, 0 $, gg G\n\
             >               move; option+← → a word at a time, in INSERT too;\n\
             >               i a I A o O insert; x deletes a character, dd a\n\
             >               line; yy copies a line and p puts it; u undoes. esc in\n\
             >               NORMAL keeps the text and returns to the diagram. The\n\
             >               shape is made taller to hold every line.\n\
             >               With the mouse: a double click opens it with the cursor\n\
             >               on the letter clicked. A click puts the cursor on a\n\
             >               letter. A drag marks from the letter pressed to the\n\
             >               letter let go on. A double click marks a word, a\n\
             >               triple click its paragraph — the line, from one line\n\
             >               break to the next. Type to\n\
             >               replace what is marked; backspace deletes it; esc lets\n\
             >               it go. A click off the shape keeps the text.\n\
             >               While it is edited a strip over the shape sets where\n\
             >               the text sits: click left, centre or right, and top,\n\
             >               middle or bottom. ^l is the next across, ^t the next\n\
             >               down. The one in force is lit.\n\
             >               On a FRAME, a name being typed lists the shapes of that\n\
             >               kind in the workbench's model whose name has what is\n\
             >               typed. The nearest are first: the fewest lines,\n\
             >               nestings and references of the model from a shape on\n\
             >               the frame. Before a letter is typed it lists those\n\
             >               joined to what the frame draws. A shape already on the\n\
             >               frame is not listed. tab or ↓ picks the next, shift+tab or ↑ the one\n\
             >               before; enter takes the one picked: the shape gets its\n\
             >               name, properties, facts, tags, status and RID, and the\n\
             >               lines it has to shapes already on the frame. A click\n\
             >               on a row takes it. With none picked, enter takes the\n\
             >               shape whose name is typed in full.\n\
             >               In a workbench the name has to be one the model has:\n\
             >               see |frame|.\n\
             >  T            move the label: hjkl drag it anywhere, HJKL four, 0 back, esc\n\
             >  P            the rows of an entity (its attributes) or an object type\n\
             >               (its properties) — see |entity| and |ontology-kind|\n\
             >  c            its properties: a small dialog beside it, in four tabs\n\
             >  H J K L      move the element a cell; a count moves it further\n\
             >  ^H ^J ^K ^L  shift+ctrl: move it four cells at a time; relations follow\n\
             >  - = _ +      narrower / wider / shorter / taller\n\
             >  < > { }      lean the shape a cell left / right, up / down — inside it too\n\
             >  i            step into the shape: drag the sides and corners of its box\n\
             >  d            delete the element and its relations. A dialog asks\n\
             >               first — |questions|. delete and backspace are d, on a\n\
             >               shape or a picked set; on a picked set d again is yes\n\
             >  y  p         copy the element; paste it beside the cursor\n\
             >  u  ^r        undo, redo — every edit is one step\n\
             \n\
             A box around things — a |schema|, a |network|, a |datacenter|, a |location|,\n\
             an |account|, a |system|, an |ontology-application|, a\n\
             |platform_application|, a |role|, an\n\
             |object_type_group|, a plain |grouping| — moves with\n\
             everything drawn inside it. What is\n\
             inside is decided by position: dragging an element into a box puts it in\n\
             the grouping, and no member list is stored. A box that is moved takes what\n\
             was inside it when the move began: a shape it passes over on the way stays\n\
             where it is, and a shape inside the box where it is put down moves with\n\
             it from then on. A drag is one move; so is a run of H J K L with no other\n\
             key between. In visual mode g wraps\n\
             what you picked in one and opens the line to name it; gp goes up to the\n\
             grouping a shape is inside, and gu dissolves the one under the cursor,\n\
             leaving what was inside where it is.\n\
             \n\
             # what a box says of what is in it *position*\n\
             \n\
             A shape drawn wholly inside a box says something of the box, by the two\n\
             kinds: a network inside an |account| is provisioned in it, inside a\n\
             |datacenter| is hosted in it, inside a |location| is located in it, and a\n\
             node inside a |network| is on it. Drag the\n\
             shape in to say it; drag it out to unsay it. Nothing is added to the file.\n\
             \n\
             An |ontology-application| is a box and a thing. The functions, APIs and\n\
             other shapes drawn inside it are part of it. R on the box refers from the\n\
             application as a whole, to anything on the ontology and infrastructure\n\
             layers: the object types it applies, the |repository| it is kept in, the\n\
             |dataset| it uses. It refers to nothing on the data layer.\n\
             \n\
             A |platform_application| is a box and a thing too. Draw an ontology\n\
             application inside the platform it runs on. R on the platform's box\n\
             refers from the platform as a whole, to the infrastructure layer only:\n\
             the |node| it runs on, the |database| it uses.\n\
             \n\
             A box drawn partly over another spans it, where the two kinds allow: a\n\
             network across two locations spans both. A shape that is not a box and\n\
             hangs over an edge says nothing, and neither does a note or a plain shape.\n\
             \n\
             Where a shape is inside several boxes of one kind, the innermost is the\n\
             one it is in: a node in a subnet in a network is on the subnet.\n\
             \n\
             >  gs  (:trace)  where the cursor's shape is, and for a box what is in it\n\
             >  :lint  g!     a shape inside a box that cannot hold its kind, with the reason\n\
             \n\
             A shape is in one box of a kind: a task is one role's, a node is on one\n\
             network. Where another diagram of the |workbench| draws a shape of this\n\
             diagram in a different box of the same kind, :lint and g! list it as\n\
             another diagram, with both boxes and the other file's name, and the\n\
             header counts it. In the problems list (g!, or a click on the header's ⚠)\n\
             a row is the shape's name and the kind of problem. Under the list the\n\
             picked row is set out a line each: the shape, here (its box on this\n\
             diagram), elsewhere (the box and the file of each other diagram), then\n\
             the reason. Click a row to read it; double click it, press enter or click\n\
             Go to it to stand on the shape; esc, Close or a click off the list closes.\n\
             The wheel scrolls the list. Move the shape into the same box in both diagrams, or\n\
             out of the box in one. A shape drawn in no box is not listed, and neither\n\
             is a box drawn inside the other. A type in two type groups is not listed,\n\
             and neither is a location in two accounts, organizations, workspaces or\n\
             projects: each of them uses it.\n\
             The diagram is read as it is on screen; the other files as they are saved.\n\
             \n\
             A thing is drawn the same in every diagram. A shape with the kind and\n\
             name of one the workbench's |registry| has is that shape. Where its\n\
             properties, facts, tags, status, RID or API name differ from what the\n\
             registry says, the footer says so when the shape is named, :lint and g!\n\
             list it as drawn differently, and the header counts it. A shape with the\n\
             name of a type the workbench's export defines and no RID is listed the\n\
             same way. A shape only this file draws is not listed.\n\
             \n\
             >  :convert   make the cursor's shape say what the registry says: its\n\
             >             properties, facts, tags, status, RID and API name\n\
             \n\
             The shape keeps its place, its look, its lines and its references. u\n\
             undoes it. Rename the shape if it is another thing.\n\
             \n\
             An EXTERNAL SYSTEM that is an API the workbench has is listed as your\n\
             own API. It is one where its BASE URL is the API's — or one of the two\n\
             is under the other — and every route requested of it (a request's\n\
             PATH) is a route requested of the API in some diagram. A parameter is\n\
             matched by its place: /orders/{id} is /orders/{orderId}. With no route\n\
             requested, the two base urls are the same. The name is not compared.\n\
             \n\
             >  :convert   on that shape: make it the API. It takes the API's kind,\n\
             >             name and everything the workbench says of it; the\n\
             >             requests to it are kept. c in the problems list.\n\
             \n\
             Give an API its base url (its properties, c) for this to find it.\n\
             shapes --check <file> --workbench <folder> lists the same, as own api.\n\
             \n\
             A tab the rules refuse something on has a red ⚠ after its name in the\n\
             tab row, in front or not. Turn to the tab and press g! for the list.\n\
             \n\
             On the diagram, a shape with a problem has a red ⚠ at its top right\n\
             corner. Put the cursor or the pointer on the shape: the problem is\n\
             written beside it — what kind it is, what it names, what differs from\n\
             the |registry| item by item, the reason, and the keys that put it\n\
             right. Click the ⚠ or the words to open the problems list on that\n\
             shape's row. A refused line is drawn red and has no ⚠.\n\
             \n\
             In the problems list (g!), a shape drawn differently shows what differs,\n\
             a line each: the item, what this shape says under HERE, what the\n\
             registry says under REGISTRY. A dash is nothing said. Its buttons:\n\
             \n\
             >  c   Take registry's: :convert on this shape.\n\
             >  f   Add to review: on a row a standard of the workbench asks\n\
             >      (|standards|), a finding of the tab's review is made of it.\n\
             >  m   Merge both: this shape and the registry take what either says.\n\
             >      Where the two differ, this shape's is kept.\n\
             >  p   Record this one: the registry takes what this shape says. What\n\
             >      only the registry says is removed from it.\n\
             >  C   Take registry's for all: c on every row that offers it.\n\
             \n\
             m and p ask first, and write the registry. Answer Record (y) to write\n\
             the registry only, or Record and update (a) to rewrite every other\n\
             diagram that then differs as well. After p or m the other diagrams\n\
             that draw the shape are the ones listed; |registry| lists them all.\n\
             A shape only the export defines has c and no other button. After a\n\
             fix the list stays open on the next problem and closes when none is\n\
             left.\n\
             \n\
             Each kind's page lists the boxes it may be in and what that says.\n\
             \n\
             A terminal without the kitty keyboard protocol sends shift+ctrl+h as ctrl+h.\n\
             There, ^h ^j ^k ^l on the diagram are the four-cell move as well, and a\n\
             linked shape comes from o, the corners ^y ^b ^n, or i then a side. The\n\
             ? menu says so where you stand, and :debug names the kind of terminal.\n\
             \n\
             # properties\n\
             \n\
             c opens the PROPERTIES of whatever the cursor is on: a small dialog right\n\
             beside it, with four tabs — STYLE, TEXT, FACTS, ARRANGE — a name and a value\n\
             a row. STYLE, TEXT and ARRANGE are how it is drawn: its look, its label and\n\
             the label's type, its place. FACTS is what it is: the facts of its kind,\n\
             its description, its RID and its tags, and for an ontology type its API\n\
             name, plural, aliases, status and visibility. A plain shape has no FACTS\n\
             tab. Its last line says what sort of value the field under the cursor\n\
             takes. Esc, or a click anywhere off it, closes\n\
             it. A right-click on a shape or a line has Properties on its menu.\n\
             \n\
             >  j/k          the next field       tab / shift-tab    the next tab\n\
             >  i            type into the field (esc or enter leaves it)\n\
             >  h/l          cycle a choice, or step a number by one\n\
             >  H/L          step a number by ten, stopping at its limit\n\
             >  t            the label\n\
             >  enter        run an action, or step into the field\n\
             >  esc  q       close it\n\
             >  click        a tab turns to it; a field stands on it; a double click\n\
             >               steps into it; the wheel moves through the fields\n\
             \n\
             A shape's: style — LOOK (eight fill-and-line pairs: paper, grey,\n\
             blue, green, orange, yellow, red, purple), FILL (auto for the layer's own\n\
             colour, none, or a colour), OUTLINE on or off, COLOUR of the\n\
             line (the |palette|'s ten or any hex, blank for the layer's own), LINE\n\
             (solid, dashed, dotted), STROKE (1 to 3 dots) and OPACITY (10 to 100 %). On\n\
             screen a fill is a tint of its colour under the shape, and opacity fades\n\
             toward the ground. A grouping's fill is a paler tint, and a grouping\n\
             inside it has the ground again, turn about; where two groupings overlap\n\
             and neither is inside the other, the overlap is hatched. Set FILL to none\n\
             to leave a shape or a grouping open. The\n\
             exports fill, dash and blend for real; text — the label, BOLD, ITALIC,\n\
             UNDERLINE (the terminal's own; the family's faces in the pictures), TEXT\n\
             COLOUR, a LABEL BAND under it, WRAP (off cuts it to one line), LABEL WIDTH\n\
             in cells (blank is the inside; wider spills out), PADDING, font and size\n\
             (which the |render| honours, since a terminal has one font), align and\n\
             valign; arrange — the kind, x, y, width, height in cells, snap to grid, the\n\
             drawing order (to front, to back, bring forward, send backward), its layer,\n\
             and its lock (see |stack|). A relation's: style — its kind and its look:\n\
             a LOOK for the line colour, its ROUTE (orthogonal, out along the\n\
             longer axis, across, and in, turning where ELBOW on the arrange tab says;\n\
             curved; straight), line, width, either end, END SIZE, colour and opacity;\n\
             text — its three labels, their font, size, bold, italic, colour and band,\n\
             and LABEL AT for the centre one — auto, or per cent along the line; arrange — the\n\
             port at each end, REVERSE, which\n\
             swaps the ends for a line drawn the wrong way round, and the same drawing\n\
             order, layer and lock. Each field left is one undo step, and the diagram\n\
             changes at once.\n\
             \n\
             # what a shape carries\n\
             \n\
             A shape of a layer carries facts by its kind: a |database| its ENGINE, TYPE,\n\
             VERSION and INSTANCE TYPE, a |node| its CPU and MEMORY, a |topic| its\n\
             RETENTION. They are fields on the facts tab of its properties (c), and each\n\
             kind's page lists its own. Type a value, or leave\n\
             it blank. A database's ENGINE and TYPE are chosen from a list: h / l choose,\n\
             and blank is none. A typed value that is not on the list is kept, and :lint\n\
             lists it. One fact is written in the shape's tag in place of its kind's\n\
             word: a database with an engine is tagged postgresql, and an account\n\
             whose type is subscription is tagged subscription. An account, an\n\
             organization, a workspace and a project each have a type for what their\n\
             provider calls them: a management group and a folder are organizations,\n\
             a resource group is a project.\n\
             \n\
             A rule set on one of those four is a |policy|: draw it inside the box\n\
             it governs and give it its TYPE — service control policy, role\n\
             assignment, service perimeter. A policy set on several boxes is drawn\n\
             in each, with one RID. :lint lists a policy that has no type. What\n\
             sends a box's logs to a store is a managed service drawn in the box,\n\
             with a route to the store.\n\
             \n\
             Where those are not drawn, each of the four has POLICIES, the rules\n\
             that hold for everything in it; ACCESS, who is given what on it; and\n\
             LOGS TO, where its logs are sent. They are written under the box's\n\
             name on a sheet. A security group\n\
             has ADMITS, a rule whose caller is not drawn, and DENIES, a rule that\n\
             refuses traffic; both are written under its name.\n\
             \n\
             A managed service is a service the provider runs: a key vault, a secret\n\
             store, a DNS zone, a queue, a log workspace. Its TYPE says which, and\n\
             :lint lists one that has none.\n\
             \n\
             Every infrastructure shape has FOR EACH and WHEN, for a diagram read\n\
             from code. FOR EACH says what the code makes one of these for, where\n\
             it makes several: every account in an organizational unit, each zone.\n\
             WHEN says the condition it is made under, where it is not always made.\n\
             \n\
             After the facts: DESCRIPTION, what it is in a sentence; RID, what it is\n\
             called where it was defined — an ARN, a resource ID, an address in the code\n\
             that builds it; and TAGS, as name=value pairs between commas — env=prod,\n\
             owner=data — or a name alone. A plain shape has none of these.\n\
             \n\
             What a thing is in — its location, its |network|, its |account|, its\n\
             |security_group| — is not a field: draw it inside that box.\n\
             What may reach it is a |route|.\n\
             \n\
             # a workbench's own lists *lists*\n\
             \n\
             An |entity|'s CLASSIFICATION is chosen from the workbench's own list.\n\
             So is the CRITICALITY of an application (|ontology-application|), a\n\
             |system|, a |platform_application|, a |monolith| and a |service|.\n\
             \n\
             :lists (Lists on the Workbench menu) opens the two lists of the\n\
             workbench the session is in. Classifications run least sensitive\n\
             first and criticality tiers most critical first.\n\
             \n\
             >  tab          the other list\n\
             >  j / k        the level under or over\n\
             >  a            add a level under the cursor's row, and type its name\n\
             >  enter        rename the level\n\
             >  K / J        move the level up or down\n\
             >  d            delete the level\n\
             >  D            put the defaults back\n\
             >  s            save both lists\n\
             >  esc          close; over a change not saved, press it twice\n\
             \n\
             Every key is a button on the dialog, and a double click on a level\n\
             renames it. A row ends in how many of the workbench's shapes say that\n\
             level. A level the shapes say that is not on the list is named under\n\
             the rows: renaming or deleting a level changes no diagram, and :lint\n\
             and :problems list each shape that says it.\n\
             \n\
             Each list is a file in the workbench's folder, one level a line:\n\
             data.classifications and application.criticalities. A line that starts\n\
             with # is a comment, and is kept when the list is saved. A list set to\n\
             the defaults has no file. A workbench with no such file has these:\n\
             \n\
             >  classification  public, internal, confidential, regulated\n\
             >  criticality     tier 1, tier 2, tier 3\n\
             \n\
             Choose regulated where a law or a contract says how the data is\n\
             handled: personal data, card numbers. Tier 1 is customer-facing, earns\n\
             revenue or meets a regulatory obligation; tier 2 supports a core\n\
             internal function; tier 3 is supporting or internal tooling.\n\
             \n\
             # the diagram's own properties\n\
             \n\
             :diagram (or c on an empty diagram) opens the dialog on the DIAGRAM itself,\n\
             in the middle of the screen. Style — ROUNDED (every box gets corners), SKETCH\n\
             (every outline drawn by an unsteady hand, the same way every frame), SHADOW\n\
             (a shade under each shape, in the exports), and two grounds: BACKGROUND and\n\
             GRID COLOUR. Text — the title and the |views| kind. Arrange — the grid on or\n\
             off, GRID STYLE (auto: dots here, ruled on paper; or dots / lines for\n\
             every surface), GRID SIZE in cells — the density,\n\
             on screen and in every picture — PAGE VIEW (the page's edge on the canvas, and every\n\
             export framed to the page instead of to the shapes), PAPER (us-letter, a4,\n\
             16:9 and the rest, or WxH in cells), ORIENTATION, and the page's width and\n\
             height, which make it a custom size. All of it is the diagram's, saved in\n\
             the file, and none of it is written until set.\n\
             \n\
             # colours\n\
             \n\
             Every colour field is the same: the |palette|'s ten names, or any colour as\n\
             a hex — #4a90d9 — typed with i, or cycled with h/l. Enter on the field opens\n\
             the PICKER: the palette by name, the colours picked lately, and a grid of\n\
             swatches — twelve hues by eight lightnesses under a row of greys. hjkl move,\n\
             enter takes the swatch, i or # types a hex, x clears the colour, esc leaves.\n\
             \n\
             # reshaping\n\
             \n\
             Every shape lives in a box, and i steps INTO the shape, onto that box: a\n\
             handle appears on each side and each corner. A handle is a PORT — where a\n\
             relation attaches — and it is also what you drag to reshape. hjkl move\n\
             between the handles; a ring marks one with a relation attached.\n\
             \n\
             >  enter          on an open handle: take hold; hjkl drag a cell, ^hjkl four;\n\
             >                 enter or esc lets go. A side moves one edge, a corner two.\n\
             >  enter          on a patched handle: pick up the relation's end; hjkl to an\n\
             >                 open handle, enter places it there, esc puts it back\n\
             >  x              disconnect the relation attached at this handle\n\
             >  ^h ^j ^k ^l    open a LINKED shape on that side — the add dialog, then\n\
             >                 (architecture) the kind of relation, then its label. It lands\n\
             >                 beside that side, joined handle to facing handle.\n\
             >  ^y ^u ^b ^n    the same at a corner: up-left, up-right, down-left, down-right\n\
             >  o              the same, out of whichever handle you are standing on\n\
             >                 In the dialog a compass shows the direction; change your mind\n\
             >                 with the same ^-chord, or tab onto the compass and hjkl / yubn.\n\
             >  esc            step back out\n\
             \n\
             Each grab, move and disconnect is one undo step.\n\
             \n\
             # picking\n\
             \n\
             v starts picking; space picks the element under the cursor (or puts it\n\
             back); hjkl moves between elements as usual. Then H J K L move the picked\n\
             set together (^H ^J ^K ^L four cells). A line between two picked shapes\n\
             moves whole, bends and all. A line to a shape left behind follows its\n\
             moved end and takes the bends on that end's half of it. A picked shape\n\
             is green: its outline, a tint inside it and its name; so is a line\n\
             between two of them. - = and _ + STRETCH the set narrower / wider and\n\
             shorter / taller — places and sizes scale together —\n\
             y copies it with the relations among it, and dd\n\
             deletes it — d asks, and a second d is the yes. c opens the properties of the\n\
             SET: only what the shapes share, MIXED where they differ, and a value set\n\
             there is set on all of them at once, in one undo step. Its arrange tab\n\
             ends with the set's own actions: ALIGN left / centre / right / top /\n\
             middle / bottom and MATCH width / height, to the first picked shape, and\n\
             DISTRIBUTE across / down, which keep the ends and space the rest. Esc\n\
             stops picking.\n\
             \n\
             With the mouse: ctrl+click a shape to pick it or put it back, and hold\n\
             ctrl and drag over the empty canvas to draw a box — every shape wholly\n\
             inside it is picked. Drag a picked shape to move the set. Click the\n\
             empty canvas to stop picking.\n"
                .to_string(),
        ),
        page(
            "stack",
            "*stack*  drawing layers, and the drawing order\n\
             \n\
             Drawing layers are not the five |layers| of the architecture, which\n\
             :view turns between. A drawing layer is what one diagram is DRAWN on.\n\
             \n\
             Every shape and relation sits on a drawing layer, and they are a stack: the\n\
             back one is drawn first. :stack opens a BROWSER:\n\
             the stack top first, each layer shown or\n\
             hidden, unlocked or locked, with what sits on it counted, the one new things\n\
             go on marked ▸, and the cursor's layer marked ←.\n\
             \n\
             >  j/k       the layer          space     show / hide it\n\
             >  l         lock / unlock it   enter     make it current: new things go on it\n\
             >  m         move the cursor's shape or relation — or the picked set — onto it\n\
             >  n         a new layer, named, on top, and current\n\
             >  r         rename it          J / K     move it down / up the stack\n\
             >  d         delete it — what was on it goes to the layer beneath\n\
             >  ] [       the cursor's shape forward / backward one; g] g[ to the front / back\n\
             >  esc       close\n\
             \n\
             Under the layer the browser is on is what is on it: its shapes in the\n\
             order they are drawn, the front one first, then its lines. The cursor's\n\
             shape and the picked ones are marked ←.\n\
             \n\
             # the drawing order\n\
             \n\
             On one drawing layer the shapes are drawn in order, and where two overlap\n\
             the front one is drawn over the other and is the one a click takes.\n\
             \n\
             >  ]         bring the cursor's shape, or the picked set, forward one\n\
             >  [         send it backward one\n\
             >  g]        bring the cursor's shape to the front\n\
             >  g[        send it to the back\n\
             \n\
             The same four are on a shape's right-click menu. A line has no place in\n\
             the order: a click on a line stands on the line, whatever is under it\n\
             but a shape that is not a grouping.\n\
             \n\
             A hidden layer's shapes are not drawn and cannot be stood on, and a relation\n\
             to a hidden shape is hidden with it. A locked layer's shapes and relations\n\
             stay where and as they are: moving, reshaping, relabelling and deleting are\n\
             refused, with the reason. A single shape or relation can be locked too, on\n\
             the properties dialog's arrange tab.\n\
             \n\
             # the drawing order\n\
             \n\
             Within a layer things are drawn in document order, and the properties dialog's arrange\n\
             tab moves one about: to front, to back, bring forward, send backward — each\n\
             one enter, each one undo step. The same tab shows which layer a thing is on,\n\
             cycled with h/l, and its lock. A shape's has snap to grid as well.\n\
             \n\
             Until a second layer is made, none of this is written to the file.\n"
                .to_string(),
        ),
        page(
            "tabs",
            "*tabs*  several diagrams in one file\n\
             \n\
             The file holds every tab. The header\n\
             lists them, numbered; the one you are on is the solid block. Tabs that\n\
             do not fit go onto a second row of the header, and a third, and the\n\
             diagram starts under them. Past four rows, the last row ends in\n\
             ▾ N more: a click on it lists the tabs that are not shown, and a click\n\
             on one turns to it (:tab N). It is solid while the tab you are on is\n\
             one of them. :tabs lists every tab. A click on\n\
             a name turns to that tab. ● after a tab's name says that tab has unsaved\n\
             changes; :w writes its file. ● after the file's name says there is\n\
             unsaved work in a file that is open. Undo back to the file as it was\n\
             saved and the ● goes. Turning to another layer or another tab is not\n\
             a change.\n\
             \n\
             The + after the last tab is a new diagram in a file of its own: a click\n\
             opens the dialog ^t opens — type a name, select a kind, press enter — and\n\
             the name typed is the file's and the tab's. The file goes in the workbench's folder — or, with no\n\
             workbench, the folder the app was started in — and opens beside what is\n\
             open. A name already taken is refused, not written over.\n\
             \n\
             A tab is one of four kinds, chosen when it is made — and it stays that kind:\n\
             \n\
             >  architecture   a model in five layers; the first offered, so enter makes one\n\
             >  frame          shapes of any layer on one diagram — see |frame|\n\
             >  summary        the model at a high level, its lines the model's — see |summary|\n\
             >  freeform       plain shapes and plain links — no ontology, nothing refused\n\
             \n\
             # the five layers of an architecture tab\n\
             \n\
             An architecture tab is one model seen five ways: data, infrastructure,\n\
             ontology, application, business. Each layer is a diagram of its own, with\n\
             its own shapes, its own lines, its own cursor, view and undo.\n\
             \n\
             The LEGEND, bottom right of the diagram, is the key to them: a stack of the\n\
             five, business on top and data at the bottom, each a bar of its own colour\n\
             — which is what the colours on the diagram mean. The layer on screen is at\n\
             full strength, marked ▸ ◂; the number beside a layer is how many shapes are\n\
             drawn on it. Folded, it is one chip naming the layer on screen.\n\
             \n\
             A layer marked +2 in place of its number, its bar brighter, had two shapes\n\
             added to it while another layer was on screen: e (|expand|) puts what a\n\
             shape refers to on the layer it belongs to. Folded, the chip ends in the\n\
             total. Turn to the layer and the mark goes.\n\
             \n\
             >  ^u  ^d               the layer above / below; 3^u is the third from the bottom\n\
             >  :view <layer>        turn to it by name, or a prefix: :view infra\n\
             >  :view                which layer this is\n\
             >  gk  (:legend)        fold the legend to its chip, or open it again\n\
             >  click a bar          turn to that layer; click the title, or the chip, to fold\n\
             \n\
             The legend takes a click while the palette is up to add a shape (a, :add):\n\
             click a bar and the diagram turns to that layer, and the palette lists that\n\
             layer's kinds. What was typed in the search stays.\n\
             \n\
             The palette offers the layer's own kinds and the picker its own lines; see\n\
             |layers|. Nothing drawn on one layer can be joined to, grouped with or moved\n\
             by anything on another — what crosses between them is a reference; see\n\
             |references|. The count beside ⚠ in the header is the whole tab's, and :lint\n\
             turns to whichever layer has something the rules refuse.\n\
             \n\
             >  ^t                   a new tab — type its name, select its kind (↑/↓, or a\n\
             >                       click on one), then press enter or click Create;\n\
             >                       a double click on a kind makes it too. Click\n\
             >                       Cancel, or off the dialog, to close it. The name\n\
             >                       is required.\n\
             >  :tabnew <kind> [name] the same, in one line\n\
             >  :newdiagram <name>    a new diagram file, opened as a tab (:nd, or the +)\n\
             >  :tabrename <name>     rename this tab\n\
             >  gt  gT                the next / previous tab\n\
             >  :tab N                go to tab N\n\
             >  :tabs                 list them\n\
             >  :tabnew <kind>        with no name: the new tab's dialog, that kind picked,\n\
             >                        to type the name in. A tab is named when it is made\n\
             >  :tabclose             close this tab (gc, or ^w). With unsaved changes in\n\
             >                        the tab's file a dialog asks: s saves and closes,\n\
             >                        y closes without saving, n or esc keeps it open.\n\
             >                        Closing the last tab leaves the canvas blank, with no\n\
             >                        tab in the header, and opens the new diagram dialog:\n\
             >                        type a name and press enter, or press esc and open a\n\
             >                        diagram from the |workbench|. gc opens the dialog again\n\
             >                        j / k and enter, or a click, pick an answer; a click\n\
             >                        off the dialog keeps the tab\n\
             >  :tabonly              close every tab but this one. With unsaved changes in\n\
             >                        a file that would close, a dialog lists those files —\n\
             >                        |questions|. :tabonly! closes without asking\n\
             >  gn                    rename this tab: the line opens on :tabrename\n\
             >  right click           on a tab's name: turn to it, and a menu — rename, close,\n\
             >                        close others (:tabonly)\n\
             >  with the workbench up  a click on a tab's name, its ✕, and a right click on\n\
             >                        it do the same, and the panel stays where it is\n\
             \n\
             # screens and journeys *journeys*\n\
             \n\
             A |screen| is one page or view of a user interface, on the application\n\
             layer. A user journey is the steps a person takes across screens, on\n\
             the business layer. Draw them so:\n\
             \n\
             >  the screens      :add screen on the application layer, one a page\n\
             >  a route          a request from one screen to the next; c on the\n\
             >                   line, then type the route in path — /orders/{id}\n\
             >  what it calls    a request from the screen to an |api| or a |service|\n\
             >  the journey      a |process| on the business layer, named for it\n\
             >  its steps        a |task| each, joined by sequence in the order taken;\n\
             >                   a |decision| where the way divides, the condition on\n\
             >                   each line out; an |event| for what starts it\n\
             >  who              a |role| — draw the tasks inside the lane\n\
             >  step to screen   R on a task, enter on the screen: the task realizes it\n\
             \n\
             gs on a task lists the screen it realizes and the object types that screen\n\
             applies. gf on a task makes a frame of it with its screens, each reference\n\
             drawn as a line.\n\
             \n\
             # stakeholders and values *stakes*\n\
             \n\
             A |stakeholder| is a party with a stake in the work — a team, a function,\n\
             a regulator. A |value| is what stakeholders weigh the work by — cost,\n\
             delivery, risk. Both are on the business layer. Draw them so:\n\
             \n\
             >  the stakeholders  :add stakeholder, one a team or a body\n\
             >  the values        :add value, each value once\n\
             >  who values what   a values line from each stakeholder to each value\n\
             >                    it holds\n\
             >  how it is measured  c on a value, then type its measure — monthly\n\
             >                    spend, lead time\n\
             \n\
             A value with values lines from several stakeholders is one they hold in\n\
             common. A stakeholder and a value take no sequence or trigger and refer\n\
             to nothing. :idiom shared-values draws three stakeholders that hold\n\
             cost, delivery and risk in common.\n\
             \n\
             # the grid\n\
             \n\
             Faint dots mark the canvas. :grid toggles them; :grid on / off sets them.\n\
             The setting is saved in the file.\n"
                .to_string(),
        ),
        page(
            "frame",
            "*frame*  some of a model on one diagram\n\
             \n\
             A frame is a tab of one diagram that holds shapes of any of the five\n\
             layers. Each shape is in its layer's colour and carries its layer's name\n\
             on its top edge: data, infra, ontology, app, business. The legend, bottom\n\
             right, lists the five colours with how many shapes of each are on the\n\
             frame; gk folds it.\n\
             \n\
             # making one\n\
             \n\
             >  gf  (:frame)         on a shape of an architecture tab: a new frame with\n\
             >                       the shape, everything it rests on and everything\n\
             >                       that rests on it, a layer to a row, each reference\n\
             >                       between them a line. The five layers are not changed.\n\
             >  :frame <name>        the same, with the tab named\n\
             >  ^t, then frame       an empty frame (:tabnew frame <name>)\n\
             >  F                    in the |workbench| panel: a new file holding a frame\n\
             \n\
             # putting shapes on it\n\
             \n\
             >  a                    the palette: every kind of the five layers. Type the\n\
             >                       name of a shape of that kind in the workbench's\n\
             >                       model, or pick one from the list (tab, enter)\n\
             >  i                    in the workbench panel, on a shape: put it on the\n\
             >                       frame, joined to what is there — its lines, its\n\
             >                       references, and what is derived (below)\n\
             >  e                    on a shape the workbench knows: what it connects to\n\
             >                       that is not on the frame yet — enter adds one\n\
             >  p                    paste shapes copied (y) from a layer\n\
             \n\
             A shape on a frame is a copy. Changing it changes the frame and not the\n\
             layer it was copied from.\n\
             \n\
             # in a workbench: the model's shapes only\n\
             \n\
             In a workbench a frame holds shapes the workbench's model has. A name\n\
             the model has no shape of that kind for is not kept: a shape just drawn\n\
             is removed, and a shape that had a name keeps it. To draw a new thing,\n\
             draw it on its layer, save that diagram, then put it on the frame. A\n\
             note, a text and a plain grouping are named as typed.\n\
             \n\
             A shape the model draws in a box is put in that box when it comes onto\n\
             the frame, if the box is there. It moves inside the box and stops at\n\
             its edge. To move it further, move the box. To change which box it is\n\
             in, move it on its layer.\n\
             \n\
             # the lines\n\
             \n\
             Between two shapes of ONE layer, the picker offers that layer's lines, as\n\
             on the layer. Between two shapes of TWO layers it offers two:\n\
             \n\
             >  reference    what one refers to on the other's layer, in the pairs\n\
             >               |references| lists: a service applies an object type, an\n\
             >               object type is embodied by a database. Solid.\n\
             >  derived      what follows from references in a row, by way of a kind\n\
             >               that is not drawn: a service uses a database, an object\n\
             >               type is backed by an entity, a task concerns an object\n\
             >               type and its entity, a task is supported by the node and\n\
             >               the database its software uses. Dashed.\n\
             \n\
             Either is labelled with its verb, read from the tail of the line to its\n\
             head; draw it from either shape. The verb is not kept on the line: type a\n\
             label (t) to write something else there. For a pair, one of the two is\n\
             allowed and is first in the picker. A pair with no verb is refused, drawn\n\
             and marked, as any refused line is.\n\
             \n\
             When i brings a shape in, a derived line is drawn to a shape already there\n\
             only where every shape between the two is left off the frame.\n\
             \n\
             R, gs, ^u, ^d and the planes are an architecture tab's: a frame has no other\n\
             layers. Wrapping a selection (g) makes the layer's own boundary around\n\
             shapes of one layer, and a plain grouping around shapes of several.\n\
             \n\
             # :lint on a frame\n\
             \n\
             :lint lists the lines the rules refuse. With none, it says which lines\n\
             the workbench's layers do not have — a reference no layer makes, a derived\n\
             line with no chain of references under it — and goes to the first; and how\n\
             many shapes are not in the workbench. Neither is counted by the header's ⚠.\n\
             \n\
             A frame adds nothing to the workbench's shapes: g/ lists a frame among the\n\
             diagrams that draw a shape, and the shapes section is read from the layers.\n"
                .to_string(),
        ),
        page(
            "summary",
            format!(
                "*summary*  the model at a high level\n\
             \n\
             A summary is a tab of one diagram that holds shapes of any of the five\n\
             layers and keeps no line. Its lines are read from the workbench's model\n\
             each time it is drawn. Each shape is in its layer's colour, and the\n\
             legend, bottom right, lists the five; gk folds it.\n\
             \n\
             # making one\n\
             \n\
             >  ^t, then summary     an empty summary (:tabnew summary <name>)\n\
             >  S                    in the |workbench| panel: a new file holding a\n\
             >                       summary\n\
             \n\
             # putting shapes on it\n\
             \n\
             >  a                    the palette: every kind of the five layers. Type the\n\
             >                       name of a shape of that kind in the workbench's\n\
             >                       model, or pick one from the list (tab, enter)\n\
             >  i                    in the workbench panel, on a shape: put it on the\n\
             >                       summary\n\
             >  p                    paste shapes copied (y) from a layer; their lines\n\
             >                       are not pasted\n\
             \n\
             In a workbench a summary holds shapes the workbench's model has, as a\n\
             |frame| does. To draw a new thing, draw it on its layer, save that\n\
             diagram, then put it on the summary.\n\
             \n\
             # a box stands for what is in it\n\
             \n\
             A box is drawn closed, with nothing inside it. It stands for every thing\n\
             the model draws in that box, at any depth, and its name ends in how\n\
             many: Commerce · 12. Where a box and a box inside it are both on the\n\
             summary, a thing is counted in the inner one.\n\
             \n\
             These boxes stand for what is in them:\n\
             \n\
             >  {stands}\n\
             \n\
             Any other box stands for nothing; :lint says why.\n\
             \n\
             # the lines\n\
             \n\
             A line is drawn from one shape to another where the model says something\n\
             of the two, or of things they stand for:\n\
             \n\
             >  solid        a line or a reference the model has\n\
             >  dashed       derived: what follows from references in a row, through\n\
             >               things nothing on the summary stands for\n\
             \n\
             A derived line stops at the first thing a shape on the summary stands\n\
             for. Everything said from one shape to another is one line. Its label\n\
             lists each verb, and ×N where the model says it N times:\n\
             realizes · uses ×3.\n\
             \n\
             No key and no drag draws a line on a summary: o, e, R and g on a\n\
             selection are refused. To add a line, draw it on the layer its shapes\n\
             are on and save that diagram. gs, gf, ^u, ^d and the planes are an\n\
             architecture tab's.\n\
             \n\
             # laying the lines out\n\
             \n\
             A line is laid out as on any diagram, with the keys and the mouse:\n\
             \n\
             >  tab          on a shape: stand on its next line\n\
             >  b            bend the line; hjkl move the bend, b adds another,\n\
             >               x removes one, 0 straightens\n\
             >  s            the next route: orthogonal, curved, straight\n\
             >  c            the line's properties: elbow, label at, ports\n\
             >  drag         a line to bend it, its end along the shape's outline,\n\
             >               its label along the line\n\
             >  u            undo\n\
             \n\
             The summary's file keeps how each line is laid out, by the two shapes\n\
             it joins, and :w saves it. It keeps no line: when the model stops\n\
             saying a line it is not drawn, and when the model says it again it is\n\
             laid out as it was. x on a line lays it out afresh. A line's label is\n\
             the model's and is written again each time.\n\
             \n\
             >  enter        on a shape: open the diagram that draws it, at the shape\n\
             \n\
             # experimental\n\
             \n\
             >  X            in the |workbench| panel, on a diagram: mark the file\n\
             >               experimental, or take the mark off. Its row ends in\n\
             >               ~ experimental.\n\
             \n\
             On a summary, a shape that only experimental files draw is drawn as\n\
             experimental, and so is a box that stands for nothing else. A line\n\
             that only such things say ends in (experimental). A shape whose STATUS\n\
             is experimental is drawn the same way.\n\
             \n\
             # pictures and review\n\
             \n\
             :export, :render, V and a portfolio draw a summary with its lines. A\n\
             review of a summary is sealed to its shapes and to its lines: when the\n\
             model's lines among those shapes change, the review sheet says\n\
             CHANGED SINCE THE REVIEW.\n\
             \n\
             # :lint on a summary\n\
             \n\
             :lint goes to the first box that stands for nothing and says why, then\n\
             says how many shapes are not in the workbench. Neither is counted by\n\
             the header's ⚠.\n\
             \n\
             With no workbench a summary is its shapes, and no line is drawn.\n",
                stands = ShapeKind::ALL.iter().filter(|k| ontology::sums_up(**k).is_ok()).map(|k| k.name()).collect::<Vec<_>>().chunks(4).map(|row| row.join(", ")).collect::<Vec<_>>().join(",\n>  "),
            ),
        ),
        page(
            "ink",
            "*ink*  how the diagram is drawn on screen\n\
             \n\
             The screen has two inks. The choice is kept in the config file beside the\n\
             theme, not in the diagram, and :debug says which is on.\n\
             \n\
             >  :ink lines      box drawing: lines, corners, arcs, slashes — the default\n\
             >  :ink braille    dots: curves up close, blurred on a screenshare\n\
             >  :ink            says which\n\
             \n\
             In LINES every shape is a stencil fitted to its box, cell by cell: the same\n\
             every frame, closed, and symmetric where the shape is. A line that ends on a\n\
             box becomes a tee in the box's edge, and two lines crossing a cross. A shape\n\
             too small for its picture (under three rows, or six cells across) is drawn\n\
             as its box.\n\
             \n\
             # glyphs *glyphs*\n\
             \n\
             Box drawing has a slash for the cell's own diagonal and nothing for any other\n\
             slope, so a slanted line is runs joined by small elbows. Some terminals draw\n\
             fifteen more characters — the diagonal segments of Symbols for Legacy\n\
             Computing — which step a line from one row to the next with no elbow, so it\n\
             reads as one line at any slope, and give a wide diamond or triangle sides\n\
             at its own slope and a point at each corner.\n\
             \n\
             >  :glyphs rich     use them\n\
             >  :glyphs basic    only what every terminal draws\n\
             >  :glyphs auto     ask the terminal — the default\n\
             >  :glyphs          says which, and who said so\n\
             \n\
             AUTO says rich for Ghostty, kitty, WezTerm and the VTE terminals (GNOME\n\
             Terminal and its kin), which draw the block themselves, and basic for\n\
             anything else. If slanted lines show as boxes or blanks, :glyphs basic. A\n\
             heavy or double line keeps its elbows in either tier: there is no heavy\n\
             segment. A |render| is always basic, since it is drawn through a font and\n\
             the fonts do not have them.\n"
                .to_string(),
        ),
        page(
            "render",
            "*render*  the diagram as a picture\n\
             \n\
             :render <out.png> writes this tab as a PNG of the CELLS as the terminal\n\
             shows them — every glyph, braille included — rasterised through a\n\
             monospace font. The whole diagram is framed by its bounds with a cell of margin,\n\
             no chrome, no cursor; the grid is drawn if it is on.\n\
             \n\
             >  :render out.png            20 px per em, the first monospace font found\n\
             >  :render out.png 32         bigger type, a bigger picture\n\
             >  :render out.png 20 <font>  a font file of your own\n\
             >  shapes --render <file> <out.png> [--tab N] [--px 20] [--font <path>] [--draft]\n\
             \n\
             Most monospace fonts have no braille, so a small stack of fonts is tried per\n\
             glyph — the terminal's own fallback rule — and the symbol fonts on the machine\n\
             draw what the main font cannot.\n\
             \n\
             \\ PRESENTS: the diagram alone on the screen, no header, footer, grid or\n\
             cursor, framed the way the rendering is. esc or \\ comes back.\n\
             \n\
             # V — preview\n\
             \n\
             V renders the tab to a PNG in a scratch file and opens it with whatever\n\
             opens pictures on this machine. It is the CLEAN picture:\n\
             white paper, a ruled grid, solid outlines, filled\n\
             arrowheads, sans-serif labels. A grouping is filled with a tint of its\n\
             layer's colour, and a grouping inside it with the paper, turn about.\n\
             Where two groupings overlap and neither is inside the other, the\n\
             overlap is hatched; where a third crosses either, it is cross-hatched.\n\
             Set a grouping's FILL to none to leave it open. Nothing is asked: the diagram sets the size,\n\
             each shape its own font and size.\n\
             \n\
             # lettering\n\
             \n\
             The words of a blueprint are drawn in Shapes' own lettering: Shapes\n\
             Sans for names, titles and values, Shapes Condensed for a kind's tag, a\n\
             line's caption and the title block's captions. No font is read from\n\
             the machine, so a PNG, an SVG and a PDF of one diagram are the same\n\
             drawing on every machine. In an SVG, an HTML page and a PDF the words\n\
             are also there as text that is not seen: search finds them and they\n\
             can be selected.\n\
             \n\
             A shape or a line given a FONT of its own is set in that font, from\n\
             the machine. :render — the terminal's picture — is set in a monospace\n\
             font from the machine; its sheet is lettered.\n\
             \n\
             # the sheet — border, title, title block\n\
             \n\
             Every picture is set on a sheet: a border, the tab's title above the\n\
             diagram, and a title block. The block shows the TITLE, DESCRIPTION,\n\
             PROJECT, REVISION and DRAWN BY of the tab, the DATE RENDERED, the\n\
             WORKBENCH, the FILE, the LAYER, the version of shapes, and the STATUS.\n\
             \n\
             >  :settings (:tb)   the diagram settings: the title block's title,\n\
             >                    description, project, revision and drawn by, and\n\
             >                    BLOCK puts it along the BOTTOM or down the SIDE,\n\
             >                    or OFF: the picture is written with no border,\n\
             >                    title or block. A review sheet keeps its own.\n\
             >                    j/k to a row, i to type, h/l on the last row, esc\n\
             >                    closes. With the mouse: click a row to type into\n\
             >                    it or to turn it, and click Done.\n\
             \n\
             The fields are the tab's and are saved with the file: an architecture\n\
             tab's five layers share them. A blank title is the diagram's title\n\
             (:title), or the tab's name. The date, the workbench, the file and the\n\
             layer are read when the picture is made.\n\
             \n\
             # the review\n\
             \n\
             >  :review (:rv)   the tab's review (Review, on the Tabs menu)\n\
             \n\
             j/k to a row, i or enter to type into it, h/l on a row that is chosen,\n\
             esc closes. The pane under the rows shows all of the cursor's row,\n\
             and what is being typed into it.\n\
             \n\
             >  REVIEW SHEET      on or off. On, :export and :portfolio write the\n\
             >                    review as the last sheet of the tab.\n\
             >  REVIEWED BY       the reviewer's name.\n\
             >  ROLE              the reviewer's role.\n\
             >  DRAFTED BY        who wrote the first draft, where that is not the\n\
             >                    reviewer: a model's name. Blank: the reviewer.\n\
             >                    The review sheet has it beside the reviewer.\n\
             >  REVIEWED ON       the date of the review. Choosing a decision with\n\
             >                    this blank sets it to today.\n\
             >  DECISION          h/l: pending, approved, approved with conditions,\n\
             >                    not approved.\n\
             >  SUMMARY           a text of several lines, typed in the pane under\n\
             >                    the rows: enter is a new line, the arrows and a\n\
             >                    click move the cursor, a double click marks a word,\n\
             >                    a triple click its paragraph and a drag a stretch,\n\
             >                    esc keeps it. The review\n\
             >                    sheet keeps its line breaks.\n\
             >  FINDINGS          a row each, numbered. i changes one. ADD: i, enter\n\
             >                    or a click begins the next row, numbered, with ADD\n\
             >                    under it — type it, enter. The cursor is then on\n\
             >                    ADD for the next. Typed blank, it is not added.\n\
             >                    d, or a click on the ✕ at the row's end, deletes\n\
             >                    the finding: a question asks first.\n\
             >                    h/l on a finding sets its weight: none, must,\n\
             >                    should, note. The weight is after the row's\n\
             >                    number, and before the finding on the sheet.\n\
             >                    c on a finding types what it CITES: the ids of the\n\
             >                    entries of the workbench's |standards| it is about,\n\
             >                    a space between. While you type, the pane lists the\n\
             >                    entries whose id has the last word typed.\n\
             >                    a on a finding ACCEPTS it: three rows open under\n\
             >                    it — ACCEPTED BY, UNTIL and WHY — and the cursor is\n\
             >                    in UNTIL. Type the last day it stands, as\n\
             >                    2027-06-30. a again takes the acceptance off.\n\
             >  RECOMMENDATIONS   the same. 1 to 9 on a recommendation sets or\n\
             >                    clears the finding of that number as one it\n\
             >                    answers. The pane and the sheet list them.\n\
             >  s                 Save draft: write the review as it stands, with its\n\
             >                    diagram's file, and close. :review opens it again.\n\
             >                    :w saves it too: the review is part of the file.\n\
             >  N                 New review: file this review in the history and\n\
             >                    begin the next. Offered once a decision is chosen.\n\
             >                    The reviewer and the role are kept; the rest is\n\
             >                    blank.\n\
             \n\
             A finding's weight says what it asks for:\n\
             \n\
             >  MUST     to be put right before the diagram is approved\n\
             >  SHOULD   to be put right, and a condition of the approval until it is\n\
             >  NOTE     an observation, with nothing to be done\n\
             \n\
             The pane names the shapes a finding is about and says when it is a\n\
             line shapes --check lists. Those two are written in the file, by\n\
             whoever drafts the review from the check: see |review-rules|.\n\
             \n\
             An ACCEPTED finding stands until its day. Until then the line it\n\
             carries is not listed in g! and the shape wears no mark; a finding\n\
             that weighs must is a condition of the approval and is not in the way\n\
             of one. The day after, the line is listed again and shapes --check\n\
             lists the finding as lapsed. The review sheet prints what a finding\n\
             cites after it, and who accepted it until when.\n\
             \n\
             A review is IN PROGRESS while its decision is pending and something\n\
             is written in it, or a review before it has been filed (N). Its tab\n\
             shows ✎ after its name in the header, and the dialog's title says\n\
             in progress. Choose a decision to conclude it.\n\
             \n\
             HISTORY lists the reviews filed, the earliest first: number, date,\n\
             revision (the title block's, when it was filed), decision, reviewer.\n\
             A filed review is not edited.\n\
             \n\
             # the review sheet\n\
             \n\
             The review sheet has the border, the title and the title block of the\n\
             tab's other sheets; its LAYER is review and it is counted in SHEET.\n\
             Top to bottom: the review's number and DECISION; DRAWINGS; the\n\
             reviewer, the role, the date and the sheets reviewed; two digests;\n\
             SUMMARY; FINDINGS and RECOMMENDATIONS, in full under their numbers;\n\
             REVIEW HISTORY, a line for each filed review with its summary under\n\
             it; and a row to sign. A filed review's findings are on the sheet\n\
             exported while it was the current one, and in the file.\n\
             \n\
             Each time the review is entered or changed, the SHA-256 digest of\n\
             the tab's shapes and lines is saved with it. The sheet shows that\n\
             digest as DRAWINGS REVIEWED and the digest of what is exported as\n\
             DRAWINGS EXPORTED. DRAWINGS says unchanged since the review when\n\
             they are equal and CHANGED SINCE THE REVIEW when they are not. To\n\
             review the changed drawings, press N and enter the next review.\n\
             Turning REVIEW SHEET on or off does not save a digest.\n\
             \n\
             The file is named <file>-review. In a collated pdf it is the page\n\
             after the tab's diagrams; in a portfolio it has its own evidence\n\
             number. :render, V and gV do not write it.\n\
             \n\
             >  DRAFT   a preview: V, gV, and a planes preview. DRAFT is written across\n\
             >          the diagram.\n\
             >  FINAL   a file to hand on: :export <file>, :render, and planes written\n\
             >          to a file. The status cell is filled.\n\
             \n\
             The export dialog opens with STATUS set to draft. To export a final\n\
             sheet from it, set STATUS to final. shapes --render writes a final\n\
             sheet; pass --draft for a draft.\n\
             \n\
             # :export — the dialog\n\
             \n\
             :export writes the tab as blueprints: the picture V previews, on its\n\
             sheet. An architecture tab is written as one file for each layer that\n\
             has anything drawn, named <file>-<layer> — claims-data.png,\n\
             claims-application.png — and each sheet says which it is: 2 of 3. The\n\
             sheets are numbered from the top layer down: business first, data\n\
             last. A frame, a summary or a freeform tab is one file. A frame's sheet names the layers\n\
             its shapes are of, each shape says its kind and its layer, and each\n\
             reference its verb.\n\
             \n\
             :export alone opens the export dialog. Its fields: the FORMAT — png,\n\
             svg, pdf, html; the FILE, named after the tab; the ZOOM, with the width\n\
             and height it gives shown and typeable; a TRANSPARENT ground; the\n\
             APPEARANCE; the BORDER in cells; the GRID; the STATUS on the title\n\
             block, draft or final; COLLATE, for a pdf. j/k, i to type, h/l to\n\
             cycle, enter exports.\n\
             With the mouse: click a row to change it — a row that is typed opens\n\
             for typing, a row that is chosen turns to its next choice — turn the\n\
             wheel over a row to step it, and click Export or Cancel.\n\
             :export <file.svg> skips the dialog and writes the format the extension\n\
             names: on paper, final.\n\
             \n\
             COLLATE puts the sheets of a pdf in one file, a page to a sheet, in\n\
             the order they are numbered. Set FORMAT to pdf, then:\n\
             \n\
             >  no          one file a sheet\n\
             >  sheets      one pdf a diagram: a tab's layers under the FILE's own\n\
             >              name; in a portfolio, each diagram file's sheets\n\
             >  evidence    a portfolio only: every sheet in one pdf\n\
             \n\
             >  light       black line on white paper\n\
             >  dark        light line on a dark ground\n\
             >  blueprint   white line on blue\n\
             \n\
             The formats xml (a draw.io file, to edit on), md and json write the\n\
             layer on screen, in one file, with no sheet.\n\
             \n\
             # While a picture is written\n\
             \n\
             :export, :portfolio, :render, V, gV and the planes exporter write in\n\
             the background. Keep working: what is written is the diagram as it\n\
             was when you started the export.\n\
             \n\
             The right-hand end of the footer shows what is being written, the\n\
             sheet it is on where there are several, and the seconds so far:\n\
             \n\
             >  exporting claims.png — sheet 2 of 3 · 4 s\n\
             \n\
             When the last file is written the status line says what was written\n\
             and where. One picture is written at a time: start the next when the\n\
             first is done. Quit while one is being written and shapes closes\n\
             when the file is complete.\n\
             \n\
             # :portfolio — a folder of diagrams\n\
             \n\
             A folder of diagrams is a portfolio. :portfolio exports every sheet of\n\
             every diagram under it — the folders in it included — into a new\n\
             folder named after it.\n\
             \n\
             >  :portfolio            the folder of the file on screen\n\
             >  :portfolio <folder>   a folder, by its path or its name in the workbench\n\
             >  E                     in the workbench: the folder the cursor is in\n\
             \n\
             The export dialog opens with FOLDER where FILE is: the folder to make\n\
             the portfolio's folder in. Blank is ~/shapes, so a portfolio of audit\n\
             is written to ~/shapes/audit. The other rows are the export's.\n\
             When it is written, that folder opens in the system's file browser.\n\
             \n\
             Each sheet is numbered as evidence. Its title block shows PORTFOLIO,\n\
             the folder's name, and EVIDENCE, 3 of 12; its file is named\n\
             03-<diagram>-<layer>. The order is the workbench's: a folder's own\n\
             diagrams by name, then the folders in it; within a diagram, the top\n\
             layer first.\n\
             \n\
             As a pdf, COLLATE set to sheets writes one file a diagram, named\n\
             03-<diagram>.pdf after its first sheet; evidence writes the whole\n\
             portfolio as <folder>.pdf.\n\
             \n\
             The diagrams are read from disk: save first (:wall). A diagram with\n\
             nothing drawn has no sheet. A file that does not open is named in the\n\
             status line and left out. Files already in the folder stay.\n\
             \n\
             # :portfolioreview — the review of a portfolio\n\
             \n\
             A folder has a review of its portfolio: of every diagram under it,\n\
             the folders in it included. It is a review as a tab's is — one\n\
             reviewer, one decision, a summary, findings, recommendations and\n\
             the reviews before it — and is kept in the folder, in the file\n\
             portfolio.review. The file moves with its folder and is not a row.\n\
             \n\
             >  :portfolioreview (:prv)     the folder of the file on screen\n\
             >  :portfolioreview <folder>   a folder, by its path or its name in\n\
             >                              the workbench\n\
             >  R                           in the workbench: the folder the\n\
             >                              cursor is in\n\
             \n\
             The dialog has the review's rows and keys. Its title names the\n\
             folder and counts the diagrams under it by their own reviews. The\n\
             review is written to portfolio.review when the dialog closes: esc,\n\
             Done or s. It is not part of a diagram's file: :w does not write it\n\
             and u does not undo it.\n\
             \n\
             >  REVIEW SHEET   on or off. On, :portfolio writes the review as the\n\
             >                 last sheet of the portfolio.\n\
             >  N              New review: file this review in the history and\n\
             >                 begin the next.\n\
             \n\
             Each time a decision is entered or changed, the SHA-256 digest of\n\
             every diagram under the folder is saved with it, as the diagrams\n\
             are on disk: save first (:wall). A diagram's digest is of the shapes\n\
             and lines of all its tabs.\n\
             \n\
             The folder's row in the workbench ends in the review's mark, before\n\
             the count: ✓ approved, ✗ not approved, ✎ in progress. A decision of\n\
             NOT APPROVED changes nothing else: the diagrams stay in the\n\
             workbench's shapes and in :portfolio. A diagram is left out by its\n\
             own review.\n\
             \n\
             The sheet is the review sheet, of diagrams: DIAGRAMS says unchanged\n\
             since the review, or CHANGED SINCE THE REVIEW with how many diagrams\n\
             have changed, been added and been removed. Under the recommendations\n\
             DIAGRAMS lists each diagram by its path: its own review, and whether\n\
             it has changed since this review. The sheet has the last evidence\n\
             number; its file is named <n>-<folder>-portfolio-review. In a pdf\n\
             collated as evidence it is the last page. A folder's review is\n\
             exported with that folder, not with the folder above it.\n\
             \n\
             shapes --check <folder> lists what the review does not hold to: see\n\
             |portfolio-review-rules|.\n\
             \n\
             :render <out.png> writes the terminal's own picture of the layer on\n\
             screen — its cells, dark — on the same sheet.\n\
             \n\
             # where a picture is saved\n\
             \n\
             The export dialog's file and the planes exporter's folder start in\n\
             ~/shapes/<workbench>, the workbench being named by its folder; with no\n\
             workbench, in ~/shapes. The folder is made when the first picture is\n\
             written there. Type another path in the dialog, or pick another folder in\n\
             the planes exporter, to save somewhere else. A path typed after :export or\n\
             :render is used as typed.\n"
                .to_string(),
        ),
        page(
            "upgrade",
            "*upgrade*  a newer release\n\
             \n\
             >  :upgrade          quit and install the newest release\n\
             >  :upgrade!         the same, without asking about unsaved work\n\
             >  :updates          say whether a newer release is asked for\n\
             >  :updates off      do not ask; :updates on asks again\n\
             >  :updates check    ask once, now\n\
             >  shapes --upgrade  from the shell: install the newest release and exit\n\
             \n\
             At startup, and every six hours while it runs, shapes asks what the\n\
             newest release is — once a day at most across starts. A newer one is\n\
             said on the status line and after the version in :about, and while it\n\
             is newer the menu bar ends in a button, ↑ Upgrade to the version:\n\
             click it for :upgrade. Nothing is said when there is none, or no\n\
             network. The request is one page\n\
             fetched with curl; it sends nothing about you or your diagrams.\n\
             \n\
             :upgrade quits and then installs the release, in the terminal:\n\
             \n\
             >  installed with brew           brew update, then brew upgrade\n\
             >  installed with the installer  shapes-update, beside the program\n\
             >  installed any other way       nothing is run: the status line\n\
             >                                names the version and where to get it\n\
             \n\
             With unsaved work a dialog asks first, as :q does — |questions|.\n\
             When the upgrade ends, the new version starts in the same terminal,\n\
             with what the quit left open. On Windows, start shapes again once\n\
             the updater has finished. If no newer release is\n\
             known, :upgrade asks for one and says what it found; type it again\n\
             to install.\n\
             \n\
             Where the installer put no shapes-update beside the program, run the\n\
             installer once more; :upgrade installs every release after that.\n\
             \n\
             To ask nothing on a machine, set SHAPES_NO_UPDATE_CHECK in its\n\
             environment; :updates off does the same for one config file, as\n\
             \"check_updates\": false. :upgrade and :updates check still ask.\n"
                .to_string(),
        ),
        page(
            "files",
            "*files*  saving, opening, exporting\n\
             \n\
             >  :w [path]         save — to the file opened, or the path given (or, on a\n\
             >                    tab the |workbench| opened, straight back to its file)\n\
             >  :o <path>         open\n\
             >  :n                start an empty diagram\n\
             >  :q                quit. With unsaved work a dialog asks — |questions|:\n\
             >                    s saves every open diagram and quits, y quits\n\
             >                    without saving, n keeps working. :q! does not ask\n\
             >  :recover          list the drafts of unsaved work — |drafts|\n\
             >  :wa               save every open diagram, each to its own file\n\
             >  :wqa              the same, and then quit (:qwa and :xa too)\n\
             >  ZZ  ZQ            :wq and :q!, as vim chords\n\
             >  :export           the export dialog — png, svg, pdf, xml (draw.io), html\n\
             >  :export <file>    the format the extension names, at the defaults\n\
             >  :import x.drawio  a draw.io file, as a new workspace of one tab (below)\n\
             >  :import x.json    a Foundry ontology export: nothing drawn, :tree to pick\n\
             >  :import           a folder to find the file in\n\
             >  V                 preview: the tab as a PNG, opened at once\n\
             >  :workbench <dir>  a folder of diagrams, docked on the left — |workbench|\n\
             \n\
             The file holds every tab (see |tabs|). It is JSON, pretty-printed, and names kinds by their slug —\n\
             \"kind\": \"object_type\" — so it diffs and can be edited by hand. A file\n\
             that names an element that is not there is refused whole: none of it is\n\
             opened.\n\
             \n\
             Unsaved work is a COMPARISON against what was last saved: undo\n\
             back to the saved state and the diagram is clean again. It is kept\n\
             file by file: :w saves the file of the tab on screen and leaves the\n\
             other open files as they were. :wa saves every open file.\n\
             \n\
             # Saving into a workbench\n\
             \n\
             A save into a |workbench| writes the file at once: the status line\n\
             says saved, and you can keep working. The workbench's folder is then\n\
             read again and its registry updated in the background. Until that is\n\
             done the right-hand end of the footer shows a turning mark and the\n\
             seconds so far:\n\
             \n\
             >  updating the registry · 2 s\n\
             \n\
             The workbench's shapes, :registry and the problems list show what\n\
             was saved once the mark is gone. Quit while it is there and shapes\n\
             closes when the registry is written.\n\
             \n\
             # questions\n\
             \n\
             *questions*  the dialog before a quit, a close or a delete\n\
             \n\
             Before a quit, a close or a delete, a dialog asks. The question is\n\
             under the title, and each answer is a button along the bottom with\n\
             its letter in front: s Save, y Don't save, n Cancel. The button enter\n\
             gives is the lit one.\n\
             \n\
             >  the letter        that answer\n\
             >  h l  tab          walk the buttons; j k and the arrows too\n\
             >  enter             the button that is lit\n\
             >  click             on a button: that answer\n\
             >  n  esc  q         do nothing — a click off the dialog too\n\
             \n\
             Any other key leaves the question up.\n\
             \n\
             A question about several files lists them, a box to each, all checked\n\
             when it opens:\n\
             \n\
             >  j k               move along the list\n\
             >  space             check the row, or uncheck it\n\
             >  a                 check every row; with every row checked, uncheck all\n\
             >  click             on a box: check or uncheck. On a row: stand on it;\n\
             >                    a double click checks or unchecks\n\
             >  wheel             scroll the list\n\
             >  h l  tab          walk the buttons\n\
             \n\
             The answers:\n\
             \n\
             >  :q :n :o :import :tabonly over unsaved work\n\
             >                    lists the files with unsaved changes\n\
             >                    s  save the checked files, then go on; the files\n\
             >                       not checked lose their changes\n\
             >                    y  go on without saving any\n\
             >  closing a tab over unsaved work\n\
             >                    s  save and close     y  close without saving\n\
             >  d on a shape or a picked set\n\
             >                    y  delete — u puts it back\n\
             >  d on a |workbench| row\n\
             >                    y  delete from disk\n\
             >  drafts found at the start\n\
             >                    lists the drafts, one to a file\n\
             >                    r  restore the checked     d  delete the checked,\n\
             >                    asked once more            n  keep them all\n\
             \n\
             The dialog opens on s where saving is an answer, on n where the delete is\n\
             from disk, and on y for a shape.\n\
             \n\
             # drafts *drafts*\n\
             \n\
             A draft is a copy of one file's tabs, kept while that file has unsaved\n\
             changes. It is written two seconds after the last change, and every\n\
             thirty seconds while changes keep coming. Tabs with no file yet have a\n\
             draft of their own. Drafts are kept in the drafts folder beside the\n\
             config file, not in a |workbench|. A draft never changes a diagram's\n\
             file: :w does that.\n\
             \n\
             >  :w                removes the draft of the file it saves\n\
             >  :wa, :q, :wq      remove every draft\n\
             >  u                 back to the saved state: the file's draft is removed\n\
             \n\
             When shapes ends without a quit — a crash, a closed terminal, a lost\n\
             connection — the drafts stay. The next start lists them in a dialog\n\
             (|questions|), one row to a file, all checked:\n\
             \n\
             >  space             check or uncheck a row; a click on its box too\n\
             >  r                 restore the checked: each file's tabs come back as\n\
             >                    unsaved work, in place of that file's tabs if it is\n\
             >                    open. Other open tabs stay. :w saves\n\
             >  d                 delete the checked drafts; asks once more, y deletes\n\
             >  n  esc            keep them all for later — :recover lists them again\n\
             \n\
             A draft that is not checked is kept. The first restore also opens the\n\
             other files that session had open, as they are on disk.\n\
             \n\
             A row says when its file changed on disk after the draft was written:\n\
             :w on the restored tab replaces what is in that file. A draft is not\n\
             restored over a file that is open with unsaved changes: save or close\n\
             that file, then :recover.\n\
             \n\
             # import *import*\n\
             \n\
             :import <file.drawio> reads a draw.io (diagrams.net) file into a workspace of\n\
             one tab, named after the file. It is told by what the file holds, not by\n\
             its name. The message says what was left out:\n\
             \n\
             >  a file this app exported   every shape and line comes back as the kind it\n\
             >                             was, on the layer it was drawn on\n\
             >  anyone else's file         plain shapes, by their outline — a shape it does\n\
             >                             not know is a box — on a freeform tab\n\
             >  anyone else's line         a plain |link| wearing the line and the ends it\n\
             >                             was drawn with, never one of the layers' kinds\n\
             >  a line with a loose end    left out, and counted in the message\n\
             >  a shape inside a group     left out: only what sits on the page comes in\n\
             \n\
             Colours and fills are not recovered. The workspace has no file of its own\n\
             until :w <path> gives it one; :import! skips the question about unsaved\n\
             work. Run :lint afterward to see what the rules make of what came in.\n\
             \n\
             With no path, :import opens a BROWSER on the working directory, the one\n\
             the start dialog opens files from: j/k pick, enter or l goes into a\n\
             folder, h or backspace comes up, enter on a file imports it, esc leaves.\n\
             What an import can read is listed first.\n\
             \n\
             A FOUNDRY ONTOLOGY EXPORT — the JSON a Foundry stack itself writes:\n\
             object types, interfaces, action types and link types, in type groups —\n\
             is told by what it holds too. This import draws nothing and replaces\n\
             nothing: what\n\
             is open stays open, the export is kept, and |tree| opens to pick from.\n\
             Picking an object type or an action starts a fresh architecture tab, on\n\
             the ontology layer, holding only that; from there e (|expand|) lists\n\
             what it is connected to that is not drawn yet — a link to another\n\
             object type, an action that creates, modifies or deletes it, a function\n\
             an action calls, an interface it implements, the storage that embodies\n\
             it — and adds the one picked, or all.\n\
             \n\
             This import needs a |workbench| open first, and is refused without\n\
             one. A copy of the export is kept\n\
             as foundry.ontology in the workbench's folder and read back whenever the\n\
             workbench is opened: the tree, e and :lint work in later sessions\n\
             with nothing imported again, and for everyone who shares the folder.\n\
             What it defines goes into the workbench's shapes at once, nothing\n\
             drawn.\n\
             \n\
             A shape placed from an export carries its RID — the id the resource has\n\
             in Foundry — and the RID is saved with the shape. A shape is matched to\n\
             an export by its RID only, never by its name or its API name. A shape\n\
             drawn by hand\n\
             has none, and is given one in the properties dialog (rid).\n\
             \n\
             Importing a NEWER export of the same ontology is how a workbench is\n\
             brought up to date. It says what changed, asks about each type that is\n\
             drawn differently from what Foundry now says — |conflicts| — and leaves\n\
             what Foundry no longer defines drawn and marked: the header's ⚠ counts\n\
             it and :lint goes to it.\n\
             \n\
             >  shapes --check <file>    lint a file and exit\n\
             >  shapes --check <folder>  lint every diagram of that workbench, list\n\
             >                           a shape two of them draw in different boxes\n\
             >                           of a kind (|position|) and a shape drawn\n\
             >                           differently from the |registry|; exits 1 if\n\
             >                           anything is listed, 0 if nothing is\n\
             >  shapes --check <file> --workbench <folder>\n\
             >                           lint the file, and list the shapes of it that\n\
             >                           another diagram of that workbench draws in a\n\
             >                           different box, or that the registry says\n\
             >                           otherwise of\n\
             >  shapes --check ... --json   the same as JSON\n\
             \n\
             --check <folder> prints each file's findings under the file's name. A\n\
             finding there is put right in that file. After an empty line, between\n\
             diagrams of <folder> lists each shape two diagrams draw in different\n\
             boxes: the shape, then a line for each box with its file, its tab where\n\
             the file has several, and its layer. A finding there is put right in one\n\
             of the files it names. A file that draws such a shape has a line between\n\
             diagrams under its own name, with the shape's name. The last line counts\n\
             the files with findings and the shapes between diagrams.\n\
             \n\
             After that, registry of <folder> lists each shape some diagram draws\n\
             differently from the |registry|: the shape and its kind with the files,\n\
             then a line for each file with what differs in it. A finding there is\n\
             put right in the app: :registry, then u. The last line counts these\n\
             shapes where there are any. With --json they are under registry.\n\
             \n\
             --check <file> compares the file with no other. Add --workbench <folder>\n\
             to list what the other diagrams of its workbench contradict in it.\n\
             \n\
             In a workbench that has |standards|, a layer's lines end with each\n\
             thing a standard asks of a shape and the shape does not have:\n\
             standard <id>: <shape> says no <fact>. A line a finding of the review\n\
             has accepted is still listed, with who accepted it and until when on\n\
             the line under it, and does not make the file unclean. standards of\n\
             <folder> lists what is wrong with the catalogue itself.\n\
             \n\
             Under a tab's lines, review: lists what the tab's review does not\n\
             hold to (|review-rules|), a line each. A review with no decision and\n\
             every finding weighed has a line that names the decision its findings\n\
             are those of. A tab with no review has no such line.\n\
             \n\
             --check <folder> then lists, under portfolio review of <folder>:,\n\
             what each folder's review of its portfolio does not hold to\n\
             (|portfolio-review-rules|) — the folder checked is named . and a\n\
             folder in it by its path. The last line counts the reviews with\n\
             anything listed.\n\
             \n\
             In the JSON, files is a list of file, clean, error, findings, reviews and\n\
             between_diagrams (the names of its shapes listed for the workbench). A\n\
             finding has scope file, tab, layer, kind (relation, element, position,\n\
             reference, schema or standard), check (the check's name: |standards|\n\
             lists them) and says. One a standard of the workbench asks has cites,\n\
             the entry's id, and weight, what a finding of it starts at. One of the\n\
             app's own checks has keeps, the entries that check shows. One a finding\n\
             of the review has accepted has accepted: by, until and why. standards\n\
             at the top has revision, entries and problems.\n\
             One of a review has scope review, no\n\
             layer, and the rule's name as its kind. reviews lists each tab's review\n\
             that is begun: tab, decision and findings_support. between_diagrams at the top has scope\n\
             workbench, shape, says (the line as it is printed), places (box, file,\n\
             tab, layer) and why; it is null for a file checked with no workbench.\n\
             portfolio_reviews lists each folder's review that is begun: folder,\n\
             clean, error, decision, findings_support and findings, each with scope\n\
             portfolio, the rule's name as its kind, and says.\n\
             >  shapes --standards <folder>  the workbench's principles and standards, as JSON\n\
             >  shapes --ontology        the whole ontology, as JSON\n\
             >  shapes --version         the version\n"
                .to_string(),
        ),
        page(
            "workbench",
            "*workbench*  a folder of diagrams, kept as it is on disk\n\
             \n\
             The Architecture Workbench is a folder of diagram files. :workbench <path>\n\
             — or a folder typed on the start dialog's workbench side; a path may start\n\
             from ~ in either —\n\
             makes the folder if it is not there yet, remembers it, and docks a live tree\n\
             of it down the LEFT. The folder is read again after every change you\n\
             make, and every two seconds for changes made outside shapes — a file a\n\
             teammate saved, renamed or deleted, a folder added. The rows and the\n\
             shapes e offers follow; the cursor stays on its row. A diagram already\n\
             open in a tab is not reloaded: close the tab and open the row again.\n\
             A folder's row ends in / — Billing/ — and an empty one is listed too.\n\
             At its right-hand end is how many diagrams are under it, in it and in\n\
             the folders of the portfolio below it. A page is not counted, and\n\
             neither is a diagram a review did not approve. Before the count is the\n\
             mark of the folder's own review, where one is begun (R).\n\
             A .json file is a row, and so is a markdown file (.md) — enter on\n\
             one opens it to read: |markdown|. Anything else is not listed. :workbench\n\
             on a file is refused: name the folder. shapes <folder> at the shell is\n\
             the same: the app starts in that workbench, the panel showing.\n\
             \n\
             Bare :workbench — or W or space w, from the diagram, or a click on the workbench\n\
             button at the left of the header; :wb is the short name — shows or\n\
             hides the panel. A session has one workbench: closing the panel only hides\n\
             it, so the next W comes straight back to the same folder, and to the same\n\
             place in it — the cursor, the folders open and any / search where they\n\
             were. Only a session that has not opened one yet is offered every folder\n\
             opened before, most recent first, to pick from.\n\
             The start dialog (see |intro|) offers that\n\
             same list as its third choice, to open straight into one.\n\
             \n\
             # the portfolio\n\
             \n\
             The PORTFOLIO is the folders of the workbench that hold its diagrams.\n\
             The panel lists those and no others. The shapes under them, and what\n\
             E and :portfolio export, are read from the same folders.\n\
             \n\
             >  v              list the diagrams as files, or file them by review\n\
             >  .              show the folders that are not in the portfolio, or hide\n\
             >                 them again. Shown, each is dim and ends: not in portfolio\n\
             >  +              on a folder: add it — with the folders above it and\n\
             >                 the folders in it\n\
             >  -              on a folder: take it out, with the folders in it. The\n\
             >                 folder and its files stay on disk\n\
             \n\
             Until a folder is added or taken out, every folder is in the portfolio\n\
             except one whose name starts with a dot (.git, .claude) and the\n\
             folders in it. The first + or - writes the list to portfolio.folders\n\
             in the workbench, one folder a line. After that a folder is in the\n\
             portfolio when it is on the list: a folder made with N in a listed\n\
             folder is added, a folder renamed or moved here keeps its place, and\n\
             a folder made outside shapes is not in it until you press + on it.\n\
             Everyone who opens the workbench reads the same list.\n\
             \n\
             # named workbenches\n\
             \n\
             A workbench has a name. The first is HOME: it opens at startup when\n\
             nothing is named. Add any others you work in — your own folder, a\n\
             reference architecture — in :preferences.\n\
             \n\
             >  :home        switch to the home workbench (Home, on the Workbench menu)\n\
             >  :switch <name>\n\
             >               switch to the workbench of that name\n\
             >  gw           list the workbenches, home first, ● on the one you are in:\n\
             >               j k or the arrows choose, enter switches, esc closes. The\n\
             >               list opens on the workbench you were last in, so gw then\n\
             >               enter goes back. On the diagram and in this panel; :switch\n\
             >               with no name is the same list (Switch, on the Workbench menu)\n\
             >  ▾ name       the button at the diagram's top right corner, named for the\n\
             >               workbench you are in: click it for the same list, and click\n\
             >               a row to switch. Shown when two or more are set\n\
             >  E            EXPORT the folder the cursor is in as a portfolio — see |render|\n\
             >  R            REVIEW the portfolio of the folder the cursor is in: every\n\
             >               diagram under it — see |render|\n\
             >  U            MOVE the row to another workbench: a list of the other\n\
             >               named workbenches opens — choose one, then answer Move\n\
             >               (y) in the dialog. The diagram, or the folder and all in\n\
             >               it, goes to the same folder under that workbench and\n\
             >               leaves this one. A tab open on it stays open. Refused\n\
             >               where that workbench has one of that name: a move never\n\
             >               writes over a file. Move to workbench on the row's\n\
             >               right-click menu opens the same list\n\
             >  :moveto <name>\n\
             >               the same, with the workbench named: asked first\n\
             \n\
             The tab row shows the tabs of the workbench you are in. Switching\n\
             workbench hides the tabs of the one you leave and shows the tabs of\n\
             the one you come to, with the tab that was in front there in front.\n\
             A hidden tab stays open: its unsaved work and its undo are kept, :wall\n\
             saves it, and a quit asks about it. The tabs are numbered within the\n\
             workbench; gt, gT, :tab N, :tabs and :tabonly work on those shown. A tab\n\
             with no workbench file is shown in every workbench. A diagram moved to\n\
             another workbench takes its tab with it.\n\
             \n\
             The panel's title says the name of the workbench it is on. Switching\n\
             brings back whatever was left open in the one switched to, as opening a\n\
             workbench does. A workbench whose folder is not there — a drive not\n\
             mounted — is not switched to, and its folder is not made.\n\
             \n\
             :preferences (Preferences on the File menu) lists the workbenches, a row\n\
             each: its name and its folder. The first row is home.\n\
             \n\
             >  type         the name, or the folder — ~ is your home folder; a folder\n\
             >               not there is made when you save. A folder under your\n\
             >               home folder is shown with ~\n\
             >  tab          the next field; shift+tab the one before\n\
             >  ↑ ↓          the row above or below\n\
             \n\
             As a folder is typed, the folders that start with what is typed are\n\
             listed under the field:\n\
             \n\
             >  tab ↓        the next folder listed; shift+tab or ↑ the one before\n\
             >  enter        take the folder the cursor is on: it becomes the path,\n\
             >               and the folders in it are listed. With none chosen,\n\
             >               enter saves\n\
             >  click        take that folder\n\
             >  esc          close the list\n\
             \n\
             >  ctrl+n       ADD a row (the Add button)\n\
             >  ctrl+d       REMOVE the row the cursor is on from the list (Remove).\n\
             >               Its folder and its diagrams stay on disk\n\
             >  ctrl+t       make the row the cursor is on the first: SET AS HOME\n\
             >  enter        save (the Save button)\n\
             >  esc          close, and leave them as they were\n\
             \n\
             A name is one word of at most 16 characters, and no two are the same.\n\
             Only the first row may be named home. Choose a different folder for\n\
             each, none inside another. Nothing is kept until you save.\n\
             \n\
             Home must be set. A run that finds it missing — not set yet, or its\n\
             folder not there — opens on this dialog, with two rows to start from,\n\
             home and personal: change them or press enter. There esc twice quits.\n\
             A file or a folder named on the command line is still what opens, and\n\
             nothing is asked. :workbench <folder> opens a folder that has no name.\n\
             \n\
             The config file keeps them under named: each a name and a path, home\n\
             first. A config file with home_workbench and personal_workbench is read\n\
             as two workbenches named home and personal.\n\
             \n\
             HOME_WORKBENCH in the environment is the home workbench's folder, and\n\
             PERSONAL_WORKBENCH the folder of the workbench named personal — added,\n\
             where none has that name. Each comes before the config file's: export\n\
             one in a shell, a launcher or a container and that is the folder used —\n\
             the dialog says so while it is set. Empty is the same as unset.\n\
             \n\
             \n\
             # a row is a file\n\
             \n\
             One row is one file — this app's own, exactly what :w writes — so a row can\n\
             hold several |tabs|, and every layer of each. Enter on it adds every tab in\n\
             it to the ones already open, lands on the one that was showing when it was\n\
             saved, and closes the panel. An architecture tab opens on the layer with\n\
             the most shapes — of layers with as many, the one it was saved on, else\n\
             the topmost; :open does the same. Nothing you had open is replaced,\n\
             and nothing is asked about unsaved work. (The\n\
             empty tab a session starts with gives way to the first thing opened.) A\n\
             file of one tab is named after the file. Enter on a file that is already\n\
             open turns to it rather than opening it twice.\n\
             \n\
             Every tab opened this way remembers its file, so a bare :w on it saves\n\
             straight back there, no path to type — and takes the other tabs that came\n\
             out of that file with it, not only the one you are looking at. :w <path>\n\
             is still the whole session, to the path given.\n\
             \n\
             n makes a new diagram: it opens the dialog ^t opens — type a name, select a\n\
             kind, press enter. The diagram opens the same way — the panel closed, the\n\
             tab in front.\n\
             \n\
             >  j / k          move the selection (it comes round at either end)\n\
             >                 — the list moves only when the selection walks off an\n\
             >                 edge; a click on a row in view leaves every row where it is\n\
             >  ^d / ^u        a screen down / up (it stops at either end)\n\
             >  enter          on a diagram, open it as tabs — as the preview (below);\n\
             >                 on a folder, fold or unfold; on a shape, a fresh tab\n\
             >                 holding only it (below)\n\
             >  O              on a diagram, open it in a new tab: kept, not the preview\n\
             >  i              on a shape, put it in the tab already open instead —\n\
             >                 with the lines it has to what is already drawn there\n\
             >  o              on a shape, list the diagrams that draw it under its row,\n\
             >                 or hide them; enter on one opens it at the shape\n\
             >  → / ←          unfold / fold a folder, a group of the shapes, or the  \n\
             >                 actions under an object type\n\
             >  n / N          a new diagram (its name and kind are asked) / a new folder\n\
             >                 — in the folder under the cursor, or beside the diagram\n\
             >                 under it\n\
             >  F              the same as n, with |frame| selected\n\
             >  S              the same as n, with |summary| selected\n\
             >  r              rename the row under the cursor\n\
             >  m              take hold of the row under the cursor, to move it\n\
             >  p              put what m took into the folder under the cursor now\n\
             >                 (esc, with something in hand, lets go of it instead)\n\
             >  d              delete — from disk, a folder with all that is in it. A\n\
             >                 dialog asks first and opens on keeping it: y deletes\n\
             >  /              search: narrow the tree by name (below)\n\
             >  g/             grep: search what is drawn inside every diagram (below)\n\
             >  ^p             find a diagram or a page by its path (below)\n\
             >  :              the command line, the panel hidden\n\
             >  esc / q / W    hide the panel (esc first lets go of a row in hand, then\n\
             >                 of the rows picked, then clears a search)\n\
             >  D              on a diagram: mark it deprecated, or take the mark off —\n\
             >                 it stays and still opens, its row struck through\n\
             >  X              on a diagram: mark it experimental, or take the mark off —\n\
             >                 its row ends in ~ experimental; see |summary|\n\
             >  click          on a diagram or a shape: stand on it, and no more. A\n\
             >                 double click brings it in — a diagram is opened as the\n\
             >                 preview; a shape is put in the diagram that is open, as\n\
             >                 i does, joined to what it belongs with there. Ctrl+click\n\
             >                 or ctrl+double click opens a diagram in a new tab, kept,\n\
             >                 and a shape in a tab of its own, as enter does. A folder\n\
             >                 or a group folds on the click. A double click on a\n\
             >                 diagram listed under a shape opens it at the shape\n\
             >  drag           a diagram's, a page's or a folder's row onto a folder\n\
             >                 moves it there (onto a diagram: into that one's folder;\n\
             >                 below the rows: into the workbench's own). Let go off\n\
             >                 the panel, it stays put\n\
             >  shift+click    on a diagram, a page or a folder: pick it, or put it\n\
             >                 back. Hold shift and drag down the rows to pick each\n\
             >                 one passed. The panel's last line says how many are\n\
             >                 picked. Drag one picked row onto a folder to move them\n\
             >                 all; they stay picked where they went. A click on a row\n\
             >                 that is not picked, a click beside the panel, or esc\n\
             >                 lets them go\n\
             >  right click    a menu for the row: on a diagram open, rename, move,\n\
             >                 deprecate, delete, and new here; on a folder new, rename,\n\
             >                 move, delete; on a shape open, put in this diagram, or\n\
             >                 list its diagrams\n\
             >  P              pin the panel, or let it go — as the circle at the end of\n\
             >                 its title does (below)\n\
             >  drag the edge  the panel's right edge, under its title: drag it left or\n\
             >                 right to set the panel's width. The edge is tinted while\n\
             >                 the pointer is on it. The width is saved to the config\n\
             >                 file when the mouse lets go.\n\
             \n\
             # preview\n\
             \n\
             A diagram opened from the panel — a click, enter, ^p, a shape's diagram, a\n\
             problem's file — opens as the preview: its tab's name is in italics. The\n\
             next diagram opened the same way takes its place, so looking through a\n\
             folder leaves one tab open. The preview is kept, and the next one opens\n\
             beside it, once you change it, open it with O or with ctrl held on the\n\
             click, or double click its name in the header.\n\
             \n\
             # pinned, or not\n\
             \n\
             Not pinned, the panel is raised to fetch something and goes when it has.\n\
             It lies over the diagram, which stays where it was:\n\
             opening a diagram or a shape from it hides it, and so does a click on the\n\
             diagram beside it. While it is up the palette is drawn at its right edge.\n\
             The palette, the button that switches workbench, the menu bar and a\n\
             tab's ✕ and menu are used with the panel left up; a kind dragged from\n\
             the palette onto the diagram hides the panel when it is placed, and a\n\
             click on another tab's name turns to that tab and hides the panel. Pinned, it takes a column of its own and the diagram\n\
             moves over to make room; it stays up beside the diagram, and the diagram\n\
             is used as if it were not there — clicked, dragged, its layers turned to,\n\
             its tabs changed. A click beside the panel hands the keys to the diagram\n\
             as well; a click on the panel takes them back, and the panel's last line\n\
             says which has them. Opening something from a pinned panel leaves it up,\n\
             with the keys on what was opened. W hides it either way; space w, with\n\
             the keys on the diagram, goes back to the panel instead.\n\
             \n\
             A click on a row selects it, a double click opens it, and the wheel\n\
             scrolls the rows.\n\
             \n\
             Pinned, the panel keeps its column: on a narrow terminal the diagram gets\n\
             what is left. While the panel has the keys, the letters above are its\n\
             commands and do not reach the diagram.\n\
             \n\
             # /, g/ and ^p — finding something in a big workbench\n\
             \n\
             Letters here are commands. / starts a search, and from then letters go\n\
             into it. Backspace edits it; enter keeps it, and the keys above\n\
             work again, on fewer rows; esc clears it. A search ignores what is folded —\n\
             every folder on the way to a match opens — so it reaches the whole tree and\n\
             not only what was already open. With a search kept, esc clears it before it\n\
             hides the panel: esc backs off one step at a time, as it does for a row in\n\
             hand. The shapes under the files are narrowed by the same search. A click\n\
             works while a search is being typed: on a row it keeps the search, as\n\
             enter does, and then is enter on that row — so a shape found is a shape\n\
             opened, and the wheel moves through what was found.\n\
             \n\
             g/ is a second search: not of a row's name, but of what is\n\
             DRAWN inside every diagram under the folder — a shape's label, its kind,\n\
             its API name, or the name of one of its properties. It opens\n\
             over the tree and does not narrow it. Type; ↑/↓ move. There is one row\n\
             for every diagram a match is drawn in — a shape in three files is three\n\
             rows. Enter\n\
             opens that file, closing the search and the panel under it, as enter on a\n\
             diagram's row does; esc backs out to the tree with nothing opened.\n\
             \n\
             ^p finds a file: every diagram and page of the portfolio, by its path\n\
             from the workbench's folder. Press it on the diagram or in the panel.\n\
             Nothing typed, every file is listed. Type part of a path: the letters in\n\
             order, anything between them — jdl finds Janus UI/07-janus-ui-delivery.json.\n\
             Words apart by a space must each be found: jan del. A capital asks for\n\
             case; with none, case is ignored. The best match is first: letters that\n\
             start a word of the path, letters in a run, and letters in the file's own\n\
             name come before the rest, and the letters matched are lit.\n\
             \n\
             >  type         narrow the list\n\
             >  ↑ / ↓        pick — ^n / ^p and ^j / ^k do the same\n\
             >  enter        open it: a diagram as tabs, a page in the markdown pane\n\
             >  click        open the row clicked; the wheel scrolls the list\n\
             >  esc          close the finder, nothing opened\n\
             \n\
             # shapes — every distinct thing, once\n\
             \n\
             The diagrams are listed one of two ways: as files, at first. v turns to\n\
             the other — View by review or View as files on the menu of any row\n\
             (right click) — and the choice is kept in the config file.\n\
             \n\
             >  as files    the folders and files, as they are on disk. A diagram's\n\
             >              row ends in its review: ✓ approved, ✗ not approved,\n\
             >              ✎ in progress, – no review.\n\
             >  by review   a section for each place a diagram is in being reviewed —\n\
             >              no review, in progress, approved, not approved — only\n\
             >              those some diagram is in, each heading with how many.\n\
             >              A file is named by its path from the workbench's folder.\n\
             >              The pages are in a section after them. enter on a heading\n\
             >              folds or unfolds it. No folders are shown.\n\
             \n\
             A file is not approved if the review of any of its tabs says so; else\n\
             in progress if one is begun and undecided; else approved if one is\n\
             approved, with conditions or without; else it has no review.\n\
             \n\
             As files, a diagram whose review came to NOT APPROVED is not among the\n\
             files. It is under them, in a section named not approved, folded to one\n\
             row with how many there are; enter or → unfolds it, and enter on a\n\
             diagram there opens it. Either way, nothing it draws is in the shapes\n\
             below, :portfolio does not\n\
             export it, and e and a frame's names do not offer what only it has. A\n\
             file is not approved while the review of any of its tabs says so; choose\n\
             another decision and save, and it is a file of the workbench again.\n\
             \n\
             Under that is a section, shapes, compiled when\n\
             the workbench is opened and whenever its folder is read again: every\n\
             diagram under it is read — every tab, and every layer of each — and every\n\
             shape in them is folded into one list, a row for each distinct thing,\n\
             grouped by layer and then by kind. Each heading ends in how many shapes\n\
             are under it: shapes has the total, a layer its layer's, a kind its\n\
             kind's, a type group its own. While a search is typed, the numbers are\n\
             of what it finds. Object types are filed further, under\n\
             the type groups of the workbench's Foundry export — one in two groups is\n\
             under both, and (ungrouped) is last, for one the export puts in no group\n\
             or that was drawn by hand. With no export there are no groups. An action\n\
             is under each object type it creates, modifies or deletes — as the export\n\
             says, or as a diagram draws it — and → / ← on the object type show and\n\
             fold them; only an action that manages nothing listed is left under\n\
             Action Type. Two shapes are the same row if they carry the same\n\
             RID; shapes with none, if they share an API name or, failing that, a\n\
             label — always within one kind, so an object type and an entity of the\n\
             same name are two. A RID is never matched to a name: a Customer drawn by\n\
             hand and the export's Customer are two rows until the first is given the\n\
             RID. A count in parentheses after a name says more than one diagram draws\n\
             it. o on a shape lists the files that draw it under its row, each\n\
             named from the workbench's folder down; o again hides them. Enter on\n\
             one opens the file as its own row does, and puts the cursor on the\n\
             shape, on the tab and the layer that draw it. Where two diagrams disagree about a\n\
             thing's properties, the one that has the most is taken, without asking.\n\
             (Only a Foundry import that says a thing differently from how it is drawn\n\
             asks — |conflicts|.)\n\
             \n\
             Enter on a shape starts a fresh tab holding only that one thing — an\n\
             architecture tab on the layer it belongs on, or a freeform one for a\n\
             plain shape — and closes the panel; e (|expand|) from there offers every\n\
             connection it has in ANY diagram under the folder: the lines it is\n\
             joined by, and what it refers to on the layer beneath or is referred to\n\
             from above. i puts it in the tab already open instead, on its own layer\n\
             of it, beside what you are drawing. n, N, r, m and d are refused here,\n\
             with the reason. To change a shape, open a diagram that draws it —\n\
             g/ finds them.\n\
             \n\
             # what is left open\n\
             \n\
             Whichever of the folder's diagrams are open as tabs when the app quits come\n\
             back the next time that folder is opened — by :workbench <path>, or from\n\
             the start dialog — on the tab that was in front, the footer saying how many\n\
             came back, the panel up over them. That happens once: showing the panel of the workbench you are\n\
             already in never repeats it, so a tab turned to since is not turned away\n\
             from by pressing W. Quitting with all of them closed is remembered too, and\n\
             then nothing comes back. The folders opened and what was left open in each\n\
             are kept in the config file, beside the theme.\n"
                .to_string(),
        ),
        page(
            "markdown",
            "*markdown*  a markdown file: read it, scroll it, edit it\n\
             \n\
             A markdown file (.md) in a folder of the |workbench| is a row, marked\n\
             md. Enter on the row opens it, and so does :markdown <file.md> (:md) —\n\
             a path from the workbench's folder, or a whole one.\n\
             \n\
             # the pane\n\
             \n\
             Pages open in a pane down the right of the diagram, a third of the\n\
             width. The diagram stays beside it and is worked on as usual. Each page\n\
             is a tab on the pane's top row: the file, a dot while it has changes to\n\
             save, and a ✕. The mode is at the end of the row.\n\
             \n\
             >  drag the pane's left edge   make it wider or narrower; the width is\n\
             >                              kept in the config file (markdown_share)\n\
             >  click a tab's name          turn to that page\n\
             >  click a tab's ✕             close that page; refused while it has\n\
             >                              changes to save\n\
             >  tab / shift+tab             the next page / the one before (not in INSERT)\n\
             >  the wheel, over the pane    scroll the page, whichever has the keys\n\
             \n\
             The keys go to the pane or to the diagram:\n\
             \n\
             >  click the pane, or gm       the keys to the page; the footer says so\n\
             >  click the diagram, or esc   the keys to the diagram; the page stays open\n\
             >                              (esc while READ)\n\
             >  :markdown                   the keys to the page, as gm\n\
             \n\
             :q on the command line does not quit while a page has changes to\n\
             save: the page says so. Save it with :w or close it with :q! there.\n\
             \n\
             # READ\n\
             \n\
             The page opens set to read: headings, lists, task boxes, quotes, code,\n\
             tables, bold, italic and links.\n\
             \n\
             >  j / k  ↓ / ↑     a line down / up\n\
             >  the wheel        three lines\n\
             >  ^d / ^u          half a page down / up\n\
             >  space, PgDn/PgUp a page\n\
             >  gg / G           the top / the end\n\
             >  i  e  enter      turn to its source, to edit\n\
             >  q                close the page\n\
             >  esc              the keys back to the diagram\n\
             \n\
             # NORMAL — move in the source\n\
             \n\
             i shows the file as it is typed, each line numbered, with a cursor.\n\
             \n\
             >  h j k l, arrows  a character, a line\n\
             >  w / b            the next word / the word before\n\
             >  option+→ / ←     the next word's start / this word's (or ctrl)\n\
             >  0  ^  $          the line's start, its first letter, its end\n\
             >  gg / G           the first line / the last\n\
             >  ^d / ^u, wheel   half a page; three lines\n\
             >  click            put the cursor there\n\
             >  i  a             INSERT before / after the cursor\n\
             >  I  A             INSERT at the line's start / end\n\
             >  o  O             a new line under / over, and INSERT\n\
             >  x                delete the character\n\
             >  dd  yy           delete / copy the line\n\
             >  p                put what was copied or deleted after the cursor —\n\
             >                   a line, under this one\n\
             >  v                VISUAL: mark from here\n\
             >  u                undo\n\
             >  esc              back to READ, the page set from what is typed\n\
             \n\
             # INSERT — type\n\
             \n\
             >  type             letters go in at the cursor\n\
             >  enter            a new line\n\
             >  backspace        delete back; at a line's start, join it to the one above\n\
             >  tab              four spaces\n\
             >  arrows           move\n\
             >  option+→ / ←     the next word's start / this word's (or ctrl)\n\
             >  esc              NORMAL\n\
             \n\
             # VISUAL — mark\n\
             \n\
             Move as in NORMAL: the text from where v was pressed to the cursor is\n\
             marked.\n\
             \n\
             >  y                copy it\n\
             >  d  x             delete it\n\
             >  esc  v           NORMAL\n\
             \n\
             # save and close\n\
             \n\
             Press : in READ or NORMAL, type the command, press enter.\n\
             \n\
             >  :w               save the file\n\
             >  :q               close; refused while there are changes to save\n\
             >  :wq  :x          save and close\n\
             >  :q!              close without saving\n\
             \n\
             :markdown on a file that is not there opens an empty page; :w makes\n\
             the file. What is typed is what is saved: nothing is reformatted.\n\
             r, m and d on the row in the workbench rename, move and delete the\n\
             file; it keeps its .md.\n"
                .to_string(),
        ),
        page(
            "tree",
            "*tree*  what a Foundry ontology export holds\n\
             \n\
             Nothing in a Foundry ontology export (see |files|) is drawn when it is\n\
             read. :tree lists it, to start a diagram from:\n\
             every object type and action the export defines,\n\
             one group for each of Foundry's own type groups — and (ungrouped) last,\n\
             for what belongs to none. It opens by itself after the import, and\n\
             :tree shows and hides it after that — in any later session too, since\n\
             the export is kept in the |workbench|.\n\
             \n\
             An object type holds its own ACTIONS — the ones that create, modify or\n\
             delete it — and its LINK TYPES, folded under it. On an object type,\n\
             enter picks it and → shows what is under it.\n\
             \n\
             >  type          search — every group and resource on the way to a match\n\
             >  ↑ / ↓         move the selection (the letters are the search's)\n\
             >  enter         on a group, fold or unfold; on an object type or an\n\
             >                action, start a fresh tab holding only it; on a link,\n\
             >                a fresh tab with both its ends and the line between\n\
             >  →  /  ←       unfold / fold a group, or an object type's own rows\n\
             >  :             the command line, the tree closed\n\
             >  esc           close, staying on the tab you were on\n\
             \n\
             The fresh tab is an architecture tab, on the ontology layer; it is named\n\
             after what was picked, and a tab standing empty gives way to it.\n\
             From there e (|expand|) grows it a connection at a time. A click on a\n\
             row is enter on it.\n\
             \n\
             The tree lists the export the\n\
             workbench keeps, whatever is opened, closed or started meanwhile, and\n\
             changes when a newer export is imported.\n"
                .to_string(),
        ),
        page(
            "registry",
            "*registry*  what the workbench says of each shape\n\
             \n\
             The registry is the |workbench|'s record of every shape its diagrams\n\
             draw, each once: its kind, its name, and what is said of it — its\n\
             properties, facts, tags, status, RID and API name. A shape on a diagram\n\
             is compared with the registry and with no other diagram. Where the two\n\
             differ, either the diagram is brought to the registry or the registry\n\
             is changed.\n\
             \n\
             >  :registry   list the registry: every shape, with what is recorded of\n\
             >              it and the files that draw it. A shape some diagram\n\
             >              draws differently is first in its layer, with the\n\
             >              files that differ\n\
             >  u           in that list: update the diagrams that draw the picked\n\
             >              shape, so each says what the registry says\n\
             >  U           the same for every shape listed\n\
             >  enter       open a diagram that draws the picked shape — one that\n\
             >              draws it differently, where one does\n\
             \n\
             u and U ask first. A diagram file that is not open is rewritten on\n\
             disk, and u in the diagram does not undo that; an open one is changed\n\
             in its tab, u undoes it there and :wall saves it. What only the\n\
             diagram says of the shape is removed from the diagram.\n\
             \n\
             To change what the registry says, open a diagram that draws the shape\n\
             as it is to be, press g! and on its row press p (Record this one) or\n\
             m (Merge both). See |editing| for the list and its buttons.\n\
             \n\
             WHAT IS KEPT\n\
             The registry is kept in the workbench's folder, in the folder\n\
             .registry: up to 256 files, each holding the shapes whose names fall\n\
             in it. The files hold what is said of each shape and nothing else:\n\
             which diagrams draw a shape, its lines and the boxes it is in are read\n\
             from the diagrams. Share the folder with the diagrams, and commit it\n\
             with them.\n\
             \n\
             Keep .registry and its files inside the workbench. Replace symbolic links\n\
             with the registry folder and its regular files.\n\
             A save writes only the files whose shapes changed. A workbench that\n\
             keeps the registry in one file, workbench.registry, is read as it is,\n\
             and the file is replaced by the folder the first time the registry is\n\
             written.\n\
             \n\
             The file is written the first time a diagram is saved into the\n\
             workbench, a file in it is made, moved or deleted, or :registry is\n\
             run, with every shape the diagrams then draw. Opening a workbench\n\
             does not write it. What is first written is what the diagrams say\n\
             put together: of two that differ, the one with the most properties,\n\
             then the one read first; a fact or a tag is the first diagram's to\n\
             say it.\n\
             \n\
             Once the file is there, saving a diagram (:w) adds each shape the\n\
             registry does not have. A shape that only one file draws is that\n\
             file's: the registry takes what the file says each time it is saved.\n\
             A shape that two or more files draw changes only by p or m. A shape no\n\
             diagram draws any more is taken out at the next save.\n\
             \n\
             A shape with a RID that the workbench's ontology export defines is the\n\
             export's: |conflicts| asks about it, and taking the import's changes\n\
             the registry as it changes the diagrams.\n\
             \n\
             A diagram a review did not approve adds nothing to the registry, and a\n\
             |frame| adds nothing: its shapes are copies.\n\
             \n\
             A file of the registry that does not read — a merge left in it — is\n\
             left as it is, and :registry names it. The shapes in that file are\n\
             judged as the diagrams draw them, p and m are refused on them, and\n\
             the rest of the registry stands. Put the file right, or delete it to\n\
             start its shapes from the diagrams.\n\
             \n\
             shapes --check <folder> lists the same shapes, under registry of\n\
             <folder> (|files|).\n"
                .to_string(),
        ),
        page(
            "conflicts",
            "*conflicts*  a newer export: what changed, and what is drawn differently\n\
             \n\
             Importing a Foundry ontology export (see |files|) into a |workbench|\n\
             that already keeps one is an update. Everything is compared by RID, so a\n\
             type renamed in Foundry is a type that changed, not one that went and\n\
             another that came.\n\
             \n\
             First, WHAT CHANGED since the export before: every type that is new (+),\n\
             that Foundry now says differently (~) and that is gone (-), by name, and\n\
             how many connections came and went. Enter goes on; esc stops there.\n\
             \n\
             Then THE TYPES DRAWN DIFFERENTLY, one at a time. Every diagram under the\n\
             workbench is read, open or not, and a shape that carries a type's RID\n\
             and is not as the export has it — its name, API name, plural, status,\n\
             visibility, aliases, description, or its rows by API name — is a conflict: a row the shape\n\
             lacks is +, one the export no longer has is -, anything said differently\n\
             is ~ with what it was and what it is.\n\
             \n\
             >  k / i          keep it as it is drawn / take the import's\n\
             >  K / I          the same, for every conflict still left\n\
             >  esc / q        stop — whatever is left is kept\n\
             \n\
             A conflict left unanswered is kept, and\n\
             the next import asks again. Taking brings every shape that is\n\
             that type up to date, wherever it is drawn. In a diagram that is open it\n\
             is an edit like any other: u undoes it and :w keeps it. A file that is\n\
             not open is rewritten on disk — the dialog says how many would be. Where\n\
             a shape is and how it looks are never touched, and neither is what the\n\
             export never says of a row: its description, its value type, a\n\
             uniqueness or a foreign key marked here.\n\
             \n\
             A type that is GONE is not a conflict: there is nothing to take. It\n\
             stays drawn, the header's ⚠ counts it, and :lint goes to it — delete it,\n\
             or keep it and mark it deprecated. A shape with no RID is never matched\n\
             to anything, and never changed by an import.\n"
                .to_string(),
        ),
    ];

    // layers
    let mut t = String::from("*layers*  the ontology: the kinds of shapes\n\n");
    t.push_str("An architecture diagram is looked at five ways, and each way is a layer: what\n\
                is stored, what it runs on, what it means, what the software does, and what\n\
                the organisation does. Each layer has a handful of kinds and its own kind\n\
                of line, and the layers never connect — a line joins two things on one\n\
                layer. What a thing on one layer has to do with a thing on another is a\n\
                reference. See |rules|.\n\
                \n\
                The last, |sketch|, is plain shapes: a box, a circle, a cylinder, a note.\n\
                They mean whatever their label says and the rules leave them alone. They\n\
                are what a freeform diagram is made of; on a layer of the architecture\n\
                only the note and the caption are offered.\n\n");
    for l in Layer::ALL {
        let _ = writeln!(t, "# |{}|  — {}", l.name(), l.tagline());
        for k in ShapeKind::ALL.iter().filter(|k| k.layer() == l) {
            let _ = writeln!(t, "  |{:<22}| {}", k.slug(), k.tagline());
        }
        t.push('\n');
    }
    pages.push(page("layers", t));

    for l in Layer::ALL {
        let mut t = format!("*{}*  {}\n\n", l.name(), l.tagline());
        for line in chrome::wrap(l.lines(), 76) {
            t.push_str(&line);
            t.push('\n');
        }
        t.push('\n');
        t.push_str("# kinds\n\n");
        for k in ShapeKind::ALL.iter().filter(|k| k.layer() == l) {
            let _ = writeln!(t, "|{:<22}| {:<10} {}", k.slug(), k.category().name().split(' ').next().unwrap_or(""), k.tagline());
        }
        t.push_str("\nSee |layers| for the others.\n");
        pages.push(page(l.name(), t));
    }

    // elements
    for k in ShapeKind::ALL {
        let mut t = format!("*{}*  {}\n\n", k.slug(), k.name());
        let _ = writeln!(t, "layer |{}| · {} · drawn as a {}\n", k.layer().name(), k.category().name(), k.shape().name());
        for l in chrome::wrap(k.summary(), 76) {
            t.push_str(&l);
            t.push('\n');
        }
        // What it carries, read from the table the sheet reads.
        if !k.facts().is_empty() {
            t.push_str("\n# what it carries — fields on the facts tab of its properties (c)\n\n");
            for f in k.facts() {
                let _ = writeln!(t, ">  {:<14} {} — {}", f.key, f.what, match (f.choices.is_empty(), f.workbench) {
                    (true, _) => f.example,
                    (false, None) => "one of:",
                    // The list is the workbench's to say; these are what it has with none.
                    (false, Some(_)) => "one of the workbench's list (|lists|), or:",
                });
                for l in chrome::wrap(&f.choices.join(", "), 58) {
                    let _ = writeln!(t, ">  {:<14} {l}", "");
                }
            }
        }
        t.push_str("\n# relations it can start\n\n");
        for r in RelationKind::ALL {
            if r == RelationKind::Link {
                continue;
            }
            let targets: Vec<&str> = ShapeKind::ALL.iter().filter(|d| ontology::allowed(r, k, **d).is_ok()).map(|d| d.slug()).collect();
            if !targets.is_empty() {
                let _ = writeln!(t, "|{}| → {}", r.name(), targets.join(", "));
            }
        }
        t.push_str("\n# relations it can receive\n\n");
        for r in RelationKind::ALL {
            if r == RelationKind::Link {
                continue;
            }
            let sources: Vec<&str> = ShapeKind::ALL.iter().filter(|s| ontology::allowed(r, **s, k).is_ok()).map(|s| s.slug()).collect();
            if !sources.is_empty() {
                let _ = writeln!(t, "|{}| ← {}", r.name(), sources.join(", "));
            }
        }
        t.push_str("\nA plain |link| joins anything to anything, and says nothing.\n");
        // Where it may be drawn: the boxes it may be in or across, and — for a box — what
        // may be in it. Read from `holds` and `spans`, like every table here.
        let within: Vec<String> = ShapeKind::ALL.iter().filter_map(|b| ontology::holds(*b, k).ok().map(|verb| format!("{verb} |{}|", b.slug()))).chain(ShapeKind::ALL.iter().filter_map(|b| ontology::spans(k, *b).map(|verb| format!("{verb} |{}|, drawn partly over it", b.slug())))).collect();
        let holds: Vec<String> = ShapeKind::ALL.iter().filter_map(|i| ontology::holds(k, *i).ok().map(|verb| format!("|{}| {verb} it", i.slug()))).collect();
        if !within.is_empty() || !holds.is_empty() {
            t.push_str("\n# drawn inside a box — see |position|\n\n");
            for line in within.iter().chain(&holds) {
                let _ = writeln!(t, "▫ {line}");
            }
        }
        // Across the layers: what it may refer to, and what may refer to it.
        let to: Vec<String> = ShapeKind::ALL.iter().filter_map(|d| ontology::refers(k, *d).ok().map(|verb| format!("{verb} |{}|", d.slug()))).collect();
        let by: Vec<String> = ShapeKind::ALL.iter().filter(|s| ontology::refers(**s, k).is_ok()).map(|s| format!("|{}|", s.slug())).collect();
        if !to.is_empty() || !by.is_empty() {
            t.push_str("\n# on the other layers — see |references|\n\n");
            for line in &to {
                let _ = writeln!(t, "⇢ {line}");
            }
            if !by.is_empty() {
                for l in chrome::wrap(&format!("referred to by {}", by.join(", ")), 76) {
                    t.push_str(&l);
                    t.push('\n');
                }
            }
        }
        pages.push(page(k.slug(), t));
    }

    // relation kinds
    let mut t = String::from("*relation-kinds*  the ways two elements join, family by family\n\n");
    for f in ontology::Family::ALL {
        let _ = writeln!(t, "# {} — {}\n", f.name(), f.tagline());
        for r in RelationKind::ALL.into_iter().filter(|r| r.family() == f) {
            let _ = writeln!(t, "|{:<15}| {:<20} {}", r.name(), r.verb(), r.tagline());
        }
        t.push('\n');
    }
    t.push_str("\nEach one's page lists which kinds it may join. The rules are advisory: a\n\
                refused relation is drawn and marked, and :lint lists it. See |rules|.\n");
    pages.push(page("relation-kinds", t));

    for r in RelationKind::ALL {
        let mut t = format!("*{}*  A {} B\n\n", r.name(), r.verb());
        for l in chrome::wrap(r.summary(), 76) {
            t.push_str(&l);
            t.push('\n');
        }
        let n = r.notation();
        let _ = writeln!(
            t,
            "\n# notation\n\na {} line; {} at the start, {} at the end.\n",
            n.line.name(),
            n.tail.describe(),
            n.head.describe()
        );
        if !r.facts().is_empty() {
            t.push_str("# what it carries — fields on the facts tab of its properties (c)\n\n");
            for f in r.facts() {
                let _ = writeln!(t, ">  {:<10} {} — {}", f.key, f.what, f.example);
            }
            t.push('\n');
        }
        if r != RelationKind::Link {
            let from: Vec<&str> = ShapeKind::ALL
                .iter()
                .filter(|s| ShapeKind::ALL.iter().any(|d| ontology::allowed(r, **s, *d).is_ok()))
                .map(|s| s.slug())
                .collect();
            t.push_str("# may start from\n\n");
            for l in chrome::wrap(&from.join(", "), 76) {
                t.push_str(&l);
                t.push('\n');
            }
            t.push_str("\nEach kind's own page says exactly what it may reach — :help service.\n");
        }
        pages.push(page(r.name(), t));
    }

    // the palette
    let mut t = String::from("*palette*  the ten colours\n\n\
        A shape's outline and a link's line can each be painted in one of ten named\n\
        colours, set in its configuration (c). Use a colour to mark something — a\n\
        warning, a path, a group. The values are the theme's own accents.\n\
        Blank is the default: a layer's colour for a shape, grey for a\n\
        link. The draw.io export keeps them.\n\n");
    for p in crate::ontology::Paint::ALL {
        let _ = writeln!(t, ">  {:<8} {}", p.name(), p.hex());
    }
    pages.push(page("palette", t));

    // views
    let mut t = String::from("*views*  which layer a diagram is looking at\n\n\
        :view <layer> turns an architecture tab to another of its five layers (^u and\n\
        ^d step through them), and the palette then offers only that layer's kinds.\n\
        Freeform is the other sort of tab: plain shapes and plain links, for\n\
        brainstorming. See |tabs|.\n\n");
    for v in View::ALL {
        let _ = writeln!(t, "*view-{}*  {}", v.name(), v.tagline());
        let _ = writeln!(t, "    layers: {}\n", v.layers().iter().map(|l| l.name()).collect::<Vec<_>>().join(", "));
    }
    t.push_str(":add <kind> still adds a kind of another layer when asked by name, and :lint\n\
                lists it as outside the view — listed, never refused.\n");
    pages.push(page("views", t));

    // idioms
    let mut t = String::from("*idioms*  worked shapes to start from\n\n\
        :idiom <name> stamps one into the diagram beside the cursor. Every idiom\n\
        passes the rules.\n\n");
    for i in idiom::IDIOMS {
        let _ = writeln!(t, "*idiom-{}*  {}\n", i.name, i.tagline);
        for l in chrome::wrap(i.story, 76) {
            t.push_str(&l);
            t.push('\n');
        }
        t.push('\n');
        for (a, k, label) in i.elements {
            let _ = writeln!(t, ">  {a:<12} |{}|  {label}", k.slug());
        }
        for (k, f, to) in i.relations {
            let _ = writeln!(t, ">  {f} |{}| {to}", k.name());
        }
        for (f, to) in i.refs {
            let _ = writeln!(t, ">  {f} ⇢ {to}");
        }
        t.push('\n');
    }
    pages.push(page("idioms", t));

    // rules
    let mut t = String::from("*rules*  the rules, in words\n\n");
    for (n, r) in RULES.iter().enumerate() {
        let _ = writeln!(t, "# {}", n + 1);
        for l in chrome::wrap(r, 76) {
            t.push_str(&l);
            t.push('\n');
        }
        t.push('\n');
    }
    pages.push(page("rules", t));

    // The review's rules: read off the table the check judges by, so the page, the
    // spec and the check's lines are one statement.
    {
        use crate::model::{Decision, Weight};
        use crate::ontology::review;
        let mut t = String::from("*review-rules*  what a review is held to\n\n\
            shapes --check lists, under review:, each rule a tab's review does not\n\
            hold to. shapes --ontology has the same rules under review, with the\n\
            review's fields in the file. A review is entered in :review (|render|),\n\
            or written into the file as a first draft and decided in :review.\n\n\
            # a first draft\n\n");
        for (n, step) in review::STEPS.iter().enumerate() {
            for (i, l) in chrome::wrap(step, 70).iter().enumerate() {
                let _ = writeln!(t, ">  {:<3} {l}", if i == 0 { format!("{}", n + 1) } else { String::new() });
            }
        }
        t.push_str("\n# weights\n\n");
        for w in Weight::ALL.into_iter().filter(|w| *w != Weight::None) {
            let _ = writeln!(t, ">  {:<8} {}", w.name(), w.what());
        }
        t.push_str("\n# decisions\n\n");
        for d in Decision::ALL {
            let _ = writeln!(t, ">  {}", d.name());
            for l in chrome::wrap(review::decided(d), 68) {
                let _ = writeln!(t, ">      {l}");
            }
        }
        t.push_str("\n# rules\n\n");
        for r in review::RULES {
            let _ = writeln!(t, ">  {}", r.name);
            for l in chrome::wrap(r.holds, 68) {
                let _ = writeln!(t, ">      {l}");
            }
        }
        t.push_str("\nThe rules of a finding's weight and of a recommendation's answers are\n\
            asked while the decision is pending. The rules of a decision are asked\n\
            once one is chosen.\n");
        pages.push(page("review-rules", t));

        // And a portfolio's: the same table's other rows.
        let mut t = String::from("*portfolio-review-rules*  what a portfolio's review is held to\n\n\
            shapes --check <folder> lists, under portfolio review of <folder>:, each\n\
            rule the folder's review does not hold to. shapes --ontology has the\n\
            same rules under review, portfolio, with the fields of the file. The\n\
            review is entered in :portfolioreview (|render|), or written into\n\
            portfolio.review in the folder as a first draft and decided in\n\
            :portfolioreview. The weights are a tab's review's: |review-rules|.\n\n\
            # a first draft\n\n");
        for (n, step) in review::PORTFOLIO_STEPS.iter().enumerate() {
            for (i, l) in chrome::wrap(step, 70).iter().enumerate() {
                let _ = writeln!(t, ">  {:<3} {l}", if i == 0 { format!("{}", n + 1) } else { String::new() });
            }
        }
        t.push_str("\n# decisions\n\n");
        for d in Decision::ALL {
            let _ = writeln!(t, ">  {}", d.name());
            for l in chrome::wrap(review::decided_portfolio(d), 68) {
                let _ = writeln!(t, ">      {l}");
            }
        }
        t.push_str("\n# rules\n\n");
        for r in review::PORTFOLIO_RULES {
            let _ = writeln!(t, ">  {}", r.name);
            for l in chrome::wrap(r.holds, 68) {
                let _ = writeln!(t, ">      {l}");
            }
        }
        t.push_str("\nThe rules of a finding's weight and of a recommendation's answers are\n\
            asked while the decision is pending. The rules of a decision, and of\n\
            the diagrams under an approved portfolio, are asked once one is chosen.\n");
        pages.push(page("portfolio-review-rules", t));
    }

    // A workbench's standards: how a page is read, off the tables the reader reads by,
    // and the checks an entry may name.
    {
        use crate::standards::{CONDITIONS, FORMS, LABELS, PAGES};
        let mut t = format!("*standards*  a workbench's own principles and standards\n\n\
            A workbench's principles and standards are entries on its markdown pages.\n\
            A finding of a review cites an entry by its id (|render|), and an entry\n\
            says what it asks of a diagram: g!, :lint and shapes --check list each\n\
            shape that does not have it.\n\n\
            # the pages\n\n\
            Name the pages in the file {PAGES} in the workbench's folder, one a\n\
            line, each by its path from the folder. A line that starts with # is a\n\
            comment. Where two pages number their entries alike, write a prefix\n\
            and = before the path; the prefix and / go before each id of that page.\n\n\
            >  Framework/Principles.md\n\
            >  AWS = Framework/Standards - AWS.md\n\n\
            The pages are read when the workbench is opened, and again within a\n\
            few seconds of a change to a page or to that file.\n\n\
            # an entry\n\n\
            An entry is a heading whose first word is an id — capitals, then\n\
            digits, then a full stop — and the bullets under it that start with a\n\
            bold label. Every other line of the page is not read.\n\n\
            >  #### REL5. Backups are kept apart\n\
            >\n\
            >  - **Standard:** A database has a backup in another account.\n\
            >  - **Level:** Required for tier 1.\n\
            >  - **Keeps:** I3.\n\
            >  - **Requires:** database says backup when tier is tier 1\n\n\
            # labels\n\n");
        let table = |t: &mut String, rows: &[(&str, &str)]| {
            for (name, what) in rows {
                let _ = writeln!(t, ">  {name}");
                for l in chrome::wrap(what, 68) {
                    let _ = writeln!(t, ">      {l}");
                }
            }
        };
        table(&mut t, LABELS);
        t.push_str("\n# what an entry asks\n\n\
            Write one requirement after Requires or Recommends, or several with a\n\
            semicolon between. A kind is named as |layers| names it; several kinds\n\
            have or between them. A fact is named by its key on the shape's sheet.\n\n");
        table(&mut t, FORMS);
        t.push_str("\n# conditions\n\n\
            Write when and a condition after a requirement, or several with and\n\
            between. The levels and tiers are the workbench's own: :lists.\n\n");
        table(&mut t, CONDITIONS);
        t.push_str("\n# checks\n\n\
            After Check, name the checks of shapes --check that show the entry\n\
            holds. A line of the check then names the entry, in the JSON, under\n\
            keeps.\n\n");
        for c in crate::ontology::doc::CHECKS {
            let _ = writeln!(t, ">  {}", c.name);
            for l in chrome::wrap(c.holds, 68) {
                let _ = writeln!(t, ">      {l}");
            }
        }
        t.push_str("\n# on a diagram\n\n\
            A shape that does not have what an entry asks wears ⚠, and g! lists\n\
            it under standard with the entry, what the entry says and its page.\n\n\
            >  enter   go to the shape; c on it opens its sheet, where the fact is set\n\
            >  f       Add to review: a finding of the tab's review is made of the\n\
            >          row — what the entry says, about the shape, citing the\n\
            >          entry, weighed must on a diagram marked experimental and\n\
            >          should on any other (should and note for Recommends)\n\n\
            In :review, a on the finding accepts it until a day (|render|). An\n\
            accepted row is not listed until the day after.\n\n\
            A frame, a summary and a freeform tab are asked nothing.\n\n\
            # the command line\n\n\
            >  shapes --standards <folder>   every entry, with what it says and asks\n\
            >  shapes --check <folder>       what is wrong with the catalogue, under\n\
            >                                standards of <folder>\n");
        pages.push(page("standards", t));
    }

    // commands
    let mut t = String::from("*commands*  every : command\n\n\
        Bare keys move, relate and edit, and ? lists them where you\n\
        stand. Everything else is a : command, tab-completed, with the argument completed\n\
        too: :add completes kinds, :view completes layers, :o completes paths.\n\n");
    for c in excmd::COMMANDS {
        let aliases = if c.aliases.is_empty() { String::new() } else { format!(" ({})", c.aliases.iter().map(|a| format!(":{a}")).collect::<Vec<_>>().join(" ")) };
        let _ = writeln!(t, ">  :{:<9} {}{}", c.name, c.what, aliases);
    }
    t.push_str("\nA ! after :q or :o discards unsaved work without asking.\n");
    // references: the grammar is generated, like the rules it sits beside
    let mut r = String::from("*references*  what a shape on one layer has to do with one on another\n\n\
        The layers of an architecture tab never connect: a line joins two things on one\n\
        layer, in that layer's own terms. What a thing on one layer has to do with a\n\
        thing on another is a REFERENCE. Two entities are joined by a relationship,\n\
        and both refer to the one database they are stored in; two services call each\n\
        other, and both refer to the node they run on.\n\
        \n\
        A reference is not drawn as a line. It is written under the shape that makes it: ⇢ and\n\
        the name of what it refers to, in that layer's colour. Put the pointer on the shape\n\
        to see them, or press gi to see every shape's.\n\
        \n\
        >  R  (:refer)   the reference picker, on the cursor's shape: everything on the\n\
        >                other layers, what this may refer to first and lit, with what\n\
        >                the reference says; the rest dimmed, with the reason\n\
        >    j/k         pick                enter   refer to it, or stop referring\n\
        >    g           go there            esc     close\n\
        >    the mouse   each row has a box, ticked when the reference is made:\n\
        >                click the box to refer or stop; click a row to stand\n\
        >                on it, double click it to refer or stop; turn the\n\
        >                wheel to scroll; click Refer / Stop referring, Go\n\
        >                there or Close at the foot; click off it to close\n\
        >  gr            follow this shape's reference to its layer; 2gr the second\n\
        >  gR            back to where the last one was followed from\n\
        \n\
        The picker's last lines are the other direction, which is not stored but\n\
        looked up each time: what REFERS TO this. Stand on a database and press R to see\n\
        every entity stored in it and every service that uses it.\n\
        \n\
        A shape refers to shapes on the layers beneath its own, and only in the\n\
        pairs listed below, each with what it says. Most go one layer down. Where\n\
        software is deployed goes further: a service, a microservice, a monolith,\n\
        a serverless function, an API or a micro UI RUNS ON a node and SITS\n\
        BEHIND a gateway, and a function RUNS ON a node. An ontology application\n\
        refers to anything on the ontology and infrastructure layers: it IS KEPT\n\
        IN a repository and USES a database, a dataset, a data connection or a\n\
        managed service. A\n\
        platform application refers to the infrastructure layer only. Each is a box:\n\
        put the cursor on the box and press R to refer from the whole of it.\n\
        \n\
        References point at what a thing rests on, never back, and like the |rules|\n\
        they are advisory: one the table refuses is kept, written in red, counted in\n\
        the header and listed by :lint, with the reason. So is one whose target has\n\
        since been deleted — deleting a database does not reach into the data layer to\n\
        tidy up; the entities that referred to it say so, and undo on the\n\
        infrastructure layer mends it.\n\
        \n\
        # what may refer to what\n\n");
    for src in ShapeKind::ALL {
        let mut by_verb: Vec<(&str, Vec<&str>)> = Vec::new();
        for dst in ShapeKind::ALL {
            if let Ok(verb) = ontology::refers(src, dst) {
                match by_verb.iter_mut().find(|(v, _)| *v == verb) {
                    Some((_, to)) => to.push(dst.slug()),
                    None => by_verb.push((verb, vec![dst.slug()])),
                }
            }
        }
        for (verb, to) in by_verb {
            let _ = writeln!(r, "|{:<12}| {:<18} {}", src.slug(), verb, to.iter().map(|s| format!("|{s}|")).collect::<Vec<_>>().join(" "));
        }
    }
    r.push_str("\nNothing on the infrastructure layer refers to anything: it is what the others\n\
                rest on. :idiom stack stamps a model on all five layers with every one of\n\
                these in it.\n");
    pages.push(page("references", r));

    pages.push(page(
        "ontology-kind",
        "*ontology-kind*  the ontology layer of the architecture\n\
         \n\
         The third of the five layers is the ONTOLOGY: a data platform's ontology, in\n\
         Palantir Foundry's own words — what the data MEANS, between the data layer that\n\
         stores it and the applications that use it. :view ontology looks at it. The\n\
         palette offers:\n\
         \n\
         >  object type       the schema of an entity or event, with its properties\n\
         >  interface         the shape object types share — dashed; implemented, extended\n\
         >  action type       a set of edits made at once — a step, with its parameters\n\
         >  function          code an action calls\n\
         >  shared property   one property definition used on many types\n\
         >  value type        a field type with meaning and constraints\n\
         >  object type group a box around the object types it groups\n\
         \n\
         The relations: LINK-TYPE between object types, its ends the cardinality — a bar for\n\
         one, a crow's foot for many, one-to-many by default; its centre label the name and\n\
         its end labels the API name on each side. Its properties (c) hold its DESCRIPTION,\n\
         its FOREIGN KEY — the property on the many side — and its RID. IMPLEMENTS (object type → interface,\n\
         dashed, hollow head), EXTENDS (interface → interface), an action's verbs CREATES,\n\
         MODIFIES, DELETES, LINKS, UNLINKS (dotted arrows to the types it touches), CALLS\n\
         (action → function), USES (a type → a shared property or value type). Another\n\
         layer's lines are refused here, and these elsewhere, each with the reason. What\n\
         backs an object type is not drawn on this layer at all: it is an |entity| on the\n\
         data layer, and the object type REFERS to it (R; see |references|).\n\
         \n\
         # properties\n\
         \n\
         An object type is its properties: a box with a header and a compartment of rows —\n\
         a mark, the name, the base type. ⚿ the primary key, ✎ the title, ✱ shared, [] an\n\
         array, ‹Email› a value type, * a required parameter, a red ✗ deprecated. P (or :props)\n\
         on an object type, an interface or an action type opens the PROPERTY BROWSER\n\
         (on an |entity|, the same browser edits its attributes, with keys of its own:\n\
         f a foreign key, u unique, * not null, c the column's type in the database —\n\
         varchar(255) — which the row shows in place of the base type, and = its default),\n\
         docked down the right; the box grows to hold its rows.\n\
         \n\
         >  j/k          the row\n\
         >  n            a new row below — type its name, enter\n\
         >  r            rename\n\
         >  t   T        the base type: t cycles, T types one by name or prefix\n\
         >  p   l        the primary key; the title — one of each, the mark moves\n\
         >  s   [   *    shared; an array; required (a parameter)\n\
         >  v   a        the value type; the API name\n\
         >  J/K          move the row down / up\n\
         >  d            delete\n\
         >  e            on a foreign key a Foundry import brought in: draw the link it\n\
         >               backs, and go to the object type at its far end (|expand|)\n\
         >  esc          back to the diagram\n\
         \n\
         The description of the selected row is shown under the list.\n\
         \n\
         The properties dialog adds API NAME, RID, PLURAL, DESCRIPTION, ALIASES (an object\n\
         type's other names, separated by commas), STATUS (experimental is said under the shape, over its schema, and by ~ on a row; deprecated\n\
         fades and wears a red ✗ — an x on paper) and VISIBILITY. The RID is what a Foundry export\n\
         knows the type by (|conflicts|): an import sets it, and typing one says a shape drawn by\n\
         hand is that type.\n\
         \n\
         # documentation\n\
         \n\
         :export ontology.md writes the diagram as a reference page — object types with\n\
         property tables and the entity that backs each, link types with cardinality,\n\
         interfaces with implementers, actions with parameters and rules. :export ontology.json writes a plain definition\n\
         in the SDK's casing. Draw.io gets UML class cells. :lint and --check add the\n\
         schema's checks: no primary key, two of them, a title that is not a string, an\n\
         unnamed link type, an interface nothing implements, an action with no rule.\n"
            .to_string(),
    ));
    pages.push(page("commands", t));

    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_link_resolves_to_a_real_tag() {
        let pages = build_pages();
        let tags = build_tags(&pages);
        for p in &pages {
            for line in p.text.lines() {
                for (s, k) in parse_line(line) {
                    if k == Kind::Link {
                        assert!(tags.iter().any(|(t, _)| *t == s), "page {}: |{s}| points nowhere", p.name);
                    }
                }
            }
        }
    }

    #[test]
    fn tags_are_single_tokens_and_unique() {
        let pages = build_pages();
        let tags = build_tags(&pages);
        for (i, (t, _)) in tags.iter().enumerate() {
            assert!(!t.contains(' '), "tag {t:?} has a space");
            assert!(!tags[i + 1..].iter().any(|(o, _)| o == t), "tag {t:?} is defined twice");
        }
    }

    #[test]
    fn help_opens_at_the_contents_and_a_topic_resolves_by_prefix() {
        let mut s = State::new();
        assert_eq!(s.page_name(), "help.txt");
        assert!(s.goto_topic("gatew"));
        assert_eq!(s.page_name(), "gateway");
        assert!(s.goto_topic("Publishes"));
        assert_eq!(s.page_name(), "publishes");
        s.back();
        assert_eq!(s.page_name(), "gateway");
        assert!(!s.goto_topic("no-such-thing"));
    }

    #[test]
    fn a_click_follows_a_link_the_strip_goes_back_and_closes_and_the_wheel_scrolls() {
        let mut s = State::new();
        let area = Rect::new(0, 0, 100, 30);
        let draw = |s: &State| Manual { state: s, pointer: None }.render(area, &mut Buffer::empty(area));
        let at = |s: &State, want: Hit| s.drawn.borrow().iter().find(|(_, h)| *h == want).map(|(r, _)| *r);
        draw(&s);
        assert!(at(&s, Hit::Back).is_none(), "nowhere to go back to yet");
        // The first link on the contents page, where the draw put it — and its last cell.
        let link = at(&s, Hit::Link(0)).expect("a link on the first screen of the contents");
        assert!(!s.click(link.right() - 1, link.y));
        assert_eq!(s.page_name(), "intro");
        // The wheel scrolls, and stops at the top.
        s.view = 10;
        s.wheel(true);
        assert_eq!(s.scroll, WHEEL as usize);
        s.wheel(false);
        s.wheel(false);
        assert_eq!(s.scroll, 0);
        // A click on the prose is nothing; back goes back; contents is home; close closes.
        draw(&s);
        assert!(!s.click(area.right() - 1, area.bottom() - 2));
        assert_eq!(s.page_name(), "intro");
        let back = at(&s, Hit::Back).expect("back, now there is somewhere to go");
        assert!(!s.click(back.x, back.y));
        assert_eq!(s.page_name(), "help.txt");
        s.goto_topic("gateway");
        draw(&s);
        let home = at(&s, Hit::Contents).unwrap();
        s.click(home.x, home.y);
        assert_eq!(s.page_name(), "help.txt");
        let close = at(&s, Hit::Close).unwrap();
        assert!(s.click(close.x, close.y));
    }

    #[test]
    fn tab_and_enter_follow_a_link() {
        let mut s = State::new();
        s.next_link(true);
        s.next_link(false);
        assert!(s.follow(), "the first link on the contents page resolves");
        assert_eq!(s.page_name(), "intro");
    }

    #[test]
    fn every_element_and_relation_kind_has_a_page() {
        let s = State::new();
        for k in ShapeKind::ALL {
            assert!(s.resolve(k.slug()).is_some(), "no page for {}", k.slug());
        }
        for r in RelationKind::ALL {
            assert!(s.resolve(r.name()).is_some(), "no page for {}", r.name());
        }
    }
}
