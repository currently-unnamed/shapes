//! The workbench's own lists — its data classifications and its criticality tiers — set
//! from `:lists` (Lists on the Workbench menu).
//!
//! Each list is a file in the workbench's folder (`ontology::Own::file`), and this is
//! where it is managed without opening the folder: a tab to each list, its levels in the
//! order the file has them, and a level added, renamed, moved up or down, or deleted. The
//! order is kept because it says something — least sensitive first, most critical first.
//!
//! What the dialog holds is a draft. Nothing is written until Save, so a level deleted is
//! back on `esc`, and no delete here is asked about: a question is for what cannot be put
//! back. An `esc` over a draft that has changed warns once and closes on the second.
//!
//! A row ends in how many of the workbench's shapes say that level, and a level the
//! shapes say that is not on the list is named under the rows: renaming or deleting a
//! level changes no diagram, and this is where that is seen before it is saved.
//!
//! The dialog only takes the levels. Writing the files and reading the workbench again
//! are the app's (`App::save_lists`, by `workbench::set_list`), and what a count is of is
//! handed in (`App::open_lists` asks the registry): nothing here knows a kind or a file.

use super::input::{self, Input};
use super::{chrome, theme};
use crate::ontology::Own;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use std::collections::BTreeMap;

/// Wide enough for the longest line it writes whole: the five kinds a tier is the
/// criticality of.
pub const WIDTH: u16 = 96;

/// The fewest and the most rows of levels shown: a list is three or four levels long, and
/// a dialog that grew with a long one would push its buttons off a small terminal.
const ROWS: (usize, usize) = (4, 12);

/// The rows over the levels — the tabs, the list's order and file, what it is of, a row of air — and
/// under them: a row of air, the levels not on the list, what is wrong, two of buttons.
const HEAD: u16 = 4;
const FOOT: u16 = 5;

/// How tall the dialog is: its title strip, the head, the levels, the foot and the hint.
pub fn height(state: &State, avail: u16) -> u16 {
    let rows = state.drafts.iter().map(|d| d.levels.len()).max().unwrap_or(0).clamp(ROWS.0, ROWS.1) as u16;
    (1 + HEAD + rows + FOOT + 1).min(avail)
}

/// One list as it is being set.
pub struct Draft {
    pub list: Own,
    /// Its levels, in the order they will be written.
    pub levels: Vec<String>,
    /// The levels the dialog opened on: what Save compares with.
    was: Vec<String>,
    /// The row the keys are on.
    pub sel: usize,
    /// How many of the workbench's shapes say each level, by the level as the shape
    /// spells it — one that is not on the list among them.
    pub used: BTreeMap<String, usize>,
    scroll: chrome::Scroll,
}

impl Draft {
    pub fn changed(&self) -> bool {
        self.levels != self.was
    }

    /// Whether these are the ontology's levels: such a list has no file.
    pub fn is_default(&self) -> bool {
        self.levels.iter().map(String::as_str).eq(self.list.default().iter().copied())
    }

    /// The levels shapes say that are not on the list, and how many say each.
    pub fn stray(&self) -> Vec<(&str, usize)> {
        self.used.iter().filter(|(level, _)| !self.levels.contains(level)).map(|(level, n)| (level.as_str(), *n)).collect()
    }
}

/// A level's name being typed.
pub struct Editing {
    pub input: Input,
    /// The row was made by `a` and has no name yet: left without one, it is taken out.
    fresh: bool,
}

/// What a key or a click asks of the app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Nothing,
    Save,
    Close,
}

/// What a click in the dialog lands on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// A list's tab.
    List(usize),
    /// A level's row.
    Row(usize),
    /// A button: the key it presses.
    Press(KeyCode),
}

/// The buttons that change the list on screen, in the order they are drawn: the key that
/// is each, as it is written, and what it does.
const CHANGES: [(&str, &str, KeyCode); 6] = [
    ("a", "Add", KeyCode::Char('a')),
    ("enter", "Rename", KeyCode::Enter),
    ("K", "Up", KeyCode::Char('K')),
    ("J", "Down", KeyCode::Char('J')),
    ("d", "Delete", KeyCode::Char('d')),
    ("D", "Defaults", KeyCode::Char('D')),
];

/// And the two that end the dialog, set to the right under them.
const ENDS: [(&str, &str, KeyCode); 2] = [("s", "Save", KeyCode::Char('s')), ("esc", "Cancel", KeyCode::Esc)];

