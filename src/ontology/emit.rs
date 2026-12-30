//! The ontology, emitted — `shapes --ontology` — and a diagram, checked — `--check`.
//!
//! ## Why this is walked and not written
//!
//! A hand-written spec is a second copy of the truth, and a second copy of the truth is a lie
//! with a delay on it. Everything here is walked out of [`ShapeKind::ALL`],
//! [`RelationKind::ALL`] and [`allowed`](super::allowed) — the same tables the palette, the
//! picker and `:lint` read — so it cannot describe a kind that does not exist, cannot miss one
//! that does, and cannot state a rule the app would not enforce.
//!
//! ## Byte-stability is a feature
//!
//! The spec is meant to be the cached prefix of a prompt, and a prompt cache matches on exact
//! bytes: a key in a different order is a silent miss. So every object is a `serde_json::Map`,
//! which sorts its keys, and `preserve_order` must never be turned on. A test asserts both.

use super::{idiom, ShapeKind, Layer, RelationKind, View, RULES};
use crate::model::Document;
use serde_json::{json, Map, Value};

/// The fields of a shape in a saved diagram that say something of the thing it is — what
/// whoever writes a file from a description of a system has to fill in. Not its look: a
/// shape with none of that is drawn as its kind is. The names are the file's own, and a
/// test holds every one to what an `Element` is written as, so this cannot name a field
/// the file does not have; the words beside each are the only part written by hand.
pub const FILE_ELEMENT: &[(&str, &str)] = &[
    ("id", "a number of its own on its layer; a relation and a reference name it by this"),
    ("kind", "its kind, by the name given as file under elements"),
    ("label", "its name"),
    ("x", "its left edge, in cells; a shape wholly inside a box is in that box"),
    ("y", "its top edge, in cells"),
    ("w", "its width, in cells"),
    ("h", "its height, in cells"),
    ("facts", "what it carries: an object of the keys its kind lists under carries, each with a value as text"),
    ("tags", "its tags: an object of names, each with a value as text, or an empty text for a name alone"),
    ("rid", "what it is called where it was defined: an ARN, a resource ID, an address in the code that builds it, a Foundry RID. It names one thing in the whole workbench: where an address is one thing only within its state or its module, write that before it"),
    ("description", "what it is, in a sentence"),
    ("properties", "the rows of an entity, an object type, an interface or an action type: a list of attributes"),
    ("refs", "what it refers to on a layer beneath: a list, each with the layer's name and the id of the thing there"),
];

/// The same for a row of a shape that has rows: an entity's attribute.
pub const FILE_ATTRIBUTE: &[(&str, &str)] = &[
    ("name", "its name"),
    ("type", "its base type"),
    ("column_type", "an entity's attribute's type as the database has it: varchar(255)"),
    ("default", "what an entity's attribute holds when none is given"),
    ("primary_key", "true where it is the key, or part of it"),
    ("foreign_key", "true where it holds another entity's key"),
    ("unique", "true where no two rows share it"),
    ("required", "true where it may not be empty"),
    ("description", "what it is, in a sentence"),
];

/// And for a line.
pub const FILE_RELATION: &[(&str, &str)] = &[
    ("id", "a number of its own on its layer"),
    ("kind", "its kind, by the name given as file under relations"),
    ("from", "the id of the shape it starts at"),
    ("to", "the id of the shape it ends at"),
    ("label", "its name, where it has one"),
    ("facts", "what it carries: an object of the keys its kind lists under carries, each with a value as text"),
];

