//! A line of text being typed, with a cursor in it — what a field of a form is while it
//! is stepped into.
//!
//! Every field once held a `String` that was typed at its end and drew a block after
//! it: a mistake in the third word was put right by deleting back to it. This is the
//! same line with a place in it. Letters go in at the cursor, the arrows and `home` /
//! `end` move it, `delete` takes the character under it, a stretch can be marked and
//! what is typed then takes its place, and a click puts the cursor on a letter — a
//! double click marks the word.
//!
//! It is one line. Text of several lines — a note's words, a shape's name as it wraps
//! in its box — is the markdown page's editor (`markdown::State::editing`), which has
//! all of this already; do not grow this into a second one.
//!
//! A field keeps its `push` and `pop` so that the handlers that typed into a `String`
//! type into this unchanged, and it reads as the `str` it holds (`Deref`). What is new
//! in a handler is one arm: [`Input::key`], for the keys that move.
//!
//! The cursor blinks ([`blink`]): on for half a second and off for half, and on again
//! at once whenever a key or the mouse is used ([`touch`]), so that it is never off
//! where the hand has just been. The loop is woken for it by `App::caret_wait`.
//!
//! A line longer than its field is seen a field's width at a time: the part with the
//! cursor in it, until the wheel is turned sideways over it ([`wheel`]) — then the part
//! the wheel went to, with the cursor wherever it was, in sight or not. A key that moves
//! the cursor or changes the text brings the cursor back into sight. The wheel is the
//! field's wherever one is painted, the keys in it or not: a field knows where it is
//! only as it is drawn, so the wheel is left for the next draw to take ([`frame`]).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use std::cell::Cell;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::theme;

/// How long the cursor is on, and then off.
pub const BLINK: Duration = Duration::from_millis(530);

/// When a key or the mouse was last used: what the blink is timed from.
static TOUCHED: Mutex<Option<Instant>> = Mutex::new(None);

/// A key was pressed or the mouse used: the cursor is on, and its blink begins again.
pub fn touch() {
    if let Ok(mut at) = TOUCHED.lock() {
        *at = Some(Instant::now());
    }
}

fn since_touched() -> Duration {
    TOUCHED.lock().ok().and_then(|at| *at).map_or(Duration::ZERO, |at| at.elapsed())
}

/// Whether the cursor is on just now. Always, under test: what a test reads off the
/// screen is not to depend on when it looked.
pub fn blink() -> bool {
    cfg!(test) || (since_touched().as_millis() / BLINK.as_millis()).is_multiple_of(2)
}

/// How long until the cursor next turns on or off: what the loop may wait.
pub fn blink_wait() -> Duration {
    let into = since_touched().as_millis() % BLINK.as_millis();
    Duration::from_millis((BLINK.as_millis() - into) as u64).max(Duration::from_millis(20))
}

/// How many characters a notch of the wheel moves a line along its field.
pub const WHEEL: isize = 3;

