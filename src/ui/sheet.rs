//! The properties dialog — everything that can be set on whatever the cursor is on.
//!
//! A small dialog right beside the shape it is about, with a tab across its top for each
//! sort of property — style, text, arrange. `c` opens it, and so does *Properties* on the
//! menu a right-click raises. It has the keyboard and the mouse while it is up, and it is
//! got rid of as easily as it was got: `esc`, or a click anywhere off it. `tab` turns to
//! the next tab, or a click on one does; a click picks a field and a double click steps
//! into it.
//!
//! Lean on purpose: a name and a value a row, nothing else. What sort of value a field
//! takes, and the keys that change it, are said once — on the dialog's last line, for the
//! field under the cursor — rather than beside every row.
//!
//! It was a pane docked down the right-hand side once, that stayed up and followed the
//! cursor. That put a column of settings permanently beside the picture, and left two
//! things on screen wanting the keyboard. A dialog is asked for, used and gone — and
//! being beside its shape, the eye does not have to travel to it.
//!
//! Which tab and field you were on is remembered, so tuning six lines is still the same
//! few keys on each.
//!
//! Inside it the grammar is the one used everywhere else: `j`/`k` field, `i` step in and
//! type, `h`/`l` cycle a choice, `t` the label, `enter` on an action runs it. Every commit is
//! one undo step, and lands on the diagram at once. The fields come from `form`; this file
//! only shows them and takes keys.

use super::canvas::Target;
use super::form::{self, Field, Tab, Unit};
use super::{chrome, theme};
use crate::model::{Document, ElementId};
use ratatui::prelude::*;

/// How wide the dialog is: a name and a value on one line, and no wider — it sits beside
/// a shape, and should not cover the diagram to do it.
pub const WIDTH: u16 = 40;
/// The width of a field's name.
const NAME_W: usize = 13;
/// The cells left clear between the dialog and the thing it is beside.
const GAP: i32 = 2;
/// How wide the browsers that still dock down the right — the drawing layers, a shape's
/// rows — are when they do.
pub const DOCK_WIDTH: u16 = 40;
/// Narrower than this, the terminal cannot spare a dock, and they float instead.
pub const DOCK_MIN: u16 = 100;

/// What a click on the dialog lands on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Tab(Tab),
    /// A field of the tab showing, by its place in that tab.
    Field(usize),
}

pub struct State {
    pub target: Option<Target>,
    /// Held on the diagram by `:diagram`: the sheet stops following the cursor until it
    /// loses the keyboard.
    pub pinned: bool,
    pub tab: Tab,
    pub sel: usize,
    pub editing: Option<super::input::Input>,
    /// Whether the sheet has the keyboard.
    pub focused: bool,
    /// The field last stood on, by name — what a retarget tries to land on again.
    remembered: Option<&'static str>,
    /// Every field of the target, all tabs.
    all: Vec<Field>,
    /// The picked set, when the target is `Picked`.
    pub picked: Vec<ElementId>,
    /// The lists of the workbench the sheet was opened in, for the facts chosen from them.
    scheme: crate::ontology::Scheme,
    /// Where each tab and each field was last drawn — written by the draw, read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl State {
    /// Open on a target: the style tab for a shape; for a relation node, the text tab on that
    /// node's label, which is what you most often came for.
    pub fn open(doc: &Document, target: Option<Target>, picked: &[ElementId], scheme: crate::ontology::Scheme) -> State {
        let mut s = State { scheme, target: None, pinned: false, tab: Tab::Style, sel: 0, editing: None, focused: true, remembered: None, all: Vec::new(), picked: Vec::new(), drawn: Default::default() };
        if let Some(Target::Relation(_, node)) = target {
            s.tab = Tab::Text;
            s.remembered = Some(form::node_field(node));
        }
        s.retarget(doc, target, picked);
        s
    }

    /// Point the sheet at what the cursor is on now. Keeps the tab, and the field by name
    /// where the new item has it; a shape and a link share `colour` and `label`, so walking
    /// from one to the other keeps the same field under the cursor as often as not.
    pub fn retarget(&mut self, doc: &Document, target: Option<Target>, picked: &[ElementId]) {
        if self.target != target {
            self.editing = None;
        }
        self.target = target;
        self.picked = picked.to_vec();
        self.all = target.and_then(|t| form::fields_in(doc, t, picked, &self.scheme)).unwrap_or_default();
        // A tab is shown where the thing has fields on it: a plain shape has no facts.
        // The tab showing has gone with the thing it was on — the first there is.
        if !self.tabs().contains(&self.tab) {
            self.tab = self.tabs().first().copied().unwrap_or(Tab::Style);
        }
        let want = self.remembered.or_else(|| self.field().map(|f| f.name));
        let in_tab = self.fields();
        self.sel = want.and_then(|n| in_tab.iter().position(|f| f.name == n)).unwrap_or(0);
    }