pub struct State {
    /// The workbench whose lists these are, as its folder is named: the title says it.
    pub workbench: String,
    /// The lists, in `Own::ALL`'s order.
    pub drafts: Vec<Draft>,
    /// Which of them is on screen.
    pub on: usize,
    pub editing: Option<Editing>,
    /// Why the last key was refused.
    pub error: Option<String>,
    /// Esc was pressed once over a draft that has changed: the next one closes.
    leaving: bool,
    /// Where each tab, row and button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// The whole dialog, as drawn.
    area: std::cell::Cell<Rect>,
}

impl State {
    /// The dialog on each list's levels as the workbench has them, with how many shapes
    /// say each.
    pub fn new(workbench: String, lists: Vec<(Own, Vec<String>, BTreeMap<String, usize>)>) -> State {
        let drafts = lists.into_iter().map(|(list, levels, used)| Draft { list, was: levels.clone(), levels, sel: 0, used, scroll: Default::default() }).collect();
        State { workbench, drafts, on: 0, editing: None, error: None, leaving: false, drawn: Default::default(), area: Default::default() }
    }

    pub fn changed(&self) -> bool {
        self.drafts.iter().any(Draft::changed)
    }

    /// The lists that have changed, each with its levels, for the app to write — or what
    /// to do first: a list with no level says nothing, and the file would be read as none.
    pub fn ready(&self) -> Result<Vec<(Own, Vec<String>)>, String> {
        if let Some(empty) = self.drafts.iter().find(|d| d.levels.is_empty()) {
            return Err(format!("the {} have no level — a: add one   D: the defaults", empty.list.title()));
        }
        Ok(self.drafts.iter().filter(|d| d.changed()).map(|d| (d.list, d.levels.clone())).collect())
    }

    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        self.area.get().contains((col, row).into())
    }

    /// A notch of the wheel: the levels move, the row the keys are on does not.
    pub fn wheel(&self, down: bool) {
        self.drafts[self.on].scroll.wheel(down);
    }

    /// A click, at a screen cell. On a tab it turns to that list and on a row it stands
    /// there; a button, and the second click of a double on a row, is a key, and the key
    /// is handed back for the app to press — so a level is renamed and a list saved by
    /// the key's own path.
    ///
    /// While a name is typed a click anywhere but Cancel keeps the name first, as `enter`
    /// does, and is then the click it was; a name that is refused stays to be put right.
    pub fn click(&mut self, col: u16, row: u16, clicks: u8) -> Option<KeyCode> {
        let hit = self.hovered(col, row).map(|(_, hit)| hit)?;
        if self.editing.is_some() && hit != Hit::Press(KeyCode::Esc) {
            self.keep();
            if self.editing.is_some() {
                return None;
            }
        }
        match hit {
            Hit::List(i) => self.on = i.min(self.drafts.len().saturating_sub(1)),
            Hit::Row(i) => {
                let d = &mut self.drafts[self.on];
                d.sel = i.min(d.levels.len().saturating_sub(1));
                if clicks == 2 {
                    return Some(KeyCode::Enter);
                }
            }
            Hit::Press(key) => return Some(key),
        }
        None
    }

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        if self.editing.is_some() {
            self.typing_key(k);
            return Outcome::Nothing;
        }
        self.error = None;
        let leaving = std::mem::take(&mut self.leaving);
        let (lists, changed) = (self.drafts.len(), self.changed());
        let d = &mut self.drafts[self.on];
        let n = d.levels.len();
        match k.code {
            KeyCode::Esc if changed && !leaving => {
                self.leaving = true;
                self.error = Some("levels changed and not saved — s: save   esc again: close".into());
            }
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('s') => return Outcome::Save,
            KeyCode::Char('j') | KeyCode::Down if n > 0 => d.sel = (d.sel + 1) % n,
            KeyCode::Char('k') | KeyCode::Up if n > 0 => d.sel = (d.sel + n - 1) % n,
            KeyCode::Char('g') => d.sel = 0,
            KeyCode::Char('G') => d.sel = n.saturating_sub(1),
            KeyCode::Tab | KeyCode::Char('l') | KeyCode::Right => self.on = (self.on + 1) % lists,
            KeyCode::BackTab | KeyCode::Char('h') | KeyCode::Left => self.on = (self.on + lists - 1) % lists,
            // A new level goes under the row the keys are on, and is named at once.
            KeyCode::Char('a') => {
                d.sel = if n == 0 { 0 } else { d.sel + 1 };
                d.levels.insert(d.sel, String::new());
                self.editing = Some(Editing { input: Input::new(""), fresh: true });
            }
            KeyCode::Enter | KeyCode::Char('r') if n > 0 => self.editing = Some(Editing { input: Input::new(d.levels[d.sel].clone()), fresh: false }),
            // A level goes up or down the order, and the keys go with it.
            KeyCode::Char('K') if d.sel > 0 => {
                d.levels.swap(d.sel, d.sel - 1);
                d.sel -= 1;
            }
            KeyCode::Char('J') if d.sel + 1 < n => {
                d.levels.swap(d.sel, d.sel + 1);
                d.sel += 1;
            }
            KeyCode::Char('d') if n > 0 => {
                d.levels.remove(d.sel);
                d.sel = d.sel.min(n.saturating_sub(2));
            }
            KeyCode::Char('D') => {
                d.levels = d.list.default().iter().map(|l| l.to_string()).collect();
                d.sel = 0;
            }
            _ => {}
        }
        Outcome::Nothing
    }

    /// A key while a level's name is typed: enter keeps it, esc leaves the level as it
    /// was, and the rest is the field's.
    fn typing_key(&mut self, k: KeyEvent) {
        self.error = None;
        match k.code {
            KeyCode::Enter => self.keep(),
            KeyCode::Esc => {
                if self.editing.take().is_some_and(|e| e.fresh) {
                    self.drop_row();
                }
            }
            _ => {
                let Some(e) = &mut self.editing else { return };
                // The arrows along the name, home, end and delete are its cursor's.
                if e.input.key(k) {
                    return;
                }
                match k.code {
                    KeyCode::Backspace => e.input.pop(),
                    KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => e.input.push(c),
                    _ => {}
                }
            }
        }
    }

    /// Take out the row the keys are on — one made by `a` that was given no name — and
    /// stand on the row it was added under.
    fn drop_row(&mut self) {
        let d = &mut self.drafts[self.on];
        if d.sel < d.levels.len() {
            d.levels.remove(d.sel);
        }
        d.sel = d.sel.saturating_sub(1);
    }

    /// The name typed, made the level's — or said to be no good, and left to be put
    /// right. A new row left with no name is taken out.
    ///
    /// The three refusals are what `ontology::Scheme::listed` would otherwise do to the
    /// file unseen: pass over a blank line and a line that starts with `#`, and take a
    /// level listed twice once.
    fn keep(&mut self) {
        let Some(e) = self.editing.take() else { return };
        let name = e.input.as_str().trim().to_string();
        if name.is_empty() && e.fresh {
            return self.drop_row();
        }
        let d = &mut self.drafts[self.on];
        let why = if name.is_empty() {
            Some("type the level's name — esc: leave it as it was")
        } else if name.starts_with('#') {
            Some("type a name that does not start with #")
        } else if d.levels.iter().enumerate().any(|(i, level)| i != d.sel && *level == name) {
            Some("that level is on the list — type another name")
        } else {
            None
        };
        match why {
            Some(why) => {
                self.error = Some(why.into());
                self.editing = Some(e);
            }
            None => d.levels[d.sel] = name,
        }
    }
}

