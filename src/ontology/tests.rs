//! The tests that keep the ontology honest.
//!
//! One rule: **the ontology may not describe a diagram other than the one the app can draw.**
//! Every kind is walked; every one must be described; every idiom must build and lint clean;
//! and the emitted spec must be the same bytes twice.

use super::*;
use serde_json::Value;
use crate::ontology::ShapeKind::*;
use crate::ontology::RelationKind::*;

#[test]
fn every_element_kind_is_described() {
    for k in ShapeKind::ALL {
        assert!(!k.tagline().is_empty(), "{} has no tagline", k.name());
        assert!(!k.summary().is_empty(), "{} has no summary", k.name());
        assert!(!k.short().is_empty(), "{} has no short tag for its card", k.name());
    }
}

#[test]
fn every_tagline_fits_one_palette_row() {
    for k in ShapeKind::ALL {
        let t = k.tagline();
        assert!(!t.contains('\n'), "{}'s tagline wraps: {t:?}", k.name());
        assert!(t.chars().count() <= 84, "{}'s tagline is too long for a row: {t:?}", k.name());
    }
    for r in RelationKind::ALL {
        assert!(r.tagline().chars().count() <= 84, "{}'s tagline is too long", r.name());
    }
    for v in View::ALL {
        assert!(v.tagline().chars().count() <= 100, "{}'s tagline is too long", v.name());
    }
}

#[test]
fn short_tags_fit_inside_their_own_card() {
    // The tag sits on the first row inside the outline, a cell of margin either side.
    for k in ShapeKind::ALL {
        let (w, _) = k.default_size();
        assert!(k.short().chars().count() as f64 <= w - 3.0, "{}'s tag {:?} will not fit its card", k.name(), k.short());
    }
}

#[test]
fn slugs_are_unique_and_resolve_back_to_their_kind() {
    for k in ShapeKind::ALL {
        assert_eq!(ShapeKind::parse(k.slug()), Some(k), "{} does not round-trip", k.slug());
        assert_eq!(ShapeKind::parse(k.name()), Some(k), "{} by full name", k.name());
        let dup = ShapeKind::ALL.iter().filter(|o| o.slug() == k.slug()).count();
        assert_eq!(dup, 1, "{} is used twice", k.slug());
    }
    assert_eq!(ShapeKind::parse("gate"), Some(Gateway), "a unique prefix resolves");
    assert_eq!(ShapeKind::parse("ext"), None, "an ambiguous prefix does not");
    assert_eq!(ShapeKind::parse("external"), Some(External), "but a whole slug wins over a longer one it begins");
}

#[test]
fn every_kind_lists_itself_exactly_once() {
    assert_eq!(ShapeKind::ALL.len(), 82);
    for (i, k) in ShapeKind::ALL.iter().enumerate() {
        assert!(!ShapeKind::ALL[i + 1..].contains(k), "{} appears twice", k.name());
    }
}

#[test]
fn the_palette_order_is_by_layer() {
    let mut last = Layer::Data;
    for k in ShapeKind::ALL {
        assert!(k.layer() >= last, "{} is filed out of layer order", k.name());
        last = k.layer();
    }
}

#[test]
fn the_palette_is_limited_to_a_handful_of_kinds_a_layer() {
    // The point of the five layers is that each is small enough to hold in the head. A layer
    // that grows past this has stopped being a vocabulary and become a catalogue. (Eight,
    // until the application layer took the monolith and the serverless function.)
    for l in Layer::FIVE {
        let n = ShapeKind::ALL.iter().filter(|k| k.layer() == l).count();
        // Nine, until the infrastructure took the datacenter: its boxes are four, because
        // what a shape is inside is said by the box's kind, and it has six things beside.
        // Ten, until it took who owns and who is given access — the organization, the
        // workspace and the project, a platform's hierarchy over what is provisioned —
        // and the data connection a source system is read through; fifteen with the
        // dataset, which is not the storage it sits in; sixteen with the artifact, the
        // built thing that is deployed; seventeen with the repository an application is
        // kept in; eighteen with the security group, the one box of the layer a thing is
        // in several of; nineteen with the managed service, one kind for everything a
        // provider runs that is none of the others — a vault, a queue, a DNS zone — told
        // apart by its type; twenty with the policy, one kind for every rule set on who
        // owns. The infrastructure is let past ten because eight of its kinds are
        // boxes: a thing is in several at once, and each says something different of it.
        // The application layer is let two past, for the same reason: three of its twelve
        // are boxes — a system, an ontology application, and the platform application an
        // ontology application runs on. (Eleven, until it took the screen.)
        let most = match l {
            Layer::Infrastructure => 20,
            Layer::Application => 12,
            _ => 10,
        };
        assert!((2..=most).contains(&n), "{} has {n} kinds", l.name());
        let lines = RelationKind::ALL.iter().filter(|r| r.layer() == Some(l)).count();
        assert!(lines >= 2, "{} has {lines} kinds of line — a layer is its lines", l.name());
        // One box a layer, until the infrastructure took the datacenter, the location and
        // the account: what a shape says by being inside a box comes from the box's kind
        // (`holds`), and a network, a building, a place and an account are four things to
        // be inside.
        let boxes = ShapeKind::ALL.iter().filter(|k| k.layer() == l && k.is_composite()).count();
        // And the application layer's three: a system is a name for what is in it; an
        // ontology application and the platform application it runs on are boxes and
        // things as well (`ShapeKind::is_thing`).
        let expected = match l {
            // Eight with the security group: what guards a thing is one more thing to be
            // inside, and the one a thing is inside several of.
            Layer::Infrastructure => 8,
            Layer::Application => 3,
            _ => 1,
        };
        assert_eq!(boxes, expected, "{} has its box to draw around things", l.name());
        assert_eq!(View::of(l).grouping().layer(), l, "and wrapping a selection makes that one");
    }
}

fn ok(r: RelationKind, a: ShapeKind, b: ShapeKind) {
    assert_eq!(allowed(r, a, b), Ok(()), "{a:?} {} {b:?} should be allowed", r.verb());
}

fn no(r: RelationKind, a: ShapeKind, b: ShapeKind) {
    assert!(allowed(r, a, b).is_err(), "{a:?} {} {b:?} should be refused", r.verb());
}

#[test]
fn layers_do_not_connect() {
    // The rule the whole model stands on: whatever layer's line it is, if its ends are on
    // two layers it is refused — and the refusal says what to do instead. (A frame's two
    // lines are no layer's: they are the reference itself, drawn, and have a test of their
    // own.)
    for r in RelationKind::ALL.into_iter().filter(|r| r.layer().is_some()) {
        for a in ShapeKind::ALL.into_iter().filter(|k| !k.is_sketch()) {
            for b in ShapeKind::ALL.into_iter().filter(|k| !k.is_sketch()) {
                if a.layer() != b.layer() {
                    let why = allowed(r, a, b).unwrap_err();
                    assert!(why.contains("layers do not connect") && why.contains("refer"), "{a:?} {} {b:?}: {why}", r.verb());
                }
            }
        }
    }
    // The examples that are tempting to draw.
    no(Request, Service, Entity);
    no(Routes, Service, Node);
    no(NonIdentifying, Entity, Database);
    no(Trigger, Event, Service);
    no(LinkType, ObjectType, Entity);
}

#[test]
fn a_layer_s_line_means_nothing_on_another_layer() {
    // Two things on one layer, joined by another layer's line: refused, and the reason is
    // that layer's own lines, so the picker says what to reach for.
    for r in RelationKind::ALL.into_iter().filter(|r| r.is_specific()) {
        for l in Layer::FIVE {
            if r.layer() == Some(l) {
                continue;
            }
            for a in ShapeKind::ALL.into_iter().filter(|k| k.layer() == l) {
                assert_eq!(allowed(r, a, a), Err(l.lines()), "{} between two {:?}", r.name(), a);
            }
        }
    }
    assert!(allowed(Request, Entity, Entity).unwrap_err().contains("relationships"));
    assert!(allowed(Identifying, Service, Service).unwrap_err().contains("requests"));
    assert!(allowed(Sequence, Node, Node).unwrap_err().contains("networking"));
    assert!(allowed(NetworkLink, Task, Task).unwrap_err().contains("sequence"));
    assert!(allowed(Request, ObjectType, ObjectType).unwrap_err().contains("link types"));
}

#[test]
fn the_data_layer_is_an_entity_relationship_diagram() {
    ok(Identifying, Entity, Entity);
    ok(NonIdentifying, Entity, Entity);
    no(Identifying, Schema, Entity);
    no(NonIdentifying, Entity, Schema);
    assert_eq!(allowed_kinds(Entity, Entity), vec![Identifying, NonIdentifying, Subtype, Link]);
    // A subtype is a relationship too, and goes where the others go; what it says is in
    // its ends, which are not a cardinality — child to parent, a hollow triangle at the
    // parent, solid as inheritance is on every layer.
    ok(Subtype, Entity, Entity);
    no(Subtype, Entity, Schema);
    no(Subtype, ObjectType, ObjectType);
    assert_eq!((Subtype.notation().tail, Subtype.notation().head, Subtype.notation().line), (End::None, End::Triangle, LineStyle::Solid));
    assert!(!Subtype.ends_are_cardinality());
    // Parent to child: exactly one parent, zero or many children — solid if the child's key
    // includes the parent's, dashed if it does not.
    for r in [Identifying, NonIdentifying] {
        assert_eq!((r.notation().tail, r.notation().head), (End::ExactlyOne, End::ZeroOrMany));
    }
    assert_eq!(Identifying.notation().line, LineStyle::Solid);
    assert_eq!(NonIdentifying.notation().line, LineStyle::Dashed);
}

#[test]
fn the_infrastructure_layer_is_links_and_routes() {
    for a in [Node, Database, Storage, Gateway, External, Network] {
        for b in [Node, Database, Storage, Gateway, External, Network] {
            ok(NetworkLink, a, b);
        }
    }
    ok(Routes, External, Gateway);
    ok(Routes, Gateway, Node);
    ok(Routes, Node, Database);
    ok(Routes, Node, Storage);
    no(Routes, Database, Node);
    no(Routes, Storage, Node);
    assert_eq!(NetworkLink.notation().head, End::None, "a link has no direction");
    assert_eq!(Routes.notation().head, End::Arrow, "a route has one");
}

#[test]
fn a_transform_is_infrastructure_fed_by_inputs_and_is_not_on_the_network() {
    assert_eq!(Transform.layer(), Layer::Infrastructure, "not a layer of its own");
    // Its inputs: where the data is kept, and the transform before it — a pipeline is that.
    ok(Input, Database, Transform);
    ok(Input, Storage, Transform);
    ok(Input, Transform, Transform);
    no(Input, Node, Transform);
    no(Input, Gateway, Transform);
    no(Input, Transform, Database);
    no(Input, Node, Database);
    assert!(allowed(Input, Node, Transform).unwrap_err().contains("keep none"));
    assert!(allowed(Input, Transform, Database).unwrap_err().contains("into a transform"));
    // It is code, not a host: nothing is cabled or routed to it.
    for other in [Node, Gateway, Database, Storage, External] {
        for line in [NetworkLink, Routes] {
            no(line, other, Transform);
            no(line, Transform, other);
        }
    }
    assert!(allowed(Routes, Node, Transform).unwrap_err().contains("not on the network"));
    assert_eq!(allowed_kinds(Database, Transform), vec![Input, Link]);
    assert_eq!((Input.tie(), Input.notation().head), (Tie::Holds, End::Arrow), "solid, the way the data goes");
    // Down: the dataset it writes. Up: the object type it constructs refers to it.
    assert_eq!(refers(Transform, Entity), Ok("outputs"));
    assert_eq!(refers(ObjectType, Transform), Ok("is constructed by"));
    assert!(refers(Transform, ObjectType).is_err(), "a reference is made downward: the object type refers to its transform");
    assert_eq!(derived("is constructed by", "outputs"), Some("is backed by"), "the object type is backed by the dataset its transform outputs");
    assert_eq!(derived("applies", "is backed by"), Some("reads and writes"));
    assert_eq!(refers_to_nothing(Transform), None);
}