pub fn spec() -> Value {
    let mut top = Map::new();
    top.insert("format".into(), Value::from(1));
    top.insert(
        "layers".into(),
        Layer::ALL
            .iter()
            .map(|l| {
                let mut m = Map::new();
                m.insert("name".into(), json!(l.name()));
                m.insert("tagline".into(), json!(l.tagline()));
                m.insert("lines".into(), json!(l.lines()));
                Value::Object(m)
            })
            .collect(),
    );
    top.insert("elements".into(), ShapeKind::ALL.iter().map(|k| element(*k)).collect());
    top.insert("relations".into(), RelationKind::ALL.iter().map(|r| relation(*r)).collect());
    top.insert(
        "views".into(),
        View::ALL
            .iter()
            .map(|v| {
                let mut m = Map::new();
                m.insert("name".into(), json!(v.name()));
                m.insert("tagline".into(), json!(v.tagline()));
                m.insert("layers".into(), v.layers().iter().map(|l| json!(l.name())).collect());
                Value::Object(m)
            })
            .collect(),
    );
    // What may refer to what across layers, and what the reference says — the other half
    // of the grammar. A line joins two things on one layer; this is everything else.
    let mut references = Map::new();
    for s in ShapeKind::ALL {
        let mut targets = Map::new();
        for d in ShapeKind::ALL {
            if let Ok(verb) = super::refers(s, d) {
                targets.insert(d.slug().into(), json!(verb));
            }
        }
        if !targets.is_empty() {
            references.insert(s.slug().into(), Value::Object(targets));
        }
    }
    top.insert("references".into(), Value::Object(references));
    // What being drawn inside a box says, and what a box drawn partly over another says —
    // read off position, kept nowhere. Keyed by the box, then by what is in it.
    let (mut inside, mut across) = (Map::new(), Map::new());
    for b in ShapeKind::ALL {
        let (mut held, mut spanned) = (Map::new(), Map::new());
        for k in ShapeKind::ALL {
            if let Ok(verb) = super::holds(b, k) {
                held.insert(k.slug().into(), json!(verb));
            }
            if let Some(verb) = super::spans(k, b) {
                spanned.insert(k.slug().into(), json!(verb));
            }
        }
        if !held.is_empty() {
            inside.insert(b.slug().into(), Value::Object(held));
        }
        if !spanned.is_empty() {
            across.insert(b.slug().into(), Value::Object(spanned));
        }
    }
    let mut position = Map::new();
    position.insert("inside".into(), Value::Object(inside));
    position.insert("across".into(), Value::Object(across));
    top.insert("position".into(), Value::Object(position));
    top.insert("rules".into(), RULES.iter().map(|r| json!(r)).collect());
    // What a box on a summary stands for: the kinds that stand for what is drawn in
    // them, and for each other box the reason it does not (`ontology::sums_up`).
    let mut summary = Map::new();
    summary.insert("stands_for_its_contents".into(), ShapeKind::ALL.iter().filter(|k| k.is_composite() && super::sums_up(**k).is_ok()).map(|k| json!(k.slug())).collect());
    summary.insert("stands_for_nothing".into(), Value::Object(ShapeKind::ALL.iter().filter(|k| k.is_composite()).filter_map(|k| super::sums_up(*k).err().map(|why| (k.slug().to_string(), json!(why)))).collect()));
    top.insert("summary".into(), Value::Object(summary));
    // A thing drawn as one kind that is another kind the workbench has: which two, what
    // is compared, and what to draw instead. The one part of the grammar that is asked
    // of the workbench and not of the diagram, so whoever draws has to look first.
    top.insert(
        "same".into(),
        super::SAME
            .iter()
            .map(|s| {
                let mut m = Map::new();
                m.insert("drawn_as".into(), json!(s.drawn.slug()));
                m.insert("is".into(), json!(s.is.slug()));
                m.insert("compare".into(), json!(s.at));
                m.insert("line".into(), json!(s.asked_by.name()));
                m.insert("line_compare".into(), json!(s.route));
                m.insert("when".into(), json!(s.when));
                m.insert("then".into(), json!(format!("draw it as the {} the workbench has, by that shape's name and facts, and end the {} lines on it", s.is.slug(), s.asked_by.name())));
                m.insert("check".into(), json!("shapes --check <file> --workbench <folder> lists each one"));
                Value::Object(m)
            })
            .collect(),
    );
    // Where each thing the rules speak of is written in a saved diagram: the field's name
    // and what goes in it.
    let mut file = Map::new();
    for (of, fields) in [("element", FILE_ELEMENT), ("attribute", FILE_ATTRIBUTE), ("relation", FILE_RELATION)] {
        file.insert(of.into(), Value::Object(fields.iter().map(|(name, what)| (name.to_string(), json!(what))).collect()));
    }
    top.insert("file".into(), Value::Object(file));
    top.insert("review".into(), review());
    // Every check by its name: what --check --json says beside a line, and what a
    // workbench's catalogue of standards names.
    top.insert(
        "checks".into(),
        super::doc::CHECKS
            .iter()
            .map(|c| {
                let mut one = Map::new();
                one.insert("name".into(), json!(c.name));
                one.insert("holds".into(), json!(c.holds));
                Value::Object(one)
            })
            .collect(),
    );
    top.insert("standards".into(), standards());
    top.insert(
        "idioms".into(),
        idiom::IDIOMS
            .iter()
            .map(|i| {
                let mut m = Map::new();
                m.insert("name".into(), json!(i.name));
                m.insert("layer".into(), json!(i.view.name()));
                m.insert("layers".into(), i.layers().iter().map(|l| json!(l.name())).collect());
                m.insert(
                    "references".into(),
                    i.refs
                        .iter()
                        .map(|(f, t)| {
                            let mut r = Map::new();
                            r.insert("from".into(), json!(f));
                            r.insert("to".into(), json!(t));
                            Value::Object(r)
                        })
                        .collect(),
                );
                m.insert("tagline".into(), json!(i.tagline));
                m.insert("story".into(), json!(i.story));
                m.insert(
                    "elements".into(),
                    i.elements
                        .iter()
                        .map(|(a, k, l)| {
                            let mut e = Map::new();
                            e.insert("alias".into(), json!(a));
                            e.insert("kind".into(), json!(k.slug()));
                            e.insert("label".into(), json!(l));
                            Value::Object(e)
                        })
                        .collect(),
                );
                m.insert(
                    "relations".into(),
                    i.relations
                        .iter()
                        .map(|(k, f, t)| {
                            let mut r = Map::new();
                            r.insert("kind".into(), json!(k.name()));
                            r.insert("from".into(), json!(f));
                            r.insert("to".into(), json!(t));
                            Value::Object(r)
                        })
                        .collect(),
                );
                Value::Object(m)
            })
            .collect(),
    );
    Value::Object(top)
}

