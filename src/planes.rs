//! The planes: a tab's five layers as one stack, and what crosses between them.
//!
//! Layers do not connect — a line joins two things on one layer — and what crosses is a
//! reference, kept on the thing that makes it. This is the reading of all of them at once:
//! the layers in order from the ground up, and a *riser* for every reference, from the thing
//! that refers to the thing it rests on. It is composed from the tab and holds nothing of
//! its own: it is not a sixth document, it is never saved, and it cannot be edited, so it
//! cannot come to disagree with the five it is read from. Every picture of the stack — the
//! listing `--planes` prints, the drawing that will stand the layers over one another — is
//! drawn from a [`Stack`], so that they say the same thing.
//!
//! A thing refers down the stack, in the pairs the rules name ([`ontology::refers`]): most
//! of them a step to the layer directly beneath, and where software is deployed a riser
//! from the application straight to the infrastructure. Two things are in a stack that are
//! in no layer's file. A riser can be read from either end ([`ontology::read_back`]): a
//! database stores an entity, and the entity is stored in the database. And risers in a row
//! say something of their two ends ([`ontology::derived`]): an object type is embodied by a
//! database that stores an entity, so the object type is backed by the entity — and so on
//! down, a step at a time. Both are worked out here, each time, from the references — which
//! is why neither can be wrong about them. What is derived is in the listing and the trace,
//! marked; the picture draws what was said, and what follows from it only when asked.

use crate::model::{Document, ElementId, Ref};
use crate::ontology::{self, Layer, View};

/// One end of a riser: a thing, on its layer.
pub type End = Ref;

/// What crosses from one plane to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Riser {
    /// The thing that refers — or, of a derived riser, the thing the chain starts from. Always
    /// the higher of the two: a reference is made downward.
    pub from: End,
    /// The thing referred to — or, derived, the thing the chain ends at.
    pub to: End,
    /// The verb, `from` to `to`, or why the rules refuse the reference.
    pub says: Result<&'static str, &'static str>,
    /// Worked out from two references in a row, and kept nowhere.
    pub derived: bool,
    /// The layers this passes through that are not among the planes shown — only in a stack
    /// of some of the layers ([`Stack::only`]), where two things are joined by way of a
    /// layer that was left out. Empty for everything else.
    pub through: Vec<Layer>,
}

/// What a riser says when two things are joined through a layer left out and the rules have
/// no verb of their own for the two of them: that they are linked, and through what.
pub const LINKED: &str = "linked";

/// A tab's layers from the ground up, and every riser between them.
pub struct Stack<'a> {
    /// Data, infrastructure, ontology, application, business — those the tab has. A freeform
    /// sketch is no plane: it has no layer to be.
    pub planes: Vec<(Layer, &'a Document)>,
    pub risers: Vec<Riser>,
}

/// Read a tab's layers as a stack.
pub fn compose<'a>(layers: &[&'a Document]) -> Stack<'a> {
    let planes: Vec<(Layer, &Document)> = Layer::FIVE.into_iter().filter_map(|l| layers.iter().find(|d| d.metadata.view == View::of(l)).map(|d| (l, *d))).collect();
    // A riser a reference: no more, and none left out — a refused one and one whose target
    // is gone are risers too, and say so.
    let mut risers: Vec<Riser> = Vec::new();
    for (layer, doc) in &planes {
        for r in doc.referred(layers) {
            risers.push(Riser { from: Ref { layer: *layer, id: r.from }, to: r.to, says: r.says, derived: false, through: Vec::new() });
        }
    }
    // What good risers in a row say of their ends — and what that says with the next, until
    // there is no more to say: a riser goes down, so one made of two goes further down than
    // either, and this ends at the bottom of the stack.
    let mut chained: Vec<Riser> = Vec::new();
    loop {
        let mut found: Vec<Riser> = Vec::new();
        // Either half may itself be derived: software applies an object type that *is backed
        // by* a dataset — which was derived — and so reads and writes it.
        let all: Vec<&Riser> = risers.iter().chain(&chained).collect();
        for a in &all {
            for b in all.iter().filter(|b| b.from == a.to) {
                let (Ok(first), Ok(second)) = (a.says, b.says) else { continue };
                let Some(verb) = ontology::derived(first, second) else { continue };
                let made = Riser { from: a.from, to: b.to, says: Ok(verb), derived: true, through: Vec::new() };
                // What was said outright is not derived as well: an application may say it
                // uses a database that the object type it applies also leads to.
                let said = risers.iter().any(|r| r.from == made.from && r.to == made.to && r.says.is_ok());
                if !said && !chained.contains(&made) && !found.contains(&made) {
                    found.push(made);
                }
            }
        }
        if found.is_empty() {
            break;
        }
        chained.extend(found);
    }
    risers.extend(chained);
    Stack { planes, risers }
}

