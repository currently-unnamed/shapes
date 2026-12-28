//! Idioms: shapes of diagram that are *answers*, not merely legal.
//!
//! The rules say what may be drawn. An idiom says what is worth drawing — the small diagrams
//! every architect draws over and over, each a worked example of one layer's lines.
//! `:idiom <name>` stamps one into the diagram you are working on, so a model can begin from
//! a known-good shape rather than from a blank canvas.
//!
//! An idiom belongs to a layer, because its lines do: it is offered on that layer and stamped
//! there. One of them, `stack`, is the whole model in miniature — a few shapes on every
//! layer — because what the layers have to do with each other is the one thing a single
//! layer's idiom cannot show. Each of its shapes still goes on its own kind's layer, and
//! what joins the layers is what always joins them: references.
//!
//! Every idiom is **built and linted by the tests**: each one becomes a real document, and
//! the rules must pass every relation in it. An idiom that quietly taught a forbidden line
//! would be a lesson in the wrong direction, and the build refuses it.

use super::{Layer, RelationKind, ShapeKind, View};
use crate::layout;
use crate::model::{Document, ElementId, Ref};

pub struct Idiom {
    /// What `:idiom` calls it.
    pub name: &'static str,
    /// The layer it is drawn on.
    pub view: View,
    /// One line for the completion list and the manual.
    pub tagline: &'static str,
    /// Why this shape, and what it fixes.
    pub story: &'static str,
    /// `(alias, kind, label)` — aliases are how the relations name their ends.
    pub elements: &'static [(&'static str, ShapeKind, &'static str)],
    /// `(kind, from alias, to alias)`.
    pub relations: &'static [(RelationKind, &'static str, &'static str)],
    /// `(from alias, to alias)` — what refers to what, across the layers it draws on.
    pub refs: &'static [(&'static str, &'static str)],
}

impl Idiom {
    /// The layers it draws on, in the layers' own order. An element goes on its kind's
    /// layer — an idiom has no say in that — so this is read off the elements.
    pub fn layers(&self) -> Vec<Layer> {
        Layer::FIVE.into_iter().filter(|l| self.elements.iter().any(|(_, k, _)| k.layer() == *l)).collect()
    }
}

use ShapeKind::*;
use RelationKind::*;