thread_local! {
    /// Every field painted since the frame began that holds more than it shows: where
    /// it is, and how many cells. What [`wheel`] asks, so that a wheel turned anywhere
    /// else is still the diagram's or a list's.
    static LONG: std::cell::RefCell<Vec<(u16, u16, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The wheel turned sideways over a field and not yet taken by it: the cell, how
    /// far — characters, to the right — and whether a frame has begun since.
    static TURNED: Cell<Option<(u16, u16, isize, bool)>> = const { Cell::new(None) };
}

/// A frame is about to be drawn: no field is known to be anywhere until it is painted
/// again, and a turn of the wheel that the last frame's fields did not take is dropped —
/// the field it was over is gone, and it is not to move whatever is there next.
pub fn frame() {
    LONG.with(|long| long.borrow_mut().clear());
    TURNED.with(|turned| turned.set(turned.get().filter(|(.., seen)| !seen).map(|(col, row, by, _)| (col, row, by, true))));
}

/// The wheel turned sideways a notch at a screen cell, to the right or the left. Whether
/// it was over a field that holds more than it shows: the field moves its line along at
/// the next draw, and the turn is nobody else's. Several notches before a draw add up.
pub fn wheel(col: u16, row: u16, right: bool) -> bool {
    let over = LONG.with(|long| long.borrow().iter().copied().find(|(x, y, width)| row == *y && col >= *x && ((col - x) as usize) < *width));
    let Some((x, y, _)) = over else { return false };
    let by = if right { WHEEL } else { -WHEEL };
    // Kept by the field's own first cell: two notches over different letters of one
    // field are two notches of that field.
    TURNED.with(|turned| turned.set(Some((x, y, by + turned.get().filter(|(c, r, ..)| (*c, *r) == (x, y)).map_or(0, |(_, _, by, _)| by), false))));
    true
}

/// What the wheel has turned the field painted from (`x`, `y`), taken: once.
fn turned(x: u16, y: u16) -> Option<isize> {
    TURNED.with(|turned| {
        let (_, _, by, _) = turned.get().filter(|(col, row, ..)| (*col, *row) == (x, y))?;
        turned.set(None);
        Some(by)
    })
}

/// What is marked in text being typed, wherever it is typed: dark on the typing's green.
/// Whether a key is a step by a word, and which way: `Some(true)` on to the start of the
/// next word, `Some(false)` back to the start of this one. Ctrl or alt (option on a Mac)
/// with an arrow — and alt+b and alt+f, which are what a Mac's Terminal and iTerm2 send
/// for option+← and option+→ unless set otherwise: those came in as a `b` or an `f` with
/// alt held, and were typed. The one place it is decided, for a field ([`Input::key`])
/// and for a note's or a page's words (`markdown::State`).
pub fn by_word(k: &KeyEvent) -> Option<bool> {
    let held = k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    let alt = k.modifiers.contains(KeyModifiers::ALT) && !k.modifiers.contains(KeyModifiers::CONTROL);
    match k.code {
        KeyCode::Left if held => Some(false),
        KeyCode::Right if held => Some(true),
        KeyCode::Char('b') if alt => Some(false),
        KeyCode::Char('f') if alt => Some(true),
        _ => None,
    }
}

/// The words themselves are left as they are read — their own ink on their own ground —
/// so that what is being edited looks like what it will be, and the green is only ever
/// what is marked or where the cursor is.
///
/// (The words being typed were on a green ground themselves, bold and dark, with the
/// marked stretch in aqua and the cursor the brightest ink because green on green was
/// not seen: a note being edited was a green slab the size of its text.)
pub fn marked() -> Style {
    Style::new().fg(theme::t().inverse).bg(theme::t().green).add_modifier(Modifier::BOLD)
}

/// The words being typed, in a form's row: the ink a value is read in.
pub fn typed() -> Style {
    Style::new().fg(theme::t().ink)
}

/// The block that is the cursor, as text: where a field is written as a string and
/// styled as one, the cursor is this, put in at its place — and a space while it is
/// off, so that nothing after it moves.
pub fn caret() -> char {
    if blink() { '█' } else { ' ' }
}

/// A line of text and a cursor in it. Places are counted in characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    text: String,
    /// The character the cursor is before: nought to the length, where it is after the last.
    cur: usize,
    /// The other end of a marked stretch, if one is marked: it runs from here to the cursor.
    mark: Option<usize>,
    /// Where the text was last painted, for a click to find a letter: the screen cell of
    /// its first character shown, how many characters before that are off the left, and
    /// how many cells it has. Written by [`Input::paint`], as a dialog's `drawn` is.
    at: Cell<Option<(u16, u16, usize, usize)>>,
    /// Where the wheel left the line, once it has been turned over the field: how many
    /// characters are off the left, and whether the cursor may be out of sight — it may
    /// until a key moves it or changes the text ([`Input::follow`]). `None` in a field
    /// the wheel has not turned, which shows the part its cursor ends.
    view: Cell<Option<(usize, bool)>>,
}

