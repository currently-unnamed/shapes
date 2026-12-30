//! The ontology view's documentation: the diagram as a Markdown reference and as a plain
//! definition — and the checks a layer has to pass beyond its lines: a schema's, an
//! entity-relationship diagram's, and the fact a line is not finished without.
//!
//! The pictures show the ontology; this is what a team's wiki page about it says, generated
//! from the diagram so it cannot drift from the picture. Every name is Foundry's own, and the
//! definition's keys are the SDK's — `apiName`, `primaryKey` — so a script reads it straight.

use super::{RelationKind, ShapeKind};
use crate::model::{Document, Element, Referred, Relation, Status};
use serde_json::{json, Map, Value};
use std::fmt::Write as _;

/// Foundry's words for a link's cardinality, read off the ends the way an ER diagram does.
fn cardinality(r: &Relation) -> (&'static str, &'static str) {
    use super::End;
    let side = |e: End| if e.is_many() { "many" } else { "one" };
    let n = r.notation();
    (side(n.tail), side(n.head))
}

fn api(e: &Element) -> String {
    e.api_name.clone().unwrap_or_else(|| {
        let mut out = String::new();
        for (i, w) in e.label.split_whitespace().enumerate() {
            let mut cs = w.chars();
            if let Some(c) = cs.next() {
                if i == 0 { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) }
                out.push_str(cs.as_str());
            }
        }
        out
    })
}

fn of_kind(doc: &Document, k: ShapeKind) -> Vec<&Element> {
    doc.elements_in_order().into_iter().filter(|e| e.kind == k).collect()
}

fn relations_of(doc: &Document, id: u32, kind: RelationKind) -> Vec<&Relation> {
    doc.relations.iter().filter(|r| r.kind == kind && (r.from == id || r.to == id)).collect()
}

/// A shape as a finding names it: its name — and, where another shape of the diagram has
/// that name too, the box it is drawn in after it. An environment's network is named as
/// the next environment's is, and a finding that said `svpc-spoke` of three shapes said
/// which of them to nobody.
fn name(doc: &Document, id: u32) -> String {
    let Some(e) = doc.element(id) else { return "?".into() };
    let who = e.display();
    if !doc.elements.iter().any(|o| o.id != e.id && o.display() == who) {
        return who;
    }
    let holds = |b: &&Element| b.id != e.id && b.kind.is_composite() && b.x <= e.x && b.y <= e.y && b.right() >= e.right() && b.bottom() >= e.bottom();
    match doc.elements.iter().filter(holds).min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))) {
        Some(b) => format!("{who} in {}", b.display()),
        None => who,
    }
}

/// The entities that back an object type: what it refers to on the data layer, by name.
/// A reference the rules refuse, or whose target is gone, backs nothing.
fn backing(e: &Element, referred: &[Referred]) -> Vec<String> {
    referred
        .iter()
        .filter(|r| r.from == e.id && r.to.layer == super::Layer::Data && r.says.is_ok())
        .filter_map(|r| r.name.clone())
        .collect()
}

