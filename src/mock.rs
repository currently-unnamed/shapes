//! A mock architecture: a made-up company's order-to-cash, on all five layers.
//!
//! `shapes --mock <file>` writes it, so that there is a whole model to open, to turn through
//! with `gl`, and above all to stand up as planes — `gV` in the app, `--render … --planes`
//! without it — without drawing one first. It is the stack idiom grown to the size where the
//! stack is worth looking at: several things on every layer, and references that fan out and
//! converge, so that "what rests on this database" has more than one answer.
//!
//! It is written as an [`Idiom`] and built the way one is stamped, so every line and every
//! reference in it goes through the rules, and a test holds that none is refused: a mock that
//! taught a wrong line would be worse than none. It is not *in* `IDIOMS` — an idiom is a
//! shape to stamp into a diagram you are drawing, and this is a diagram. Nothing in it is
//! anyone's: the names are a shop's, and no shop's in particular.
//!
//! `shapes --mock <file> order` writes the other one here: a single object type, the Order,
//! and only what it touches on each layer — the stack read as one story.
//!
//! `shapes --mock <file> source` writes the third: a source system being brought into
//! Foundry. It is the one with boxes — whose a thing is and who is given access to it is
//! said by what it is drawn inside — so its infrastructure is placed by hand
//! ([`place_foundry`]) where the other two are laid out.

use crate::model::{BaseType, Property, Tab, Workspace};
use crate::ontology::idiom::{self, Idiom};
use crate::ontology::{RelationKind::*, ShapeKind::*, View};

pub static MOCK: Idiom = Idiom {
    name: "order to cash",
    view: View::Business,
    tagline: "a shop's order-to-cash on all five layers",
    story: "An order is taken at a storefront, fulfilled from a warehouse and invoiced. The \
            business layer is that work; the application layer the software that supports it; \
            the ontology what the software speaks of; the data what backs it; the \
            infrastructure what all of it rests on.",
    elements: &[
        // data
        ("customer", Entity, "customer"),
        ("order", Entity, "order"),
        ("order_line", Entity, "order_line"),
        ("product", Entity, "product"),
        ("invoice", Entity, "invoice"),
        // infrastructure
        ("edge", Gateway, "edge gateway"),
        ("cluster", Node, "app cluster"),
        ("orders_db", Database, "orders-pg"),
        ("billing_db", Database, "billing-pg"),
        ("assets", Storage, "asset store"),
        // ontology
        ("Customer", ObjectType, "Customer"),
        ("Order", ObjectType, "Order"),
        ("Product", ObjectType, "Product"),
        ("Invoice", ObjectType, "Invoice"),
        ("place", ActionType, "Place order"),
        // application
        ("store", MicroUi, "Storefront"),
        ("api", Api, "Orders API"),
        ("orders", Service, "Orders service"),
        ("billing", Service, "Billing service"),
        // business
        ("received", Event, "Order received"),
        ("take", Task, "Take order"),
        ("fulfil", Task, "Fulfil order"),
        ("bill", Task, "Send invoice"),
    ],
    relations: &[
        (NonIdentifying, "customer", "order"),
        (Identifying, "order", "order_line"),
        (NonIdentifying, "product", "order_line"),
        (NonIdentifying, "order", "invoice"),
        (Routes, "edge", "cluster"),
        (Routes, "cluster", "orders_db"),
        (Routes, "cluster", "billing_db"),
        (LinkType, "Customer", "Order"),
        (LinkType, "Order", "Product"),
        (LinkType, "Order", "Invoice"),
        (Creates, "place", "Order"),
        (Request, "store", "api"),
        (Request, "api", "orders"),
        (Request, "orders", "billing"),
        (Trigger, "received", "take"),
        (Sequence, "take", "fulfil"),
        (Sequence, "fulfil", "bill"),
    ],
    refs: &[
        // The infrastructure stores the data.
        ("orders_db", "customer"),
        ("orders_db", "order"),
        ("orders_db", "order_line"),
        ("orders_db", "product"),
        ("billing_db", "invoice"),
        // The ontology is embodied by the infrastructure.
        ("Customer", "orders_db"),
        ("Order", "orders_db"),
        ("Product", "orders_db"),
        ("Invoice", "billing_db"),
        // The applications apply the ontology.
        ("store", "place"),
        ("api", "Order"),
        ("orders", "Order"),
        ("orders", "Customer"),
        ("billing", "Invoice"),
        // The business realizes the applications.
        ("take", "store"),
        ("fulfil", "api"),
        ("bill", "billing"),
    ],
};

