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
        // Data is stored in infrastructure.
        ("customer", "orders_db"),
        ("order", "orders_db"),
        ("order_line", "orders_db"),
        ("product", "orders_db"),
        ("invoice", "billing_db"),
        // The ontology is backed by data — and so embodied by the databases.
        ("Customer", "customer"),
        ("Order", "order"),
        ("Product", "product"),
        ("Invoice", "invoice"),
        // Applications run on the infrastructure and apply the ontology.
        ("orders", "cluster"),
        ("billing", "cluster"),
        ("store", "assets"),
        ("billing", "billing_db"),
        ("api", "Order"),
        ("store", "place"),
        ("billing", "Invoice"),
        // The business realizes the applications.
        ("take", "store"),
        ("take", "place"),
        ("fulfil", "api"),
        ("bill", "billing"),
    ],
};

/// The mock, as a tab: every layer drawn, every reference made.
pub fn tab() -> Tab {
    idiom::build(&MOCK)
}

/// The mock, as a file's worth: one architecture tab.
pub fn workspace() -> Workspace {
    Workspace { tabs: vec![tab()], ..Workspace::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;
    use crate::ontology::Layer;

    #[test]
    fn the_mock_has_something_on_every_layer_and_nothing_the_rules_refuse() {
        let tab = tab();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        assert_eq!(MOCK.layers(), Layer::FIVE);
        for d in &layers {
            assert!(d.elements.len() >= 4, "{} is thin: {}", d.metadata.view.name(), d.elements.len());
            assert!(d.lint().is_empty(), "{}: {:?}", d.metadata.view.name(), d.lint().iter().map(|p| p.why).collect::<Vec<_>>());
            for r in d.referred(&layers) {
                assert!(r.says.is_ok(), "{:?} → {:?}: {:?}", d.element(r.from).map(|e| e.display()), r.name, r.says);
            }
        }
        let made: usize = tab.layers.iter().map(|d| d.elements.iter().map(|e| e.refs.len()).sum::<usize>()).sum();
        assert_eq!(made, MOCK.refs.len(), "every reference it lists was made");
        let lines: usize = tab.layers.iter().map(|d| d.relations.len()).sum();
        assert_eq!(lines, MOCK.relations.len(), "and every line drawn — none of them across two layers");
    }

    #[test]
    fn the_mock_says_all_five_of_the_sentences_the_planes_are_for() {
        let tab = tab();
        let layers: Vec<&Document> = tab.layers.iter().collect();
        let words = crate::planes::compose(&layers).listing();
        for said in ["is stored in orders-pg", "stores invoice", "embodies Invoice (ontology) — derived", "applies Order", "realizes Billing service"] {
            assert!(words.contains(said), "nothing {said}:\n{words}");
        }
    }

    #[test]
    fn the_mock_survives_the_file() {
        let ws = workspace();
        let json = serde_json::to_string(&ws).unwrap();
        let back: Workspace = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs.len(), 1);
        assert_eq!(back.tabs[0].layers.len(), 5);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