impl Input {
    /// A field stepped into: what it holds, and the cursor after it.
    pub fn new(text: impl Into<String>) -> Input {
        let text = text.into();
        Input { cur: text.chars().count(), text, mark: None, at: Cell::new(None), view: Cell::new(None) }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |(b, _)| b)
    }

    /// The cursor's place.
    #[cfg(test)]
    fn cursor(&self) -> usize {
        self.cur
    }

    /// The stretch marked, first end first and the last not counted. `None` with
    /// nothing marked, or nothing in it.
    pub fn marked(&self) -> Option<(usize, usize)> {
        let mark = self.mark?;
        (mark != self.cur).then(|| (mark.min(self.cur), mark.max(self.cur)))
    }

    /// Take out what is marked, the cursor where it began. Whether anything was.
    fn take_marked(&mut self) -> bool {
        let Some((from, to)) = self.marked() else {
            self.mark = None;
            return false;
        };
        self.text.replace_range(self.byte(from)..self.byte(to), "");
        self.cur = from;
        self.mark = None;
        true
    }

    /// The cursor has been moved or the text changed: it is to be in sight again, by as
    /// little of a move of the line as shows it.
    ///
    /// A turn of the wheel still waiting for the draw came before this, and is taken
    /// first: the wheel and a key read in one go were otherwise done in the other
    /// order, and the key's letter went in out of sight.
    fn follow(&self) {
        if let Some((skip, by)) = self.at.get().and_then(|(x, y, skip, _)| Some((skip, turned(x, y)?))) {
            self.view.set(Some((skip.saturating_add_signed(by), false)));
        }
        self.view.set(self.view.get().map(|(skip, _)| (skip, false)));
    }

    /// A character typed: in at the cursor, in place of what is marked.
    pub fn push(&mut self, c: char) {
        self.follow();
        self.take_marked();
        let at = self.byte(self.cur);
        self.text.insert(at, c);
        self.cur += 1;
    }

    /// Several typed at once.
    #[cfg(test)]
    pub fn push_str(&mut self, text: &str) {
        text.chars().for_each(|c| self.push(c));
    }

    /// Backspace: what is marked, or the character before the cursor.
    pub fn pop(&mut self) {
        self.follow();
        if self.take_marked() || self.cur == 0 {
            return;
        }
        self.cur -= 1;
        let at = self.byte(self.cur);
        self.text.remove(at);
    }

    /// Everything, and the cursor at the start.
    pub fn clear(&mut self) {
        self.text.clear();
        (self.cur, self.mark) = (0, None);
        self.view.set(None);
    }

    /// The cursor put at a place, and nothing marked.
    pub fn put(&mut self, at: usize) {
        self.follow();
        self.cur = at.min(self.len());
        self.mark = None;
    }

    /// The word at a place marked — letters and digits, or a run of marks; on a space,
    /// the cursor goes there and nothing is marked.
    pub fn mark_word(&mut self, at: usize) {
        let chars: Vec<char> = self.text.chars().collect();
        let class = |c: char| if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' { 1 } else { 2 };
        let at = at.min(chars.len().saturating_sub(1));
        let Some(kind) = chars.get(at).map(|c| class(*c)).filter(|k| *k != 0) else { return self.put(at) };
        let (mut from, mut to) = (at, at + 1);
        while from > 0 && class(chars[from - 1]) == kind {
            from -= 1;
        }
        while to < chars.len() && class(chars[to]) == kind {
            to += 1;
        }
        (self.mark, self.cur) = (Some(from), to);
        self.follow();
    }

    /// A key that moves the cursor or takes a character from under it: the arrows —
    /// a word at a time as [`by_word`] says, with shift marking what is gone over — `home`,
    /// `end` and `delete`. Whether it was one; a letter and backspace are the caller's,
    /// who gives them to [`Input::push`] and [`Input::pop`].
    pub fn key(&mut self, k: KeyEvent) -> bool {
        if matches!(k.code, KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End | KeyCode::Delete) || by_word(&k).is_some() {
            self.follow();
        }
        let word = by_word(&k);
        let to = match k.code {
            _ if word == Some(false) => self.word_before(),
            _ if word == Some(true) => self.word_after(),
            // A move off a marked stretch goes to the end of it that way.
            KeyCode::Left => self.marked().filter(|_| !k.modifiers.contains(KeyModifiers::SHIFT)).map_or(self.cur.saturating_sub(1), |(from, _)| from),
            KeyCode::Right => self.marked().filter(|_| !k.modifiers.contains(KeyModifiers::SHIFT)).map_or((self.cur + 1).min(self.len()), |(_, to)| to),
            KeyCode::Home => 0,
            KeyCode::End => self.len(),
            KeyCode::Delete => {
                if !self.take_marked() && self.cur < self.len() {
                    let at = self.byte(self.cur);
                    self.text.remove(at);
                }
                return true;
            }
            _ => return false,
        };
        match k.modifiers.contains(KeyModifiers::SHIFT) {
            true => self.mark = self.mark.or(Some(self.cur)),
            false => self.mark = None,
        }
        self.cur = to;
        true
    }

    fn word_before(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut at = self.cur;
        while at > 0 && chars[at - 1].is_whitespace() {
            at -= 1;
        }
        while at > 0 && !chars[at - 1].is_whitespace() {
            at -= 1;
        }
        at
    }

    fn word_after(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut at = self.cur;
        while at < chars.len() && !chars[at].is_whitespace() {
            at += 1;
        }
        while at < chars.len() && chars[at].is_whitespace() {
            at += 1;
        }
        at
    }

    /// The text with the cursor in it as a character ([`caret`]): for a field written
    /// and styled as one string, and for a pane that shows the whole of a long one,
    /// wrapped.
    pub fn shown(&self) -> String {
        let mut out: String = self.text.chars().take(self.cur).collect();
        out.push(caret());
        out.extend(self.text.chars().skip(self.cur));
        out
    }

    /// Paint the field at a screen cell, in `width` cells: as much of it as fits with
    /// the cursor in sight, what is marked on the selection's ground, and the cursor a
    /// block on the character it is before — a block of its own after the last. Says
    /// where it was painted, for [`Input::hit`].
    pub fn paint(&self, buf: &mut Buffer, x: u16, y: u16, width: usize, style: Style) {
        self.draw(buf, x, y, width, style, true);
    }

    /// The field painted over a row it was written into: the row is set as one string
    /// with the field's words in it and a cell after them, and this paints the words
    /// again where they are — `at` cells into the row that begins at (`x`, `y`) and ends
    /// at `right` — as a field of their own on the app's ground, the cursor in them.
    /// Nothing where the row is off its panel (`bottom`) or the field off the row.
    pub fn over(&self, buf: &mut Buffer, (x, y): (u16, u16), at: usize, (right, bottom): (u16, u16)) {
        let Some(from) = x.checked_add(at as u16).filter(|from| *from < right && y < bottom) else { return };
        let width = (self.len() + 1).min((right - from) as usize);
        self.paint(buf, from, y, width, typed().bg(theme::t().ground));
    }

    /// The same of a field the keys are not in: its words, with no cursor and nothing
    /// marked, and where it was painted — so that a click on it is on a letter of it,
    /// and the dialog that turns to the field puts the cursor there.
    pub fn show(&self, buf: &mut Buffer, x: u16, y: u16, width: usize, style: Style) {
        self.draw(buf, x, y, width, style, false);
    }

    fn draw(&self, buf: &mut Buffer, x: u16, y: u16, width: usize, style: Style, live: bool) {
        let chars: Vec<char> = self.text.chars().collect();
        // The cursor's own cell is counted: after the last character it is one more.
        // `most` is as far as the line goes along: its end, and that cell, in sight.
        let most = (self.len() + 1).saturating_sub(width);
        let mut skip = match self.view.get() {
            // Never turned by the wheel: the part the cursor ends.
            None => (self.cur + 1).saturating_sub(width),
            Some((skip, true)) => skip.min(most),
            // Turned, and the cursor moved since: where the wheel left it, moved only
            // as far as puts the cursor in it.
            Some((skip, false)) => skip.min(most).min(self.cur).max((self.cur + 1).saturating_sub(width)),
        };
        if most > 0 {
            if let Some(by) = turned(x, y) {
                skip = skip.saturating_add_signed(by).min(most);
                self.view.set(Some((skip, true)));
            }
            LONG.with(|long| long.borrow_mut().push((x, y, width)));
        }
        // A line that fits again is all in sight, and has no view to keep.
        self.view.set(self.view.get().filter(|_| most > 0).map(|(_, loose)| (skip, loose)));
        self.at.set(Some((x, y, skip, width)));
        let marked = self.marked().filter(|_| live);
        let on = blink() && live;
        for cell in 0..width {
            let at = skip + cell;
            let (Some(col), true) = (x.checked_add(cell as u16), y < buf.area.bottom()) else { break };
            if col >= buf.area.right() {
                break;
            }
            let c = chars.get(at).copied().unwrap_or(' ');
            let (c, style) = match (at == self.cur && on && marked.is_none(), marked.is_some_and(|(from, to)| at >= from && at < to)) {
                // After the last letter, or on a space: a block of its own.
                (true, _) if c == ' ' => ('█', Style::new().fg(theme::t().green)),
                (true, _) => (c, self::marked()),
                (false, true) => (c, self::marked()),
                (false, false) => (c, style),
            };
            buf[(col, y)].set_char(c).set_style(style);
        }
    }

    /// The place in the text at a screen cell, where the field was last painted: the
    /// character under the cell, or the end for a cell past it. `None` off the field.
    pub fn hit(&self, col: u16, row: u16) -> Option<usize> {
        let (x, y, skip, width) = self.at.get()?;
        (row == y && col >= x && (col - x) as usize <= width).then(|| (skip + (col - x) as usize).min(self.len()))
    }

    /// All of it marked, the cursor at its end — a triple click: a field is one line, so
    /// its paragraph is the whole of it.
    pub fn mark_all(&mut self) {
        if self.text.is_empty() {
            return self.put(0);
        }
        (self.mark, self.cur) = (Some(0), self.len());
        self.follow();
    }

    /// A click on the field, the `clicks`-th of a run: the cursor on the letter under it,
    /// the word there marked on a second, all of it on a third. Whether the click was on
    /// the field at all.
    pub fn click(&mut self, col: u16, row: u16, clicks: u8) -> bool {
        let Some(at) = self.hit(col, row) else { return false };
        match clicks {
            2 => self.mark_word(at),
            3 => self.mark_all(),
            _ => self.put(at),
        }
        true
    }
}