impl<'a> Stack<'a> {
    /// The stack with only some of its planes — the layers in `keep` — for a picture of
    /// those together. What was said between two that are kept is kept. And two things
    /// joined by way of a layer that was left out are still joined: a riser is made for
    /// them, from the upper to the lower, that says what the rules say of the pair where
    /// they say anything ("is backed by"), or else that they are [`LINKED`] — and, either
    /// way, which layers it passes `through`. Only through references that hold: nothing
    /// is made of a chain with a refused or a broken link in it.
    pub fn only(&self, keep: &[Layer]) -> Stack<'a> {
        let kept = |l: Layer| keep.contains(&l);
        let said: Vec<&Riser> = self.risers.iter().filter(|r| !r.derived).collect();
        let mut risers: Vec<Riser> = said.iter().filter(|r| kept(r.from.layer) && kept(r.to.layer)).map(|r| (*r).clone()).collect();
        for start in said.iter().filter(|r| kept(r.from.layer) && !kept(r.to.layer) && r.says.is_ok()) {
            // Down from where it lands, through whatever was left out, to the first thing
            // on a plane that was kept.
            let mut walk: Vec<(End, Vec<Layer>)> = vec![(start.to, vec![start.to.layer])];
            while let Some((at, through)) = walk.pop() {
                for next in said.iter().filter(|r| r.from == at && r.says.is_ok()) {
                    if !kept(next.to.layer) {
                        let mut through = through.clone();
                        if !through.contains(&next.to.layer) {
                            through.push(next.to.layer);
                        }
                        walk.push((next.to, through));
                        continue;
                    }
                    let verb = self.risers.iter().find(|d| d.derived && d.from == start.from && d.to == next.to).and_then(|d| d.says.ok());
                    let made = Riser { from: start.from, to: next.to, says: Ok(verb.unwrap_or(LINKED)), derived: true, through: through.clone() };
                    if !risers.contains(&made) {
                        risers.push(made);
                    }
                }
            }
        }
        Stack { planes: self.planes.iter().filter(|(l, _)| kept(*l)).cloned().collect(), risers }
    }

    /// What a thing is called, if it is still there.
    pub fn name(&self, end: End) -> Option<String> {
        self.planes.iter().find(|(l, _)| *l == end.layer).and_then(|(_, d)| d.element(end.id)).map(|e| e.display())
    }

    /// What this thing rests on: the risers it makes, and what is derived of it.
    pub fn down(&self, layer: Layer, id: ElementId) -> impl Iterator<Item = &Riser> {
        self.risers.iter().filter(move |r| r.from == Ref { layer, id })
    }

    /// What rests on this thing: the risers that reach it, to be read back from its end.
    pub fn up(&self, layer: Layer, id: ElementId) -> impl Iterator<Item = &Riser> {
        self.risers.iter().filter(move |r| r.to == Ref { layer, id })
    }

    /// The stack in words, a plane at a time from the ground up: each thing, what it says of
    /// the things it rests on, and what it is to the things that rest on it. What `--planes`
    /// prints; a way to check the stack before, and without, a picture of it.
    pub fn listing(&self) -> String {
        let mut out = String::new();
        let called = |end: End| format!("{} ({})", self.name(end).unwrap_or_else(|| "?".into()), end.layer.name());
        for (layer, doc) in &self.planes {
            out.push_str(&format!("{}\n", layer.name()));
            for e in doc.elements_in_order().into_iter().filter(|e| e.kind.is_thing()) {
                out.push_str(&format!("  {} [{}]\n", e.display(), e.kind.short()));
                for r in self.down(*layer, e.id) {
                    match r.says {
                        Ok(verb) => out.push_str(&format!("    {verb} {}{}\n", called(r.to), if r.derived { " — derived" } else { "" })),
                        Err(why) => out.push_str(&format!("    ✗ refers to {} — {why}\n", called(r.to))),
                    }
                }
                // Read back: only what holds is said of the thing at the far end.
                for r in self.up(*layer, e.id) {
                    if let Some(verb) = r.says.ok().and_then(ontology::read_back) {
                        out.push_str(&format!("    {verb} {}{}\n", called(r.from), if r.derived { " — derived" } else { "" }));
                    }
                }
            }
        }
        out
    }
}

