//! A summary's lines: what the model says among the shapes placed on one.
//!
//! A summary (`View::Summary`) is the high-level diagram of a model — `Order to cash`,
//! `Commerce`, `Orders DB`, where the layers draw twelve services, four APIs and a topic.
//! Its file holds shapes and where they are, and no line. Three rules make the rest, and
//! this module is where each is decided:
//!
//! 1. **A box stands for what the model draws in it** (`ontology::sums_up` says which
//!    boxes). What is in it is the registry's nestings — what the layers' diagrams draw
//!    there — and never where a shape is on the summary: position says nothing here.
//! 2. **A thing is stood for by itself if it is placed, and else by the nearest boxes
//!    around it that are** ([`Model::stands`]). So a service placed beside its system is
//!    itself and the other eleven are the system; a system inside a platform that is the
//!    only one placed is the platform.
//! 3. **Every line is worked out** ([`Model::lines`]): each line and reference the model
//!    has, with its two ends replaced by what stands for them; and what follows from
//!    references in a row through things nothing here stands for (`ontology::derived`),
//!    as a frame derives through what it leaves off.
//!
//! Nothing here is a rule about two kinds. A line's kind is the model's line's, and a
//! verb is what `ontology::refers` or `ontology::says` gives of the two *things* joined —
//! never of the boxes they are drawn as: a system refers to nothing, and `Commerce uses
//! Orders DB` is said of a service in it.
//!
//! It was first planned as a box drawn shut on a frame. A frame's contents are read off
//! position, its lines are kept and it works from a bare file, and a shut box reversed
//! all three in the one tab — so the summary is a kind of tab of its own and the frame
//! was left alone.

use crate::foundry_import::{Edge, Index, Via};
use crate::model::{Document, ElementId, Laid, Relation, Status};
use crate::ontology::{self, RelationKind, ShapeKind};
use crate::registry::Registry;
use std::collections::{BTreeMap, HashMap, HashSet};

/// How large a box is when it is put on a summary: a tile, the size of a thing with room
/// for a count after its name. On a layer a box is drawn around what is in it and starts
/// large enough to hold something; here nothing is drawn in it.
pub const TILE: (f64, f64) = (24.0, 5.0);

/// The model a summary is drawn from: the workbench's registry — what its diagrams draw
/// — and its export, read once into what [`Model::lines`] asks many times.
pub struct Model<'a> {
    registry: &'a Registry,
    export: Option<&'a Index>,
    /// Every line and reference of the model, the export's first: [`edges`].
    edges: Vec<&'a Edge>,
    /// What each thing the diagrams draw is, by what it is known as.
    kinds: HashMap<String, ShapeKind>,
    /// The things that are not settled ([`Registry::proposed`]).
    proposed: HashSet<String>,
}

/// One line of a summary: two shapes, and everything the model says from the one to the
/// other. Lines between two shapes run along one another, so what is said the one way is
/// one line however many things say it, and what it says is its [`Part`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub from: ElementId,
    pub to: ElementId,
    pub parts: Vec<Part>,
}

/// One thing a line says: a kind of line with its verb, and the model's own lines and
/// references that say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The model's line's own kind; `Refers` for a reference and `Derived` for what
    /// follows from references in a row.
    pub kind: RelationKind,
    /// A layer's line read aloud (`RelationKind::verb`), or what the two things say of
    /// each other (`ontology::refers`, `ontology::says`).
    pub verb: &'static str,
    /// What is behind it, each once: the two things by what they are known as, and what
    /// the line between them carries.
    pub behind: Vec<Behind>,
    /// Everything behind it has an end that is not settled.
    pub proposed: bool,
}

/// One line or reference of the model behind a summary's line.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Behind {
    pub from: String,
    pub to: String,
    pub facts: BTreeMap<String, String>,
}

/// What a box on a summary stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Tile {
    /// How many things: every thing the model draws in it, at any depth, that nothing
    /// nearer on the summary stands for.
    pub things: usize,
}