/// The reference, as a wiki page: object types first, then interfaces, actions, and the
/// value types and shared properties last. `referred` is what the diagram's shapes refer to
/// on the tab's other layers — the page says what backs each object type.
pub fn markdown(doc: &Document, referred: &[Referred]) -> String {
    let mut out = String::new();
    let title = doc.metadata.title.clone().unwrap_or_else(|| "Ontology".into());
    let _ = writeln!(out, "# {title}\n");
    let status = |s: Status| if s == Status::Active { String::new() } else { format!(" *({})*", s.name()) };

    let objects = of_kind(doc, ShapeKind::ObjectType);
    if !objects.is_empty() {
        let _ = writeln!(out, "## Object types\n");
    }
    for e in &objects {
        let _ = writeln!(out, "### {}{}\n", e.display(), status(e.status));
        let _ = writeln!(out, "- API name: `{}`", api(e));
        if let Some(p) = &e.plural {
            let _ = writeln!(out, "- Plural: {p}");
        }
        if let Some(pk) = e.properties.iter().find(|p| p.primary_key) {
            let _ = writeln!(out, "- Primary key: `{}`", pk.name);
        }
        if let Some(t) = e.properties.iter().find(|p| p.title) {
            let _ = writeln!(out, "- Title: `{}`", t.name);
        }
        let backed = backing(e, referred);
        if !backed.is_empty() {
            let _ = writeln!(out, "- Backed by: {}", backed.join(", "));
        }
        let groups: Vec<String> = doc.elements.iter().filter(|g| g.kind == ShapeKind::ObjectTypeGroup && doc.members(g.id).contains(&e.id)).map(|g| g.display()).collect();
        if !groups.is_empty() {
            let _ = writeln!(out, "- Groups: {}", groups.join(", "));
        }
        out.push('\n');
        if !e.properties.is_empty() {
            let _ = writeln!(out, "| property | type | key | title | shared | value type |");
            let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
            for p in &e.properties {
                let ty = format!("{}{}", p.base_type.name(), if p.array { "[]" } else { "" });
                let _ = writeln!(out, "| `{}` | {} | {} | {} | {} | {} |", p.name, ty, if p.primary_key { "⚿" } else { "" }, if p.title { "✎" } else { "" }, if p.shared { "✱" } else { "" }, p.value_type.clone().unwrap_or_default());
            }
            out.push('\n');
        }
        let links = relations_of(doc, e.id, RelationKind::LinkType);
        if !links.is_empty() {
            let _ = writeln!(out, "Link types:\n");
            for r in links {
                let (tail, head) = cardinality(r);
                let (other, here_card, there_card, side_api) = if r.from == e.id { (r.to, tail, head, r.head_label.clone()) } else { (r.from, head, tail, r.tail_label.clone()) };
                let _ = writeln!(out, "- **{}** — {} {} to {} {}{}", r.label.clone().unwrap_or_else(|| name(doc, other)), here_card, e.display(), there_card, name(doc, other), side_api.map(|a| format!(" (`{a}`)")).unwrap_or_default());
            }
            out.push('\n');
        }
        let ifaces: Vec<String> = relations_of(doc, e.id, RelationKind::Implements).iter().filter(|r| r.from == e.id).map(|r| name(doc, r.to)).collect();
        if !ifaces.is_empty() {
            let _ = writeln!(out, "Implements: {}\n", ifaces.join(", "));
        }
        let mut verbs: Vec<String> = Vec::new();
        for r in doc.relations.iter().filter(|r| r.to == e.id && matches!(r.kind, RelationKind::Creates | RelationKind::Modifies | RelationKind::Deletes | RelationKind::Links | RelationKind::Unlinks)) {
            verbs.push(format!("{} {}", name(doc, r.from), r.kind.verb()));
        }
        if !verbs.is_empty() {
            let _ = writeln!(out, "Actions: {}\n", verbs.join("; "));
        }
    }

    let ifaces = of_kind(doc, ShapeKind::Interface);
    if !ifaces.is_empty() {
        let _ = writeln!(out, "## Interfaces\n");
    }
    for e in &ifaces {
        let _ = writeln!(out, "### {}{}\n", e.display(), status(e.status));
        let _ = writeln!(out, "- API name: `{}`", api(e));
        let parents: Vec<String> = relations_of(doc, e.id, RelationKind::Extends).iter().filter(|r| r.from == e.id).map(|r| name(doc, r.to)).collect();
        if !parents.is_empty() {
            let _ = writeln!(out, "- Extends: {}", parents.join(", "));
        }
        let impls: Vec<String> = relations_of(doc, e.id, RelationKind::Implements).iter().filter(|r| r.to == e.id).map(|r| name(doc, r.from)).collect();
        if !impls.is_empty() {
            let _ = writeln!(out, "- Implemented by: {}", impls.join(", "));
        }
        out.push('\n');
        if !e.properties.is_empty() {
            let _ = writeln!(out, "| property | type | shared | value type |");
            let _ = writeln!(out, "| --- | --- | --- | --- |");
            for p in &e.properties {
                let _ = writeln!(out, "| `{}` | {}{} | {} | {} |", p.name, p.base_type.name(), if p.array { "[]" } else { "" }, if p.shared { "✱" } else { "" }, p.value_type.clone().unwrap_or_default());
            }
            out.push('\n');
        }
    }

    let actions = of_kind(doc, ShapeKind::ActionType);
    if !actions.is_empty() {
        let _ = writeln!(out, "## Action types\n");
    }
    for e in &actions {
        let _ = writeln!(out, "### {}{}\n", e.display(), status(e.status));
        let _ = writeln!(out, "- API name: `{}`", api(e));
        out.push('\n');
        if !e.properties.is_empty() {
            let _ = writeln!(out, "| parameter | type | required |");
            let _ = writeln!(out, "| --- | --- | --- |");
            for p in &e.properties {
                let _ = writeln!(out, "| `{}` | {}{} | {} |", p.name, p.base_type.name(), if p.array { "[]" } else { "" }, if p.required { "yes" } else { "" });
            }
            out.push('\n');
        }
        let rules: Vec<String> = doc.relations.iter().filter(|r| r.from == e.id && r.kind.layer() == Some(super::Layer::Ontology)).map(|r| format!("{} {}", r.kind.verb(), name(doc, r.to))).collect();
        if !rules.is_empty() {
            let _ = writeln!(out, "Rules: {}\n", rules.join("; "));
        }
    }

    for (kind, heading) in [(ShapeKind::ValueType, "Value types"), (ShapeKind::SharedProperty, "Shared properties"), (ShapeKind::Function, "Functions")] {
        let es = of_kind(doc, kind);
        if es.is_empty() {
            continue;
        }
        let _ = writeln!(out, "## {heading}\n");
        for e in es {
            let _ = writeln!(out, "- **{}**{}", e.display(), status(e.status));
        }
        out.push('\n');
    }
    out
}

