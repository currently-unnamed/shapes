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

/// The answer every question has: do nothing. `esc`, `q` and a click off the dialog give it.
pub const NO: char = 'n';

/// What is asked: the strip's few words for what it is about, the question, a line more
/// where the question cannot say it all, and the answers in the order their buttons are
/// drawn, each with its letter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub asks: String,
    pub detail: Option<String>,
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
        let widest = buttons.max(said).max(self.title.chars().count());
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

    /// The strip; air; the question and its detail; air; the buttons, a row of air
    /// between two rows of them; air; the hint.
    pub fn height(&self, width: u16) -> u16 {
        let (asks, detail) = self.said(width);
        let buttons = self.button_rows(width).len();
        (1 + 1 + asks.len() + detail.len() + 1 + buttons + buttons.saturating_sub(1) + 1 + 1) as u16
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
}

impl State {
    /// A dialog for a question, standing on the button the question opens on.
    pub fn open(q: &Question) -> State {
        State { sel: q.open.min(q.rows.len().saturating_sub(1)), ..Default::default() }
    }

    /// The answer at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// What a click at a screen cell answers: the button under it, or — off the dialog —
    /// [`NO`], as esc does. `None` on the dialog and on no button.
    pub fn click(&self, q: &Question, col: u16, row: u16) -> Option<char> {
        if let Some((_, i)) = self.hovered(col, row) {
            return q.rows.get(i).map(|(key, _)| *key);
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
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => Some(NO),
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
        let body = chrome::hint(buf, inner, " h/l pick   enter   click   esc cancels");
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
        let (s, q) = (State::default(), closing());
        let area = Rect::new(10, 5, q.width(80), q.height(q.width(80)));
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let at = |i: usize| s.drawn.borrow()[i].0;
        assert_eq!(s.click(&q, area.x + 3, area.y), None, "the title strip is the dialog, and no answer");
        assert_eq!(s.click(&q, area.x + 3, area.y + 2), None, "nor is the question");
        assert_eq!(s.click(&q, at(0).x, at(0).y), Some('s'));
        assert_eq!(s.click(&q, at(1).x + 2, at(1).y), Some('y'));
        assert_eq!(s.click(&q, at(2).right() - 1, at(2).y), Some(NO));
        assert_eq!(s.click(&q, at(1).x - 1, at(1).y), None, "between two buttons is neither");
        assert_eq!(s.click(&q, area.x - 1, area.y + 2), Some(NO), "off it, as esc");
    }

    #[test]
    fn a_long_question_is_wrapped_and_buttons_too_wide_for_the_screen_go_on_rows_of_their_own() {
        let q = Question {
            title: "delete a folder".into(),
            asks: format!("Delete the folder {:?} and everything in it from disk, with every diagram that is in it?", "a-folder-with-a-long-name"),
            detail: Some("u does not bring it back.".into()),
            rows: vec![('y', "Delete".into()), (NO, "Cancel".into())],
            open: 1,
        };
        let w = q.width(120);
        assert_eq!(w, WIDEST, "as wide as a question makes it, and then it wraps");
        let s = State::open(&q);
        let area = Rect::new(0, 0, w, q.height(w));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let out = text(&buf, area);
        assert!(out[2].trim_start().starts_with("Delete the folder") && out[3].trim().ends_with("in it?"), "{out:#?}");
        assert_eq!(out[4].trim(), "u does not bring it back.");
        let rows = s.drawn.borrow().clone();
        assert_eq!(rows.len(), 2, "both answers are on it");
        assert_eq!((rows[0].0.y, rows[1].0.y), (6, 6), "under the question, its second line and the detail");
        assert_eq!(s.click(&q, rows[1].0.x + 1, rows[1].0.y), Some(NO));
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
}