#[test]
fn the_application_layer_keeps_requests_and_events_apart() {
    ok(Request, Service, Api);
    ok(Request, Api, Service);
    ok(Request, Service, Service);
    ok(Request, Service, ExternalSystem);
    ok(Request, ExternalSystem, Api);
    no(Request, Service, Topic);
    no(Request, Topic, Service);
    ok(Publishes, Service, Topic);
    ok(Publishes, ExternalSystem, Topic);
    no(Publishes, Service, Service);
    no(Publishes, Topic, Service);
    ok(Subscribes, Service, Topic);
    no(Subscribes, Topic, Service);
    no(Subscribes, Service, Service);
    ok(Stream, Service, Service);
    ok(Stream, Service, ExternalSystem);
    no(Stream, Service, Topic);
    for r in [Request, Publishes, Subscribes, Stream] {
        no(r, System, Service);
        no(r, Service, System);
    }
    assert_eq!(allowed_kinds(Service, Topic), vec![Publishes, Subscribes, Link]);
    assert_eq!(allowed_kinds(Service, Api), vec![Request, Stream, Link]);
    // A microservice is a service, in every line it can take.
    for r in [Request, Publishes, Subscribes, Stream] {
        for other in [Service, Api, Topic, ExternalSystem] {
            assert_eq!(allowed(r, Microservice, other), allowed(r, Service, other), "{} to {other:?}", r.name());
            assert_eq!(allowed(r, other, Microservice), allowed(r, other, Service), "{} from {other:?}", r.name());
        }
    }
    ok(Request, Microservice, Microservice);
    // And so are a monolith and a serverless function: what tells them apart is what each
    // is, not what it may join.
    for like in [Monolith, Serverless] {
        for r in RelationKind::ALL {
            for other in ShapeKind::ALL {
                assert_eq!(allowed(r, like, other), allowed(r, Service, other), "{} to {other:?}", r.name());
                assert_eq!(allowed(r, other, like), allowed(r, other, Service), "{} from {other:?}", r.name());
            }
        }
        for other in ShapeKind::ALL {
            assert_eq!(refers(like, other), refers(Service, other), "to {other:?}");
            assert_eq!(refers(other, like), refers(other, Service), "from {other:?}");
        }
    }
    // A box is dashed, whichever box it is: what tells a system from an application is the
    // word on its edge.
    let looks: Vec<Shape> = ShapeKind::ALL.iter().filter(|k| k.layer() == Layer::Application && !k.is_composite()).map(|k| k.shape()).collect();
    assert!(looks.iter().enumerate().all(|(i, s)| !looks[i + 1..].contains(s)), "and no two kinds of the layer are drawn alike: {looks:?}");
    assert_eq!(ShapeKind::parse("function"), Some(Function), "the ontology's function keeps its word");
    assert_eq!(ShapeKind::parse("serverless"), Some(Serverless));
    // A micro UI is where requests begin: it calls, and only another micro UI calls it.
    ok(Request, MicroUi, Api);
    ok(Request, MicroUi, Microservice);
    ok(Stream, MicroUi, Service);
    ok(Request, MicroUi, MicroUi);
    no(Request, Service, MicroUi);
    no(Request, Api, MicroUi);
    no(Stream, Microservice, MicroUi);
    no(Publishes, MicroUi, Topic);
    no(Subscribes, MicroUi, Topic);
    assert!(allowed(Request, Service, MicroUi).unwrap_err().contains("draw the line from it"));
    assert!(allowed(Publishes, MicroUi, Topic).unwrap_err().contains("service behind it"));
    assert_eq!(allowed_kinds(MicroUi, Api), vec![Request, Stream, Link]);
}

#[test]
fn the_business_layer_is_sequence_and_what_triggers_it() {
    ok(Sequence, Task, Task);
    ok(Sequence, Task, Decision);
    ok(Sequence, Decision, Task);
    ok(Sequence, Process, Process);
    no(Sequence, Event, Task);
    no(Sequence, Task, Event);
    ok(Trigger, Event, Process);
    ok(Trigger, Event, Task);
    ok(Trigger, Task, Event);
    ok(Trigger, Process, Event);
    ok(Trigger, Process, Process);
    no(Trigger, Task, Task);
    no(Trigger, Event, Event);
    for r in [Sequence, Trigger] {
        no(r, Role, Task);
        no(r, Task, Role);
    }
    assert_eq!(allowed_kinds(Event, Task), vec![Trigger, Link]);
    assert_eq!(allowed_kinds(Task, Task), vec![Sequence, Link]);
}

#[test]
fn a_stakeholder_values_a_value_and_neither_is_work() {
    ok(Values, Stakeholder, Value);
    no(Values, Value, Stakeholder);
    no(Values, Stakeholder, Stakeholder);
    no(Values, Value, Value);
    no(Values, Task, Value);
    no(Values, Role, Value);
    for r in [Sequence, Trigger] {
        no(r, Stakeholder, Task);
        no(r, Task, Value);
        no(r, Event, Stakeholder);
    }
    no(Values, Task, Task);
    assert_eq!(allowed_kinds(Stakeholder, Value), vec![Values, Link]);
    assert!(allowed(Values, Value, Stakeholder).unwrap_err().contains("other way round"));
    assert!(allowed(Sequence, Stakeholder, Task).unwrap_err().contains("values line"));
    // Neither refers: what a stakeholder values is said by the line, on its own layer.
    for k in [Stakeholder, Value] {
        for d in ShapeKind::ALL {
            assert!(refers(k, d).is_err(), "{} refers to {}", k.name(), d.name());
        }
    }
    assert_eq!(ShapeKind::parse("value"), Some(ShapeKind::Value), "the whole slug wins over value type");
    assert_eq!(ShapeKind::parse("value type"), Some(ValueType));
}

#[test]
fn the_ontology_layer_has_its_own_grammar_in_foundry_s_words() {
    ok(LinkType, ObjectType, ObjectType);
    ok(LinkType, ObjectType, Interface);
    no(LinkType, ObjectType, ActionType);
    ok(Implements, ObjectType, Interface);
    no(Implements, Interface, ObjectType);
    ok(Extends, Interface, Interface);
    no(Extends, ObjectType, Interface);
    for verb in [Creates, Modifies, Deletes, Links, Unlinks] {
        ok(verb, ActionType, ObjectType);
        ok(verb, ActionType, Interface);
        no(verb, ObjectType, ObjectType);
    }
    ok(Calls, ActionType, Function);
    no(Calls, ObjectType, Function);
    ok(Uses, ObjectType, SharedProperty);
    ok(Uses, SharedProperty, ValueType);
    no(Uses, SharedProperty, ObjectType);
    no(LinkType, ObjectTypeGroup, ObjectType);
    assert_eq!(allowed_kinds(ObjectType, ObjectType)[0], LinkType, "the link type is the first thing offered between two object types");
    assert_eq!(allowed_kinds(ActionType, ObjectType)[0], Creates);
    assert_eq!(LinkType.notation().tail, End::Bar);
    assert_eq!(LinkType.notation().head, End::Crow);
    assert_eq!(RelationKind::parse("link-t"), Some(LinkType));
    assert_eq!(ShapeKind::parse("object_type"), Some(ObjectType));
    assert_eq!(ShapeKind::parse("object_t"), None, "object type or object type group: ambiguous");
    assert_eq!(View::parse("ont"), Some(View::Ontology));
    assert_eq!(View::Ontology.badge(), "architecture · ontology");
}

#[test]
fn a_plain_shape_takes_a_plain_link_and_nothing_else() {
    // A note is joined to what it is about; a whiteboard's boxes to each other. Nothing with
    // a meaning attaches to a shape that has none.
    ok(Link, Box, Circle);
    ok(Link, Note, Entity);
    ok(Link, Service, Text);
    ok(Link, Grouping, Box);
    for r in RelationKind::ALL.into_iter().filter(|r| r.is_specific()) {
        no(r, Box, Box);
        no(r, Note, Entity);
        assert!(allowed(r, Box, Service).unwrap_err().contains("plain link"), "{} says what to use instead", r.name());
    }
}

#[test]
fn every_refusal_carries_a_reason_someone_can_act_on() {
    for r in RelationKind::ALL {
        for a in ShapeKind::ALL {
            for b in ShapeKind::ALL {
                if let Err(why) = allowed(r, a, b) {
                    assert!(why.len() > 20, "{r:?} {a:?}→{b:?}: {why:?} teaches nothing");
                }
            }
        }
    }
}

#[test]
fn every_element_kind_can_take_at_least_one_specific_relation_somewhere() {
    // A kind that could only ever take a plain link would be a kind the rules had forgotten.
    // The boxes around things are the exception, and it is deliberate: what a schema or a
    // lane says, it says by what is drawn inside it. A network is the one boundary that is
    // also a thing — two networks are linked. A location and an account are not: what is in
    // them is linked. A project is the other exception: an artifact is deployed into it —
    // an install is into the project, and not into anything in it. And an ontology
    // application takes no line of its layer, but on a frame the reference it makes as a
    // whole is drawn as one. A policy is the one thing that takes no line: it is a rule on
    // the box it is drawn in, and says what it says by being there, as a box does.
    for a in ShapeKind::ALL.into_iter().filter(|k| !k.is_sketch()) {
        let some = ShapeKind::ALL.iter().any(|b| {
            RelationKind::ALL.iter().any(|r| r.is_specific() && (allowed(*r, a, *b).is_ok() || allowed(*r, *b, a).is_ok()))
        });
        assert_eq!(some, (!a.is_composite() && a != Policy) || matches!(a, Network | Project | OntologyApplication | PlatformApplication), "{}", a.name());
        if matches!(a, OntologyApplication | PlatformApplication) {
            assert!(RelationKind::ALL.iter().all(|r| r.layer().is_none() || ShapeKind::ALL.iter().all(|b| allowed(*r, a, *b).is_err() && allowed(*r, *b, a).is_err())), "no layer's line ends on it");
        }
    }
}

#[test]
fn what_is_drawn_inside_a_box_says_what_the_two_kinds_mean_and_a_label_says_nothing() {
    // The three boxes of the infrastructure layer are three things to be inside.
    assert_eq!(holds(Account, Network), Ok("is provisioned in"));
    assert_eq!(holds(Account, Node), Ok("is provisioned in"));
    assert_eq!(holds(Location, Network), Ok("is located in"));
    assert_eq!(holds(Location, Gateway), Ok("is located in"));
    assert_eq!(holds(Network, Node), Ok("is on"));
    assert_eq!(holds(Network, Network), Ok("is part of"));
    assert_eq!(holds(Location, Location), Ok("is part of"));
    assert_eq!(holds(Account, Location), Ok("is used by"));
    // The wrong way round, and what is not yours, are refused — each with what to draw.
    assert!(holds(Location, Account).is_err() && holds(Network, Account).is_err() && holds(Network, Location).is_err());
    assert!(holds(Network, Transform).is_err(), "a transform is not on the network");
    assert_eq!(holds(Account, Transform), Ok("is provisioned in"));
    for b in [Network, Datacenter, Location, Account] {
        assert!(holds(b, External).is_err(), "somebody else's network is outside a {}", b.name());
    }
    // A datacenter is a building: things are hosted in it, it stands in a location, and it
    // is not provisioned in anybody's account.
    assert_eq!(holds(Datacenter, Network), Ok("is hosted in"));
    assert_eq!(holds(Datacenter, Node), Ok("is hosted in"));
    assert_eq!(holds(Location, Datacenter), Ok("is located in"));
    assert!(holds(Account, Datacenter).is_err() && holds(Datacenter, Location).is_err() && holds(Datacenter, Account).is_err() && holds(Network, Datacenter).is_err());
    assert_eq!(spans(Network, Datacenter), Some("spans"));
    // Every other layer's one box.
    assert_eq!(holds(Schema, Entity), Ok("belongs to"));
    assert_eq!(holds(ObjectTypeGroup, ObjectType), Ok("is grouped in"));
    assert_eq!(holds(System, Service), Ok("is part of"));
    assert_eq!(holds(Role, Task), Ok("is done by"));
    // Only a box holds; a plain one says nothing; and a box holds its own layer.
    assert!(holds(Node, Node).is_err() && holds(Grouping, Box).is_err() && holds(Grouping, Node).is_err());
    assert!(holds(Network, Service).is_err() && holds(System, Node).is_err());
    for b in ShapeKind::ALL {
        for k in ShapeKind::ALL {
            match holds(b, k) {
                Ok(verb) => assert!(b.is_composite() && !b.is_sketch() && b.layer() == k.layer() && !verb.is_empty(), "{b:?} holds {k:?}"),
                Err(why) => assert!(why.len() > 40, "{b:?} around {k:?}: {why:?} teaches nothing"),
            }
        }
        // A box of the five layers holds something, or it is no box.
        if b.is_composite() && !b.is_sketch() {
            assert!(ShapeKind::ALL.iter().any(|k| holds(b, *k).is_ok()), "{} holds nothing", b.name());
        }
    }
}