    /// Re-read every value after a commit.
    pub fn refresh(&mut self, doc: &Document) {
        let target = self.target;
        let keep = self.remembered;
        let picked = std::mem::take(&mut self.picked);
        self.retarget(doc, target, &picked);
        self.remembered = keep;
    }

    /// The tabs there are for what the sheet is on: each that has a field, in their order.
    /// Every tab with nothing under the cursor, so the strip is whole.
    pub fn tabs(&self) -> Vec<Tab> {
        match self.all.is_empty() {
            true => Tab::ALL.to_vec(),
            false => Tab::ALL.into_iter().filter(|t| self.all.iter().any(|f| f.tab == *t)).collect(),
        }
    }

    /// The fields of the current tab.
    pub fn fields(&self) -> Vec<&Field> {
        self.all.iter().filter(|f| f.tab == self.tab).collect()
    }

    pub fn field(&self) -> Option<&Field> {
        self.fields().get(self.sel).copied()
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.fields().len() as isize;
        if n == 0 {
            return;
        }
        self.sel = (self.sel as isize + delta).rem_euclid(n) as usize;
        self.remembered = self.field().map(|f| f.name);
    }

    pub fn next_tab(&mut self, forward: bool) {
        let tabs = self.tabs();
        let i = tabs.iter().position(|t| *t == self.tab).unwrap_or(0) as isize;
        let n = tabs.len() as isize;
        self.go_tab(tabs[(i + if forward { 1 } else { -1 }).rem_euclid(n) as usize]);
    }

    /// Turn to a tab, onto its first field.
    pub fn go_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.editing = None;
        self.sel = 0;
        self.remembered = self.field().map(|f| f.name);
    }

    /// Stand on a field of the tab showing.
    pub fn go_field(&mut self, at: usize) {
        if at < self.fields().len() {
            self.sel = at;
            self.remembered = self.field().map(|f| f.name);
        }
    }

    /// What was drawn at a screen cell: a tab, or a field.
    pub fn hit(&self, col: u16, row: u16) -> Option<Hit> {
        self.hovered(col, row).map(|(_, h)| h)
    }

    /// The tab or field at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn step_in(&mut self) {
        if let Some(f) = self.field()
            && f.unit != Unit::Action
        {
            self.editing = Some(super::input::Input::new(f.value.clone()));
        }
    }

    /// `t`: the label, wherever the sheet is — the text tab, on the label.
    pub fn step_into_text(&mut self) {
        self.tab = Tab::Text;
        let found = {
            let fs = self.fields();
            fs.iter()
                .position(|f| f.name == "label")
                .or_else(|| fs.iter().position(|f| f.unit == Unit::Text))
                .map(|i| (i, fs[i].name))
        };
        if let Some((i, name)) = found {
            self.sel = i;
            self.remembered = Some(name);
            self.step_in();
        }
    }

    /// The value `h`/`l` move to: the next choice on a choice field, one more or one less
    /// on a number.
    pub fn cycled(&self, delta: isize, doc: &Document) -> Option<String> {
        let f = self.field()?;
        let names = match f.unit {
            Unit::Layer => form::layer_choices(doc),
            u => match u.choices() {
                Some(names) => names,
                None => return u.step(&f.value, delta),
            },
        };
        let n = names.len() as isize;
        // A value that is none of the choices — a `custom` look — steps onto the first one
        // going forward and the last going back, rather than skipping one.
        let i = match names.iter().position(|x| *x == f.value) {
            Some(i) => (i as isize + delta).rem_euclid(n),
            None if delta > 0 => 0,
            None => n - 1,
        };
        Some(names[i as usize].clone())
    }
}

pub struct Sheet<'a> {
    pub state: &'a State,
    pub doc: &'a Document,
}

/// How tall the dialog is: its title, its tabs, the fields of the tab showing, and one
/// line of keys — no taller than it has to be, since it sits beside the thing it is about.
pub fn height(state: &State, avail: u16) -> u16 {
    ((state.fields().len().max(1) + 3) as u16).min(avail)
}

