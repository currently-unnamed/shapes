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

use crate::model::{Tab, Workspace};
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

/// The examples `--mock` can write, the first the one it writes when none is named.
pub static ALL: [&Idiom; 2] = [&MOCK, &ORDER];

/// An example by name, or by the start of its name.
pub fn named(name: &str) -> Option<&'static Idiom> {
    let want = name.trim().to_ascii_lowercase();
    ALL.iter().copied().find(|i| i.name == want).or_else(|| ALL.iter().copied().find(|i| i.name.starts_with(&want)))
}

/// An example, as a tab: every layer drawn, every reference made.
pub fn tab(example: &Idiom) -> Tab {
    idiom::build(example)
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
            let lines: usize = tab.layers.iter().map(|d| d.relations.len()).sum();
            assert_eq!(lines, example.relations.len(), "{}: and every line drawn — none of them across two layers", example.name);
        }
        assert_eq!(named("order").map(|i| i.name), Some("order"), "the exact name before a longer one that starts with it");
        assert_eq!(named("order to").map(|i| i.name), Some("order to cash"));
        assert!(named("invoice").is_none());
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
    fn the_mock_survives_the_file() {
        let ws = workspace(&MOCK);
        let json = serde_json::to_string(&ws).unwrap();
        let back: Workspace = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs.len(), 1);
        assert_eq!(back.tabs[0].layers.len(), 5);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
