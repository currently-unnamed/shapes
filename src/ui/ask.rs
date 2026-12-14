//! The question dialog — what the app raises before it does something that cannot be put
//! back by carrying on: quit, close a tab or replace the session over unsaved work, delete
//! a shape, a picked set, a file, a folder or a draft, and what to do with a draft found
//! at the start.
//!
//! Each was a line on the footer once, with its answers as letters in it. A question that
//! decides whether work is kept was too easy to miss down there, and could not be answered
//! with the mouse at all — and a hand that does not know the footer is where to look never
//! saw it. Closing a tab was moved to a dialog first; this is that dialog, asked every
//! question. The letters are the ones the footer had (`y`, `n`, `s`, `r`, `d`), so the
//! answer a hand already knows still works.
//!
//! It is laid out as a dialog is anywhere else: a strip that names what it is about, the
//! question as a sentence under it, and the answers as buttons along the bottom, the one
//! `enter` gives lit. The answers were rows once, a list under a title that was also the
//! question — which read as a menu of things to do, not as something being asked.
//!
//! A question about several things at once lists them, a box to each ([`Question::checks`]):
//! the files with unsaved work before a quit, the drafts found at the start. It was going
//! to be a question a file, which is as many dialogs as there are files and no way to see
//! them together. The ticks are the dialog's ([`State::ticked`]); what a ticked row means
//! is the answer's to say — saved, restored, deleted.
//!
//! The dialog only answers, with the letter of the button that was chosen. What is asked
//! is `App::question`'s to say and what an answer does is `App::answered`'s.

use super::{chrome, theme};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;

/// As narrow as the dialog is drawn; a longer title or row of buttons widens it.
pub const WIDTH: u16 = 52;

/// As wide as a long question makes it, before the question is wrapped instead.
const WIDEST: u16 = 76;

/// The space either side of what is in the dialog: the panel's own column, and one more.
const MARGIN: u16 = 2;

/// The space between two buttons on a row.
const BETWEEN: u16 = 2;

/// How many of a question's rows are shown at once; the rest are scrolled to.
const VIEW: usize = 8;

/// The answer every question has: do nothing. `esc`, `q` and a click off the dialog give it.
pub const NO: char = 'n';

/// What is asked: the strip's few words for what it is about, the question, a line more
/// where the question cannot say it all, and the answers in the order their buttons are
/// drawn, each with its letter.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Question {
    pub title: String,
    pub asks: String,
    pub detail: Option<String>,
    /// What the question is asked of, where that is several things: a row each with a box
    /// to tick — what it is, and a few words more about it. Empty for most questions.
    pub checks: Vec<(String, String)>,
    pub rows: Vec<(char, String)>,
    /// The button the dialog opens on, which is the one `enter` gives if nothing is read:
    /// the answer that loses nothing, wherever there is one.
    pub open: usize,
}

/// A button's words: its letter, then what it does.
fn button(key: char, what: &str) -> String {
    format!(" {key}  {what} ")
}

impl Question {
    /// How wide the dialog is for this question, on a screen `most` wide: wide enough for
    /// its buttons on one row and its question on one line, where the screen and
    /// [`WIDEST`] allow.
    pub fn width(&self, most: u16) -> u16 {
        let buttons: usize = self.rows.iter().map(|(key, what)| button(*key, what).chars().count()).sum::<usize>() + BETWEEN as usize * self.rows.len().saturating_sub(1);
        let said = self.asks.chars().count().max(self.detail.as_deref().map_or(0, |d| d.chars().count())).min((WIDEST - 2 * MARGIN) as usize);
        let checks = self.checks.iter().map(|(what, more)| 4 + what.chars().count() + 2 + more.chars().count()).max().unwrap_or(0).min((WIDEST - 2 * MARGIN) as usize);
        let widest = buttons.max(said).max(checks).max(self.title.chars().count());
        (widest as u16 + 2 * MARGIN).max(WIDTH).min(most)
    }

    /// The question and then the detail, wrapped to a dialog `width` wide.
    fn said(&self, width: u16) -> (Vec<String>, Vec<String>) {
        let room = width.saturating_sub(2 * MARGIN).max(1) as usize;
        (chrome::wrap(&self.asks, room), self.detail.as_deref().map_or(Vec::new(), |d| chrome::wrap(d, room)))
    }

