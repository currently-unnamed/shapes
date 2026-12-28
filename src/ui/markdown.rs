//! A markdown page, read and edited — `enter` on a `.md` row of the workbench, or
//! `:markdown <file>`.
//!
//! A portfolio is diagrams and the writing about them: a README, a decision record, notes
//! beside the model they are notes on. Those were files the workbench did not list, and
//! reading one meant leaving the app.
//!
//! It opens READ: the page set as it is meant to be read — headings, lists, quotes, code,
//! tables — and scrolled. `i` turns it over to its source, with a cursor: NORMAL to move
//! about in it and INSERT to type, as vi has them, and `v` to mark a stretch of it. The
//! source is what is edited, never the set page: what is typed is what is saved, and
//! nothing is reformatted on the way.
//!
//! Pages are a second group of tabs, in a pane of their own down the right of the
//! diagram's: a page is read beside the model it is about, and the diagram goes on being
//! worked on. The pane has the keys while it is the one last clicked (or `gm`), and then
//! every key is the page's, so it has a command line of its own — `:w`, `:q`, `:wq`,
//! `:q!` — and those are the page's, not the session's. A page only holds its text and
//! says what a key did; which page is in front, how wide the pane is and who has the
//! keys are the app's. Reading the file and writing it are here too, since nothing else
//! in the app has a use for a page.
//!
//! What it sets is the markdown people write in a repository, not all of CommonMark:
//! nested lists by their indent, no HTML, no reference links, no footnotes. What it does
//! not know it shows as it was typed.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;

use super::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// The page set, to read and scroll.
    Read,
    /// The source, with a cursor to move.
    Normal,
    /// The source, typed into.
    Insert,
    /// The source, a stretch of it marked from where `v` was pressed to the cursor.
    Visual,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Read => "READ",
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual => "VISUAL",
        }
    }

    fn colour(self) -> Color {
        match self {
            Mode::Read => theme::t().aqua,
            Mode::Normal => theme::t().yellow,
            Mode::Insert => theme::t().green,
            Mode::Visual => theme::t().sand,
        }
    }

    /// The keys that work in it, for the line along the bottom.
    fn keys(self) -> &'static str {
        match self {
            Mode::Read => "i edit   q close   esc diagram   tab next   j/k ^d/^u scroll",
            Mode::Normal => "i a o insert   v mark   :w save   esc read   u undo   x dd yy p   hjkl w b 0 $ gg G move",
            Mode::Insert => "type   enter a new line   esc normal",
            Mode::Visual => "move to mark   y copy   d delete   esc normal",
        }
    }
}

/// What a key or a click came to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Stay,
    /// The page is done with: closed, saved or as it was.
    Close,
    /// The page stays open and the keys go back to the diagram beside it.
    Leave,
}

/// How many states `u` can go back through.
const UNDO: usize = 200;

/// The lines the wheel moves a notch.
const NOTCH: usize = 3;

/// What `tab` types: a list is nested by its indent, and a tab character is as wide as
/// whatever shows it says.
const TAB: &str = "    ";

/// One row of the set page: what is drawn, and the source line it was set from — which
/// is where the cursor goes when the page is turned over.
#[derive(Clone, Debug)]
struct Row {
    line: Line<'static>,
    from: usize,
}

#[derive(Debug)]
pub struct State {
    pub path: PathBuf,
    /// The source, a line each, never none: an empty page is one empty line.
    lines: Vec<String>,
    /// The source as it is on disk, for whether there is anything to save.
    saved: Vec<String>,
    mode: Mode,
    /// The cursor in the source: a line, and a character of it.
    cur: (usize, usize),
    /// The column `j` and `k` keep to across lines shorter than it.
    want: usize,
    /// Where `v` was pressed.
    anchor: (usize, usize),
    /// The first row on screen: of the set page while reading, of the source otherwise.
    top: usize,
    /// The first column of the source on screen: a line is not wrapped while it is edited.
    left: usize,
    undo: Vec<(Vec<String>, (usize, usize))>,
    /// What was last copied or deleted, and whether it was whole lines.
    yanked: (String, bool),
    /// The first key of `gg`, `dd` or `yy`, waiting for its second.
    pending: Option<char>,
    /// The command line, while `:` is being typed.
    cmd: Option<super::input::Input>,
    /// What the last command said, and whether it was a refusal.
    said: Option<(String, bool)>,
    /// The page set for the width it was last drawn at.
    rows: Vec<Row>,
    /// The width `rows` is for; nought when the source has changed since.
    set_for: u16,
    /// The room the text had at the last draw, in cells: a page is half of this.
    view: (u16, u16),
    /// Turned back to reading: the row to show is the one set from this source line.
    show: Option<usize>,
}

impl State {
    /// The page at `path`. A file that is not there yet is an empty page, turned over to
    /// be typed into, and made when it is first saved.
    pub fn open(path: PathBuf) -> Result<State, String> {
        let (text, new) = match std::fs::read_to_string(&path) {
            Ok(text) => (text, false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), true),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let mut st = State::of(path, &text);
        if new {
            st.saved = Vec::new();
            st.mode = Mode::Normal;
            st.said = Some(("new file — i types, :w writes it".into(), false));
        }
        Ok(st)
    }

    /// A page holding `text`, as if it had been read from `path`.
    pub fn of(path: PathBuf, text: &str) -> State {
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        State { path, saved: lines.clone(), lines, mode: Mode::Read, cur: (0, 0), want: 0, anchor: (0, 0), top: 0, left: 0, undo: Vec::new(), yanked: (String::new(), false), pending: None, cmd: None, said: None, rows: Vec::new(), set_for: 0, view: (80, 24), show: None }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether the source is not what is on disk.
    pub fn dirty(&self) -> bool {
        self.lines != self.saved
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// A text edited in place and kept by whoever asked, with no file and no page to
    /// read: a note's words, edited on the diagram (`App::note_key`). It opens typed
    /// into, at its end — a label is typed as soon as it is asked for — and `esc` then
    /// has NORMAL's keys to move by. The caller draws it, from [`State::text`] and
    /// [`State::cursor`] and [`State::stretch`], and never lets it reach READ or its
    /// command line. Its mouse is [`State::put_cursor`], `mark_to` and `mark_word`.
    pub fn editing(text: &str) -> State {
        let mut st = State::of(PathBuf::new(), text);
        st.mode = Mode::Insert;
        let line = st.lines.len() - 1;
        st.cur = (line, st.len(line));
        st.want = st.cur.1;
        // Nothing scrolls it: the diagram shows all of it.
        st.view = (u16::MAX, u16::MAX);
        st
    }

    /// The cursor: a line, and a character of it.
    pub fn cursor(&self) -> (usize, usize) {
        self.cur
    }

    /// The first key of `gg`, `dd` or `yy` is in hand.
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// The file's name, for its tab.
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| self.path.display().to_string())
    }

    /// Made ready to be drawn in `width` by `height` cells of text: the page is set again
    /// if the width or the source has changed, and what is on screen kept in range. The
    /// app calls this before each draw — the draw itself writes nothing.
    pub fn fit(&mut self, width: u16, height: u16) {
        self.view = (width.max(1), height.max(1));
        if self.set_for != width {
            self.rows = set(&self.lines, width as usize);
            self.set_for = width;
        }
        if let Some(from) = self.show.take() {
            self.top = self.rows.iter().position(|r| r.from >= from).unwrap_or(0);
        }
        match self.mode {
            Mode::Read => self.top = self.top.min(self.rows.len().saturating_sub(self.view.1 as usize)),
            _ => self.keep_cursor_on_screen(),
        }
    }

    // ─── the source ─────────────────────────────────────────────────────────

    fn len(&self, line: usize) -> usize {
        self.lines[line].chars().count()
    }

    /// Where character `col` of a line starts, in bytes.
    fn byte(&self, line: usize, col: usize) -> usize {
        self.lines[line].char_indices().nth(col).map_or(self.lines[line].len(), |(b, _)| b)
    }

    /// The last column the cursor may stand on: past the end while typing, on the last
    /// character otherwise.
    fn last_col(&self, line: usize) -> usize {
        match self.mode {
            Mode::Insert => self.len(line),
            _ => self.len(line).saturating_sub(1),
        }
    }

    fn clamp(&mut self) {
        self.cur.0 = self.cur.0.min(self.lines.len() - 1);
        self.cur.1 = self.cur.1.min(self.last_col(self.cur.0));
    }

    fn keep_cursor_on_screen(&mut self) {
        let (w, h) = (self.view.0 as usize, self.view.1 as usize);
        let room = w.saturating_sub(self.gutter()).max(1);
        self.top = self.top.min(self.lines.len() - 1);
        if self.cur.0 < self.top {
            self.top = self.cur.0;
        } else if self.cur.0 >= self.top + h {
            self.top = self.cur.0 + 1 - h;
        }
        if self.cur.1 < self.left {
            self.left = self.cur.1;
        } else if self.cur.1 >= self.left + room {
            self.left = self.cur.1 + 1 - room;
        }
    }