/// A summary, worked out: its lines, what each of its boxes stands for, and which of its
/// shapes are not settled.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Summed {
    pub lines: Vec<Line>,
    pub tiles: HashMap<ElementId, Tile>,
    /// A thing only a proposal draws, and a box that stands for nothing else.
    pub proposed: HashSet<ElementId>,
}

/// Every line and reference the model has, each once: the export's own first — it knows
/// the labels — and then what the diagrams draw that the export does not say. A line
/// somebody drew between the same two things the same way is the export's connection,
/// drawn, whichever of the two it was drawn from (`App::expand_rows` takes it so too). A
/// line two diagrams both draw is one line: the same kind, the same way, carrying the
/// same. Two requests from one service to another by two paths are two.
pub fn edges<'a>(registry: &'a Registry, export: Option<&'a Index>) -> Vec<&'a Edge> {
    let mut out: Vec<&Edge> = Vec::new();
    let mut of_export: HashSet<(String, &str, &str)> = HashSet::new();
    let between = |e: &'a Edge| if e.from <= e.to { (e.from.as_str(), e.to.as_str()) } else { (e.to.as_str(), e.from.as_str()) };
    for e in export.iter().flat_map(|index| index.edges().iter()) {
        let (a, b) = between(e);
        of_export.insert((format!("{:?}", e.via), a, b));
        out.push(e);
    }
    let mut drawn: HashSet<(String, &str, &str, &BTreeMap<String, String>)> = HashSet::new();
    for e in &registry.edges {
        let (a, b) = between(e);
        let via = format!("{:?}", e.via);
        if !of_export.contains(&(via.clone(), a, b)) && drawn.insert((via, e.from.as_str(), e.to.as_str(), &e.facts)) {
            out.push(e);
        }
    }
    out
}