/// A tab's review, for whoever drafts one: where it is in the file and its fields, what
/// a finding weighs, what each decision asks of the findings, the steps of a draft, and
/// the rules `--check` holds it to. All of it read off `review` — the rules are the rows
/// the judge says, so a draft is told what it will be checked for and nothing else.
fn review() -> Value {
    use super::review::{decided, FILE_FINDING, FILE_RECOMMENDATION, FILE_REVIEW, RULES as HELD, STEPS};
    use crate::model::{Decision, Weight};
    let fields = |fields: &[(&str, &str)]| Value::Object(fields.iter().map(|(name, what)| (name.to_string(), json!(what))).collect());
    let mut file = Map::new();
    file.insert("review".into(), fields(FILE_REVIEW));
    file.insert("finding".into(), fields(FILE_FINDING));
    file.insert("recommendation".into(), fields(FILE_RECOMMENDATION));
    let mut m = Map::new();
    m.insert("in".into(), json!("a tab of the file, as its review: tabs[n].review"));
    m.insert("file".into(), Value::Object(file));
    m.insert("weights".into(), Value::Object(Weight::ALL.into_iter().filter(|w| *w != Weight::None).map(|w| (w.name().to_string(), json!(w.what()))).collect()));
    m.insert(
        "decisions".into(),
        Decision::ALL
            .into_iter()
            .map(|d| {
                let mut one = Map::new();
                one.insert("file".into(), serde_json::to_value(d).unwrap_or_default());
                one.insert("name".into(), json!(d.name()));
                one.insert("when".into(), json!(decided(d)));
                Value::Object(one)
            })
            .collect(),
    );
    m.insert("steps".into(), STEPS.iter().map(|s| json!(s)).collect());
    m.insert(
        "rules".into(),
        HELD.iter()
            .map(|r| {
                let mut one = Map::new();
                one.insert("name".into(), json!(r.name));
                one.insert("rule".into(), json!(r.holds));
                one.insert("listed_as".into(), json!(r.says));
                Value::Object(one)
            })
            .collect(),
    );
    m.insert("check".into(), json!("shapes --check <file> --workbench <folder> --json lists each rule a review does not hold to, with the scope review"));
    m.insert("portfolio".into(), portfolio_review());
    Value::Object(m)
}

