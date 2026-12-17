//! The property browser — `P` on an entity, an object type, an interface or an action type;
//! `:props`.
//!
//! An object type is its properties and an entity is its attributes: its schema. Under every
//! shape that has one there is a marker — `▸ schema · 3` — and this is what it opens: a
//! dialog hanging from the shape, the whole of the schema in it, one row per property, a key
//! per thing a row can be. A click on the marker opens it and another closes it. Every change is one undo step. The
//! rows are data on the shape and are read here: they are not drawn in the shape, on screen or
//! in any picture, and the shape does not grow for them.
//!
//! The two layers' rows are the same rows with different things to say about them: an
//! ontology property has a title, a value type, an API name; an entity's attribute has keys
//! — primary, foreign — and constraints. [`refuses`] is where that is decided, and a key
//! that belongs to the other layer says so rather than quietly marking a row.

use super::{chrome, theme};
use crate::model::{BaseType, Document, Element, ElementId, Property, Status};
use crate::ontology::ShapeKind;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// Wide enough for the longest line of keys along its foot.
pub const WIDTH: u16 = 110;

/// Where the dialog goes: hanging from the shape whose schema it is — under it, its left
/// edge on the shape's — so the list is read as the shape's own, the way the marker it
/// opens from is. Above the shape if there is no room below; and wherever it fits, over
/// the shape, if there is room neither way. (It was a panel docked at the top right once,
/// beside the drawing layers' — a long look away from the entity it described.)
pub fn place(within: Rect, shape: Option<Rect>, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(within.width), h.min(within.height));
    let Some(b) = shape else { return chrome::centered(within, w, h) };
    let x = (b.x as i32).clamp(within.x as i32, (within.right() as i32 - w as i32).max(within.x as i32));
    // Under the shape and the marker's row beneath it.
    let (below, above) = (b.bottom() as i32 + 1, b.y as i32 - h as i32);
    let y = if below + h as i32 <= within.bottom() as i32 {
        below
    } else if above >= within.y as i32 {
        above
    } else {
        (within.bottom() as i32 - h as i32).max(within.y as i32)
    };
    Rect { x: x as u16, y: y as u16, width: w, height: h }
}

/// What is being typed into the selected row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typing {
    /// A new property's name, to go below the selection.
    New,
    Name,
    /// A base type, by name or prefix.
    Type,
    ValueType,
    ApiName,
    /// An entity's attribute's type as its database has it.
    ColumnType,
    /// What an entity's attribute holds when none is given.
    Default,
}

pub struct State {
    /// The shape whose rows these are.
    pub target: ElementId,
    pub sel: usize,
    pub editing: Option<(Typing, super::input::Input)>,
    /// Where each row was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// The whole dialog, as drawn: a click outside it closes it.
    pub area: std::cell::Cell<Rect>,
}

impl State {
    pub fn new(target: ElementId) -> State {
        State { target, sel: 0, editing: None, drawn: Default::default(), area: Default::default() }
    }

    /// The row at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn row_at(&self, col: u16, row: u16) -> Option<usize> {
        self.hovered(col, row).map(|(_, i)| i)
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        let a = self.area.get();
        col >= a.x && col < a.right() && row >= a.y && row < a.bottom()
    }

    pub fn move_by(&mut self, delta: isize, n: usize) {
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
        }
    }
}

/// How tall the panel wants to be for `n` rows.
pub fn height(n: usize, avail: u16) -> u16 {
    // The title, the legend and a blank, the rows, the selected row's description, the hint.
    ((n.max(1) + 7) as u16).min(avail)
}

pub struct Browser<'a> {
    pub state: &'a State,
    pub doc: &'a Document,
}

