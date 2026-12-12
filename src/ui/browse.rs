//! A folder, walked: the listing an open dialog lays out, the keys that move through it, and
//! the rows as they are drawn. The start dialog's "open" half and `:import`'s browser are both
//! this — they differ in what a file picked is *for*, and in which files they bring to the
//! front, and in nothing else. So the walk has one home, and each dialog keeps only its own
//! question.

use super::{chrome, theme};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use std::path::{Path, PathBuf};

/// One row of the directory listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
}

pub struct Folder {
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    pub sel: usize,
    /// How far the list is scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: super::chrome::Scroll,
    /// Which file names are the ones this dialog is looking for: listed before the rest,
    /// and drawn brighter.
    likely: fn(&str) -> bool,
}

impl Folder {
    /// The working directory, listed.
    pub fn here(likely: fn(&str) -> bool) -> Folder {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut f = Folder { dir, entries: Vec::new(), sel: 0, scroll: Default::default(), likely };
        f.read();
        f
    }

    /// A folder named, listed — for a dialog that is asking where, and starts from
    /// somewhere it already has in mind.
    pub fn at(dir: PathBuf, likely: fn(&str) -> bool) -> Folder {
        let mut f = Folder { dir, entries: Vec::new(), sel: 0, scroll: Default::default(), likely };
        f.read();
        f
    }

    /// The listing: `..` first, then folders, then the files being looked for, then the
    /// rest, each group sorted — the way an open dialog lays a folder out.
    pub fn read(&mut self) {
        let mut dirs = Vec::new();
        let mut likely = Vec::new();
        let mut other = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if is_dir {
                    dirs.push(name);
                } else if (self.likely)(&name) {
                    likely.push(name);
                } else {
                    other.push(name);
                }
            }
        }
        for v in [&mut dirs, &mut likely, &mut other] {
            v.sort_by_key(|n| n.to_ascii_lowercase());
        }
        self.entries = Vec::new();
        if self.dir.parent().is_some() {
            self.entries.push(Entry { name: "..".into(), is_dir: true });
        }
        self.entries.extend(dirs.into_iter().map(|name| Entry { name, is_dir: true }));
        self.entries.extend(likely.into_iter().map(|name| Entry { name, is_dir: false }));
        self.entries.extend(other.into_iter().map(|name| Entry { name, is_dir: false }));
        self.sel = 0;
    }

    fn enter_dir(&mut self, name: &str) {
        let next = if name == ".." {
            self.dir.parent().map(Path::to_path_buf).unwrap_or_else(|| self.dir.clone())
        } else {
            self.dir.join(name)
        };
        if next.is_dir() {
            self.dir = next;
            self.read();
        }
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.sel)
    }

    /// The file under the cursor, if it is one: what a dialog confirms on.
    pub fn file(&self) -> Option<PathBuf> {
        self.selected().filter(|e| !e.is_dir).map(|e| self.dir.join(&e.name))
    }

    /// A key, for the walk: j/k move, enter or l goes into a folder, h or backspace comes
    /// up, g/G go to either end. Returns the file `enter` landed on, when it was a file —
    /// the one thing the walk leaves to whoever is asking.
    pub fn key(&mut self, k: KeyEvent) -> Option<PathBuf> {
        match k.code {
            KeyCode::Char('j') | KeyCode::Down => {
                if !self.entries.is_empty() {
                    self.sel = (self.sel + 1) % self.entries.len();
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                if !self.entries.is_empty() {
                    self.sel = (self.sel + self.entries.len() - 1) % self.entries.len();
                }
            }
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => self.enter_dir(".."),
            KeyCode::Char('l') | KeyCode::Right => {
                if let Some(e) = self.selected().cloned()
                    && e.is_dir
                {
                    self.enter_dir(&e.name);
                }
            }
            KeyCode::Enter => {
                if let Some(e) = self.selected().cloned() {
                    if e.is_dir {
                        self.enter_dir(&e.name);
                    } else {
                        return self.file();
                    }
                }
            }
            KeyCode::Char('g') => self.sel = 0,
            KeyCode::Char('G') => self.sel = self.entries.len().saturating_sub(1),
            _ => {}
        }
        None
    }

    /// The wheel: the list goes, and the selection stays on the row it was on.
    pub fn scroll(&mut self, down: bool) {
        self.scroll.wheel(down);
    }

    /// The folder drawn into `area`: a blank row, the path, a blank row, then the listing —
    /// scrolled to keep the cursor about the middle. `on` is whether the keyboard is here,
    /// which is what the cursor's row wears its ground for. Returns where each row of the
    /// listing went, by its index among the entries, for a click to read back.
    pub fn draw(&self, area: Rect, buf: &mut Buffer, on: bool) -> Vec<(Rect, usize)> {
        let dir = self.dir.display().to_string();
        let path_line = Line::from(vec![
            Span::styled(chrome::marker(on).to_string(), Style::new().fg(theme::t().dim)),
            Span::styled(fit(&dir, (area.width as usize).saturating_sub(2)), Style::new().fg(theme::t().bright).bold()),
        ]);
        Paragraph::new(vec![Line::raw(""), path_line]).render(area, buf);
        let list = Rect { y: area.y + 3, height: area.height.saturating_sub(3), ..area };
        let view = list.height as usize;
        if view == 0 {
            return Vec::new();
        }
        let off = self.scroll.offset(self.sel, self.entries.len(), view);
        let lines: Vec<Line> = self
            .entries
            .iter()
            .enumerate()
            .skip(off)
            .take(view)
            .map(|(i, e)| {
                let picked = i == self.sel;
                let text = format!("{}{}{}", chrome::marker(picked), e.name, if e.is_dir { "/" } else { "" });
                let style = match (picked, on, e.is_dir, (self.likely)(&e.name)) {
                    (true, true, ..) => Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold(),
                    (true, false, ..) => Style::new().fg(theme::t().aqua).bold(),
                    (_, _, true, _) => Style::new().fg(theme::t().aqua),
                    (_, _, _, true) => Style::new().fg(theme::t().bright),
                    _ => Style::new().fg(theme::t().dim),
                };
                Line::styled(fit(&text, list.width as usize), style)
            })
            .collect();
        Paragraph::new(lines).render(list, buf);
        (off..self.entries.len().min(off + view)).enumerate().map(|(n, i)| (Rect { y: list.y + n as u16, height: 1, ..list }, i)).collect()
    }
}

