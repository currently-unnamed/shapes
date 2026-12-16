//! The expand picker — `e` on an element that came from a Foundry export, or from the
//! workbench's registry, lists what it is really connected to there that is not on this
//! diagram yet.
//!
//! Not `relpick`: that picks a relation *kind* for a line already being drawn between two
//! shapes that already exist. This picks *which real connection* to pull onto the canvas in
//! the first place — the row is the fact, not a choice of how to draw it, since the ontology
//! itself already says the verb, the cardinality, the labels. One purpose, so its own small
//! dialog, the same call `importdlg` made over folding a third mode into `start`.
//!
//! A connection is a line to something on this layer, a reference to something on the
//! layer beneath, or a box the thing is drawn in (`foundry_import::Via`) — and this dialog
//! knows none of them from the others. The
//! verb it reads a row aloud with is handed to it (`App::expand_rows` asks the ontology), so
//! what a line or a reference *says* is not written down a second time here.

use std::collections::BTreeSet;

use super::{chrome, theme};
use crate::foundry_import::Edge;
use crate::ontology::ShapeKind;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 64;

/// The title strip, the rows, a row of air, the buttons, a row of air and the hint.
pub fn height(rows: usize) -> u16 {
    (rows as u16 + 5).clamp(7, 22)
}

/// One connection this element could grow by, and what its far end already is (or would
/// become) — enough to render a row without `expandpick` knowing anything about the ontology
/// itself.
pub struct Row {
    pub edge: Edge,
    /// What the connection says, read from the element being expanded: a line's verb, or a
    /// reference's — "is embodied by" — as the ontology has it.
    pub verb: &'static str,
    pub other_kind: ShapeKind,
    pub other_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// Add just the row at this index.
    One(usize),
    /// Add the rows at these, which were picked.
    Picked(Vec<usize>),
    /// Add every row shown.
    All,
    Cancel,
}

/// What a click in the dialog lands on: a row, or one of its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Row(usize),
    /// Add what is picked — or the row the cursor is on, with nothing picked.
    Ok,
    /// Add every row.
    All,
    Cancel,
}

/// The buttons, in the order they are drawn: the key that is each, what it says, what it
/// is. The first is the one `enter` gives, and is lit.
const BUTTONS: [(&str, &str, Hit); 3] = [("enter", "OK", Hit::Ok), ("a", "Expand all", Hit::All), ("esc", "Cancel", Hit::Cancel)];

pub struct State {
    pub rows: Vec<Row>,
    pub sel: usize,
    /// The rows picked to be added together. None picked, OK adds the row the cursor is
    /// on: one connection is still two keys, `e` and `enter`.
    pub picked: BTreeSet<usize>,
    /// Where a stretch picked with shift started: the row last stood on without it.
    anchor: usize,
    /// How far the list is scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
    /// Where each row and button was drawn, written by the draw and read by a click and
    /// by the pointer resting: a long list scrolls, so only the draw knows where a row is.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl State {
    pub fn new(rows: Vec<Row>) -> State {
        State { rows, sel: 0, picked: BTreeSet::new(), anchor: 0, scroll: Default::default(), drawn: Default::default() }
    }

    /// The row or button at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// Stand on a row: the cursor there, and a stretch picked next starts from it. What
    /// is picked already stays picked.
    fn stand_on(&mut self, row: usize) {
        self.sel = row.min(self.rows.len().saturating_sub(1));
        self.anchor = self.sel;
    }

    /// Pick the row, or put it back.
    fn toggle(&mut self, row: usize) {
        if !self.picked.remove(&row) && row < self.rows.len() {
            self.picked.insert(row);
        }
    }

    /// Pick every row from where the stretch started to `row`, and stand there.
    fn stretch_to(&mut self, row: usize) {
        if self.rows.is_empty() {
            return;
        }
        self.sel = row.min(self.rows.len() - 1);
        self.picked.extend(self.anchor.min(self.sel)..=self.anchor.max(self.sel));
    }