/// A workbench's catalogue of principles and standards, for whoever writes one or drafts
/// against one: where it is kept and how a page is read. The entries are the
/// workbench's and are not here — this is one text for every workbench — and
/// `shapes --standards <folder>` prints them.
fn standards() -> Value {
    use crate::standards::{CONDITIONS, FORMS, LABELS, PAGES};
    let pairs = |rows: &[(&str, &str)]| Value::Object(rows.iter().map(|(name, what)| (name.to_string(), json!(what))).collect());
    let mut m = Map::new();
    m.insert("in".into(), json!(format!("the markdown pages of a workbench that its file {PAGES} names: one a line, by its path from the workbench's folder, with a prefix and = before it where two pages number their entries alike")));
    m.insert("entry".into(), json!("a heading whose first word is an id — capitals, digits and a full stop, as D2. — and the bullets under it that start with a bold label"));
    m.insert("labels".into(), pairs(LABELS));
    m.insert("requirements".into(), pairs(FORMS));
    m.insert("conditions".into(), pairs(CONDITIONS));
    m.insert("print".into(), json!("shapes --standards <folder> prints the workbench's entries, each with what it says and asks"));
    m.insert("check".into(), json!("shapes --check <file> --workbench <folder> --json lists each requirement a diagram does not meet as a finding of kind standard, and what is wrong with the catalogue itself under standards"));
    Value::Object(m)
}

/// A folder's review of its portfolio, for whoever drafts one: the file it is kept in and
/// its fields, what each decision asks, the steps of a draft and the rules. Read off
/// `review` as a tab's is; the weights are the tab's and are not said again.
fn portfolio_review() -> Value {
    use super::review::{decided_portfolio, FILE_PORTFOLIO_FINDING, FILE_PORTFOLIO_REVIEW, FILE_RECOMMENDATION, PORTFOLIO_RULES, PORTFOLIO_STEPS};
    use crate::model::Decision;
    let fields = |fields: &[(&str, &str)]| Value::Object(fields.iter().map(|(name, what)| (name.to_string(), json!(what))).collect());
    let mut file = Map::new();
    file.insert("review".into(), fields(FILE_PORTFOLIO_REVIEW));
    file.insert("finding".into(), fields(FILE_PORTFOLIO_FINDING));
    file.insert("recommendation".into(), fields(FILE_RECOMMENDATION));
    let mut m = Map::new();
    m.insert("of".into(), json!("every diagram under a folder, as one body of work: what shapes --check <folder> reads"));
    m.insert("in".into(), json!(format!("the file {} in the folder reviewed: the review's fields are the file's own", crate::workbench::REVIEW)));
    m.insert("file".into(), Value::Object(file));
    m.insert(
        "decisions".into(),
        Decision::ALL
            .into_iter()
            .map(|d| {
                let mut one = Map::new();
                one.insert("file".into(), serde_json::to_value(d).unwrap_or_default());
                one.insert("name".into(), json!(d.name()));
                one.insert("when".into(), json!(decided_portfolio(d)));
                Value::Object(one)
            })
            .collect(),
    );
    m.insert("steps".into(), PORTFOLIO_STEPS.iter().map(|s| json!(s)).collect());
    m.insert(
        "rules".into(),
        PORTFOLIO_RULES
            .iter()
            .map(|r| {
                let mut one = Map::new();
                one.insert("name".into(), json!(r.name));
                one.insert("rule".into(), json!(r.holds));
                one.insert("listed_as".into(), json!(r.says));
                Value::Object(one)
            })
            .collect(),
    );
    m.insert("check".into(), json!("shapes --check <folder> --json lists each rule a portfolio's review does not hold to, under portfolio_reviews, with the scope portfolio"));
    Value::Object(m)
}

