//! `:import <file.drawio>` — the reverse of `drawio_export`: a draw.io/diagrams.net file, read
//! back into a `Document`.
//!
//! Deliberately not pixel-faithful, the same way the export is not: a shape's paint and
//! opacity are not recovered, only its kind, its label and its box — position and size are what
//! a diagram is *made of*; how it is coloured is not. A cell this app itself wrote carries a
//! `vsKind`/`vsLabel` hint (see `drawio_export`) and comes back as the exact kind and label it
//! left as, even though several kinds share a stencil. A cell from a real diagrams.net file
//! has neither, so its kind is guessed at from its own stencil, generously — an unrecognized
//! shape becomes a plain box rather than failing the import, the same way a refused relation
//! is still drawn: the tool marks what it doesn't understand, it doesn't refuse to open the
//! file over it.
//!
//! A foreign line is a plain link wearing the line and the ends it was drawn with. It is not
//! matched to whichever of this app's kinds happens to look the same: a dashed arrow in
//! someone's draw.io file never meant "publishes", and a kind is a claim about meaning.
//!
//! A cell nested inside another (drawio's own grouping) is skipped rather than guessed at
//! wrongly — only what sits directly on the page comes in. So is a line with a loose end,
//! which draw.io allows and this model does not; [`Imported::loose`] counts them, so that
//! whoever imported the file is told.
//!
//! The diagram comes back as what it holds: plain shapes only and it is freeform; shapes of
//! a layer and it is that layer's — the one most of them are on, should a foreign hand have
//! mixed them — so that the palette, the picker and `:lint` are the right ones.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::drawio_export::{CELL_H, CELL_W};
use crate::model::{Document, ElementId};
use crate::ontology::{End, LineStyle, RelationKind, ShapeKind, View};

#[derive(Debug)]
pub enum ImportError {
    Io(std::io::Error),
    Parse(quick_xml::Error),
    Invalid(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Io(e) => write!(f, "could not read file: {e}"),
            ImportError::Parse(e) => write!(f, "malformed draw.io XML: {e}"),
            ImportError::Invalid(why) => write!(f, "invalid draw.io file: {why}"),
        }
    }
}

/// What came in: the diagram, and how many lines were left out for having a loose end.
#[derive(Debug)]
pub struct Imported {
    pub doc: Document,
    pub loose: usize,
}

pub fn import(path: &Path) -> Result<Imported, ImportError> {
    let bytes = crate::persistence::read_diagram_file(path).map_err(ImportError::Io)?;
    let xml = std::str::from_utf8(&bytes).map_err(|why| ImportError::Invalid(why.to_string()))?;
    from_xml(xml)
}

