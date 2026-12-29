//! The start dialog — what opens when there is nothing to open.
//!
//! Started with no file, the app assumes a new diagram and asks the two questions a new one
//! needs answered, or offers to open an old one instead — or a workbench, a folder of them.
//! One panel, always the same size, in two halves: the choice on the left — new, open, or
//! workbench — and on the right whatever that choice needs. `Tab` walks the halves. For a new
//! diagram the right half is a name, then the two kinds of diagram drawn as small pictures
//! to pick between; for opening, it is the working directory, walked like any open dialog
//! (`browse::Folder`, which `:import`'s browser walks too);
//! for a workbench, a folder to make one in — typed, and made if it is not there — and under
//! it the folders opened as one before. `^Enter` confirms from anywhere once
//! everything is valid; `Enter` on the last thing does too.

use super::{browse, chrome, theme};
use crate::ontology::{Layer, Shape, View};
use crate::shapes::{self, CurvePrimitive};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Line as CLine, Points};
use ratatui::widgets::Paragraph;
use std::path::{Path, PathBuf};

pub const WIDTH: u16 = 84;
pub const HEIGHT: u16 = 24;
/// The left half: wide enough for its three words and their markers.
const LEFT_W: u16 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    New,
    Open,
    /// A workbench: a folder typed here and made if it is not there, or one of the folders
    /// opened as one before — the start's own way into a team's (or a person's) library,
    /// without a diagram in the way first.
    Workbench,
}

impl Choice {
    /// The three, in the order they are listed and `j` walks them.
    pub const ALL: [Choice; 3] = [Choice::New, Choice::Open, Choice::Workbench];

    fn label(self) -> &'static str {
        match self {
            Choice::New => " new",
            Choice::Open => " open",
            Choice::Workbench => " workbench",
        }
    }

    /// The choice `by` places on from this one, coming round at either end.
    fn step(self, by: usize) -> Choice {
        let at = Choice::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Choice::ALL[(at + by) % Choice::ALL.len()]
    }
}

/// Which part of the new-diagram form has the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewFocus {
    Name,
    Kind,
}

/// Which part of the workbench half has the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BenchFocus {
    /// The folder being typed: a new workbench, or any folder not opened as one before.
    Folder,
    /// The ones opened before.
    Opened,
}

/// What the dialog decided, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// Start a new diagram, to be saved at `path`, of this kind.
    New { path: PathBuf, view: View },
    Open(PathBuf),
    /// Open this folder as the architecture workbench — beside an unnamed, empty diagram,
    /// as `Dismiss` leaves one: picking a workbench is not picking a diagram to start on.
    Workbench(PathBuf),
    /// Esc: go on with an unnamed, empty diagram — vim's own answer to no file.
    Dismiss,
}

pub struct State {
    pub side: Side,
    pub choice: Choice,
    pub name: super::input::Input,
    /// Index into [`KINDS`].
    pub kind: usize,
    pub new_focus: NewFocus,
    /// The folder the dialog is standing in: where a new diagram is saved, and what the
    /// "open" half walks. Diagram files are the ones it looks for.
    pub folder: browse::Folder,
    /// Every folder `:workbench` has opened before, most recent first. The app's to fill
    /// when it raises the dialog: it is the app that remembers them, and a dialog that read
    /// the config file for itself would read it in every test that takes the title screen
    /// down.
    pub workbenches: Vec<PathBuf>,
    /// Index into `workbenches`.
    pub wb_sel: usize,
    /// How far the workbenches are scrolled: the wheel's to move, the selection's to bring back.
    pub wb_scroll: chrome::Scroll,
    /// The folder typed for a workbench: a name, a path, or one from `~`.
    pub bench: super::input::Input,
    pub bench_focus: BenchFocus,
    pub error: Option<String>,
    /// Where each thing to pick was last drawn — the three choices, the kinds' pictures, the
    /// rows of the folder or of the workbenches — written by the draw, read by a click and
    /// by the pointer resting.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

/// What a click in the dialog can land on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// `new`, `open` or `workbench`, on the left.
    Choice(Choice),
    /// A kind's picture: an index into [`KINDS`].
    Kind(usize),
    /// A row of the folder: an index into the entries.
    Entry(usize),
    /// A workbench opened before: an index into `workbenches`.
    Workbench(usize),
    /// The folder typed for a workbench.
    BenchFolder,
}

/// The kinds, in the order they are drawn.
pub const KINDS: [View; 4] = View::KINDS;

impl State {
    pub fn new() -> State {
        State {
            side: Side::Left,
            choice: Choice::New,
            name: Default::default(),
            kind: 0,
            new_focus: NewFocus::Name,
            folder: browse::Folder::here(|name| name.ends_with(".json")),
            workbenches: Vec::new(),
            wb_sel: 0,
            wb_scroll: Default::default(),
            bench: Default::default(),
            bench_focus: BenchFocus::Folder,
            error: None,
            drawn: Default::default(),
        }
    }