#[test]
fn a_box_spans_what_it_is_drawn_partly_over_only_in_the_pairs_named() {
    assert_eq!(spans(Network, Location), Some("spans"));
    assert_eq!(spans(Network, Account), Some("spans"));
    assert_eq!(spans(Account, Location), Some("spans"));
    // Never the other way, never two of a kind, and never a thing that is not a box.
    assert_eq!(spans(Location, Network), None);
    assert_eq!(spans(Network, Network), None);
    for over in ShapeKind::ALL {
        for under in ShapeKind::ALL {
            if spans(over, under).is_some() {
                assert!(over.is_composite() && under.is_composite() && over.layer() == under.layer(), "{over:?} over {under:?}");
                assert!(spans(under, over).is_none(), "{over:?} and {under:?} cannot each span the other");
            }
        }
    }
}

#[test]
fn a_location_and_an_account_take_no_lines() {
    for b in [Datacenter, Location, Account] {
        for r in [NetworkLink, Routes, Input] {
            no(r, b, Node);
            no(r, Gateway, b);
        }
    }
    ok(NetworkLink, Network, Network);
}

#[test]
fn every_idiom_builds_and_lints_clean() {
    for i in idiom::IDIOMS {
        let tab = idiom::build(i);
        let layers: Vec<&crate::model::Document> = tab.layers.iter().collect();
        // Every element landed somewhere, every relation between two of them, and every
        // reference was made: nothing in the idiom was quietly dropped for crossing a layer.
        assert_eq!(layers.iter().map(|d| d.elements.len()).sum::<usize>(), i.elements.len(), "idiom {}", i.name);
        assert_eq!(layers.iter().map(|d| d.relations.len()).sum::<usize>(), i.relations.len(), "idiom {}: a relation's ends are on two layers", i.name);
        assert_eq!(layers.iter().map(|d| d.elements.iter().map(|e| e.refs.len()).sum::<usize>()).sum::<usize>(), i.refs.len(), "idiom {}", i.name);
        assert!(i.view.is_architecture(), "idiom {} belongs to a layer", i.name);
        assert!(i.view.layer().is_some_and(|l| i.layers().contains(&l)), "idiom {} opens on a layer it draws on", i.name);
        assert!(
            i.relations.iter().any(|(k, _, _)| k.is_specific()),
            "idiom {} says nothing — every relation is a plain link",
            i.name
        );
        for doc in &layers {
            let problems = doc.lint();
            assert!(
                problems.is_empty(),
                "idiom {} teaches a refused relation: {:?}",
                i.name,
                problems.iter().map(|p| p.why).collect::<Vec<_>>()
            );
            assert!(doc.out_of_view().is_empty(), "idiom {} draws something that is not on its own layer", i.name);
            for r in doc.referred(&layers) {
                assert!(r.says.is_ok(), "idiom {} teaches a refused reference: {:?}", i.name, r);
            }
            for h in doc.held() {
                assert!(h.says.is_ok(), "idiom {} draws a shape in a box that cannot hold it: {:?}", i.name, h);
            }
            // Laid out, nothing overlaps.
            for a in &doc.elements {
                for b in &doc.elements {
                    if a.id < b.id {
                        let apart = a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
                        assert!(apart, "idiom {}: {} overlaps {}", i.name, a.display(), b.display());
                    }
                }
            }
        }
    }
}

#[test]
fn the_stack_idiom_is_the_whole_model_two_entities_and_the_one_database_that_stores_them() {
    let stack = idiom::find("stack").expect("the cross-layer idiom");
    assert_eq!(stack.layers(), Layer::FIVE, "something on every layer");
    let tab = idiom::build(stack);
    let layers: Vec<&crate::model::Document> = tab.layers.iter().collect();
    // Two entities relate to each other — a line — and one database stores both.
    let data = &tab.layers[0];
    assert_eq!(data.relations.len(), 1);
    assert!(data.elements.iter().all(|e| e.refs.is_empty()), "the data is the ground: it refers to nothing");
    let stored: Vec<_> = tab.layers[1].referred(&layers).into_iter().filter(|r| r.says == Ok("stores")).collect();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].from, stored[1].from, "the same database");
    assert_eq!(stored.iter().map(|r| r.name.as_deref().unwrap()).collect::<Vec<_>>(), ["customer", "order"]);
    // And it reaches from the business down, a layer at a time: every step is taken, and none skipped.
    let says: Vec<&str> = layers.iter().flat_map(|d| d.referred(&layers)).filter_map(|r| r.says.ok()).collect();
    for verb in ["realizes", "applies", "is embodied by", "stores"] {
        assert!(says.contains(&verb), "nothing in the stack {verb} anything");
    }
    assert!(layers.iter().flat_map(|d| d.referred(&layers)).all(|r| r.says.is_ok()), "and nothing in it is refused");
    // Every other idiom stays on one layer and refers to nothing: a layer's lines, alone.
    for i in idiom::IDIOMS.iter().filter(|i| i.name != "stack") {
        assert_eq!((i.layers().len(), i.refs.len()), (1, 0), "{}", i.name);
    }
}

#[test]
fn every_layer_has_an_idiom_to_start_from() {
    for v in View::FIVE {
        assert!(idiom::IDIOMS.iter().any(|i| i.view == v), "nothing to stamp on the {} layer", v.name());
    }
}

#[test]
fn idioms_have_unique_names_that_resolve() {
    for i in idiom::IDIOMS {
        assert_eq!(idiom::find(i.name).map(|f| f.name), Some(i.name));
        assert_eq!(idiom::IDIOMS.iter().filter(|o| o.name == i.name).count(), 1);
    }
}

/// The one rule that is asked of the workbench is declared where the rest of the grammar
/// is, names only what the kinds and the line it reads really carry, and is given to
/// whoever draws in the same words the app says it in.
#[test]
fn a_thing_drawn_as_one_kind_that_is_another_is_a_rule_of_the_ontology_and_is_in_the_spec() {
    assert!(!SAME.is_empty());
    let spec = emit::spec();
    let said = spec["same"].as_array().expect("the spec has them");
    assert_eq!(said.len(), SAME.len());
    for (rule, row) in SAME.iter().zip(said) {
        // Both kinds carry the fact compared, and the line carries the one it is asked by.
        for kind in [rule.drawn, rule.is] {
            assert!(kind.facts().iter().any(|f| f.key == rule.at), "{} does not carry {}", kind.name(), rule.at);
        }
        assert!(rule.asked_by.facts().iter().any(|f| f.key == rule.route), "{} does not carry {}", rule.asked_by.name(), rule.route);
        // The line may end on either: taking the kind it is keeps every line drawn to it.
        for caller in ShapeKind::ALL.into_iter().filter(|c| allowed(rule.asked_by, *c, rule.drawn).is_ok()) {
            assert!(allowed(rule.asked_by, caller, rule.is).is_ok(), "{} may {} a {} and not a {}", caller.name(), rule.asked_by.name(), rule.drawn.name(), rule.is.name());
        }
        assert!(ShapeKind::ALL.into_iter().any(|c| allowed(rule.asked_by, c, rule.drawn).is_ok()));
        // One layer, so nothing that was a line becomes a reference.
        assert_eq!(rule.drawn.layer(), rule.is.layer());
        assert!(same(rule.drawn).is_some() && same(rule.is).is_none(), "the kind it is is not itself drawn as another");
        // Said in sentences: what is wrong and what to do, and how the two are matched.
        assert!(rule.says.len() > 80 && rule.says.contains(":convert"), "{}", rule.says);
        assert!(rule.when.len() > 80 && rule.when.contains(rule.at) && rule.when.contains(rule.route), "{}", rule.when);
        // The spec names the kinds and the keys as a file writes them.
        assert_eq!((row["drawn_as"].as_str(), row["is"].as_str()), (Some(rule.drawn.slug()), Some(rule.is.slug())));
        assert_eq!((row["compare"].as_str(), row["line"].as_str(), row["line_compare"].as_str()), (Some(rule.at), Some(rule.asked_by.name()), Some(rule.route)));
        assert_eq!(row["when"].as_str(), Some(rule.when));
        assert!(row["then"].as_str().is_some_and(|t| t.contains(rule.is.slug())) && row["check"].as_str().is_some_and(|c| c.contains("--workbench")));
        // And both kinds' own summaries say it, where a reader of one kind looks.
        assert!(rule.drawn.summary().contains(rule.at) && rule.is.summary().contains(rule.at));
    }
    assert!(RULES.iter().any(|r| r.starts_with("YOUR OWN SERVICE IS NOT AN EXTERNAL SYSTEM")));
}

#[test]
fn the_spec_is_the_same_bytes_twice_and_sorted() {
    let a = serde_json::to_string(&emit::spec()).unwrap();
    let b = serde_json::to_string(&emit::spec()).unwrap();
    assert_eq!(a, b);
    let Value::Object(top) = emit::spec() else { panic!("an object") };
    let keys: Vec<&String> = top.keys().collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted, "keys are sorted, so the prompt cache hits");
    assert!(top.contains_key("elements") && top.contains_key("relations") && top.contains_key("rules"));
}

#[test]
fn the_spec_tabulates_the_same_rules_the_app_enforces() {
    let spec = emit::spec();
    // What a line carries is part of what it is.
    let rels = spec["relations"].as_array().unwrap();
    let link = rels.iter().find(|r| r["kind"] == "network-link").unwrap();
    assert_eq!(link["carries"][0]["key"], "bandwidth");
    assert_eq!(link["carries"][0]["essential"], true);
    assert!(rels.iter().find(|r| r["kind"] == "identifying").unwrap()["carries"].as_array().unwrap().is_empty());
    // And what a shape carries, with the list where it is chosen from one.
    let kinds = spec["elements"].as_array().unwrap();
    let database = kinds.iter().find(|k| k["kind"] == "database").unwrap();
    assert_eq!(database["carries"][0]["key"], "engine");
    assert!(database["carries"][0]["choices"].as_array().unwrap().iter().any(|c| c == "postgresql"));
    assert!(database["carries"][2].get("choices").is_none(), "a typed fact has no list");
    assert!(kinds.iter().find(|k| k["kind"] == "object_type").unwrap()["carries"].as_array().unwrap().is_empty());
    // The references too: the other half of the grammar, by the same function the app asks.
    assert_eq!(spec["references"]["database"]["entity"], "stores");
    assert_eq!(spec["references"]["task"]["api"], "realizes");
    assert!(spec["references"].get("entity").is_none(), "the data refers to nothing");
    assert!(spec["references"]["object_type"].get("entity").is_none(), "nothing skips a layer");
    let stack = spec["idioms"].as_array().unwrap().iter().find(|i| i["name"] == "stack").unwrap();
    assert_eq!(stack["layers"].as_array().unwrap().len(), 5);
    assert!(stack["references"].as_array().unwrap().iter().any(|r| r["from"] == "db" && r["to"] == "order"));
    let rels = spec["relations"].as_array().unwrap();
    let publishes = rels.iter().find(|r| r["kind"] == "publishes").unwrap();
    let targets = publishes["allowed"]["service"].as_array().unwrap();
    assert!(targets.iter().any(|t| t == "topic"));
    assert!(!targets.iter().any(|t| t == "service"));
    assert!(publishes["allowed"].get("entity").is_none(), "nothing on another layer can publish");
}

#[test]
fn a_view_is_one_layer_and_a_note_is_never_out_of_place() {
    assert!(View::Infrastructure.shows(Node));
    assert!(!View::Infrastructure.shows(Service));
    assert!(View::Business.shows(Text) && View::Data.shows(Note), "a note belongs on any layer");
    assert!(!View::Business.shows(Box), "but the rest of the whiteboard does not");
    for k in ShapeKind::ALL {
        assert_eq!(View::Freeform.shows(k), k.is_sketch(), "{}", k.name());
        for v in View::FIVE {
            assert_eq!(v.shows(k), Some(k.layer()) == v.layer() || k.is_annotation(), "{} on {}", k.name(), v.name());
        }
    }
    assert_eq!(View::default(), View::Data, "a new diagram is architecture, on the first layer");
}

#[test]
fn a_box_around_things_holds_and_moves_what_is_inside_it() {
    let mut doc = crate::model::Document::default();
    let g = doc.add(ObjectTypeGroup, "Logistics", 0.0, 0.0);
    let a = doc.add(ObjectType, "Truck", 4.0, 3.0);
    let outside = doc.add(ObjectType, "Invoice", 60.0, 3.0);
    for k in [Schema, Network, ObjectTypeGroup, System, Role, Grouping] {
        assert!(k.is_composite(), "{}", k.name());
        assert_eq!(k.pastel(), None, "a boundary has no fill: {}", k.name());
    }
    assert!(!ObjectType.is_composite());
    assert_eq!(doc.members(g), vec![a], "what sits inside belongs to it");
    assert!(!doc.members(g).contains(&outside));
    assert!(!doc.element(g).unwrap().casts_shadow(), "a boundary has no body");
}