/// One thing, followed through the stack: the Order.
///
/// The mock above is a company; this is a single object type and only what it touches, so
/// that the stack can be read as one story from the top down, a layer at a time: work
/// (business) realizes software (application), which applies the Order and the actions that
/// make and change it (ontology), which is constructed by a transform fed from one database
/// (infrastructure), which stores the raw tables while the transform outputs the dataset
/// (data). Everything else — that the Order is backed by that dataset and by no other, that
/// the service reads and writes it — follows from those four steps and is derived. Every thing here is the Order on its layer, or is joined to it by lines and
/// references.
pub static ORDER: Idiom = Idiom {
    name: "order",
    view: View::Ontology,
    tagline: "one object type — the Order — followed through all five layers",
    story: "An order as the business handles it, as the software applies it, as the ontology \
            defines it, as a transform constructs it from what the database keeps, and as the \
            data it is built from and backed by.",
    elements: &[
        // data: the raw tables, and the dataset the Order is backed by
        ("order_raw", Entity, "order_raw"),
        ("order_line_raw", Entity, "order_line_raw"),
        ("order", Entity, "order"),
        // infrastructure: where the raw data is kept, the transform that builds from it, and
        // what runs the software
        ("edge", Gateway, "edge gateway"),
        ("cluster", Node, "app cluster"),
        ("db", Database, "orders-pg"),
        ("build", Transform, "build orders"),
        // ontology: the Order itself, and what makes and changes it
        ("Order", ObjectType, "Order"),
        ("place", ActionType, "Place order"),
        ("cancel", ActionType, "Cancel order"),
        ("total", Function, "Order total"),
        // application: the software that speaks of it
        ("store", MicroUi, "Storefront"),
        ("api", Api, "Orders API"),
        ("orders", Service, "Orders service"),
        ("events", Topic, "order events"),
        // business: the work done about it
        ("received", Event, "Order received"),
        ("take", Task, "Take order"),
        ("fulfil", Task, "Fulfil order"),
    ],
    relations: &[
        (Identifying, "order_raw", "order_line_raw"),
        (Routes, "edge", "cluster"),
        (Routes, "cluster", "db"),
        (Input, "db", "build"),
        (Creates, "place", "Order"),
        (Modifies, "cancel", "Order"),
        (Calls, "place", "total"),
        (Request, "store", "api"),
        (Request, "api", "orders"),
        (Publishes, "orders", "events"),
        (Trigger, "received", "take"),
        (Sequence, "take", "fulfil"),
    ],
    refs: &[
        // The infrastructure stores the raw data, and the transform outputs the dataset.
        ("db", "order_raw"),
        ("db", "order_line_raw"),
        ("build", "order"),
        // The Order is constructed by the transform — and so backed by what it outputs.
        ("Order", "build"),
        // The software applies the Order and the actions on it.
        ("store", "Order"),
        ("store", "place"),
        ("api", "Order"),
        ("api", "cancel"),
        ("orders", "Order"),
        // The work realizes the software.
        ("take", "store"),
        ("fulfil", "api"),
    ],
};