    /// What OK adds: the rows picked, or the one the cursor is on.
    fn ok(&self) -> Outcome {
        match (self.rows.is_empty(), self.picked.is_empty()) {
            (true, _) => Outcome::Nothing,
            (false, true) => Outcome::One(self.sel),
            (false, false) => Outcome::Picked(self.picked.iter().copied().collect()),
        }
    }

    /// A click, at a screen cell: on a row it stands there and picks the row, or puts
    /// it back — `space` there — and with shift held picks the stretch from the row
    /// last clicked; on a button it is the button.
    ///
    /// A plain click only stood on the row once, and picking took ctrl or shift. Neither
    /// reaches the app from a great many hands: most terminals keep shift+click for
    /// selecting text, and a Mac's makes ctrl+click the right button. So nothing could
    /// be picked with the mouse at all. A click picks; it still adds nothing — OK adds.
    pub fn click(&mut self, col: u16, row: u16, mods: KeyModifiers) -> Outcome {
        match self.hovered(col, row).map(|(_, hit)| hit) {
            Some(Hit::Row(i)) if mods.contains(KeyModifiers::SHIFT) => self.stretch_to(i),
            Some(Hit::Row(i)) => {
                self.stand_on(i);
                self.toggle(i);
            }
            Some(Hit::Ok) => return self.ok(),
            Some(Hit::All) if !self.rows.is_empty() => return Outcome::All,
            Some(Hit::Cancel) => return Outcome::Cancel,
            _ => {}
        }
        Outcome::Nothing
    }

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        let n = self.rows.len();
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        // Up or down a row; with shift held the rows gone over are picked.
        let step = match k.code {
            KeyCode::Char('j') | KeyCode::Down => Some((1, shift)),
            KeyCode::Char('k') | KeyCode::Up => Some((n.saturating_sub(1), shift)),
            KeyCode::Char('J') => Some((1, true)),
            KeyCode::Char('K') => Some((n.saturating_sub(1), true)),
            _ => None,
        };
        if let Some((by, picking)) = step {
            if n > 0 && picking {
                // A stretch stops at the ends: it does not come round.
                let to = if by == 1 { (self.sel + 1).min(n - 1) } else { self.sel.saturating_sub(1) };
                self.stretch_to(to);
            } else if n > 0 {
                self.stand_on((self.sel + by) % n);
            }
            return Outcome::Nothing;
        }
        match k.code {
            KeyCode::Esc => Outcome::Cancel,
            KeyCode::Char('g') => {
                self.stand_on(0);
                Outcome::Nothing
            }
            KeyCode::Char('G') => {
                self.stand_on(n.saturating_sub(1));
                Outcome::Nothing
            }
            KeyCode::Char(' ') if n > 0 => {
                self.toggle(self.sel);
                self.anchor = self.sel;
                Outcome::Nothing
            }
            KeyCode::Enter => self.ok(),
            KeyCode::Char('a') | KeyCode::Char('A') if n > 0 => Outcome::All,
            _ => Outcome::Nothing,
        }
    }
}

/// The mark a row wears in its layer's colour.
const LAYER: &str = "■";

/// A row, read aloud: "creates Order (Object Type)".
fn describe(row: &Row) -> String {
    format!("{} {} ({})", row.verb, row.other_label, row.other_kind.name())
}