#[test]
fn the_check_report_names_what_is_wrong() {
    let mut doc = crate::model::Document::default();
    doc.metadata.view = View::Business;
    let p = doc.add(Task, "Pay", 0.0, 0.0);
    let n = doc.add(Node, "db01", 30.0, 0.0);
    doc.connect(Sequence, p, n).unwrap();
    let r = emit::report(&doc);
    assert!(r.contains("Pay is followed by db01 — layers do not connect"), "{r}");
    assert!(r.contains("db01 is Node — outside a business view"), "{r}");
    let process = idiom::IDIOMS.iter().find(|i| i.name == "process").unwrap();
    let clean = emit::report(&idiom::built(process));
    assert!(clean.starts_with("ok:"), "{clean}");
    // An ontology idiom is a start, not a schema: the report says what is still to do.
    let link = idiom::IDIOMS.iter().find(|i| i.name == "object-link").unwrap();
    let started = emit::report(&idiom::built(link));
    assert!(started.contains("ontology: Airport has no properties"), "{started}");
}

#[test]
fn a_shape_s_facts_are_declared_by_its_kind_and_a_database_s_are_chosen_from_a_list() {
    for k in ShapeKind::ALL {
        let facts = k.facts();
        for (i, f) in facts.iter().enumerate() {
            assert!(!facts[i + 1..].iter().any(|o| o.key == f.key), "{}: {:?} twice", k.name(), f.key);
            assert!(!f.what.is_empty() && !f.example.is_empty(), "{}: {:?} is not described", k.name(), f.key);
            assert_eq!(f.key, f.key.to_ascii_lowercase());
            // What identifies a thing where it was defined is its rid, and its tags are
            // its tags: a fact of either name would be a second home for one.
            assert!(!["rid", "id", "arn", "tags", "description"].contains(&f.key), "{}: {:?} has a field already", k.name(), f.key);
            for (j, c) in f.choices.iter().enumerate() {
                assert!(!f.choices[j + 1..].contains(c), "{}: {:?} lists {c:?} twice", k.name(), f.key);
                assert_eq!(*c, c.to_ascii_lowercase(), "a choice is lowercase, so a reader of a file has one spelling to write");
            }
        }
        // A plain shape is a picture; an ontology type's metadata are Foundry's own fields.
        if k.is_sketch() || k.layer() == Layer::Ontology {
            assert!(facts.is_empty(), "{} carries nothing by a key", k.name());
        } else {
            assert!(!facts.is_empty(), "{} has nothing to say of itself", k.name());
        }
    }
    let of = |k: ShapeKind, key: &str| *k.facts().iter().find(|f| f.key == key).unwrap();
    assert_eq!(of(Database, "type").choices, DATABASE_TYPES);
    assert_eq!(of(Database, "engine").choices, DATABASE_ENGINES);
    assert!(of(Database, "engine").takes("postgresql") && !of(Database, "engine").takes("postgres"), "one spelling an engine");
    assert!(of(Database, "version").takes("anything at all"), "a typed fact takes what is typed");
    assert_eq!(Database.facts()[0].key, "engine", "what a database's tag says first");
    // What a constraint is weighed by is chosen, so that a check can ask it: how sensitive
    // the data is, and how much the business depends on the application that reaches it.
    // Each is one of a workbench's own lists, and the ontology's is what stands with none.
    assert_eq!(of(Entity, "classification").choices, DATA_CLASSIFICATIONS);
    assert_eq!(of(OntologyApplication, "criticality").choices, CRITICALITY_TIERS);
    assert_eq!((of(Entity, "classification").workbench, of(OntologyApplication, "criticality").workbench), (Some(Own::Classifications), Some(Own::Criticalities)));
    assert!(of(Entity, "classification").takes("regulated") && !of(Entity, "classification").takes("personal data"));
    assert!(of(OntologyApplication, "criticality").takes("tier 1") && !of(OntologyApplication, "criticality").takes("1"));
    for list in Own::ALL {
        assert_eq!(Scheme::default().list(list), list.default());
        assert!(!list.file().ends_with(".json"), "every .json under a workbench is a diagram");
    }
    // No other fact is: a database's engines are the same in every enterprise.
    for k in ShapeKind::ALL {
        for f in k.facts().iter().filter(|f| f.workbench.is_some()) {
            assert!(["classification", "criticality"].contains(&f.key), "{}: {:?}", k.name(), f.key);
            assert_eq!(f.choices, f.workbench.unwrap().default());
        }
    }
    // Neither stands in for the kind's word: a tier ranks a thing and does not say what it is.
    assert!(!of(Entity, "classification").on_line && !of(OntologyApplication, "criticality").on_line);
    // A tier is what the business depends on: an application, a system — which is how a
    // traditional application is drawn — the platform one runs on, and a monolith or a
    // service, drawn with nothing round it. One fact for all five, and no other kind's.
    let tiered = [OntologyApplication, System, PlatformApplication, Monolith, Service];
    for k in tiered {
        assert_eq!(of(k, "criticality"), of(OntologyApplication, "criticality"), "{}", k.name());
    }
    for k in ShapeKind::ALL.into_iter().filter(|k| !tiered.contains(k)) {
        assert!(!k.facts().iter().any(|f| f.key == "criticality"), "{} has a tier of its own", k.name());
    }
    // Where a thing is, is a box; what may reach it, a route. Neither is a fact as well.
    for k in ShapeKind::ALL {
        for said_elsewhere in ["region", "zone", "network", "subnet", "vpc", "account", "security group", "ingress", "egress"] {
            assert!(!k.facts().iter().any(|f| f.key == said_elsewhere), "{}: {said_elsewhere:?} is said by a box or a route", k.name());
        }
    }
}

#[test]
fn a_workbench_s_own_list_is_its_file_s_lines_in_order_and_the_ontology_s_with_none() {
    // A level a line, as written: a comment and a blank passed over, a second mention too.
    let said = Scheme::of(|list| (list == Own::Classifications).then(|| "# ours\n\nOpen\n  Customer Restricted \nOpen\nSecret\n".to_string()));
    assert_eq!(said.classifications, ["Open", "Customer Restricted", "Secret"]);
    assert_eq!(said.criticalities, CRITICALITY_TIERS, "no file, and the ontology's stand");
    // A file that lists nothing says nothing.
    assert_eq!(Scheme::of(|_| Some("# to be agreed\n".to_string())), Scheme::default());
    // The same list read twice is one list: the watch reads it at every change.
    let again = Scheme::of(|list| (list == Own::Classifications).then(|| "Open\nCustomer Restricted\nSecret".to_string()));
    assert!(std::ptr::eq(said.classifications, again.classifications));
    // A fact is chosen from the scheme's list where it is the workbench's, and judged by it.
    let class = *Entity.facts().iter().find(|f| f.key == "classification").unwrap();
    assert_eq!(class.choices_in(&said), said.classifications);
    assert!(class.takes_in(&said, "Secret") && !class.takes_in(&said, "regulated"));
    let engine = Database.facts()[0];
    assert_eq!(engine.choices_in(&said), DATABASE_ENGINES);
    // And the check says the workbench's list, not the ontology's.
    let mut doc = crate::model::Document::default();
    let id = doc.add(Entity, "Customer", 0.0, 0.0);
    doc.element_mut(id).unwrap().set_fact("classification", "regulated");
    assert!(!doc::check(&doc).iter().any(|l| l.contains("not on the list")));
    let listed = doc::check_in(&doc, &said);
    assert!(listed.iter().any(|l| l.contains("the classification of Customer is \"regulated\", which is not on the list") && l.ends_with("Open, Customer Restricted, Secret")), "{listed:?}");
}

#[test]
fn the_rules_say_where_what_is_read_about_a_thing_is_written() {
    // The spec is what a model is given to build a diagram from a description of
    // infrastructure, so the rule has to name each place a thing's details go — and the
    // spelling it uses has to be one the list has.
    let rule = RULES.iter().find(|r| r.starts_with("WHAT A THING IS LIKE IS A FACT")).expect("the rule is there");
    for home in ["facts", "a box", "a route", "source", "rid", "tags", "resource fact"] {
        assert!(rule.contains(home), "the rule does not say {home:?}");
    }
    assert!(rule.contains("postgresql") && DATABASE_ENGINES.contains(&"postgresql"));
    for fact in ["engine", "type", "version", "resource"] {
        assert!(Database.facts().iter().any(|f| f.key == fact), "the rule names a database's {fact}");
    }
    assert!(Node.facts().iter().any(|f| f.key == "instance type") && Topic.facts().iter().any(|f| f.key == "retention"));
    assert!(Routes.facts().iter().any(|f| f.key == "source"));
    assert!(emit::spec()["rules"].as_array().unwrap().iter().any(|r| r == rule));
}

#[test]
fn the_spec_names_a_file_s_fields_as_the_file_writes_them() {
    use crate::model::{Document, Property, Ref};
    // A shape and a line with everything said, written as a file writes them.
    let mut doc = Document::default();
    let a = doc.add(Entity, "order", 0.0, 0.0);
    let b = doc.add(Entity, "line", 40.0, 0.0);
    let r = doc.connect(Identifying, a, b).unwrap();
    {
        let e = doc.element_mut(a).unwrap();
        e.set_fact("table", "sales.orders");
        e.set_tags("env=prod");
        e.rid = Some("ri.example".into());
        e.description = Some("an order".into());
        e.refs = vec![Ref { layer: Layer::Data, id: b }];
        e.properties = vec![Property { column_type: Some("varchar(32)".into()), default: Some("''".into()), primary_key: true, foreign_key: true, unique: true, required: true, description: Some("the key".into()), ..Property::new("id") }];
    }
    {
        let line = doc.relation_mut(r).unwrap();
        line.label = Some("has".into());
        line.set_fact("anything", "kept");
    }
    let written = serde_json::to_value(&doc).unwrap();
    let (shape, line) = (&written["elements"][0], &written["relations"][0]);
    let spec = emit::spec();
    for (of, fields, as_written) in [("element", emit::FILE_ELEMENT, shape), ("attribute", emit::FILE_ATTRIBUTE, &shape["properties"][0]), ("relation", emit::FILE_RELATION, line)] {
        for (name, what) in fields {
            assert!(as_written.get(name).is_some(), "the file has no {name:?} on its {of}: {as_written}");
            assert_eq!(spec["file"][of][name], *what);
        }
    }
    assert_eq!(shape["facts"]["table"], "sales.orders");
    assert_eq!(shape["tags"]["env"], "prod");
    // A kind's name in a file is not always its name here — a route is written `routes` —
    // so the spec gives each one's, and a file written with it opens as that kind.
    assert!(shape["kind"] == "entity" && line["kind"] == "identifying");
    let route = spec["relations"].as_array().unwrap().iter().find(|r| r["kind"] == "route").unwrap();
    assert_eq!(route["file"], "routes");
    for e in spec["elements"].as_array().unwrap() {
        let back: ShapeKind = serde_json::from_value(e["file"].clone()).unwrap();
        assert_eq!(back.slug(), e["kind"]);
    }
    for r in spec["relations"].as_array().unwrap() {
        let back: RelationKind = serde_json::from_value(r["file"].clone()).unwrap();
        assert_eq!(back.name(), r["kind"]);
    }
}