// ─── the picture ────────────────────────────────────────────────────────

/// How far a sheet leans: across, for every pixel down it. The sheet is what says "plane";
/// what is on it is not leaned with it.
const LEAN: f64 = 0.35;

/// The stack, drawn: each layer's own clean picture laid on a leaning sheet, the sheets one
/// over another from the ground up, and every riser between the two things it joins.
///
/// A sheet is the layer exactly as `V` shows it — the same picture, flat and at its own size,
/// set on the leaning sheet and not leaned with it — so nothing about how a shape or a line
/// looks is decided here, and a shape on a plane is the shape it is on its layer. (They were
/// leaned and foreshortened with the sheet once: every box a parallelogram, every name
/// shrunk to fit, and a leaned rectangle no longer told from a parallelogram that means one.) What is added is only what no layer has: the
/// sheet, its name, and the risers. A riser is in the colour of the layer it points at, as a
/// reference's name is under its shape; red when the rules refuse it. One whose target is
/// gone has nowhere to go and is not drawn — its shape says so, in red, on its own sheet.
///
/// Only what was *said* is drawn unless `derived` asks for the rest: a reference goes one
/// layer down, so the risers are short, between neighbours, and never cross a sheet. What
/// follows from them — dashed, when asked for — spans two layers and more, and drawn with
/// them from the start it buried the four steps the stack is made of.
pub fn picture(stack: &Stack, layers: &[&Document], derived: bool, o: &crate::export::Options) -> crate::export::Picture {
    use crate::export::{Appearance, Item, Picture, CELL_H, CELL_W};
    use crate::ui::theme;
    let s = o.scale();
    let light = o.appearance == Appearance::Light;
    let (ground, ink) = if light { ([255, 255, 255], [0, 0, 0]) } else { ([29, 32, 33], [235, 219, 178]) };
    let red = ontology::Colour::from(ontology::Paint::Red).on(light);
    let flat: Vec<Picture> = stack
        .planes
        .iter()
        .map(|(_, doc)| crate::clean::picture(doc, &crate::export::Options { referred: doc.referred(layers), transparent: true, ..o.clone() }))
        .collect();
    let n = flat.len();
    // Every sheet the size of the largest layer, each layer in the middle of its own.
    let (w, h) = flat.iter().fold((0.0_f64, 0.0_f64), |(w, h), p| (w.max(p.width as f64), h.max(p.height as f64)));
    let (margin, gap) = (40.0 * s, 150.0 * s);
    let rise = h + gap;
    // A sheet is as deep as the layer and wider by its lean, so that the layer, flat, lies
    // wholly on it: between the sheet's top-left corner and its bottom-right.
    let lean = h * LEAN;
    let top = |k: usize| margin + (n - 1 - k) as f64 * rise;
    // Where a point of plane `k`'s layer is on the page: the ground at the bottom.
    let place = |k: usize, (u, v): (f64, f64)| (margin + lean + u, top(k) + v);
    let mut items: Vec<Item> = Vec::new();
    for (k, ((layer, _), pic)) in stack.planes.iter().zip(&flat).enumerate() {
        let accent = theme::layer_rgb(*layer, light);
        let tint = layer.pastel().map(|c| ontology::mix(c, ground, 0.7)).unwrap_or(ground);
        // An application's pastel is paper, and paper on paper is no sheet: a breath of grey.
        let tint = if tint == ground { ontology::mix(ink, ground, 0.96) } else { tint };
        let (x0, y0) = (margin, top(k));
        let corners = vec![(x0 + lean, y0), (x0 + lean + w + lean, y0), (x0 + w + lean, y0 + h), (x0, y0 + h)];
        items.push(Item::Polygon { pts: corners, fill: tint, stroke: Some((accent, 1.5 * s)) });
        // The name in the sheet's near corner, which the lean leaves clear of the layer.
        let at = (x0 + 26.0 * s, y0 + h - 44.0 * s);
        items.push(Item::Text { x: at.0, y: at.1, text: layer.name().into(), color: accent, font: None, size: 20.0 * s, bold: true, italic: false, underline: false, band: None });
        let (dx, dy) = ((w - pic.width as f64) / 2.0, (h - pic.height as f64) / 2.0);
        let on = |q: (f64, f64)| place(k, (q.0 + dx, q.1 + dy));
        for it in &pic.items {
            items.push(match it.clone() {
                Item::Image { at, size, bitmap, opacity } => Item::Image { at: on(at), size, bitmap, opacity },
                Item::Line { a, b, color, width } => Item::Line { a: on(a), b: on(b), color, width },
                Item::Dot { p, color } => Item::Dot { p: on(p), color },
                Item::Polyline { pts, color, width, dash } => Item::Polyline { pts: pts.into_iter().map(on).collect(), color, width, dash },
                Item::Polygon { pts, fill, stroke } => Item::Polygon { pts: pts.into_iter().map(on).collect(), fill, stroke },
                Item::Text { x, y, text, color, font, size, bold, italic, underline, band } => {
                    let at = on((x, y));
                    Item::Text { x: at.0, y: at.1, text, color, font, size, bold, italic, underline, band }
                }
                Item::Mark { text, centre, size, angle, color, opacity } => Item::Mark { text, centre: on(centre), size, angle, color, opacity },
            });
        }
    }
    // The risers, over everything: from the edge of each thing that faces the other's plane.
    let index = |l: Layer| stack.planes.iter().position(|(p, _)| *p == l);
    let edge = |end: End, upward: bool| -> Option<(f64, f64)> {
        let k = index(end.layer)?;
        let (doc, pic) = (stack.planes[k].1, &flat[k]);
        let e = doc.element(end.id)?;
        let (ox, oy, ..) = crate::export::frame_of(doc, o.border);
        let (dx, dy) = ((w - pic.width as f64) / 2.0, (h - pic.height as f64) / 2.0);
        let y = if upward { e.y } else { e.y + e.h };
        Some(place(k, ((e.x + e.w / 2.0 - ox) * CELL_W * s + dx, (y - oy) * CELL_H * s + dy)))
    };
    let mut captions: Vec<Item> = Vec::new();
    for r in stack.risers.iter().filter(|r| derived || !r.derived) {
        let (Some(kf), Some(kt)) = (index(r.from.layer), index(r.to.layer)) else { continue };
        let (Some(a), Some(b)) = (edge(r.from, kf < kt), edge(r.to, kt < kf)) else { continue };
        let color = if r.says.is_err() { red } else { theme::layer_rgb(r.to.layer, light) };
        let width = 1.5 * s;
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(f64::EPSILON);
        let u = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        // Short of the head, so the line does not show through its notch.
        let stop = (b.0 - u.0 * 9.0 * s, b.1 - u.1 * 9.0 * s);
        items.push(Item::Polyline { pts: vec![a, stop], color, width, dash: r.derived.then_some((7.0 * s, 5.0 * s)) });
        crate::clean::end(&mut items, b, u, ontology::End::Arrow, color, width, ground, 0.75 * s);
        // The verb in the open air between the sheets, just off the sheet of the thing it is
        // said of — found by height, not by a share of the way along: a riser from the back
        // of a sheet has a long way to go before it leaves it, and one that passes through a
        // sheet between its ends would put a word a third of the way along on a shape there.
        // Risers fan out from what they share, so their words are apart where the lines are;
        // and those from one thing are each a line lower than the last, so they do not stack.
        let size = 13.0 * s;
        // One that passes through a layer not shown says so: the two are joined, and by
        // way of what.
        let by_way_of = r.through.iter().map(|l| l.name()).collect::<Vec<_>>().join(" and ");
        let text = match (r.says, r.through.is_empty()) {
            (Err(_), _) => "refused".to_string(),
            (Ok(v), true) => v.to_string(),
            (Ok(LINKED), false) => format!("linked through {by_way_of}"),
            (Ok(v), false) => format!("{v} — linked through {by_way_of}"),
        };
        let text = text.as_str();
        let nth = stack.risers.iter().take_while(|o| !std::ptr::eq(*o, r)).filter(|o| o.from == r.from).count() as f64;
        let off = gap * 0.25 + nth * size * 1.5;
        let level = if kf < kt { top(kf) - off } else { top(kf) + h + off };
        let t = ((level - a.1) / (b.1 - a.1)).clamp(0.08, 0.92);
        let at = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        captions.push(Item::Text { x: at.0 - crate::clean::measure(text, size) / 2.0, y: at.1 - CELL_H * size / 32.0, text: text.into(), color, font: None, size, bold: false, italic: r.derived, underline: false, band: Some(ground) });
    }
    items.extend(captions);
    let width = (2.0 * margin + w + 2.0 * lean).ceil() as u32;
    let height = (2.0 * margin + n as f64 * h + n.saturating_sub(1) as f64 * gap).ceil() as u32;
    Picture { width, height, ground: if o.transparent { None } else { Some(ground) }, items, mono: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::idiom;

    fn stack_idiom() -> crate::model::Tab {
        idiom::build(idiom::find("stack").expect("the cross-layer idiom"))
    }

    #[test]
    fn the_planes_run_from_the_ground_up_and_a_sketch_is_not_one() {
        let tab = stack_idiom();
        let layers: Vec<&Document> = tab.layers.iter().rev().collect();
        let s = compose(&layers);
        assert_eq!(s.planes.iter().map(|(l, _)| *l).collect::<Vec<_>>(), Layer::FIVE, "in order, whatever order they were given in");
        let sketch = Document::on(View::Freeform);
        assert!(compose(&[&sketch]).planes.is_empty());
    }

    #[test]
    fn every_reference_is_one_riser_and_none_is_invented() {
        let tab = stack_idiom();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let s = compose(&layers);
        let refs: usize = tab.layers.iter().map(|d| d.elements.iter().map(|e| e.refs.len()).sum::<usize>()).sum();
        assert!(refs > 0);
        assert_eq!(s.risers.iter().filter(|r| !r.derived).count(), refs);
        for r in s.risers.iter().filter(|r| !r.derived) {
            let doc = s.planes.iter().find(|(l, _)| *l == r.from.layer).unwrap().1;
            assert!(doc.element(r.from.id).unwrap().refs.contains(&r.to), "a riser with no reference under it");
            assert_ne!(r.from.layer, r.to.layer, "a riser crosses planes");
        }
    }

    #[test]
    fn what_skips_a_layer_is_derived_down_the_chain_and_reads_back_from_its_far_end() {
        let tab = stack_idiom();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let s = compose(&layers);
        // What was said goes one layer down, every time; what is derived goes further.
        for r in &s.risers {
            let steps = Layer::FIVE.iter().position(|l| *l == r.from.layer).unwrap() as i64 - Layer::FIVE.iter().position(|l| *l == r.to.layer).unwrap() as i64;
            assert_eq!(steps > 1, r.derived, "{r:?}");
            assert!(steps >= 1, "a riser goes down: {r:?}");
        }
        let said = |verb: &str, from: &str, to: &str| s.risers.iter().any(|r| r.says == Ok(verb) && r.derived && s.name(r.from).as_deref() == Some(from) && s.name(r.to).as_deref() == Some(to));
        assert!(said("is backed by", "Customer", "customer"), "an object type, two layers down");
        assert!(said("uses", "Orders API", "orders-pg"), "software, two layers down");
        assert!(said("concerns", "Fulfil order", "Order"), "work, two layers down");
        // And a business is supported by its infrastructure, through the software's deployment.
        let supported = ontology::derived("realizes", "runs on");
        assert_eq!((supported, supported.and_then(ontology::read_back)), (Some("is supported by"), Some("supports")));
        assert!(said("reads and writes", "Orders service", "order"), "and three: derived from what was derived");
        assert!(tab.layers[0].elements.iter().all(|e| e.refs.is_empty()), "and the data still refers to nothing");
        let words = s.listing();
        assert!(words.contains("stores customer (data)") && words.contains("is stored in orders-pg (infrastructure)"), "{words}");
        assert!(words.contains("is backed by customer (data) — derived") && words.contains("backs Customer (ontology) — derived"), "{words}");
        assert!(words.contains("embodies Customer (ontology)"), "{words}");
    }

    /// `cargo test eyeball_the_stack -- --ignored --nocapture`: the cross-layer idiom, in words.
    #[test]
    #[ignore]
    fn eyeball_the_stack() {
        let tab = stack_idiom();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        println!("{}", compose(&layers).listing());
    }

    /// `cargo test eyeball_the_planes -- --ignored --nocapture`: the same, drawn, to a file
    /// in the temporary directory whose path it prints.
    #[test]
    #[ignore]
    fn eyeball_the_planes() {
        let tab = stack_idiom();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let p = picture(&compose(&layers), &layers, true, &crate::export::Options::preview());
        let mut path = std::env::temp_dir();
        path.push("shapes-planes.png");
        println!("{}", crate::export::write_picture(&p, "stack", &path).unwrap());
    }

    #[test]
    fn some_of_the_planes_are_still_joined_through_the_ones_left_out_and_say_so() {
        let tab = stack_idiom();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let whole = compose(&layers);
        // The ontology and the data, with the infrastructure between them left out.
        let some = whole.only(&[Layer::Ontology, Layer::Data]);
        assert_eq!(some.planes.iter().map(|(l, _)| *l).collect::<Vec<_>>(), [Layer::Data, Layer::Ontology]);
        let joined = some.risers.iter().find(|r| some.name(r.from).as_deref() == Some("Customer") && some.name(r.to).as_deref() == Some("customer")).expect("still joined");
        assert_eq!((joined.says, joined.through.as_slice(), joined.derived), (Ok("is backed by"), [Layer::Infrastructure].as_slice(), true), "by the rules' own verb, and through what");
        assert!(some.risers.iter().all(|r| !r.through.is_empty()), "nothing was said between these two directly: {:?}", some.risers);
        // Neighbours kept together keep what was said, as it was said.
        let near = whole.only(&[Layer::Ontology, Layer::Infrastructure]);
        assert!(!near.risers.is_empty() && near.risers.iter().all(|r| r.through.is_empty() && !r.derived));
        // All of them is the stack as it was, less what is only derived.
        let all = whole.only(&Layer::FIVE);
        assert_eq!(all.risers.len(), whole.risers.iter().filter(|r| !r.derived).count());
        // Drawn, the word is in the picture.
        let p = picture(&some, &layers, true, &crate::export::Options::preview());
        assert!(p.items.iter().any(|i| matches!(i, crate::export::Item::Text { text, .. } if text == "is backed by — linked through infrastructure")));
        // Business and data, three layers apart: joined through all three between.
        let far = whole.only(&[Layer::Business, Layer::Data]);
        assert!(far.risers.iter().any(|r| r.through == [Layer::Application, Layer::Ontology, Layer::Infrastructure]), "{:?}", far.risers);
    }

    #[test]
    fn a_broken_reference_is_a_riser_that_says_so_and_nothing_is_derived_through_it() {
        let mut tab = stack_idiom();
        // Take the database away: the object types' references are to nothing now.
        let db = tab.layers[2].elements.iter().find_map(|e| e.refs.first().copied()).unwrap();
        tab.layers[1].elements.retain(|e| e.id != db.id);
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let s = compose(&layers);
        assert!(s.risers.iter().any(|r| r.to == db && r.says.is_err()), "kept, and marked");
        // The chain is cut at the ontology: work still concerns it, and nothing reaches below.
        assert!(s.risers.iter().filter(|r| r.derived).all(|r| r.says == Ok("concerns")), "nothing is derived through a reference that does not hold: {:?}", s.risers.iter().filter(|r| r.derived).collect::<Vec<_>>());
        assert!(s.listing().contains("✗ refers to ? (infrastructure)"));
    }
}