impl<'a> Model<'a> {
    pub fn of(registry: &'a Registry, export: Option<&'a Index>) -> Model<'a> {
        let kinds = registry.entries.values().map(|e| (e.key.token(), e.key.kind)).collect();
        let proposed = registry.entries.values().filter(|e| registry.proposed(e)).map(|e| e.key.token()).collect();
        Model { registry, export, edges: edges(registry, export), kinds, proposed }
    }

    /// What `token` is: a shape of the summary, a thing the diagrams draw, or one the
    /// export only points at — told apart, as everywhere, by how the edge to it crosses.
    fn kind(&self, token: &str, via: Via, placed: &HashMap<String, (ElementId, ShapeKind)>) -> Option<ShapeKind> {
        placed.get(token).map(|(_, k)| *k).or_else(|| self.kinds.get(token).copied()).or_else(|| self.export.map(|index| index.kind_of(token, via)))
    }

    /// The shapes of `doc` that stand for the thing known as `token`: the shape that is
    /// it — or, with none, the nearest boxes around it that are placed and stand for what
    /// is in them (`ontology::sums_up`). Nearest: a box is left out where another of them
    /// is inside it. Several where the thing is in boxes that are not in each other — an
    /// account and a location — and it is true of each. The one place it is decided.
    fn stands(&self, token: &str, placed: &HashMap<String, (ElementId, ShapeKind)>) -> Vec<ElementId> {
        if let Some((id, _)) = placed.get(token) {
            return vec![*id];
        }
        let around: Vec<String> = self.registry.boxes_of(token).into_iter().filter(|b| placed.get(b).is_some_and(|(_, k)| ontology::sums_up(*k).is_ok())).collect();
        around.iter().filter(|outer| !around.iter().any(|inner| inner != *outer && self.registry.within(inner, outer))).filter_map(|b| placed.get(b).map(|(id, _)| *id)).collect()
    }

    /// The summary `doc` is, worked out: every line the model has among what stands for
    /// its things, what each box stands for, and what is not settled. In one order
    /// whatever order the files were read in — by the shapes, then by the kind of line —
    /// so that the same model draws the same picture and has the same digest.
    pub fn lines(&self, doc: &Document) -> Summed {
        // What each shape is known as. Of two shapes of one thing the first is it.
        let mut placed: HashMap<String, (ElementId, ShapeKind)> = HashMap::new();
        for e in doc.elements.iter().filter(|e| !e.kind.is_sketch()) {
            placed.entry(crate::registry::Key::of(e).token()).or_insert((e.id, e.kind));
        }
        let mut memo: HashMap<&str, Vec<ElementId>> = HashMap::new();
        let mut stands = |token: &'a str| memo.entry(token).or_insert_with(|| self.stands(token, &placed)).clone();
        let mut said: BTreeMap<(ElementId, ElementId), Vec<Part>> = BTreeMap::new();
        let mut say = |from: &[ElementId], to: &[ElementId], kind: RelationKind, verb: &'static str, behind: Behind| {
            for (a, b) in from.iter().flat_map(|a| to.iter().map(move |b| (*a, *b))).filter(|(a, b)| a != b) {
                let parts = said.entry((a, b)).or_default();
                let at = match parts.iter().position(|p| p.kind == kind && p.verb == verb) {
                    Some(at) => at,
                    None => {
                        parts.push(Part { kind, verb, behind: Vec::new(), proposed: false });
                        parts.len() - 1
                    }
                };
                if !parts[at].behind.contains(&behind) {
                    parts[at].behind.push(behind.clone());
                }
            }
        };
        // What the model says outright: a layer's line, and a reference the rules have a
        // verb for. One they refuse is drawn and marked on its own layer, and has no verb
        // to be drawn here by.
        for e in self.edges.iter().filter(|e| e.from != e.to) {
            let (kind, verb) = match e.via {
                Via::Line(kind) => (kind, kind.verb()),
                Via::Reference => {
                    let (Some(a), Some(b)) = (self.kind(&e.from, e.via, &placed), self.kind(&e.to, e.via, &placed)) else { continue };
                    let Ok(verb) = ontology::refers(a, b) else { continue };
                    (RelationKind::Refers, verb)
                }
                Via::Derived | Via::Within => continue,
            };
            let (from, to) = (stands(&e.from), stands(&e.to));
            say(&from, &to, kind, verb, Behind { from: e.from.clone(), to: e.to.clone(), facts: e.facts.clone() });
        }
        // What follows from references in a row: from each thing something here stands
        // for, down through things nothing here stands for, to the next that something
        // does. A thing that is stood for is where a chain stops — the lines from there
        // say the rest — which is a frame's walk (`App::derived_ends`) with a box standing
        // for its contents. What is said outright of the two is not derived as well
        // (`planes::compose` decides the same of a riser).
        let mut down: HashMap<&'a str, Vec<&'a str>> = HashMap::new();
        for e in self.edges.iter().filter(|e| e.via == Via::Reference && e.from != e.to) {
            let ends = down.entry(e.from.as_str()).or_default();
            if !ends.contains(&e.to.as_str()) {
                ends.push(e.to.as_str());
            }
        }
        let mut starts: Vec<&'a str> = down.keys().copied().collect();
        starts.sort();
        for start in starts {
            let from = stands(start);
            if from.is_empty() {
                continue;
            }
            let mut seen: HashSet<&str> = HashSet::from([start]);
            let mut walk: Vec<(&str, usize)> = vec![(start, 0)];
            while let Some((at, depth)) = walk.pop() {
                for &next in down.get(at).into_iter().flatten() {
                    if !seen.insert(next) {
                        continue;
                    }
                    let to = stands(next);
                    if to.is_empty() {
                        walk.push((next, depth + 1));
                        continue;
                    }
                    if depth == 0 || down.get(start).is_some_and(|direct| direct.contains(&next)) {
                        continue;
                    }
                    let (Some(a), Some(b)) = (self.kind(start, Via::Reference, &placed), self.kind(next, Via::Reference, &placed)) else { continue };
                    let Some(verb) = ontology::says(a, b).ok().filter(|s| s.derived).map(|s| s.verb) else { continue };
                    say(&from, &to, RelationKind::Derived, verb, Behind { from: start.to_string(), to: next.to_string(), facts: BTreeMap::new() });
                }
            }
        }
        let order = |k: RelationKind| RelationKind::ALL.iter().position(|o| *o == k).unwrap_or(usize::MAX);
        let unsettled = |token: &str| self.proposed.contains(token);
        let lines = said
            .into_iter()
            .map(|((from, to), mut parts)| {
                for p in &mut parts {
                    p.behind.sort();
                    p.proposed = p.behind.iter().all(|b| unsettled(&b.from) || unsettled(&b.to));
                }
                // The plain link says the least and is read last, as the picker has it.
                parts.sort_by(|a, b| (a.kind == RelationKind::Link, order(a.kind), a.verb).cmp(&(b.kind == RelationKind::Link, order(b.kind), b.verb)));
                Line { from, to, parts }
            })
            .collect();
        // What each box stands for: every thing of the model that is not placed, counted
        // on the boxes that stand for it.
        let mut tiles: HashMap<ElementId, Tile> = placed.values().filter(|(_, k)| ontology::sums_up(*k).is_ok()).map(|(id, _)| (*id, Tile::default())).collect();
        let mut settled: HashSet<ElementId> = HashSet::new();
        for (token, _) in self.kinds.iter().filter(|(token, kind)| kind.is_thing() && !placed.contains_key(*token)) {
            for id in self.stands(token, &placed) {
                tiles.entry(id).or_default().things += 1;
                if !unsettled(token) {
                    settled.insert(id);
                }
            }
        }
        let proposed = placed
            .iter()
            .filter(|(token, (id, _))| match tiles.get(id) {
                // A box is as settled as anything in it; one that stands for nothing, as itself.
                Some(tile) if tile.things > 0 => !settled.contains(id),
                _ => unsettled(token),
            })
            .map(|(_, (id, _))| *id)
            .collect();
        Summed { lines, tiles, proposed }
    }
}