    /// The width of the line numbers and the space after them.
    fn gutter(&self) -> usize {
        self.lines.len().to_string().len() + 2
    }

    /// The source is about to change: what it is now is kept for `u`, and the set page
    /// is out of date.
    fn changing(&mut self) {
        self.undo.push((self.lines.clone(), self.cur));
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.set_for = 0;
    }

    /// Put `text` in at `at`, and say where it ends.
    fn insert_at(&mut self, at: (usize, usize), text: &str) -> (usize, usize) {
        let split = self.byte(at.0, at.1);
        let tail = self.lines[at.0].split_off(split);
        let mut parts = text.split('\n');
        self.lines[at.0].push_str(parts.next().unwrap_or(""));
        let mut end = at.0;
        for part in parts {
            end += 1;
            self.lines.insert(end, part.to_string());
        }
        let col = self.len(end);
        self.lines[end].push_str(&tail);
        (end, col)
    }

    /// The text from `from` to `to`, both counted, a line break for each line's end.
    fn text_between(&self, from: (usize, usize), to: (usize, usize)) -> String {
        if from.0 == to.0 {
            return self.lines[from.0].chars().skip(from.1).take(to.1 + 1 - from.1).collect();
        }
        let mut out: String = self.lines[from.0].chars().skip(from.1).collect();
        for line in &self.lines[from.0 + 1..to.0] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.extend(self.lines[to.0].chars().take(to.1 + 1));
        out
    }

    /// Take out the text from `from` to `to`, both counted, joining what is left of the
    /// two lines.
    fn remove_between(&mut self, from: (usize, usize), to: (usize, usize)) {
        let rest: String = self.lines[to.0].chars().skip(to.1 + 1).collect();
        let keep = self.byte(from.0, from.1);
        self.lines[from.0].truncate(keep);
        self.lines[from.0].push_str(&rest);
        self.lines.drain(from.0 + 1..=to.0);
    }

    /// The stretch marked, first end first.
    fn marked(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.cur { (self.anchor, self.cur) } else { (self.cur, self.anchor) }
    }

    // ─── moving ─────────────────────────────────────────────────────────────

    /// A key that moves the cursor, in any mode that has one. Whether it was one.
    fn moved(&mut self, k: KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let half = (self.view.1 as usize / 2).max(1);
        let typing = self.mode == Mode::Insert;
        // A word at a time, in every mode — ctrl or alt (option) with an arrow, or alt+b
        // and alt+f, as a field steps (`input::by_word`).
        if let Some(on) = super::input::by_word(&k) {
            self.cur = if on { self.space_after(self.cur) } else { self.space_before(self.cur) };
            self.clamp();
            self.want = self.cur.1;
            return true;
        }
        let across = match k.code {
            KeyCode::Left => Some(-1),
            KeyCode::Right => Some(1),
            KeyCode::Char('h') if !typing && !ctrl => Some(-1),
            KeyCode::Char('l') if !typing && !ctrl => Some(1),
            _ => None,
        };
        if let Some(by) = across {
            self.cur.1 = (self.cur.1 as isize + by).clamp(0, self.last_col(self.cur.0) as isize) as usize;
            self.want = self.cur.1;
            return true;
        }
        let down: Option<isize> = match k.code {
            KeyCode::Down => Some(1),
            KeyCode::Up => Some(-1),
            KeyCode::PageDown => Some(2 * half as isize),
            KeyCode::PageUp => Some(-2 * (half as isize)),
            KeyCode::Char('d') if ctrl => Some(half as isize),
            KeyCode::Char('u') if ctrl => Some(-(half as isize)),
            KeyCode::Char('j') if !typing && !ctrl => Some(1),
            KeyCode::Char('k') if !typing && !ctrl => Some(-1),
            _ => None,
        };
        if let Some(by) = down {
            self.cur.0 = (self.cur.0 as isize + by).clamp(0, self.lines.len() as isize - 1) as usize;
            self.cur.1 = self.want.min(self.last_col(self.cur.0));
            return true;
        }
        match k.code {
            KeyCode::Home => self.cur.1 = 0,
            KeyCode::End => self.cur.1 = self.last_col(self.cur.0),
            _ if typing || ctrl => return false,
            KeyCode::Char('0') => self.cur.1 = 0,
            KeyCode::Char('$') => self.cur.1 = self.last_col(self.cur.0),
            KeyCode::Char('^') => self.cur.1 = self.lines[self.cur.0].chars().position(|c| !c.is_whitespace()).unwrap_or(0),
            KeyCode::Char('G') => self.cur = (self.lines.len() - 1, 0),
            KeyCode::Char('w') => self.cur = self.word_after(self.cur),
            KeyCode::Char('b') => self.cur = self.word_before(self.cur),
            KeyCode::Char('g') if self.pending == Some('g') => {
                self.pending = None;
                self.cur = (0, 0);
            }
            KeyCode::Char('g') if self.pending.is_none() => {
                self.pending = Some('g');
                return true;
            }
            _ => return false,
        }
        self.clamp();
        self.want = self.cur.1;
        true
    }

    /// The start of the next word, words being what spaces part — what option+→ goes to
    /// in a field (`Input`), so it goes to the same in a note. Past the end of the last
    /// word on a line where nothing follows it, and at a line's end on to the next line's
    /// first word. `w` keeps vi's words, which stop at a mark.
    fn space_after(&self, (mut line, mut col): (usize, usize)) -> (usize, usize) {
        let chars = |line: usize| self.lines[line].chars().collect::<Vec<char>>();
        let mut row = chars(line);
        if col >= row.len() && line + 1 < self.lines.len() {
            (line, col, row) = (line + 1, 0, chars(line + 1));
        } else {
            while col < row.len() && !row[col].is_whitespace() {
                col += 1;
            }
        }
        while col < row.len() && row[col].is_whitespace() {
            col += 1;
        }
        (line, col)
    }

    /// The start of this word, or of the one before where the cursor is at a word's
    /// start: [`State::space_after`] the other way, and from a line's start back to the
    /// last word of the line above.
    fn space_before(&self, (mut line, mut col): (usize, usize)) -> (usize, usize) {
        if col == 0 && line > 0 {
            (line, col) = (line - 1, self.len(line - 1));
        }
        let row: Vec<char> = self.lines[line].chars().collect();
        col = col.min(row.len());
        while col > 0 && row[col - 1].is_whitespace() {
            col -= 1;
        }
        while col > 0 && !row[col - 1].is_whitespace() {
            col -= 1;
        }
        (line, col)
    }

    /// What kind of character is at a place, for `w` and `b`: a word's, a mark's, or space.
    fn class(&self, at: (usize, usize)) -> u8 {
        match self.lines[at.0].chars().nth(at.1) {
            None => 0,
            Some(c) if c.is_whitespace() => 0,
            Some(c) if c.is_alphanumeric() || c == '_' => 1,
            Some(_) => 2,
        }
    }

    /// The start of the next word: past the rest of this one and the space after it, on
    /// to the next line where this one ends.
    fn word_after(&self, from: (usize, usize)) -> (usize, usize) {
        let (mut line, mut col) = from;
        let kind = self.class(from);
        while kind != 0 && col < self.len(line) && self.class((line, col)) == kind {
            col += 1;
        }
        loop {
            while col < self.len(line) && self.class((line, col)) == 0 {
                col += 1;
            }
            if col < self.len(line) || line + 1 == self.lines.len() {
                return (line, col.min(self.len(line).saturating_sub(1)));
            }
            (line, col) = (line + 1, 0);
            if self.len(line) == 0 {
                return (line, 0);
            }
        }
    }

    /// The start of this word, or of the one before if the cursor is on its start.
    fn word_before(&self, from: (usize, usize)) -> (usize, usize) {
        let (mut line, mut col) = from;
        loop {
            if col == 0 {
                if line == 0 {
                    return (0, 0);
                }
                line -= 1;
                col = self.len(line);
                if col == 0 {
                    return (line, 0);
                }
            }
            col -= 1;
            if self.class((line, col)) != 0 {
                break;
            }
        }
        let kind = self.class((line, col));
        while col > 0 && self.class((line, col - 1)) == kind {
            col -= 1;
        }
        (line, col)
    }

