//! Opening files saved before the five-layer model.
//!
//! Up to format 2 a diagram was drawn in an older vocabulary — business, application and
//! technology kinds joined by composition, realization, serving and the rest — on one canvas
//! where anything could be joined to anything. That vocabulary is gone, and its lines crossed
//! what are now layers, so there is no honest translation: a "component realizes service"
//! is not a request, and a "node serves component" is not a line at all any more.
//!
//! What can be kept is the *picture*. So an old diagram is rewritten, as JSON, before it is
//! read: each kind that no longer exists becomes the plain shape it was drawn as, and each
//! relation that no longer exists becomes a plain link wearing its old notation. Nothing
//! moves and nothing is lost to the eye; what is lost is the claim, and the diagram opens as
//! what it now is — a freeform sketch to model from. The one exception is a diagram that was
//! already only an ontology: its kinds are unchanged, and it opens on the ontology layer.
//!
//! This is the only place the old names are written down, and they are written as the
//! strings the files hold, not as kinds: there is nothing here for the rest of the app to
//! reach for by mistake.

use serde_json::{json, Value};

/// The last format drawn in the old vocabulary.
const LAST_OLD_FORMAT: u64 = 2;

/// An old kind's name in a file, and the plain shape it was drawn as.
const KINDS: &[(&str, &str)] = &[
    ("stakeholder", "ellipse"),
    ("driver", "ellipse"),
    ("assessment", "rounded_box"),
    ("goal", "rounded_box"),
    ("outcome", "rounded_box"),
    ("principle", "box"),
    ("requirement", "parallelogram"),
    ("constraint", "parallelogram"),
    ("resource", "box"),
    ("capability", "hexagon"),
    ("value_stream", "parallelogram"),
    ("course_of_action", "rounded_box"),
    ("business_actor", "ellipse"),
    ("business_role", "rounded_box"),
    ("business_interface", "rounded_box"),
    ("business_process", "rounded_box"),
    ("business_function", "rounded_box"),
    ("business_event", "diamond"),
    ("business_service", "rounded_box"),
    ("business_object", "box"),
    ("application_component", "box"),
    ("application_interface", "rounded_box"),
    ("application_function", "rounded_box"),
    ("application_process", "rounded_box"),
    ("application_event", "diamond"),
    ("application_service", "rounded_box"),
    ("data_object", "cylinder"),
    // The old node was a technology kind drawn as a rectangle, joined to components and
    // services by lines that now cross layers. It shares a name with the infrastructure
    // layer's node and not a meaning the old diagram's lines would survive.
    ("node", "box"),
    ("device", "box"),
    ("system_software", "box"),
    ("technology_interface", "rounded_box"),
    ("communication_network", "cloud"),
    ("technology_function", "rounded_box"),
    ("technology_process", "rounded_box"),
    ("technology_service", "rounded_box"),
    ("artifact", "box"),
    ("work_package", "rounded_box"),
    ("deliverable", "box"),
    ("implementation_event", "diamond"),
    ("plateau", "box"),
    ("gap", "parallelogram"),
    ("location", "grouping"),
    (DATASOURCE, "cylinder"),
];

/// The one old kind that was part of the ontology. What it said — where an object type's
/// objects come from — is now a reference to an entity on the data layer, so the shape
/// becomes a plain cylinder like the rest; but finding one does not make the diagram any
/// less an ontology.
const DATASOURCE: &str = "datasource";

/// An old relation's name in a file, and the look it had: line, tail, head.
const RELATIONS: &[(&str, &str, &str, &str)] = &[
    ("composition", "solid", "diamond", "none"),
    ("aggregation", "solid", "hollow_diamond", "none"),
    ("assignment", "solid", "dot", "arrow"),
    ("realization", "dashed", "none", "triangle"),
    ("serving", "solid", "none", "open"),
    ("access", "dotted", "none", "open"),
    ("influence", "dashed", "none", "open"),
    ("triggering", "solid", "none", "arrow"),
    ("flow", "dashed", "none", "arrow"),
    ("specialization", "solid", "none", "triangle"),
    ("backed_by", "solid", "none", "dot"),
    ("association", "solid", "none", "none"),
];

/// The ontology's kinds, which a format-2 file already wrote under the names they still have.
const ONTOLOGY: &[&str] = &["object_type", "interface", "action_type", "function", "shared_property", "value_type", "object_type_group"];

/// Rewrite a whole file — a workspace of tabs, or one bare diagram — in place. Returns how
/// many shapes and lines lost their old kind, so the app can say so.
pub fn upgrade(file: &mut Value) -> usize {
    match file.get_mut("tabs").and_then(Value::as_array_mut) {
        Some(tabs) => tabs.iter_mut().map(tab).sum(),
        None => diagram(file),
    }
}