impl Part {
    /// What it says, as it is written on the line: the verb, and how many of the model's
    /// lines say it where more than one does.
    pub fn said(&self) -> String {
        match self.behind.len() {
            0 | 1 => self.verb.to_string(),
            n => format!("{} ×{n}", self.verb),
        }
    }
}

impl Line {
    /// What is written on the line: each thing it says, in order — and that it is
    /// experimental, where nothing it says is settled.
    pub fn caption(&self) -> String {
        let said = self.parts.iter().map(Part::said).collect::<Vec<_>>().join(" · ");
        match self.parts.iter().all(|p| p.proposed) {
            true => format!("{said} ({})", Status::Experimental.name()),
            false => said,
        }
    }

    /// The kind it is drawn as: the first thing it says.
    pub fn kind(&self) -> RelationKind {
        self.parts.first().map_or(RelationKind::Link, |p| p.kind)
    }
}

impl Summed {
    /// `doc` as it is drawn: its shapes, each box named with how many things it stands
    /// for and each thing that is not settled marked experimental, and the lines as
    /// relations of the document — so that the canvas and every picture draw a summary
    /// by the path they draw any diagram by, routes, labels and junctions included.
    ///
    /// A copy to draw from, made each time, with the lines as the model has them now
    /// ([`Summed::settle`]) — each laid out as the summary has it.
    pub fn drawn(&self, doc: &Document) -> Document {
        let mut out = doc.clone();
        self.settle(&mut out);
        for e in &mut out.elements {
            if let Some(tile) = self.tiles.get(&e.id).filter(|t| t.things > 0) {
                e.label = format!("{} · {}", e.display(), tile.things);
            }
            if self.proposed.contains(&e.id) && e.status == Status::Active {
                e.status = Status::Experimental;
            }
        }
        out
    }