/// A source system, and Foundry beside it: the path its data takes in.
///
/// What an enterprise architect is asked to draw when a system is being moved onto
/// Foundry. On the infrastructure layer the system that is there today — a server and its
/// database, in the account they are provisioned in — and Foundry: an enrollment, which is
/// an account, and in it an organization, a workspace and a project, each inside the one
/// before. In the project a data connection reads the source's database, a sync lands
/// what it reads as a raw dataset, and a transform builds from that the dataset the object
/// type is embodied by. What the project publishes is an artifact — a version of a
/// Marketplace product — and a deploys line installs it into the project that takes it;
/// the work of releasing it is a task on the business layer, which delivers it.
/// Everything up to that dataset is infrastructure — a dataset is a
/// dataset, and not the storage it sits in; what each dataset holds is on the data layer
/// beneath, and the ontology begins at the object type.
pub static FOUNDRY: Idiom = Idiom {
    name: "source to foundry",
    view: View::Infrastructure,
    tagline: "a source system and the path its data takes into Foundry, to the dataset an object type rests on",
    story: "A system that runs today, and Foundry beside it. A data connection reads the \
            source's database; a sync lands what it reads as a raw dataset; a transform builds \
            the clean dataset from it; and the Order, on the ontology layer, is embodied by \
            that dataset. The source is in its own account. Foundry is an enrollment — an \
            account — holding an organization, a workspace and a project, each inside the one \
            before, with the connection, the transforms and the datasets in the project.",
    elements: &[
        // data: the source's table, and what each of the two datasets holds
        ("orders_table", Entity, "orders"),
        ("orders_raw", Entity, "orders_raw"),
        ("order", Entity, "order"),
        // infrastructure: the source system — what runs it, and where its data is kept
        ("server", Node, "app server"),
        ("source_db", Database, "orders-db"),
        // …and Foundry: the connection in, the sync, the raw dataset, the transform and
        // the dataset that backs the ontology
        ("connection", DataConnection, "orders-db source"),
        ("sync", Transform, "sync orders"),
        ("raw", Dataset, "orders_raw"),
        ("clean", Transform, "clean orders"),
        ("backing", Dataset, "order"),
        // …what is published from it, and where that is installed
        ("product", Artifact, "Orders product v1"),
        // whose each of them is, and who is given access: every box is a thing of the
        // model too, placed round its own by `place_foundry`
        ("source_account", Account, "Source system account"),
        ("enrollment", Account, "Foundry enrollment"),
        ("org", Organization, "Retail organization"),
        ("space", Workspace, "Operations workspace"),
        ("project", Project, "Orders project"),
        ("partner", Project, "Partner project"),
        // ontology: what the dataset is, to whoever uses it
        ("Order", ObjectType, "Order"),
        ("place", ActionType, "Place order"),
        // application: the system as it is, and the API that reads the ontology
        ("legacy", Monolith, "Order system"),
        ("api", Api, "Orders API"),
        // business: the work that goes on through the move
        ("received", Event, "Order received"),
        ("take", Task, "Take order"),
        // …and the work of delivery, which is work like any other
        ("release", Task, "Release orders product"),
    ],
    relations: &[
        (Routes, "server", "source_db"),
        // The connection reads the source: a route it starts, to the database that answers.
        (Routes, "connection", "source_db"),
        // And the pipeline: in through the connection, landed, built, kept.
        (Input, "connection", "sync"),
        (Output, "sync", "raw"),
        (Input, "raw", "clean"),
        (Output, "clean", "backing"),
        // The product is installed into the project that takes it: a line into the box.
        (Deploys, "product", "partner"),
        (Creates, "place", "Order"),
        (Request, "api", "legacy"),
        (Trigger, "received", "take"),
    ],
    refs: &[
        // The same data, kept in three places on its way.
        ("source_db", "orders_table"),
        ("raw", "orders_raw"),
        ("backing", "order"),
        // The ontology rests on the last of them.
        ("Order", "backing"),
        // The system that is there today runs where it always did; the API reads the Order.
        ("legacy", "server"),
        ("api", "Order"),
        ("take", "api"),
        // Delivery is the business's: the task says what it makes.
        ("release", "product"),
    ],
};

