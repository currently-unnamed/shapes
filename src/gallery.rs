//! The gallery: every kind of shape and every kind of line, layer by layer, as diagrams.
//!
//! `shapes --gallery <dir>` writes one picture a layer, in each of the two looks — the clean
//! one a desktop tool would draw, and the terminal's own cells — so that how the vocabulary
//! is *drawn* can be checked by eye, all of it at once, without drawing it by hand first. It
//! is the visual counterpart of `--ontology`: that says what the kinds and lines are, this
//! shows what they look like.
//!
//! Nothing here is a list of kinds. A layer's page is built by walking `ShapeKind::ALL` and
//! `RelationKind::ALL` and asking `allowed` which pairs a line may join, so a kind or a line
//! added to the ontology is in the gallery the next time it is run — and one that is drawn
//! wrongly is seen.

use crate::export::{self, Appearance, Format, Options, Style};
use crate::model::Document;
use crate::ontology::{allowed, End, Layer, RelationKind, ShapeKind, View};
use std::path::{Path, PathBuf};

/// Across and down between one specimen and the next: room for the widest shape, and for a
/// line between two of them long enough to show both its ends and its label.
const COL: f64 = 30.0;
const ROW: f64 = 10.0;
/// How far apart the two ends of a specimen line are.
const SPAN: f64 = 34.0;
const PAIR: f64 = 64.0;

/// One layer's page: its kinds, each named for what it is, and under them one example of
/// every line the layer has, drawn between a pair of kinds the rules allow it to join.
pub fn page(view: View) -> Document {
    let mut doc = Document::on(view);
    doc.metadata.title = Some(format!("{} layer", view.name()));
    let Some(layer) = view.layer() else { return doc };

    // The kinds: four to a row. The boxes around things last, side by side, each with a
    // shape inside it — a boundary with nothing in it shows nothing about how it is drawn.
    let kinds: Vec<ShapeKind> = ShapeKind::ALL.into_iter().filter(|k| k.layer() == layer && !k.is_composite()).collect();
    let mut y = 2.0;
    for (i, k) in kinds.iter().enumerate() {
        let (col, row) = ((i % 4) as f64, (i / 4) as f64);
        doc.add(*k, k.name(), 2.0 + col * COL, y + row * ROW);
    }
    y += kinds.len().div_ceil(4) as f64 * ROW;
    if let Some(inside) = kinds.first() {
        let (bw, bh) = (inside.default_size().0 + 8.0, inside.default_size().1 + 5.0);
        for (i, boundary) in ShapeKind::ALL.into_iter().filter(|k| k.layer() == layer && k.is_composite()).enumerate() {
            let x = 2.0 + i as f64 * (bw + 4.0);
            let b = doc.add(boundary, boundary.name(), x, y);
            if let Some(e) = doc.element_mut(b) {
                (e.w, e.h) = (bw, bh);
            }
            doc.add(*inside, "inside it", x + 4.0, y + 3.0);
        }
        y += bh + 4.0;
    }

    // The lines: every kind the layer has, and the plain link, each between the first pair
    // of kinds the rules let it join — two different kinds where there is such a pair.
    let lines: Vec<RelationKind> = RelationKind::ALL.into_iter().filter(|r| r.layer() == Some(layer) || *r == RelationKind::Link).collect();
    for (i, r) in lines.iter().enumerate() {
        let Some((src, dst)) = pair(*r, &kinds) else { continue };
        let (x, py) = (2.0 + (i % 2) as f64 * PAIR, y + (i / 2) as f64 * ROW);
        let a = doc.add(src, src.name(), x, py);
        let b = doc.add(dst, dst.name(), x + SPAN, py);
        if let Ok(id) = doc.connect(*r, a, b)
            && let Some(rel) = doc.relation_mut(id)
        {
            rel.label = Some(r.name().to_string());
        }
    }
    y += lines.len().div_ceil(2) as f64 * ROW;

    // What a line carries, where a layer's lines carry something: the same line, unnamed, so
    // that what it carries is what it is labelled by.
    for (i, r) in lines.iter().filter(|r| !r.facts().is_empty()).enumerate() {
        let Some((src, dst)) = pair(*r, &kinds) else { continue };
        let (x, py) = (2.0 + (i % 2) as f64 * PAIR, y + (i / 2) as f64 * ROW);
        let a = doc.add(src, src.name(), x, py);
        let b = doc.add(dst, dst.name(), x + SPAN, py);
        if let Ok(id) = doc.connect(*r, a, b)
            && let Some(rel) = doc.relation_mut(id)
        {
            for f in r.facts() {
                // The first of the examples given: "fibre, VPN, peering" is three.
                rel.set_fact(f.key, f.example.split(',').next().unwrap_or(f.example));
            }
        }
    }
    y += lines.iter().filter(|r| !r.facts().is_empty()).count().div_ceil(2) as f64 * ROW;

    // On the data layer the ends are the cardinality, so every end is a specimen too.
    if layer == Layer::Data {
        let ends = [End::ExactlyOne, End::ZeroOrOne, End::OneOrMany, End::ZeroOrMany];
        for (i, end) in ends.iter().enumerate() {
            let (x, py) = (2.0 + (i % 2) as f64 * PAIR, y + (i / 2) as f64 * ROW);
            let a = doc.add(ShapeKind::Entity, "parent", x, py);
            let b = doc.add(ShapeKind::Entity, "child", x + SPAN, py);
            if let Ok(id) = doc.connect(RelationKind::NonIdentifying, a, b)
                && let Some(rel) = doc.relation_mut(id)
            {
                let mut look = rel.notation();
                look.head = *end;
                rel.style = Some(look);
                rel.label = Some(end.name().to_string());
            }
        }
    }
    doc
}