/// The diagram as a plain definition, in the SDK's casing.
pub fn definition(doc: &Document, referred: &[Referred]) -> Value {
    let mut top = Map::new();
    top.insert("title".into(), json!(doc.metadata.title));
    let props = |e: &Element| -> Value {
        e.properties
            .iter()
            .map(|p| {
                let mut m = Map::new();
                m.insert("displayName".into(), json!(p.name));
                m.insert("apiName".into(), json!(p.api_name.clone().unwrap_or_else(|| p.name.clone())));
                m.insert("baseType".into(), json!(p.base_type.name()));
                if p.array {
                    m.insert("array".into(), json!(true));
                }
                if p.primary_key {
                    m.insert("primaryKey".into(), json!(true));
                }
                if p.title {
                    m.insert("title".into(), json!(true));
                }
                if p.shared {
                    m.insert("shared".into(), json!(true));
                }
                if p.required {
                    m.insert("required".into(), json!(true));
                }
                if let Some(v) = &p.value_type {
                    m.insert("valueType".into(), json!(v));
                }
                if p.status != Status::Active {
                    m.insert("status".into(), json!(p.status.name()));
                }
                Value::Object(m)
            })
            .collect()
    };
    let head = |e: &Element| -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("displayName".into(), json!(e.label));
        m.insert("apiName".into(), json!(api(e)));
        if let Some(p) = &e.plural {
            m.insert("pluralDisplayName".into(), json!(p));
        }
        m.insert("status".into(), json!(e.status.name()));
        m.insert("visibility".into(), json!(e.visibility.name()));
        m
    };
    top.insert(
        "objectTypes".into(),
        of_kind(doc, ShapeKind::ObjectType)
            .into_iter()
            .map(|e| {
                let mut m = head(e);
                m.insert("primaryKey".into(), json!(e.properties.iter().find(|p| p.primary_key).map(|p| p.api_name.clone().unwrap_or_else(|| p.name.clone()))));
                m.insert("titleProperty".into(), json!(e.properties.iter().find(|p| p.title).map(|p| p.api_name.clone().unwrap_or_else(|| p.name.clone()))));
                m.insert("properties".into(), props(e));
                m.insert("implements".into(), relations_of(doc, e.id, RelationKind::Implements).iter().filter(|r| r.from == e.id).map(|r| json!(doc.element(r.to).map(api))).collect());
                m.insert("datasources".into(), backing(e, referred).into_iter().map(Value::from).collect());
                Value::Object(m)
            })
            .collect(),
    );
    top.insert(
        "linkTypes".into(),
        doc.relations
            .iter()
            .filter(|r| r.kind == RelationKind::LinkType)
            .map(|r| {
                let (tail, head) = cardinality(r);
                let mut m = Map::new();
                m.insert("displayName".into(), json!(r.label));
                m.insert("from".into(), json!({ "objectType": doc.element(r.from).map(api), "cardinality": tail, "apiName": r.tail_label }));
                m.insert("to".into(), json!({ "objectType": doc.element(r.to).map(api), "cardinality": head, "apiName": r.head_label }));
                Value::Object(m)
            })
            .collect(),
    );
    top.insert(
        "interfaces".into(),
        of_kind(doc, ShapeKind::Interface)
            .into_iter()
            .map(|e| {
                let mut m = head(e);
                m.insert("properties".into(), props(e));
                m.insert("extends".into(), relations_of(doc, e.id, RelationKind::Extends).iter().filter(|r| r.from == e.id).map(|r| json!(doc.element(r.to).map(api))).collect());
                Value::Object(m)
            })
            .collect(),
    );
    top.insert(
        "actionTypes".into(),
        of_kind(doc, ShapeKind::ActionType)
            .into_iter()
            .map(|e| {
                let mut m = head(e);
                m.insert("parameters".into(), props(e));
                m.insert(
                    "rules".into(),
                    doc.relations
                        .iter()
                        .filter(|r| r.from == e.id && r.kind.layer() == Some(super::Layer::Ontology))
                        .map(|r| json!({ "rule": r.kind.name(), "target": doc.element(r.to).map(api) }))
                        .collect(),
                );
                Value::Object(m)
            })
            .collect(),
    );
    for (kind, key) in [(ShapeKind::ValueType, "valueTypes"), (ShapeKind::SharedProperty, "sharedProperties"), (ShapeKind::Function, "functions")] {
        top.insert(key.into(), of_kind(doc, kind).into_iter().map(|e| Value::Object(head(e))).collect());
    }
    Value::Object(top)
}