/// The examples `--mock` can write, the first the one it writes when none is named.
pub static ALL: [&Idiom; 3] = [&MOCK, &ORDER, &FOUNDRY];

/// An example by name, or by the start of its name.
pub fn named(name: &str) -> Option<&'static Idiom> {
    let want = name.trim().to_ascii_lowercase();
    ALL.iter().copied().find(|i| i.name == want).or_else(|| ALL.iter().copied().find(|i| i.name.starts_with(&want)))
}

/// A row of a schema: its name, its type, and what it is — each letter a mark: `p` a
/// primary key, `f` a foreign key, `u` unique, `t` the title, `r` required, `a` an array.
type Row = (&'static str, BaseType, &'static str);

/// The schemas of an example's things, by the alias its table gives them: an entity's
/// attributes, an object type's properties, an action type's parameters. An idiom is shapes
/// and lines and has no rows; a model has, and one without them shows a schema marker under
/// every entity with nothing behind it. They are data: nothing of them is drawn in a shape.
fn schemas(example: &Idiom) -> &'static [(&'static str, &'static [Row])] {
    use BaseType::*;
    const ORDER_TABLE: &[Row] = &[("id", Long, "p"), ("customer_id", Long, "f"), ("placed_at", Timestamp, ""), ("status", String, "")];
    const ORDER_LINE_TABLE: &[Row] = &[("order_id", Long, "pf"), ("line_no", Integer, "p"), ("product_id", Long, "f"), ("quantity", Integer, "")];
    const ORDER_TYPE: &[Row] = &[("orderId", String, "p"), ("reference", String, "t"), ("placedAt", Timestamp, ""), ("status", String, ""), ("total", Decimal, "")];
    const PLACE: &[Row] = &[("customerId", String, "r"), ("lines", Struct, "ra")];
    match example.name {
        "source to foundry" => &[
            ("orders_table", ORDER_TABLE),
            ("orders_raw", ORDER_TABLE),
            ("order", &[("order_id", String, "p"), ("customer_id", Long, "f"), ("placed_at", Timestamp, ""), ("status", String, "")]),
            ("Order", ORDER_TYPE),
            ("place", PLACE),
        ],
        "order" => &[
            ("order_raw", ORDER_TABLE),
            ("order_line_raw", ORDER_LINE_TABLE),
            ("order", &[("order_id", String, "p"), ("reference", String, "u"), ("customer_id", Long, "f"), ("placed_at", Timestamp, ""), ("status", String, ""), ("total", Decimal, "")]),
            ("Order", ORDER_TYPE),
            ("place", PLACE),
            ("cancel", &[("orderId", String, "r"), ("reason", String, "")]),
        ],
        _ => &[
            ("customer", &[("id", Long, "p"), ("name", String, ""), ("email", String, "u")]),
            ("order", ORDER_TABLE),
            ("order_line", ORDER_LINE_TABLE),
            ("product", &[("id", Long, "p"), ("name", String, ""), ("price", Decimal, "")]),
            ("invoice", &[("id", Long, "p"), ("order_id", Long, "f"), ("total", Decimal, ""), ("issued_on", Date, "")]),
            ("Customer", &[("customerId", String, "p"), ("name", String, "t"), ("email", String, "")]),
            ("Order", ORDER_TYPE),
            ("Product", &[("productId", String, "p"), ("name", String, "t"), ("price", Decimal, "")]),
            ("Invoice", &[("invoiceId", String, "p"), ("number", String, "t"), ("total", Decimal, ""), ("issuedOn", Date, "")]),
            ("place", PLACE),
        ],
    }
}