/// Rewrite one tab. Until workspace format 4 a tab held one `diagram`; now it holds
/// `layers`. The old diagram is handed over as a tab of one, and `Tab::settled` gives it
/// the other four layers once it has been read — that is a question about what the diagram
/// is, and is better asked of a diagram than of JSON.
fn tab(t: &mut Value) -> usize {
    let Some(fields) = t.as_object_mut() else { return 0 };
    if let Some(mut old) = fields.remove("diagram") {
        let converted = diagram(&mut old);
        fields.insert("layers".into(), json!([old]));
        return converted;
    }
    fields.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten().map(diagram).sum()
}

/// Rewrite one diagram, if it is old enough to need it.
fn diagram(doc: &mut Value) -> usize {
    if doc.get("version").and_then(Value::as_u64).is_none_or(|v| v > LAST_OLD_FORMAT) {
        return 0;
    }
    let mut converted = 0;
    // Whether anything of the old architecture was on it — the datasource apart.
    let mut architecture = false;
    let mut ontology = false;
    for e in doc.get_mut("elements").and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(kind) = e.get("kind").and_then(Value::as_str) else { continue };
        if ONTOLOGY.contains(&kind) {
            ontology = true;
        }
        if let Some((old, shape)) = KINDS.iter().find(|(old, _)| *old == kind) {
            architecture |= *old != DATASOURCE;
            e["kind"] = json!(shape);
            converted += 1;
        }
    }
    for r in doc.get_mut("relations").and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(kind) = r.get("kind").and_then(Value::as_str) else { continue };
        if let Some((_, line, tail, head)) = RELATIONS.iter().find(|(old, ..)| *old == kind) {
            // A look of its own, if it somehow had one, wins: it is what was on screen.
            if r.get("style").is_none_or(Value::is_null) {
                r["style"] = json!({ "line": line, "tail": tail, "head": head });
            }
            r["kind"] = json!("link");
            converted += 1;
        }
    }
    // The old views are gone with the old layers. An ontology with nothing else on it is
    // still one; an empty diagram that was not a whiteboard starts as the architecture
    // does; everything else is now a sketch.
    let was = doc.get("metadata").and_then(|m| m.get("view")).and_then(Value::as_str).unwrap_or("free").to_string();
    let empty = doc.get("elements").and_then(Value::as_array).is_none_or(Vec::is_empty);
    let view = if ontology && !architecture {
        "ontology"
    } else if empty && was != "freeform" {
        "data"
    } else {
        "freeform"
    };
    match doc.get_mut("metadata").and_then(Value::as_object_mut) {
        Some(m) => {
            m.insert("view".into(), json!(view));
        }
        None => doc["metadata"] = json!({ "view": view }),
    }
    doc["version"] = json!(crate::model::CURRENT_VERSION);
    converted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;
    use crate::ontology::{End, LineStyle, RelationKind, ShapeKind, View};

    fn read(mut v: Value) -> (Document, usize) {
        let n = upgrade(&mut v);
        (serde_json::from_value(v).expect("an upgraded diagram reads"), n)
    }

    #[test]
    fn an_old_architecture_diagram_opens_as_a_sketch_of_the_same_picture() {
        let (doc, n) = read(json!({ "version": 2, "metadata": { "view": "layered" },
            "elements": [
                { "id": 0, "kind": "application_component", "label": "CRM", "x": 1.0, "y": 2.0, "w": 16.0, "h": 5.0 },
                { "id": 1, "kind": "application_service", "label": "Contacts", "x": 30.0, "y": 2.0, "w": 16.0, "h": 5.0 },
                { "id": 2, "kind": "node", "label": "db01", "x": 1.0, "y": 20.0, "w": 16.0, "h": 5.0 } ],
            "relations": [
                { "id": 0, "kind": "realization", "from": 0, "to": 1 },
                { "id": 1, "kind": "serving", "from": 2, "to": 0 } ] }));
        assert_eq!(n, 5, "three shapes and two lines lost their kind");
        assert_eq!(doc.metadata.view, View::Freeform);
        assert_eq!(doc.elements.iter().map(|e| e.kind).collect::<Vec<_>>(), [ShapeKind::Box, ShapeKind::RoundedBox, ShapeKind::Box]);
        assert_eq!((doc.elements[0].label.as_str(), doc.elements[0].x, doc.elements[0].w), ("CRM", 1.0, 16.0), "nothing moved");
        let r = &doc.relations[0];
        assert_eq!(r.kind, RelationKind::Link);
        let look = r.notation();
        assert_eq!((look.line, look.tail, look.head), (LineStyle::Dashed, End::None, End::Triangle), "a realization still looks like one");
        assert!(doc.lint().is_empty() && doc.out_of_view().is_empty(), "and as a sketch nothing about it is refused");
        assert_eq!(doc.version, crate::model::CURRENT_VERSION);
    }

    #[test]
    fn an_old_ontology_opens_on_the_ontology_layer_with_its_kinds_intact() {
        let (doc, n) = read(json!({ "version": 2, "metadata": { "view": "ontology" },
            "elements": [
                { "id": 0, "kind": "object_type", "label": "Airport", "x": 0.0, "y": 0.0, "w": 22.0, "h": 6.0 },
                { "id": 1, "kind": "object_type", "label": "Flight", "x": 40.0, "y": 0.0, "w": 22.0, "h": 6.0 },
                { "id": 2, "kind": "datasource", "label": "flights", "x": 80.0, "y": 0.0, "w": 14.0, "h": 5.0 } ],
            "relations": [
                { "id": 0, "kind": "link_type", "from": 0, "to": 1 },
                { "id": 1, "kind": "backed_by", "from": 1, "to": 2 } ] }));
        assert_eq!(n, 2, "the datasource and its line");
        assert_eq!(doc.metadata.view, View::Ontology);
        assert_eq!(doc.relations[0].kind, RelationKind::LinkType);
        assert_eq!(doc.elements[2].kind, ShapeKind::Cylinder);
        assert_eq!(doc.out_of_view(), vec![2], "the datasource is listed, to be turned into a reference");
        assert!(doc.lint().is_empty());
    }

    #[test]
    fn a_whiteboard_stays_one_and_an_empty_architecture_diagram_starts_on_the_first_layer() {
        let (doc, n) = read(json!({ "version": 2, "metadata": { "view": "freeform" },
            "elements": [ { "id": 0, "kind": "box", "x": 0.0, "y": 0.0, "w": 4.0, "h": 4.0 } ] }));
        assert_eq!((n, doc.metadata.view), (0, View::Freeform));
        let (doc, _) = read(json!({ "version": 2 }));
        assert_eq!(doc.metadata.view, View::Data);
        let (doc, _) = read(json!({ "version": 2, "metadata": { "view": "freeform" } }));
        assert_eq!(doc.metadata.view, View::Freeform);
    }

    #[test]
    fn a_workspace_is_upgraded_tab_by_tab_and_a_current_file_is_left_alone() {
        let mut ws = json!({ "version": 3, "tabs": [
            { "name": "old", "diagram": { "version": 2, "elements": [ { "id": 0, "kind": "goal", "x": 0.0, "y": 0.0, "w": 4.0, "h": 4.0 } ] } },
            { "name": "new", "layers": [ { "version": 3, "metadata": { "view": "freeform" }, "elements": [ { "id": 0, "kind": "box", "x": 0.0, "y": 0.0, "w": 4.0, "h": 4.0 } ] } ] } ] });
        let before = ws["tabs"][1].clone();
        assert_eq!(upgrade(&mut ws), 1);
        assert_eq!(ws["tabs"][0]["layers"][0]["elements"][0]["kind"], "rounded_box", "the one diagram becomes a tab of one");
        assert!(ws["tabs"][0].get("diagram").is_none());
        assert_eq!(ws["tabs"][1], before, "a tab in the current format is not touched");
    }

    #[test]
    fn every_old_name_lands_on_a_kind_that_still_exists() {
        // The table is strings, so nothing but this test would notice a typo in it.
        for (old, shape) in KINDS {
            let k: ShapeKind = serde_json::from_value(json!(shape)).unwrap_or_else(|_| panic!("{old} → {shape} is not a kind"));
            assert!(k.is_sketch(), "{old} becomes a plain shape");
        }
        for (old, line, tail, head) in RELATIONS {
            assert!(serde_json::from_value::<RelationKind>(json!(old)).is_err(), "{old} is still a relation: it needs no rewriting");
            serde_json::from_value::<LineStyle>(json!(line)).unwrap_or_else(|_| panic!("{old}: {line}"));
            serde_json::from_value::<End>(json!(tail)).unwrap_or_else(|_| panic!("{old}: {tail}"));
            serde_json::from_value::<End>(json!(head)).unwrap_or_else(|_| panic!("{old}: {head}"));
        }
        for name in ONTOLOGY {
            let k: ShapeKind = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(k.layer(), crate::ontology::Layer::Ontology, "{name}");
        }
    }
}