/// One thing `--check` can say of a diagram, by a name that does not change: what a
/// reader of `--check --json` sorts by, and what a workbench's catalogue of standards
/// points at when it says which check shows a principle holds (`standards::Entry.checks`).
/// The line is still the one home of the words; the name is beside it.
///
/// Until these had names a line said only which of six sorts of thing it was about, and
/// "every entity has a primary key" in a workbench's principles had nothing to point at
/// but the words of a message.
pub struct Check {
    pub name: &'static str,
    /// What holds where the check lists nothing, in a sentence.
    pub holds: &'static str,
}

macro_rules! checks {
    ($($id:ident: $name:literal, $holds:literal;)*) => {
        $(pub static $id: Check = Check { name: $name, holds: $holds };)*
        /// Every check, the grammar's first and then the schema's, in the order they are listed.
        pub static CHECKS: &[&Check] = &[$(&$id),*];
    };
}

checks! {
    LINE: "line", "Every line joins two kinds its layer's rules allow.";
    IN_VIEW: "in view", "Every shape is of a kind its diagram's layer has.";
    POSITION: "position", "Every shape drawn in a box is of a kind the box may hold.";
    REFERENCE: "reference", "Every reference points at a shape that is there, in a pair the rules name.";
    LISTED_VALUE: "listed value", "A fact chosen from a list has a value that is on the list.";
    ESSENTIAL: "essential fact", "Every shape says the fact its kind is not finished without.";
    ATTRIBUTES: "attributes", "Every entity has attributes, and every object type has properties.";
    PRIMARY_KEY: "primary key", "Every entity and every object type has a primary key.";
    ONE_KEY: "one primary key", "An object type has one primary key.";
    TITLE: "title", "Every object type has a title property, and it is a string.";
    IMPLEMENTED: "implemented", "Every interface is implemented by an object type.";
    ACTION_RULE: "action rule", "Every action type says what it creates, modifies, deletes, links, unlinks or calls.";
    LINK_NAMED: "link named", "Every link type has a name.";
    FOREIGN_KEY: "foreign key", "Every relationship has its foreign key in the child, and an identifying one has it in the child's key.";
    LINE_FACT: "line fact", "Every line says the fact its kind is not finished without.";
    ONE_RID: "one rid", "A rid names one thing: two shapes of a kind with one rid have one name.";
    OWN_API: "own api", "No external system is at the address and routes of an API the workbench has.";
    ONE_BOX: "one box", "No two diagrams of a workbench draw a thing in two boxes of one kind.";
    AS_RECORDED: "as recorded", "No diagram draws a thing differently from the workbench's registry.";
    STANDARD: "standard", "Every shape has what the workbench's catalogue of standards asks of its kind.";
}

/// What a diagram has to get right beyond which line may join which shape, each with the
/// fix in words. The rules (`allowed`) judge a line by its two ends; these judge what the
/// ends and the line *hold* — an object type's properties, an entity's keys, a link's
/// bandwidth. They follow the kinds, not the view, so they say nothing on a diagram that
/// has none of them.
#[cfg(test)]
pub fn check(doc: &Document) -> Vec<String> {
    check_in(doc, &super::Scheme::default())
}

/// The same, in a workbench that says its own lists.
pub fn check_in(doc: &Document, scheme: &super::Scheme) -> Vec<String> {
    checked_in(doc, scheme).into_iter().map(|(_, line)| line).collect()
}