/// Where the dialog goes: right beside what it is about — `beside`, that thing's box on
/// the screen — so the properties and the shape are read together and the eye does not
/// travel. To its right if there is room, else to its left, else wherever it fits; and in
/// the middle of `within` when it is about nothing with a place, like the diagram itself.
pub fn place(within: Rect, beside: Option<Rect>, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(within.width), h.min(within.height));
    let Some(b) = beside else { return chrome::centered(within, w, h) };
    let fits = |x: i32| x >= within.x as i32 && x + w as i32 <= within.right() as i32;
    let (right, left) = (b.right() as i32 + GAP, b.x as i32 - GAP - w as i32);
    let x = match (fits(right), fits(left)) {
        (true, _) => right,
        (false, true) => left,
        // No room either side: over it, as far right as the screen allows.
        _ => (within.right() as i32 - w as i32).max(within.x as i32),
    };
    // Level with the top of the thing, and pulled up if that would run off the bottom.
    let y = (b.y as i32).clamp(within.y as i32, (within.bottom() as i32 - h as i32).max(within.y as i32));
    Rect { x: x as u16, y: y as u16, width: w, height: h }
}

impl Widget for Sheet<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let (what, accent) = match s.target {
            Some(Target::Element(id)) => match self.doc.element(id) {
                Some(e) => (e.display(), theme::layer_color(e.kind.layer())),
                None => ("shape".to_string(), theme::t().aqua),
            },
            Some(Target::Relation(id, _)) => match self.doc.relation(id) {
                Some(r) => (r.kind.name().to_string(), theme::t().structure),
                None => ("relation".to_string(), theme::t().aqua),
            },
            Some(Target::Diagram) => (self.doc.metadata.title.clone().unwrap_or_else(|| "diagram".into()), theme::t().sand),
            Some(Target::Picked) => (format!("{} shapes picked", s.picked.len()), theme::t().green),
            None => ("nothing selected".to_string(), theme::t().dim),
        };
        let inner = chrome::panel(buf, area, &what, accent);
        // One line of keys, and it is about the field under the cursor: what sort of value
        // it takes, and the one or two keys that change it. Everything else is in `?`.
        let hint = match (s.editing.is_some(), s.field()) {
            (true, _) => " type · enter".to_string(),
            (false, Some(f)) if f.unit == Unit::Action => " enter does it · esc".to_string(),
            // The keys first, since they are what is needed; then what the value is, for
            // as much of it as there is room.
            (false, Some(f)) if f.unit.is_number() => format!(" h/l ±1 · i types · esc — {}", f.unit.name()),
            (false, Some(f)) => format!(" h/l · i types · esc — {}", f.unit.name()),
            (false, None) => " esc".to_string(),
        };
        let body = chrome::hint(buf, inner, &hint);
        let mut drawn = s.drawn.borrow_mut();
        drawn.clear();
        if body.height < 2 {
            return;
        }
        // The tabs, across the top: the one showing is a block of the dialog's colour.
        let mut x = body.x;
        for t in s.tabs() {
            let label = format!(" {} ", t.name());
            let w = label.chars().count() as u16;
            let style = match t == s.tab {
                true => Style::new().fg(theme::t().inverse).bg(accent).bold(),
                false => Style::new().fg(theme::t().muted),
            };
            buf.set_stringn(x, body.y, &label, body.right().saturating_sub(x) as usize, style);
            drawn.push((Rect { x, y: body.y, width: w, height: 1 }, Hit::Tab(t)));
            x += w + 1;
        }
        // The fields of the tab showing: a row each, a name and its value.
        let list = Rect { y: body.y + 1, height: body.height.saturating_sub(1), ..body };
        if s.target.is_none() {
            buf.set_stringn(list.x, list.y, " nothing under the cursor", list.width as usize, Style::new().fg(theme::t().dim));
        }
        let fields = s.fields();
        let view = list.height as usize;
        let off = s.sel.saturating_sub(view.saturating_sub(1)).min(fields.len().saturating_sub(view));
        let value_w = (list.width as usize).saturating_sub(NAME_W + 2);
        for (n, (i, f)) in fields.iter().enumerate().skip(off).take(view).enumerate() {
            let y = list.y + n as u16;
            let on = i == s.sel;
            let typed = s.editing.as_ref().filter(|_| on);
            let (value, vs) = match (&s.editing, on, f.mixed) {
                (Some(_), true, _) => (String::new(), super::input::typed()),
                (_, _, true) => ("mixed".into(), Style::new().fg(theme::t().dim).italic()),
                _ => (f.value.clone(), if on { Style::new().fg(theme::t().bright).bold() } else { Style::new().fg(theme::t().ink) }),
            };
            let ns = if on { Style::new().fg(theme::t().inverse).bg(accent).bold() } else { Style::new().fg(theme::t().muted) };
            let value: String = chrome::fit(&value, value_w);
            buf.set_stringn(list.x.saturating_sub(1), y, format!("{}{:<w$}", chrome::marker(on), f.name, w = NAME_W), NAME_W + 1, ns);
            buf.set_stringn(list.x + NAME_W as u16 + 1, y, format!("{value:<value_w$}"), value_w, vs);
            // What is being typed is painted by its field, which knows where its cursor is.
            if let Some(field) = typed {
                field.paint(buf, list.x + NAME_W as u16 + 1, y, value_w, vs);
            }
            drawn.push((Rect { y, height: 1, ..list }, Hit::Field(i)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Node;
    use crate::ontology::{RelationKind, ShapeKind};

    fn doc() -> (Document, u32, u32, u32) {
        let mut d = Document::default();
        let a = d.add(ShapeKind::Service, "CRM", 0.0, 0.0);
        let b = d.add(ShapeKind::Api, "API", 40.0, 0.0);
        let r = d.connect(RelationKind::Request, a, b).unwrap();
        (d, a, b, r)
    }

    #[test]
    fn the_sheet_opens_on_style_for_a_shape_and_on_the_node_label_for_a_relation() {
        let (d, a, _, r) = doc();
        let s = State::open(&d, Some(Target::Element(a)), &[], Default::default());
        assert_eq!((s.tab, s.field().map(|f| f.name)), (Tab::Style, Some("look")));
        let s = State::open(&d, Some(Target::Relation(r, Node::Head)), &[], Default::default());
        assert_eq!((s.tab, s.field().map(|f| f.name)), (Tab::Text, Some("head label")));
    }

    #[test]
    fn retargeting_keeps_the_tab_and_the_field_by_name_where_the_next_item_has_it() {
        let (d, a, _, r) = doc();
        let mut s = State::open(&d, Some(Target::Element(a)), &[], Default::default());
        s.move_by(5);
        assert_eq!(s.field().unwrap().name, "stroke");
        s.retarget(&d, Some(Target::Relation(r, Node::Centre)), &[]);
        assert_eq!((s.tab, s.field().unwrap().name), (Tab::Style, "kind"), "no stroke on a relation: back to the top of the same tab");
        s.move_by(4);
        assert_eq!(s.field().unwrap().name, "opacity");
        s.retarget(&d, Some(Target::Element(a)), &[]);
        assert_eq!(s.field().unwrap().name, "opacity", "a field both have stays under the cursor");
        s.retarget(&d, Some(Target::Relation(r, Node::Centre)), &[]);
        assert_eq!(s.field().unwrap().name, "opacity", "and back: a shape's opacity and a line's are the same field");
        // A shape's line pattern is its own to set; a line of a kind has none to set.
        s.retarget(&d, Some(Target::Element(a)), &[]);
        s.move_by(-2);
        assert_eq!(s.field().unwrap().name, "line");
        s.retarget(&d, Some(Target::Relation(r, Node::Centre)), &[]);
        assert_eq!(s.field().unwrap().name, "kind", "no line on a request — it is dashed or not by what it is: back to the top");
        s.retarget(&d, None, &[]);
        assert!(s.field().is_none());
    }

    #[test]
    fn tabs_cycle_and_t_goes_to_the_label_on_the_text_tab() {
        let (d, a, _, _) = doc();
        let mut s = State::open(&d, Some(Target::Element(a)), &[], Default::default());
        s.next_tab(true);
        assert_eq!(s.tab, Tab::Text);
        s.next_tab(true);
        assert_eq!(s.tab, Tab::Facts);
        s.next_tab(true);
        assert_eq!(s.tab, Tab::Arrange);
        s.next_tab(true);
        assert_eq!(s.tab, Tab::Style, "wraps");
        s.step_into_text();
        assert_eq!((s.tab, s.field().unwrap().name), (Tab::Text, "label"));
        assert_eq!(s.editing.as_deref(), Some("CRM"));
    }
}