impl std::ops::Deref for Input {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl PartialEq<str> for Input {
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}

impl PartialEq<&str> for Input {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl From<&str> for Input {
    fn from(text: &str) -> Input {
        Input::new(text)
    }
}

impl From<String> for Input {
    fn from(text: String) -> Input {
        Input::new(text)
    }
}

impl std::fmt::Display for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn typed(text: &str) -> Input {
        let mut i = Input::new("");
        text.chars().for_each(|c| i.push(c));
        i
    }

    #[test]
    fn the_wheel_turned_sideways_over_a_long_line_moves_it_along_and_a_key_brings_the_cursor_back() {
        // A field of ten cells from the third, painted as a frame paints it.
        let row = |i: &Input| {
            frame();
            let mut buf = Buffer::empty(Rect::new(0, 0, 20, 2));
            i.show(&mut buf, 2, 0, 10, Style::new());
            (2..12).map(|x| buf[(x, 0)].symbol().to_string()).collect::<String>()
        };
        let mut i = typed("abcdefghijklmnopqrstuvwxyz");
        assert_eq!(row(&i), "rstuvwxyz ", "the part the cursor ends, and its own cell after the last");
        // Off the field — past its last cell, on another row — the wheel is not its.
        assert!(!wheel(12, 0, false) && !wheel(5, 1, false) && !wheel(1, 0, false));
        // On it, a notch is three characters, and the cursor stays where it was.
        assert!(wheel(5, 0, false));
        assert_eq!((row(&i), i.cursor()), ("opqrstuvwx".to_string(), 26));
        // Notches before a draw add up, over whichever of its letters; it stops at the start.
        for col in 2..11 {
            assert!(wheel(col, 0, false));
        }
        assert_eq!(row(&i), "abcdefghij");
        // A click is on the letter that is shown there now.
        assert_eq!(i.hit(4, 0), Some(2));
        // And to the right as far as its end, no further.
        (0..20).for_each(|_| assert!(wheel(3, 0, true)));
        assert_eq!(row(&i), "rstuvwxyz ");
        // The cursor out of sight, a key that moves it brings it back — the line moved
        // only as far as shows it.
        (0..2).for_each(|_| assert!(wheel(3, 0, false)));
        assert_eq!(row(&i), "lmnopqrstu");
        assert!(i.key(key(KeyCode::Left)));
        assert_eq!((row(&i), i.cursor()), ("qrstuvwxyz".to_string(), 25));
        // The cursor put where the wheel went to leaves the line where it is, and what
        // is typed goes in there.
        (0..9).for_each(|_| assert!(wheel(3, 0, false)));
        assert_eq!(row(&i), "abcdefghij");
        i.put(3);
        i.push('-');
        assert_eq!(row(&i), "abc-defghi");
        // A turn no field took by the next frame is dropped: it moves nothing later.
        assert!(wheel(3, 0, true));
        frame();
        assert_eq!(row(&i), "abc-defghi");
        // A line that fits has nowhere to go, and the wheel there is not its.
        let short = typed("short");
        assert_eq!(row(&short), "short     ");
        assert!(!wheel(3, 0, true));
        // Cut back to fit, the long one is all in sight again.
        i.clear();
        "abc".chars().for_each(|c| i.push(c));
        assert_eq!(row(&i), "abc       ");
    }