/// The same, each with the check that said it ([`CHECKS`]).
pub fn checked_in(doc: &Document, scheme: &super::Scheme) -> Vec<(&'static Check, String)> {
    let mut out = Vec::new();
    for e in doc.elements_in_order() {
        let who = e.display();
        // A fact chosen from a list, with a value the list does not have: kept, and said.
        for fact in e.kind.facts() {
            if let Some(value) = e.facts.get(fact.key).filter(|v| !fact.takes_in(scheme, v)) {
                out.push((&LISTED_VALUE, format!("the {} of {who} is {value:?}, which is not on the list — c on it, then h / l on {}: {}", fact.key, fact.key, fact.choices_in(scheme).join(", "))));
            }
        }
        // The fact a shape of this kind is not finished without.
        if let Some(fact) = e.kind.essential().filter(|f| !e.facts.contains_key(f.key)) {
            out.push((&ESSENTIAL, format!("{who} has no {} — c on it: {}, like {}", fact.key, fact.what, fact.example)));
        }
        match e.kind {
            ShapeKind::Entity => {
                if e.properties.is_empty() {
                    out.push((&ATTRIBUTES, format!("{who} has no attributes — P adds them")));
                } else if !e.properties.iter().any(|p| p.primary_key) {
                    out.push((&PRIMARY_KEY, format!("{who} has no primary key — p on a row in the attribute browser")));
                }
            }
            ShapeKind::ObjectType => {
                let keys = e.properties.iter().filter(|p| p.primary_key).count();
                if e.properties.is_empty() {
                    out.push((&ATTRIBUTES, format!("{who} has no properties — P adds them")));
                } else if keys == 0 {
                    out.push((&PRIMARY_KEY, format!("{who} has no primary key — p on a row in the property browser")));
                } else if keys > 1 {
                    out.push((&ONE_KEY, format!("{who} has {keys} primary keys — one identifies an object")));
                }
                if e.properties.iter().any(|p| p.title && !matches!(p.base_type, crate::model::BaseType::String)) {
                    out.push((&TITLE, format!("{who}'s title is not a string — a title is what an object is shown by")));
                }
                if !e.properties.is_empty() && !e.properties.iter().any(|p| p.title) {
                    out.push((&TITLE, format!("{who} has no title property — l on a row")));
                }
            }
            ShapeKind::Interface => {
                if !doc.relations.iter().any(|r| r.kind == RelationKind::Implements && r.to == e.id) {
                    out.push((&IMPLEMENTED, format!("nothing implements {who} — draw implements from an object type to it")));
                }
            }
            ShapeKind::ActionType if !doc.relations.iter().any(|r| r.from == e.id && matches!(r.kind, RelationKind::Creates | RelationKind::Modifies | RelationKind::Deletes | RelationKind::Links | RelationKind::Unlinks | RelationKind::Calls)) => {
                out.push((&ACTION_RULE, format!("{who} has no rule — draw creates, modifies, deletes, links, unlinks or calls from it")));
            }
            _ => {}
        }
    }
    for r in &doc.relations {
        // Named at the centre, or — as Foundry names one, and as an import draws it — by the
        // API name at an end. An import gives a link no centre label: what the export says
        // of it in words is its description, on its sheet.
        let named = [&r.label, &r.tail_label, &r.head_label].into_iter().any(|l| l.as_deref().is_some_and(|l| !l.is_empty()));
        if r.kind == RelationKind::LinkType && !named {
            out.push((&LINK_NAMED, format!("the link type between {} and {} has no name — t on its centre node, or on an end for the API name there", name(doc, r.from), name(doc, r.to))));
        }
        // A relationship runs from the parent to the child, and the child is where it is
        // stored: as a foreign key — and, if the relationship is identifying, as part of
        // the child's own key. Said only once the child has attributes to mark; before
        // that, "no attributes" is the thing to fix.
        if matches!(r.kind, RelationKind::Identifying | RelationKind::NonIdentifying)
            && let Some(child) = doc.element(r.to).filter(|c| c.kind == ShapeKind::Entity && !c.properties.is_empty())
        {
            let (parent, child_name) = (name(doc, r.from), child.display());
            if !child.properties.iter().any(|p| p.foreign_key) {
                out.push((&FOREIGN_KEY, format!("{child_name} has no foreign key for its relationship with {parent} — f on the attribute that holds {parent}'s key")));
            } else if r.kind == RelationKind::Identifying && !child.properties.iter().any(|p| p.foreign_key && p.primary_key) {
                out.push((&FOREIGN_KEY, format!("{parent} identifies {child_name}, so {parent}'s key is part of {child_name}'s — p on the foreign key, or make the relationship non-identifying")));
            }
        }
        // The fact a line of this kind is not finished without.
        // The fact a line of this kind is not finished without — or the one that stands in
        // its place, where the line has none of the first to give.
        let stood_in = r.kind.in_its_place().filter(|f| r.facts.contains_key(f.key)).is_some();
        if let Some(fact) = r.kind.essential().filter(|f| !stood_in && !r.facts.contains_key(f.key)) {
            let or = r.kind.in_its_place().map(|o| format!("; one with no {} of its own says its {}, like peering", fact.key, o.key)).unwrap_or_default();
            out.push((&LINE_FACT, format!("the {} between {} and {} has no {} — c on it: {}, like {}{or}", r.kind.name(), name(doc, r.from), name(doc, r.to), fact.key, fact.what, fact.example)));
        }
    }
    // One rid on two shapes of a kind that are named differently: an address that is one
    // thing in its state and not in the workbench, where the registry would make one thing
    // of the two.
    let with_rid: Vec<&Element> = doc.elements_in_order().into_iter().filter(|e| e.rid.as_deref().is_some_and(|r| !r.is_empty())).collect();
    for (n, a) in with_rid.iter().enumerate() {
        if let Some(b) = with_rid[n + 1..].iter().find(|b| b.kind == a.kind && b.rid == a.rid && b.display() != a.display()) {
            out.push((&ONE_RID, format!("{} and {} have one rid, {:?} — a rid names one thing in the workbench: write the state or the module before the address", name(doc, a.id), name(doc, b.id), a.rid.as_deref().unwrap_or_default())));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BaseType, Property};
    use crate::ontology::View;

    fn sample() -> Document {
        let mut d = Document::default();
        d.metadata.view = View::Ontology;
        d.metadata.title = Some("Flights".into());
        let a = d.add(ShapeKind::ObjectType, "Airport", 0.0, 0.0);
        let f = d.add(ShapeKind::ObjectType, "Flight", 40.0, 0.0);
        let i = d.add(ShapeKind::Interface, "Place", 0.0, 20.0);
        let act = d.add(ShapeKind::ActionType, "Delay flight", 40.0, 20.0);
        let e = d.element_mut(a).unwrap();
        let mut code = Property::new("code");
        code.primary_key = true;
        let mut nm = Property::new("name");
        nm.title = true;
        nm.value_type = Some("Name".into());
        let mut loc = Property::new("location");
        loc.base_type = BaseType::Geopoint;
        e.properties = vec![code, nm, loc];
        e.api_name = Some("airport".into());
        let e = d.element_mut(act).unwrap();
        let mut minutes = Property::new("minutes");
        minutes.base_type = BaseType::Integer;
        minutes.required = true;
        e.properties = vec![minutes];
        let l = d.connect(RelationKind::LinkType, a, f).unwrap();
        let rel = d.relation_mut(l).unwrap();
        rel.label = Some("departures".into());
        rel.tail_label = Some("origin".into());
        rel.head_label = Some("departures".into());
        d.connect(RelationKind::Implements, a, i).unwrap();
        d.connect(RelationKind::Modifies, act, f).unwrap();
        d
    }

    #[test]
    fn the_markdown_reference_reads_like_a_wiki_page_in_foundry_s_words() {
        let d = sample();
        let airport = d.elements[0].id;
        // What backs it is on another layer: the page is told, since the diagram cannot know.
        let good = Referred { from: airport, to: crate::model::Ref { layer: crate::ontology::Layer::Data, id: 7 }, name: Some("airport_dim".into()), says: Ok("is backed by") };
        let gone = Referred { name: None, says: Err(crate::model::REFERENCE_GONE), ..good.clone() };
        let md = markdown(&d, &[good.clone(), gone]);
        assert!(md.starts_with("# Flights\n"));
        assert!(md.contains("## Object types\n\n### Airport\n\n- API name: `airport`\n- Primary key: `code`\n- Title: `name`\n- Backed by: airport_dim\n"), "{md}");
        assert!(!markdown(&d, &[]).contains("Backed by"), "and says nothing when nothing is referred to");
        assert_eq!(definition(&d, &[good])["objectTypes"][0]["datasources"][0], "airport_dim");
        assert!(md.contains("| `location` | geopoint |"));
        assert!(md.contains("- **departures** — one Airport to many Flight (`departures`)"), "{md}");
        assert!(md.contains("Implements: Place"));
        assert!(md.contains("Actions: Delay flight modifies"));
        assert!(md.contains("## Interfaces\n\n### Place\n\n- API name: `place`\n- Implemented by: Airport"));
        assert!(md.contains("## Action types\n\n### Delay flight\n\n- API name: `delayFlight`\n\n| parameter | type | required |\n| --- | --- | --- |\n| `minutes` | integer | yes |"), "{md}");
        assert!(md.contains("Rules: modifies Flight"));
    }

    #[test]
    fn the_definition_uses_the_sdk_s_casing() {
        let v = definition(&sample(), &[]);
        assert_eq!(v["objectTypes"][0]["apiName"], "airport");
        assert_eq!(v["objectTypes"][0]["primaryKey"], "code");
        assert_eq!(v["objectTypes"][0]["titleProperty"], "name");
        assert_eq!(v["objectTypes"][0]["properties"][2]["baseType"], "geopoint");
        assert_eq!(v["objectTypes"][0]["properties"][1]["valueType"], "Name");
        assert_eq!(v["objectTypes"][0]["implements"][0], "place");
        assert_eq!(v["linkTypes"][0]["from"]["cardinality"], "one");
        assert_eq!(v["linkTypes"][0]["to"]["cardinality"], "many");
        assert_eq!(v["linkTypes"][0]["to"]["apiName"], "departures");
        assert_eq!(v["actionTypes"][0]["parameters"][0]["required"], true);
        assert_eq!(v["actionTypes"][0]["rules"][0]["rule"], "modifies");
        assert_eq!(v["actionTypes"][0]["rules"][0]["target"], "flight");
    }

    #[test]
    fn the_checks_name_what_a_schema_is_missing_and_say_nothing_outside_the_view() {
        let mut d = sample();
        let warnings = check(&d);
        assert!(warnings.iter().any(|w| w.starts_with("Flight has no properties")), "{warnings:?}");
        assert!(!warnings.iter().any(|w| w.starts_with("Airport")), "{warnings:?}");
        assert!(!warnings.iter().any(|w| w.starts_with("nothing implements")), "Place is implemented");
        let f = d.elements.iter().find(|e| e.label == "Flight").unwrap().id;
        let e = d.element_mut(f).unwrap();
        let mut a = Property::new("a");
        a.primary_key = true;
        let mut b = Property::new("b");
        b.primary_key = true;
        b.title = true;
        b.base_type = BaseType::Integer;
        e.properties = vec![a, b];
        let warnings = check(&d);
        assert!(warnings.iter().any(|w| w.contains("2 primary keys")), "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("title is not a string")), "{warnings:?}");
        d.metadata.view = View::Data;
        assert!(!check(&d).is_empty(), "the checks follow the types, not the view");
        assert!(check(&Document::default()).is_empty(), "and say nothing without them");
    }

    #[test]
    fn an_entity_relationship_diagram_is_checked_for_its_keys() {
        let mut d = Document::on(View::Data);
        let order = d.add(ShapeKind::Entity, "order", 0.0, 0.0);
        let line = d.add(ShapeKind::Entity, "order_line", 40.0, 0.0);
        let rel = d.connect(RelationKind::Identifying, order, line).unwrap();
        let w = check(&d);
        assert_eq!(w, ["order has no attributes — P adds them", "order_line has no attributes — P adds them"], "first things first: {w:?}");
        let key = |name: &str| { let mut p = Property::new(name); p.primary_key = true; p };
        d.element_mut(order).unwrap().properties = vec![key("id")];
        d.element_mut(line).unwrap().properties = vec![Property::new("order_id"), Property::new("line_no")];
        let w = check(&d);
        assert!(w.iter().any(|m| m == "order_line has no primary key — p on a row in the attribute browser"), "{w:?}");
        assert!(w.iter().any(|m| m.starts_with("order_line has no foreign key for its relationship with order")), "{w:?}");
        // A foreign key that is not part of the key: fine for a non-identifying relationship,
        // a contradiction for an identifying one.
        let e = d.element_mut(line).unwrap();
        e.properties[0].foreign_key = true;
        e.properties[1].primary_key = true;
        let w = check(&d);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].starts_with("order identifies order_line") && w[0].contains("non-identifying"), "{w:?}");
        d.relation_mut(rel).unwrap().kind = RelationKind::NonIdentifying;
        assert!(check(&d).is_empty(), "the dashed line says exactly what the keys say");
        d.relation_mut(rel).unwrap().kind = RelationKind::Identifying;
        d.element_mut(line).unwrap().properties[0].primary_key = true;
        assert!(check(&d).is_empty(), "and so does the solid one, once the key agrees");
    }

    #[test]
    fn a_managed_service_is_not_finished_without_its_type_and_a_box_writes_what_is_set_on_it() {
        let mut d = Document::on(View::Infrastructure);
        let vault = d.add(ShapeKind::ManagedService, "kv-platform", 0.0, 0.0);
        let w = check(&d);
        assert!(w.len() == 1 && w[0].contains("kv-platform has no type") && w[0].contains("key vault"), "{w:?}");
        d.element_mut(vault).unwrap().facts.insert("type".into(), "key vault".into());
        assert!(check(&d).is_empty());
        assert_eq!(d.element(vault).unwrap().tag_word(), "key vault");
        let sub = d.add(ShapeKind::Account, "connectivity", 0.0, 20.0);
        assert_eq!(d.element(sub).unwrap().under_name(), None);
        let e = d.element_mut(sub).unwrap();
        e.facts.insert("policies".into(), "allowed locations".into());
        e.facts.insert("logs to".into(), "alz-log-analytics".into());
        assert_eq!(e.under_name().as_deref(), Some("policies allowed locations · logs to alz-log-analytics"));
    }

    #[test]
    fn a_policy_in_a_project_in_an_account_governs_the_project_and_is_listed_without_its_type() {
        let mut d = Document::on(View::Infrastructure);
        let account = d.add(ShapeKind::Account, "prod", 0.0, 0.0);
        (d.element_mut(account).unwrap().w, d.element_mut(account).unwrap().h) = (80.0, 30.0);
        let project = d.add(ShapeKind::Project, "app", 4.0, 4.0);
        (d.element_mut(project).unwrap().w, d.element_mut(project).unwrap().h) = (60.0, 20.0);
        let rule = d.add(ShapeKind::Policy, "no public ip", 8.0, 8.0);
        let node = d.add(ShapeKind::Node, "vm", 34.0, 8.0);
        let of = |id| d.held().into_iter().filter(|h| h.thing == id).map(|h| (h.boundary, h.says)).collect::<Vec<_>>();
        assert_eq!(of(rule), [(project, Ok("governs"))], "set on the project, and not on the account around it");
        assert_eq!(of(node).len(), 2, "a node is provisioned in both");
        let w = check(&d);
        assert!(w.len() == 1 && w[0].contains("no public ip has no type") && w[0].contains("role assignment"), "{w:?}");
    }

    #[test]
    fn a_link_with_no_bandwidth_of_its_own_is_finished_by_its_medium() {
        let mut d = Document::on(View::Infrastructure);
        let a = d.add(ShapeKind::Network, "hub", 0.0, 0.0);
        let b = d.add(ShapeKind::Network, "spoke", 60.0, 0.0);
        let link = d.connect(RelationKind::NetworkLink, a, b).unwrap();
        let w = check(&d);
        assert!(w.len() == 1 && w[0].contains("has no bandwidth") && w[0].contains("says its medium"), "{w:?}");
        d.relation_mut(link).unwrap().set_fact("medium", "peering");
        assert!(check(&d).is_empty(), "a peering says what it is: {:?}", check(&d));
    }

    #[test]
    fn two_shapes_of_one_name_are_told_apart_by_their_boxes_and_one_rid_on_two_names_is_listed() {
        let mut d = Document::on(View::Infrastructure);
        let hub = d.add(ShapeKind::Gateway, "hub", 200.0, 0.0);
        let mut spokes = Vec::new();
        for (n, env) in ["development", "production"].into_iter().enumerate() {
            let project = d.add(ShapeKind::Project, env, 0.0, n as f64 * 40.0);
            (d.element_mut(project).unwrap().w, d.element_mut(project).unwrap().h) = (80.0, 30.0);
            let net = d.add(ShapeKind::Network, "svpc-spoke", 6.0, n as f64 * 40.0 + 6.0);
            (d.element_mut(net).unwrap().w, d.element_mut(net).unwrap().h) = (40.0, 12.0);
            d.connect(RelationKind::NetworkLink, net, hub).unwrap();
            spokes.push(net);
        }
        let w = check(&d);
        assert!(w.iter().any(|l| l.contains("between svpc-spoke in development and hub")) && w.iter().any(|l| l.contains("between svpc-spoke in production and hub")), "{w:?}");
        // The same address in two states is two things: named differently, they are listed.
        d.element_mut(spokes[0]).unwrap().rid = Some("module.shared_vpc".into());
        d.element_mut(spokes[1]).unwrap().rid = Some("module.shared_vpc".into());
        assert!(!check(&d).iter().any(|l| l.contains("one rid")), "one name and one rid is one thing drawn twice");
        d.element_mut(spokes[1]).unwrap().label = "svpc-spoke-p".into();
        let w = check(&d);
        assert!(w.iter().any(|l| l.contains("svpc-spoke and svpc-spoke-p have one rid") && l.contains("write the state or the module")), "{w:?}");
    }

    #[test]
    fn a_network_link_is_not_finished_without_its_bandwidth() {
        let mut d = Document::on(View::Infrastructure);
        let a = d.add(ShapeKind::Node, "web", 0.0, 0.0);
        let b = d.add(ShapeKind::Database, "db", 40.0, 0.0);
        let link = d.connect(RelationKind::NetworkLink, a, b).unwrap();
        let route = d.connect(RelationKind::Routes, a, b).unwrap();
        let w = check(&d);
        assert_eq!(w.len(), 1, "a route's protocol is welcome, not demanded: {w:?}");
        assert!(w[0].contains("network-link between web and db has no bandwidth") && w[0].contains("10 Gbps"), "{w:?}");
        d.relation_mut(link).unwrap().set_fact("bandwidth", "10 Gbps");
        assert!(check(&d).is_empty());
        // What a line carries is what it is called, until it is given a name.
        let r = d.relation_mut(route).unwrap();
        r.set_fact("port", "5432");
        r.set_fact("protocol", "TCP");
        assert_eq!(r.caption(crate::model::Node::Centre).as_deref(), Some("TCP 5432"), "in the kind's order, not the order they were set");
        assert_eq!(r.caption(crate::model::Node::Head), None);
        r.label = Some("replication".into());
        assert_eq!(r.caption(crate::model::Node::Centre).as_deref(), Some("replication"), "a label of its own wins");
        r.set_fact("port", " ");
        assert!(!r.facts.contains_key("port"), "blank takes a fact away");
    }
}