/// What an example's lines are called, where a line is not finished without a name: a link
/// type's, which is what an object's links are asked for by. `(from, to, name)`, by alias.
fn names(example: &Idiom) -> &'static [(&'static str, &'static str, &'static str)] {
    match example.name {
        "order" | "source to foundry" => &[],
        _ => &[("Customer", "Order", "places"), ("Order", "Product", "contains"), ("Order", "Invoice", "is billed by")],
    }
}

/// An example, as a tab: every layer drawn, every reference made, and every schema written
/// — as data on its shape, to be read in the dialog its schema marker opens, and not drawn.
pub fn tab(example: &Idiom) -> Tab {
    let mut tab = idiom::build(example);
    for (alias, rows) in schemas(example) {
        let Some((_, kind, label)) = example.elements.iter().find(|(a, ..)| a == alias) else { continue };
        for doc in &mut tab.layers {
            if let Some(e) = doc.elements.iter_mut().find(|e| e.kind == *kind && e.label == *label) {
                e.properties = rows
                    .iter()
                    .map(|(name, base_type, marks)| Property {
                        base_type: *base_type,
                        primary_key: marks.contains('p'),
                        foreign_key: marks.contains('f'),
                        unique: marks.contains('u'),
                        title: marks.contains('t'),
                        required: marks.contains('r'),
                        array: marks.contains('a'),
                        ..Property::new(*name)
                    })
                    .collect();
            }
        }
    }
    let label_of = |alias: &str| example.elements.iter().find(|(a, ..)| *a == alias).map(|(_, kind, label)| (*kind, *label));
    for (from, to, name) in names(example) {
        let (Some(f), Some(t)) = (label_of(from), label_of(to)) else { continue };
        for doc in &mut tab.layers {
            let id = |(kind, label): (crate::ontology::ShapeKind, &str)| doc.elements.iter().find(|e| e.kind == kind && e.label == label).map(|e| e.id);
            let (Some(a), Some(b)) = (id(f), id(t)) else { continue };
            if let Some(r) = doc.relations.iter_mut().find(|r| r.from == a && r.to == b) {
                r.label = Some((*name).to_string());
            }
        }
    }
    if example.name == FOUNDRY.name {
        place_foundry(&mut tab);
    }
    tab
}

/// The infrastructure of [`FOUNDRY`], placed: the source system in its account on the
/// left, and to its right the enrollment with the organization and the workspace inside
/// it, and in the workspace two projects — the one that holds the pipeline, in a row the
/// way the data goes, and the one its product is installed into.
///
/// A box says something by what is drawn inside it (`Document::held`), and an idiom is
/// shapes and lines with no places: laid out by the lines alone, nothing would be in
/// anything. So the things are put in rows here and each box set round its own. The
/// boxes are the idiom's own elements — an install is a line into one — and only where
/// they are and how big is said here.
fn place_foundry(tab: &mut Tab) {
    let Some(doc) = tab.layers.iter_mut().find(|d| d.metadata.view == View::Infrastructure) else { return };
    // A row of things, left to right from `x`, tops at `y`: where the row ends, and how
    // far down its tallest reaches — a thing that refers is taller, by what it says.
    fn row(doc: &mut crate::model::Document, labels: &[&str], x: f64, y: f64) -> (f64, f64) {
        /// Between two things in a row: room for the arrow and its head.
        const GAP: f64 = 8.0;
        let (mut at, mut bottom) = (x, y);
        for label in labels {
            let Some(e) = doc.elements.iter_mut().find(|e| e.label == *label) else { continue };
            (e.x, e.y) = (at, y);
            at += e.w + GAP;
            bottom = bottom.max(y + e.h);
        }
        (at - GAP, bottom)
    }
    // A box, set from its top left corner to a right-hand edge and a bottom.
    fn boxed(doc: &mut crate::model::Document, label: &str, (x, y): (f64, f64), (right, bottom): (f64, f64)) {
        if let Some(e) = doc.elements.iter_mut().find(|e| e.label == label) {
            (e.x, e.y, e.w, e.h) = (x, y, right - x, bottom - y);
        }
    }
    /// A box's edge is this far outside what is in it, and a row more at its top for its name.
    const IN: f64 = 3.0;
    /// How wide the project a product is installed into is: it holds nothing yet.
    const EMPTY: f64 = 26.0;
    // The source system.
    let (right, bottom) = row(doc, &["app server", "orders-db"], 2.0 + IN, 6.0);
    boxed(doc, "Source system account", (2.0, 3.0), (right + IN, bottom + 2.0));
    // Foundry: the pipeline and what it publishes, in the project that holds them…
    let left = right + IN + 12.0;
    let (right, bottom) = row(doc, &["orders-db source", "sync orders", "orders_raw", "clean orders", "order", "Orders product v1"], left + 4.0 * IN, 12.0);
    boxed(doc, "Orders project", (left + 3.0 * IN, 9.0), (right + IN, bottom + 2.0));
    // …the project the product is installed into, beside it…
    let partner = right + IN + 10.0;
    boxed(doc, "Partner project", (partner, 9.0), (partner + EMPTY, bottom + 2.0));
    // …and round the two of them the workspace, the organization and the enrollment.
    let right = partner + EMPTY;
    for (depth, label) in ["Operations workspace", "Retail organization", "Foundry enrollment"].into_iter().enumerate() {
        let out = depth as f64 + 1.0;
        boxed(doc, label, (left + (3.0 - out) * IN, 9.0 - 2.0 * out), (right + out * IN, bottom + 2.0 * (out + 1.0)));
    }
}