fn element(k: ShapeKind) -> Value {
    let mut m = Map::new();
    m.insert("kind".into(), json!(k.slug()));
    // What a saved diagram writes for the kind — asked of the serializer, since it is
    // not always the name above: a file reads `micro_ui`, and `routes` for a route.
    m.insert("file".into(), json!(k));
    m.insert("name".into(), json!(k.name()));
    m.insert("layer".into(), json!(k.layer().name()));
    m.insert("category".into(), json!(k.category().name()));
    m.insert("shape".into(), json!(k.shape().name()));
    m.insert("tagline".into(), json!(k.tagline()));
    m.insert("summary".into(), json!(k.summary()));
    // What a shape of this kind carries beside its name — a database's engine, a node's
    // instance type — in the order the sheet lists it.
    // What a shape of this kind carries, and whether it is unfinished without one of them.
    m.insert(
        "carries".into(),
        k.facts()
            .iter()
            .map(|f| {
                let mut c = carried(f);
                if k.essential().is_some_and(|e| e.key == f.key) {
                    c.insert("essential".into(), json!(true));
                }
                Value::Object(c)
            })
            .collect(),
    );
    Value::Object(m)
}

/// A fact as the spec says it: its key, what it is, what one looks like, whether it is
/// written where the thing is drawn — along a line, in a shape's tag — and the list it is
/// chosen from, where it has one.
fn carried(f: &super::Fact) -> Map<String, Value> {
    let mut c = Map::new();
    c.insert("key".into(), json!(f.key));
    c.insert("what".into(), json!(f.what));
    c.insert("example".into(), json!(f.example));
    c.insert("on_line".into(), json!(f.on_line));
    if !f.choices.is_empty() {
        c.insert("choices".into(), json!(f.choices));
    }
    c
}

fn relation(r: RelationKind) -> Value {
    let mut m = Map::new();
    m.insert("kind".into(), json!(r.name()));
    m.insert("file".into(), json!(r));
    m.insert("verb".into(), json!(r.verb()));
    m.insert("family".into(), json!(r.family().name()));
    m.insert("tagline".into(), json!(r.tagline()));
    m.insert("summary".into(), json!(r.summary()));
    // What a line of this kind carries beside its ends — a bandwidth, a protocol — in the
    // order it is read aloud, and whether it is unfinished without one of them.
    m.insert(
        "carries".into(),
        r.facts()
            .iter()
            .map(|f| {
                // `on_line`: whether an unlabelled line is labelled by it; one that is not
                // is on the sheet only.
                let mut c = carried(f);
                c.insert("essential".into(), json!(r.essential().is_some_and(|e| e.key == f.key)));
                // The fact that finishes the line where it has no essential one to give.
                c.insert("in_its_place".into(), json!(r.in_its_place().is_some_and(|e| e.key == f.key)));
                Value::Object(c)
            })
            .collect(),
    );
    // Which sources may take this relation to which targets — the rules, tabulated. A model
    // reads this rather than the prose, and the prose is pinned to it by the tests.
    let mut allowed = Map::new();
    for s in ShapeKind::ALL {
        let targets: Vec<Value> = ShapeKind::ALL
            .iter()
            .filter(|d| super::allowed(r, s, **d).is_ok())
            .map(|d| json!(d.slug()))
            .collect();
        if !targets.is_empty() {
            allowed.insert(s.slug().into(), Value::Array(targets));
        }
    }
    m.insert("allowed".into(), Value::Object(allowed));
    Value::Object(m)
}