impl Widget for Browser<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let Some(e) = self.doc.element(s.target) else { return };
        s.area.set(area);
        let title = format!("{} — schema: {} {}", e.display(), e.properties.len(), e.rows_word());
        let inner = chrome::panel(buf, area, &title, theme::layer_color(e.kind.layer()));
        let hint = match &s.editing {
            Some((Typing::New, _)) => " name the new one — enter, or esc",
            Some((Typing::Name, _)) => " rename — enter, or esc",
            Some((Typing::Type, _)) => " a base type: string, integer, date… — enter, or esc",
            Some((Typing::ValueType, _)) => " the value type it adopts, blank for none — enter, or esc",
            Some((Typing::ApiName, _)) => " the API name, blank for none — enter, or esc",
            Some((Typing::ColumnType, _)) => " the column's type in the database: varchar(255) — blank for none — enter, or esc",
            Some((Typing::Default, _)) => " the default value, blank for none — enter, or esc",
            None if e.kind == ShapeKind::Entity => " j/k  n new  r rename  t/T type  c column  = default  p key  f fk  u unique  * not null  J/K  d delete  esc",
            None => " j/k  n new  r rename  t/T type  p key  l title  s shared  [ array  * req  v value  a api  J/K  d del  esc",
        };
        let body = chrome::hint(buf, inner, hint);
        // What the selected row is, in words — an import brings one for most rows. On a line
        // of its own under the list, so the rows stay a mark, a name and a type.
        let said = e.properties.get(s.sel).and_then(|p| p.description.as_deref()).unwrap_or("");
        let body = chrome::hint(buf, body, &fit(&format!(" {said}"), body.width as usize));
        let dim = Style::new().fg(theme::t().dim);
        let gone = Status::Deprecated.mark(false).unwrap_or_default();
        let mut lines: Vec<Line> = vec![
            match e.kind {
                ShapeKind::Entity => Line::styled(" ⚿ primary key  ⇢ foreign key  * not null  uq unique", dim),
                _ => Line::from(vec![
                    Span::styled(" ⚿ primary key  ✎ title  ✱ shared  * required  ", dim),
                    Span::styled(gone, Style::new().fg(theme::t().red).bold()),
                    Span::styled(" deprecated  ", dim),
                    Span::styled(Status::TRYING, Style::new().fg(theme::t().yellow).bold()),
                    Span::styled(" experimental", dim),
                ]),
            },
            Line::raw(""),
        ];
        if e.properties.is_empty() && s.editing.is_none() {
            lines.push(Line::styled(" no rows yet — n adds one", Style::new().fg(theme::t().dim)));
        }
        let mut drawn = Vec::new();
        // What is being typed: how far into its row it is, and which row that is.
        let mut field: Option<(usize, usize)> = None;
        for (i, p) in e.properties.iter().enumerate() {
            let on = i == s.sel;
            let y = body.y + lines.len() as u16;
            if y < body.bottom() {
                drawn.push((Rect { x: body.x, y, width: body.width, height: 1 }, i));
            }
            // What the row says before what is typed, and after it: the words typed are
            // set between the two with a cell for the cursor, and painted over below.
            let around = match &s.editing {
                Some((_, _)) if !on => None,
                // The mark, not the row's first two bytes: every symbol mark is three.
                Some((Typing::Name, t)) => Some((format!(" {}", p.mark(false)), t, "")),
                Some((Typing::Type, t)) | Some((Typing::ColumnType, t)) => Some((format!(" {}  → ", p.row(body.width as usize - 4)), t, "")),
                Some((Typing::ValueType, t)) => Some((format!(" {}  ‹", p.row(body.width as usize - 4)), t, "›")),
                Some((Typing::ApiName, t)) => Some((format!(" {}  api ", p.row(body.width as usize - 4)), t, "")),
                Some((Typing::Default, t)) => Some((format!(" {}  = ", p.row(body.width as usize - 4)), t, "")),
                Some((Typing::New, _)) | None => None,
            };
            let text = match around {
                Some((before, typed, after)) => {
                    field = Some((before.chars().count(), lines.len()));
                    format!("{before}{typed} {after}")
                }
                None => format!(" {}", p.row(body.width as usize - 2)),
            };
            let style = if on { Style::new().fg(theme::t().inverse).bg(theme::layer_color(e.kind.layer())).bold() } else { Style::new().fg(theme::t().ink) };
            let text = fit(&text, body.width as usize);
            // A deprecated row's ✗ in red and an experimental one's ~ in yellow; the row's
            // own colours for the rest of it.
            let marked = [(gone, theme::t().red), (Status::TRYING, theme::t().yellow)].into_iter().find(|(m, _)| !m.is_empty() && p.mark(false).starts_with(m));
            lines.push(match marked.and_then(|(m, c)| text.strip_prefix(' ').and_then(|t| t.strip_prefix(m)).map(|rest| (m, c, rest))) {
                Some((m, colour, rest)) => Line::from(vec![
                    Span::styled(" ", style),
                    Span::styled(m, style.fg(colour).bold()),
                    Span::styled(rest.to_string(), style),
                ]),
                _ => Line::styled(text, style),
            });
        }
        *s.drawn.borrow_mut() = drawn;
        if let Some((Typing::New, t)) = &s.editing {
            field = Some((NEW.chars().count(), lines.len()));
            lines.push(Line::styled(format!("{NEW}{t} "), Style::new().fg(theme::t().green).bold()));
        }
        Paragraph::new(lines).render(body, buf);
        if let (Some((at, row)), Some((_, typed))) = (field, &s.editing) {
            typed.over(buf, (body.x, body.y + row as u16), at, (body.right(), body.bottom()));
        }
    }
}