#[test]
fn a_security_group_is_a_box_a_thing_is_in_several_of_and_its_rules_are_routes() {
    assert_eq!((SecurityGroup.layer(), SecurityGroup.is_composite(), SecurityGroup.is_thing()), (Layer::Infrastructure, true, false));
    for guarded in [Node, Database, Storage, Gateway, DataConnection] {
        assert_eq!(holds(SecurityGroup, guarded), Ok("is guarded by"), "{guarded:?}");
    }
    assert!(holds(SecurityGroup, SecurityGroup).unwrap_err().contains("over each other"));
    assert!(holds(SecurityGroup, Network).unwrap_err().contains("inside the network"));
    assert!(holds(SecurityGroup, Dataset).is_err() && holds(SecurityGroup, Transform).is_err() && holds(SecurityGroup, Account).is_err());
    assert_eq!(holds(Network, SecurityGroup), Ok("is defined in"));
    assert_eq!(holds(Account, SecurityGroup), Ok("is provisioned in"));
    assert_eq!(spans(SecurityGroup, Network), Some("spans"));
    // A node is on one network and in as many security groups as are attached to it.
    assert!(holds_alone(Network, Node) && !holds_alone(SecurityGroup, Node));
    // A network is provisioned in one account; a region is used by every account with
    // anything in it, and by every organization, workspace and project the same.
    assert!(holds_alone(Account, Network) && holds_alone(Location, Network) && holds_alone(Location, Location));
    for owner in [Account, Organization, Workspace, Project] {
        assert_eq!(holds(owner, Location), Ok("is used by"), "{owner:?}");
        assert!(!holds_alone(owner, Location), "{owner:?}");
    }
    // It takes no line: what it lets through is a route between the things in it.
    for line in [NetworkLink, Routes, Input, Output, Deploys] {
        assert!(allowed(line, Node, SecurityGroup).is_err() && allowed(line, SecurityGroup, Node).is_err(), "{line:?}");
    }
    assert!(allowed(Routes, Node, SecurityGroup).unwrap_err().contains("a security group"));
    assert!(allowed(Routes, Gateway, Node).is_ok());
    assert_eq!(Routes.facts().iter().map(|f| f.key).collect::<Vec<_>>(), ["protocol", "port", "source", "destination"]);
    // A rule that refuses is said beside the rules with no caller, and is no line.
    assert_eq!(SecurityGroup.facts().iter().map(|f| f.key).take(2).collect::<Vec<_>>(), ["admits", "denies"]);
}

#[test]
fn a_managed_service_is_one_kind_told_apart_by_its_type_and_an_ownership_box_says_what_is_set_on_it() {
    assert_eq!(ManagedService.layer(), Layer::Infrastructure);
    assert_eq!(ManagedService.essential().map(|f| f.key), Some("type"));
    assert!(ManagedService.facts().iter().any(|f| f.key == "type" && f.on_line), "its tag says which service it is");
    // On the network, like a node: linked, and routed to and from.
    for (a, b) in [(Node, ManagedService), (ManagedService, Gateway), (Network, ManagedService)] {
        assert!(allowed(NetworkLink, a, b).is_ok() && allowed(Routes, a, b).is_ok(), "{a:?} {b:?}");
    }
    assert!(allowed(Input, ManagedService, Transform).is_err() && allowed(Replicates, ManagedService, ManagedService).is_err());
    // In the boxes a node is in.
    assert_eq!(holds(Network, ManagedService), Ok("is on"));
    assert_eq!(holds(SecurityGroup, ManagedService), Ok("is guarded by"));
    assert_eq!(holds(Project, ManagedService), Ok("is provisioned in"));
    assert_eq!(holds(Location, ManagedService), Ok("is located in"));
    // Used by an application as a whole; it refers to nothing itself.
    assert_eq!(refers(OntologyApplication, ManagedService), Ok("uses"));
    assert_eq!(refers(PlatformApplication, ManagedService), Ok("uses"));
    assert!(refers(Service, ManagedService).is_err());
    assert!(refers(ManagedService, Entity).unwrap_err().contains("refers to nothing"));
    // What is set on an account, an organization, a workspace or a project as a whole.
    for k in [Account, Organization, Workspace, Project] {
        let keys: Vec<_> = k.facts().iter().map(|f| f.key).collect();
        assert!(["policies", "access", "logs to"].iter().all(|want| keys.contains(want)), "{k:?}: {keys:?}");
    }
}

#[test]
fn a_policy_governs_the_box_it_is_drawn_in_takes_no_line_and_is_told_apart_by_its_type() {
    assert_eq!(Policy.layer(), Layer::Infrastructure);
    assert_eq!(Policy.essential().map(|f| f.key), Some("type"));
    for owner in [Account, Organization, Workspace, Project] {
        assert_eq!(holds(owner, Policy), Ok("governs"));
        assert!(holds_nearest(owner, Policy) && !holds_alone(owner, Policy), "set on the nearest, and on as many as it is attached to");
    }
    for other in [Network, SecurityGroup, Datacenter, Location] {
        assert!(holds(other, Policy).unwrap_err().contains("inside the one it governs"), "{other:?}");
    }
    for line in RelationKind::ALL.into_iter().filter(|r| r.is_specific()) {
        assert!(allowed(line, Policy, Node).is_err() && allowed(line, Node, Policy).is_err(), "{line:?}");
    }
    assert!(allowed(Routes, Node, Policy).unwrap_err().contains("a rule, not a thing on the network"));
    assert!(refers(Policy, Entity).unwrap_err().contains("refers to nothing"));
    assert!(refers(OntologyApplication, Policy).unwrap_err().contains("the node it runs on"));
    // What says which case of the code a shape is: on everything that says its provider.
    for k in ShapeKind::ALL.into_iter().filter(|k| k.facts().iter().any(|f| f.key == "provider")) {
        let keys: Vec<_> = k.facts().iter().map(|f| f.key).collect();
        assert!(keys.contains(&"for each") && keys.contains(&"when"), "{k:?}: {keys:?}");
    }
}

#[test]
fn a_line_s_facts_are_named_once_and_never_shadow_a_field_of_the_sheet() {
    // A fact is a field of the relation's sheet by its key, so a key the sheet already uses
    // would write the look instead of the fact — silently.
    let taken = ["kind", "look", "route", "line", "width", "tail", "head", "end size", "colour", "opacity", "tail label", "label", "head label", "font", "size", "bold", "italic", "text colour", "label band", "label at", "from port", "to port", "elbow", "reverse", "locked", "layer"];
    for r in RelationKind::ALL {
        let facts = r.facts();
        for (i, f) in facts.iter().enumerate() {
            assert!(!taken.contains(&f.key), "{}: {:?} is already a field of the sheet", r.name(), f.key);
            assert!(!facts[i + 1..].iter().any(|o| o.key == f.key), "{}: {:?} twice", r.name(), f.key);
            assert!(!f.what.is_empty() && !f.example.is_empty(), "{}: {:?} is not described", r.name(), f.key);
            assert_eq!(f.key, f.key.to_ascii_lowercase());
        }
        if let Some(e) = r.essential() {
            assert!(facts.contains(&e), "{}'s essential fact is one of its facts", r.name());
        }
    }
    assert_eq!(NetworkLink.facts()[0].key, "bandwidth", "what the infrastructure layer is there to say");
    assert_eq!(NetworkLink.essential().map(|f| f.key), Some("bandwidth"));
    assert!(Identifying.facts().is_empty(), "a relationship's ends are its cardinality: nothing more to carry");
    // A link type's facts are what an export says of one in words and ids. None is written
    // along the line: a description there would cover the shapes either side of it.
    assert_eq!(LinkType.facts().iter().map(|f| f.key).collect::<Vec<_>>(), ["description", "foreign key", "rid"]);
    assert!(LinkType.facts().iter().all(|f| !f.on_line));
    assert!(NetworkLink.facts().iter().all(|f| f.on_line));
}

#[test]
fn references_cross_layers_and_only_layers_and_say_what_they_mean() {
    let says = |a, b| refers(a, b).unwrap_or_else(|why| panic!("{a:?} should refer to {b:?}: {why}"));
    // Two entities relate to each other — a line — and one database stores them both.
    assert_eq!(allowed(NonIdentifying, Entity, Entity), Ok(()));
    // Four steps, each to the layer directly beneath: and that is all of them.
    assert_eq!(says(Task, Service), "realizes");
    assert_eq!(says(Task, MicroUi), "realizes");
    assert_eq!(says(Process, Api), "realizes");
    assert_eq!(says(Api, ObjectType), "applies");
    assert_eq!(says(MicroUi, ObjectType), "applies");
    assert_eq!(says(Service, ActionType), "applies");
    assert_eq!(says(ObjectType, Database), "is embodied by");
    assert_eq!(says(ObjectType, Storage), "is embodied by");
    assert_eq!(says(Database, Entity), "stores");
    assert_eq!(says(Storage, Entity), "stores");
    let mut verbs: Vec<&str> = Vec::new();
    for a in ShapeKind::ALL {
        for b in ShapeKind::ALL {
            if let Ok(verb) = refers(a, b) {
                // Down, to any layer beneath; and past the next one only for a pair named for it.
                assert!(a.layer().is_above(b.layer()), "{a:?} {verb} {b:?} — and that is not beneath it");
                if a.layer().beneath() != Some(b.layer()) {
                    // Where software is deployed, and what it is shipped as; and what the
                    // work of delivery makes. None has anything between to derive it from.
                    // And an ontology application says what it uses on the infrastructure.
                    assert!(matches!(verb, "runs on" | "sits behind" | "is packaged as" | "delivers" | "is kept in") || (matches!(a, OntologyApplication | PlatformApplication) && verb == "uses"), "{a:?} {verb} {b:?} skips a layer: name it here when it is meant");
                }
                if !verbs.contains(&verb) {
                    verbs.push(verb);
                }
            }
        }
    }
    verbs.sort();
    assert_eq!(verbs, ["applies", "delivers", "is constructed by", "is embodied by", "is kept in", "is packaged as", "outputs", "realizes", "runs on", "sits behind", "stores", "uses"], "a verb a step down the stack — on the two steps a transform is part of, its own — two for where software is deployed, one for what it is shipped as, one for where an application's source is kept, and one for what the work of delivery makes");
    // Application qua deployment: software runs on a node and sits behind a gateway, said
    // straight to the infrastructure. A function runs on a node too.
    for software in [Service, Microservice, Monolith, Serverless, Api, MicroUi] {
        assert_eq!((says(software, Node), says(software, Gateway)), ("runs on", "sits behind"), "{software:?}");
        assert!(refers(software, Database).unwrap_err().contains("derived"), "{software:?}: what keeps its data is still reached through the object type");
    }
    assert_eq!(says(Function, Node), "runs on", "this function runs on a lambda");
    assert!(refers(Function, Database).unwrap_err().contains("node"));
    assert_eq!((read_back("runs on"), read_back("sits behind")), (Some("runs"), Some("is in front of")));
    assert!(refers(Task, Node).is_err() && refers(ObjectType, Node).is_err() && refers(ExternalSystem, Node).is_err(), "only software is deployed");
    assert_eq!(says(Transform, Entity), "outputs");
    assert_eq!(says(ObjectType, Transform), "is constructed by");
    assert_eq!(read_back("is constructed by"), Some("constructs"), "the transform constructs the object type");
    // What skips a layer was a reference once and is derived now: the reason says which way to go.
    assert!(refers(Service, Entity).unwrap_err().contains("derived"), "nor to its tables");
    assert!(refers(Task, ObjectType).unwrap_err().contains("derived"), "nor work to the ontology");
    assert!(refers(ObjectType, Entity).unwrap_err().contains("derived"), "nor an object type to its entity");
    assert!(refers(Topic, Node).unwrap_err().contains("topic"), "and a topic refers to nothing");
    // Never within a layer, never from or to a picture or a box, never from the ground up.
    // Never within a layer, never from or to a picture or a box, never from the ground up.
    for a in ShapeKind::ALL {
        for b in ShapeKind::ALL {
            let r = refers(a, b);
            if a.layer() == b.layer() || !a.is_thing() || !b.is_thing() || a.layer() == Layer::Data {
                assert!(r.is_err(), "{a:?} → {b:?} should be refused");
            }
            match r {
                Ok(verb) => assert!(!verb.is_empty() && verb == verb.to_lowercase(), "{a:?} → {b:?}: a verb, to read aloud"),
                Err(why) => assert!(why.len() > 20, "{a:?} → {b:?}: {why:?} teaches nothing"),
            }
        }
    }
    assert!(refers(Entity, Entity).unwrap_err().contains("line"), "on one layer, the answer is a line");
    assert!(refers(Entity, Database).unwrap_err().contains("lowest"), "the reference runs the other way: down");
    assert!(refers(ObjectType, Node).unwrap_err().contains("database"), "a refusal says what it does refer to");
    // A line and a reference are never both the answer for a pair. A layer's line, that
    // is: a frame's reference line is the reference, drawn, and no second answer.
    for a in ShapeKind::ALL {
        for b in ShapeKind::ALL {
            let line = RelationKind::ALL.iter().any(|r| r.layer().is_some() && allowed(*r, a, b).is_ok());
            assert!(!(line && refers(a, b).is_ok()), "{a:?} and {b:?} can be both joined and referred");
        }
    }
    // A kind that can refer to nothing says so once, in words about itself.
    assert!(refers_to_nothing(Entity).unwrap().contains("lowest"));
    assert!(refers_to_nothing(Node).unwrap().contains("store"));
    assert!(refers_to_nothing(Event).unwrap().contains("event"));
    assert_eq!(refers_to_nothing(Database), None);
    assert_eq!(refers_to_nothing(Service), None);
    for k in ShapeKind::ALL {
        assert_eq!(refers_to_nothing(k).is_some(), !ShapeKind::ALL.iter().any(|d| refers(k, *d).is_ok()), "{}", k.name());
    }
    // Every layer but the ground has something to say about another.
    for l in Layer::FIVE {
        let refers_out = ShapeKind::ALL.iter().any(|a| a.layer() == l && ShapeKind::ALL.iter().any(|b| refers(*a, *b).is_ok()));
        assert_eq!(refers_out, l != Layer::Data, "{}", l.name());
    }
}