/// One thing `--check` lists of a diagram: what kind of thing it is about — a `relation`,
/// an `element`, a `position`, a `reference`, the `schema` — and the line that says it.
/// The line is the one home of the words; the kind is beside it so that a reader of
/// `--check --json` need not take the line apart to sort by it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub kind: &'static str,
    /// The check that said it, by its name (`doc::CHECKS`) — or, of a review's finding,
    /// the rule it does not hold to.
    pub check: &'static str,
    pub line: String,
}

/// A diagram's references, checked against the tab's other `layers`: one for each the
/// rules refuse or whose target is gone. Empty when they are all good.
pub fn reference_findings(doc: &Document, layers: &[&Document]) -> Vec<Finding> {
    let name = |id| doc.element(id).map(|e| e.display()).unwrap_or_else(|| "?".into());
    doc.referred(layers)
        .into_iter()
        .filter_map(|r| r.says.err().map(|why| Finding { kind: "reference", check: super::doc::REFERENCE.name, line: format!("reference: {} → {} ({}) — {why}", name(r.from), r.name.as_deref().unwrap_or("?"), r.to.layer.name()) }))
        .collect()
}

/// The same as `--check` prints it after the diagram's own report: a line each.
pub fn references(doc: &Document, layers: &[&Document]) -> String {
    reference_findings(doc, layers).into_iter().map(|f| f.line + "\n").collect()
}

/// Everything the rules refuse on a diagram: every refused relation, every element outside
/// the diagram's view, every shape in a box that cannot hold it, and what the schema's
/// checks say. Empty when there is nothing.
#[cfg(test)]
pub fn findings(doc: &Document) -> Vec<Finding> {
    findings_in(doc, &super::Scheme::default())
}

/// The same, in a workbench that says its own lists.
pub fn findings_in(doc: &Document, scheme: &super::Scheme) -> Vec<Finding> {
    let mut out = Vec::new();
    let name = |id| doc.element(id).map(|e| e.display()).unwrap_or_else(|| "?".into());
    for p in doc.lint() {
        if let Some(r) = doc.relation(p.relation) {
            out.push(Finding { kind: "relation", check: super::doc::LINE.name, line: format!("relation {}: {} {} {} — {}", r.id, name(r.from), r.kind.verb(), name(r.to), p.why) });
        }
    }
    for id in doc.out_of_view() {
        if let Some(e) = doc.element(id) {
            out.push(Finding { kind: "element", check: super::doc::IN_VIEW.name, line: format!("element {}: {} is {} — outside a {} view", e.id, e.display(), e.kind.name(), doc.metadata.view.name()) });
        }
    }
    for h in doc.held() {
        if let Err(why) = h.says {
            out.push(Finding { kind: "position", check: super::doc::POSITION.name, line: format!("position: {} in {} — {why}", name(h.thing), name(h.boundary)) });
        }
    }
    for (check, w) in super::doc::checked_in(doc, scheme) {
        out.push(Finding { kind: "schema", check: check.name, line: format!("{}: {w}", doc.metadata.view.name()) });
    }
    out
}

/// A diagram, checked — what `--check` prints: [`findings`], one per line, and a last line
/// saying so if there were none.
#[cfg(test)]
pub fn report(doc: &Document) -> String {
    report_in(doc, &super::Scheme::default())
}

/// The same, in a workbench that says its own lists.
pub fn report_in(doc: &Document, scheme: &super::Scheme) -> String {
    let mut out: String = findings_in(doc, scheme).into_iter().map(|f| f.line + "\n").collect();
    if out.is_empty() {
        out.push_str(&format!(
            "ok: {} elements, {} relations, nothing the rules refuse\n",
            doc.elements.len(),
            doc.relations.len()
        ));
    }
    out
}