pub static IDIOMS: &[Idiom] = &[
    Idiom {
        name: "erd",
        view: View::Data,
        tagline: "customer, order, order line, product — both kinds of relationship",
        story: "An entity-relationship diagram. A customer has orders, and an \
                order is still itself without its customer: non-identifying, dashed. An order \
                line is line 3 *of* an order and nothing without it: identifying, solid. Each \
                line runs from the parent to the child, a bar at the one and a crow's foot at \
                the many.",
        elements: &[
            ("customer", Entity, "customer"),
            ("order", Entity, "order"),
            ("line", Entity, "order_line"),
            ("product", Entity, "product"),
        ],
        refs: &[],
        relations: &[
            (NonIdentifying, "customer", "order"),
            (Identifying, "order", "line"),
            (NonIdentifying, "product", "line"),
        ],
    },
    Idiom {
        name: "subtype",
        view: View::Data,
        tagline: "one entity is a kind of another and has all its attributes",
        story: "A supertype and its subtypes. An address and a volume are each a \
                resource: every attribute of a resource is theirs, beside their own. Each \
                subtype line runs from the child to the parent, solid, a hollow triangle \
                at the parent, and has no cardinality. A table that inherits another — \
                PostgreSQL's INHERITS — is drawn the same way.",
        elements: &[
            ("resource", Entity, "resource"),
            ("address", Entity, "address"),
            ("volume", Entity, "volume"),
        ],
        refs: &[],
        relations: &[
            (Subtype, "address", "resource"),
            (Subtype, "volume", "resource"),
        ],
    },
    Idiom {
        name: "network",
        view: View::Infrastructure,
        tagline: "the internet, a gateway, the nodes behind it, and their database",
        story: "The path a request takes through the infrastructure. Traffic is routed from the \
                internet to a gateway, from the gateway to the nodes, and from the nodes to the \
                database — which is routed to and never from. The network link to storage says \
                something else: that the two are joined, and how much can pass. Give each route \
                its protocol and port and each link its bandwidth.",
        elements: &[
            ("internet", External, "Internet"),
            ("gateway", Gateway, "Load balancer"),
            ("node", Node, "App cluster"),
            ("db", Database, "Orders DB"),
            ("store", Storage, "Backups"),
        ],
        refs: &[],
        relations: &[
            (Routes, "internet", "gateway"),
            (Routes, "gateway", "node"),
            (Routes, "node", "db"),
            (NetworkLink, "db", "store"),
        ],
    },
    Idiom {
        name: "replica",
        view: View::Infrastructure,
        tagline: "a primary database, its read replica, and the nodes that use each",
        story: "A database and its copy. The primary is replicated to the replica — a line \
                from the source to the copy, with its mode and its role. The app's nodes are \
                routed to the primary; the reporting nodes are routed to the replica, which is \
                what the copy is for. Neither database starts traffic, and replication is not \
                a route: it says what one keeps is kept by the other.",
        elements: &[
            ("app", Node, "App cluster"),
            ("reports", Node, "Reporting"),
            ("primary", Database, "Orders DB"),
            ("replica", Database, "Orders DB replica"),
        ],
        refs: &[],
        relations: &[
            (Routes, "app", "primary"),
            (Replicates, "primary", "replica"),
            (Routes, "reports", "replica"),
        ],
    },
    Idiom {
        name: "object-link",
        view: View::Ontology,
        tagline: "two object types joined one-to-many",
        story: "The smallest ontology: an Airport and the Flights that leave it. The link type's \
                ends are its cardinality — a bar at the one, a crow's foot at the many — and the \
                labels at each end are the API names each side reads the link by.",
        elements: &[("airport", ObjectType, "Airport"), ("flight", ObjectType, "Flight")],
        refs: &[],
        relations: &[(LinkType, "airport", "flight")],
    },
    Idiom {
        name: "interface",
        view: View::Ontology,
        tagline: "an interface and two object types that implement it",
        story: "Polymorphism: a Vehicle interface, implemented by Truck and Van. What is drawn \
                against the interface — a link constraint, an action — holds for every \
                implementer.",
        elements: &[("vehicle", Interface, "Vehicle"), ("truck", ObjectType, "Truck"), ("van", ObjectType, "Van")],
        refs: &[],
        relations: &[(Implements, "truck", "vehicle"), (Implements, "van", "vehicle")],
    },
    Idiom {
        name: "action",
        view: View::Ontology,
        tagline: "an action type and the object type it modifies",
        story: "An action is a node of its own: Assign driver takes parameters and, by its rule, \
                modifies a Delivery. Drawn as a shape joined by its verb, its parameters are its \
                schema and every other type it touches gets a verb of its own.",
        elements: &[("action", ActionType, "Assign driver"), ("delivery", ObjectType, "Delivery")],
        refs: &[],
        relations: &[(Modifies, "action", "delivery")],
    },
    Idiom {
        name: "request",
        view: View::Application,
        tagline: "a caller, the API it calls, the service behind it, and a third party",
        story: "Calls that wait for an answer. The web shop requests the Orders API; the API's \
                own request says which service stands behind it; and the service requests a payment provider it does \
                not run. Give each request its protocol, and its method and path.",
        elements: &[
            ("shop", Service, "Web shop"),
            ("api", Api, "Orders API"),
            ("orders", Service, "Orders service"),
            ("pay", ExternalSystem, "Payment provider"),
        ],
        refs: &[],
        relations: &[(Request, "shop", "api"), (Request, "api", "orders"), (Request, "orders", "pay")],
    },
    Idiom {
        name: "events",
        view: View::Application,
        tagline: "one service publishes to a topic, two others subscribe",
        story: "Eventing. The orders service publishes 'order placed' to a topic and carries on; \
                shipping and billing each subscribe. No line joins the publisher to its \
                consumers: where orders would have an arrow straight to shipping labelled with \
                the event's name, draw the topic between them.",
        elements: &[
            ("orders", Service, "Orders service"),
            ("topic", Topic, "order-placed"),
            ("shipping", Service, "Shipping"),
            ("billing", Service, "Billing"),
        ],
        refs: &[],
        relations: &[
            (Publishes, "orders", "topic"),
            (Subscribes, "shipping", "topic"),
            (Subscribes, "billing", "topic"),
        ],
    },
    Idiom {
        name: "process",
        view: View::Business,
        tagline: "an event, the tasks it sets off, a decision, and the event that ends it",
        story: "A process, left to right. An event triggers the first task; the tasks follow in \
                sequence to a decision, which has one way out for each answer; and the last \
                task triggers the event that says the work is done. Events are dashed in and \
                dashed out — they start the path and end it, and are not steps along it.",
        elements: &[
            ("start", Event, "Order received"),
            ("validate", Task, "Validate order"),
            ("stock", Decision, "In stock?"),
            ("ship", Task, "Ship order"),
            ("backorder", Task, "Back-order"),
            ("end", Event, "Order shipped"),
        ],
        refs: &[],
        relations: &[
            (Trigger, "start", "validate"),
            (Sequence, "validate", "stock"),
            (Sequence, "stock", "ship"),
            (Sequence, "stock", "backorder"),
            (Trigger, "ship", "end"),
        ],
    },
    Idiom {
        name: "value-chain",
        view: View::Business,
        tagline: "an event starts one process, which hands on to the next",
        story: "Processes end to end. A signed contract triggers onboarding, and the end of \
                onboarding is the start of billing: a trigger from one process to the next. \
                Draw the chain first and open each chevron into its tasks on a diagram of its \
                own.",
        elements: &[
            ("signed", Event, "Contract signed"),
            ("onboard", Process, "Onboard customer"),
            ("bill", Process, "Bill customer"),
        ],
        refs: &[],
        relations: &[(Trigger, "signed", "onboard"), (Trigger, "onboard", "bill")],
    },
    Idiom {
        name: "shared-values",
        view: View::Business,
        tagline: "three stakeholders who hold cost, delivery and risk in common",
        story: "Stakeholders and what they value. Security, infrastructure and applications \
                each have a values line to cost, to delivery and to risk. Each value is drawn \
                once: three lines to one value say that the three stakeholders hold it in \
                common. Draw a value only one stakeholder holds with a single line to it.",
        elements: &[
            ("security", Stakeholder, "Security"),
            ("infrastructure", Stakeholder, "Infrastructure"),
            ("applications", Stakeholder, "Applications"),
            ("cost", Value, "Cost"),
            ("delivery", Value, "Delivery"),
            ("risk", Value, "Risk"),
        ],
        refs: &[],
        relations: &[
            (Values, "security", "cost"),
            (Values, "security", "delivery"),
            (Values, "security", "risk"),
            (Values, "infrastructure", "cost"),
            (Values, "infrastructure", "delivery"),
            (Values, "infrastructure", "risk"),
            (Values, "applications", "cost"),
            (Values, "applications", "delivery"),
            (Values, "applications", "risk"),
        ],
    },
    Idiom {
        name: "stack",
        view: View::Business,
        tagline: "one order, seen on all five layers, each referring to what it rests on",
        story: "All five layers, a few shapes on each. On the business layer an event triggers a task; on the                 application layer an API stands in front of a service; on the ontology layer a                 Customer is linked to its Orders; on the data layer two entities are related; on                 the infrastructure a cluster is routed to a database. No line crosses a layer.                 What joins them is that each thing refers to what it rests on, one layer down: the task to the API that realizes it, the API and the service to the object type they apply, each object type to the database that embodies it, and the database to the two entities it stores. The rest — that an object type is backed by its entity, that the service reads and writes it — follows from those. Turn through the layers with gl, and follow a reference with gr.",
        elements: &[
            ("customer", Entity, "customer"),
            ("order", Entity, "order"),
            ("cluster", Node, "app cluster"),
            ("db", Database, "orders-pg"),
            ("Customer", ObjectType, "Customer"),
            ("Order", ObjectType, "Order"),
            ("api", Api, "Orders API"),
            ("service", Service, "Orders service"),
            ("received", Event, "Order received"),
            ("fulfil", Task, "Fulfil order"),
        ],
        relations: &[
            (NonIdentifying, "customer", "order"),
            (Routes, "cluster", "db"),
            (LinkType, "Customer", "Order"),
            (Request, "api", "service"),
            (Trigger, "received", "fulfil"),
        ],
        refs: &[
            ("db", "customer"),
            ("db", "order"),
            ("Customer", "db"),
            ("Order", "db"),
            ("api", "Order"),
            ("service", "Order"),
            ("fulfil", "api"),
        ],
    },
];