#[test]
fn the_relations_run_family_by_family_with_the_plain_link_last() {
    // The picker and the palette put a heading wherever the family changes, so a family
    // split across ALL would be headed twice — and its halves read as two families.
    let order: Vec<usize> = RelationKind::ALL.iter().map(|r| Family::ALL.iter().position(|f| *f == r.family()).unwrap()).collect();
    assert!(order.windows(2).all(|w| w[0] <= w[1]), "ALL is out of family order: {order:?}");
    assert_eq!(RelationKind::ALL.last(), Some(&Link), "the one that says nothing, last");
    // And family by family is layer by layer, in the layers' own order.
    let layers: Vec<Layer> = RelationKind::ALL.iter().filter_map(|r| r.layer()).collect();
    assert!(layers.windows(2).all(|w| w[0] <= w[1]), "the lines are out of layer order");
}

#[test]
fn a_shape_suggests_its_specific_lines_and_not_what_fans_out() {
    let s = suggestions(ObjectType, View::Ontology);
    assert!(s.contains(&(Implements, Interface)) && s.contains(&(LinkType, ObjectType)));
    assert!(s.iter().all(|(r, k)| r.is_specific() && allowed(*r, ObjectType, *k).is_ok()), "only allowed, specific lines");
    let s = suggestions(Service, View::Application);
    assert!(s.contains(&(Publishes, Topic)) && s.contains(&(Subscribes, Topic)));
    // A request reaches six kinds of software, and is offered below with the rest.
    assert!(s.iter().all(|(r, _)| *r != Request && *r != Stream));
    assert_eq!(suggestions(Monolith, View::Application), s, "a monolith suggests what a service does");
    // A network link reaches everything on the layer: allowed, offered below, not suggested.
    assert!(suggestions(Node, View::Infrastructure).iter().all(|(r, _)| *r != NetworkLink));
    assert!(suggestions(Box, View::Freeform).is_empty() && suggestions(Note, View::Data).is_empty(), "a plain shape has nothing to suggest");
    assert!(suggestions(Role, View::Business).is_empty(), "and a lane takes no lines");
}

#[test]
fn every_verb_a_reference_can_say_reads_back_from_the_other_end() {
    for src in ShapeKind::ALL {
        for dst in ShapeKind::ALL {
            if let Ok(verb) = refers(src, dst) {
                assert!(read_back(verb).is_some(), "{} {verb} {} — and read from the {}'s end?", src.name(), dst.name(), dst.name());
            }
        }
    }
    assert_eq!(read_back("stores"), Some("is stored in"), "infrastructure stores data: data is stored in infrastructure");
}

#[test]
fn what_skips_a_layer_is_derived_from_the_steps_between_and_from_nothing_else() {
    let step = |a, b| refers(a, b).unwrap();
    let (realizes, applies, embodied, stores) = (step(Task, Api), step(Api, ObjectType), step(ObjectType, Database), step(Database, Entity));
    assert_eq!(derived(embodied, stores), Some("is backed by"), "an object type, and the entity under its database");
    assert_eq!(derived(applies, embodied), Some("uses"), "software, and the database under its object type");
    assert_eq!(derived(realizes, applies), Some("concerns"), "work, and the object type under its software");
    assert_eq!(derived("uses", stores), Some("reads and writes"), "and once more down, from what was derived");
    assert_eq!(derived(stores, embodied), None, "the chain runs one way: down");
    // A business is supported by its infrastructure: through the software that does the work.
    assert_eq!((derived(realizes, step(Api, Node)), derived(realizes, step(Api, Gateway))), (Some("is supported by"), Some("is supported by")));
    assert_eq!(read_back("is supported by"), Some("supports"));
    assert!(refers(Task, Node).is_err() && refers(Process, Gateway).is_err(), "derived, and so not said as well");
    // And by what its software uses, to the data under that: a high-level picture draws a
    // process to the database and the entity it depends on, the software left out.
    assert_eq!(derived(realizes, "uses"), Some("is supported by"), "work, and the database its software uses");
    assert_eq!(derived("concerns", "is backed by"), Some("concerns"), "work, and the entity behind the object type it concerns");
    assert!(refers(Task, Database).is_err() && refers(Process, Entity).is_err(), "derived, and so not said as well");
    // Everything derived reads back from its far end, as a reference does.
    for verb in ["is backed by", "uses", "concerns", "reads and writes", "is supported by"] {
        assert!(read_back(verb).is_some(), "{verb}, and from the other end?");
        // But for what an ontology application uses, which it may say outright.
        assert!(ShapeKind::ALL.iter().all(|a| ShapeKind::ALL.iter().all(|b| refers(*a, *b) != Ok(verb) || (matches!(a, OntologyApplication | PlatformApplication) && verb == "uses"))), "{verb} is derived, and never a reference of its own");
    }
}

#[test]
fn a_line_is_drawn_by_what_kind_of_tie_it_is_and_no_two_kinds_a_pair_may_take_look_alike() {
    // The line is the tie, for every kind: nothing is dashed or dotted for its own sake.
    for r in RelationKind::ALL {
        assert_eq!(r.notation().line, r.tie().line(), "{}", r.name());
    }
    assert_eq!((Tie::Holds.line(), Tie::Loose.line(), Tie::Leans.line()), (LineStyle::Solid, LineStyle::Dashed, LineStyle::Dotted));
    assert_eq!((Request.tie(), Publishes.tie(), Subscribes.tie()), (Tie::Holds, Tie::Loose, Tie::Leans), "it waits; it does not; it depends");
    assert_eq!((Identifying.tie(), NonIdentifying.tie()), (Tie::Holds, Tie::Loose));
    assert_eq!((Sequence.tie(), Trigger.tie()), (Tie::Holds, Tie::Loose));
    // An action's five effects are five ends: filled makes or joins, hollow touches or undoes.
    let heads: Vec<End> = [Creates, Modifies, Deletes, Links, Unlinks].iter().map(|r| r.notation().head).collect();
    assert_eq!(heads, [End::Arrow, End::Open, End::Circle, End::Diamond, End::HollowDiamond]);
    // What carries is heavier; everything else is the fine line.
    for r in RelationKind::ALL {
        assert_eq!(r.notation().width, if matches!(r, NetworkLink | Stream) { 2 } else { 1 }, "{}", r.name());
    }
    // And the point of it: wherever two specific kinds may both join a pair of things — so
    // that a reader could be looking at either — they are not drawn the same.
    let look = |r: RelationKind| { let n = r.notation(); (n.line, n.tail, n.head, n.width) };
    for a in ShapeKind::ALL {
        for b in ShapeKind::ALL {
            let may: Vec<RelationKind> = RelationKind::ALL.into_iter().filter(|r| r.is_specific() && allowed(*r, a, b).is_ok()).collect();
            for (i, x) in may.iter().enumerate() {
                for y in &may[i + 1..] {
                    assert_ne!(look(*x), look(*y), "{} and {} look alike between {} and {}", x.name(), y.name(), a.name(), b.name());
                }
            }
        }
    }
}

#[test]
fn a_frame_draws_what_crosses_layers_as_a_line_and_the_line_says_what_the_layers_would() {
    // Said outright: the reference, drawn — and drawn from either end, read the way it runs.
    ok(Refers, Service, ObjectType);
    ok(Refers, ObjectType, Service);
    assert_eq!(says(Service, ObjectType), Ok(Said { verb: "applies", derived: false }));
    assert_eq!(says(ObjectType, Service), Ok(Said { verb: "is applied by", derived: false }));
    assert_eq!(says(Api, Node), Ok(Said { verb: "runs on", derived: false }), "where software is deployed is said");
    // What follows from references in a row, by way of a kind that need not be drawn.
    assert_eq!(says(Service, Database), Ok(Said { verb: "uses", derived: true }), "through an object type");
    assert_eq!(says(Database, Service), Ok(Said { verb: "is used by", derived: true }));
    assert_eq!(says(ObjectType, Entity), Ok(Said { verb: "is backed by", derived: true }));
    assert_eq!(says(Service, Entity), Ok(Said { verb: "reads and writes", derived: true }), "two layers left out");
    assert_eq!(says(Task, ObjectType), Ok(Said { verb: "concerns", derived: true }));
    assert_eq!(says(Process, Node), Ok(Said { verb: "is supported by", derived: true }));
    // Business to data, three layers apart: the services and the object types left out.
    assert_eq!(says(Process, Database), Ok(Said { verb: "is supported by", derived: true }));
    assert_eq!(says(Task, Dataset), Ok(Said { verb: "is supported by", derived: true }));
    assert_eq!(says(Task, Entity), Ok(Said { verb: "concerns", derived: true }), "four layers: business to data");
    assert_eq!(says(Entity, Process), Ok(Said { verb: "is the concern of", derived: true }));
    ok(Derived, Process, Entity);
    ok(Derived, Service, Database);
    ok(Derived, Entity, Service);
    // Each of the two lines is for its own case, and the refusal names the other.
    assert!(allowed(Refers, Service, Database).unwrap_err().contains("derived line"));
    assert!(allowed(Derived, Service, ObjectType).unwrap_err().contains("reference"));
    // What the layers cannot say, a frame cannot: the reason is the reference's own.
    assert_eq!(says(Event, Entity).err(), refers(Event, Entity).err());
    assert!(says(Topic, Node).unwrap_err().contains("topic"));
    no(Refers, Event, Entity);
    no(Derived, Event, Entity);
    // Never within a layer — that is the layer's own lines — and never to a note or a box.
    for l in Layer::FIVE {
        for a in ShapeKind::ALL.into_iter().filter(|k| k.layer() == l) {
            assert_eq!((allowed(Refers, a, a), allowed(Derived, a, a)), (Err(l.lines()), Err(l.lines())), "{a:?}");
        }
    }
    assert!(allowed(Refers, Note, Service).unwrap_err().contains("plain link"));
    assert!(says(Schema, Database).is_err() && says(Service, System).is_err());
    // A pair takes one of the two or neither, and whatever is said one way is said the other.
    for a in ShapeKind::ALL {
        for b in ShapeKind::ALL {
            assert!(!(allowed(Refers, a, b).is_ok() && allowed(Derived, a, b).is_ok()), "{a:?} → {b:?} is both said and derived");
            assert_eq!(says(a, b).is_ok(), says(b, a).is_ok(), "{a:?} and {b:?} read one way only");
            if let Err(why) = says(a, b) {
                assert!(why.len() > 20, "{a:?} → {b:?}: {why:?} teaches nothing");
            }
        }
    }
}

#[test]
fn what_a_frame_derives_of_two_kinds_is_the_same_by_every_chain_and_never_said_as_well() {
    // `says` takes the first chain it finds. That is only an answer if every chain between
    // two kinds comes to the same verb — and if nothing derived is also a reference, which
    // would be the same thing said twice.
    let things: Vec<ShapeKind> = ShapeKind::ALL.into_iter().filter(|k| k.is_thing()).collect();
    for a in &things {
        for b in &things {
            let mut verbs: Vec<&str> = things.iter().filter_map(|m| derived(said_down(*a, *m)?.0, said_down(*m, *b)?.0)).collect();
            verbs.dedup();
            assert!(verbs.len() <= 1, "{a:?} → {b:?} is derived two ways: {verbs:?}");
            // The one pair said and derived: what an ontology application uses — and there
            // the two are the same verb, so they cannot disagree.
            assert!(verbs.is_empty() || refers(*a, *b).is_err() || (*a == OntologyApplication && refers(*a, *b).ok() == verbs.first().copied()), "{a:?} → {b:?} is said, and derived as well: {verbs:?}");
            assert_eq!(said_down(*a, *b).filter(|(_, d)| *d).map(|(v, _)| v), verbs.first().copied().filter(|_| refers(*a, *b).is_err()));
        }
    }
}