/// An `<mxCell>` as read, before it is known whether it becomes an element, a relation, or
/// neither (drawio's own root cells, or a row nested inside one of our own swimlane shapes).
struct Cell {
    id: String,
    parent: Option<String>,
    vs_kind: Option<String>,
    vs_label: Option<String>,
    value: Option<String>,
    style: String,
    vertex: bool,
    edge: bool,
    source: Option<String>,
    target: Option<String>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Cell {
    fn empty() -> Cell {
        Cell {
            id: String::new(),
            parent: None,
            vs_kind: None,
            vs_label: None,
            value: None,
            style: String::new(),
            vertex: false,
            edge: false,
            source: None,
            target: None,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }
}

pub fn from_xml(xml: &str) -> Result<Imported, ImportError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut cells: Vec<Cell> = Vec::new();
    // draw.io also writes a cell for every property row. Only page shapes and edges
    // become model objects, so discard the other cells as they are parsed.
    let mut keep = |cell: Cell| -> Result<(), ImportError> {
        if cell.edge || (cell.vertex && cell.parent.as_deref() == Some("1")) {
            crate::persistence::check_counts(1, cells.len() + 1).map_err(|why| ImportError::Invalid(why.into()))?;
            cells.push(cell);
        }
        Ok(())
    };
    let mut current: Option<Cell> = None;
    loop {
        match reader.read_event().map_err(ImportError::Parse)? {
            Event::Eof => break,
            Event::Start(e) if e.name().as_ref() == "mxCell" => current = Some(read_cell(&e)?),
            Event::Empty(e) if e.name().as_ref() == "mxCell" => keep(read_cell(&e)?)?,
            Event::End(e) if e.name().as_ref() == "mxCell" => {
                if let Some(c) = current.take() {
                    keep(c)?;
                }
            }
            Event::Start(e) if e.name().as_ref() == "mxGeometry" => read_geometry(&e, &mut current)?,
            Event::Empty(e) if e.name().as_ref() == "mxGeometry" => read_geometry(&e, &mut current)?,
            _ => {}
        }
    }
    crate::bitmap::within_workspace_budget(|| build(cells))
}

fn read_cell(e: &BytesStart) -> Result<Cell, ImportError> {
    let mut c = Cell::empty();
    for a in e.attributes() {
        let a = a.map_err(|e| ImportError::Invalid(format!("bad attribute: {e}")))?;
        let v = a.value.into_owned();
        match a.key.as_ref() {
            "id" => c.id = v,
            "vsKind" => c.vs_kind = Some(v),
            "vsLabel" => c.vs_label = Some(unescape(&v)),
            "value" => c.value = Some(unescape(&v)),
            "style" => c.style = v,
            "vertex" => c.vertex = v == "1",
            "edge" => c.edge = v == "1",
            "parent" => c.parent = Some(v),
            "source" => c.source = Some(v),
            "target" => c.target = Some(v),
            _ => {}
        }
    }
    Ok(c)
}

fn read_geometry(e: &BytesStart, current: &mut Option<Cell>) -> Result<(), ImportError> {
    let Some(c) = current.as_mut() else { return Ok(()) };
    for a in e.attributes() {
        let a = a.map_err(|e| ImportError::Invalid(format!("bad attribute: {e}")))?;
        let v = a.value.into_owned();
        match a.key.as_ref() {
            "x" => c.x = v.parse().unwrap_or(0.0),
            "y" => c.y = v.parse().unwrap_or(0.0),
            "width" => c.w = v.parse().unwrap_or(0.0),
            "height" => c.h = v.parse().unwrap_or(0.0),
            _ => {}
        }
    }
    Ok(())
}

fn build(cells: Vec<Cell>) -> Result<Imported, ImportError> {
    let mut doc = Document::default();
    let mut ids: HashMap<String, ElementId> = HashMap::new();
    let mut edges: Vec<&Cell> = Vec::new();
    for c in &cells {
        // Only what sits directly on the page: a row nested inside one of our own swimlane
        // shapes, or a group in a foreign file, has some other cell as its parent, not "1".
        if c.vertex && c.parent.as_deref() == Some("1") {
            let kind = hinted::<ShapeKind>(&c.vs_kind).unwrap_or_else(|| guess_shape(&c.style));
            let label = c.vs_label.clone().unwrap_or_else(|| strip_tags(c.value.as_deref().unwrap_or("")));
            let id = doc.add(kind, label, c.x / CELL_W, c.y / CELL_H);
            let el = doc.element_mut(id).expect("just added");
            if let Some(encoded) = c.style.split(';').find_map(|field| {
                field.strip_prefix("image=data:image/png,").or_else(|| field.strip_prefix("image=data:image/jpeg,"))
            }) {
                el.image = Some(crate::bitmap::Bitmap::try_from(encoded.to_owned()).map_err(ImportError::Invalid)?);
            }
            if c.w > 0.0 && c.h > 0.0 {
                el.w = c.w / CELL_W;
                el.h = c.h / CELL_H;
            }
            ids.insert(c.id.clone(), id);
        } else if c.edge {
            edges.push(c);
        }
    }
    let mut loose = 0;
    for c in edges {
        let from = c.source.as_deref().and_then(|s| ids.get(s));
        let to = c.target.as_deref().and_then(|s| ids.get(s));
        // A line from nothing, to nothing, or round to where it started: draw.io draws all
        // three and a relation here joins two things. Left out and counted, not refused —
        // one stray arrow should not cost the whole picture.
        let (Some(&from), Some(&to)) = (from, to) else {
            loose += 1;
            continue;
        };
        let hint = hinted::<RelationKind>(&c.vs_kind);
        let Ok(rid) = doc.connect(hint.unwrap_or(RelationKind::Link), from, to) else {
            loose += 1;
            continue;
        };
        // A frame's line was written with the verb its two ends say, where it had no
        // label: that is not a label of its own, and kept as one it could come to disagree
        // with the rules it was read from.
        let verb = match hint.map(|k| k.family()) {
            Some(crate::ontology::Family::Crossing) => doc.relation(rid).and_then(|r| Some(crate::ontology::says(doc.element(r.from)?.kind, doc.element(r.to)?.kind).ok()?.verb)),
            _ => None,
        };
        let r = doc.relation_mut(rid).expect("just connected");
        if let Some(label) = c.value.as_deref().map(strip_tags).filter(|s| !s.is_empty() && Some(s.as_str()) != verb) {
            r.label = Some(label);
        }
        // A line this app did not write keeps the look it was drawn with, as a plain link's
        // own: its line and its two ends.
        if hint.is_none() {
            let mut look = r.notation();
            (look.line, look.tail, look.head) = drawn(&c.style);
            if look != r.notation() {
                r.style = Some(look);
            }
        }
    }
    doc.metadata.view = view_of(&doc);
    Ok(Imported { doc, loose })
}

/// The kind a cell says it is, if this app wrote the cell: the name the file format itself
/// knows the kind by, and nothing looser — a hint from a file written before the five layers
/// names a kind that is gone, and must fall through to the guess rather than be taken for
/// whatever now starts with the same letters.
fn hinted<K: serde::de::DeserializeOwned>(hint: &Option<String>) -> Option<K> {
    serde_json::from_value(serde_json::Value::String(hint.clone()?)).ok()
}

/// Which diagram this is: freeform if nothing on it has a layer; a frame if its shapes are
/// of more than one — things of two layers on one diagram is what a frame is; and otherwise
/// the layer they are on.
fn view_of(doc: &Document) -> View {
    let layers = View::FIVE.into_iter().filter(|v| doc.elements.iter().any(|e| Some(e.kind.layer()) == v.layer())).count();
    if layers > 1 {
        return View::Frame;
    }
    View::FIVE
        .into_iter()
        .map(|v| (doc.elements.iter().filter(|e| Some(e.kind.layer()) == v.layer()).count(), v))
        .filter(|(n, _)| *n > 0)
        // The first of the most: `max_by_key` alone would take the last, and the layers run
        // from the data up.
        .fold(None, |best: Option<(usize, View)>, (n, v)| if best.is_none_or(|(most, _)| n > most) { Some((n, v)) } else { best })
        .map_or(View::Freeform, |(_, v)| v)
}

/// The stencils this app's own export writes for the plain, rule-free shapes — recognized here
/// so a foreign file's own rectangles, circles and diamonds keep their look. Anything else is a
/// box: the label and the position are what matters, not the outline.
fn guess_shape(style: &str) -> ShapeKind {
    if style.contains("shape=cylinder") {
        ShapeKind::Cylinder
    } else if style.contains("shape=cloud") {
        ShapeKind::Cloud
    } else if style.contains("shape=hexagon") {
        ShapeKind::Hexagon
    } else if style.contains("rhombus") {
        ShapeKind::Diamond
    } else if style.contains("ellipse") {
        ShapeKind::Circle
    } else if style.contains("shape=parallelogram") {
        ShapeKind::Parallelogram
    } else if style.split(';').any(|k| k == "text") {
        ShapeKind::Text
    } else if style.contains("rounded=1") {
        ShapeKind::RoundedBox
    } else {
        ShapeKind::Box
    }
}

/// The line and the two ends an edge was drawn with.
fn drawn(style: &str) -> (LineStyle, End, End) {
    let line = if !style.contains("dashed=1") {
        LineStyle::Solid
    } else if style.contains("dashPattern") {
        LineStyle::Dotted
    } else {
        LineStyle::Dashed
    };
    (line, end_from_style(style, true), end_from_style(style, false))
}

fn end_from_style(style: &str, start: bool) -> End {
    let arrow = find_value(style, if start { "startArrow=" } else { "endArrow=" });
    let filled = find_value(style, if start { "startFill=" } else { "endFill=" }) != Some("0");
    match arrow {
        Some("none") => End::None,
        Some("block") => {
            if filled {
                End::Arrow
            } else {
                End::Triangle
            }
        }
        Some("open") => End::Open,
        Some("diamondThin") => {
            if filled {
                End::Diamond
            } else {
                End::HollowDiamond
            }
        }
        Some("oval") => {
            if filled {
                End::Dot
            } else {
                End::Circle
            }
        }
        Some("ERmany") => End::Crow,
        Some("ERone") => End::Bar,
        Some(_) => End::Arrow,
        // drawio's own default edge, when neither key is written: no tail, a plain head arrow.
        None => {
            if start {
                End::None
            } else {
                End::Arrow
            }
        }
    }
}

fn find_value<'a>(style: &'a str, key: &str) -> Option<&'a str> {
    style.split(';').find_map(|kv| kv.strip_prefix(key))
}