pub fn find(name: &str) -> Option<&'static Idiom> {
    let want = name.trim().to_ascii_lowercase();
    IDIOMS.iter().find(|i| i.name == want).or_else(|| {
        let mut hits = IDIOMS.iter().filter(|i| i.name.starts_with(&want));
        let first = hits.next()?;
        hits.next().map_or(Some(first), |_| None)
    })
}

/// Build an idiom as a tab of its own: every layer it draws on stamped, and its references
/// made — the way `:idiom` does it, without an app.
pub fn build(idiom: &Idiom) -> crate::model::Tab {
    let mut tab = crate::model::Tab::new(idiom.name, idiom.view);
    let mut placed = Vec::new();
    for doc in &mut tab.layers {
        placed.extend(stamp(doc, idiom, (0.0, 0.0)));
    }
    for doc in &mut tab.layers {
        refer(doc, idiom, &placed);
    }
    make_rooms(&mut tab);
    tab
}

/// Give every thing on a tab that refers the room to say so, as it is given when `R` makes
/// a reference: after a tab is built, and again after anything else has changed what its
/// shapes must hold.
pub fn make_rooms(tab: &mut crate::model::Tab) {
    let called: Vec<Vec<(ElementId, Vec<String>)>> = {
        let layers: Vec<&Document> = tab.layers.iter().collect();
        layers
            .iter()
            .map(|d| {
                let said = d.referred(&layers);
                d.elements.iter().filter(|e| !e.refs.is_empty()).map(|e| (e.id, said.iter().filter(|r| r.from == e.id).map(|r| r.name.clone().unwrap_or_default()).collect())).collect()
            })
            .collect()
    };
    for (doc, rooms) in tab.layers.iter_mut().zip(called) {
        for (id, names) in rooms {
            doc.make_room(id, &names);
        }
    }
}