    // ─── keys ───────────────────────────────────────────────────────────────

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        if self.cmd.is_some() {
            return self.cmd_key(k);
        }
        self.said = None;
        match self.mode {
            Mode::Read => return self.read_key(k),
            Mode::Insert => self.insert_key(k),
            Mode::Normal => self.normal_key(k),
            Mode::Visual => self.visual_key(k),
        }
        Outcome::Stay
    }

    fn read_key(&mut self, k: KeyEvent) -> Outcome {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let (rows, page) = (self.rows.len(), self.view.1 as usize);
        let last = rows.saturating_sub(page);
        let half = (page / 2).max(1);
        let pending = self.pending.take();
        match k.code {
            KeyCode::Char('q') => return self.close(false),
            // Read, and nothing in hand: esc is back to the diagram, the page left open.
            KeyCode::Esc => return Outcome::Leave,
            KeyCode::Char(':') => self.cmd = Some(Default::default()),
            KeyCode::Char('d') if ctrl => self.top = (self.top + half).min(last),
            KeyCode::Char('u') if ctrl => self.top = self.top.saturating_sub(half),
            KeyCode::Char('j') | KeyCode::Down => self.top = (self.top + 1).min(last),
            KeyCode::Char('k') | KeyCode::Up => self.top = self.top.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.top = (self.top + page).min(last),
            KeyCode::PageUp => self.top = self.top.saturating_sub(page),
            KeyCode::Char('G') | KeyCode::End => self.top = last,
            KeyCode::Home => self.top = 0,
            KeyCode::Char('g') if pending == Some('g') => self.top = 0,
            KeyCode::Char('g') => self.pending = Some('g'),
            // Turned over to its source, the cursor on the line the top of the page was
            // set from: what was being read is what is under the hand.
            KeyCode::Char('i' | 'e') | KeyCode::Enter => {
                let from = self.rows.get(self.top).map_or(0, |r| r.from);
                self.mode = Mode::Normal;
                self.cur = (from.min(self.lines.len() - 1), 0);
                self.want = 0;
                self.top = self.cur.0;
            }
            _ => {}
        }
        Outcome::Stay
    }

    fn normal_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let pending = self.pending;
        if self.moved(k) {
            return;
        }
        self.pending = None;
        match k.code {
            // Back to the page, set again from what is typed, at the line the cursor is on.
            KeyCode::Esc => {
                self.mode = Mode::Read;
                self.show = Some(self.cur.0);
            }
            KeyCode::Char(':') => self.cmd = Some(Default::default()),
            _ if ctrl => {}
            KeyCode::Char('i') => self.begin_insert(self.cur.1),
            KeyCode::Char('a') => self.begin_insert((self.cur.1 + 1).min(self.len(self.cur.0))),
            KeyCode::Char('I') => self.begin_insert(self.lines[self.cur.0].chars().position(|c| !c.is_whitespace()).unwrap_or(0)),
            KeyCode::Char('A') => self.begin_insert(self.len(self.cur.0)),
            KeyCode::Char(c @ ('o' | 'O')) => {
                self.changing();
                let at = self.cur.0 + usize::from(c == 'o');
                self.lines.insert(at, String::new());
                self.cur = (at, 0);
                self.mode = Mode::Insert;
            }
            KeyCode::Char('v') => {
                self.mode = Mode::Visual;
                self.anchor = self.cur;
            }
            KeyCode::Char('x') | KeyCode::Delete if self.len(self.cur.0) > 0 => {
                self.changing();
                self.yanked = (self.text_between(self.cur, self.cur), false);
                self.remove_between(self.cur, self.cur);
                self.clamp();
            }
            KeyCode::Char('d') if pending == Some('d') => {
                self.changing();
                self.yanked = (self.lines.remove(self.cur.0), true);
                if self.lines.is_empty() {
                    self.lines.push(String::new());
                }
                self.clamp();
            }
            KeyCode::Char('y') if pending == Some('y') => {
                self.yanked = (self.lines[self.cur.0].clone(), true);
                self.said = Some(("1 line copied — p puts it under the cursor's line".into(), false));
            }
            KeyCode::Char(c @ ('d' | 'y')) => self.pending = Some(c),
            KeyCode::Char('p') if !self.yanked.0.is_empty() || self.yanked.1 => {
                self.changing();
                let (text, lines) = self.yanked.clone();
                if lines {
                    self.lines.insert(self.cur.0 + 1, text);
                    self.cur = (self.cur.0 + 1, 0);
                } else {
                    let at = (self.cur.0, (self.cur.1 + 1).min(self.len(self.cur.0)));
                    let end = self.insert_at(at, &text);
                    self.cur = (end.0, end.1.saturating_sub(1));
                }
                self.clamp();
            }
            KeyCode::Char('u') => match self.undo.pop() {
                Some((lines, cur)) => {
                    (self.lines, self.cur) = (lines, cur);
                    self.set_for = 0;
                    self.clamp();
                }
                None => self.said = Some(("nothing to undo".into(), true)),
            },
            _ => {}
        }
        self.want = self.cur.1;
    }

    fn begin_insert(&mut self, col: usize) {
        self.changing();
        self.mode = Mode::Insert;
        self.cur.1 = col;
        self.want = col;
    }

    fn insert_key(&mut self, k: KeyEvent) {
        if self.moved(k) {
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        self.set_for = 0;
        match k.code {
            // The cursor steps back onto the last thing typed, as vi's does.
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.cur.1 = self.cur.1.saturating_sub(1);
                self.clamp();
            }
            KeyCode::Enter => self.cur = self.insert_at(self.cur, "\n"),
            KeyCode::Tab => self.cur = self.insert_at(self.cur, TAB),
            KeyCode::Char(c) if !ctrl => self.cur = self.insert_at(self.cur, c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace if self.cur.1 > 0 => {
                let at = (self.cur.0, self.cur.1 - 1);
                self.remove_between(at, at);
                self.cur = at;
            }
            // At the start of a line: the line joins the one above.
            KeyCode::Backspace if self.cur.0 > 0 => {
                let line = self.lines.remove(self.cur.0);
                self.cur = (self.cur.0 - 1, self.len(self.cur.0 - 1));
                self.lines[self.cur.0].push_str(&line);
            }
            KeyCode::Delete if self.cur.1 < self.len(self.cur.0) => self.remove_between(self.cur, self.cur),
            _ => {}
        }
        self.want = self.cur.1;
    }

    fn visual_key(&mut self, k: KeyEvent) {
        if self.moved(k) {
            return;
        }
        self.pending = None;
        let (from, to) = self.marked();
        // The end of a line that has nothing on it is still an end to take.
        let to = (to.0, to.1.min(self.len(to.0).saturating_sub(1)));
        match k.code {
            KeyCode::Esc | KeyCode::Char('v') => self.mode = Mode::Normal,
            KeyCode::Char('y') => {
                self.yanked = (self.text_between(from, to), false);
                self.mode = Mode::Normal;
                self.cur = from;
                self.said = Some(("copied — p puts it after the cursor".into(), false));
            }
            KeyCode::Char('d' | 'x') | KeyCode::Delete => {
                self.changing();
                self.yanked = (self.text_between(from, to), false);
                self.remove_between(from, to);
                self.mode = Mode::Normal;
                self.cur = from;
                self.clamp();
            }
            _ => {}
        }
        self.want = self.cur.1;
    }

    /// The command line being typed, if one is: its field, for a click to put the
    /// cursor in.
    pub fn typed_field(&mut self) -> Option<&mut super::input::Input> {
        self.cmd.as_mut()
    }

    /// Whether the command line is being typed.
    pub fn typing_command(&self) -> bool {
        self.cmd.is_some()
    }

    /// The command line: `w`, `q`, `wq` (or `x`), `q!`.
    fn cmd_key(&mut self, k: KeyEvent) -> Outcome {
        let Some(typed) = &mut self.cmd else { return Outcome::Stay };
        match k.code {
            // The arrows along the line, home, end and delete are its cursor's.
            _ if typed.key(k) => {}
            KeyCode::Esc => self.cmd = None,
            // With nothing left to take, backspace puts the line away.
            KeyCode::Backspace if typed.is_empty() => self.cmd = None,
            KeyCode::Backspace => typed.pop(),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => typed.push(c),
            KeyCode::Enter => {
                let line = self.cmd.take().map(|typed| typed.to_string()).unwrap_or_default();
                return match line.trim() {
                    "" => Outcome::Stay,
                    "w" => {
                        self.write();
                        Outcome::Stay
                    }
                    "wq" | "x" => match self.write() {
                        true => Outcome::Close,
                        false => Outcome::Stay,
                    },
                    "q" => self.close(false),
                    "q!" => self.close(true),
                    other => {
                        self.said = Some((format!("{other:?} is not a command here — :w saves, :q closes, :wq both, :q! closes without saving"), true));
                        Outcome::Stay
                    }
                };
            }
            _ => {}
        }
        Outcome::Stay
    }

    /// Say why something was refused, on the page's own line: the app's quit, held back
    /// over what is typed here and not saved.
    pub fn refuse(&mut self, why: String) {
        self.cmd = None;
        self.said = Some((why, true));
    }

    /// The ✕ on the page's tab: close it, as `:q` would — and as `:q` is, refused over
    /// changes that are not saved.
    pub fn ask_close(&mut self) -> Outcome {
        self.cmd = None;
        self.close(false)
    }

    /// Close the page — refused over changes that are not saved, unless told to lose them.
    fn close(&mut self, anyway: bool) -> Outcome {
        if self.dirty() && !anyway {
            self.said = Some((format!("{} has unsaved changes — :w saves, :wq saves and closes, :q! closes without saving", self.name()), true));
            return Outcome::Stay;
        }
        Outcome::Close
    }

    /// Write the source to its file. Whether it was written.
    fn write(&mut self) -> bool {
        let text = format!("{}\n", self.lines.join("\n"));
        match crate::persistence::write_atomic(&self.path, text.as_bytes()) {
            Ok(()) => {
                self.saved = self.lines.clone();
                self.said = Some((format!("{} written — {} line{}", self.name(), self.lines.len(), if self.lines.len() == 1 { "" } else { "s" }), false));
                true
            }
            Err(e) => {
                self.said = Some((format!("{}: {e}", self.path.display()), true));
                false
            }
        }
    }

    // ─── the mouse ──────────────────────────────────────────────────────────

    /// A notch of the wheel: the page goes, and the cursor with it only as far as it has
    /// to, to stay on the screen.
    pub fn wheel(&mut self, down: bool) {
        let page = self.view.1 as usize;
        let last = match self.mode {
            Mode::Read => self.rows.len().saturating_sub(page),
            _ => self.lines.len() - 1,
        };
        self.top = if down { (self.top + NOTCH).min(last) } else { self.top.saturating_sub(NOTCH) };
        if self.mode != Mode::Read {
            self.cur.0 = self.cur.0.clamp(self.top, (self.top + page - 1).min(self.lines.len() - 1));
            self.cur.1 = self.want.min(self.last_col(self.cur.0));
        }
    }

    /// A click in the text, at a cell counted from its top left corner: the cursor goes
    /// there, in the source. Nothing while reading — there is no cursor to put.
    pub fn click(&mut self, col: u16, row: u16) {
        if self.mode == Mode::Read || self.cmd.is_some() {
            return;
        }
        let line = (self.top + row as usize).min(self.lines.len() - 1);
        let col = (self.left + (col as usize).saturating_sub(self.gutter())).min(self.last_col(line));
        self.cur = (line, col);
        self.want = col;
        if self.mode == Mode::Visual {
            return;
        }
        self.pending = None;
    }

    // ─── the mouse, where the text is edited in place ───────────────────────
    //
    // A note's words on the diagram (`State::editing`) are worked with the mouse as text
    // is in any editor: a click puts the cursor on a letter, a drag marks from there, a
    // double click marks a word, and what is typed takes the place of what is marked.
    // The caller knows where its rows are drawn and hands each press over as a place in
    // the text — a line, and a character of it. The marking is VISUAL's own `anchor` and
    // `cur`, so there is one stretch and one way of taking it out; what differs is the
    // keys, which are the caller's to give: a hand that marked with the mouse types over
    // the stretch, and `d` there is a letter.

    /// The cursor put at a place in the text, typing: any marking is let go. The start
    /// of a stretch, too, if the pointer is then dragged ([`State::mark_to`]).
    pub fn put_cursor(&mut self, at: (usize, usize)) {
        // From NORMAL this begins a stretch of typing, as `i` does: one undo step.
        if self.mode == Mode::Normal {
            self.changing();
        }
        self.mode = Mode::Insert;
        self.pending = None;
        self.cur = at;
        self.clamp();
        self.anchor = self.cur;
        self.want = self.cur.1;
    }

    /// The pointer dragged to a place with the button down: the text from where it was
    /// pressed to there is marked. Back on the place it was pressed, nothing is.
    pub fn mark_to(&mut self, at: (usize, usize)) {
        let line = at.0.min(self.lines.len() - 1);
        let to = (line, at.1.min(self.len(line)));
        self.mode = if to == self.anchor { Mode::Insert } else { Mode::Visual };
        self.cur = to;
        self.want = to.1;
    }

    /// The word at a place marked — letters and digits, or a run of marks, as `w` counts
    /// a word. On a space or an empty line there is no word, and the cursor goes there.
    pub fn mark_word(&mut self, at: (usize, usize)) {
        self.put_cursor(at);
        let (line, col) = (self.cur.0, self.cur.1.min(self.len(self.cur.0).saturating_sub(1)));
        let kind = self.class((line, col));
        if kind == 0 {
            return;
        }
        let (mut from, mut to) = (col, col);
        while from > 0 && self.class((line, from - 1)) == kind {
            from -= 1;
        }
        while to + 1 < self.len(line) && self.class((line, to + 1)) == kind {
            to += 1;
        }
        self.mode = Mode::Visual;
        self.anchor = (line, from);
        self.cur = (line, to);
        self.want = to;
    }

    /// The paragraph at a place marked: the whole of its line, from one line break to the
    /// next — a triple click. On an empty line there is nothing to mark, and the cursor
    /// goes there.
    pub fn mark_paragraph(&mut self, at: (usize, usize)) {
        self.put_cursor(at);
        let line = self.cur.0;
        let len = self.len(line);
        if len == 0 {
            return;
        }
        self.mode = Mode::Visual;
        self.anchor = (line, 0);
        self.cur = (line, len - 1);
        self.want = len - 1;
    }

    /// The stretch marked, both ends counted, first end first — an end past a line's last
    /// character brought back onto it. `None` with nothing marked, or nothing in it.
    pub fn stretch(&self) -> Option<((usize, usize), (usize, usize))> {
        if self.mode != Mode::Visual {
            return None;
        }
        let (from, to) = self.marked();
        let to = (to.0, to.1.min(self.len(to.0).saturating_sub(1)));
        (from <= to && (from.0 < to.0 || self.len(to.0) > 0)).then_some((from, to))
    }

    /// What is marked is taken out and `text` typed where it was — nothing, for a
    /// backspace. One undo step, and typing goes on after it.
    pub fn type_over(&mut self, text: &str) {
        let stretch = self.stretch();
        self.changing();
        self.mode = Mode::Insert;
        if let Some((from, to)) = stretch {
            self.remove_between(from, to);
            self.cur = from;
        }
        self.clamp();
        self.cur = self.insert_at(self.cur, text);
        self.want = self.cur.1;
    }

    /// The marking let go, the words as they were: the cursor stays where it is, in
    /// `mode` — typing, or NORMAL for `esc`.
    pub fn unmark(&mut self, mode: Mode) {
        if self.mode == Mode::Visual {
            self.mode = mode;
            self.clamp();
            self.want = self.cur.1;
        }
    }
}

