//! The close dialog — what `:tabclose`, `gc` and `^w` raise over a tab with unsaved changes:
//! save and close, close without saving, or keep it open.
//!
//! It was a line on the footer once, with the three answers as letters in it. A tab closed
//! without saving is work gone, and a question that decides that was too easy to miss down
//! there — and could not be answered with the mouse at all. The letters are the same ones
//! (`s`, `y`, `n`), so the answer a hand already knows still works; what is new is that the
//! answers are rows, to be read, picked and clicked.
//!
//! The dialog only answers. Saving and closing are `App::confirm_key`'s, by the paths `:w`
//! and `:tabclose!` go by.

use super::{chrome, theme};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 52;
/// The title strip, the three answers, a row of air and the hint.
pub const HEIGHT: u16 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Save, and close only if the save went through.
    Save,
    Close,
    Keep,
}

/// The answers in the order they are listed, each with its key and what it does. Saving is
/// first, and is where the dialog opens: enter pressed without reading loses nothing.
const ROWS: [(Answer, char, &str); 3] = [(Answer::Save, 's', "save and close"), (Answer::Close, 'y', "close without saving"), (Answer::Keep, 'n', "keep it open")];

#[derive(Debug, Default)]
pub struct State {
    pub sel: usize,
    /// Where each answer was drawn, written by the draw and read by a click and by the
    /// pointer resting.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// Where the dialog itself was drawn: a click anywhere else keeps the tab open.
    pub area: std::cell::Cell<Rect>,
}

impl State {
    /// The answer at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// What a click at a screen cell answers: the row under it, or — off the dialog — to
    /// keep the tab open, as esc does. `None` on the dialog and on no row.
    pub fn click(&self, col: u16, row: u16) -> Option<Answer> {
        if let Some((_, i)) = self.hovered(col, row) {
            return Some(ROWS[i].0);
        }
        let a = self.area.get();
        let off = col < a.x || col >= a.right() || row < a.y || row >= a.bottom();
        off.then_some(Answer::Keep)
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Answer> {
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => Some(Answer::Keep),
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => {
                self.sel = (self.sel + 1) % ROWS.len();
                None
            }
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => {
                self.sel = (self.sel + ROWS.len() - 1) % ROWS.len();
                None
            }
            KeyCode::Enter => Some(ROWS[self.sel].0),
            KeyCode::Char(c) => ROWS.iter().find(|(_, key, _)| *key == c.to_ascii_lowercase()).map(|(answer, _, _)| *answer),
            _ => None,
        }
    }
}

pub struct Dialog<'a> {
    pub state: &'a State,
    /// The tab being closed.
    pub name: &'a str,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.drawn.borrow_mut().clear();
        s.area.set(area);
        let inner = chrome::panel(buf, area, &format!("close {:?} — unsaved changes", self.name), theme::t().yellow);
        let body = chrome::hint(buf, inner, " j/k pick   enter   esc keeps it open");
        let lines: Vec<Line> = ROWS
            .iter()
            .enumerate()
            .take(body.height as usize)
            .map(|(i, (_, key, what))| {
                let picked = i == s.sel;
                s.drawn.borrow_mut().push((Rect { y: body.y + i as u16, height: 1, ..body }, i));
                let style = if picked { Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold() } else { Style::new().fg(theme::t().bright) };
                Line::styled(format!("{}{key}  {what}", chrome::marker(picked)), style)
            })
            .collect();
        Paragraph::new(lines).render(body, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn press(s: &mut State, code: KeyCode) -> Option<Answer> {
        s.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn it_opens_on_saving_and_each_letter_is_its_answer() {
        let mut s = State::default();
        assert_eq!(press(&mut s, KeyCode::Enter), Some(Answer::Save), "enter without reading loses nothing");
        assert_eq!(press(&mut s, KeyCode::Char('s')), Some(Answer::Save));
        assert_eq!(press(&mut s, KeyCode::Char('Y')), Some(Answer::Close));
        assert_eq!(press(&mut s, KeyCode::Char('n')), Some(Answer::Keep));
        assert_eq!(press(&mut s, KeyCode::Esc), Some(Answer::Keep));
        assert_eq!(press(&mut s, KeyCode::Char('x')), None, "a key that is no answer closes nothing");
    }

    #[test]
    fn the_rows_are_walked_and_enter_takes_the_one_picked() {
        let mut s = State::default();
        assert_eq!(press(&mut s, KeyCode::Char('j')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some(Answer::Close));
        assert_eq!(press(&mut s, KeyCode::Char('k')), None);
        assert_eq!(press(&mut s, KeyCode::Char('k')), None);
        assert_eq!(press(&mut s, KeyCode::Enter), Some(Answer::Keep), "and round from the first to the last");
    }

    #[test]
    fn a_click_on_a_row_answers_it_and_a_click_off_the_dialog_keeps_the_tab() {
        let s = State::default();
        let area = Rect::new(10, 5, WIDTH, HEIGHT);
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        Dialog { state: &s, name: "orders" }.render(area, &mut buf);
        let out: String = (area.y..area.bottom()).flat_map(|y| (area.x..area.right()).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("close \"orders\" — unsaved changes"), "{out}");
        for what in ["s  save and close", "y  close without saving", "n  keep it open"] {
            assert!(out.contains(what), "{what}: {out}");
        }
        assert_eq!(s.click(area.x + 3, area.y), None, "the title strip is the dialog, and no answer");
        assert_eq!(s.click(area.x + 3, area.y + 1), Some(Answer::Save));
        assert_eq!(s.click(area.x + 3, area.y + 2), Some(Answer::Close));
        assert_eq!(s.click(area.x + 3, area.y + 3), Some(Answer::Keep));
        assert_eq!(s.click(area.x - 1, area.y + 2), Some(Answer::Keep), "off it, as esc");
    }
}