    /// Make `doc`'s relations the summary's lines as the model now has them, each laid
    /// out as it was: a line `doc` already holds between the same two shapes keeps its
    /// number and its layout and takes the kind and the verbs of now; one it does not
    /// hold is made, laid out as the file kept it (`Document.laid`) or plainly; one the
    /// model no longer says is dropped, its layout put by in case it is said again.
    ///
    /// While a summary is open its document holds its lines this way — so that a bend,
    /// an end moved along an outline, a route and a label's place are made by the keys
    /// and the mouse that make them on any diagram, and undone as they are — and
    /// [`for_disk`] takes them out again. They are a reading of the model kept to lay
    /// out, never a statement: nothing judges them (`Document::lint`), nothing digests
    /// them (`blueprint::digest`), and no file holds them.
    pub fn settle(&self, doc: &mut Document) {
        let mut old = std::mem::take(&mut doc.relations);
        for line in &self.lines {
            let caption = Some(line.caption());
            match old.iter().position(|r| r.from == line.from && r.to == line.to) {
                Some(i) => {
                    let mut r = old.remove(i);
                    (r.kind, r.label) = (line.kind(), caption);
                    doc.relations.push(r);
                }
                None => {
                    let Ok(id) = doc.connect(line.kind(), line.from, line.to) else { continue };
                    let kept = doc.laid.iter().position(|l| l.from == line.from && l.to == line.to).map(|i| doc.laid.remove(i));
                    if let Some(r) = doc.relation_mut(id) {
                        r.label = caption;
                        if let Some(laid) = kept {
                            laid.onto(r);
                        }
                    }
                }
            }
        }
        put_by(doc, &old);
    }

    /// The boxes of the summary that stand for nothing, each with why and what to do: a
    /// kind `ontology::sums_up` gives a reason for, and a box the model draws nothing in.
    /// The one place a summary's boxes are judged; `:lint` says the first.
    pub fn idle(&self, doc: &Document) -> Vec<(ElementId, &'static str)> {
        doc.elements
            .iter()
            .filter(|e| e.kind.is_composite())
            .filter_map(|e| match ontology::sums_up(e.kind) {
                Err(why) => Some((e.id, why)),
                Ok(()) if self.tiles.get(&e.id).is_none_or(|t| t.things == 0) => Some((e.id, NOTHING_IN)),
                Ok(()) => None,
            })
            .collect()
    }

    /// The digest of the lines: SHA-256 over each line's two shapes and each thing it
    /// says, in their order. What a review of a summary holds beside the digest of its
    /// shapes (`model::Review.lines`), since the lines are not in the file to be in that
    /// one. Not how many of the model's lines say a thing, and not how many things a box
    /// stands for: a design worked down under a summary that says the same is the
    /// summary that was reviewed.
    pub fn digest(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for line in &self.lines {
            for part in &line.parts {
                h.update(format!("{}\0{}\0{}\0{}\0", line.from, line.to, part.kind.name(), part.verb).as_bytes());
            }
        }
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// What `:lint` says of a box the model draws nothing in.
pub const NOTHING_IN: &str = "the model draws nothing in this box, so it stands for nothing — draw what it holds inside it on its layer";

/// Keep the layout of `lines` in `doc.laid`: one entry for each that is laid out in a
/// way of its own, in place of any the document had for the same two shapes.
fn put_by(doc: &mut Document, lines: &[Relation]) {
    for laid in lines.iter().filter_map(Laid::of) {
        doc.laid.retain(|l| (l.from, l.to) != (laid.from, laid.to));
        doc.laid.push(laid);
    }
}

/// `doc` as a file holds it: itself — or, a summary, with its lines taken out and how
/// each was laid out kept in their place (`Document.laid`), in the order of the shapes'
/// numbers, for the shapes that are still there. The one place a summary's lines leave
/// its document; whatever writes or compares a file asks it (`App::workspace`).
pub fn for_disk(mut doc: Document) -> Document {
    if !doc.metadata.view.is_summary() {
        return doc;
    }
    let lines = std::mem::take(&mut doc.relations);
    put_by(&mut doc, &lines);
    let there: HashSet<ElementId> = doc.elements.iter().map(|e| e.id).collect();
    doc.laid.retain(|l| there.contains(&l.from) && there.contains(&l.to));
    doc.laid.sort_by_key(|l| (l.from, l.to));
    // No line is kept, so no number of a line is either: the count would otherwise
    // move with the model and make the file differ with nothing changed in it.
    doc.next_relation_id = 0;
    doc
}

/// `doc` as it is drawn: itself — or, a summary where there is a model, with the model's
/// lines among its shapes added. The one place a summary is given its lines, for the
/// screen (`App::as_drawn`) and for a portfolio read from disk alike.
pub fn drawn<'a>(doc: &'a Document, registry: Option<&Registry>, export: Option<&Index>) -> std::borrow::Cow<'a, Document> {
    match summed(doc, registry, export) {
        Some(summed) => std::borrow::Cow::Owned(summed.drawn(doc)),
        None => std::borrow::Cow::Borrowed(doc),
    }
}

