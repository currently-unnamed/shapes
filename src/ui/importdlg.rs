//! The import dialog — `:import` with no path.
//!
//! `:import <path>` has always taken a typed path; this is the picker for when there isn't
//! one yet. It walks a folder the way the start dialog's "open" half does — the same walk,
//! `browse::Folder`, with the same keys and the same look — but it is its own dialog rather
//! than a third mode of that one: the start dialog's `esc` means "go on with an empty
//! diagram", which is nonsense to reach for mid-session with work already open. What is its
//! own here is only the question: a file picked is imported, and the files brought to the
//! front are the ones an import can read.

use super::{browse, chrome, theme};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use std::path::PathBuf;

pub const WIDTH: u16 = 70;
pub const HEIGHT: u16 = 20;

/// What the dialog decided, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Import(PathBuf),
    Cancel,
}

pub struct State {
    pub folder: browse::Folder,
    /// Where each row of the folder was drawn, written by the draw and read by a click and
    /// by the pointer resting: the list scrolls, so only the draw knows.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
}

/// What an import can read, by the name alone: a draw.io file (which the desktop tool also
/// saves as `.xml`), or a Foundry ontology export. Only for the order and the brightness of
/// the rows — what a file *is* is told by what it holds, when it is imported.
fn importable(name: &str) -> bool {
    [".drawio", ".xml", ".json"].iter().any(|ext| name.ends_with(ext))
}

impl State {
    pub fn new() -> State {
        State { folder: browse::Folder::here(importable), drawn: Default::default() }
    }

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        if k.code == KeyCode::Esc {
            return Outcome::Cancel;
        }
        self.folder.key(k).map_or(Outcome::Nothing, Outcome::Import)
    }

    /// What is at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// A click on a row stands on it, and a double click is `enter` there — into a folder,
    /// or import the file — as in the start dialog's folder, which this is.
    pub fn click(&mut self, col: u16, row: u16, double: bool) -> Outcome {
        let Some((_, i)) = self.hovered(col, row) else { return Outcome::Nothing };
        self.folder.sel = i;
        if double { self.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)) } else { Outcome::Nothing }
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

pub struct Dialog<'a> {
    pub state: &'a State,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.drawn.borrow_mut().clear();
        let inner = chrome::panel(buf, area, "shapes — import", theme::t().aqua);
        // Sixty-eight columns: the walk's other keys are the start dialog's, and in :help files.
        let hint = " j/k pick   enter into a folder, h up   enter on a file imports  esc";
        let body = chrome::hint(buf, inner, hint);
        if body.height < 4 {
            return;
        }
        *s.drawn.borrow_mut() = s.folder.draw(body, buf, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(s: &mut State, code: KeyCode) -> Outcome {
        s.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn tmpdir(tag: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("shapes-importdlg-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.json"), "{}").unwrap();
        std::fs::write(d.join("b.drawio"), "").unwrap();
        std::fs::write(d.join("notes.txt"), "").unwrap();
        d
    }

    fn standing_in(d: &std::path::Path) -> State {
        let mut s = State::new();
        s.folder.dir = d.to_path_buf();
        s.folder.read();
        s
    }

    #[test]
    fn walking_a_folder_and_confirming_on_a_file() {
        let d = tmpdir("walk");
        let mut s = standing_in(&d);
        let names: Vec<&str> = s.folder.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "sub", "a.json", "b.drawio", "notes.txt"], "up, folders, importable-looking files, the rest");
        press(&mut s, KeyCode::Char('j'));
        press(&mut s, KeyCode::Enter);
        assert_eq!(s.folder.dir, d.join("sub"), "enter walks into a folder");
        press(&mut s, KeyCode::Char('h'));
        assert_eq!(s.folder.dir, d, "h comes back up");
        press(&mut s, KeyCode::Char('j'));
        press(&mut s, KeyCode::Char('j'));
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Import(d.join("a.json")));
        assert_eq!(press(&mut s, KeyCode::Esc), Outcome::Cancel);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_folder_is_walked_into_and_never_itself_imported() {
        let d = tmpdir("folder");
        let mut s = standing_in(&d);
        press(&mut s, KeyCode::Char('j'));
        let ctrl_enter = s.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
        assert_eq!(ctrl_enter, Outcome::Nothing, "there is no importing the folder you stand in: an import is a file");
        assert_eq!(s.folder.dir, d.join("sub"), "enter on a folder, held with ctrl or not, goes into it");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_dialog_draws_the_listing_and_a_click_finds_the_row_drawn_there() {
        use ratatui::{backend::TestBackend, Terminal};
        let d = tmpdir("draw");
        let mut term = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
        let mut s = standing_in(&d);
        term.draw(|f| f.render_widget(Dialog { state: &s }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains(".."), "the listing starts with the way up");
        assert!(out.contains("sub"));
        let (row, at) = s.drawn.borrow().iter().find(|(_, i)| s.folder.entries[*i].name == "a.json").copied().expect("the file is a row");
        assert_eq!(s.click(row.x + 1, row.y, false), Outcome::Nothing, "one click stands on it");
        assert_eq!(s.folder.sel, at);
        assert_eq!(s.click(row.x + 1, row.y, true), Outcome::Import(d.join("a.json")), "two import it");
        assert_eq!(s.click(0, 0, true), Outcome::Nothing, "the title strip is no row");
        std::fs::remove_dir_all(&d).ok();
    }
}