    /// The path a new diagram would be saved at: the name as typed, `.json` added if it has
    /// no extension, relative to the directory the dialog is standing in.
    pub fn new_path(&self) -> PathBuf {
        let mut name = self.name.trim().to_string();
        if Path::new(&name).extension().is_none() {
            name.push_str(".json");
        }
        let p = PathBuf::from(&name);
        if p.is_absolute() { p } else { self.folder.dir.join(p) }
    }

    /// The folder a typed workbench would be: under the directory the dialog is standing
    /// in, unless what was typed says otherwise ([`crate::workbench::typed_folder`], which
    /// `:workbench <path>` reads a path with too).
    pub fn bench_path(&self) -> PathBuf {
        crate::workbench::typed_folder(&self.bench, &self.folder.dir, crate::workbench::home())
    }

    /// The field the keys are in, if they are in one: the new diagram's name, or the
    /// workbench's folder. What a click puts its cursor in.
    pub fn typed_field(&mut self) -> Option<&mut super::input::Input> {
        match (self.side, self.choice) {
            (Side::Right, Choice::New) if self.new_focus == NewFocus::Name => Some(&mut self.name),
            (Side::Right, Choice::Workbench) if self.bench_focus == BenchFocus::Folder => Some(&mut self.bench),
            _ => None,
        }
    }

    /// Whether a letter pressed now goes into a field: the new diagram's name, or the
    /// workbench's folder. The app asks before it takes `:` for the command line — a
    /// Windows path has one after its drive letter, and taking it there closed the dialog
    /// in the middle of `C:\…`.
    pub fn typing(&self) -> bool {
        self.side == Side::Right
            && match self.choice {
                Choice::New => self.new_focus == NewFocus::Name,
                Choice::Workbench => self.bench_focus == BenchFocus::Folder,
                Choice::Open => false,
            }
    }

    /// The part of the workbench half the keyboard comes into: the ones opened before when
    /// there are any — going back to one is what is done most — and the folder to type
    /// when there are none, since typing one is then all there is to do.
    fn bench_entry(&self) -> BenchFocus {
        if self.workbenches.is_empty() { BenchFocus::Folder } else { BenchFocus::Opened }
    }

    /// Why the dialog cannot confirm yet, or nothing because it can.
    pub fn invalid(&self) -> Option<String> {
        match self.choice {
            Choice::New => {
                if self.name.trim().is_empty() {
                    return Some("give the diagram a file name".into());
                }
                let p = self.new_path();
                if p.is_dir() {
                    return Some(format!("{} is a folder", p.display()));
                }
                if p.exists() {
                    return Some(format!("{} already exists — open it instead", p.file_name().unwrap_or_default().to_string_lossy()));
                }
                None
            }
            Choice::Open => match self.folder.file() {
                Some(_) => None,
                None => Some("pick a file to open".into()),
            },
            // A folder typed is the answer if there is one, wherever the keyboard is: it
            // was typed to be used. Otherwise the one picked from those opened before.
            Choice::Workbench if !self.bench.trim().is_empty() => {
                let p = self.bench_path();
                p.is_file().then(|| format!("{} is a file — a workbench is a folder", p.display()))
            }
            Choice::Workbench if (self.side == Side::Right && self.bench_focus == BenchFocus::Folder) || self.workbenches.is_empty() => Some("type a folder for the workbench — it is made if it is not there".into()),
            Choice::Workbench => None,
        }
    }