    #[test]
    fn letters_go_in_at_the_cursor_and_the_arrows_home_end_and_delete_move_and_take() {
        let mut i = typed("no ownr");
        assert_eq!((i.as_str(), i.cursor()), ("no ownr", 7));
        // Left one, and the letter left out goes in there.
        assert!(i.key(key(KeyCode::Left)));
        i.push('e');
        assert_eq!((i.as_str(), i.cursor()), ("no owner", 7));
        // home, and typed at the start; end, and at the end.
        i.key(key(KeyCode::Home));
        i.push('X');
        i.key(key(KeyCode::End));
        i.push('!');
        assert_eq!(i.as_str(), "Xno owner!");
        // delete takes the character under the cursor, backspace the one before it.
        i.key(key(KeyCode::Home));
        i.key(key(KeyCode::Delete));
        assert_eq!((i.as_str(), i.cursor()), ("no owner!", 0));
        i.pop();
        assert_eq!(i.as_str(), "no owner!", "nothing before the start");
        i.key(key(KeyCode::End));
        i.pop();
        assert_eq!(i.as_str(), "no owner");
        // A word at a time with ctrl; neither end is gone past.
        i.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(i.cursor(), 3);
        i.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        i.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(i.cursor(), 0);
        // And with option, by either of the two things a terminal sends for it: the
        // arrow with alt, or alt+f and alt+b.
        i.key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT));
        assert_eq!(i.cursor(), 3);
        assert!(i.key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT)));
        assert_eq!(i.cursor(), 8);
        assert!(i.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT)));
        assert_eq!((i.as_str(), i.cursor()), ("no owner", 3), "a step, and no letter typed");
        // A key that is neither is not this field's.
        assert!(!i.key(key(KeyCode::Enter)) && !i.key(key(KeyCode::Char('x'))));
        assert_eq!(&*i, "no owner", "and it reads as the text it holds");
    }

    #[test]
    fn what_is_marked_is_typed_over_and_a_word_is_marked_whole() {
        let mut i = typed("the queue has no owner");
        // The word at a place, both ends found; what is typed takes its place.
        i.mark_word(5);
        assert_eq!(i.marked(), Some((4, 9)));
        i.push('l');
        i.push('o');
        i.push('g');
        assert_eq!((i.as_str(), i.cursor(), i.marked()), ("the log has no owner", 7, None));
        // On a space there is no word: the cursor goes there.
        i.mark_word(3);
        assert_eq!((i.marked(), i.cursor()), (None, 3));
        // shift and an arrow marks what is gone over; backspace takes it.
        i.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
        i.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
        assert_eq!(i.marked(), Some((3, 5)));
        i.pop();
        assert_eq!(i.as_str(), "theog has no owner");
    }

    #[test]
    fn it_is_painted_with_its_cursor_in_sight_and_a_click_finds_the_letter() {
        let area = Rect::new(0, 0, 30, 2);
        let row = |i: &Input, width: usize| {
            let mut buf = Buffer::empty(area);
            i.paint(&mut buf, 2, 1, width, Style::new());
            let text: String = (0..area.width).map(|x| buf[(x, 1)].symbol().to_string()).collect();
            let block: Vec<u16> = (0..area.width).filter(|x| buf[(*x, 1)].bg == theme::t().green || buf[(*x, 1)].symbol() == "█").collect();
            (text, block)
        };
        let _theme = theme::test_lock();
        // Short: all of it, from the cell given, and the cursor a block after the last.
        let mut i = typed("owner");
        let (text, block) = row(&i, 10);
        assert!(text.starts_with("  owner█") && block == [7], "{text:?} {block:?}");
        // The cursor inside it is a block on the letter it is before.
        i.key(key(KeyCode::Home));
        i.key(key(KeyCode::Right));
        assert_eq!(row(&i, 10).1, [3]);
        // A click on a letter puts the cursor there; past the end, at the end; off it, nothing.
        assert!(i.click(5, 1, 1) && i.cursor() == 3);
        assert!(i.click(11, 1, 1) && i.cursor() == 5);
        assert!(!i.click(5, 0, 1) && !i.click(0, 1, 1));
        // A double click marks the word, on the selection's ground, with no block.
        let mut i = typed("no owner");
        row(&i, 20);
        assert!(i.click(6, 1, 2));
        assert_eq!(i.marked(), Some((3, 8)));
        // A triple click marks all of it: a field's paragraph is the whole field.
        let mut j = typed("no owner");
        row(&j, 20);
        assert!(j.click(6, 1, 3));
        assert_eq!((j.marked(), j.cursor()), (Some((0, 8)), 8));
        let mut buf = Buffer::empty(area);
        i.paint(&mut buf, 2, 1, 20, Style::new());
        assert!((5..10).all(|x| buf[(x, 1)].bg == theme::t().green) && buf[(4, 1)].bg != theme::t().green);
        // Longer than its room, it is shown from where the cursor is still in sight —
        // its end, typed at the end — and a click counts from what is off the left.
        let i = typed("abcdefghijklmnop");
        let (text, block) = row(&i, 6);
        assert!(text.chars().skip(2).take(6).collect::<String>().starts_with("lmnop") && block == [7], "{text:?} {block:?}");
        assert_eq!(i.hit(2, 1), Some(11));
    }

    #[test]
    fn as_a_string_the_cursor_is_a_block_in_its_place() {
        let mut i = typed("ab");
        assert_eq!(i.shown(), "ab█");
        i.key(key(KeyCode::Left));
        assert_eq!(i.shown(), "a█b");
    }
}
