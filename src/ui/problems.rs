//! The problems — a click on the header's `⚠`; `g!`; `:problems`. What the rules refuse, listed.
//!
//! The header counts what is refused on the whole tab, and a count is a question: *which*?
//! `:lint` answers with the first and goes there, which is right for one and tedious for nine.
//! This is the list: every refused line and every refused reference, on every layer, a row
//! each — a few words, what it is about and what kind of problem — and under the list the
//! one the selection is on taken apart: each thing it names on a line of its own with a
//! caption, then the whole of the reason. It was once one sentence a row, which ran off the
//! panel's edge before it said which box or which file. Enter, or the button, goes to it: its
//! layer, the cursor on it, and the reason said again on the footer where the work is.
//!
//! It lists what [`App::problem_list`] finds, which is also what the header counts, so the
//! number and the rows cannot differ.
//!
//! Where a problem can be put right from here it says how, as buttons with their keys
//! ([`Fix`]), and what each would change: a shape another diagram draws differently is
//! set out item by item — what this one says, what the existing one says. A fix is carried
//! out by `App::fix_problem` and the list stays up, on the next problem, until none is
//! left: nine are nine keys. It once named the problem and sent the reader to the diagram
//! for every one. A problem with no fix here is still gone to.

use super::{chrome, theme};
use crate::model::{ElementId, RelationId};
use crate::ontology::Layer;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// What a problem is a problem with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    /// A line the rules refuse, between two things on one layer.
    Line(RelationId),
    /// A reference the rules refuse, or one whose target is gone — made by this element.
    Reference(ElementId),
    /// A shape itself: one the workbench's ontology export no longer defines.
    Thing(ElementId),
    /// A thing of the workbench's registry, and no shape of this tab: a row of the
    /// registry's list ([`Row::thing`]).
    Recorded,
}

/// The things a problem names, each with what it is to the problem.
pub type Facts = Vec<(&'static str, String)>;

#[derive(Clone, Debug)]
pub struct Row {
    /// For a row of the registry's list: the thing by the key of its record, and the
    /// files that draw it differently. `None` for a problem of the tab.
    pub thing: Option<(crate::registry::Key, Vec<std::path::PathBuf>)>,
    /// Which of the tab's diagrams it is on, and that diagram's layer — `None` on a sketch.
    pub at: usize,
    pub layer: Option<Layer>,
    pub what: What,
    /// What it is about, in the few words a row has room for: "orders-pg → Order".
    pub title: String,
    /// The whole of it in one line, for the footer: "orders-pg → Order (ontology)".
    pub who: String,
    /// What kind of thing was refused: the line's kind, or "reference".
    pub kind: String,
    /// Each thing the problem names, with what it is to the problem: the shape, the box it
    /// is in here, the box and the file elsewhere. Read one to a line under the list.
    pub facts: Facts,
    pub why: &'static str,
    /// What two shapes that are one thing say differently, item by item — what a fix would
    /// change. Empty for a problem that is not a difference.
    pub differs: Vec<crate::registry::Differs>,
    /// What the dialog can do about it, where it can: a button each, above Go to it.
    pub fixes: Vec<Fix>,
}

/// What can be done about a problem from the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fix {
    /// The shape is made to say what the workbench's registry says: `:convert`.
    Convert,
    /// Both: the registry, and this shape, are made to say what this one says and
    /// whatever the registry says that this one does not.
    Merge,
    /// The other way: the registry is made to say what this shape says.
    Spread,
    /// `Convert`, for every problem of the tab that offers it.
    ConvertAll,
    /// In the registry's list: every diagram's shape of the thing is made to say what
    /// the registry says.
    Update,
    /// `Update`, for every thing listed.
    UpdateAll,
    /// What a standard of the workbench's asks and the shape does not have is made a
    /// finding of the tab's review, carrying the line and citing the standard.
    Find,
}

impl Fix {
    /// The key that does it.
    pub fn key(self) -> char {
        match self {
            Fix::Convert => 'c',
            Fix::Merge => 'm',
            Fix::Spread => 'p',
            Fix::ConvertAll => 'C',
            Fix::Update => 'u',
            Fix::UpdateAll => 'U',
            Fix::Find => 'f',
        }
    }

    /// What its button says.
    pub fn label(self) -> &'static str {
        match self {
            Fix::Convert => "Take registry's",
            Fix::Merge => "Merge both",
            Fix::Spread => "Record this one",
            Fix::ConvertAll => "Take registry's for all",
            Fix::Update => "Update diagrams",
            Fix::UpdateAll => "Update all",
            Fix::Find => "Add to review",
        }
    }
}

/// What a click on the panel is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(usize),
    /// The button that goes to the picked problem: `enter`.
    Go,
    /// A button that puts the picked problem right, by its key. Drawn only where it can.
    Fix(Fix),
    /// The button that closes the panel: `esc`.
    Close,
}

