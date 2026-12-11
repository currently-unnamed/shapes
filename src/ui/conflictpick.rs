//! `:import`'s second time — what a fresh Foundry ontology export changed, and what to do
//! about the types the workbench draws differently from it. Modelled on `importdlg.rs`'s
//! split of state from key handling, not `expandpick.rs`'s: a conflict is a two-way decision
//! with a diff to show, not a plain pick-from-a-list.
//!
//! It opens on what changed since the export before — the types that are new, that changed
//! and that are gone, by name (`foundry_import::Changes`) — when there was an export before
//! and anything did; `enter` goes on. Then the conflicts, one a resource
//! (`registry::Conflict`): `k` keeps it as it is drawn, `i` takes the import's; `K`/`I`
//! answer the same for every one still queued; `esc`/`q` stops early. Whatever is left
//! undecided is **kept** — the default that changes nothing. What was answered "take" is
//! gathered in `taken` and carried out by `App` when the dialog closes, all at once: taking
//! rewrites every shape that draws the resource, in the diagrams that are open and in the
//! files that are not.

use super::{chrome, theme};
use crate::foundry_import::Changes;
use crate::registry::Conflict;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 70;
pub const HEIGHT: u16 = 20;

/// What a key means — `State` keeps the answers and `App` carries them out, the same
/// table-describes-mod-acts split every dialog here keeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Nothing,
    /// What changed has been read: on to the conflicts, if there are any.
    Read,
    Resolve { take_incoming: bool },
    ResolveAll { take_incoming: bool },
    Done,
}

pub struct State {
    /// What the export changed since the one before. Empty on a first import, which has
    /// nothing to be compared with — and then the dialog opens straight on the conflicts.
    pub changes: Changes,
    /// Whether `changes` is still what is showing.
    pub reading: bool,
    pub conflicts: Vec<Conflict>,
    pub i: usize,
    /// The conflicts answered "take the import's", in the order they were answered.
    pub taken: Vec<Conflict>,
    stopped: bool,
}

impl State {
    pub fn new(changes: Changes, conflicts: Vec<Conflict>) -> State {
        State { reading: !changes.is_empty(), changes, conflicts, i: 0, taken: Vec::new(), stopped: false }
    }

    pub fn current(&self) -> Option<&Conflict> {
        self.conflicts.get(self.i)
    }

    pub fn read(&mut self) {
        self.reading = false;
    }

    /// The conflict in front, answered: taken or kept, and on to the next.
    pub fn answer(&mut self, take_incoming: bool) {
        self.reading = false;
        if let Some(c) = self.current().filter(|_| take_incoming).cloned() {
            self.taken.push(c);
        }
        self.i += 1;
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }

    /// Nothing left to show or ask: stopped, or read and answered to the end.
    pub fn finished(&self) -> bool {
        self.stopped || (!self.reading && self.current().is_none())
    }

    pub fn key(&self, k: KeyEvent) -> Outcome {
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => Outcome::Done,
            KeyCode::Enter | KeyCode::Char(' ') if self.reading => Outcome::Read,
            // Nothing is answered from the page that says what changed: the question has
            // not been shown yet.
            _ if self.reading => Outcome::Nothing,
            KeyCode::Char('k') => Outcome::Resolve { take_incoming: false },
            KeyCode::Char('i') => Outcome::Resolve { take_incoming: true },
            KeyCode::Char('K') => Outcome::ResolveAll { take_incoming: false },
            KeyCode::Char('I') => Outcome::ResolveAll { take_incoming: true },
            _ => Outcome::Nothing,
        }
    }
}

pub struct Dialog<'a> {
    pub state: &'a State,
}