/// "1 shape", "3 shapes".
fn shapes(n: usize) -> String {
    format!("{n} shape{}", if n == 1 { "" } else { "s" })
}

pub struct Dialog<'a> {
    pub state: &'a State,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(area);
        let mut drawn: Vec<(Rect, Hit)> = Vec::new();
        let t = theme::t();
        let inner = chrome::panel(buf, area, &format!("lists — {}", s.workbench), t.aqua);
        let hint = match s.editing {
            Some(_) => " type the level's name   enter: keep   esc: leave it as it was",
            None => " j/k: level   tab: other list   click a level: select   double click: rename",
        };
        let body = chrome::hint(buf, inner, hint);
        if body.height < HEAD + FOOT + 1 {
            *s.drawn.borrow_mut() = drawn;
            return;
        }
        let d = &s.drafts[s.on];
        let (dim, width) = (Style::new().fg(t.dim), body.width as usize);

        // The tabs: a list each, the one on screen lit, one that has changed marked.
        let mut x = body.x;
        for (i, draft) in s.drafts.iter().enumerate() {
            let name = format!(" {}{} ", draft.list.title().to_uppercase(), if draft.changed() { " •" } else { "" });
            let w = (name.chars().count() as u16).min(body.right().saturating_sub(x));
            let style = if i == s.on { Style::new().fg(t.inverse).bg(t.aqua).bold() } else { Style::new().fg(t.bright).bold() };
            buf.set_stringn(x, body.y, &name, w as usize, style);
            drawn.push((Rect { x, y: body.y, width: w, height: 1 }, Hit::List(i)));
            x += w + 2;
        }
        // Which end the list starts at and the file it is, and what it is the levels of.
        let file = match d.is_default() {
            true => format!(" {} — the defaults: no {} in this workbench", d.list.order(), d.list.file()),
            false => format!(" {} — file: {}", d.list.order(), d.list.file()),
        };
        buf.set_stringn(body.x, body.y + 1, chrome::fit(&file, width), width, dim);
        if d.changed() {
            let said = "changed, not saved ";
            let at = body.right().saturating_sub(said.chars().count() as u16).max(body.x + file.chars().count() as u16 + 2);
            buf.set_stringn(at, body.y + 1, said, body.right().saturating_sub(at) as usize, Style::new().fg(t.yellow));
        }
        let (fact, kinds) = d.list.carried();
        let of = format!(" the {fact} of: {}", kinds.iter().map(|k| k.name()).collect::<Vec<_>>().join(", "));
        buf.set_stringn(body.x, body.y + 2, chrome::fit(&of, width), width, dim);

        // The levels, numbered from the end the list starts at.
        let list = Rect { x: body.x, y: body.y + HEAD, width: body.width, height: body.height - HEAD - FOOT };
        let view = list.height as usize;
        if d.levels.is_empty() {
            buf.set_stringn(list.x, list.y, " no level — a: add one   D: the defaults", width, dim);
        }
        let off = d.scroll.offset(d.sel, d.levels.len(), view);
        for (k, (i, level)) in d.levels.iter().enumerate().skip(off).take(view).enumerate() {
            let (y, on) = (list.y + k as u16, i == d.sel);
            drawn.push((Rect { y, height: 1, ..list }, Hit::Row(i)));
            let lead = format!("{}{:>2}  ", chrome::marker(on), i + 1);
            // The row being named: its number, and the field on the ground a field has.
            if on && let Some(e) = &s.editing {
                buf.set_stringn(list.x, y, format!("{lead:<width$}"), width, Style::new().fg(t.ink).bg(t.grid));
                let x = list.x + lead.chars().count() as u16;
                e.input.paint(buf, x, y, list.right().saturating_sub(x + 1) as usize, input::typed().bg(t.grid));
                continue;
            }
            let style = if on { Style::new().fg(t.inverse).bg(t.aqua).bold() } else { Style::new().fg(t.bright) };
            let count = d.used.get(level).map(|n| format!("{} ", shapes(*n))).unwrap_or_default();
            let room = width.saturating_sub(lead.chars().count() + count.chars().count() + 1);
            let name = chrome::fit(level, room);
            buf.set_stringn(list.x, y, format!("{lead}{name:<room$} {count}"), width, style);
        }

        // Under them: what the shapes say that the list does not have, and what is wrong.
        let foot = list.bottom() + 1;
        let stray = d.stray();
        if !stray.is_empty() {
            let said: Vec<String> = stray.iter().map(|(level, n)| format!("{level} ({})", shapes(*n))).collect();
            let line = format!(" not on the list: {}", said.join(", "));
            buf.set_stringn(body.x, foot, chrome::fit(&line, width), width, Style::new().fg(t.yellow));
        }
        if let Some(why) = &s.error {
            buf.set_stringn(body.x, foot + 1, chrome::fit(&format!(" {why}"), width), width, Style::new().fg(t.red).bold());
        }
        // The buttons, each with its key: what changes the list from the left, and what
        // ends the dialog set to the right under them, Save lit.
        let mut x = body.x + 1;
        for (key, what, code) in CHANGES {
            let text = format!(" {key}  {what} ");
            let w = (text.chars().count() as u16).min(body.right().saturating_sub(x));
            if w == 0 {
                break;
            }
            buf.set_stringn(x, foot + 2, &text, w as usize, Style::new().fg(t.inverse).bg(t.muted).bold());
            drawn.push((Rect { x, y: foot + 2, width: w, height: 1 }, Hit::Press(code)));
            x += w + 2;
        }
        let words: Vec<(String, KeyCode)> = ENDS.iter().map(|(key, what, code)| (format!(" {key}  {what} "), *code)).collect();
        let wide: u16 = words.iter().map(|(w, _)| w.chars().count() as u16 + 2).sum::<u16>().saturating_sub(2);
        let mut x = body.right().saturating_sub(wide + 1).max(body.x);
        for (text, code) in &words {
            let w = (text.chars().count() as u16).min(body.right().saturating_sub(x));
            if w == 0 {
                break;
            }
            let ground = if *code == KeyCode::Esc { t.muted } else { t.green };
            buf.set_stringn(x, foot + 3, text, w as usize, Style::new().fg(t.inverse).bg(ground).bold());
            drawn.push((Rect { x, y: foot + 3, width: w, height: 1 }, Hit::Press(*code)));
            x += w + 2;
        }
        *s.drawn.borrow_mut() = drawn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let levels = |list: Own| list.default().iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let used = BTreeMap::from([("internal".to_string(), 3), ("secret".to_string(), 1)]);
        State::new("home".into(), vec![(Own::Classifications, levels(Own::Classifications), used), (Own::Criticalities, levels(Own::Criticalities), BTreeMap::new())])
    }

    fn press(s: &mut State, keys: &str) -> Outcome {
        keys.chars().map(|c| s.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))).last().unwrap_or(Outcome::Nothing)
    }

    fn code(s: &mut State, code: KeyCode) -> Outcome {
        s.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn drawn(s: &State) -> (Rect, Vec<String>) {
        let area = Rect::new(0, 0, WIDTH, height(s, 40));
        let mut buf = Buffer::empty(area);
        Dialog { state: s }.render(area, &mut buf);
        (area, (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect()).collect())
    }

    #[test]
    fn a_level_is_added_under_the_cursor_renamed_moved_and_deleted() {
        let mut s = state();
        // `a` makes a row under the one the keys are on and names it at once.
        press(&mut s, "ja");
        assert!(s.editing.is_some());
        press(&mut s, "restricted");
        code(&mut s, KeyCode::Enter);
        assert_eq!(s.drafts[0].levels, ["public", "internal", "restricted", "confidential", "regulated"]);
        assert_eq!(s.drafts[0].sel, 2, "the keys are on the level just named");
        // enter renames; what is typed goes after the name as it stands.
        code(&mut s, KeyCode::Enter);
        press(&mut s, " use");
        code(&mut s, KeyCode::Enter);
        assert_eq!(s.drafts[0].levels[2], "restricted use");
        // K and J move it up and down the order, the keys with it, and stop at the ends.
        press(&mut s, "KKK");
        assert_eq!((s.drafts[0].levels[0].as_str(), s.drafts[0].sel), ("restricted use", 0));
        press(&mut s, "J");
        assert_eq!(s.drafts[0].levels[..2], ["public", "restricted use"]);
        // d takes it out, and the keys stay in the list.
        press(&mut s, "d");
        assert!(s.drafts[0].is_default() && !s.changed(), "{:?}", s.drafts[0].levels);
        press(&mut s, "Gd");
        assert_eq!((s.drafts[0].levels.len(), s.drafts[0].sel), (3, 2));
        // D puts the defaults back.
        press(&mut s, "D");
        assert!(s.drafts[0].is_default());
    }

    #[test]
    fn a_name_the_file_would_not_keep_is_refused_and_a_new_row_left_blank_is_taken_out() {
        let mut s = state();
        // A new row with no name: enter and esc both take it out, the keys back where they were.
        press(&mut s, "a");
        code(&mut s, KeyCode::Enter);
        press(&mut s, "a");
        code(&mut s, KeyCode::Esc);
        assert!(s.editing.is_none() && !s.changed() && s.drafts[0].sel == 0);
        // A level already listed, and one the file reads as a comment, stay to be put right.
        press(&mut s, "a");
        press(&mut s, "internal");
        code(&mut s, KeyCode::Enter);
        assert!(s.editing.is_some() && s.error.as_deref().is_some_and(|e| e.contains("on the list")), "{:?}", s.error);
        for _ in 0.."internal".len() {
            code(&mut s, KeyCode::Backspace);
        }
        press(&mut s, "#x");
        code(&mut s, KeyCode::Enter);
        assert!(s.editing.is_some() && s.error.as_deref().is_some_and(|e| e.contains("#")));
        code(&mut s, KeyCode::Esc);
        // A rename emptied is refused, and esc leaves the level as it was.
        code(&mut s, KeyCode::Enter);
        for _ in 0.."public".len() {
            code(&mut s, KeyCode::Backspace);
        }
        code(&mut s, KeyCode::Enter);
        assert!(s.editing.is_some() && s.error.is_some());
        code(&mut s, KeyCode::Esc);
        assert_eq!(s.drafts[0].levels[0], "public");
        // A letter typed into a name is the name's: s does not save and d does not delete.
        press(&mut s, "a");
        assert_eq!(press(&mut s, "sd"), Outcome::Nothing);
        code(&mut s, KeyCode::Enter);
        assert_eq!(s.drafts[0].levels[1], "sd");
    }

    #[test]
    fn save_gives_the_lists_that_changed_and_esc_over_a_change_warns_once() {
        let mut s = state();
        assert_eq!(code(&mut s, KeyCode::Esc), Outcome::Close, "nothing changed: esc closes");
        assert_eq!(s.ready(), Ok(vec![]));
        // The other list, changed.
        code(&mut s, KeyCode::Tab);
        press(&mut s, "d");
        assert_eq!(press(&mut s, "s"), Outcome::Save);
        assert_eq!(s.ready(), Ok(vec![(Own::Criticalities, vec!["tier 2".to_string(), "tier 3".to_string()])]));
        assert_eq!(code(&mut s, KeyCode::Esc), Outcome::Nothing);
        assert!(s.error.as_deref().is_some_and(|e| e.contains("not saved")));
        // Another key takes the warning back; two in a row close.
        press(&mut s, "j");
        assert_eq!(code(&mut s, KeyCode::Esc), Outcome::Nothing);
        assert_eq!(code(&mut s, KeyCode::Esc), Outcome::Close);
        // A list with no level is not saved: it is said what to do.
        press(&mut s, "dd");
        assert!(s.ready().is_err_and(|e| e.contains("criticality tiers") && e.contains("D: the defaults")));
    }

    #[test]
    fn it_draws_each_list_with_its_counts_and_a_click_finds_tabs_rows_and_buttons() {
        let mut s = state();
        let (area, out) = drawn(&s);
        let text = out.join("\n");
        for want in ["lists — home", "DATA CLASSIFICATIONS", "CRITICALITY TIERS", "least sensitive first — the defaults: no data.classifications in this workbench", "the classification of: Entity", " 1  public", " 2  internal", "3 shapes", "not on the list: secret (1 shape)", " a  Add ", " enter  Rename ", " K  Up ", " J  Down ", " d  Delete ", " D  Defaults ", " s  Save ", " esc  Cancel "] {
            assert!(text.contains(want), "{want:?} in\n{text}");
        }
        assert!(s.contains(area.x + 1, area.y + 1) && !s.contains(area.right(), area.y));
        let at = |s: &State, want: Hit| s.drawn.borrow().iter().find(|(_, hit)| *hit == want).map(|(r, _)| *r).unwrap_or_else(|| panic!("{want:?}"));
        // A click on a row stands on it; the second of a double is enter.
        let row = at(&s, Hit::Row(2));
        assert_eq!(s.click(row.x + 3, row.y, 1), None);
        assert_eq!(s.drafts[0].sel, 2);
        assert_eq!(s.click(row.x + 3, row.y, 2), Some(KeyCode::Enter));
        // A button is its key.
        let add = at(&s, Hit::Press(KeyCode::Char('a')));
        assert_eq!(s.click(add.x + 1, add.y, 1), Some(KeyCode::Char('a')));
        // A click on the other tab turns to it; a changed list's tab is marked and its
        // file named.
        let tab = at(&s, Hit::List(1));
        assert_eq!(s.click(tab.x + 1, tab.y, 1), None);
        assert_eq!(s.on, 1);
        press(&mut s, "d");
        let text = drawn(&s).1.join("\n");
        assert!(text.contains("CRITICALITY TIERS •") && text.contains("file: application.criticalities") && text.contains("changed, not saved"), "{text}");
        // While a name is typed a click elsewhere keeps it first.
        press(&mut s, "a");
        press(&mut s, "gold");
        let _ = drawn(&s);
        let tab = at(&s, Hit::List(0));
        assert_eq!(s.click(tab.x + 1, tab.y, 1), None);
        assert!(s.editing.is_none() && s.on == 0 && s.drafts[1].levels.contains(&"gold".to_string()));
    }
}