#[test]
fn a_frame_is_offered_every_layer_s_kinds_and_between_two_things_only_the_lines_that_could_join_them() {
    for k in ShapeKind::ALL {
        assert_eq!(View::Frame.shows(k), !k.is_sketch() || k.is_annotation() || k == Grouping, "{}", k.name());
    }
    assert_eq!((View::Frame.kind(), View::Frame.name(), View::Frame.badge().as_str()), ("frame", "frame", "frame"));
    assert_eq!(View::parse("frame"), Some(View::Frame));
    assert!(!View::Frame.is_architecture() && View::Frame.layer().is_none(), "it is on no one layer");
    assert_eq!(View::Frame.layers(), Layer::FIVE);
    // The two lines that cross are a frame's, and on no layer's menu.
    for v in View::FIVE.into_iter().chain([View::Freeform]) {
        assert!(!v.offers(Refers) && !v.offers(Derived), "{}", v.name());
        assert!(!v.offers_between(Refers, Service, ObjectType), "{}", v.name());
    }
    // Between two things of one layer, that layer's lines; between two layers, the two
    // that cross; and the plain link either way.
    let offered = |a, b| RelationKind::ALL.into_iter().filter(|r| View::Frame.offers_between(*r, a, b)).collect::<Vec<_>>();
    assert_eq!(offered(Service, Database), [Refers, Derived, Link]);
    assert_eq!(offered(Entity, Entity), [Identifying, NonIdentifying, Subtype, Link]);
    assert_eq!(offered(Service, Api), [Request, Publishes, Subscribes, Stream, Link]);
    // Drawn dashed, as the planes draw what is derived; a reference solid.
    assert_eq!((Refers.notation().line, Derived.notation().line), (LineStyle::Solid, LineStyle::Dashed));
    assert!(Refers.layer().is_none() && Derived.layer().is_none(), "they belong to no layer: they cross");
}

#[test]
fn an_account_an_organization_a_workspace_and_a_project_nest_and_what_is_in_one_is_provisioned_in_it() {
    // Foundry: an enrollment is an account, and under it organization, workspace, project.
    assert_eq!(holds(Account, Organization), Ok("is part of"));
    assert_eq!(holds(Organization, Workspace), Ok("is part of"));
    assert_eq!(holds(Workspace, Project), Ok("is part of"));
    // AWS: an organization has its accounts in it. So the two hold each other.
    assert_eq!(holds(Organization, Account), Ok("is part of"));
    // A level may be left out, and one of a kind is part of another of it.
    assert_eq!(holds(Account, Project), Ok("is part of"));
    assert_eq!(holds(Organization, Project), Ok("is part of"));
    assert_eq!(holds(Account, Workspace), Ok("is part of"));
    for b in [Organization, Workspace, Project] {
        assert_eq!(holds(b, b), Ok("is part of"), "{b:?}");
        // What is kept, run and connected there is provisioned in it — a dataset in a
        // project, as a database in an account.
        for k in [Node, Database, Storage, Gateway, DataConnection, Transform, Network] {
            assert_eq!(holds(b, k), Ok("is provisioned in"), "{k:?} in {b:?}");
        }
        assert_eq!(holds(b, Location), Ok("is used by"));
        assert!(holds(b, Datacenter).is_err() && holds(Location, b).is_err() && holds(Datacenter, b).is_err() && holds(Network, b).is_err(), "{b:?}");
        assert!(holds(b, External).is_err(), "somebody else's network is outside every box of yours");
        assert_eq!(spans(Network, b), Some("spans"));
        assert_eq!(spans(b, Location), Some("spans"));
        // A box is not on the network: no line of the layer ends on one.
        for r in [NetworkLink, Routes, Input, Output] {
            assert!(allowed(r, b, Node).is_err() && allowed(r, Storage, b).is_err(), "{r:?} / {b:?}");
        }
        assert!(refers(b, Entity).is_err() && refers(ObjectType, b).is_err(), "a box refers to nothing and is referred to by nothing");
    }
    // The smaller is not around the larger, and the reason says which way round to draw them.
    assert!(holds(Project, Workspace).unwrap_err().contains("innermost"));
    assert!(holds(Project, Account).is_err() && holds(Workspace, Organization).unwrap_err().contains("inside it") && holds(Workspace, Account).is_err());
}

#[test]
fn a_data_connection_is_networked_to_the_source_and_feeds_the_sync_and_a_transform_writes_its_dataset() {
    // To the system it reads: a link, or a route it starts.
    ok(NetworkLink, DataConnection, Database);
    ok(NetworkLink, Gateway, DataConnection);
    ok(Routes, DataConnection, Database);
    assert_eq!(holds(Network, DataConnection), Ok("is on"));
    assert_eq!(holds(Account, DataConnection), Ok("is provisioned in"));
    // What it reads goes to the transform that syncs it — or straight to the dataset landed.
    ok(Input, DataConnection, Transform);
    ok(Output, DataConnection, Storage);
    // A transform writes the dataset it builds, in the storage or the database that keeps it.
    ok(Output, Transform, Storage);
    ok(Output, Transform, Database);
    // And that is all an output is: what one transform hands the next is an input, and
    // nothing but a transform or a connection writes.
    assert!(allowed(Output, Transform, Transform).unwrap_err().contains("input line"));
    assert!(allowed(Output, Transform, Node).unwrap_err().contains("where data is kept"));
    assert!(allowed(Output, Storage, Transform).is_err() && allowed(Output, Storage, Storage).is_err() && allowed(Output, Node, Storage).is_err());
    assert!(allowed(Input, Transform, Storage).is_err(), "an input is into a transform; out of one is an output");
    // It keeps nothing, so it refers to nothing; the dataset written is what stores.
    assert!(refers(DataConnection, Entity).unwrap_err().contains("a data connection"));
    assert_eq!(refers(Storage, Entity), Ok("stores"));
    assert_eq!(refers(ObjectType, Storage), Ok("is embodied by"));
    // A pipeline reads as one: storage, transform, storage — and the picker's first
    // choice from a transform to a storage is the output.
    assert_eq!(allowed_kinds(Transform, Storage).first(), Some(&Output));
    assert_eq!(allowed_kinds(Storage, Transform).first(), Some(&Input));
    // A dataset is what a transform writes and the next reads: dataset, transform, dataset.
    ok(Output, Transform, Dataset);
    ok(Output, DataConnection, Dataset);
    ok(Input, Dataset, Transform);
    assert_eq!(allowed_kinds(Transform, Dataset).first(), Some(&Output));
    assert_eq!(allowed_kinds(Dataset, Transform).first(), Some(&Input));
    assert!(allowed(Output, Dataset, Dataset).is_err() && allowed(Input, Dataset, Dataset).is_err(), "between two datasets is the transform that builds one from the other");
    // It is data, not a thing on the network — and not the storage it sits in.
    for r in [NetworkLink, Routes] {
        assert!(allowed(r, Node, Dataset).unwrap_err().contains("not on the network") && allowed(r, Dataset, Storage).is_err(), "{r:?}");
    }
    assert!(holds(Network, Dataset).unwrap_err().contains("not on the network"));
    for b in [Account, Organization, Workspace, Project] {
        assert_eq!(holds(b, Dataset), Ok("is provisioned in"), "{b:?}");
    }
    // What it holds is on the data layer, and the ontology rests on it.
    assert_eq!(refers(Dataset, Entity), Ok("stores"));
    assert_eq!(refers(ObjectType, Dataset), Ok("is embodied by"));
    assert!(refers(Api, Dataset).is_err(), "software applies the ontology; it does not reach under it");
}

#[test]
fn a_database_or_a_storage_is_replicated_to_another_of_the_same_and_to_nothing_else() {
    // From the source to the copy, and the most specific line there is between the two.
    ok(Replicates, Database, Database);
    ok(Replicates, Storage, Storage);
    // And it is the line offered first between two of a kind, before the network link.
    assert_eq!(allowed_kinds(Database, Database)[..2], [Replicates, NetworkLink]);
    assert_eq!(allowed_kinds(Storage, Storage).first(), Some(&Replicates));
    assert_eq!(allowed_kinds(Database, Storage).first(), Some(&NetworkLink));
    // A route still cannot start at a database: a copy is not traffic it starts.
    assert!(allowed(Routes, Database, Database).is_err());
    // A copy into storage is a backup, and says where to say that.
    assert!(allowed(Replicates, Database, Storage).unwrap_err().contains("backup fact"));
    assert!(allowed(Replicates, Storage, Database).unwrap_err().contains("transform"));
    assert!(allowed(Replicates, Dataset, Dataset).unwrap_err().contains("output line"));
    // Nothing that computes or carries is replicated, and a box takes no such line.
    for k in [Node, Gateway, Network, External, Transform, Artifact, Repository, DataConnection] {
        assert!(allowed(Replicates, k, Database).is_err() && allowed(Replicates, Database, k).is_err(), "{k:?}");
    }
    for b in [SecurityGroup, Account, Location, Project] {
        assert!(allowed(Replicates, Database, b).unwrap_err().contains("a box around what is in it"), "{b:?}");
    }
    // It says what the copy is for, along the line.
    let keys: Vec<&str> = Replicates.facts().iter().map(|f| f.key).collect();
    assert_eq!(keys, ["mode", "role"]);
    assert!(Replicates.facts().iter().all(|f| f.on_line));
}

#[test]
fn the_replica_idiom_is_a_copy_joined_to_its_source_with_the_nodes_routed_to_each() {
    let i = idiom::find("replica").expect("the idiom is there");
    assert_eq!(i.view, View::Infrastructure);
    let tab = idiom::build(i);
    let doc = tab.layers.iter().find(|d| d.metadata.view == View::Infrastructure).unwrap();
    assert!(doc.lint().is_empty());
    let name = |id| doc.element(id).unwrap().label.as_str();
    let copies: Vec<(&str, &str)> = doc.relations.iter().filter(|r| r.kind == Replicates).map(|r| (name(r.from), name(r.to))).collect();
    assert_eq!(copies, [("Orders DB", "Orders DB replica")], "from the source to the copy");
    // Each database is routed to and neither starts a route.
    for r in doc.relations.iter().filter(|r| r.kind == Routes) {
        assert_eq!((doc.element(r.from).unwrap().kind, doc.element(r.to).unwrap().kind), (Node, Database));
    }
    assert!(doc.relations.iter().any(|r| r.kind == Routes && name(r.to) == "Orders DB replica"), "something reads the copy");
}

#[test]
fn a_security_group_says_the_rules_whose_callers_are_not_drawn_and_still_takes_no_line() {
    let admits = SecurityGroup.facts().iter().find(|f| f.key == "admits").expect("the fact is declared");
    assert!(!admits.on_line, "a rule is words under the box, never its tag");
    assert!(admits.what.contains("a rule whose caller is drawn is a route"));
    for line in [Routes, NetworkLink, Replicates] {
        assert!(allowed(line, SecurityGroup, Database).is_err() && allowed(line, Node, SecurityGroup).is_err(), "{line:?}");
    }
    assert!(RULES.iter().any(|r| r.starts_with("A COPY IS REPLICATED; A RULE WITH NO CALLER IS A FACT")));
}