    /// The buttons, row by row, in a dialog `width` wide: all on one row where they fit,
    /// and on as many as it takes where the screen is too narrow for that.
    fn button_rows(&self, width: u16) -> Vec<Vec<usize>> {
        let room = width.saturating_sub(2 * MARGIN) as usize;
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut used = 0;
        for (i, (key, what)) in self.rows.iter().enumerate() {
            let wide = button(*key, what).chars().count();
            match rows.last_mut() {
                Some(row) if used + BETWEEN as usize + wide <= room => {
                    row.push(i);
                    used += BETWEEN as usize + wide;
                }
                _ => {
                    rows.push(vec![i]);
                    used = wide;
                }
            }
        }
        rows
    }

    /// How many rows the list of what is asked about takes: its rows, as many as are
    /// shown at once, and a row of air over them.
    fn listed(&self) -> usize {
        if self.checks.is_empty() { 0 } else { 1 + self.checks.len().min(VIEW) }
    }

    /// The strip; air; the question and its detail; the list; air; the buttons, a row of
    /// air between two rows of them; air; the hint.
    pub fn height(&self, width: u16) -> u16 {
        let (asks, detail) = self.said(width);
        let buttons = self.button_rows(width).len();
        (1 + 1 + asks.len() + detail.len() + self.listed() + 1 + buttons + buttons.saturating_sub(1) + 1 + 1) as u16
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub sel: usize,
    /// Where each answer was drawn, written by the draw and read by a click and by the
    /// pointer resting.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// Where the dialog itself was drawn: a click anywhere else answers [`NO`].
    pub area: std::cell::Cell<Rect>,
    /// Which of the question's rows are ticked: all of them, as it opens.
    pub ticked: Vec<bool>,
    /// The row the keys are on.
    pub at: usize,
    scroll: chrome::Scroll,
    /// Where each row was drawn, and its box within it — the row first, the box after,
    /// so a cell of the box is found as the box.
    listed: std::cell::RefCell<Vec<(Rect, Listed)>>,
}

/// What a cell of the list is: a row's box, or the rest of the row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Listed {
    Tick(usize),
    Row(usize),
}

impl State {
    /// A dialog for a question, standing on the button the question opens on.
    pub fn open(q: &Question) -> State {
        State { sel: q.open.min(q.rows.len().saturating_sub(1)), ticked: vec![true; q.checks.len()], ..Default::default() }
    }

    /// The answer at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// Tick a row, or take its tick away.
    fn tick(&mut self, i: usize) {
        if let Some(on) = self.ticked.get_mut(i) {
            *on = !*on;
        }
    }

    /// A notch of the wheel: the list moves, the row the keys are on does not.
    pub fn wheel(&self, down: bool) {
        self.scroll.wheel(down);
    }

    /// What a click at a screen cell answers: the button under it, or — off the dialog —
    /// [`NO`], as esc does. `None` on the dialog and on no button. On a row's box it
    /// ticks the row or takes the tick away, and so does the second click of a double
    /// anywhere on the row; a single click on the row only stands on it.
    pub fn click(&mut self, q: &Question, col: u16, row: u16, double: bool) -> Option<char> {
        if let Some((_, i)) = self.hovered(col, row) {
            return q.rows.get(i).map(|(key, _)| *key);
        }
        let listed = chrome::hit(&self.listed.borrow(), col, row).map(|(_, hit)| hit);
        match listed {
            Some(Listed::Tick(i)) => {
                self.at = i;
                self.tick(i);
                return None;
            }
            Some(Listed::Row(i)) => {
                self.at = i;
                if double {
                    self.tick(i);
                }
                return None;
            }
            None => {}
        }
        let a = self.area.get();
        let off = col < a.x || col >= a.right() || row < a.y || row >= a.bottom();
        off.then_some(NO)
    }

    /// What a key answers. A key that is no answer answers nothing, and the question
    /// stands: it was any key but `y` for "no" on the footer, and a dialog that closed on
    /// a stray key would close unread.
    pub fn key(&mut self, q: &Question, k: KeyEvent) -> Option<char> {
        let n = q.rows.len().max(1);
        // With a list, j and k are the list's and a button is walked to with h, l and tab.
        let listed = self.ticked.len();
        let letter = |c: char| q.rows.iter().any(|(key, _)| *key == c);
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => Some(NO),
            KeyCode::Char('j') | KeyCode::Down if listed > 0 => {
                self.at = (self.at + 1).min(listed - 1);
                None
            }
            KeyCode::Char('k') | KeyCode::Up if listed > 0 => {
                self.at = self.at.saturating_sub(1);
                None
            }
            KeyCode::Char(' ') if listed > 0 => {
                self.tick(self.at);
                None
            }
            // Every row, or none: all of them unless all of them already are.
            KeyCode::Char('a') if listed > 0 && !letter('a') => {
                let all = self.ticked.iter().all(|on| *on);
                self.ticked.iter_mut().for_each(|on| *on = !all);
                None
            }
            KeyCode::Char('l' | 'j') | KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                self.sel = (self.sel + 1) % n;
                None
            }
            KeyCode::Char('h' | 'k') | KeyCode::Left | KeyCode::Up | KeyCode::BackTab => {
                self.sel = (self.sel + n - 1) % n;
                None
            }
            KeyCode::Enter => q.rows.get(self.sel).map(|(key, _)| *key),
            KeyCode::Char(c) => q.rows.iter().map(|(key, _)| *key).find(|key| *key == c.to_ascii_lowercase()),
            _ => None,
        }
    }
}