pub struct State {
    pub rows: Vec<Row>,
    pub sel: usize,
    /// How far the list is scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
    /// Where each row and button was drawn, written by the draw and read by a click — the
    /// list has a heading wherever the layer changes, so only the draw knows where a row is.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// The whole panel, as drawn: a click outside it closes it.
    pub area: std::cell::Cell<Rect>,
    /// The list is the registry's — every thing some diagram of the workbench draws
    /// otherwise than the registry says — and not a tab's problems.
    pub workbench: bool,
}

impl State {
    pub fn new(rows: Vec<Row>) -> State {
        State { rows, sel: 0, scroll: Default::default(), drawn: Default::default(), area: Default::default(), workbench: false }
    }

    pub fn picked(&self) -> Option<&Row> {
        self.rows.get(self.sel)
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.rows.len();
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
        }
    }

    /// The row or button at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// The fixes the picked problem's buttons offer: its own, and — where more than one
    /// problem of the tab can take the existing shape — that for all of them at once.
    pub fn offered(&self) -> Vec<Fix> {
        let Some(r) = self.picked() else { return Vec::new() };
        let mut fixes = r.fixes.clone();
        for (one, all) in [(Fix::Convert, Fix::ConvertAll), (Fix::Update, Fix::UpdateAll)] {
            if fixes.contains(&one) && self.rows.iter().filter(|r| r.fixes.contains(&one)).count() > 1 {
                fixes.push(all);
            }
        }
        fixes
    }

    /// Whether any problem listed can be put right from here: the panel then keeps a row
    /// for the buttons that do it.
    fn fixable(&self) -> bool {
        self.rows.iter().any(|r| !r.fixes.is_empty())
    }

    /// The rows under the picked problem: air, the fixes and air where there are any,
    /// the buttons, air.
    fn foot(&self) -> usize {
        if self.fixable() { FOOT + 2 } else { FOOT }
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        let a = self.area.get();
        col >= a.x && col < a.right() && row >= a.y && row < a.bottom()
    }
}

pub const WIDTH: u16 = 100;
/// Under the picked problem: a row of air, the buttons, a row of air.
const FOOT: usize = 3;
/// The fewest rows the list is given when the panel has to be cut short.
const LIST_LEAST: usize = 2;

/// The room for words across a panel `width` wide: the margin either side, and a space.
fn across(width: u16) -> usize {
    (width as usize).saturating_sub(4).max(1)
}

/// `text` in `width` cells, ending in … where it is cut.
fn clip(text: &str, width: usize) -> String {
    chrome::fit(text, width)
}

/// The picked problem, taken apart: what it is, each thing it names under its caption,
/// and the reason whole. One place, so the panel is as tall as what it will write.
fn detail(r: &Row, width: usize) -> Vec<Line<'static>> {
    let t = theme::t();
    let mut out = vec![Line::raw(""), Line::from(vec![Span::styled(format!(" {}", clip(&r.title, width.saturating_sub(r.kind.chars().count() + 3))), Style::new().fg(t.red).bold()), Span::styled(format!("  {}", r.kind), Style::new().fg(t.dim))])];
    let caption = r.facts.iter().map(|(c, _)| c.chars().count()).max().unwrap_or(0);
    for (c, says) in &r.facts {
        for (i, l) in chrome::wrap(says, width.saturating_sub(caption + 4)).into_iter().enumerate() {
            let c = if i == 0 { c } else { "" };
            out.push(Line::from(vec![Span::styled(format!("   {c:<caption$}  "), Style::new().fg(t.dim)), Span::styled(l, Style::new().fg(t.ink))]));
        }
    }
    // What differs, item by item, in two columns: what this shape says and what the
    // existing one says. A blank is nothing said.
    if !r.differs.is_empty() {
        let what = r.differs.iter().map(|d| d.what.chars().count()).max().unwrap_or(0).min(width / 3);
        let col = width.saturating_sub(what + 7) / 2;
        let cell = |text: &str| if text.is_empty() { format!("{:<col$}", "—") } else { format!("{:<col$}", clip(text, col.saturating_sub(1))) };
        out.push(Line::raw(""));
        out.push(Line::styled(format!("   {:<what$}  {:<col$}{}", "", "here", "registry"), Style::new().fg(t.dim)));
        for d in &r.differs {
            out.push(Line::from(vec![Span::styled(format!("   {:<what$}  ", clip(&d.what, what)), Style::new().fg(t.dim)), Span::styled(cell(&d.here), Style::new().fg(t.ink)), Span::styled(cell(&d.there), Style::new().fg(t.ink))]));
        }
    }
    out.push(Line::raw(""));
    for l in chrome::wrap(r.why, width) {
        out.push(Line::styled(format!(" {l}"), Style::new().fg(t.ink)));
    }
    out
}

/// The rows kept under the list: the tallest problem's, so the list does not move as the
/// selection does.
fn kept(state: &State, width: u16) -> usize {
    state.rows.iter().map(|r| detail(r, across(width)).len()).max().unwrap_or(0)
}

pub fn height(state: &State, width: u16, avail: u16) -> u16 {
    let headings = state.rows.iter().map(|r| r.at).collect::<std::collections::BTreeSet<_>>().len();
    ((state.rows.len() + headings + kept(state, width) + state.foot() + 2) as u16).min(avail)
}