/// As many of `lines` as there is room for, and — when there is not room for all — how many
/// were left out, said on the last row instead of silently dropped.
fn fitted(mut lines: Vec<Line<'static>>, room: usize, more: &str) -> Vec<Line<'static>> {
    if lines.len() > room && room > 0 {
        let left_out = lines.len() - (room - 1);
        lines.truncate(room - 1);
        lines.push(Line::styled(format!(" … and {left_out} more{more}"), Style::new().fg(theme::t().dim)));
    }
    lines
}

impl Dialog<'_> {
    /// What changed since the export before: the types, by name, and the connections,
    /// counted.
    fn changes(&self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let inner = chrome::panel(buf, area, "shapes — what the import changed", theme::t().yellow);
        let hint = match s.conflicts.len() {
            0 => " enter / esc close".to_string(),
            1 => " enter the 1 type drawn differently   esc keeps it as drawn".to_string(),
            n => format!(" enter the {n} types drawn differently   esc keeps them as drawn"),
        };
        let body = chrome::hint(buf, inner, &hint);
        let c = &s.changes;
        let mut lines = vec![Line::styled(" since the last export — + new   ~ changed   - gone", Style::new().fg(theme::t().dim)), Line::raw("")];
        for (names, mark, colour) in [(&c.added, '+', theme::t().green), (&c.changed, '~', theme::t().yellow), (&c.removed, '-', theme::t().red)] {
            lines.extend(names.iter().map(|n| Line::styled(format!(" {mark} {n}"), Style::new().fg(colour))));
        }
        if c.connections_added + c.connections_removed > 0 {
            lines.push(Line::styled(format!("   connections: {} new, {} gone", c.connections_added, c.connections_removed), Style::new().fg(theme::t().ink)));
        }
        if !c.removed.is_empty() {
            lines.push(Line::styled("   what is gone stays drawn, and :lint goes to it", Style::new().fg(theme::t().dim)));
        }
        Paragraph::new(fitted(lines, body.height as usize, " — :tree lists what there is now")).render(body, buf);
    }
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        if s.reading {
            return self.changes(area, buf);
        }
        let title = format!("shapes — resolve conflict {} of {}", (s.i + 1).min(s.conflicts.len().max(1)), s.conflicts.len());
        let inner = chrome::panel(buf, area, &title, theme::t().yellow);
        // Sixty-eight columns: the manual (:help conflicts) says the rest are kept.
        let hint = " k keep   i take the import's   K / I the same for all left   esc stops";
        let body = chrome::hint(buf, inner, hint);
        if body.height < 4 {
            return;
        }
        let Some(c) = s.current() else {
            Paragraph::new(Line::styled(" nothing left to resolve", Style::new().fg(theme::t().dim))).render(body, buf);
            return;
        };
        let shapes = format!("{} shape{}", c.shapes, if c.shapes == 1 { "" } else { "s" });
        let closed = match c.files.len() {
            0 => "all of them open here".to_string(),
            1 => "1 file not open would be rewritten".to_string(),
            n => format!("{n} files not open would be rewritten"),
        };
        let mut lines = vec![
            Line::styled(format!(" {} · {}", c.name, c.kind.name()), Style::new().fg(theme::t().bright).bold()),
            Line::styled(format!(" drawn differently by {shapes} — {closed}"), Style::new().fg(theme::t().dim)),
            Line::raw(""),
            Line::styled(" as drawn → as the import has it", Style::new().fg(theme::t().dim)),
        ];
        for d in &c.differences {
            let colour = match d.mark {
                '+' => theme::t().green,
                '-' => theme::t().red,
                _ => theme::t().yellow,
            };
            lines.push(Line::styled(format!(" {} {}", d.mark, d.text), Style::new().fg(colour)));
        }
        Paragraph::new(fitted(lines, body.height as usize, "")).render(body, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundry_import::Difference;
    use crate::ontology::ShapeKind;
    use crossterm::event::KeyModifiers;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn shift(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::SHIFT)
    }

    fn sample() -> Vec<Conflict> {
        let conflict = |rid: &str, name: &str, row: &str| Conflict {
            rid: rid.into(),
            kind: ShapeKind::ObjectType,
            name: name.into(),
            differences: vec![Difference { mark: '+', text: format!("{row}: string") }],
            shapes: 1,
            files: Vec::new(),
        };
        vec![conflict("ri.a", "A", "name"), conflict("ri.b", "B", "email")]
    }

    fn asking() -> State {
        State::new(Changes::default(), sample())
    }

    #[test]
    fn k_and_i_answer_one_conflict_and_esc_stops() {
        let s = asking();
        assert_eq!(s.key(press(KeyCode::Char('k'))), Outcome::Resolve { take_incoming: false });
        assert_eq!(s.key(press(KeyCode::Char('i'))), Outcome::Resolve { take_incoming: true });
        assert_eq!(s.key(press(KeyCode::Esc)), Outcome::Done);
        assert_eq!(s.key(press(KeyCode::Char('q'))), Outcome::Done);
    }

    #[test]
    fn shift_k_and_i_answer_every_conflict_left() {
        let s = asking();
        assert_eq!(s.key(shift(KeyCode::Char('K'))), Outcome::ResolveAll { take_incoming: false });
        assert_eq!(s.key(shift(KeyCode::Char('I'))), Outcome::ResolveAll { take_incoming: true });
    }

    #[test]
    fn answers_walk_the_queue_and_only_what_was_taken_is_gathered() {
        let mut s = asking();
        assert_eq!(s.current().unwrap().name, "A");
        s.answer(false);
        assert_eq!(s.current().unwrap().name, "B");
        assert!(!s.finished());
        s.answer(true);
        assert!(s.current().is_none() && s.finished());
        assert_eq!(s.taken.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["B"], "A was kept as drawn");
    }

    #[test]
    fn what_changed_is_read_before_anything_is_asked() {
        let changes = Changes { added: vec!["Invoice · Object Type".into()], ..Changes::default() };
        let mut s = State::new(changes, sample());
        assert!(s.reading && !s.finished());
        assert_eq!(s.key(press(KeyCode::Char('i'))), Outcome::Nothing, "the question has not been shown yet");
        assert_eq!(s.key(press(KeyCode::Enter)), Outcome::Read);
        s.read();
        assert!(!s.finished(), "and then the conflicts");
        assert_eq!(s.key(press(KeyCode::Char('i'))), Outcome::Resolve { take_incoming: true });
        // With nothing drawn differently there is only the reading, and it ends there.
        let mut alone = State::new(Changes { removed: vec!["Old · Object Type".into()], ..Changes::default() }, Vec::new());
        alone.read();
        assert!(alone.finished());
    }
}