/// What the row a new property is named on begins with.
const NEW: &str = " new: ";

fn fit(s: &str, room: usize) -> String {
    super::chrome::fit(s, room)
}

/// Why a key means nothing on this shape's rows, if it does not: the keys that belong to
/// an ontology property are refused on an entity's attribute, and the other way about. The
/// one place that is decided, so the browser's keys and `apply` cannot disagree.
pub fn refuses(e: &Element, key: char) -> Option<&'static str> {
    let entity = e.kind == ShapeKind::Entity;
    match key {
        'l' | 's' | 'v' | 'a' | '[' if entity => Some("that is an ontology property's — an attribute has a type, c a column type, = a default, p a key, f a foreign key, u unique, * not null"),
        'f' | 'u' if !entity => Some("a foreign key and a unique constraint are an entity's — on the data layer; here p is the key and l the title"),
        'c' | '=' if !entity => Some("a column type and a default are an entity's attribute's — on the data layer; here t is the base type and v the value type"),
        _ => None,
    }
}

/// One key on one row, applied to the element. Returns what to say, or why nothing changed.
pub fn apply(e: &mut Element, sel: usize, key: char) -> Result<Option<String>, String> {
    let n = e.properties.len();
    if n == 0 {
        return Err("no rows yet — n adds one".into());
    }
    if let Some(why) = refuses(e, key) {
        return Err(why.into());
    }
    let i = sel.min(n - 1);
    match key {
        // An entity's primary key may be several attributes, so each is its own switch.
        'p' if e.kind == ShapeKind::Entity => e.properties[i].primary_key = !e.properties[i].primary_key,
        // One primary key per object type: the mark moves.
        'p' => {
            let was = e.properties[i].primary_key;
            for p in &mut e.properties {
                p.primary_key = false;
            }
            e.properties[i].primary_key = !was;
        }
        'f' => e.properties[i].foreign_key = !e.properties[i].foreign_key,
        'u' => e.properties[i].unique = !e.properties[i].unique,
        'l' => {
            let was = e.properties[i].title;
            for p in &mut e.properties {
                p.title = false;
            }
            e.properties[i].title = !was;
        }
        's' => e.properties[i].shared = !e.properties[i].shared,
        '[' => e.properties[i].array = !e.properties[i].array,
        '*' => e.properties[i].required = !e.properties[i].required,
        't' => e.properties[i].base_type = e.properties[i].base_type.next(),
        'd' => {
            let gone = e.properties.remove(i);
            return Ok(Some(format!("{} removed", gone.name)));
        }
        _ => return Err(format!("no key {key:?} here")),
    }
    Ok(None)
}