/// An example, as a file's worth: one architecture tab.
pub fn workspace(example: &Idiom) -> Workspace {
    Workspace { tabs: vec![tab(example)], ..Workspace::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;
    use crate::ontology::Layer;

    #[test]
    fn every_example_has_something_on_every_layer_and_nothing_the_rules_refuse() {
        for example in ALL {
            let tab = tab(example);
            let layers: Vec<&Document> = tab.layers.iter().collect();
            assert_eq!(example.layers(), Layer::FIVE, "{}", example.name);
            for d in &layers {
                assert!(d.elements.len() >= 2, "{}: {} is thin: {}", example.name, d.metadata.view.name(), d.elements.len());
                assert!(d.lint().is_empty(), "{}: {}: {:?}", example.name, d.metadata.view.name(), d.lint().iter().map(|p| p.why).collect::<Vec<_>>());
                for r in d.referred(&layers) {
                    assert!(r.says.is_ok(), "{}: {:?} → {:?}: {:?}", example.name, d.element(r.from).map(|e| e.display()), r.name, r.says);
                }
            }
            let made: usize = tab.layers.iter().map(|d| d.elements.iter().map(|e| e.refs.len()).sum::<usize>()).sum();
            assert_eq!(made, example.refs.len(), "{}: every reference it lists was made", example.name);
            // Where a thing is drawn is a statement too, and none of those is refused.
            for d in &layers {
                for h in d.held() {
                    assert!(h.says.is_ok(), "{}: {:?} in {:?}: {:?}", example.name, d.element(h.thing).map(|e| e.display()), d.element(h.boundary).map(|e| e.display()), h.says);
                }
            }
            let lines: usize = tab.layers.iter().map(|d| d.relations.len()).sum();
            assert_eq!(lines, example.relations.len(), "{}: and every line drawn — none of them across two layers", example.name);
        }
        assert_eq!(named("source").map(|i| i.name), Some("source to foundry"));
        assert_eq!(named("order").map(|i| i.name), Some("order"), "the exact name before a longer one that starts with it");
        assert_eq!(named("order to").map(|i| i.name), Some("order to cash"));
        assert!(named("invoice").is_none());
    }

    #[test]
    fn a_source_system_is_in_its_account_and_foundry_s_pipeline_in_a_project_in_a_workspace_in_an_organization_in_an_enrollment() {
        let tab = tab(&FOUNDRY);
        let infra = tab.layers.iter().find(|d| d.metadata.view == View::Infrastructure).unwrap();
        let name = |id| infra.element(id).map(|e| e.display()).unwrap_or_default();
        let said: Vec<(String, &str, String)> = infra.held().iter().map(|h| (name(h.thing), h.says.unwrap(), name(h.boundary))).collect();
        let says = |thing: &str, verb: &str, boundary: &str| said.iter().any(|(t, v, b)| t == thing && *v == verb && b == boundary);
        // The source: what runs it and where its data is kept, in its own account — and in
        // nothing of Foundry's.
        assert!(says("app server", "is provisioned in", "Source system account") && says("orders-db", "is provisioned in", "Source system account"), "{said:#?}");
        assert!(!said.iter().any(|(t, _, b)| t == "orders-db" && b != "Source system account"), "{said:#?}");
        // Foundry: each box inside the one before.
        for (inner, outer) in [("Orders project", "Operations workspace"), ("Operations workspace", "Retail organization"), ("Retail organization", "Foundry enrollment")] {
            assert!(says(inner, "is part of", outer), "{inner} in {outer}: {said:#?}");
        }
        // And everything of the pipeline in the project — the connection, both transforms
        // and both datasets — and so in each box round it.
        for thing in ["orders-db source", "sync orders", "orders_raw", "clean orders", "order", "Orders product v1"] {
            for boundary in ["Orders project", "Operations workspace", "Retail organization", "Foundry enrollment"] {
                assert!(says(thing, "is provisioned in", boundary), "{thing} in {boundary}: {said:#?}");
            }
        }
        // The path in, in the layer's own lines: read, landed, built, kept.
        let lines: Vec<(String, &str, String)> = infra.relations.iter().map(|r| (name(r.from), r.kind.verb(), name(r.to))).collect();
        for want in [("orders-db source", "routes to", "orders-db"), ("orders-db source", "is an input to", "sync orders"), ("sync orders", "writes", "orders_raw"), ("orders_raw", "is an input to", "clean orders"), ("clean orders", "writes", "order")] {
            assert!(lines.iter().any(|(a, v, b)| (a.as_str(), *v, b.as_str()) == want), "{want:?}: {lines:#?}");
        }
        // What the project publishes is installed into another: a line from the artifact
        // into the project's box, which is in the same workspace and holds nothing yet.
        assert!(lines.iter().any(|(a, v, b)| (a.as_str(), *v, b.as_str()) == ("Orders product v1", "is deployed to", "Partner project")), "{lines:#?}");
        assert!(says("Partner project", "is part of", "Operations workspace") && !said.iter().any(|(_, _, b)| b == "Partner project"), "{said:#?}");
        // What the ontology rests on is the last dataset, and that dataset is infrastructure.
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let words = crate::planes::compose(&layers).listing();
        // …and each dataset is a dataset: not the storage it sits in.
        for label in ["orders_raw", "order"] {
            assert_eq!(infra.elements.iter().find(|e| e.label == label).map(|e| e.kind), Some(Dataset));
        }
        for said in ["is embodied by order (infrastructure)", "stores order (data)", "stores orders_raw (data)", "stores orders (data)", "delivers Orders product v1 (infrastructure)", "is delivered by Release orders product (business)"] {
            assert!(words.contains(said), "nothing {said}:\n{words}");
        }
    }

    #[test]
    fn the_order_is_followed_from_the_work_about_it_down_to_the_database_that_embodies_it() {
        let tab = tab(&ORDER);
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let stack = crate::planes::compose(&layers);
        let words = stack.listing();
        for said in ["realizes Orders API (application)", "applies Order (ontology)", "is constructed by build orders (infrastructure)", "constructs Order (ontology)", "outputs order (data)", "stores order_raw (data)", "is backed by order (data) — derived", "concerns Order (ontology) — derived", "reads and writes order (data) — derived"] {
            assert!(words.contains(said), "nothing {said}:\n{words}");
        }
        // Everything in it is the Order's: joined to it by lines and references, in some number
        // of steps, and nothing is in the picture that is not.
        let order = stack.planes.iter().find_map(|(l, d)| d.elements.iter().find(|e| e.label == "Order" && e.kind == ObjectType).map(|e| crate::model::Ref { layer: *l, id: e.id })).unwrap();
        let mut reached = vec![order];
        let mut at = 0;
        while at < reached.len() {
            let here = reached[at];
            at += 1;
            let doc = stack.planes.iter().find(|(l, _)| *l == here.layer).unwrap().1;
            let lines = doc.relations.iter().filter_map(|r| if r.from == here.id { Some(r.to) } else if r.to == here.id { Some(r.from) } else { None }).map(|id| crate::model::Ref { layer: here.layer, id });
            let risers = stack.risers.iter().filter_map(|r| if r.from == here { Some(r.to) } else if r.to == here { Some(r.from) } else { None });
            for next in lines.chain(risers).collect::<Vec<_>>() {
                if !reached.contains(&next) {
                    reached.push(next);
                }
            }
        }
        assert_eq!(reached.len(), ORDER.elements.len(), "something here has nothing to do with the Order");
    }

    #[test]
    fn the_mock_says_all_five_of_the_sentences_the_planes_are_for() {
        let tab = tab(&MOCK);
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let words = crate::planes::compose(&layers).listing();
        for said in ["stores invoice (data)", "is stored in billing-pg (infrastructure)", "is embodied by billing-pg (infrastructure)", "is backed by invoice (data) — derived", "applies Order", "realizes Billing service"] {
            assert!(words.contains(said), "nothing {said}:\n{words}");
        }
    }

    #[test]
    fn every_entity_and_object_type_in_an_example_has_a_schema_that_the_checks_pass() {
        use crate::ontology::ShapeKind;
        for example in ALL {
            let tab = tab(example);
            for d in &tab.layers {
                for e in d.elements.iter().filter(|e| matches!(e.kind, ShapeKind::Entity | ShapeKind::ObjectType)) {
                    assert!(e.properties.len() >= 3, "{}: {} has no schema to speak of", example.name, e.display());
                    assert!(e.properties.iter().any(|p| p.primary_key), "{}: {} has no key", example.name, e.display());
                }
                // Every alias in the schema table named something: none was mistyped.
                assert!(crate::ontology::doc::check(d).is_empty(), "{}: {}: {:?}", example.name, d.metadata.view.name(), crate::ontology::doc::check(d));
                // And nothing is on top of anything else, now that the shapes have grown —
                // but a box is round what is in it, and that is the box saying something:
                // a thing is apart from another, or wholly inside it.
                for (i, a) in d.elements.iter().enumerate() {
                    for b in &d.elements[i + 1..] {
                        let apart = a.right() < b.x || b.right() < a.x || a.bottom() < b.y || b.bottom() < a.y || (b.kind.is_composite() && a.inside(b)) || (a.kind.is_composite() && b.inside(a));
                        assert!(apart, "{}: {} and {} overlap on {}", example.name, a.display(), b.display(), d.metadata.view.name());
                    }
                }
            }
            for (alias, _) in schemas(example) {
                assert!(example.elements.iter().any(|(a, ..)| a == alias), "{}: no {alias} to give a schema to", example.name);
            }
            for (from, to, name) in names(example) {
                assert!(tab.layers.iter().any(|d| d.relations.iter().any(|r| r.label.as_deref() == Some(*name))), "{}: no line from {from} to {to} to call {name}", example.name);
            }
        }
    }

    #[test]
    fn the_mock_survives_the_file() {
        let ws = workspace(&MOCK);
        let json = serde_json::to_string(&ws).unwrap();
        let back: Workspace = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs.len(), 1);
        assert_eq!(back.tabs[0].layers.len(), 5);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