    /// What is at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// A click at a screen cell. On `new`, `open` or `workbench` it turns to that half. On one of the two
    /// kinds it picks that kind — and a double click is the form's submit, exactly as
    /// `^enter` is: with a name it makes the diagram, without one it says a name is needed.
    /// On a row of the folder it stands on the row, and a double click is `enter` there:
    /// into a folder, or open the file. A workbench's row is the same: stand on it, and a
    /// double click opens it.
    pub fn click(&mut self, col: u16, row: u16, double: bool) -> Outcome {
        let Some((_, hit)) = self.hovered(col, row) else { return Outcome::Nothing };
        self.error = None;
        match hit {
            Hit::Choice(c) => {
                self.choice = c;
                self.side = Side::Left;
                Outcome::Nothing
            }
            Hit::Kind(kind) => {
                self.choice = Choice::New;
                self.side = Side::Right;
                self.new_focus = NewFocus::Kind;
                self.kind = kind;
                if double { self.confirm() } else { Outcome::Nothing }
            }
            Hit::Entry(i) => {
                self.choice = Choice::Open;
                self.side = Side::Right;
                self.folder.sel = i;
                if double { self.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)) } else { Outcome::Nothing }
            }
            Hit::Workbench(i) => {
                self.choice = Choice::Workbench;
                self.side = Side::Right;
                self.bench_focus = BenchFocus::Opened;
                self.wb_sel = i;
                // The one clicked, whatever is typed above it: a click says which.
                if double { Outcome::Workbench(self.workbenches[i].clone()) } else { Outcome::Nothing }
            }
            Hit::BenchFolder => {
                self.choice = Choice::Workbench;
                self.side = Side::Right;
                self.bench_focus = BenchFocus::Folder;
                Outcome::Nothing
            }
        }
    }

    /// The wheel: whichever list is showing — the folder's, or the workbenches' — goes, and
    /// its selection stays on the row it was on.
    pub fn scroll(&mut self, down: bool) {
        match self.choice {
            Choice::New => {}
            Choice::Open => self.folder.scroll(down),
            Choice::Workbench => self.wb_scroll.wheel(down),
        }
    }

    fn confirm(&mut self) -> Outcome {
        if let Some(why) = self.invalid() {
            self.error = Some(why);
            return Outcome::Nothing;
        }
        match self.choice {
            Choice::New => Outcome::New { path: self.new_path(), view: KINDS[self.kind] },
            Choice::Open => Outcome::Open(self.folder.file().expect("valid")),
            Choice::Workbench if !self.bench.trim().is_empty() => Outcome::Workbench(self.bench_path()),
            Choice::Workbench => Outcome::Workbench(self.workbenches[self.wb_sel.min(self.workbenches.len() - 1)].clone()),
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        self.error = None;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        // ^Enter from anywhere. Some terminals deliver it as a bare Enter, which is why Enter
        // on the last thing in each half confirms as well.
        if k.code == KeyCode::Enter && ctrl {
            return self.confirm();
        }
        match k.code {
            KeyCode::Esc => return Outcome::Dismiss,
            // Tab walks left → the right half's parts → left again.
            KeyCode::Tab => {
                self.side = match (self.side, self.choice, self.new_focus) {
                    (Side::Left, _, _) => {
                        self.new_focus = NewFocus::Name;
                        self.bench_focus = self.bench_entry();
                        Side::Right
                    }
                    (Side::Right, Choice::New, NewFocus::Name) => {
                        self.new_focus = NewFocus::Kind;
                        Side::Right
                    }
                    // The folder, then the ones opened before, then left again — and from
                    // the ones opened before, round by the left to the folder.
                    (Side::Right, Choice::Workbench, _) if self.bench_focus == BenchFocus::Folder && !self.workbenches.is_empty() => {
                        self.bench_focus = BenchFocus::Opened;
                        Side::Right
                    }
                    _ => Side::Left,
                };
                return Outcome::Nothing;
            }
            KeyCode::BackTab => {
                self.side = match (self.side, self.choice, self.new_focus) {
                    (Side::Right, Choice::New, NewFocus::Kind) => {
                        self.new_focus = NewFocus::Name;
                        Side::Right
                    }
                    (Side::Right, Choice::Workbench, _) if self.bench_focus == BenchFocus::Opened => {
                        self.bench_focus = BenchFocus::Folder;
                        Side::Right
                    }
                    (Side::Right, _, _) => Side::Left,
                    (Side::Left, Choice::New, _) => {
                        self.new_focus = NewFocus::Kind;
                        Side::Right
                    }
                    (Side::Left, Choice::Workbench, _) => {
                        self.bench_focus = self.bench_entry();
                        Side::Right
                    }
                    (Side::Left, Choice::Open, _) => Side::Right,
                };
                return Outcome::Nothing;
            }
            _ => {}
        }
        match self.side {
            Side::Left => match k.code {
                KeyCode::Char('j') | KeyCode::Down => self.choice = self.choice.step(1),
                KeyCode::Char('k') | KeyCode::Up => self.choice = self.choice.step(Choice::ALL.len() - 1),
                KeyCode::Char('n') => self.choice = Choice::New,
                KeyCode::Char('o') => self.choice = Choice::Open,
                KeyCode::Char('w') => self.choice = Choice::Workbench,
                KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => {
                    self.side = Side::Right;
                    self.new_focus = NewFocus::Name;
                    self.bench_focus = self.bench_entry();
                }
                _ => {}
            },
            Side::Right => match (self.choice, self.new_focus) {
                (Choice::New, NewFocus::Name) => match k.code {
                    // The arrows along the name, home, end and delete are its cursor's.
                    _ if self.name.key(k) => {}
                    KeyCode::Char(c) if !ctrl => self.name.push(c),
                    KeyCode::Backspace => {
                        self.name.pop();
                    }
                    KeyCode::Enter | KeyCode::Down => self.new_focus = NewFocus::Kind,
                    _ => {}
                },
                (Choice::New, NewFocus::Kind) => match k.code {
                    KeyCode::Char('h') | KeyCode::Char('l') | KeyCode::Char('j') | KeyCode::Char('k') | KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') => {
                        self.kind = (self.kind + 1) % KINDS.len();
                    }
                    KeyCode::Up => self.new_focus = NewFocus::Name,
                    KeyCode::Enter => return self.confirm(),
                    _ => {}
                },
                // The walk is the folder's own; a file under `enter` is what it leaves to us.
                (Choice::Open, _) => {
                    if self.folder.key(k).is_some() {
                        return self.confirm();
                    }
                }
                // The folder is typed, so every letter is the folder's: only the arrows leave it.
                (Choice::Workbench, _) if self.bench_focus == BenchFocus::Folder => match k.code {
                    // The arrows along the folder, home, end and delete are its cursor's.
                    _ if self.bench.key(k) => {}
                    KeyCode::Char(c) if !ctrl => self.bench.push(c),
                    KeyCode::Backspace => {
                        self.bench.pop();
                    }
                    KeyCode::Down if !self.workbenches.is_empty() => self.bench_focus = BenchFocus::Opened,
                    KeyCode::Enter => return self.confirm(),
                    _ => {}
                },
                (Choice::Workbench, _) => match k.code {
                    KeyCode::Char('j') | KeyCode::Down => self.wb_sel = (self.wb_sel + 1).min(self.workbenches.len().saturating_sub(1)),
                    // Up off the top of them is the folder: it is the row above.
                    KeyCode::Char('k') | KeyCode::Up if self.wb_sel == 0 => self.bench_focus = BenchFocus::Folder,
                    KeyCode::Char('k') | KeyCode::Up => self.wb_sel -= 1,
                    // One picked here is the one meant, whatever was typed above and left.
                    KeyCode::Enter if !self.workbenches.is_empty() => return Outcome::Workbench(self.workbenches[self.wb_sel.min(self.workbenches.len() - 1)].clone()),
                    _ => {}
                },
            },
        }
        Outcome::Nothing
    }
}