pub struct Dialog<'a> {
    pub state: &'a State,
    pub question: &'a Question,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let (s, q) = (self.state, self.question);
        s.drawn.borrow_mut().clear();
        s.area.set(area);
        let inner = chrome::panel(buf, area, &q.title, theme::t().yellow);
        let keys = if q.checks.is_empty() { " h/l pick   enter   click   esc cancels" } else { " j/k row   space check   a all   h/l pick   enter   esc cancels" };
        let body = chrome::hint(buf, inner, keys);
        s.listed.borrow_mut().clear();
        // One more column in than the panel's own, either side.
        let (left, right) = (body.x + MARGIN - 1, (body.right() + 1).saturating_sub(MARGIN));
        let room = right.saturating_sub(left) as usize;
        let (asks, detail) = q.said(area.width);
        let mut y = body.y + 1;
        for (line, ink) in asks.iter().map(|l| (l, theme::t().bright)).chain(detail.iter().map(|l| (l, theme::t().muted))) {
            if y < body.bottom() {
                buf.set_stringn(left, y, line, room, Style::new().fg(ink));
            }
            y += 1;
        }
        if !q.checks.is_empty() {
            y += 1;
            let view = q.checks.len().min(VIEW);
            let top = s.scroll.offset(s.at, q.checks.len(), view);
            for (i, (what, more)) in q.checks.iter().enumerate().skip(top).take(view) {
                if y < body.bottom() {
                    let on = i == s.at;
                    let ticked = s.ticked.get(i).copied().unwrap_or(false);
                    let head = format!("{}{} {what}", chrome::marker(on), if ticked { "☑" } else { "☐" });
                    buf.set_stringn(left, y, &head, room, Style::new().fg(if on { theme::t().bright } else { theme::t().ink }));
                    let used = head.chars().count() + 2;
                    if used < room {
                        buf.set_stringn(left + used as u16, y, more, room - used, Style::new().fg(theme::t().muted));
                    }
                    // The row, and then its box: the box is found first, being the last put down
                    // is no help to `chrome::hit`, which takes the first — so it goes first.
                    let mut listed = s.listed.borrow_mut();
                    listed.push((Rect { x: left, y, width: 3.min(room as u16), height: 1 }, Listed::Tick(i)));
                    listed.push((Rect { x: left, y, width: room as u16, height: 1 }, Listed::Row(i)));
                }
                y += 1;
            }
        }
        y += 1;
        // The buttons, each row of them set to the right-hand edge, as a dialog's are.
        for row in q.button_rows(area.width) {
            let words: Vec<String> = row.iter().map(|&i| button(q.rows[i].0, &q.rows[i].1)).collect();
            let wide: u16 = words.iter().map(|w| w.chars().count() as u16).sum::<u16>() + BETWEEN * words.len().saturating_sub(1) as u16;
            let mut x = right.saturating_sub(wide).max(left);
            for (&i, text) in row.iter().zip(&words) {
                let w = (text.chars().count() as u16).min(right.saturating_sub(x));
                if y < body.bottom() && w > 0 {
                    // The one enter gives is in the dialog's own colour; the rest are a
                    // button's grey, as the export dialog's Cancel is.
                    let ground = if i == s.sel { theme::t().yellow } else { theme::t().muted };
                    buf.set_stringn(x, y, text, w as usize, Style::new().fg(theme::t().inverse).bg(ground).bold());
                    s.drawn.borrow_mut().push((Rect { x, y, width: w, height: 1 }, i));
                }
                x += w + BETWEEN;
            }
            y += 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn closing() -> Question {
        Question {
            title: "close a tab".into(),
            asks: "Save the changes to \"orders\" before closing it?".into(),
            detail: None,
            checks: Vec::new(),
            rows: vec![('s', "Save".into()), ('y', "Don't save".into()), (NO, "Cancel".into())],
            open: 0,
        }
    }

    fn press(s: &mut State, code: KeyCode) -> Option<char> {
        s.key(&closing(), KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn text(buf: &Buffer, area: Rect) -> Vec<String> {
        (area.y..area.bottom()).map(|y| (area.x..area.right()).map(|x| buf[(x, y)].symbol()).collect()).collect()
    }

    #[test]
    fn it_opens_where_the_question_says_and_each_letter_is_its_answer() {
        let mut s = State::open(&closing());
        assert_eq!(press(&mut s, KeyCode::Enter), Some('s'), "enter without reading loses nothing");
        assert_eq!(press(&mut s, KeyCode::Char('s')), Some('s'));
        assert_eq!(press(&mut s, KeyCode::Char('Y')), Some('y'));
        assert_eq!(press(&mut s, KeyCode::Char('n')), Some(NO));
        assert_eq!(press(&mut s, KeyCode::Esc), Some(NO));
        assert_eq!(press(&mut s, KeyCode::Char('x')), None, "a key that is no answer answers nothing");
        let last = Question { open: 2, ..closing() };
        assert_eq!(State::open(&last).key(&last, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), Some(NO));
    }

    #[test]
    fn the_buttons_are_walked_either_way_and_enter_takes_the_one_that_is_lit() {
        let mut s = State::default();
        assert_eq!(press(&mut s, KeyCode::Char('l')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some('y'));
        assert_eq!(press(&mut s, KeyCode::Left), None);
        assert_eq!(press(&mut s, KeyCode::Char('h')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some(NO), "and round from the first to the last");
        // The keys that walked the rows it once had still walk them.
        assert_eq!(press(&mut s, KeyCode::Char('j')), None);
        assert_eq!(press(&mut s, KeyCode::Tab), None);
        assert_eq!(press(&mut s, KeyCode::Char('k')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some('s'));
    }

    #[test]
    fn the_question_is_a_sentence_over_a_row_of_buttons_and_the_one_enter_gives_is_lit() {
        let (s, q) = (State::open(&closing()), closing());
        let area = Rect::new(10, 5, q.width(80), q.height(q.width(80)));
        assert_eq!((area.width, area.height), (WIDTH, 7));
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let out = text(&buf, area);
        assert!(out[0].starts_with(" close a tab"), "the strip names it: {out:#?}");
        assert!(out[1].trim().is_empty() && out[3].trim().is_empty() && out[5].trim().is_empty(), "air round the question and the buttons: {out:#?}");
        assert_eq!(out[2].trim(), "Save the changes to \"orders\" before closing it?");
        // One row of buttons, in the order asked, set to the right-hand edge.
        assert_eq!(out[4].trim(), "s  Save    y  Don't save    n  Cancel", "{out:#?}");
        assert!(out[6].contains("h/l pick"), "{out:#?}");
        let drawn = s.drawn.borrow().clone();
        assert_eq!(drawn.iter().map(|(r, i)| (r.y, *i)).collect::<Vec<_>>(), [(area.y + 4, 0), (area.y + 4, 1), (area.y + 4, 2)]);
        assert_eq!(drawn[2].0.right(), area.right() - MARGIN);
        // The lit one is the dialog's colour; the others are not.
        let ground = |i: usize| buf[(drawn[i].0.x, drawn[i].0.y)].bg;
        assert_eq!(ground(0), theme::t().yellow);
        assert!(ground(1) != theme::t().yellow && ground(1) == ground(2));
    }

    #[test]
    fn a_click_on_a_button_answers_it_and_a_click_off_the_dialog_answers_no() {
        let (mut s, q) = (State::default(), closing());
        let area = Rect::new(10, 5, q.width(80), q.height(q.width(80)));
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let rects: Vec<Rect> = s.drawn.borrow().iter().map(|(r, _)| *r).collect();
        let at = |i: usize| rects[i];
        assert_eq!(s.click(&q, area.x + 3, area.y, false), None, "the title strip is the dialog, and no answer");
        assert_eq!(s.click(&q, area.x + 3, area.y + 2, false), None, "nor is the question");
        assert_eq!(s.click(&q, at(0).x, at(0).y, false), Some('s'));
        assert_eq!(s.click(&q, at(1).x + 2, at(1).y, false), Some('y'));
        assert_eq!(s.click(&q, at(2).right() - 1, at(2).y, false), Some(NO));
        assert_eq!(s.click(&q, at(1).x - 1, at(1).y, false), None, "between two buttons is neither");
        assert_eq!(s.click(&q, area.x - 1, area.y + 2, false), Some(NO), "off it, as esc");
    }

    #[test]
    fn a_long_question_is_wrapped_and_buttons_too_wide_for_the_screen_go_on_rows_of_their_own() {
        let q = Question {
            title: "delete a folder".into(),
            asks: format!("Delete the folder {:?} and everything in it from disk, with every diagram that is in it?", "a-folder-with-a-long-name"),
            detail: Some("u does not bring it back.".into()),
            checks: Vec::new(),
            rows: vec![('y', "Delete".into()), (NO, "Cancel".into())],
            open: 1,
        };
        let w = q.width(120);
        assert_eq!(w, WIDEST, "as wide as a question makes it, and then it wraps");
        let mut s = State::open(&q);
        let area = Rect::new(0, 0, w, q.height(w));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let out = text(&buf, area);
        assert!(out[2].trim_start().starts_with("Delete the folder") && out[3].trim().ends_with("in it?"), "{out:#?}");
        assert_eq!(out[4].trim(), "u does not bring it back.");
        let rows = s.drawn.borrow().clone();
        assert_eq!(rows.len(), 2, "both answers are on it");
        assert_eq!((rows[0].0.y, rows[1].0.y), (6, 6), "under the question, its second line and the detail");
        assert_eq!(s.click(&q, rows[1].0.x + 1, rows[1].0.y, false), Some(NO));
        // On a screen too narrow for the row, a button a row — every one still on it.
        let narrow = closing();
        assert_eq!(narrow.width(30), 30, "never wider than the screen");
        let s = State::open(&narrow);
        let area = Rect::new(0, 0, 30, narrow.height(30));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s, question: &narrow }.render(area, &mut buf);
        let ys: Vec<u16> = s.drawn.borrow().iter().map(|(r, _)| r.y).collect();
        assert!(ys.len() == 3 && ys[0] < ys[2] && ys[2] < area.bottom() - 1, "{ys:?} in {area:?}");
    }

    #[test]
    fn a_question_about_several_things_lists_them_ticked_and_a_box_is_ticked_by_space_or_a_click() {
        let q = Question {
            title: "unsaved changes".into(),
            asks: "Save your changes before you quit?".into(),
            detail: None,
            checks: vec![("orders.json".into(), "2 tabs".into()), ("billing.json".into(), "1 tab".into())],
            rows: vec![('s', "Save checked".into()), ('y', "Don't save".into()), (NO, "Cancel".into())],
            open: 0,
        };
        let mut s = State::open(&q);
        assert_eq!(s.ticked, [true, true], "all of them, as it opens");
        let w = q.width(80);
        let area = Rect::new(4, 2, w, q.height(w));
        assert_eq!(area.height, 10, "the list and a row of air over it");
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let out = text(&buf, area);
        assert!(out[4].contains("▸☑ orders.json  2 tabs") && out[5].contains(" ☑ billing.json  1 tab"), "{out:#?}");
        // The keys: j and k are the list's, space ticks, a is all or none.
        let press = |s: &mut State, code| s.key(&q, KeyEvent::new(code, KeyModifiers::NONE));
        assert_eq!(press(&mut s, KeyCode::Char('j')), None);
        assert_eq!(press(&mut s, KeyCode::Char(' ')), None);
        assert_eq!((s.at, s.ticked.clone(), s.sel), (1, vec![true, false], 0), "the buttons are where they were");
        press(&mut s, KeyCode::Char('a'));
        assert_eq!(s.ticked, [true, true], "all, unless all already are");
        press(&mut s, KeyCode::Char('a'));
        assert_eq!(s.ticked, [false, false]);
        assert_eq!(press(&mut s, KeyCode::Enter), Some('s'), "enter is still the lit button");
        // The mouse: the box ticks, the row only stands there, twice on the row ticks.
        let (x, y) = (area.x + MARGIN, area.y + 4);
        assert_eq!(s.click(&q, x + 1, y, false), None);
        assert_eq!((s.at, s.ticked.clone()), (0, vec![true, false]));
        assert_eq!(s.click(&q, x + 8, y + 1, false), None);
        assert_eq!((s.at, s.ticked.clone()), (1, vec![true, false]), "a click on the row stands on it");
        assert_eq!(s.click(&q, x + 8, y + 1, true), None);
        assert_eq!(s.ticked, [true, true]);
        assert_eq!(s.hovered(x + 1, y), None, "a row is no button");
    }
}