/// A path cut to the room there is, keeping its end: a folder is told apart by where it
/// ends, and every path on the machine starts the same way.
pub fn fit(s: &str, room: usize) -> String {
    if s.chars().count() <= room {
        return s.to_string();
    }
    format!("…{}", s.chars().skip(s.chars().count() - room.saturating_sub(1)).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn press(f: &mut Folder, code: KeyCode) -> Option<PathBuf> {
        f.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn tmpdir(tag: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("shapes-browse-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.json"), "{}").unwrap();
        std::fs::write(d.join("notes.txt"), "").unwrap();
        d
    }

    fn json(name: &str) -> bool {
        name.ends_with(".json")
    }

    #[test]
    fn the_listing_is_the_way_up_then_folders_then_what_is_looked_for_then_the_rest() {
        let d = tmpdir("order");
        let mut f = Folder::here(json);
        f.dir = d.clone();
        f.read();
        let names: Vec<&str> = f.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "sub", "a.json", "notes.txt"]);
        // What is looked for is the dialog's to say: asked for text files, they come first.
        let mut f = Folder::here(|n| n.ends_with(".txt"));
        f.dir = d.clone();
        f.read();
        let names: Vec<&str> = f.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "sub", "notes.txt", "a.json"]);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_keys_walk_in_and_out_and_enter_on_a_file_hands_it_back() {
        let d = tmpdir("walk");
        let mut f = Folder::here(json);
        f.dir = d.clone();
        f.read();
        assert_eq!(f.file(), None, "standing on the way up, which is no file");
        press(&mut f, KeyCode::Char('j'));
        assert_eq!(press(&mut f, KeyCode::Enter), None, "enter on a folder goes into it");
        assert_eq!(f.dir, d.join("sub"));
        press(&mut f, KeyCode::Char('h'));
        assert_eq!(f.dir, d, "h comes back up");
        press(&mut f, KeyCode::Char('G'));
        assert_eq!(f.selected().map(|e| e.name.as_str()), Some("notes.txt"));
        press(&mut f, KeyCode::Char('k'));
        assert_eq!(press(&mut f, KeyCode::Enter), Some(d.join("a.json")), "and on a file, the file");
        let on = f.sel;
        f.scroll(true);
        f.scroll(true);
        assert_eq!(f.sel, on, "the wheel moves the list, and leaves the selection on its row");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_draw_says_where_each_row_went() {
        let d = tmpdir("draw");
        let mut f = Folder::here(json);
        f.dir = d.clone();
        f.read();
        let area = Rect::new(0, 0, 40, 10);
        let mut buf = Buffer::empty(area);
        let drawn = f.draw(area, &mut buf, true);
        assert_eq!(drawn.len(), 4, "a row for every entry there is room for");
        assert_eq!(drawn[0], (Rect::new(0, 3, 40, 1), 0), "under the path and the gap beneath it");
        let out: String = (0..10).flat_map(|y| (0..40).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("sub/") && out.contains("a.json"), "{out}");
        assert_eq!(fit("/a/long/way/down", 8), "…ay/down");
        std::fs::remove_dir_all(&d).ok();
    }
}