/// The inverse of `drawio_export::escape` — the four entities it writes, undone in the order
/// that keeps `&amp;` from swallowing the others: it is the only one of the four that can
/// appear as a *result* of escaping, so it must be the last one unescaped.
fn unescape(s: &str) -> String {
    s.replace("&#10;", "\n").replace("&quot;", "\"").replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&")
}

/// A generous label reader for a foreign cell's HTML `value`: not a sanitizer, just enough to
/// keep drawio's own `<br>`/`<font>` decoration out of a label this app didn't write.
fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::RelationKind as RK;
    use crate::ontology::ShapeKind as SK;

    #[test]
    fn a_document_survives_an_export_then_import_round_trip() {
        let mut doc = Document::on(View::Application);
        let a = doc.add(SK::Service, "CRM", 1.0, 1.0);
        let b = doc.add(SK::Api, "Contacts", 20.0, 3.0);
        doc.element_mut(b).unwrap().w = 8.0;
        doc.element_mut(b).unwrap().h = 5.0;
        let r = doc.connect(RK::Request, a, b).unwrap();
        doc.relation_mut(r).unwrap().label = Some("asks".into());

        let xml = crate::drawio_export::to_xml(&doc);
        let Imported { doc: back, loose } = from_xml(&xml).expect("imports");
        assert_eq!(loose, 0);

        assert_eq!(back.elements.len(), 2);
        let a2 = &back.elements[0];
        assert_eq!(a2.kind, SK::Service, "the exact kind, not just its shape");
        assert_eq!(a2.label, "CRM");
        assert_eq!((a2.x, a2.y), (1.0, 1.0));
        let b2 = &back.elements[1];
        assert_eq!(b2.kind, SK::Api);
        assert_eq!(b2.label, "Contacts");
        assert_eq!((b2.x, b2.y, b2.w, b2.h), (20.0, 3.0, 8.0, 5.0));

        assert_eq!(back.relations.len(), 1);
        let r2 = &back.relations[0];
        assert_eq!(r2.kind, RK::Request, "the exact relation kind, recovered from its hint");
        assert_eq!(r2.style, None, "and a kind's line is the kind's: it carries no look of its own");
        assert_eq!(r2.label.as_deref(), Some("asks"));
        assert_eq!((r2.from, r2.to), (a2.id, b2.id));
        assert_eq!(back.metadata.view, View::Application, "it comes back as the layer it was drawn on");
    }

    #[test]
    fn every_kind_of_shape_and_line_comes_back_as_itself() {
        // Anti-drift, between the hint the export writes and the one the import reads.
        for kind in SK::ALL {
            let mut doc = Document::default();
            doc.add(kind, "x", 0.0, 0.0);
            let back = from_xml(&crate::drawio_export::to_xml(&doc)).expect("imports").doc;
            assert_eq!(back.elements.first().map(|e| e.kind), Some(kind), "{}", kind.name());
        }
        for kind in RK::ALL {
            let mut doc = Document::default();
            let (a, b) = (doc.add(SK::Box, "a", 0.0, 0.0), doc.add(SK::Box, "b", 30.0, 0.0));
            doc.connect(kind, a, b).unwrap();
            let back = from_xml(&crate::drawio_export::to_xml(&doc)).expect("imports").doc;
            assert_eq!(back.relations.first().map(|r| r.kind), Some(kind));
        }
    }

    #[test]
    fn a_label_with_markup_round_trips_through_the_double_escape() {
        let mut doc = Document::default();
        doc.add(SK::Box, "CRM <v2> & \"friends\"", 0.0, 0.0);
        let xml = crate::drawio_export::to_xml(&doc);
        let back = from_xml(&xml).expect("imports").doc;
        assert_eq!(back.elements[0].label, "CRM <v2> & \"friends\"");
    }

    /// A minimal file with none of this app's own hints — the shape of a real export.
    const FOREIGN: &str = r#"<mxfile host="app.diagrams.net">
  <diagram name="Page-1" id="p1">
    <mxGraphModel dx="800" dy="600" grid="1" gridSize="10" page="1">
      <root>
        <mxCell id="0"/>
        <mxCell id="1" parent="0"/>
        <mxCell id="2" value="Server" style="rounded=0;whiteSpace=wrap;html=1;" vertex="1" parent="1">
          <mxGeometry x="40" y="40" width="120" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="3" value="Cache" style="ellipse;whiteSpace=wrap;html=1;" vertex="1" parent="1">
          <mxGeometry x="240" y="40" width="80" height="80" as="geometry"/>
        </mxCell>
        <mxCell id="4" value="reads from" style="edgeStyle=orthogonalEdgeStyle;html=1;dashed=1;endArrow=open;" edge="1" parent="1" source="2" target="3">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