#[test]
fn an_artifact_is_deployed_to_a_node_or_installed_into_a_project_and_delivery_is_the_business_s() {
    // Where a built thing lands: the node it runs on, or the project it is installed into
    // — the one line that ends on a box.
    ok(Deploys, Artifact, Node);
    ok(Deploys, Artifact, Project);
    assert_eq!(allowed_kinds(Artifact, Project).first(), Some(&Deploys));
    assert_eq!(allowed_kinds(Artifact, Node).first(), Some(&Deploys));
    // Into the project, and not into the boxes round it; and to nothing that only keeps
    // or carries.
    for b in [Account, Organization, Workspace] {
        assert!(allowed(Deploys, Artifact, b).unwrap_err().contains("into a project"), "{b:?}");
    }
    for k in [Database, Storage, Dataset, Gateway, Network, Transform, Artifact] {
        assert!(allowed(Deploys, Artifact, k).is_err(), "{k:?}");
    }
    // Only an artifact is deployed, and a project takes no other line.
    assert!(allowed(Deploys, Transform, Node).unwrap_err().contains("only an artifact"));
    assert!(allowed(Deploys, Node, Project).is_err() && allowed(Deploys, Project, Artifact).is_err());
    for r in [NetworkLink, Routes, Input, Output] {
        assert!(allowed(r, Node, Project).is_err() && allowed(r, Artifact, Project).is_err(), "{r:?}");
        // It is no part of the network or of a pipeline's data.
        assert!(allowed(r, Artifact, Node).unwrap_err().contains("deploys line") && allowed(r, Transform, Artifact).is_err(), "{r:?}");
    }
    // It is kept in a project or an account, and not on a network.
    assert_eq!(holds(Project, Artifact), Ok("is provisioned in"));
    assert_eq!(holds(Account, Artifact), Ok("is provisioned in"));
    assert!(holds(Network, Artifact).unwrap_err().contains("not on the network"));
    // Delivery is work, on the business layer: the process and the task say what they make.
    assert_eq!(refers(Process, Artifact), Ok("delivers"));
    assert_eq!(refers(Task, Artifact), Ok("delivers"));
    // And software says what it is shipped as — every kind of it that runs on a node.
    for k in [Service, Microservice, Monolith, Serverless, Api, MicroUi] {
        assert_eq!(refers(k, Artifact), Ok("is packaged as"), "{k:?}");
        assert_eq!(refers(k, Node), Ok("runs on"));
    }
    // An artifact itself refers to nothing, and the ontology does not rest on one.
    assert!(refers(Artifact, Entity).unwrap_err().contains("built thing") && refers(ObjectType, Artifact).is_err() && refers(Event, Artifact).is_err());
    assert_eq!((read_back("delivers"), read_back("is packaged as")), (Some("is delivered by"), Some("packages")));
}


#[test]
fn an_ontology_application_is_a_box_of_its_parts_and_as_a_whole_refers_to_the_ontology_and_the_infrastructure() {
    // Qua grouping: a box on the application layer, and what is drawn in it is part of it.
    assert_eq!((OntologyApplication.layer(), OntologyApplication.is_composite()), (Layer::Application, true));
    for part in [Serverless, Api, Service, Microservice, MicroUi, Topic, OntologyApplication] {
        assert_eq!(holds(OntologyApplication, part), Ok("is part of"), "{part:?}");
    }
    assert_eq!(holds(System, OntologyApplication), Ok("is part of"), "an application is in a system");
    assert!(holds(OntologyApplication, System).unwrap_err().contains("inside the system"));
    assert!(holds(OntologyApplication, ExternalSystem).unwrap_err().contains("not yours"));
    assert!(holds(OntologyApplication, Node).is_err(), "a box holds its own layer");
    // A box takes no lines: what is inside it does.
    for r in [Request, Publishes, Subscribes, Stream] {
        assert!(allowed(r, OntologyApplication, Api).unwrap_err().contains("inside it"), "{r:?}");
        no(r, Serverless, OntologyApplication);
        no(r, PlatformApplication, Service);
        no(r, OntologyApplication, PlatformApplication);
    }
    // Qua whole: the two boxes that are things, and no other.
    for k in ShapeKind::ALL {
        assert_eq!(k.is_thing(), !k.is_sketch() && (!k.is_composite() || matches!(k, OntologyApplication | PlatformApplication)), "{}", k.name());
    }
    // To anything on the ontology and infrastructure layers, each pair with its verb.
    for k in ShapeKind::ALL.into_iter().filter(|k| k.is_thing()) {
        match k.layer() {
            Layer::Ontology => assert_eq!(refers(OntologyApplication, k), Ok("applies"), "{k:?}"),
            // But a policy: it governs the box it is in, and an application by running there.
            Layer::Infrastructure => assert_eq!(refers(OntologyApplication, k).is_ok(), k != Policy, "{k:?}"),
            _ => assert!(refers(OntologyApplication, k).is_err(), "{k:?}"),
        }
    }
    assert_eq!((refers(OntologyApplication, Node), refers(OntologyApplication, Gateway), refers(OntologyApplication, Artifact)), (Ok("runs on"), Ok("sits behind"), Ok("is packaged as")));
    assert_eq!(refers(OntologyApplication, Repository), Ok("is kept in"));
    for k in [Database, Storage, Dataset, DataConnection, Transform, External] {
        assert_eq!(refers(OntologyApplication, k), Ok("uses"), "{k:?}");
    }
    // Never to the data: only the infrastructure has it, and the reason says where to turn.
    assert!(refers(OntologyApplication, Entity).unwrap_err().contains("no direct access to data"));
    assert_eq!(says(OntologyApplication, Entity), Ok(Said { verb: "reads and writes", derived: true }));
    assert!(refers(OntologyApplication, Network).is_err() && refers(OntologyApplication, Task).is_err(), "nor to a box, nor up");
    assert_eq!((refers(Task, OntologyApplication), refers(Process, OntologyApplication)), (Ok("realizes"), Ok("realizes")));
    assert_eq!(read_back("is kept in"), Some("keeps"));
    assert_eq!(refers_to_nothing(OntologyApplication), None);
    // The repository is the application's, as a whole: a part of it, and software on its
    // own, are told to refer from the application.
    for software in [Service, Microservice, Monolith, Serverless, Api, MicroUi] {
        assert!(refers(software, Repository).unwrap_err().contains("as a whole"), "{software:?}");
    }
    // Every other box still refers to nothing and is referred to by nothing.
    assert!(refers(System, Repository).is_err() && refers(Task, System).is_err() && refers(Task, Role).is_err());
    // What follows: the work is supported by the node the application runs on, and what an
    // application uses it may say outright — where a service's is derived.
    assert_eq!(says(Task, Node), Ok(Said { verb: "is supported by", derived: true }));
    assert_eq!(says(OntologyApplication, Database), Ok(Said { verb: "uses", derived: false }));
    assert_eq!(says(Service, Database), Ok(Said { verb: "uses", derived: true }));
    assert_eq!(says(Repository, OntologyApplication), Ok(Said { verb: "keeps", derived: false }));
    ok(Refers, OntologyApplication, Repository);
}

#[test]
fn a_platform_application_is_the_box_an_application_runs_on_and_refers_to_the_infrastructure_only() {
    // On the application layer, beside what runs on it — so that is said by position.
    assert_eq!((PlatformApplication.layer(), PlatformApplication.is_composite()), (Layer::Application, true));
    assert_eq!(holds(PlatformApplication, OntologyApplication), Ok("runs on"));
    assert_eq!(holds(PlatformApplication, Serverless), Ok("runs on"));
    assert_eq!(holds(PlatformApplication, PlatformApplication), Ok("is part of"));
    assert_eq!(holds(System, PlatformApplication), Ok("is part of"));
    assert!(holds(OntologyApplication, PlatformApplication).unwrap_err().contains("inside the platform"));
    assert!(holds(PlatformApplication, System).is_err() && holds(PlatformApplication, ExternalSystem).is_err());
    // One layer, so never a reference between the two.
    assert!(refers(OntologyApplication, PlatformApplication).unwrap_err().contains("same layer"));
    // As a whole: the infrastructure, each pair with its verb, and nothing else.
    for k in ShapeKind::ALL.into_iter().filter(|k| k.is_thing()) {
        assert_eq!(refers(PlatformApplication, k).is_ok(), k.layer() == Layer::Infrastructure && k != Policy, "{k:?}");
        assert_eq!(refers(PlatformApplication, k).ok(), refers(OntologyApplication, k).ok().filter(|_| k.layer() == Layer::Infrastructure), "{k:?}: what an application says of it");
    }
    assert_eq!((refers(PlatformApplication, Node), refers(PlatformApplication, Dataset)), (Ok("runs on"), Ok("uses")));
    for k in [ObjectType, ActionType, Function, Entity] {
        assert!(refers(PlatformApplication, k).unwrap_err().contains("infrastructure layer only"), "{k:?}");
    }
    assert!(refers(Task, PlatformApplication).is_err(), "work is realized by the application, not by what hosts it");
    assert_eq!(refers_to_nothing(PlatformApplication), None);
}

#[test]
fn a_repository_is_on_the_network_and_refers_to_nothing() {
    assert_eq!(Repository.layer(), Layer::Infrastructure);
    // It answers, like a storage.
    ok(NetworkLink, Node, Repository);
    ok(NetworkLink, Repository, Gateway);
    ok(Routes, Node, Repository);
    assert_eq!(holds(Network, Repository), Ok("is on"));
    assert_eq!(holds(Project, Repository), Ok("is provisioned in"));
    // It is no pipeline's data, and is not deployed.
    for r in [Input, Output] {
        assert!(allowed(r, Repository, Transform).is_err() && allowed(r, Transform, Repository).is_err(), "{r:?}");
    }
    assert!(allowed(Deploys, Artifact, Repository).is_err() && allowed(Deploys, Repository, Node).is_err());
    assert!(refers_to_nothing(Repository).is_some());
    assert!(allowed(Routes, Repository, Node).unwrap_err().contains("does not start it"));
    assert!(allowed(Input, Repository, Transform).unwrap_err().contains("keeps source"));
    assert!(refers(Repository, Entity).unwrap_err().contains("keeps source"));
    assert!(refers(ObjectType, Repository).is_err());
}

#[test]
fn a_screen_is_opened_by_a_screen_calls_the_back_end_and_is_where_a_task_is_done() {
    assert_eq!((Screen.layer(), Screen.is_composite(), ShapeKind::parse("screen")), (Layer::Application, false, Some(Screen)));
    // One screen opens another, and loads the micro UIs it is made of; a micro UI shows one.
    ok(Request, Screen, Screen);
    ok(Request, Screen, MicroUi);
    ok(Request, MicroUi, Screen);
    // It calls the back end, and nothing behind it calls it.
    for callee in [Api, Service, Microservice, Monolith, Serverless, ExternalSystem] {
        ok(Request, Screen, callee);
        assert!(allowed(Request, callee, Screen).unwrap_err().contains("screen that opens it"), "{callee:?}");
    }
    ok(Stream, Screen, Service);
    assert!(allowed(Publishes, Screen, Topic).unwrap_err().contains("service behind it"));
    no(Subscribes, Screen, Topic);
    assert_eq!(allowed_kinds(Screen, Screen), vec![Request, Stream, Link]);
    assert!(Request.facts().iter().any(|f| f.key == "path"), "the route is the request's path");
    // What it shows, and the work done on it.
    for applied in [ObjectType, ActionType, Function] {
        assert_eq!(refers(Screen, applied), Ok("applies"), "{applied:?}");
    }
    assert_eq!((refers(Task, Screen), refers(Process, Screen)), (Ok("realizes"), Ok("realizes")));
    assert_eq!(says(Task, ObjectType), Ok(Said { verb: "concerns", derived: true }));
    // It is not deployed on its own: nothing on the infrastructure, and the reason says who.
    for k in [Node, Gateway, Artifact, Repository, Database] {
        assert!(refers(Screen, k).unwrap_err().contains("not deployed on its own"), "{k:?}");
    }
    // It is part of the application it is drawn in.
    assert_eq!(holds(OntologyApplication, Screen), Ok("is part of"));
    assert_eq!(holds(System, Screen), Ok("is part of"));
}

#[test]
fn an_arrow_offers_at_most_three_kinds_the_suggested_first_and_never_a_box_or_a_note() {
    let views = View::FIVE.into_iter().chain([View::Freeform, View::Frame]);
    for view in views {
        for from in ShapeKind::ALL.into_iter().filter(|k| view.shows(*k) && !k.is_composite()) {
            let offered = neighbours(from, view);
            let room = ShapeKind::ALL.into_iter().filter(|k| view.shows(*k) && !k.is_composite() && !k.is_annotation()).count();
            assert_eq!(offered.len(), NEIGHBOURS.min(room), "{from:?} on {}: as many as there are to offer", view.name());
            for (i, k) in offered.iter().enumerate() {
                assert!(view.shows(*k) && !k.is_composite() && !k.is_annotation(), "{from:?} on {} offers {k:?}", view.name());
                assert!(!offered[..i].contains(k), "{from:?} on {} offers {k:?} twice", view.name());
            }
            // What the add dialog suggests off this kind is what is offered first.
            let mut suggested: Vec<ShapeKind> = Vec::new();
            for (_, k) in suggestions(from, view) {
                if !suggested.contains(&k) {
                    suggested.push(k);
                }
            }
            let n = suggested.len().min(offered.len());
            assert_eq!(offered[..n], suggested[..n], "{from:?} on {}", view.name());
        }
    }
    // A plain shape goes on as it began: another of the same.
    assert_eq!(neighbours(ShapeKind::Box, View::Freeform)[0], ShapeKind::Box);
}

#[test]
fn a_freeform_palette_starts_with_the_box_and_the_text() {
    assert_eq!(&crate::ui::toolbox::kinds(View::Freeform)[..2], &[Box, Text]);
}