// ─── setting the page ───────────────────────────────────────────────────────

/// A stretch of text in one style.
type Piece = (String, Style);

fn ink() -> Style {
    Style::new().fg(theme::t().ink)
}

fn code() -> Style {
    Style::new().fg(theme::t().sand).bg(theme::t().ground)
}

/// A line of text taken apart into its styles: `code`, **bold**, *italic*, ~~struck~~,
/// a [link](to) and an ![image](of). A mark with nothing to close it is left as typed.
fn inline(text: &str, base: Style) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Piece> = Vec::new();
    let mut plain = String::new();
    let (mut bold, mut italic, mut struck) = (false, false, false);
    let styled = |bold: bool, italic: bool, struck: bool| {
        let mut s = base;
        if bold {
            s = s.bold().fg(theme::t().bright);
        }
        if italic {
            s = s.italic();
        }
        if struck {
            s = s.crossed_out();
        }
        s
    };
    // Whether `mark` comes again after `from`: one that never closes is not a mark.
    let closes = |from: usize, mark: &[char]| chars[from..].windows(mark.len()).any(|w| w == mark);
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let two = chars.get(i + 1) == Some(&c);
        let flush = |plain: &mut String, out: &mut Vec<Piece>, style: Style| {
            if !plain.is_empty() {
                out.push((std::mem::take(plain), style));
            }
        };
        let now = styled(bold, italic, struck);
        match c {
            '\\' if i + 1 < chars.len() => {
                plain.push(chars[i + 1]);
                i += 2;
            }
            '`' => match chars[i + 1..].iter().position(|x| *x == '`') {
                Some(n) => {
                    flush(&mut plain, &mut out, now);
                    out.push((chars[i + 1..i + 1 + n].iter().collect(), code()));
                    i += n + 2;
                }
                None => {
                    plain.push(c);
                    i += 1;
                }
            },
            '*' | '_' if two && (bold || closes(i + 2, &[c, c])) => {
                flush(&mut plain, &mut out, now);
                bold = !bold;
                i += 2;
            }
            '~' if two && (struck || closes(i + 2, &['~', '~'])) => {
                flush(&mut plain, &mut out, now);
                struck = !struck;
                i += 2;
            }
            // An underscore inside a word is a name's — snake_case — and no emphasis; a
            // star with a space after it is a star.
            '*' | '_' if !two && (italic || (closes(i + 1, &[c]) && chars.get(i + 1).is_some_and(|n| !n.is_whitespace()))) && (c == '*' || !(word(i.checked_sub(1).and_then(|p| chars.get(p))) && word(chars.get(i + 1)))) => {
                flush(&mut plain, &mut out, now);
                italic = !italic;
                i += 1;
            }
            '[' | '!' => {
                let image = c == '!';
                let open = i + usize::from(image);
                let link = (chars.get(open) == Some(&'[')).then(|| chars[open..].iter().position(|x| *x == ']')).flatten().and_then(|close| {
                    let after = open + close + 1;
                    (chars.get(after) == Some(&'(')).then(|| chars[after..].iter().position(|x| *x == ')').map(|end| (open + 1..open + close, after + 1..after + end))).flatten()
                });
                match link {
                    Some((label, to)) => {
                        flush(&mut plain, &mut out, now);
                        let (label, to): (String, String) = (chars[label].iter().collect(), chars[to.clone()].iter().collect());
                        if image {
                            out.push((format!("[image: {label}]"), base.fg(theme::t().dim)));
                        } else {
                            out.push((label.clone(), base.fg(theme::t().aqua).underlined()));
                            if to != label {
                                out.push((format!(" ({to})"), base.fg(theme::t().dim)));
                            }
                        }
                        i = open + chars[open..].iter().position(|x| *x == ')').map_or(1, |p| p + 1);
                    }
                    None => {
                        plain.push(c);
                        i += 1;
                    }
                }
            }
            _ => {
                plain.push(c);
                i += 1;
            }
        }
    }
    if !plain.is_empty() {
        out.push((plain, styled(bold, italic, struck)));
    }
    out
}