pub struct Dialog<'a> {
    pub state: &'a State,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let inner = chrome::panel(buf, area, "shapes — choose new, open or workbench", theme::t().aqua);
        let hint = match (s.side, s.choice) {
            (Side::Left, _) => " j/k choose   tab or enter → the right side   ^enter confirm   esc: an unnamed diagram",
            (Side::Right, Choice::New) => " type the name   tab → the kind   h/l pick   enter or ^enter confirm   esc",
            (Side::Right, Choice::Open) => " j/k pick   enter or l into a folder   h or backspace up   enter on a file opens   esc",
            (Side::Right, Choice::Workbench) if s.bench_focus == BenchFocus::Folder => " type a folder — made if not there   enter opens it   ↓ opened before   esc",
            (Side::Right, Choice::Workbench) => " j/k pick   enter opens it   k off the top: a folder to type   esc",
        };
        let body = chrome::hint(buf, inner, hint);
        if body.height < 4 || body.width < LEFT_W + 20 {
            return;
        }
        // The error, if any, takes the row above the hint.
        let body = match &s.error {
            Some(why) => {
                let y = body.bottom() - 1;
                buf.set_stringn(body.x, y, format!(" {why}"), body.width as usize, Style::new().fg(theme::t().red).bold());
                Rect { height: body.height - 1, ..body }
            }
            None => body,
        };
        let left = Rect { width: LEFT_W, ..body };
        let right = Rect { x: body.x + LEFT_W + 1, width: body.width - LEFT_W - 1, ..body };

        // ── the left half: the choice ───────────────────────────────────────
        let dim = s.side != Side::Left;
        let row = |choice: Choice| -> Line {
            let (on, label) = (s.choice == choice, choice.label());
            let style = match (on, dim) {
                (true, false) => Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold(),
                (true, true) => Style::new().fg(theme::t().aqua).bold(),
                _ => Style::new().fg(theme::t().dim),
            };
            Line::styled(format!("{}{label:<12}", chrome::marker(on)), style)
        };
        Paragraph::new(std::iter::once(Line::raw("")).chain(Choice::ALL.map(row)).collect::<Vec<_>>()).render(left, buf);
        // The draw of each half adds what it put where; this is where the list starts over.
        {
            let mut drawn = s.drawn.borrow_mut();
            drawn.clear();
            for (i, c) in Choice::ALL.into_iter().enumerate() {
                drawn.push((Rect { y: left.y + 1 + i as u16, height: 1, ..left }, Hit::Choice(c)));
            }
        }
        // A faint divider of spaces is the gap; the halves need no line between them.

        match s.choice {
            Choice::New => self.render_new(right, buf),
            Choice::Open => self.render_open(right, buf),
            Choice::Workbench => self.render_workbench(right, buf),
        }
    }
}