pub struct Dialog<'a> {
    pub state: &'a State,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let mut drawn: Vec<(Rect, Hit)> = Vec::new();
        let inner = chrome::panel(buf, area, "expand — what this connects to", theme::t().aqua);
        let hint = " j/k move   space, click: pick   shift+j/k: pick a stretch   ■ its layer";
        let body = chrome::hint(buf, inner, hint);
        if body.height < 3 {
            *s.drawn.borrow_mut() = drawn;
            return;
        }
        // The buttons, along the bottom and set to the right-hand edge, as a dialog's
        // are: each with its key, the one enter gives lit. OK says how many it adds.
        let ok = match s.picked.len() {
            0 => "OK".to_string(),
            n => format!("OK — add {n}"),
        };
        let words: Vec<(String, Hit)> = BUTTONS.iter().map(|(key, what, hit)| (format!(" {key}  {} ", if *hit == Hit::Ok { ok.as_str() } else { what }), *hit)).collect();
        let wide: u16 = words.iter().map(|(w, _)| w.chars().count() as u16 + 2).sum::<u16>().saturating_sub(2);
        let y = body.bottom() - 2;
        let mut x = body.right().saturating_sub(wide + 1).max(body.x);
        for (text, hit) in &words {
            let w = (text.chars().count() as u16).min(body.right().saturating_sub(x));
            if w == 0 {
                break;
            }
            let ground = if *hit == Hit::Ok { theme::t().aqua } else { theme::t().muted };
            buf.set_stringn(x, y, text, w as usize, Style::new().fg(theme::t().inverse).bg(ground).bold());
            drawn.push((Rect { x, y, width: w, height: 1 }, *hit));
            x += w + 2;
        }
        // The rows have what is over the buttons and the row of air above them.
        let list = Rect { height: body.height - 3, ..body };
        if s.rows.is_empty() {
            Paragraph::new(Line::styled(" nothing left to add", Style::new().fg(theme::t().dim))).render(list, buf);
            *s.drawn.borrow_mut() = drawn;
            return;
        }
        let view = list.height as usize;
        let off = s.scroll.offset(s.sel, s.rows.len(), view);
        let lines: Vec<Line> = s
            .rows
            .iter()
            .enumerate()
            .skip(off)
            .take(view)
            .enumerate()
            .map(|(k, (i, row))| {
                let (on, picked) = (i == s.sel, s.picked.contains(&i));
                drawn.push((Rect { y: list.y + k as u16, height: 1, ..list }, Hit::Row(i)));
                // A box to each row, ticked when it is picked: what OK will add.
                let tick = format!("{}{} ", chrome::marker(on), if picked { "☑" } else { "☐" });
                let style = match (on, picked) {
                    (true, _) => Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold(),
                    (false, true) => Style::new().fg(theme::t().aqua).bold(),
                    (false, false) => Style::new().fg(theme::t().bright),
                };
                // A square in the colour of the layer the far end is of: the layer it is
                // drawn on when it is added. On the panel's own ground whichever row the
                // cursor is on — the row's accent would hide a layer of nearly its colour.
                let layer = Style::new().fg(theme::layer_color(row.other_kind.layer())).bg(theme::t().panel);
                let rest = format!(" {}", describe(row));
                let pad = (list.width as usize).saturating_sub(tick.chars().count() + LAYER.chars().count());
                Line::from(vec![Span::styled(tick, style), Span::styled(LAYER, layer), Span::styled(format!("{rest:<pad$}"), style)])
            })
            .collect();
        Paragraph::new(lines).render(list, buf);
        *s.drawn.borrow_mut() = drawn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundry_import::Via;
    use crate::ontology::RelationKind;
    use crossterm::event::KeyModifiers;

    fn row(kind: RelationKind, to: &str) -> Row {
        Row {
            edge: Edge { via: Via::Line(kind), from: "src".into(), to: to.into(), tail_label: None, head_label: None, center_label: None, facts: Default::default(), many_to_many: false, fk_property_api_name: None },
            verb: kind.verb(),
            other_kind: ShapeKind::ObjectType,
            other_label: to.into(),
        }
    }

    fn press(s: &mut State, code: KeyCode) -> Outcome {
        s.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn moving_and_picking_one() {
        let mut s = State::new(vec![row(RelationKind::LinkType, "a"), row(RelationKind::Creates, "b")]);
        assert_eq!(press(&mut s, KeyCode::Char('j')), Outcome::Nothing);
        assert_eq!(s.sel, 1);
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::One(1));
    }

    #[test]
    fn a_adds_everything_shown() {
        let mut s = State::new(vec![row(RelationKind::LinkType, "a"), row(RelationKind::Creates, "b")]);
        assert_eq!(press(&mut s, KeyCode::Char('a')), Outcome::All);
    }

    #[test]
    fn esc_cancels_and_an_empty_list_adds_nothing() {
        let mut s = State::new(vec![]);
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Nothing, "nothing to add");
        assert_eq!(press(&mut s, KeyCode::Esc), Outcome::Cancel);
    }

    #[test]
    fn a_row_is_read_aloud_by_the_verb_it_was_given_and_a_click_finds_it() {
        let mut s = State::new(vec![row(RelationKind::LinkType, "Order"), row(RelationKind::Creates, "Invoice")]);
        // A reference has no kind of line to ask for a verb: the row carries the words.
        s.rows[1].edge.via = Via::Reference;
        s.rows[1].verb = "is embodied by";
        s.rows[1].other_kind = ShapeKind::Storage;
        let area = Rect::new(0, 0, WIDTH, height(2));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s }.render(area, &mut buf);
        let out: String = (0..area.height).flat_map(|y| (0..area.width).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains(&format!("{} Order (Object Type)", RelationKind::LinkType.verb())), "{out}");
        assert!(out.contains("is embodied by Invoice (Storage)"), "{out}");
        assert!(out.contains("☐ ") && !out.contains("☑"), "a box to each row, none ticked: {out}");
        // Each row wears a square in the colour of the layer its far end is of.
        let square = |y: u16| (0..area.width).find(|x| buf[(*x, y)].symbol() == LAYER).map(|x| buf[(x, y)].fg);
        assert_eq!(square(1), Some(theme::layer_color(ShapeKind::ObjectType.layer())));
        assert_eq!(square(2), Some(theme::layer_color(ShapeKind::Storage.layer())));
        assert_ne!(square(1), square(2), "two layers, two colours");
        assert_eq!(s.hovered(3, 0), None, "the title strip");
        assert_eq!(s.hovered(3, 1).map(|(_, hit)| hit), Some(Hit::Row(0)));
        assert_eq!(s.hovered(3, 2).map(|(_, hit)| hit), Some(Hit::Row(1)));
        assert_eq!(press(&mut s, KeyCode::Char('G')), Outcome::Nothing);
        assert_eq!(s.sel, 1);
        assert_eq!(press(&mut s, KeyCode::Char('g')), Outcome::Nothing);
        assert_eq!(s.sel, 0);
    }

    fn three() -> State {
        State::new(vec![row(RelationKind::LinkType, "a"), row(RelationKind::Creates, "b"), row(RelationKind::LinkType, "c"), row(RelationKind::Creates, "d")])
    }

    fn drawn(s: &State) -> (Rect, Vec<String>) {
        let area = Rect::new(0, 0, WIDTH, height(s.rows.len()));
        let mut buf = Buffer::empty(area);
        Dialog { state: s }.render(area, &mut buf);
        (area, (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect()).collect())
    }

    #[test]
    fn space_picks_a_row_and_shift_a_stretch_and_ok_adds_what_is_picked() {
        let mut s = three();
        // Nothing picked, OK is the row the cursor is on.
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::One(0));
        // space picks the row and again puts it back.
        press(&mut s, KeyCode::Char(' '));
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Picked(vec![0]));
        press(&mut s, KeyCode::Char(' '));
        assert!(s.picked.is_empty());
        // shift+j, and shift with the arrow, pick the rows gone over; a plain move keeps them.
        press(&mut s, KeyCode::Char('j'));
        press(&mut s, KeyCode::Char('J'));
        s.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!((s.sel, s.picked.iter().copied().collect::<Vec<_>>()), (3, vec![1, 2, 3]));
        s.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(s.sel, 3, "a stretch stops at the end");
        press(&mut s, KeyCode::Char('g'));
        assert_eq!(press(&mut s, KeyCode::Enter), Outcome::Picked(vec![1, 2, 3]), "what is picked, not where the cursor went after");
        // Picked rows are ticked, and OK says how many it adds.
        let (_, out) = drawn(&s);
        assert!(out[1].contains("▸☐") && out[2].contains("☑") && out[4].contains("☑"), "{out:#?}");
        assert!(out.iter().any(|r| r.contains(" enter  OK — add 3 ") && r.contains(" a  Expand all ") && r.trim_end().ends_with(" esc  Cancel")), "{out:#?}");
    }

    #[test]
    fn the_buttons_are_clicked_and_a_click_on_a_row_picks_it_or_puts_it_back_and_shift_a_stretch() {
        let mut s = three();
        let (area, out) = drawn(&s);
        assert!(out[area.height as usize - 3].contains(" enter  OK ") && out[area.height as usize - 4].trim().is_empty(), "the buttons under a row of air: {out:#?}");
        let at = |s: &State, want: Hit| s.drawn.borrow().iter().find(|(_, hit)| *hit == want).map(|(r, _)| *r).unwrap_or_else(|| panic!("{want:?}"));
        let none = KeyModifiers::NONE;
        // A click on a row stands on it and picks it, and adds nothing: OK is what adds.
        // A second click puts it back.
        let r = at(&s, Hit::Row(2));
        assert_eq!(s.click(r.x + 3, r.y, none), Outcome::Nothing);
        assert_eq!((s.sel, s.picked.iter().copied().collect::<Vec<_>>()), (2, vec![2]));
        assert_eq!(s.click(r.x + 3, r.y, none), Outcome::Nothing);
        assert_eq!((s.sel, s.picked.len()), (2, 0));
        // A click on another picks that one too; shift+click, the stretch from the row
        // last clicked. With ctrl held it is the same click.
        let r = at(&s, Hit::Row(0));
        assert_eq!(s.click(r.x + 3, r.y, none), Outcome::Nothing);
        assert_eq!(s.picked.iter().copied().collect::<Vec<_>>(), [0]);
        let r = at(&s, Hit::Row(2));
        s.click(r.x + 3, r.y, KeyModifiers::SHIFT);
        assert_eq!(s.picked.iter().copied().collect::<Vec<_>>(), [0, 1, 2]);
        s.click(r.x + 3, r.y, KeyModifiers::CONTROL);
        assert_eq!(s.picked.iter().copied().collect::<Vec<_>>(), [0, 1], "a click on one picked puts it back");
        // The three buttons.
        let (ok, all, cancel) = (at(&s, Hit::Ok), at(&s, Hit::All), at(&s, Hit::Cancel));
        assert!(ok.right() < all.x && all.right() < cancel.x && cancel.right() == area.right() - 2, "in a row, set to the right");
        assert_eq!(s.click(ok.x + 1, ok.y, none), Outcome::Picked(vec![0, 1]));
        assert_eq!(s.click(all.x + 1, all.y, none), Outcome::All);
        assert_eq!(s.click(cancel.x + 1, cancel.y, none), Outcome::Cancel);
        assert_eq!(s.click(ok.right(), ok.y, none), Outcome::Nothing, "between two buttons is neither");
        // With nothing to add, OK and Expand all add nothing, and Cancel still closes.
        let mut empty = State::new(vec![]);
        let _ = drawn(&empty);
        let (ok, all, cancel) = (at(&empty, Hit::Ok), at(&empty, Hit::All), at(&empty, Hit::Cancel));
        assert_eq!((empty.click(ok.x, ok.y, none), empty.click(all.x, all.y, none), empty.click(cancel.x, cancel.y, none)), (Outcome::Nothing, Outcome::Nothing, Outcome::Cancel));
    }
}