/// The first pair of the layer's kinds a line may join: two different kinds if the rules
/// allow any such pair, otherwise a kind and itself.
fn pair(r: RelationKind, kinds: &[ShapeKind]) -> Option<(ShapeKind, ShapeKind)> {
    let all = || kinds.iter().flat_map(|a| kinds.iter().map(move |b| (*a, *b))).filter(|(a, b)| allowed(r, *a, *b).is_ok());
    all().find(|(a, b)| a != b).or_else(|| all().next())
}

/// Write the gallery into `dir`: for each layer, `<layer>.png` — the clean picture — and
/// `<layer>-terminal.png` — the cells the app itself shows. Returns what was written.
pub fn write(dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for view in View::FIVE {
        let doc = page(view);
        let title = doc.metadata.title.clone().unwrap_or_default();
        let looks = [
            (format!("{}.png", view.name()), Options { format: Format::Png, style: Style::Clean, appearance: Appearance::Light, grid: doc.metadata.page.grid, zoom: 200, ..Options::default() }),
            (format!("{}-terminal.png", view.name()), Options { format: Format::Png, style: Style::Terminal, appearance: Appearance::Dark, grid: doc.metadata.page.grid, zoom: 100, ..Options::default() }),
        ];
        for (name, o) in looks {
            let path = dir.join(name);
            export::write(&doc, &title, &o, &path)?;
            out.push(path);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_and_every_line_of_a_layer_is_on_its_page_and_nothing_on_it_is_refused() {
        for view in View::FIVE {
            let doc = page(view);
            let layer = view.layer().unwrap();
            for k in ShapeKind::ALL.into_iter().filter(|k| k.layer() == layer) {
                assert!(doc.elements.iter().any(|e| e.kind == k), "{} is missing from the {} page", k.name(), view.name());
            }
            for r in RelationKind::ALL.into_iter().filter(|r| r.layer() == Some(layer) || *r == RelationKind::Link) {
                assert!(doc.relations.iter().any(|x| x.kind == r), "{} is missing from the {} page", r.name(), view.name());
            }
            assert!(doc.lint().is_empty(), "the {} page draws a line the rules refuse", view.name());
            assert!(doc.held().iter().all(|h| h.says.is_ok()), "the {} page draws a shape in a box that cannot hold it", view.name());
            assert!(doc.out_of_view().is_empty(), "the {} page draws something from another layer", view.name());
            // Laid out so that no two specimens touch — the box around things apart, which
            // is there to have something inside it.
            for a in doc.elements.iter().filter(|e| !e.kind.is_composite()) {
                for b in doc.elements.iter().filter(|e| !e.kind.is_composite() && e.id > a.id) {
                    let apart = a.right() < b.x || b.right() < a.x || a.bottom() < b.y || b.bottom() < a.y;
                    assert!(apart, "{} page: {} overlaps {}", view.name(), a.display(), b.display());
                }
            }
        }
    }

    #[test]
    fn the_data_page_shows_every_cardinality_and_a_line_s_page_what_it_carries() {
        let data = page(View::Data);
        for end in [End::ExactlyOne, End::ZeroOrOne, End::OneOrMany, End::ZeroOrMany] {
            assert!(data.relations.iter().any(|r| r.notation().head == end), "{} is not shown", end.name());
        }
        let infra = page(View::Infrastructure);
        assert!(infra.relations.iter().any(|r| r.kind == RelationKind::NetworkLink && r.label.is_none() && r.facts_said().as_deref() == Some("10 Gbps fibre")), "a link labelled by what it carries");
    }
}