impl Dialog<'_> {
    fn render_new(&self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let on_name = s.side == Side::Right && s.new_focus == NewFocus::Name;
        let on_kind = s.side == Side::Right && s.new_focus == NewFocus::Kind;
        let name_style = if on_name { Style::new().fg(theme::t().green).bold() } else { Style::new().fg(theme::t().bright) };
        // The name, and a cell after it for the cursor: painted over the row below
        // while the keys are in it.
        let label = format!("{}name  ", chrome::marker(on_name));
        let before = label.chars().count();
        let name = Line::from(vec![
            Span::styled(label, Style::new().fg(theme::t().dim)),
            Span::styled(format!("{} ", s.name), name_style),
            Span::styled(
                if s.name.trim().is_empty() { "".to_string() } else { format!("   → {}", s.new_path().file_name().unwrap_or_default().to_string_lossy()) },
                Style::new().fg(theme::t().dim),
            ),
        ]);
        Paragraph::new(vec![Line::raw(""), name]).render(area, buf);
        if on_name {
            s.name.over(buf, (area.x, area.y + 1), before, (area.right(), area.bottom()));
        }

        // The two kinds, as pictures, side by side.
        let pics_y = area.y + 3;
        let pic_h = area.height.saturating_sub(4).min(9);
        if pic_h < 4 {
            return;
        }
        let pic_w = (area.width / KINDS.len() as u16).saturating_sub(3).min(30);
        buf.set_stringn(area.x, pics_y - 1, format!("{}kind", chrome::marker(on_kind)), area.width as usize, Style::new().fg(theme::t().dim));
        let mut drawn = s.drawn.borrow_mut();
        for (i, view) in KINDS.iter().enumerate() {
            let x = area.x + 1 + i as u16 * (pic_w + 3);
            let rect = Rect { x, y: pics_y, width: pic_w, height: pic_h };
            // The picture and the caption under it: either is the kind.
            drawn.push((Rect { height: pic_h + 1, ..rect }, Hit::Kind(i)));
            let chosen = s.kind == i;
            let accent = match (chosen, on_kind) {
                (true, true) => theme::t().green,
                (true, false) => theme::t().aqua,
                _ => theme::t().dim,
            };
            let caption = format!("{}{}", chrome::marker(chosen), view.kind());
            buf.set_stringn(x, rect.bottom(), &caption, pic_w as usize, Style::new().fg(accent).bold());
            picture(*view, chosen).render(Rect { height: pic_h - 1, ..rect }, buf);
            if chosen {
                // A ground under the chosen picture, so the choice reads before its caption.
                for yy in rect.y..rect.bottom() {
                    for xx in rect.x..rect.right() {
                        buf[(xx, yy)].set_bg(theme::t().grid);
                    }
                }
            }
        }
    }

    fn render_open(&self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let rows = s.folder.draw(area, buf, s.side == Side::Right);
        s.drawn.borrow_mut().extend(rows.into_iter().map(|(rect, i)| (rect, Hit::Entry(i))));
    }

    fn render_workbench(&self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let on_folder = s.side == Side::Right && s.bench_focus == BenchFocus::Folder;
        let on = s.side == Side::Right && s.bench_focus == BenchFocus::Opened;
        // The folder to type, where a new diagram's name is: what it comes to is said beside
        // it, and whether that is there already or is about to be made.
        let typed = !s.bench.trim().is_empty();
        let path = s.bench_path();
        let comes_to = match (typed, path.is_dir(), path.is_file()) {
            (false, ..) => "a name, a path, or ~/… — made if it is not there".to_string(),
            (true, _, true) => format!("→ {} — a file", path.display()),
            (true, true, _) => format!("→ {} — it is there", path.display()),
            (true, false, _) => format!("→ {} — new", path.display()),
        };
        // Both are cut at the FRONT when they are too long for the row: the end of a path
        // is the part being typed and the part that tells two folders apart, and the cursor
        // and the word that says whether it is new are at the end. (They were on one row
        // and cut at the back once, and a path of any real length pushed both off it.)
        let label = format!("{}folder  ", chrome::marker(on_folder));
        let room = (area.width as usize).saturating_sub(label.chars().count() + 1);
        let folder_style = if on_folder { Style::new().fg(theme::t().green).bold() } else { Style::new().fg(theme::t().bright) };
        let folder = Line::from(vec![
            Span::styled(label, Style::new().fg(theme::t().dim)),
        ]);
        // The folder is painted after its label once the row is written: the cursor
        // in it while the keys are, and its end in sight.
        let from = (area.x + (area.width as usize).saturating_sub(room + 1) as u16, area.y + 1);
        let says = Line::styled(format!("  {}", browse::fit(&comes_to, (area.width as usize).saturating_sub(2))), Style::new().fg(if typed && path.is_file() { theme::t().red } else { theme::t().dim }));
        s.drawn.borrow_mut().push((Rect { y: area.y + 1, height: 1, ..area }, Hit::BenchFolder));
        let heading = Line::from(vec![
            Span::styled(chrome::marker(on).to_string(), Style::new().fg(theme::t().dim)),
            Span::styled(if s.workbenches.is_empty() { "none opened before" } else { "opened before, most recent first" }, Style::new().fg(theme::t().dim)),
        ]);
        Paragraph::new(vec![Line::raw(""), folder, says, Line::raw(""), heading]).render(area, buf);
        if from.1 < area.bottom() {
            match on_folder {
                true => s.bench.paint(buf, from.0, from.1, room + 1, super::input::typed()),
                false => s.bench.show(buf, from.0, from.1, room + 1, folder_style),
            }
        }
        // Under the folder and the heading, a row apart from each.
        let list = Rect { y: area.y + 6, height: area.height.saturating_sub(6), ..area };
        let view = list.height as usize;
        if view == 0 {
            return;
        }
        let off = s.wb_scroll.offset(s.wb_sel, s.workbenches.len(), view);
        s.drawn.borrow_mut().extend((off..s.workbenches.len().min(off + view)).enumerate().map(|(n, i)| (Rect { y: list.y + n as u16, height: 1, ..list }, Hit::Workbench(i))));
        let lines: Vec<Line> = s
            .workbenches
            .iter()
            .enumerate()
            .skip(off)
            .take(view)
            .map(|(i, p)| {
                let picked = i == s.wb_sel;
                let text = format!("{}{}", chrome::marker(picked), p.display());
                let style = match (picked, on) {
                    (true, true) => Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold(),
                    (true, false) => Style::new().fg(theme::t().aqua).bold(),
                    _ => Style::new().fg(theme::t().bright),
                };
                Line::styled(browse::fit(&text, list.width as usize), style)
            })
            .collect();
        Paragraph::new(lines).render(list, buf);
    }
}