/// A summary's lines and what its boxes stand for, by a workbench's model; `None` of
/// any other diagram, and with no workbench.
pub fn summed(doc: &Document, registry: Option<&Registry>, export: Option<&Index>) -> Option<Summed> {
    let registry = registry.filter(|_| doc.metadata.view.is_summary())?;
    Some(Model::of(registry, export).lines(doc))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Ref, Tab, Workspace};
    use crate::ontology::{Layer, View};
    use std::path::{Path, PathBuf};

    pub(crate) fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("shapes-summary-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// A model of one file, five layers: a process that a service realizes; a system,
    /// `Commerce`, with that service and another in it, the other requesting an external
    /// system; an object type the first applies, the database that embodies it, and the
    /// entity that stores. And a task in a role's lane, which realizes the second service.
    pub(crate) fn commerce(path: &Path) {
        let mut layers: Vec<Document> = View::FIVE.into_iter().map(Document::on).collect();
        let at = |l: Layer| View::FIVE.iter().position(|v| *v == View::of(l)).unwrap();
        let mut add = |l: Layer, kind, name: &str, (x, y, w, h): (f64, f64, f64, f64)| {
            let doc = &mut layers[at(l)];
            let id = doc.add(kind, name, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
            Ref { layer: l, id }
        };
        let entity = add(Layer::Data, ShapeKind::Entity, "Order", (0.0, 0.0, 16.0, 5.0));
        let db = add(Layer::Infrastructure, ShapeKind::Database, "Orders DB", (0.0, 0.0, 16.0, 5.0));
        let ot = add(Layer::Ontology, ShapeKind::ObjectType, "Order", (0.0, 0.0, 16.0, 5.0));
        add(Layer::Application, ShapeKind::System, "Commerce", (0.0, 0.0, 60.0, 14.0));
        let orders = add(Layer::Application, ShapeKind::Service, "Orders service", (4.0, 4.0, 18.0, 5.0));
        let billing = add(Layer::Application, ShapeKind::Service, "Billing service", (30.0, 4.0, 18.0, 5.0));
        let payments = add(Layer::Application, ShapeKind::ExternalSystem, "Payments", (80.0, 4.0, 16.0, 5.0));
        let process = add(Layer::Business, ShapeKind::Process, "Order to cash", (0.0, 0.0, 18.0, 5.0));
        add(Layer::Business, ShapeKind::Role, "Clerk", (0.0, 10.0, 60.0, 12.0));
        let task = add(Layer::Business, ShapeKind::Task, "Take order", (4.0, 14.0, 16.0, 5.0));
        let mut refer = |from: Ref, to: Ref| layers[at(from.layer)].element_mut(from.id).unwrap().refs.push(to);
        refer(db, entity);
        refer(ot, db);
        refer(orders, ot);
        refer(process, orders);
        refer(task, billing);
        layers[at(Layer::Application)].connect(RelationKind::Request, billing.id, payments.id).unwrap();
        let ws = Workspace { tabs: vec![Tab { name: "commerce".into(), layers, layer: 0, block: Default::default(), review: Default::default() }], ..Workspace::default() };
        crate::persistence::save(&ws, path).unwrap();
    }

    /// A summary with the model's shapes of these names on it, in this order.
    pub(crate) fn summary_of(reg: &Registry, names: &[&str]) -> Document {
        let mut doc = Document::on(View::Summary);
        for (n, name) in names.iter().enumerate() {
            let entry = reg.entries.values().find(|e| e.name == *name && !matches!(e.key.kind, ShapeKind::Entity | ShapeKind::ObjectType)).unwrap_or_else(|| panic!("the model has no {name}"));
            let id = Registry::place(&mut doc, entry);
            doc.element_mut(id).unwrap().x = n as f64 * 30.0;
        }
        doc
    }

    /// The lines read aloud: `Order to cash —realizes→ Commerce`.
    fn read(doc: &Document, summed: &Summed) -> Vec<String> {
        let name = |id| doc.element(id).unwrap().display();
        summed.lines.iter().map(|l| format!("{} —{}→ {}", name(l.from), l.caption(), name(l.to))).collect()
    }

    #[test]
    fn a_box_stands_for_what_the_model_draws_in_it_and_the_lines_are_the_models() {
        let root = tmp("stands");
        commerce(&root.join("commerce.json"));
        let reg = crate::registry::build(&root);
        let model = Model::of(&reg, None);
        let doc = summary_of(&reg, &["Order to cash", "Commerce", "Orders DB", "Payments"]);
        let summed = model.lines(&doc);
        // The reference of a service is the system's; the request of another is; and what
        // the first uses, by the object type the summary leaves off, is derived. The
        // process is not joined to the database as well: the chain stops at the system.
        assert_eq!(read(&doc, &summed), ["Order to cash —realizes→ Commerce", "Commerce —uses→ Orders DB", "Commerce —requests→ Payments"]);
        let commerce = doc.elements.iter().find(|e| e.kind == ShapeKind::System).unwrap().id;
        assert_eq!(summed.tiles.get(&commerce), Some(&Tile { things: 2 }), "two services, and nothing else is in it");
        assert_eq!(summed.tiles.len(), 1, "only a box stands for anything");
        // Every verb is one the rules give of the two things behind it, never of the box.
        for part in summed.lines.iter().flat_map(|l| &l.parts) {
            for b in &part.behind {
                let kind = |token: &str| reg.by_token(token).unwrap().key.kind;
                match part.kind {
                    RelationKind::Refers => assert_eq!(ontology::refers(kind(&b.from), kind(&b.to)), Ok(part.verb)),
                    RelationKind::Derived => assert_eq!(ontology::says(kind(&b.from), kind(&b.to)).map(|s| (s.verb, s.derived)), Ok((part.verb, true))),
                    k => assert_eq!(k.verb(), part.verb),
                }
            }
        }
        assert!(summed.lines.iter().all(|l| l.from != l.to), "no line from a shape to itself");
        assert!(ontology::refers(ShapeKind::System, ShapeKind::Database).is_err(), "and a system still refers to nothing");
    }

    #[test]
    fn a_chain_runs_through_what_nothing_stands_for_and_stops_at_what_something_does() {
        let root = tmp("chain");
        commerce(&root.join("commerce.json"));
        let reg = crate::registry::build(&root);
        let model = Model::of(&reg, None);
        // With the system left off nothing stands for its services, and the process is
        // joined to the database by way of them.
        let doc = summary_of(&reg, &["Order to cash", "Orders DB"]);
        assert_eq!(read(&doc, &model.lines(&doc)), ["Order to cash —is supported by→ Orders DB"]);
        // A service placed beside its system is itself, and the system is the rest.
        let doc = summary_of(&reg, &["Order to cash", "Commerce", "Orders service", "Orders DB", "Payments"]);
        let summed = model.lines(&doc);
        assert_eq!(read(&doc, &summed), ["Order to cash —realizes→ Orders service", "Commerce —requests→ Payments", "Orders service —uses→ Orders DB"]);
        assert_eq!(summed.tiles.values().map(|t| t.things).collect::<Vec<_>>(), [1]);
        // A lane is not a name for its tasks, so nothing stands for the task in it.
        let doc = summary_of(&reg, &["Clerk", "Commerce"]);
        assert!(model.lines(&doc).lines.is_empty(), "{:?}", read(&doc, &model.lines(&doc)));
        assert!(ontology::sums_up(ShapeKind::Role).is_err());
    }

    #[test]
    fn a_summary_is_drawn_with_its_lines_and_keeps_none() {
        let root = tmp("drawn");
        commerce(&root.join("commerce.json"));
        let reg = crate::registry::build(&root);
        let doc = summary_of(&reg, &["Order to cash", "Commerce", "Orders DB"]);
        let summed = Model::of(&reg, None).lines(&doc);
        let drawn = summed.drawn(&doc);
        assert!(doc.relations.is_empty(), "the summary's own document has no line");
        let said: Vec<(String, String, Option<String>)> = drawn.relations.iter().map(|r| (drawn.element(r.from).unwrap().label.clone(), drawn.element(r.to).unwrap().label.clone(), drawn.caption(r, crate::model::Node::Centre))).collect();
        assert_eq!(said, [("Order to cash".to_string(), "Commerce · 2".to_string(), Some("realizes".to_string())), ("Commerce · 2".to_string(), "Orders DB".to_string(), Some("uses".to_string()))]);
        assert_eq!(drawn.relations.iter().map(|r| r.kind).collect::<Vec<_>>(), [RelationKind::Refers, RelationKind::Derived]);
        // The same model, the same lines, the same digest — and another when a line goes.
        assert_eq!(summed.digest(), Model::of(&crate::registry::build(&root), None).lines(&doc).digest());
        let fewer = summary_of(&reg, &["Order to cash", "Commerce"]);
        assert_ne!(summed.digest(), Model::of(&reg, None).lines(&fewer).digest());
    }

    #[test]
    fn what_only_a_proposal_draws_is_marked_experimental() {
        let root = tmp("proposed");
        commerce(&root.join("commerce.json"));
        crate::workbench::set_experimental(&root.join("commerce.json"), true).unwrap();
        let reg = crate::registry::build(&root);
        assert!(reg.experimental.contains(&root.join("commerce.json")));
        let doc = summary_of(&reg, &["Order to cash", "Commerce", "Orders DB"]);
        let summed = Model::of(&reg, None).lines(&doc);
        assert_eq!(summed.proposed.len(), 3, "the process, the system and the database");
        assert_eq!(read(&doc, &summed), ["Order to cash —realizes (experimental)→ Commerce", "Commerce —uses (experimental)→ Orders DB"]);
        let drawn = summed.drawn(&doc);
        assert!(drawn.elements.iter().all(|e| e.status == Status::Experimental));
        // The mark off, it is the model's like anything else.
        crate::workbench::set_experimental(&root.join("commerce.json"), false).unwrap();
        let reg = crate::registry::build(&root);
        let summed = Model::of(&reg, None).lines(&doc);
        assert!(summed.proposed.is_empty() && summed.lines.iter().all(|l| !l.caption().contains("experimental")));
    }

    #[test]
    fn every_box_stands_for_its_contents_or_says_why_not() {
        for kind in ShapeKind::ALL {
            match ontology::sums_up(kind) {
                Ok(()) => assert!(kind.is_composite() && !kind.is_sketch(), "{} is no box of a layer", kind.name()),
                Err(why) => assert!(why.len() > 40 && why.contains(" — "), "{}: a reason says what to place instead: {why}", kind.name()),
            }
        }
    }

    /// `SUMMARY=<workbench>:<file> cargo test eyeball_a_summary -- --ignored --nocapture`:
    /// the lines a summary of that workbench is drawn with, and its boxes, in words.
    #[test]
    #[ignore]
    fn eyeball_a_summary() {
        let Ok(named) = std::env::var("SUMMARY") else { return };
        let (root, file) = named.split_once(':').expect("<workbench>:<file>");
        let reg = crate::registry::build(Path::new(root));
        let ws = crate::persistence::load(&Path::new(root).join(file)).unwrap();
        let doc = &ws.tabs[0].layers[0];
        let summed = Model::of(&reg, None).lines(doc);
        for line in read(doc, &summed) {
            println!("{line}");
        }
        for e in &summed.drawn(doc).elements {
            println!("  [{}] {}{}", e.kind.slug(), e.label, if e.status == Status::Experimental { "  ~ experimental" } else { "" });
        }
        for (id, why) in summed.idle(doc) {
            println!("  idle: {} — {why}", doc.element(id).unwrap().label);
        }
    }
}