/// The diagram an idiom is named for: the layer of its tab that it opens on.
#[cfg(test)]
pub fn built(idiom: &Idiom) -> Document {
    build(idiom).current().clone()
}

/// Add the part of an idiom that belongs on `doc`'s layer — the elements whose kind is that
/// layer's, and the relations between them — laid out by flow with its top-left at `origin`.
/// Returns where each alias landed, so the idiom's references can be made once every layer
/// is drawn.
///
/// By flow, because every layer's lines have a direction worth reading left to right:
/// parent to child, caller to called, this task then that.
pub fn stamp(doc: &mut Document, idiom: &Idiom, origin: (f64, f64)) -> Vec<(&'static str, Ref)> {
    let Some(layer) = doc.metadata.view.layer() else { return Vec::new() };
    // Lay the idiom out on its own first, so its shape does not depend on what else is in
    // the diagram, then translate it into place.
    let mut scratch = Document::default();
    let mut alias: Vec<(&'static str, ElementId)> = Vec::new();
    for (a, kind, label) in idiom.elements.iter().filter(|(_, k, _)| k.layer() == layer) {
        let id = scratch.add(*kind, *label, 0.0, 0.0);
        alias.push((a, id));
    }
    let id_of = |a: &str| alias.iter().find(|(n, _)| *n == a).map(|(_, id)| *id);
    for (kind, from, to) in idiom.relations {
        // A relation is on the layer both its ends are on; one whose ends are on two
        // layers could not be an idiom's, and the tests refuse it.
        if let (Some(f), Some(t)) = (id_of(from), id_of(to)) {
            scratch.connect(*kind, f, t).expect("idiom relation");
        }
    }
    let pos = layout::flow(&scratch);

    let mut out = Vec::new();
    let mut map: Vec<(ElementId, ElementId)> = Vec::new();
    for e in &scratch.elements {
        let (_, x, y) = pos.iter().find(|p| p.0 == e.id).copied().unwrap_or((e.id, 0.0, 0.0));
        let id = doc.add(e.kind, e.label.clone(), origin.0 + x, origin.1 + y);
        map.push((e.id, id));
        if let Some((a, _)) = alias.iter().find(|(_, old)| *old == e.id) {
            out.push((*a, Ref { layer, id }));
        }
    }
    let new = |old: ElementId| map.iter().find(|(o, _)| *o == old).map(|(_, n)| *n).expect("mapped");
    for r in &scratch.relations {
        doc.connect(r.kind, new(r.from), new(r.to)).expect("stamped relation");
    }
    out
}

/// Make the idiom's references that start on `doc`'s layer, now that every layer is drawn
/// and `placed` says where each alias landed.
pub fn refer(doc: &mut Document, idiom: &Idiom, placed: &[(&'static str, Ref)]) {
    let Some(layer) = doc.metadata.view.layer() else { return };
    let at = |a: &str| placed.iter().find(|(n, _)| *n == a).map(|(_, r)| *r);
    for (from, to) in idiom.refs {
        if let (Some(f), Some(t)) = (at(from).filter(|f| f.layer == layer), at(to))
            && doc.element(f.id).is_some_and(|e| !e.refs.contains(&t))
        {
            doc.toggle_ref(f.id, t);
        }
    }
}
