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
//! answer a hand already knows still works; what is new is that the answers are rows, to
//! be read, picked and clicked.
//!
//! The dialog only answers, with the letter of the row that was chosen. What is asked is
//! `App::question`'s to say and what an answer does is `App::answered`'s.

use super::{chrome, theme};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// As narrow as the dialog is drawn; a longer title or answer widens it.
pub const WIDTH: u16 = 52;

/// The answer every question has: do nothing. `esc`, `q` and a click off the dialog give it.
pub const NO: char = 'n';

/// What is asked: the title, a line more where the title cannot say it all, and the
/// answers in the order they are listed, each with its letter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub detail: Option<String>,
    pub rows: Vec<(char, String)>,
    /// The row the dialog opens on, which is the one `enter` gives if nothing is read:
    /// the answer that loses nothing, wherever there is one.
    pub open: usize,
}

impl Question {
    /// How wide the dialog is for this question, on a screen `most` wide.
    pub fn width(&self, most: u16) -> u16 {
        let widest = self.rows.iter().map(|(_, what)| what.chars().count() + 5).chain([self.title.chars().count() + 1]).max().unwrap_or(0);
        (widest as u16 + 2).max(WIDTH).min(most)
    }

    fn detail_lines(&self, width: u16) -> Vec<String> {
        self.detail.as_deref().map_or(Vec::new(), |d| chrome::wrap(d, width.saturating_sub(2).max(1) as usize))
    }

    /// The title strip, the detail, the answers, a row of air and the hint.
    pub fn height(&self, width: u16) -> u16 {
        (1 + self.detail_lines(width).len() + self.rows.len() + 2) as u16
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
    /// A dialog for a question, standing on the row the question opens on.
    pub fn open(q: &Question) -> State {
        State { sel: q.open.min(q.rows.len().saturating_sub(1)), ..Default::default() }
    }

    /// The answer at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// What a click at a screen cell answers: the row under it, or — off the dialog —
    /// [`NO`], as esc does. `None` on the dialog and on no row.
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
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => {
                self.sel = (self.sel + 1) % n;
                None
            }
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => {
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
        let body = chrome::hint(buf, inner, " j/k pick   enter   click   esc cancels");
        let detail = q.detail_lines(area.width);
        let mut lines: Vec<Line> = detail.iter().map(|l| Line::styled(format!(" {l}"), Style::new().fg(theme::t().muted))).collect();
        for (i, (key, what)) in q.rows.iter().enumerate() {
            let y = body.y + (detail.len() + i) as u16;
            if y >= body.bottom() {
                break;
            }
            let picked = i == s.sel;
            s.drawn.borrow_mut().push((Rect { y, height: 1, ..body }, i));
            let style = if picked { Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold() } else { Style::new().fg(theme::t().bright) };
            lines.push(Line::styled(format!("{}{key}  {what}", chrome::marker(picked)), style));
        }
        Paragraph::new(lines).render(body, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn closing() -> Question {
        Question {
            title: "close \"orders\" — unsaved changes".into(),
            detail: None,
            rows: vec![('s', "save and close".into()), ('y', "close without saving".into()), (NO, "keep it open".into())],
            open: 0,
        }
    }

    fn press(s: &mut State, code: KeyCode) -> Option<char> {
        s.key(&closing(), KeyEvent::new(code, KeyModifiers::NONE))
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
    fn the_rows_are_walked_and_enter_takes_the_one_picked() {
        let mut s = State::default();
        assert_eq!(press(&mut s, KeyCode::Char('j')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some('y'));
        assert_eq!(press(&mut s, KeyCode::Char('k')), None);
        assert_eq!(press(&mut s, KeyCode::Char('k')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some(NO), "and round from the first to the last");
    }

    #[test]
    fn a_click_on_a_row_answers_it_and_a_click_off_the_dialog_answers_no() {
        let (s, q) = (State::default(), closing());
        let area = Rect::new(10, 5, q.width(80), q.height(q.width(80)));
        assert_eq!((area.width, area.height), (WIDTH, 6));
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let out: String = (area.y..area.bottom()).flat_map(|y| (area.x..area.right()).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("close \"orders\" — unsaved changes"), "{out}");
        for what in ["s  save and close", "y  close without saving", "n  keep it open"] {
            assert!(out.contains(what), "{what}: {out}");
        }
        assert_eq!(s.click(&q, area.x + 3, area.y), None, "the title strip is the dialog, and no answer");
        assert_eq!(s.click(&q, area.x + 3, area.y + 1), Some('s'));
        assert_eq!(s.click(&q, area.x + 3, area.y + 2), Some('y'));
        assert_eq!(s.click(&q, area.x + 3, area.y + 3), Some(NO));
        assert_eq!(s.click(&q, area.x - 1, area.y + 2), Some(NO), "off it, as esc");
    }

    #[test]
    fn a_long_title_widens_it_and_a_detail_is_wrapped_above_the_answers() {
        let q = Question {
            title: format!("delete the folder {:?} and everything in it, from disk", "a-folder-with-a-long-name"),
            detail: Some("it is the only copy of that work, and there is nothing to bring it back from once it has gone from the disk".into()),
            rows: vec![('y', "delete".into()), (NO, "keep it".into())],
            open: 1,
        };
        let w = q.width(120);
        assert!(w > WIDTH && w as usize >= q.title.chars().count() + 2, "{w}");
        assert_eq!(q.width(40), 40, "and never wider than the screen");
        let s = State::open(&q);
        let area = Rect::new(0, 0, w, q.height(w));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s, question: &q }.render(area, &mut buf);
        let rows = s.drawn.borrow().clone();
        assert_eq!(rows.len(), 2, "both answers are on it");
        assert!(rows[0].0.y >= 3, "under the detail's lines: {rows:?}");
        assert_eq!(s.click(&q, 3, rows[1].0.y), Some(NO));
    }
}