/// Pieces broken into lines no wider than `width`, on spaces: the first begins with
/// `first` and the rest with `then`, so a list item's second line stands under its first
/// word and not under its bullet.
fn wrapped(pieces: &[Piece], width: usize, first: Piece, then: Piece) -> Vec<Line<'static>> {
    let wide = |s: &str| Span::raw(s.to_string()).width();
    let mut lines: Vec<Vec<Piece>> = vec![vec![first.clone()]];
    let mut used = wide(&first.0);
    let mut fresh = true;
    for (text, style) in pieces {
        for (n, word) in text.split(' ').enumerate() {
            // The space that was between two words, unless a line was broken there.
            let gap = n > 0 && !fresh;
            if word.is_empty() {
                if gap && used < width {
                    lines.last_mut().expect("one line at least").push((" ".into(), *style));
                    used += 1;
                }
                continue;
            }
            let w = wide(word);
            if !fresh && used + usize::from(gap) + w > width {
                lines.push(vec![then.clone()]);
                used = wide(&then.0);
            } else if gap {
                lines.last_mut().expect("one line at least").push((" ".into(), *style));
                used += 1;
            }
            lines.last_mut().expect("one line at least").push((word.to_string(), *style));
            used += w;
            fresh = false;
        }
    }
    lines.into_iter().map(|line| Line::from(line.into_iter().map(|(text, style)| Span::styled(text, style)).collect::<Vec<_>>())).collect()
}

/// A list item's lead: its indent, and its bullet or number as typed. `None` for a line
/// that is not one.
fn item(line: &str) -> Option<(usize, String, &str)> {
    let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum();
    let rest = line.trim_start();
    if let Some(text) = ["- ", "* ", "+ "].iter().find_map(|b| rest.strip_prefix(b)) {
        // A task: a box, ticked or not.
        let (mark, text) = match text.get(..4) {
            Some("[ ] ") => ("☐ ", &text[4..]),
            Some("[x] " | "[X] ") => ("☑ ", &text[4..]),
            _ => ("• ", text),
        };
        return Some((indent, mark.to_string(), text));
    }
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let after = &rest[digits..];
    (digits > 0 && (after.starts_with(". ") || after.starts_with(") "))).then(|| (indent, format!("{}. ", &rest[..digits]), &after[2..]))
}

/// The cells of a table's row: what is between its bars.
fn cells(line: &str) -> Vec<String> {
    line.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(|c| c.trim().to_string()).collect()
}