</mxfile>"#;

    #[test]
    fn a_genuine_diagrams_net_file_imports_generously() {
        let doc = from_xml(FOREIGN).expect("a real diagrams.net file imports").doc;
        assert_eq!(doc.elements.len(), 2);
        assert_eq!(doc.elements[0].kind, SK::Box, "an unrecognized stencil is still a box");
        assert_eq!(doc.elements[0].label, "Server");
        assert_eq!(doc.elements[1].kind, SK::Circle, "an ellipse stencil is recognized");
        assert_eq!((doc.elements[0].x, doc.elements[0].y), (4.0, 2.0));
        assert_eq!(doc.relations.len(), 1);
        assert_eq!(doc.relations[0].label.as_deref(), Some("reads from"));
        assert_eq!(doc.metadata.view, View::Freeform, "plain shapes are a freeform diagram");
    }

    #[test]
    fn a_foreign_line_is_a_plain_link_wearing_the_look_it_was_drawn_with() {
        let doc = from_xml(FOREIGN).expect("imports").doc;
        let r = &doc.relations[0];
        assert_eq!(r.kind, RK::Link, "a dashed open arrow is not taken for whichever kind is drawn that way");
        let look = r.notation();
        assert_eq!((look.line, look.tail, look.head), (LineStyle::Dashed, End::None, End::Open));
        assert!(doc.lint().is_empty(), "and so the rules have nothing to refuse: {:?}", doc.lint());
    }

    #[test]
    fn a_line_with_a_loose_end_is_left_out_and_counted_and_the_rest_comes_in() {
        const LOOSE: &str = r#"<mxfile><diagram><mxGraphModel><root>
          <mxCell id="0"/><mxCell id="1" parent="0"/>
          <mxCell id="2" value="A" style="" vertex="1" parent="1"><mxGeometry x="0" y="0" width="10" height="10" as="geometry"/></mxCell>
          <mxCell id="5" value="B" style="" vertex="1" parent="1"><mxGeometry x="200" y="0" width="10" height="10" as="geometry"/></mxCell>
          <mxCell id="3" edge="1" parent="1" source="2" target="9"><mxGeometry as="geometry"/></mxCell>
          <mxCell id="4" edge="1" parent="1" source="2"><mxGeometry as="geometry"/></mxCell>
          <mxCell id="6" edge="1" parent="1" source="2" target="2"><mxGeometry as="geometry"/></mxCell>
          <mxCell id="7" edge="1" parent="1" source="2" target="5"><mxGeometry as="geometry"/></mxCell>
        </root></mxGraphModel></diagram></mxfile>"#;
        let Imported { doc, loose } = from_xml(LOOSE).expect("one stray arrow does not cost the picture");
        assert_eq!((doc.elements.len(), doc.relations.len(), loose), (2, 1, 3));
        assert!(crate::persistence::validate(&doc).is_ok());
    }

    #[test]
    fn a_hint_naming_a_kind_that_is_gone_falls_back_to_the_stencil() {
        // A file this app wrote before the five layers: the kind it names has no successor.
        const OLD: &str = r#"<mxfile><diagram><mxGraphModel><root>
          <mxCell id="0"/><mxCell id="1" parent="0"/>
          <mxCell id="e0" vsKind="application-component" vsLabel="CRM" value="CRM" style="rounded=1;" vertex="1" parent="1"><mxGeometry x="0" y="0" width="100" height="60" as="geometry"/></mxCell>
          <mxCell id="e1" vsKind="serv" vsLabel="half a name" value="x" style="" vertex="1" parent="1"><mxGeometry x="200" y="0" width="100" height="60" as="geometry"/></mxCell>
        </root></mxGraphModel></diagram></mxfile>"#;
        let doc = from_xml(OLD).expect("imports").doc;
        assert_eq!(doc.elements[0].kind, SK::RoundedBox);
        assert_eq!(doc.elements[0].label, "CRM", "its label is still its own");
        assert_eq!(doc.elements[1].kind, SK::Box, "a hint is a whole name or nothing: not a prefix to be completed");
    }

    #[test]
    fn import_reads_the_file_a_path_names() {
        let mut doc = Document::default();
        doc.add(SK::Box, "X", 0.0, 0.0);
        let mut path = std::env::temp_dir();
        path.push(format!("shapes-drawio-import-{}.drawio", std::process::id()));
        std::fs::write(&path, crate::drawio_export::to_xml(&doc)).unwrap();
        let back = import(&path).expect("imports").doc;
        std::fs::remove_file(&path).ok();
        assert_eq!(back.elements.len(), 1);
        assert_eq!(back.elements[0].label, "X");
    }

    #[test]
    fn a_missing_file_is_an_io_error() {
        match import(std::path::Path::new("/nonexistent/shapes-does-not-exist.drawio")) {
            Err(ImportError::Io(_)) => {}
            other => panic!("expected Io error, got {other:?}"),
        }
    }

    #[test]
    fn malformed_xml_is_a_parse_error() {
        match from_xml("<mxfile><diagram") {
            Err(ImportError::Parse(_)) => {}
            other => panic!("expected Parse error, got {other:?}"),
        }
    }
}