/// A property typed in: a new one below `sel`, or a field of the selected one.
pub fn typed(e: &mut Element, sel: usize, what: Typing, text: &str) -> Result<usize, String> {
    let text = text.trim();
    match what {
        Typing::New => {
            if text.is_empty() {
                return Err("a property needs a name".into());
            }
            let at = if e.properties.is_empty() { 0 } else { sel.min(e.properties.len() - 1) + 1 };
            e.properties.insert(at, Property::new(text));
            Ok(at)
        }
        _ => {
            let n = e.properties.len();
            if n == 0 {
                return Err("no rows yet — n adds one".into());
            }
            let i = sel.min(n - 1);
            let p = &mut e.properties[i];
            match what {
                Typing::Name => {
                    if text.is_empty() {
                        return Err("a property needs a name".into());
                    }
                    p.name = text.to_string();
                }
                Typing::Type => p.base_type = BaseType::parse(text).ok_or_else(|| format!("no base type called {text:?} — {}", BaseType::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(", ")))?,
                Typing::ValueType => p.value_type = if text.is_empty() { None } else { Some(text.to_string()) },
                Typing::ApiName => p.api_name = if text.is_empty() { None } else { Some(text.to_string()) },
                Typing::ColumnType => p.column_type = if text.is_empty() { None } else { Some(text.to_string()) },
                Typing::Default => p.default = if text.is_empty() { None } else { Some(text.to_string()) },
                Typing::New => unreachable!(),
            }
            Ok(i)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entity_s_rows_are_attributes_with_keys_and_an_object_type_s_are_not() {
        let mut doc = Document::default();
        let id = doc.add(ShapeKind::Entity, "order_line", 0.0, 0.0);
        let e = doc.element_mut(id).unwrap();
        assert!(e.takes_rows());
        assert_eq!(e.rows_word(), "attributes");
        for name in ["order_id", "line_no", "product_id", "sku"] {
            let at = e.properties.len();
            typed(e, at, Typing::New, name).unwrap();
        }
        // A composite key: the mark does not move, each attribute is its own switch.
        apply(e, 0, 'p').unwrap();
        apply(e, 1, 'p').unwrap();
        assert!(e.properties[0].primary_key && e.properties[1].primary_key);
        apply(e, 0, 'f').unwrap();
        apply(e, 2, 'f').unwrap();
        apply(e, 3, 'u').unwrap();
        apply(e, 2, '*').unwrap();
        // An attribute's type as the database has it is written in the base type's place,
        // and its default after it; neither is an ontology property's.
        typed(e, 3, Typing::ColumnType, "varchar(32)").unwrap();
        typed(e, 3, Typing::Default, "'none'").unwrap();
        assert!(e.properties[3].row(40).ends_with(" varchar(32) = 'none' uq"), "{:?}", e.properties[3].row(40));
        typed(e, 3, Typing::Default, "").unwrap();
        assert_eq!(e.properties[3].default, None, "blank takes it away");
        assert!(refuses(e, 'c').is_none() && refuses(e, '=').is_none());
        typed(e, 3, Typing::ColumnType, "").unwrap();
        let mut object = Document::default();
        let o = object.add(ShapeKind::ObjectType, "Order", 0.0, 0.0);
        assert!(refuses(object.element(o).unwrap(), 'c').unwrap().contains("entity's attribute's"));
        let e = doc.element_mut(id).unwrap();
        assert!(e.properties[0].row(30).starts_with("⚿ order_id") && e.properties[0].row(30).ends_with(" string fk"), "a key that is also foreign: {:?}", e.properties[0].row(30));
        assert!(e.properties[2].row(30).starts_with("⇢ product_id*"), "{:?}", e.properties[2].row(30));
        assert!(e.properties[3].row(30).ends_with(" string uq"), "{:?}", e.properties[3].row(30));
        assert_eq!(e.properties[2].mark(true), "FK ", "letters on paper");
        // The ontology's keys are not an attribute's, and say so.
        for key in ['l', 's'] {
            assert!(apply(e, 0, key).unwrap_err().contains("ontology property"), "{key}");
        }
        assert!(!e.properties.iter().any(|p| p.title || p.shared), "and nothing was marked");
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"foreign_key\":true") && json.contains("\"unique\":true"), "{json}");
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), doc);
        // And an object type has no foreign keys.
        let o = doc.add(ShapeKind::ObjectType, "Order", 0.0, 20.0);
        let e = doc.element_mut(o).unwrap();
        typed(e, 0, Typing::New, "id").unwrap();
        assert!(apply(e, 0, 'f').unwrap_err().contains("entity"));
        assert!(!serde_json::to_string(&e.properties[0]).unwrap().contains("foreign_key"), "a plain row writes nothing new");
    }

    #[test]
    fn renaming_a_marked_row_keeps_its_mark_and_a_deprecated_one_is_red() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut doc = Document::default();
        let id = doc.add(ShapeKind::ObjectType, "Airport", 0.0, 0.0);
        let mut code = Property::new("code");
        code.primary_key = true;
        let mut iata = Property::new("iata");
        iata.status = Status::Deprecated;
        doc.element_mut(id).unwrap().properties = vec![code, iata];
        // Renaming the key row used to cut its three-byte mark at byte two, and panic.
        let st = State { editing: Some((Typing::Name, "icao".into())), ..State::new(id) };
        let mut term = Terminal::new(TestBackend::new(70, 12)).unwrap();
        term.draw(|f| f.render_widget(Browser { state: &st, doc: &doc }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("⚿ icao█"), "{out}");
        let reds = term.backend().buffer().content.iter().filter(|c| c.symbol() == "✗" && c.fg == theme::t().red).count();
        assert_eq!(reds, 2, "the legend's and the deprecated row's");
    }

    #[test]
    fn rows_are_added_marked_typed_and_removed_and_the_box_stays_the_size_it_was() {
        let mut doc = Document::default();
        let id = doc.add(ShapeKind::ObjectType, "Airport", 0.0, 0.0);
        let e = doc.element_mut(id).unwrap();
        let h0 = e.h;
        assert!(e.takes_rows() && e.properties.is_empty());
        assert_eq!(typed(e, 0, Typing::New, "code").unwrap(), 0);
        assert_eq!(typed(e, 0, Typing::New, "name").unwrap(), 1);
        assert_eq!(typed(e, 0, Typing::New, "country").unwrap(), 1, "below the selection");
        assert_eq!(e.properties.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["code", "country", "name"]);
        apply(e, 0, 'p').unwrap();
        apply(e, 2, 'l').unwrap();
        apply(e, 1, 'p').unwrap();
        assert!(!e.properties[0].primary_key && e.properties[1].primary_key, "one primary key: the mark moved");
        typed(e, 1, Typing::Type, "geo").unwrap_err();
        typed(e, 1, Typing::Type, "geop").unwrap();
        assert_eq!(e.properties[1].base_type, BaseType::Geopoint);
        apply(e, 1, '[').unwrap();
        typed(e, 2, Typing::ValueType, "Name").unwrap();
        let r = e.properties[1].row(30);
        assert!(r.starts_with("⚿ country") && r.ends_with(" geopoint[]") && r.chars().count() == 30, "{r:?}");
        let r = e.properties[2].row(30);
        assert!(r.starts_with("✎ name") && r.ends_with(" string ‹Name›") && r.chars().count() == 30, "{r:?}");
        assert!(e.properties[2].row(12).contains('…'), "a long row is cut");
        assert_eq!(e.h, h0, "a schema is data on the shape: it is not drawn in it, and the shape does not grow");
        assert_eq!(apply(e, 0, 'd').unwrap().as_deref(), Some("code removed"));
        assert_eq!(e.properties.len(), 2);
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"properties\":[") && json.contains("\"type\":\"geopoint\"") && json.contains("\"primary_key\":true"), "{json}");
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), doc);
        assert!(!serde_json::to_string(&Document::default()).unwrap().contains("properties"));
    }
}