/// Whether a table's row is the rule under its head: bars, dashes and colons only.
fn ruled(line: &str) -> bool {
    line.contains('-') && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// What is between two columns of a table.
const BETWEEN: &str = "   ";

/// The narrowest a table's column is made, where the page has room for that: a word or
/// so. A table with more columns than the page has room for at this width runs off its
/// edge, as it always did.
const NARROWEST: usize = 6;

/// How wide each column of a table is set, for columns `natural` cells wide in `room`
/// cells: as wide as its widest cell where they all fit, and otherwise the widest are
/// narrowed to one width — the widest at which they fit — and the narrow ones are left
/// alone, so a column of short words is not broken to spare a column of sentences.
fn fitted(natural: &[usize], room: usize) -> Vec<usize> {
    let most = natural.iter().copied().max().unwrap_or(0);
    let cap = (NARROWEST.min(most)..=most).rev().find(|cap| natural.iter().map(|w| *w.min(cap)).sum::<usize>() <= room).unwrap_or(NARROWEST.min(most));
    natural.iter().map(|w| *w.min(&cap)).collect()
}

/// Pieces with every word wider than `width` cut into stretches that are not: `wrapped`
/// breaks on spaces only, and a path or an address in a table's cell has none.
fn chopped(pieces: &[Piece], width: usize) -> Vec<Piece> {
    let width = width.max(1);
    let cut = |word: &str| {
        let mut parts = vec![String::new()];
        let mut used = 0;
        for c in word.chars() {
            let w = Span::raw(c.to_string()).width();
            if used + w > width && used > 0 {
                parts.push(String::new());
                used = 0;
            }
            parts.last_mut().expect("one at least").push(c);
            used += w;
        }
        parts.join(" ")
    };
    pieces.iter().map(|(text, style)| (text.split(' ').map(cut).collect::<Vec<_>>().join(" "), *style)).collect()
}

/// The source set as a page `width` cells wide.
fn set(source: &[String], width: usize) -> Vec<Row> {
    let width = width.max(8);
    let mut rows: Vec<Row> = Vec::new();
    let plain = |text: &str, style: Style| Line::from(Span::styled(text.to_string(), style));
    let none = || (String::new(), Style::new());
    let mut i = 0;
    while i < source.len() {
        let line = &source[i];
        let trimmed = line.trim_start();
        // Code between fences: as typed, in its own colour on its own ground, never
        // wrapped — a line broken where it was not broken is different code.
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| trimmed.starts_with(f)) {
            let named = trimmed.trim_start_matches(fence).trim();
            if !named.is_empty() {
                rows.push(Row { line: plain(&format!("  {named}"), Style::new().fg(theme::t().dim)), from: i });
            }
            i += 1;
            while i < source.len() && !source[i].trim_start().starts_with(fence) {
                let shown: String = format!("  {}", source[i].replace('\t', TAB)).chars().take(width).collect();
                rows.push(Row { line: plain(&format!("{shown:<width$}"), code()), from: i });
                i += 1;
            }
            i += 1;
            continue;
        }
        if trimmed.is_empty() {
            rows.push(Row { line: Line::raw(""), from: i });
            i += 1;
            continue;
        }
        // A heading: its words, heavier the higher it is, and a rule under the first two.
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && trimmed[level..].starts_with(' ') {
            let style = match level {
                1 => Style::new().fg(theme::t().yellow).bold(),
                2 => Style::new().fg(theme::t().aqua).bold(),
                _ => Style::new().fg(theme::t().bright).bold(),
            };
            let text = trimmed[level..].trim().trim_end_matches('#').trim_end();
            let set = wrapped(&inline(text, style), width, none(), none());
            let longest = set.iter().map(Line::width).max().unwrap_or(0);
            rows.extend(set.into_iter().map(|line| Row { line, from: i }));
            if level <= 2 {
                let rule = if level == 1 { "═" } else { "─" };
                rows.push(Row { line: plain(&rule.repeat(longest.min(width)), style), from: i });
            }
            i += 1;
            continue;
        }
        // A rule across the page.
        if trimmed.len() >= 3 && ['-', '*', '_'].iter().any(|r| trimmed.chars().all(|c| c == *r || c == ' ') && trimmed.chars().filter(|c| c == r).count() >= 3) {
            rows.push(Row { line: plain(&"─".repeat(width), Style::new().fg(theme::t().dim)), from: i });
            i += 1;
            continue;
        }
        // A table: its columns as wide as their widest cell, the head heavier.
        if trimmed.starts_with('|') && source.get(i + 1).is_some_and(|next| ruled(next)) {
            let start = i;
            let mut table: Vec<(usize, Vec<String>)> = Vec::new();
            while i < source.len() && source[i].trim_start().starts_with('|') {
                if !ruled(&source[i]) {
                    table.push((i, cells(&source[i])));
                }
                i += 1;
            }
            // Each cell is set as a paragraph's words are — its marks styles — and is as
            // wide as what is read, not as what was typed.
            let table: Vec<(usize, Vec<Vec<Piece>>)> = table.into_iter().map(|(from, row)| (from, row.iter().map(|cell| inline(cell, if from == start { Style::new().fg(theme::t().bright).bold() } else { ink() })).collect())).collect();
            let across = |cell: &[Piece]| cell.iter().map(|(text, _)| Span::raw(text.as_str()).width()).sum::<usize>();
            let columns = table.iter().map(|(_, row)| row.len()).max().unwrap_or(0);
            let natural: Vec<usize> = (0..columns).map(|c| table.iter().filter_map(|(_, row)| row.get(c)).map(|cell| across(cell)).max().unwrap_or(0)).collect();
            let wide = fitted(&natural, width.saturating_sub(BETWEEN.len() * columns.saturating_sub(1)));
            // A table too wide for the page has its widest columns narrowed and their
            // cells wrapped, a row of the table then several of the page. (A row was cut
            // at the page's edge, and what was past it could not be read at all.) Its
            // rows are then set a line apart, so that it is seen where each ends.
            let set: Vec<(usize, Vec<Vec<Line<'static>>>)> = table.iter().map(|(from, row)| (*from, wide.iter().enumerate().map(|(c, w)| wrapped(&chopped(row.get(c).map_or(&[][..], Vec::as_slice), *w), *w, none(), none())).collect())).collect();
            let apart = set.iter().any(|(_, cells)| cells.iter().any(|lines| lines.len() > 1));
            let last = set.last().map(|(from, _)| *from);
            for (from, cells) in set {
                let tall = cells.iter().map(Vec::len).max().unwrap_or(0);
                for n in 0..tall {
                    let mut spans: Vec<Span<'static>> = Vec::new();
                    for (c, lines) in cells.iter().enumerate() {
                        let line = lines.get(n).cloned().unwrap_or_default();
                        // Filled out to the column, but for the last: nothing is after it.
                        let fill = if c + 1 < cells.len() { wide[c].saturating_sub(line.width()) + BETWEEN.len() } else { 0 };
                        spans.extend(line.spans);
                        if fill > 0 {
                            spans.push(Span::raw(" ".repeat(fill)));
                        }
                    }
                    rows.push(Row { line: Line::from(spans), from });
                }
                if from == start {
                    let rule = wide.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join(BETWEEN);
                    rows.push(Row { line: plain(&rule, Style::new().fg(theme::t().dim)), from });
                } else if apart && Some(from) != last {
                    rows.push(Row { line: Line::raw(""), from });
                }
            }
            continue;
        }
        // A quote: a bar down its side, and its lines run together as a paragraph's are.
        if trimmed.starts_with('>') {
            let start = i;
            let mut text = String::new();
            while i < source.len() && source[i].trim_start().starts_with('>') {
                let part = source[i].trim_start().trim_start_matches('>').trim();
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(part);
                i += 1;
            }
            let style = Style::new().fg(theme::t().muted).italic();
            let bar = ("▎ ".to_string(), Style::new().fg(theme::t().aqua));
            rows.extend(wrapped(&inline(&text, style), width, bar.clone(), bar).into_iter().map(|line| Row { line, from: start }));
            continue;
        }
        // A list item: its bullet or its number, and the lines after it that are its own.
        if let Some((indent, mark, text)) = item(line) {
            let start = i;
            let mut text = text.to_string();
            i += 1;
            while i < source.len() && !source[i].trim().is_empty() && source[i].starts_with(' ') && item(&source[i]).is_none() {
                text.push(' ');
                text.push_str(source[i].trim());
                i += 1;
            }
            let lead = " ".repeat(indent.min(width / 2));
            let hang = " ".repeat(lead.chars().count() + mark.chars().count());
            let first = (format!("{lead}{mark}"), Style::new().fg(theme::t().aqua));
            rows.extend(wrapped(&inline(&text, ink()), width, first, (hang, Style::new())).into_iter().map(|line| Row { line, from: start }));
            continue;
        }
        // A paragraph: lines run together until one that is something else.
        let start = i;
        let mut text = String::new();
        while i < source.len() {
            let next = source[i].trim();
            let other = next.is_empty() || next.starts_with('#') || next.starts_with('>') || next.starts_with("```") || next.starts_with("~~~") || next.starts_with('|') || item(&source[i]).is_some();
            if other && i > start {
                break;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(next);
            i += 1;
        }
        rows.extend(wrapped(&inline(&text, ink()), width, none(), none()).into_iter().map(|line| Row { line, from: start }));
    }
    rows
}

// ─── the draw ───────────────────────────────────────────────────────────────

/// Where the page's text is, in a panel drawn at `area`: under the title strip, over the
/// line of keys, a column in from either side. The app asks, to fit the page before it
/// is drawn and to say where in it a click was.
pub fn text_area(area: Rect) -> Rect {
    Rect { x: area.x + 1, y: area.y + 1, width: area.width.saturating_sub(2), height: area.height.saturating_sub(2) }
}

/// What a click on the pane's strip lands on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// A page's tab: turn to it.
    Tab(usize),
    /// The ✕ at the end of a page's tab: close it.
    Close(usize),
}

/// The ✕ a tab ends in, which closes it: where a hand on the mouse looks for that.
pub const CLOSE: &str = "✕";

/// The pane: its pages as tabs along the top, and the one in front under them.
pub struct Page<'a> {
    pub state: &'a State,
    /// Every page open, by name, and whether it has changes to save.
    pub tabs: &'a [(String, bool)],
    /// Which of them `state` is.
    pub on: usize,
    /// Whether the pane has the keys. Without them it is drawn quiet: the cursor that
    /// the next key moves is on the diagram.
    pub focused: bool,
    /// Where each tab was drawn, for a click to turn to it: written by this draw.
    pub drawn: &'a std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl Widget for Page<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        if area.width == 0 || area.height < 3 {
            return;
        }
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                buf[(x, y)].reset();
                buf[(x, y)].set_bg(theme::t().panel);
            }
        }
        // The strip: a tab for each page — its file, a dot while it has changes to save —
        // the one in front in the mode's colour, and the mode at the strip's end. Without
        // the keys the colour is put away: grey says the next key is the diagram's.
        let accent = if self.focused { s.mode.colour() } else { theme::t().muted };
        let strip = Style::new().fg(theme::t().inverse).bg(accent).bold();
        for x in area.x..area.right() {
            buf[(x, area.y)].set_bg(theme::t().hover);
        }
        let mode = format!(" {} ", s.mode.name());
        let mode_w = mode.chars().count() as u16;
        let mut drawn = self.drawn.borrow_mut();
        drawn.clear();
        let mut x = area.x;
        for (i, (name, dirty)) in self.tabs.iter().enumerate() {
            let tab = format!(" {name}{} {CLOSE} ", if *dirty { " ●" } else { "" });
            let room = area.right().saturating_sub(x + mode_w);
            let whole = tab.chars().count() as u16;
            let w = whole.min(room);
            if w < 6 {
                break;
            }
            let style = if i == self.on { strip } else { Style::new().fg(theme::t().muted).bg(theme::t().hover) };
            buf.set_stringn(x, area.y, &tab, w as usize, style);
            // The ✕ and the space either side of it close the page; the rest of the tab
            // turns to it. A tab cut short by the strip's end has no ✕ to press.
            let name_w = if w == whole { w - 3 } else { w };
            drawn.push((Rect { x, y: area.y, width: name_w, height: 1 }, Hit::Tab(i)));
            if w == whole {
                drawn.push((Rect { x: x + name_w, y: area.y, width: 3, height: 1 }, Hit::Close(i)));
            }
            x += w;
        }
        let title = x - area.x;
        if area.width > mode_w + title {
            buf.set_string(area.right() - mode_w, area.y, mode, strip);
        }
        // The line along the bottom: what is being typed after `:`, or what the last
        // command said, or the keys of the mode.
        let foot = area.bottom() - 1;
        let (line, style) = match (&s.cmd, &s.said) {
            // The line itself is painted after the prompt, once the row is written.
            (Some(_), _) => (CMD.to_string(), Style::new().fg(theme::t().ink)),
            (None, Some((said, true))) => (format!(" {said} "), Style::new().fg(theme::t().inverse).bg(theme::t().red).bold()),
            (None, Some((said, false))) => (format!(" {said} "), Style::new().fg(theme::t().bright)),
            (None, None) => (format!(" {}", s.mode.keys()), Style::new().fg(theme::t().dim)),
        };
        buf.set_stringn(area.x, foot, line, area.width as usize, style.bg(match (&s.cmd, &s.said) {
            (None, Some((_, true))) => theme::t().red,
            _ => theme::t().panel,
        }));
        if let Some(typed) = &s.cmd {
            let from = area.x + CMD.chars().count() as u16;
            typed.paint(buf, from, foot, area.right().saturating_sub(from) as usize, super::input::typed().bg(theme::t().panel));
        }
        let text = text_area(area);
        if s.mode == Mode::Read {
            for (n, row) in s.rows.iter().skip(s.top).take(text.height as usize).enumerate() {
                buf.set_line(text.x, text.y + n as u16, &row.line, text.width);
            }
            // How far down the page this is, at the end of the strip's own row of text.
            if s.rows.len() > text.height as usize {
                let seen = ((s.top + text.height as usize).min(s.rows.len()) * 100 / s.rows.len()).min(100);
                let at = format!(" {seen}% ");
                let w = at.chars().count() as u16;
                if area.width > mode_w + w + title {
                    buf.set_string(area.right() - mode_w - w, area.y, at, Style::new().fg(theme::t().muted).bg(theme::t().hover));
                }
            }
            return;
        }
        // The source: a number to each line, the line from the first column on screen,
        // the stretch marked on its own ground, and the cursor.
        let gutter = s.gutter();
        let room = (text.width as usize).saturating_sub(gutter);
        let marked = (s.mode == Mode::Visual).then(|| s.marked());
        let mut fenced = s.lines[..s.top].iter().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1;
        for (n, line) in s.lines.iter().enumerate().skip(s.top).take(text.height as usize) {
            let y = text.y + (n - s.top) as u16;
            let number = format!("{:>w$}  ", n + 1, w = gutter - 2);
            buf.set_stringn(text.x, y, number, text.width as usize, Style::new().fg(if n == s.cur.0 { theme::t().muted } else { theme::t().dim }));
            // What kind of line it is tints it: a hand in the source wants to find the
            // headings and step over the code.
            let fence = line.trim_start().starts_with("```");
            let style = match () {
                _ if fence || fenced => Style::new().fg(theme::t().sand),
                _ if line.starts_with('#') => Style::new().fg(theme::t().bright).bold(),
                _ if line.trim_start().starts_with('>') => Style::new().fg(theme::t().muted),
                _ => ink(),
            };
            if fence {
                fenced = !fenced;
            }
            let x0 = text.x + gutter as u16;
            let len = line.chars().count();
            for (col, c) in line.chars().enumerate().skip(s.left).take(room) {
                let cell = &mut buf[(x0 + (col - s.left) as u16, y)];
                cell.set_char(if c == '\t' { ' ' } else { c }).set_style(style);
                if marked.is_some_and(|(from, to)| (n, col) >= from && (n, col) <= to) {
                    cell.set_bg(theme::t().hover);
                }
            }
            // The cursor: a block in the mode's colour — on the character, or past the
            // end of the line where the next one typed will go.
            if n == s.cur.0 && self.focused && s.cmd.is_none() && s.cur.1 >= s.left && s.cur.1 - s.left < room.max(1) {
                let cell = &mut buf[(x0 + (s.cur.1 - s.left) as u16, y)];
                if s.cur.1 >= len {
                    cell.set_char(' ');
                }
                cell.set_style(Style::new().fg(theme::t().inverse).bg(accent));
            }
        }
    }
}