pub struct Panel<'a> {
    pub state: &'a State,
}

impl Widget for Panel<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(area);
        let n = s.rows.len();
        let title = match s.workbench {
            true => format!("registry: {n} shape{}, {} drawn differently", if n == 1 { "" } else { "s" }, s.rows.iter().filter(|r| !r.fixes.is_empty()).count()),
            false => format!("{n} problem{} on this tab", if n == 1 { "" } else { "s" }),
        };
        let inner = chrome::panel(buf, area, &title, theme::t().red);
        let hint = match (s.workbench, s.fixable()) {
            (true, true) => " j/k or a click: read one   enter: open a diagram that draws it   u U: the fix on the button   esc: close",
            (true, false) => " j/k or a click: read one   enter: open a diagram that draws it   esc: close",
            (false, true) => " j/k or a click: read one   enter: go to it   c m p C f: the fix on the button   esc: close",
            (false, false) => " j/k or a click: read one   enter or a double click: go to it   esc: close",
        };
        let body = chrome::hint(buf, inner, hint);
        let dim = Style::new().fg(theme::t().dim);
        let width = across(area.width);
        // The list above, the picked row taken apart below it, the buttons under that. Cut
        // short, the list keeps a couple of rows and the reason loses its last lines.
        let foot = s.foot();
        let under = (kept(s, area.width) + foot).min((body.height as usize).saturating_sub(LIST_LEAST));
        let list_h = (body.height as usize).saturating_sub(under);
        let mut lines: Vec<(Line, Option<usize>)> = Vec::new();
        let mut last: Option<usize> = None;
        for (i, r) in s.rows.iter().enumerate() {
            if last != Some(r.at) {
                last = Some(r.at);
                let (name, color) = r.layer.map_or(("freeform", theme::t().sand), |l| (l.name(), theme::layer_color(l)));
                lines.push((Line::styled(format!(" ── {name}"), Style::new().fg(color)), None));
            }
            let on = i == s.sel;
            let who = if on { Style::new().fg(theme::t().inverse).bg(theme::t().red).bold() } else { Style::new().fg(theme::t().ink) };
            // The kind is always in sight: the title gives way to it.
            let title = clip(&r.title, width.saturating_sub(r.kind.chars().count() + 5));
            lines.push((Line::from(vec![Span::raw(format!(" {} ", chrome::marker(on))), Span::styled(title, who), Span::styled(format!("  {}", r.kind), dim)]), Some(i)));
        }
        // Keep the picked row in sight.
        let cur = lines.iter().position(|(_, i)| *i == Some(s.sel)).unwrap_or(0);
        let off = s.scroll.offset(cur, lines.len(), list_h);
        let mut drawn = Vec::new();
        let mut out: Vec<Line> = Vec::new();
        for (k, (line, i)) in lines.into_iter().skip(off).take(list_h).enumerate() {
            if let Some(i) = i {
                drawn.push((Rect { x: body.x, y: body.y + k as u16, width: body.width, height: 1 }, Hit::Row(i)));
            }
            out.push(line);
        }
        while out.len() < list_h {
            out.push(Line::raw(""));
        }
        if let Some(r) = s.picked() {
            out.extend(detail(r, width).into_iter().take(under.saturating_sub(foot)));
        }
        Paragraph::new(out).render(body, buf);
        // The buttons, along the bottom and set to the right-hand edge, as a dialog's are:
        // each with its key, the one enter gives lit.
        if under >= foot {
            // A row of buttons, set to the right-hand edge.
            let mut row = |buttons: Vec<(String, Hit, Color)>, y: u16| {
                let wide: u16 = buttons.iter().map(|(w, ..)| w.chars().count() as u16 + 2).sum::<u16>().saturating_sub(2);
                let mut x = body.right().saturating_sub(wide + 1).max(body.x);
                for (text, hit, ground) in buttons {
                    let w = (text.chars().count() as u16).min(body.right().saturating_sub(x));
                    if w == 0 {
                        break;
                    }
                    buf.set_stringn(x, y, &text, w as usize, Style::new().fg(theme::t().inverse).bg(ground).bold());
                    drawn.push((Rect { x, y, width: w, height: 1 }, hit));
                    x += w + 2;
                }
            };
            // What puts the picked problem right, above the buttons every problem has.
            let fixes: Vec<(String, Hit, Color)> = s.offered().into_iter().map(|f| (format!(" {}  {} ", f.key(), f.label()), Hit::Fix(f), theme::t().red)).collect();
            if !fixes.is_empty() {
                row(fixes, body.bottom() - 4);
            }
            row(vec![(if s.workbench { " enter  Open ".to_string() } else { " enter  Go to it ".to_string() }, Hit::Go, theme::t().red), (" esc  Close ".to_string(), Hit::Close, theme::t().muted)], body.bottom() - 2);
        }
        *s.drawn.borrow_mut() = drawn;
    }
}