/// The kind, as a small braille picture: a box and a circle joined by a line for freeform;
/// five bars, each in its layer's colour and none of them joined, for architecture; two
/// boxes of two layers and the line between them for a frame; for a summary a thing and a
/// box that stands for several, the one line between them level. The new-tab question
/// (`tabpick`) draws the same ones, smaller, so a kind looks the same wherever it is chosen.
pub fn picture(view: View, chosen: bool) -> impl Widget {
    let dim = move |c: Color| if chosen { c } else { theme::t().dim };
    Canvas::default()
        .marker(Marker::Braille)
        .x_bounds([0.0, 28.0])
        .y_bounds([0.0, 8.0])
        .paint(move |ctx| {
            let flip = |y: f64| 8.0 - y;
            let draw = |ctx: &mut ratatui::widgets::canvas::Context, shape: Shape, x: f64, y: f64, w: f64, h: f64, c: Color| {
                for prim in shapes::outline(shape, x, y, w, h) {
                    match prim {
                        CurvePrimitive::Points(pts) => {
                            let p: Vec<(f64, f64)> = pts.into_iter().map(|(x, y)| (x, flip(y))).collect();
                            ctx.draw(&Points { coords: &p, color: c });
                        }
                        CurvePrimitive::Lines(ls) => {
                            for (a, b) in ls {
                                ctx.draw(&CLine { x1: a.0, y1: flip(a.1), x2: b.0, y2: flip(b.1), color: c });
                            }
                        }
                    }
                }
            };
            match view {
                View::Freeform => {
                    draw(ctx, Shape::Rectangle, 1.0, 1.0, 9.0, 4.0, dim(theme::t().sand));
                    draw(ctx, Shape::Ellipse, 17.0, 3.0, 10.0, 4.5, dim(theme::t().sand));
                    ctx.draw(&CLine { x1: 10.0, y1: flip(3.0), x2: 17.0, y2: flip(5.2), color: dim(theme::t().sand) });
                }
                View::Frame => {
                    // Two things of two layers on one diagram, and the line between them.
                    draw(ctx, Shape::Rectangle, 1.0, 0.6, 10.0, 2.6, dim(theme::layer_color(Layer::Application)));
                    draw(ctx, Shape::Rectangle, 17.0, 4.4, 10.0, 2.6, dim(theme::layer_color(Layer::Infrastructure)));
                    ctx.draw(&CLine { x1: 11.0, y1: flip(1.9), x2: 17.0, y2: flip(5.7), color: dim(theme::t().sand) });
                }
                View::Summary => {
                    // A thing, and a box with the things it stands for behind it.
                    draw(ctx, Shape::Rectangle, 1.0, 2.6, 9.0, 2.8, dim(theme::layer_color(Layer::Business)));
                    draw(ctx, Shape::Rectangle, 18.6, 1.4, 8.4, 2.8, dim(theme::layer_color(Layer::Application)));
                    draw(ctx, Shape::Rectangle, 17.0, 2.6, 8.4, 2.8, dim(theme::layer_color(Layer::Application)));
                    ctx.draw(&CLine { x1: 10.0, y1: flip(4.0), x2: 17.0, y2: flip(4.0), color: dim(theme::t().sand) });
                }
                _ => {
                    // Business on top and data at the bottom, the way a stack is read — and
                    // no line between any two of them, because the layers do not connect.
                    for (i, layer) in Layer::FIVE.iter().rev().enumerate() {
                        draw(ctx, Shape::Rectangle, 2.0, 0.2 + i as f64 * 1.56, 24.0, 1.2, dim(theme::layer_color(*layer)));
                    }
                }
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(s: &mut State, code: KeyCode) -> Outcome {
        s.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl_enter(s: &mut State) -> Outcome {
        s.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL))
    }

    /// One directory per test: two tests sharing one would race each other's cleanup.
    fn tmpdir(tag: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("shapes-start-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.json"), "{}").unwrap();
        std::fs::write(d.join("notes.txt"), "").unwrap();
        d
    }

    #[test]
    fn tab_walks_left_then_the_name_then_the_kind_then_left_again() {
        let mut s = State::new();
        assert_eq!(s.side, Side::Left);
        press(&mut s, KeyCode::Tab);
        assert_eq!((s.side, s.new_focus), (Side::Right, NewFocus::Name));
        press(&mut s, KeyCode::Tab);
        assert_eq!((s.side, s.new_focus), (Side::Right, NewFocus::Kind));
        press(&mut s, KeyCode::Tab);
        assert_eq!(s.side, Side::Left);
    }

    #[test]
    fn j_and_k_walk_all_three_choices_and_come_round() {
        let mut s = State::new();
        assert_eq!(s.choice, Choice::New);
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(s.choice, Choice::Open);
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(s.choice, Choice::Workbench);
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(s.choice, Choice::New, "round to the top");
        press(&mut s, KeyCode::Char('k'));
        assert_eq!(s.choice, Choice::Workbench, "and back round");
        press(&mut s, KeyCode::Char('o'));
        press(&mut s, KeyCode::Char('w'));
        assert_eq!(s.choice, Choice::Workbench, "w picks it directly, as n and o pick theirs");
    }

    #[test]
    fn a_workbench_with_none_remembered_asks_for_a_folder_and_picking_a_remembered_one_confirms() {
        let mut s = State::new();
        s.choice = Choice::Workbench;
        assert_eq!(ctrl_enter(&mut s), Outcome::Nothing, "nothing to pick yet");
        assert!(s.error.as_deref().unwrap().contains("type a folder"), "it says what to do here, not to go and do it elsewhere: {:?}", s.error);

        s.workbenches = vec![PathBuf::from("/team/architecture"), PathBuf::from("/me/personal")];
        assert_eq!(ctrl_enter(&mut s), Outcome::Workbench(PathBuf::from("/team/architecture")), "from the left, the most recent");
        press(&mut s, KeyCode::Enter);
        assert_eq!((s.side, s.bench_focus), (Side::Right, BenchFocus::Opened), "with some to go back to, the keyboard comes in on them");
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(s.wb_sel, 1);
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(s.wb_sel, 1, "and stops at the last: round the end would be past the folder above");
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Workbench(PathBuf::from("/me/personal")));
    }

    #[test]
    fn a_folder_typed_for_a_workbench_is_the_one_opened_and_it_need_not_be_there_yet() {
        let d = tmpdir("bench");
        let mut s = State::new();
        s.folder.dir = d.clone();
        s.folder.read();
        press(&mut s, KeyCode::Char('w'));
        press(&mut s, KeyCode::Enter);
        assert_eq!((s.side, s.bench_focus), (Side::Right, BenchFocus::Folder), "with none opened before, the folder is all there is");
        // Enter on nothing says what is wanted.
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Nothing);
        assert!(s.error.as_deref().unwrap().contains("type a folder"), "{:?}", s.error);
        // Every letter is the folder's — j, k and w too.
        for c in "wjk/arch".chars() {
            press(&mut s, KeyCode::Char(c));
        }
        press(&mut s, KeyCode::Backspace);
        assert_eq!((s.bench.as_str(), s.choice), ("wjk/arc", Choice::Workbench));
        assert_eq!(s.bench_path(), d.join("wjk/arc"), "under the folder the dialog is standing in");
        assert!(!d.join("wjk").exists(), "nothing is made by typing");
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Workbench(d.join("wjk/arc")), "a folder that is not there is the app's to make");
        // A file is not a folder, and is refused here rather than handed on.
        std::fs::write(d.join("notes.json"), "{}").unwrap();
        s.bench = "notes.json".into();
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Nothing);
        assert!(s.error.as_deref().unwrap().contains("is a file"), "{:?}", s.error);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_folder_and_the_ones_opened_before_are_walked_by_tab_and_the_arrows() {
        let mut s = State::new();
        s.workbenches = vec![PathBuf::from("/team/architecture"), PathBuf::from("/me/personal")];
        s.choice = Choice::Workbench;
        press(&mut s, KeyCode::Tab);
        assert_eq!((s.side, s.bench_focus), (Side::Right, BenchFocus::Opened));
        // Up off the top of them is the folder; down from the folder is back.
        press(&mut s, KeyCode::Char('k'));
        assert_eq!(s.bench_focus, BenchFocus::Folder);
        press(&mut s, KeyCode::Down);
        assert_eq!(s.bench_focus, BenchFocus::Opened);
        // Shift-tab goes back up to the folder, then left; tab from the folder comes down.
        press(&mut s, KeyCode::BackTab);
        assert_eq!((s.side, s.bench_focus), (Side::Right, BenchFocus::Folder));
        press(&mut s, KeyCode::Tab);
        assert_eq!((s.side, s.bench_focus), (Side::Right, BenchFocus::Opened));
        press(&mut s, KeyCode::Tab);
        assert_eq!(s.side, Side::Left);
        // A folder typed and then left is still the answer to ^enter; enter on one of
        // those opened before is that one.
        press(&mut s, KeyCode::Tab);
        press(&mut s, KeyCode::Up);
        press(&mut s, KeyCode::Char('x'));
        press(&mut s, KeyCode::Down);
        assert_eq!(ctrl_enter(&mut s), Outcome::Workbench(s.bench_path()));
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Workbench(PathBuf::from("/team/architecture")));
    }

    #[test]
    fn a_click_stands_on_a_remembered_workbench_and_a_double_click_opens_it() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
        let mut s = State::new();
        s.workbenches = vec![PathBuf::from("/team/architecture"), PathBuf::from("/me/personal")];
        term.draw(|f| f.render_widget(Dialog { state: &s }, f.area())).unwrap();
        // The word on the left turns to its half; only then are its rows there to click.
        let at = |s: &State, want: Hit| s.drawn.borrow().iter().find(|(_, h)| *h == want).map(|(r, _)| (r.x + 1, r.y));
        assert_eq!(at(&s, Hit::Workbench(0)), None, "the list is not drawn while new is showing");
        let (col, row) = at(&s, Hit::Choice(Choice::Workbench)).expect("the third choice is drawn");
        assert_eq!(s.click(col, row, false), Outcome::Nothing);
        assert_eq!((s.choice, s.side), (Choice::Workbench, Side::Left));
        term.draw(|f| f.render_widget(Dialog { state: &s }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("/team/architecture") && out.contains("/me/personal"), "{out}");
        let (col, row) = at(&s, Hit::Workbench(1)).expect("each remembered folder is a row");
        assert_eq!(s.hovered(col, row).map(|(_, h)| h), Some(Hit::Workbench(1)), "and the pointer resting on it finds it");
        assert_eq!(s.click(col, row, false), Outcome::Nothing, "one click stands on it");
        assert_eq!((s.wb_sel, s.side), (1, Side::Right));
        assert_eq!(s.click(col, row, true), Outcome::Workbench(PathBuf::from("/me/personal")), "two open it");
        // The wheel moves the same list, and leaves the selection on its row.
        s.scroll(false);
        s.scroll(false);
        assert_eq!(s.wb_sel, 1);
    }

    #[test]
    fn a_new_diagram_needs_a_name_and_takes_json_and_the_kind_picked() {
        let d = tmpdir("new");
        let mut s = State::new();
        s.folder.dir = d.clone();
        s.folder.read();
        assert_eq!(ctrl_enter(&mut s), Outcome::Nothing, "no name yet");
        assert!(s.error.as_deref().unwrap().contains("file name"));
        press(&mut s, KeyCode::Tab);
        for c in "flow".chars() {
            press(&mut s, KeyCode::Char(c));
        }
        press(&mut s, KeyCode::Enter);
        assert_eq!(s.new_focus, NewFocus::Kind);
        assert_eq!(KINDS[s.kind], View::Data, "architecture is the one already picked");
        press(&mut s, KeyCode::Char('l'));
        assert_eq!(KINDS[s.kind], View::Frame, "architecture → frame");
        press(&mut s, KeyCode::Char('l'));
        assert_eq!(KINDS[s.kind], View::Summary, "frame → summary");
        press(&mut s, KeyCode::Char('l'));
        assert_eq!(KINDS[s.kind], View::Freeform, "summary → freeform");
        let out = press(&mut s, KeyCode::Enter);
        assert_eq!(out, Outcome::New { path: d.join("flow.json"), view: View::Freeform });
        // A name that is already a file is refused, with a way out.
        s.name = "a.json".into();
        assert_eq!(ctrl_enter(&mut s), Outcome::Nothing);
        assert!(s.error.as_deref().unwrap().contains("open it instead"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn opening_walks_folders_and_confirms_on_a_file() {
        let d = tmpdir("open");
        let mut s = State::new();
        s.folder.dir = d.clone();
        s.folder.read();
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(s.choice, Choice::Open);
        press(&mut s, KeyCode::Tab);
        let names: Vec<&str> = s.folder.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "sub", "a.json", "notes.txt"], "up, folders, diagrams, the rest");
        press(&mut s, KeyCode::Char('j'));
        press(&mut s, KeyCode::Enter);
        assert_eq!(s.folder.dir, d.join("sub"), "enter walks into a folder");
        press(&mut s, KeyCode::Char('h'));
        assert_eq!(s.folder.dir, d, "h comes back up");
        assert_eq!(ctrl_enter(&mut s), Outcome::Nothing, "a folder is not a file");
        press(&mut s, KeyCode::Char('j'));
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Open(d.join("a.json")));
        assert_eq!(press(&mut s, KeyCode::Esc), Outcome::Dismiss);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_dialog_draws_both_halves() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
        let mut s = State::new();
        s.name = "flow".into();
        term.draw(|f| f.render_widget(Dialog { state: &s }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("new") && out.contains("open") && out.contains("freeform") && out.contains("architecture"));
        assert!(out.contains("flow.json"), "the name says where it will be saved");
        assert!(out.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)), "the kinds are pictures");
        s.choice = Choice::Open;
        term.draw(|f| f.render_widget(Dialog { state: &s }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains(".."), "the listing starts with the way up");
    }
}