/// What the page's command line begins with.
const CMD: &str = " :";

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "# Orders\n\nHow an order is *taken*, **billed** and `shipped`: see [the model](orders.json).\n\n## Steps\n\n- [x] take the order\n- [ ] bill it,\n  and say so\n1. ship\n\n> A quote\n> on two lines.\n\n```sh\nshapes   orders.json\n```\n\n| layer | owner |\n|-------|-------|\n| data  | Ana   |\n\nsnake_case and 2 * 3 stay as typed.\n";

    fn page() -> State {
        let mut st = State::of(PathBuf::from("/notes/orders.md"), PAGE);
        st.fit(60, 10);
        st
    }

    fn press(st: &mut State, keys: &str) -> Outcome {
        let mut last = Outcome::Stay;
        for c in keys.chars() {
            let (code, mods) = match c {
                '\n' => (KeyCode::Enter, KeyModifiers::NONE),
                '\x1b' => (KeyCode::Esc, KeyModifiers::NONE),
                '\x04' => (KeyCode::Char('d'), KeyModifiers::CONTROL),
                '\x15' => (KeyCode::Char('u'), KeyModifiers::CONTROL),
                '\x08' => (KeyCode::Backspace, KeyModifiers::NONE),
                c => (KeyCode::Char(c), KeyModifiers::NONE),
            };
            last = st.key(KeyEvent::new(code, mods));
            st.fit(60, 10);
        }
        last
    }

    fn shown(st: &State) -> Vec<String> {
        st.rows.iter().map(|r| r.line.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect()
    }

    fn drawn(st: &State, w: u16, h: u16) -> Vec<String> {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        let tabs = [(st.name(), st.dirty())];
        Page { state: st, tabs: &tabs, on: 0, focused: true, drawn: &Default::default() }.render(area, &mut buf);
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>().trim_end().to_string()).collect()
    }

    #[test]
    fn the_page_is_set_as_it_is_meant_to_be_read_and_not_as_it_was_typed() {
        let st = page();
        let rows = shown(&st);
        let has = |want: &str| rows.iter().any(|r| r == want);
        for want in ["Orders", "══════", "Steps", "─────", "☑ take the order", "☐ bill it, and say so", "1. ship", "▎ A quote on two lines.", "  sh", "  shapes   orders.json", "layer   owner", "─────   ─────", "data    Ana", "snake_case and 2 * 3 stay as typed."] {
            assert!(has(want), "{want:?} in {rows:#?}");
        }
        assert!(has("How an order is taken, billed and shipped: see the model"), "the marks are gone and the words are styled: {rows:#?}");
        assert!(!rows.iter().any(|r| r.contains('#') || r.contains("```") || r.contains("**") || r.contains("|--")), "{rows:#?}");
        // The marks became styles.
        let styles: Vec<(String, Style)> = st.rows.iter().flat_map(|r| r.line.spans.iter().map(|s| (s.content.to_string(), s.style))).collect();
        let style = |word: &str| styles.iter().find(|(text, _)| text == word).unwrap_or_else(|| panic!("{word}")).1;
        assert!(style("billed").add_modifier.contains(Modifier::BOLD) && style("taken").add_modifier.contains(Modifier::ITALIC));
        assert_eq!(style("shipped"), code());
        assert!(style("model").add_modifier.contains(Modifier::UNDERLINED));
        // A paragraph is broken to the width, on spaces, and a row knows its source line.
        let narrow = set(&st.lines, 24);
        assert!(narrow.iter().all(|r| r.line.width() <= 24), "{:?}", narrow.iter().map(|r| r.line.width()).collect::<Vec<_>>());
        assert_eq!(narrow.iter().filter(|r| r.from == 2).count(), 3, "the paragraph on three rows, all from its line");
    }

    /// A row of a table was cut at the page's edge, and what was past it was not shown.
    #[test]
    fn a_table_wider_than_the_page_wraps_its_cells_and_cuts_nothing() {
        let source: Vec<String> = "| kind | what it is for |\n|---|---|\n| node | a machine that software **runs on**, real or virtual |\n| api | `https://example.test/a/very/long/address/with/no/space` |\n".lines().map(String::from).collect();
        let text = |rows: &[Row]| rows.iter().map(|r| r.line.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect::<Vec<_>>();
        // Wide enough, it is a row a row and nothing between them.
        let wide = text(&set(&source, 100));
        assert_eq!(wide.len(), 4, "{wide:#?}");
        assert_eq!(wide[2], "node   a machine that software runs on, real or virtual");
        // Narrow, no row is wider than the page, and every word is still there.
        let rows = set(&source, 30);
        assert!(rows.iter().all(|r| r.line.width() <= 30), "{:#?}", text(&rows));
        let narrow = text(&rows);
        let said: String = narrow.iter().flat_map(|r| r.split_whitespace()).collect();
        for want in ["kind", "whatitisfor", "amachinethatsoftwarerunson,realorvirtual", "https://example.test/a/very/long/address/with/no/space"] {
            assert!(said.contains(want), "{want:?} in {narrow:#?}");
        }
        // The short column is left as wide as it was, and a wrapped cell's lines stand
        // under its first, in its own column.
        assert_eq!(narrow[2], "node   a machine that software");
        assert_eq!(narrow[3], "       runs on, real or");
        // Its rows are a line apart once one of them is several, and a row knows its line.
        assert!(narrow.iter().any(String::is_empty) && rows.iter().filter(|r| r.from == 2).count() >= 3, "{narrow:#?}");
        // The marks in a cell are styles, as in a paragraph.
        let bold = rows.iter().flat_map(|r| r.line.spans.iter()).find(|s| s.content == "runs").expect("set");
        assert!(bold.style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn reading_it_is_scrolled_by_the_keys_and_the_wheel_and_stops_at_either_end() {
        let mut st = page();
        let last = st.rows.len() - 10;
        assert_eq!((st.mode(), st.top), (Mode::Read, 0));
        press(&mut st, "j");
        assert_eq!(st.top, 1);
        press(&mut st, "\x04");
        assert_eq!(st.top, 6, "half a page down");
        press(&mut st, "\x15\x15\x15");
        assert_eq!(st.top, 0, "and up, no further than the top");
        st.wheel(true);
        assert_eq!(st.top, NOTCH);
        press(&mut st, "G");
        assert_eq!(st.top, last);
        st.wheel(true);
        press(&mut st, "j\x04");
        assert_eq!(st.top, last, "nor past the end");
        press(&mut st, "gg");
        assert_eq!(st.top, 0);
        // The strip says the file, the mode and how far down; the foot, the keys.
        let out = drawn(&st, 62, 12);
        assert!(out[0].starts_with(" orders.md") && out[0].ends_with("READ") && out[0].contains('%'), "{:?}", out[0]);
        assert!(out[11].contains("i edit") && out[1].contains("Orders"), "{out:#?}");
        // esc gives the keys back and leaves the page open; q closes it.
        assert_eq!(press(&mut st, "\x1b"), Outcome::Leave);
        assert_eq!(press(&mut st, "q"), Outcome::Close);
    }

    #[test]
    fn i_turns_it_over_to_its_source_where_normal_moves_and_insert_types() {
        let mut st = page();
        press(&mut st, "jjjj");
        let from = st.rows[st.top].from;
        press(&mut st, "i");
        assert_eq!((st.mode(), st.cur), (Mode::Normal, (from, 0)), "on the line the top of the page was set from");
        // Moving: by the character, the word, the line and the ends.
        press(&mut st, "gg");
        assert_eq!(st.cur, (0, 0));
        press(&mut st, "w");
        assert_eq!(st.cur, (0, 2), "past the # to the word");
        press(&mut st, "$");
        assert_eq!(st.cur, (0, 7));
        press(&mut st, "jj0ww");
        assert_eq!(st.cur, (2, 7));
        press(&mut st, "b");
        assert_eq!(st.cur, (2, 4));
        press(&mut st, "G");
        assert_eq!(st.cur.0, st.lines.len() - 1);
        // Typing: letters in INSERT are letters, and esc is back to moving.
        press(&mut st, "ggA!");
        assert_eq!((st.mode(), st.lines[0].as_str()), (Mode::Insert, "# Orders!"));
        press(&mut st, "\nj and k\x08\x08\x08\x08\x08\x08x");
        assert_eq!((st.lines[0].as_str(), st.lines[1].as_str()), ("# Orders!", "jx"));
        press(&mut st, "\x1b");
        assert_eq!((st.mode(), st.cur), (Mode::Normal, (1, 1)));
        assert!(st.dirty());
        // A new line under, and one over; and the lines are joined again by backspace.
        press(&mut st, "obelow\x1bOabove\x1b");
        assert_eq!(&st.lines[1..4], ["jx", "above", "below"]);
        press(&mut st, "0i\x08\x1b");
        assert_eq!(st.lines[1], "jxabove");
        // u goes back a change at a time, to the page as it was read.
        for _ in 0..20 {
            press(&mut st, "u");
        }
        assert!(!st.dirty(), "{:?}", &st.lines[..4]);
        assert!(matches!(&st.said, Some((m, true)) if m == "nothing to undo"));
        // The strip and the foot say which mode it is, and the cursor's line is numbered.
        press(&mut st, "ggi");
        let out = drawn(&st, 62, 12);
        assert!(out[0].ends_with("INSERT") && out[1].starts_with("  1  # Orders") && out[11].contains("esc normal"), "{out:#?}");
        // esc from NORMAL is the page again, set from what is there now, at that line.
        press(&mut st, "X\x1bGk\x1b");
        assert_eq!(st.mode(), Mode::Read);
        assert!(shown(&st).contains(&"XOrders".to_string()) || shown(&st).iter().any(|r| r.contains("X# Orders")), "set again from the source: {:?}", shown(&st));
    }

    #[test]
    fn a_stretch_is_marked_copied_and_deleted_and_lines_are_by_dd_yy_and_p() {
        let mut st = State::of(PathBuf::from("/notes/x.md"), "one two three\nfour\nfive");
        st.fit(40, 10);
        press(&mut st, "iwvw");
        assert_eq!((st.mode(), st.marked()), (Mode::Visual, ((0, 4), (0, 8))));
        press(&mut st, "hy");
        assert_eq!((st.mode(), st.yanked.clone(), st.cur), (Mode::Normal, ("two ".to_string(), false), (0, 4)));
        press(&mut st, "$p");
        assert_eq!(st.lines[0], "one two threetwo ");
        // Marked across lines and deleted: what is left of the two is one line.
        press(&mut st, "0wvjd");
        assert_eq!(st.text(), "one \nfive");
        press(&mut st, "u");
        assert_eq!(st.text(), "one two threetwo \nfour\nfive");
        // Whole lines.
        press(&mut st, "ggjddp");
        assert_eq!(st.text(), "one two threetwo \nfive\nfour");
        press(&mut st, "yyp");
        assert_eq!(st.text(), "one two threetwo \nfive\nfour\nfour");
        press(&mut st, "ggx");
        assert_eq!(st.lines[0], "ne two threetwo ");
        // The last line deleted leaves a page of one empty line, not none.
        for _ in 0..6 {
            press(&mut st, "dd");
        }
        assert_eq!(st.lines, [""]);
        // A click puts the cursor where it lands, past the numbers.
        let mut st = page();
        press(&mut st, "i");
        st.click(st.gutter() as u16 + 3, 2);
        assert_eq!(st.cur, (2, 3));
    }

    #[test]
    fn w_writes_the_source_as_typed_and_q_is_refused_over_changes_until_they_are_saved_or_given_up() {
        let dir = std::env::temp_dir().join(format!("shapes-md-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.md");
        std::fs::write(&path, "# Notes\n\n- one\n").unwrap();
        let mut st = State::open(path.clone()).unwrap();
        st.fit(40, 10);
        assert_eq!((st.mode(), st.dirty()), (Mode::Read, false));
        press(&mut st, "iGo- two\x1b");
        assert_eq!(press(&mut st, ":q\n"), Outcome::Stay);
        assert!(matches!(&st.said, Some((m, true)) if m.starts_with("notes.md has unsaved changes")), "{:?}", st.said);
        assert_eq!(press(&mut st, "\x1bq"), Outcome::Stay, "nor by q while reading");
        assert_eq!(press(&mut st, ":w\n"), Outcome::Stay);
        assert!(!st.dirty() && matches!(&st.said, Some((m, false)) if m == "notes.md written — 4 lines"), "{:?}", st.said);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# Notes\n\n- one\n- two\n", "what was typed, and nothing reformatted");
        assert_eq!(press(&mut st, ":q\n"), Outcome::Close);
        // :wq is both; :q! gives the changes up; anything else says what there is.
        let mut st = State::open(path.clone()).unwrap();
        st.fit(40, 10);
        press(&mut st, "iddd");
        assert_eq!(press(&mut st, ":nope\n"), Outcome::Stay);
        assert!(matches!(&st.said, Some((m, true)) if m.contains("is not a command here")));
        assert_eq!(press(&mut st, ":q!\n"), Outcome::Close);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 4, "nothing written");
        let mut st = State::open(path.clone()).unwrap();
        st.fit(40, 10);
        press(&mut st, "idd");
        assert_eq!(press(&mut st, ":wq\n"), Outcome::Close);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\n- one\n- two\n");
        // A file that is not there is an empty page to type, made when it is written.
        let fresh = dir.join("new.md");
        let mut st = State::open(fresh.clone()).unwrap();
        st.fit(40, 10);
        assert_eq!(st.mode(), Mode::Normal);
        press(&mut st, "ihello\x1b");
        assert!(!fresh.exists());
        assert_eq!(press(&mut st, ":wq\n"), Outcome::Close);
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "hello\n");
        std::fs::remove_dir_all(&dir).ok();
    }
}
