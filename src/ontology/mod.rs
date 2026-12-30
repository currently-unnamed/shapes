//! The ontology: what an architecture diagram *is*, written down once.
//!
//! Every diagramming tool lets you draw a box and a line. What makes a drawing an
//! architecture model rather than a picture is that the boxes are *kinds of thing* and the
//! lines are *kinds of relationship*, and that some pairings mean something while others are
//! nonsense — an entity cannot be *routed to* a business process. This module is where those
//! facts live, and it is the only place they live: the palette lists it, the relation picker
//! reads it, `:lint` checks against it, the manual is generated from it, and
//! `shapes --ontology` emits it for a model that has never seen the app.
//!
//! ## The one rule this file exists to keep
//!
//! **Nothing here may describe a kind that does not exist, and no kind may exist that is not
//! described.** `ShapeKind::ALL` and `RelationKind::ALL` are walked by the tests, and every
//! entry must have a layer, a shape, a tagline and a summary. Add a kind and forget its prose,
//! and the build tells you.
//!
//! ## The five layers
//!
//! An enterprise is looked at five ways, and each way is a layer with a small vocabulary of
//! its own — its own kinds of thing, and its own kind of *line*:
//!
//! | layer | the things | the lines |
//! | --- | --- | --- |
//! | **data** | entities and their attributes | relationships, with a cardinality at each end |
//! | **infrastructure** | nodes, databases, stores, repositories, gateways, networks | network links and routes, with a bandwidth |
//! | **ontology** | object types, interfaces, action types | link types and their semantics |
//! | **application** | services, microservices, monoliths, serverless functions, micro UIs, screens, APIs, topics, ontology applications and the platforms they run on | requests, events and streams |
//! | **business** | processes, tasks, events, decisions | sequence and triggers |
//!
//! **The layers never connect.** A line joins two things on one layer, and a line from a
//! service to an entity is refused — not because the two are unrelated, but because *how* they
//! are related is not a line of either layer. What one layer says about another is a
//! *reference*: two entities relate to each other, and both refer to the one database they are
//! stored in. That is what makes the five a model with five dimensions rather than five
//! pictures.
//!
//! | | |
//! | --- | --- |
//! | 1. **layers** | the five, and the plain shapes beside them |
//! | 2. **elements** | the kinds of thing on each layer |
//! | 3. **relations** | each layer's lines, and what each one *means* |
//! | 4. **rules** | which line is allowed between which pair — [`allowed`], one function, walked by the tests |
//! | 5. **[idioms](idiom)** | shapes that are answers, not merely legal. **Built and linted by the tests.** |
//! | 6. **views** | which layer a diagram is looking at, so a palette offers possibilities rather than choices |

pub mod doc;
pub mod emit;
pub mod idiom;
pub mod review;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

// ─── layers ─────────────────────────────────────────────────────────────────

/// Which of the five ways of looking at the enterprise an element belongs to.
///
/// The order is the order they are listed and switched through: what is stored, what it runs
/// on, what it means, what the software does with it, and what the business does with that.
/// It is *not* a stack with a direction — no layer realizes or serves another by a line. A
/// layer's elements are joined only to each other; across layers they refer ([`refers`]).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// What is stored: entities, their attributes and keys, and the relationships between
    /// them — an entity-relationship diagram, in its usual syntax.
    Data,
    /// What it all runs on: compute, databases, storage, the networks between them and how
    /// much they can carry.
    Infrastructure,
    /// The types a data platform's ontology is built from — object types, link types, action
    /// types, interfaces — the vocabulary of Palantir Foundry's Ontology, used unchanged.
    Ontology,
    /// The software: services, microservices and monoliths, the micro UIs people use them
    /// through, the APIs they expose, the topics they publish to, and the requests and
    /// events between.
    Application,
    /// What the organisation does: processes, their tasks, and what triggers them.
    Business,
    /// Plain shapes with no architectural meaning: a box, a circle, an arrow's worth of
    /// diamond. What a freeform diagram is made of, and — as a note or a caption — the one
    /// thing every layer shares.
    Sketch,
}

impl Layer {
    /// The fill a layer's shapes get when their fill is `auto`, so a diagram exported to
    /// paper still says which layer it is: data orange, infrastructure green, ontology blue,
    /// application plain paper and business purple — the legend's colours, in the pastels every
    /// desktop diagram tool has for them. A plain shape is paper.
    pub fn pastel(self) -> Option<[u8; 3]> {
        match self {
            Layer::Data => Some([255, 230, 204]),
            Layer::Infrastructure => Some([213, 232, 212]),
            Layer::Ontology => Some([218, 232, 252]),
            Layer::Application => Some([255, 255, 255]),
            Layer::Business => Some([225, 213, 231]),
            Layer::Sketch => Some([255, 255, 255]),
        }
    }

    /// The layer directly beneath this one in the stack: business on application on ontology
    /// on infrastructure on data. The data is the ground and has nothing beneath it; a sketch
    /// is in no stack.
    pub fn beneath(self) -> Option<Layer> {
        match self {
            Layer::Business => Some(Layer::Application),
            Layer::Application => Some(Layer::Ontology),
            Layer::Ontology => Some(Layer::Infrastructure),
            Layer::Infrastructure => Some(Layer::Data),
            Layer::Data | Layer::Sketch => None,
        }
    }

    /// Whether `other` is anywhere beneath this layer in the stack — where a reference from
    /// this layer may point ([`refers`]).
    pub fn is_above(self, other: Layer) -> bool {
        std::iter::successors(self.beneath(), |l| l.beneath()).any(|l| l == other)
    }

    /// Palette and switching order: the five, then the plain shapes.
    pub const ALL: [Layer; 6] = [
        Layer::Data,
        Layer::Infrastructure,
        Layer::Ontology,
        Layer::Application,
        Layer::Business,
        Layer::Sketch,
    ];

    /// The five layers of the architecture — everything but the plain shapes.
    pub const FIVE: [Layer; 5] = [
        Layer::Data,
        Layer::Infrastructure,
        Layer::Ontology,
        Layer::Application,
        Layer::Business,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Data => "data",
            Layer::Infrastructure => "infrastructure",
            Layer::Ontology => "ontology",
            Layer::Application => "application",
            Layer::Business => "business",
            Layer::Sketch => "sketch",
        }
    }

    /// The layer in a word short enough to sit on the smallest shape's top edge: what a
    /// shape on a frame is marked with, where its colour alone would have to be remembered.
    pub fn tag(self) -> &'static str {
        match self {
            Layer::Infrastructure => "infra",
            Layer::Application => "app",
            _ => self.name(),
        }
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Layer::Data => "what is stored: entities, their attributes and keys, and the relationships between them",
            Layer::Infrastructure => "what it runs on: nodes, databases, storage, and the networks and bandwidth between them",
            Layer::Ontology => "what it means: object types with their properties, link types, interfaces, action types",
            Layer::Application => "the software: services, micro UIs, APIs and topics, and the requests and events between them",
            Layer::Business => "what the organisation does: processes, their tasks, what triggers them, and who values what",
            Layer::Sketch => "plain shapes — a box, a circle, a note — for what the ontology has no word for",
        }
    }

    /// What this layer's lines are, in the words a refusal uses to point someone back at
    /// them. Every layer has its own kind of line, and this is the sentence that says which.
    pub fn lines(self) -> &'static str {
        match self {
            Layer::Data => "on the data layer the lines are relationships between entities — identifying or non-identifying, with a cardinality at each end, or subtype, from a child to the entity it is a kind of",
            Layer::Infrastructure => "on the infrastructure layer the lines are networking — a network link with its bandwidth, or a route for the traffic allowed across it",
            Layer::Ontology => "on the ontology layer the lines are link types, implements, extends, uses, and an action's verbs",
            Layer::Application => "on the application layer the lines are requests, publishing and subscribing to a topic, and streams",
            Layer::Business => "on the business layer the lines are sequence, for the order of the work, trigger, for what starts it, and values, from a stakeholder to what it values",
            Layer::Sketch => "plain shapes are joined by a plain link — give the shape a kind if the line is meant to say something",
        }
    }
}

/// What *sort* of thing an element is, across every layer.
///
/// A layer says where an element lives; a category says what it is for — something that
/// acts, something that happens, something that is acted upon, or a box around the rest. The
/// rules turn on the kinds themselves, so this is description rather than grammar: it is what
/// the palette prints beside a kind, and what lets a reader of the emitted ontology see that
/// a task and an action type are the same sort of thing on different layers.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Something that *acts*: a service, a node, a gateway. Structure that does things.
    Active,
    /// Something that *happens*: a process, a task, an event, an action type.
    Behaviour,
    /// Something that is *acted upon*: an entity, an object type, a database, a topic.
    Passive,
    /// A box around other elements: a schema, a network, a system, a role's lane.
    Composite,
    /// A plain shape. It means whatever its label says, and the rules leave it alone.
    Shape,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Category::Active => "active structure",
            Category::Behaviour => "behaviour",
            Category::Passive => "passive structure",
            Category::Composite => "composite",
            Category::Shape => "plain shape",
        }
    }
}
// ─── shapes ─────────────────────────────────────────────────────────────────

/// The geometry a kind is drawn with. What `shapes.rs` turns into braille.
///
/// A terminal cannot draw an icon in the corner of a box the way a desktop tool does, so the
/// *outline* has to carry the distinction: a rounded box is behaviour, a square one is
/// structure, a cylinder is data, a cloud is a network. The kind's short tag is printed inside
/// as well, so nothing rests on the reader knowing the code.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Rectangle,
    RoundedRectangle,
    Ellipse,
    Diamond,
    Cylinder,
    Cloud,
    Parallelogram,
    Hexagon,
    /// A dashed box — a grouping. Drawn open, so the things inside it stay legible.
    Dashed,
    /// No outline at all: a label standing on its own.
    Text,
    // The rest of the general palette, as any diagramming tool draws it.
    Triangle,
    PredefinedProcess,
    Document,
    InternalStorage,
    Cube,
    Step,
    Trapezoid,
    Tape,
    Note,
    Card,
    Callout,
    StickFigure,
    DataStorage,
    Delay,
    Display,
    ManualInput,
    OffPage,
    BlockArrow,
    DoubleArrow,
    UpDownArrow,
    And,
    Or,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Rectangle => "rectangle",
            Shape::RoundedRectangle => "rounded rectangle",
            Shape::Ellipse => "ellipse",
            Shape::Diamond => "diamond",
            Shape::Cylinder => "cylinder",
            Shape::Cloud => "cloud",
            Shape::Parallelogram => "parallelogram",
            Shape::Hexagon => "hexagon",
            Shape::Dashed => "dashed box",
            Shape::Text => "text",
            Shape::Triangle => "triangle",
            Shape::PredefinedProcess => "predefined process",
            Shape::Document => "document",
            Shape::InternalStorage => "internal storage",
            Shape::Cube => "cube",
            Shape::Step => "step",
            Shape::Trapezoid => "trapezoid",
            Shape::Tape => "tape",
            Shape::Note => "note",
            Shape::Card => "card",
            Shape::Callout => "callout",
            Shape::StickFigure => "stick figure",
            Shape::DataStorage => "data storage",
            Shape::Delay => "delay",
            Shape::Display => "display",
            Shape::ManualInput => "manual input",
            Shape::OffPage => "off-page connector",
            Shape::BlockArrow => "block arrow",
            Shape::DoubleArrow => "double arrow",
            Shape::UpDownArrow => "up-down arrow",
            Shape::And => "and",
            Shape::Or => "or",
        }
    }
}

// ─── elements ───────────────────────────────────────────────────────────────

/// Every kind of element a diagram can hold.
///
/// Serialized by its snake-case name, so a saved file reads `"kind": "object_type"` and can
/// be edited by hand. The palette is deliberately small: five layers, a handful of kinds
/// each. A kind earns its place by being something the layer's *lines* can say something
/// about — anything else is a label on one of these, or a note beside it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    // ── the data layer: an entity-relationship diagram ──────────────────────────
    /// A table, or the thing a table is about: its rows are its attributes, one or more of
    /// them the primary key, some of them foreign keys.
    Entity,
    /// A namespace of entities — a database schema, a subject area: a box around them.
    Schema,
    // ── the infrastructure layer ────────────────────────────────────────────────
    /// Something that computes: a server, a VM, a cluster, a container host.
    Node,
    /// A database server or managed instance — where entities are stored.
    Database,
    /// Object, file or block storage.
    Storage,
    /// A named, versioned table of data that a transform writes and the next one reads —
    /// Foundry's dataset, a lakehouse table. What it holds is an entity, on the data layer.
    Dataset,
    /// A built, versioned thing, kept until it is put somewhere to run or be used — a
    /// container image, a package, a version of a Marketplace product.
    Artifact,
    /// Where source is kept, with its history — a Git repository, a Foundry code
    /// repository: what an ontology application, taken whole, is kept in.
    Repository,
    /// What traffic passes through: a router, a firewall, a load balancer, a VPN endpoint.
    Gateway,
    /// A connection to a source system that data is brought in through — Foundry's Data
    /// Connection source, a replication link, an ingestion endpoint.
    DataConnection,
    /// A service the provider runs and you configure, which is not a machine, a database,
    /// a store or a gateway of yours — a key vault, a secret store, a DNS zone, a queue,
    /// a log workspace. One kind for them all, told apart by its `type`: each is on the
    /// network, is provisioned in a project and is used by an application, so the grammar
    /// has nothing different to say of one than of another.
    ManagedService,
    /// A rule set on an organization, an account, a workspace or a project, or who is given
    /// what on it — a service control policy, a policy assignment, a role assignment, a role
    /// definition, a service perimeter. One kind, told apart by its `type`: each is drawn
    /// inside the box it governs and takes no line, so the grammar says the same of all.
    Policy,
    /// A network that is not yours: the internet, a partner's network, a provider.
    External,
    /// Code that builds data from data: a transform, in Foundry's word — a step of a pipeline.
    Transform,
    /// A network of your own — a subnet, a VLAN, a VPC: a box around what is on it.
    Network,
    /// What decides which traffic reaches the things it is attached to — a cloud security
    /// group, a network security group, a firewall policy: a box around what it guards.
    SecurityGroup,
    /// A building that houses infrastructure — a datacenter, a colocation hall, a server
    /// room: a box around what is hosted in it.
    Datacenter,
    /// A place — a city, a cloud region, an availability zone: a box around what is
    /// located there.
    Location,
    /// What a provider bills and administers as one — an account, a subscription, a project:
    /// a box around what is provisioned in it.
    Account,
    /// The body that owns accounts or is given access as one — an AWS organization, a
    /// Foundry organization: a box around what is its.
    Organization,
    /// A space work is done in, under an organization — a Foundry space, a Databricks
    /// workspace: a box around the projects in it.
    Workspace,
    /// What resources are kept in and access is granted on — a Foundry project, a
    /// resource group: a box around what is in it.
    Project,
    // ── the ontology layer: a data platform's types ─────────────────────────────
    /// "The schema definition of a real-world entity or event": what an object is an instance
    /// of. Carries its properties, one of them the primary key and one the title.
    ObjectType,
    /// "An Ontology type that describes the shape of an object type and its capabilities":
    /// abstract, never instantiated; object types implement it, interfaces extend it.
    Interface,
    /// "The schema definition of a set of changes or edits to objects, property values, and
    /// links that a user can take at once": parameters in, rules out.
    ActionType,
    /// "A piece of code-based logic that takes in input parameters and returns an output"; an
    /// action can be backed by one.
    Function,
    /// "A property that can be used on multiple object types": one definition, many owners.
    SharedProperty,
    /// "Semantic wrappers around a field type comprised of metadata and constraints": an
    /// Email, a PercentOfCapacity.
    ValueType,
    /// "A label that helps you categorize your object types": a box around the object types
    /// it groups.
    ObjectTypeGroup,
    // ── the application layer ───────────────────────────────────────────────────
    /// A deployable unit of software: an application, a back end, a job.
    Service,
    /// A small service that owns one capability and is deployed on its own.
    Microservice,
    /// One application built and deployed whole: every capability in one unit, its user
    /// interface and its API among them, on one host. Owning both is as much what makes it
    /// a monolith as its size is — which is why neither is drawn beside it as a shape of
    /// its own unless that part is deployed on its own.
    Monolith,
    /// Code deployed on its own and run on demand: a Lambda, an Azure Function. Not the
    /// ontology's `Function`, which is Foundry's and is what an action calls.
    Serverless,
    /// A piece of the user interface that is built and deployed on its own — a micro
    /// front end.
    MicroUi,
    /// One page or view a person sees and works in, at a route of its own — an order
    /// list, a settings page. Not deployed on its own: it is part of the micro UI or the
    /// application that shows it.
    Screen,
    /// What a service offers to callers: a REST API, a gRPC service, a GraphQL endpoint.
    Api,
    /// Where events and messages wait: a topic, a queue, a stream.
    Topic,
    /// Software that is not yours: a SaaS product, a partner's system.
    ExternalSystem,
    /// An application built on a platform to apply an ontology — a box around the
    /// functions, routes and config that make it up, and, taken whole, a thing: the one
    /// box that refers and is referred to ([`ShapeKind::is_thing`]).
    OntologyApplication,
    /// A platform that applications are built and hosted on — a PaaS, a low-code or
    /// automation platform, Foundry itself: a box around the ontology applications that
    /// run on it, and, taken whole, a thing that refers to the infrastructure under it.
    PlatformApplication,
    /// A boundary around the services that make up one system: a box around them.
    System,
    // ── the business layer ──────────────────────────────────────────────────────
    /// Work with a beginning, an end and a result: order to cash, onboarding.
    Process,
    /// One step of a process — a unit of work somebody or something does.
    Task,
    /// Something that happens, which starts work or is raised by it.
    Event,
    /// A point where the work goes one way or another.
    Decision,
    /// Who does the work — a lane: the tasks drawn inside it are that role's.
    Role,
    /// Who has a stake in what the organisation does — a team, a function, a body outside
    /// it: security, infrastructure, a regulator. Not a role: a role does the work, and a
    /// stakeholder weighs it.
    Stakeholder,
    /// What a stakeholder weighs the work by — cost, delivery, risk. A shape and not a fact
    /// on each stakeholder, so that a value held by several is one thing they hold in
    /// common, and the lines to it say who holds it.
    Value,
    // ── plain shapes ────────────────────────────────────────────────────────────
    /// A box around plain shapes, on a freeform diagram.
    Grouping,
    Box,
    RoundedBox,
    Circle,
    Diamond,
    Cylinder,
    Cloud,
    Parallelogram,
    Hexagon,
    Text,
    Square,
    Ellipse,
    Triangle,
    PredefinedProcess,
    Document,
    InternalStorage,
    Cube,
    Step,
    Trapezoid,
    Tape,
    Note,
    Card,
    Callout,
    StickFigure,
    DataStorage,
    Delay,
    Display,
    ManualInput,
    OffPage,
    BlockArrow,
    DoubleArrow,
    UpDownArrow,
    And,
    Or,
}

use ShapeKind::*;

impl ShapeKind {
    /// Palette order: layer by layer, and within a layer the thing the layer is named for
    /// first and the box around things last.
    pub const ALL: [ShapeKind; 82] = [
        Entity, Schema,
        Node, Database, Storage, Dataset, Artifact, Repository, Gateway, DataConnection, ManagedService, Policy, External, Transform, Network, SecurityGroup, Datacenter, Location, Account, Organization, Workspace, Project,
        ObjectType, Interface, ActionType, Function, SharedProperty, ValueType, ObjectTypeGroup,
        Service, Microservice, Monolith, Serverless, MicroUi, Screen, Api, Topic, ExternalSystem, OntologyApplication, PlatformApplication, System,
        Process, Task, Event, Decision, Role, Stakeholder, Value,
        Box, Text, Grouping, RoundedBox, Circle, Diamond, Cylinder, Cloud, Parallelogram, Hexagon,
        Square, Ellipse, Triangle, PredefinedProcess, Document, InternalStorage, Cube, Step, Trapezoid, Tape, Note, Card, Callout, StickFigure, DataStorage, Delay, Display, ManualInput, OffPage, BlockArrow, DoubleArrow, UpDownArrow, And, Or,
    ];
    /// The full name, as the palette and the manual print it.
    pub fn name(self) -> &'static str {
        match self {
            Entity => "Entity",
            Schema => "Schema",
            Node => "Node",
            PlatformApplication => "Platform Application",
            Database => "Database",
            Storage => "Storage",
            Dataset => "Dataset",
            Artifact => "Artifact",
            Repository => "Repository",
            Gateway => "Gateway",
            DataConnection => "Data Connection",
            ManagedService => "Managed Service",
            Policy => "Policy",
            Transform => "Transform",
            External => "External Network",
            Network => "Network",
            SecurityGroup => "Security Group",
            Datacenter => "Datacenter",
            Location => "Location",
            Account => "Account",
            Organization => "Organization",
            Workspace => "Workspace",
            Project => "Project",
            ObjectType => "Object Type",
            Interface => "Interface",
            ActionType => "Action Type",
            Function => "Function",
            SharedProperty => "Shared Property",
            ValueType => "Value Type",
            ObjectTypeGroup => "Object Type Group",
            Service => "Service",
            Microservice => "Microservice",
            Monolith => "Monolith",
            Serverless => "Serverless Function",
            MicroUi => "Micro UI",
            Screen => "Screen",
            Api => "API",
            Topic => "Topic",
            ExternalSystem => "External System",
            OntologyApplication => "Ontology Application",
            System => "System",
            Process => "Process",
            Task => "Task",
            Event => "Event",
            Decision => "Decision",
            Role => "Role",
            Stakeholder => "Stakeholder",
            Value => "Value",
            Grouping => "Grouping",
            Box => "Box",
            RoundedBox => "Rounded Box",
            Circle => "Circle",
            Diamond => "Diamond",
            Cylinder => "Cylinder",
            Cloud => "Cloud",
            Parallelogram => "Parallelogram",
            Hexagon => "Hexagon",
            Text => "Text",
            Square => "Square",
            Ellipse => "Ellipse",
            Triangle => "Triangle",
            PredefinedProcess => "Predefined Process",
            Document => "Document",
            InternalStorage => "Internal Storage",
            Cube => "Cube",
            Step => "Step",
            Trapezoid => "Trapezoid",
            Tape => "Tape",
            Note => "Note",
            Card => "Card",
            Callout => "Callout",
            StickFigure => "Stick Figure",
            DataStorage => "Data Storage",
            Delay => "Delay",
            Display => "Display",
            ManualInput => "Manual Input",
            OffPage => "Off-page Connector",
            BlockArrow => "Block Arrow",
            DoubleArrow => "Double Arrow",
            UpDownArrow => "Up-Down Arrow",
            And => "And",
            Or => "Or",
        }
    }

    /// The word printed inside the card — short enough to fit beside a label on a small box,
    /// and the thing `:add` matches on when you cannot remember the full name.
    pub fn short(self) -> &'static str {
        match self {
            Entity => "entity",
            Schema => "schema",
            Node => "node",
            PlatformApplication => "platform",
            Database => "database",
            Storage => "storage",
            Dataset => "dataset",
            Artifact => "artifact",
            Repository => "repository",
            Gateway => "gateway",
            DataConnection => "connection",
            ManagedService => "managed",
            Policy => "policy",
            Transform => "transform",
            External => "external",
            Network => "network",
            SecurityGroup => "sec group",
            Datacenter => "datacenter",
            Location => "location",
            Account => "account",
            Organization => "org",
            Workspace => "workspace",
            Project => "project",
            ObjectType => "object",
            Interface => "interface",
            ActionType => "action",
            Function => "function",
            SharedProperty => "shared",
            ValueType => "value type",
            ObjectTypeGroup => "group",
            Service => "service",
            Microservice => "microservice",
            Monolith => "monolith",
            Serverless => "serverless",
            MicroUi => "micro ui",
            Screen => "screen",
            Api => "api",
            Topic => "topic",
            ExternalSystem => "external",
            OntologyApplication => "application",
            System => "system",
            Process => "process",
            Task => "task",
            Event => "event",
            Decision => "decision",
            Role => "role",
            Stakeholder => "stakeholder",
            Value => "value",
            Grouping => "group",
            Box => "box",
            RoundedBox => "rounded",
            Circle => "circle",
            Diamond => "diamond",
            Cylinder => "cylinder",
            Cloud => "cloud",
            Parallelogram => "slant",
            Hexagon => "hexagon",
            Text => "text",
            Square => "square",
            Ellipse => "ellipse",
            Triangle => "triangle",
            PredefinedProcess => "pre-process",
            Document => "document",
            InternalStorage => "int storage",
            Cube => "cube",
            Step => "step",
            Trapezoid => "trapezoid",
            Tape => "tape",
            Note => "note",
            Card => "card",
            Callout => "callout",
            StickFigure => "figure",
            DataStorage => "data store",
            Delay => "delay",
            Display => "display",
            ManualInput => "manual in",
            OffPage => "off-page",
            BlockArrow => "arrow",
            DoubleArrow => "dbl arrow",
            UpDownArrow => "up-down",
            And => "and",
            Or => "or",
        }
    }

    /// The name a file, `:add` and the manual use — lowercase, hyphenated, unambiguous.
    pub fn slug(self) -> &'static str {
        match self {
            Entity => "entity",
            Schema => "schema",
            Node => "node",
            PlatformApplication => "platform_application",
            Database => "database",
            Storage => "storage",
            Dataset => "dataset",
            Artifact => "artifact",
            Repository => "repository",
            Gateway => "gateway",
            DataConnection => "data_connection",
            ManagedService => "managed_service",
            Policy => "policy",
            Transform => "transform",
            External => "external",
            Network => "network",
            SecurityGroup => "security_group",
            Datacenter => "datacenter",
            Location => "location",
            Account => "account",
            Organization => "organization",
            Workspace => "workspace",
            Project => "project",
            ObjectType => "object_type",
            Interface => "interface",
            ActionType => "action_type",
            Function => "function",
            SharedProperty => "shared_property",
            ValueType => "value_type",
            ObjectTypeGroup => "object_type_group",
            Service => "service",
            Microservice => "microservice",
            Monolith => "monolith",
            Serverless => "serverless",
            MicroUi => "micro-ui",
            Screen => "screen",
            Api => "api",
            Topic => "topic",
            ExternalSystem => "external-system",
            OntologyApplication => "ontology-application",
            System => "system",
            Process => "process",
            Task => "task",
            Event => "event",
            Decision => "decision",
            Role => "role",
            Stakeholder => "stakeholder",
            Value => "value",
            Grouping => "grouping",
            Box => "box",
            RoundedBox => "rounded-box",
            Circle => "circle",
            Diamond => "diamond",
            Cylinder => "cylinder",
            Cloud => "cloud",
            Parallelogram => "parallelogram",
            Hexagon => "hexagon",
            Text => "text",
            Square => "square",
            Ellipse => "ellipse",
            Triangle => "triangle",
            PredefinedProcess => "predefined-process",
            Document => "document",
            InternalStorage => "internal-storage",
            Cube => "cube",
            Step => "step",
            Trapezoid => "trapezoid",
            Tape => "tape",
            Note => "note",
            Card => "card",
            Callout => "callout",
            StickFigure => "stick-figure",
            DataStorage => "data-storage",
            Delay => "delay",
            Display => "display",
            ManualInput => "manual-input",
            OffPage => "off-page",
            BlockArrow => "block-arrow",
            DoubleArrow => "double-arrow",
            UpDownArrow => "up-down-arrow",
            And => "and",
            Or => "or",
        }
    }

    /// Resolve what somebody typed — a slug, a full name, or a unique prefix of either.
    pub fn parse(s: &str) -> Option<ShapeKind> {
        let want = s.trim().to_ascii_lowercase().replace(' ', "-");
        if want.is_empty() {
            return None;
        }
        if let Some(k) = ShapeKind::ALL.iter().find(|k| {
            k.slug() == want || k.name().to_ascii_lowercase().replace(' ', "-") == want
        }) {
            return Some(*k);
        }
        let mut hits = ShapeKind::ALL.iter().filter(|k| {
            k.slug().starts_with(&want)
                || k.name().to_ascii_lowercase().replace(' ', "-").starts_with(&want)
        });
        let first = hits.next()?;
        match hits.next() {
            None => Some(*first),
            Some(_) => None,
        }
    }

    pub fn layer(self) -> Layer {
        match self {
            Entity | Schema => Layer::Data,
            Node | Database | Storage | Dataset | Artifact | Repository | Gateway | DataConnection | ManagedService | Policy | External | Transform | Network | SecurityGroup | Datacenter | Location | Account | Organization | Workspace | Project => Layer::Infrastructure,
            ObjectType | Interface | ActionType | Function | SharedProperty | ValueType | ObjectTypeGroup => Layer::Ontology,
            Service | Microservice | Monolith | Serverless | MicroUi | Screen | Api | Topic | ExternalSystem | OntologyApplication | PlatformApplication | System => Layer::Application,
            Process | Task | Event | Decision | Role | Stakeholder | Value => Layer::Business,
            Grouping => Layer::Sketch,
            Box | RoundedBox | Circle | Diamond | Cylinder | Cloud | Parallelogram | Hexagon | Text => Layer::Sketch,
            Square | Ellipse | Triangle | PredefinedProcess | Document | InternalStorage | Cube | Step | Trapezoid | Tape | Note | Card | Callout | StickFigure | DataStorage | Delay | Display | ManualInput | OffPage | BlockArrow | DoubleArrow | UpDownArrow | And | Or => Layer::Sketch,
        }
    }

    pub fn category(self) -> Category {
        match self {
            Node | Gateway | DataConnection | ManagedService | External | Service | Microservice | Monolith | Serverless | MicroUi | Screen | ExternalSystem | Stakeholder => Category::Active,
            ActionType | Function | Transform | Process | Task | Event | Decision => Category::Behaviour,
            Entity | Database | Storage | Dataset | Artifact | Repository | Policy | ObjectType | Interface | SharedProperty | ValueType | Api | Topic | Value => Category::Passive,
            Schema | Network | SecurityGroup | Datacenter | Location | Account | Organization | Workspace | Project | ObjectTypeGroup | OntologyApplication | PlatformApplication | System | Role | Grouping => Category::Composite,
            Box | RoundedBox | Circle | Diamond | Cylinder | Cloud | Parallelogram | Hexagon | Text => Category::Shape,
            Square | Ellipse | Triangle | PredefinedProcess | Document | InternalStorage | Cube | Step | Trapezoid | Tape | Note | Card | Callout | StickFigure | DataStorage | Delay | Display | ManualInput | OffPage | BlockArrow | DoubleArrow | UpDownArrow | And | Or => Category::Shape,
        }
    }

    pub fn shape(self) -> Shape {
        match self {
            // Data: an entity is the ruled box every entity-relationship diagram draws.
            Entity => Shape::Rectangle,
            // Infrastructure: the outline is the hardware. A node is a plain box — it is the
            // commonest thing on the layer, and the one the others are told apart from — a
            // database the cylinder everyone already reads as one, a gateway has facets
            // because traffic comes at it from several sides, and somebody else's network is
            // a cloud.
            Node => Shape::Rectangle,
            Database => Shape::Cylinder,
            Storage => Shape::DataStorage,
            // A dataset is a table: the box ruled across its top and down its left, which
            // is what a table looks like and what nothing else on the layer is.
            Dataset => Shape::InternalStorage,
            // An artifact is a file that was made: the sheet with the curled foot, which
            // every flowchart reads as something written out.
            Artifact => Shape::Document,
            // A repository is a record kept end to end, every version after the last: the
            // tape, which nothing else on the layer is.
            Repository => Shape::Tape,
            Gateway => Shape::Hexagon,
            // A data connection leans the way data comes in through it: the flowchart's
            // box for what goes in or out, which nothing else on the layer is.
            DataConnection => Shape::Parallelogram,
            // A managed service is a node with its corners taken off: something that serves,
            // with no machine of yours in it. Nothing else on the layer is rounded.
            ManagedService => Shape::RoundedRectangle,
            // A policy is a rule written down: the card with its corner cut, which nothing
            // else on the layer is.
            Policy => Shape::Card,
            // A step that stands for more inside it: the double-sided box of a routine.
            Transform => Shape::PredefinedProcess,
            External => Shape::Cloud,
            // Ontology: types are boxes, an action is a step, the small definitions are cards.
            ObjectType | Interface => Shape::Rectangle,
            ActionType => Shape::Step,
            Function => Shape::RoundedRectangle,
            SharedProperty => Shape::Card,
            ValueType => Shape::Note,
            // Application: a service is square because it is structure, its API rounded
            // because it is a promise; a topic leans the way its messages travel; software
            // that is not yours has the double sides of "defined elsewhere".
            Service => Shape::Rectangle,
            // A microservice is the hexagon it is usually drawn as; a micro UI is a screen.
            Microservice => Shape::Hexagon,
            // A monolith is one block: the cube, which neither of the other two is.
            Monolith => Shape::Cube,
            // A serverless function is there while it runs and gone after: the D of a delay,
            // which nothing else on the layer is — and not the rounded box of the
            // ontology's function, which an API already is here.
            Serverless => Shape::Delay,
            MicroUi => Shape::Display,
            // A screen is a window: a bar across its top and a rail down its left, which is
            // what the ruled box is and nothing else on the layer.
            Screen => Shape::InternalStorage,
            Api => Shape::RoundedRectangle,
            Topic => Shape::Parallelogram,
            ExternalSystem => Shape::PredefinedProcess,
            // Business: a process is a chevron, as in every value chain; a task is rounded,
            // an event round, a decision a diamond — the flowchart everyone can read.
            Process => Shape::Step,
            Task => Shape::RoundedRectangle,
            Event => Shape::Ellipse,
            Decision => Shape::Diamond,
            // A stakeholder is somebody: the figure. A value is what is weighed, and is drawn
            // as the one outline on the layer with a side for each way it is looked at — the
            // hexagon. (ArchiMate's value is an ellipse; here the ellipse is the event.)
            Stakeholder => Shape::StickFigure,
            Value => Shape::Hexagon,
            // Every box around things is dashed and open, on every layer.
            Schema | Network | SecurityGroup | Datacenter | Location | Account | Organization | Workspace | Project | ObjectTypeGroup | OntologyApplication | PlatformApplication | System | Role | Grouping => Shape::Dashed,
            // The plain shapes are their own outline, and nothing else.
            Box => Shape::Rectangle,
            RoundedBox => Shape::RoundedRectangle,
            Circle => Shape::Ellipse,
            Diamond => Shape::Diamond,
            Cylinder => Shape::Cylinder,
            Cloud => Shape::Cloud,
            Parallelogram => Shape::Parallelogram,
            Hexagon => Shape::Hexagon,
            Text => Shape::Text,
            Square => Shape::Rectangle,
            Ellipse => Shape::Ellipse,
            Triangle => Shape::Triangle,
            PredefinedProcess => Shape::PredefinedProcess,
            Document => Shape::Document,
            InternalStorage => Shape::InternalStorage,
            Cube => Shape::Cube,
            Step => Shape::Step,
            Trapezoid => Shape::Trapezoid,
            Tape => Shape::Tape,
            Note => Shape::Note,
            Card => Shape::Card,
            Callout => Shape::Callout,
            StickFigure => Shape::StickFigure,
            DataStorage => Shape::DataStorage,
            Delay => Shape::Delay,
            Display => Shape::Display,
            ManualInput => Shape::ManualInput,
            OffPage => Shape::OffPage,
            BlockArrow => Shape::BlockArrow,
            DoubleArrow => Shape::DoubleArrow,
            UpDownArrow => Shape::UpDownArrow,
            And => Shape::And,
            Or => Shape::Or,
        }
    }

    /// The size a fresh element is placed at, in cells. The boxes around things are big
    /// because they are meant to have things inside them; a role is a lane, so it is wide.
    /// An entity, an object type and an action are the size of everything else: they were
    /// bigger while their rows were drawn inside them, and a schema is no longer drawn in
    /// its shape — left big, the data and ontology layers were out of scale with the rest.
    pub fn default_size(self) -> (f64, f64) {
        match self {
            Grouping => (30.0, 12.0),
            Schema | Network | SecurityGroup | Datacenter | Location | Account | Organization | Workspace | Project | ObjectTypeGroup | OntologyApplication | System => (36.0, 14.0),
            Role => (60.0, 10.0),
            SharedProperty | ValueType => (16.0, 4.0),
            Database | Storage | Dataset | Artifact => (14.0, 5.0),
            // A row taller than the others kept: the wave along the top takes one from the tag.
            Repository => (16.0, 6.0),
            // Room for an ontology application inside it, which is a box of the usual size.
            PlatformApplication => (48.0, 20.0),
            // Small: a box that is governed has several, set in a row under its name.
            Policy => (20.0, 4.0),
            Microservice => (18.0, 5.0),
            // The cube's depth takes a row and two columns off the face the label is on.
            Monolith => (20.0, 6.0),
            // Wide enough that the tag on its top edge ends before the curve begins.
            Serverless => (24.0, 5.0),
            External => (16.0, 7.0),
            Event => (12.0, 5.0),
            Decision => (14.0, 5.0),
            // The figure is narrow; the width is for the name under it.
            Stakeholder => (16.0, 6.0),
            Circle => (12.0, 6.0),
            Cloud => (16.0, 7.0),
            Text => (14.0, 3.0),
            Square => (10.0, 5.0),
            Ellipse => (18.0, 6.0),
            Triangle => (14.0, 6.0),
            PredefinedProcess => (18.0, 5.0),
            Document => (16.0, 6.0),
            InternalStorage => (16.0, 6.0),
            Cube => (16.0, 6.0),
            Tape => (16.0, 6.0),
            Note => (16.0, 6.0),
            Callout => (16.0, 6.0),
            StickFigure => (10.0, 6.0),
            OffPage => (12.0, 5.0),
            DoubleArrow => (18.0, 5.0),
            // Taller than it is wide: a cell is about twice as tall as it is wide.
            UpDownArrow => (10.0, 9.0),
            And => (12.0, 5.0),
            Or => (12.0, 5.0),
            _ => (16.0, 5.0),
        }
    }

    /// A box drawn around other elements — a schema, a network, a system, a role's lane, an
    /// object type group: open, so what is inside stays legible, and moving it moves what is
    /// inside.
    pub fn is_composite(self) -> bool {
        self.category() == Category::Composite
    }

    /// A thing with a kind: what a reference is made by and made to ([`refers`]), and what
    /// the planes list. Every kind of the five layers but a box around things — and the two
    /// boxes that are things as well, an ontology application and the platform application
    /// it runs on. An ontology application is spoken of two ways: *qua
    /// grouping* it is its functions, routes and config, which are drawn inside it; *qua
    /// whole* it is software, which applies the ontology, is kept in a repository and runs
    /// on a platform. The first is said by position ([`holds`]) and the second by reference,
    /// so the two cannot be confused — and this is the one place it is decided which boxes
    /// are things. A new box that refers is a kind named here, never a loosened test.
    pub fn is_thing(self) -> bool {
        !self.is_sketch() && (!self.is_composite() || matches!(self, OntologyApplication | PlatformApplication))
    }

    /// A plain shape — one the rules leave alone, and one whose kind is not worth printing
    /// in its corner.
    pub fn is_sketch(self) -> bool {
        self.layer() == Layer::Sketch
    }

    /// The fill a shape of this kind gets when its fill is `auto`: its layer's pastel — and
    /// nothing for a box around things, which is a boundary and must leave what is inside
    /// it legible.
    pub fn pastel(self) -> Option<[u8; 3]> {
        if self.is_composite() { None } else { self.layer().pastel() }
    }

    /// A note in the margin: the two plain shapes every layer offers, because a comment on a
    /// model is not part of the model and is never out of place.
    pub fn is_annotation(self) -> bool {
        matches!(self, Note | Text)
    }
    /// One line for the palette row, beside the name. What it *is*, not what it is called —
    /// typing `server` finds Node, because that is what you would have called it.
    pub fn tagline(self) -> &'static str {
        match self {
            Entity => "a table, or what a table is about — a customer, an order — its attributes and keys",
            Schema => "a namespace of entities — a database schema, a subject area — a box around them",
            Node => "a computing resource — a server, a virtual machine, a cluster, a container host",
            PlatformApplication => "a platform applications run on — a PaaS, an automation platform — a box around them",
            Database => "a database server or managed instance — where entities are stored",
            Storage => "object, file or block storage — a bucket, a share, a volume",
            Dataset => "a dataset — a named, versioned table a transform writes and the next one reads",
            Artifact => "a built, versioned thing — a container image, a package, a product version",
            Repository => "where source is kept, with its history — a Git repository, a code repository",
            Gateway => "what traffic passes through — a router, a firewall, a load balancer, a VPN endpoint",
            DataConnection => "a connection to a source system — what data is brought in through, to be synced",
            ManagedService => "a service the provider runs for you — a key vault, a DNS zone, a queue",
            Policy => "a rule set on the box it is drawn in — a control policy, a role assignment",
            Transform => "code that builds data from data — a transform, a step of a pipeline",
            External => "a network that is not yours — the internet, a partner, a provider",
            Network => "a network of your own — a subnet, a VLAN, a VPC — a box around what is on it",
            SecurityGroup => "a security group — what lets traffic reach the things in it — a box around them",
            Datacenter => "a building that houses infrastructure — a datacenter, a colo hall — a box around it",
            Location => "a place — a city, a region, an availability zone — a box around what is there",
            Account => "an account, a subscription, an enrollment — a box around what is provisioned in it",
            Organization => "an organization — what owns accounts, or is given access as one — a box around them",
            Workspace => "a workspace — a space work is done in, under an organization — a box around it",
            Project => "a project — what resources are kept in and access is granted on — a box around them",
            ObjectType => "the schema of an entity or event — an Airport, an Order — with its properties",
            Interface => "the shape object types share — abstract, implemented, extended",
            ActionType => "a set of edits made at once — parameters in, create / modify / delete rules out",
            Function => "code-based logic with inputs and an output — what a function-backed action calls",
            SharedProperty => "one property definition used on many object types",
            ValueType => "a field type with meaning and constraints — an Email, a PercentOfCapacity",
            ObjectTypeGroup => "a label that groups object types — a box around them",
            Service => "a deployable unit of software — an application, a back end, a job",
            Microservice => "a small service that owns one capability and is deployed on its own",
            Monolith => "one application built and deployed whole — its UI and its API in it, on one host",
            Serverless => "code deployed on its own and run on demand — a Lambda, an Azure Function",
            MicroUi => "a piece of the user interface, built and deployed on its own — a micro front end",
            Screen => "a page or view a person works in, at its own route — an order list, a settings page",
            Api => "what a service offers to callers — a REST API, a gRPC service, a GraphQL endpoint",
            Topic => "where events and messages wait — a topic, a queue, a stream",
            ExternalSystem => "software that is not yours — a SaaS product, a partner's system",
            OntologyApplication => "an application built on a platform — a box around its functions, routes and config",
            System => "a boundary around the services of one system — a box around them",
            Process => "work with a beginning, an end and a result — order to cash, onboarding",
            Task => "one step of a process — a unit of work somebody or something does",
            Event => "something that happens, which starts work or is raised by it — an order arrives",
            Decision => "a point where the work goes one way or another — approved, or not",
            Role => "who does the work — a lane; the tasks drawn inside it are that role's",
            Stakeholder => "who has a stake in the work — a team, a function, a regulator",
            Value => "what stakeholders weigh the work by — cost, delivery, risk",
            Grouping => "a box around plain shapes — a region of a sketch, a theme on a whiteboard",
            Box => "a plain rectangle — a box that means whatever you write in it",
            RoundedBox => "a plain rounded rectangle",
            Circle => "a plain ellipse — a circle, a node in a sketch",
            Diamond => "a plain diamond — a decision, a junction",
            Cylinder => "a plain cylinder — a database, a store",
            Cloud => "a plain cloud — the internet, somewhere else",
            Parallelogram => "a plain parallelogram — an input, an output",
            Hexagon => "a plain hexagon",
            Text => "a label on its own, with no outline — a note, a title, a caption",
            Square => "a plain square",
            Ellipse => "a plain ellipse, wider than it is tall",
            Triangle => "a plain triangle, point up",
            PredefinedProcess => "flowchart: a rectangle with double sides — a subroutine",
            Document => "flowchart: a rectangle with a wavy bottom — a document",
            InternalStorage => "flowchart: a rectangle with a ruled corner — memory",
            Cube => "a box with a third face — a cube",
            Step => "a chevron block — one step in a sequence",
            Trapezoid => "a plain trapezoid, narrower at the top",
            Tape => "flowchart: wavy top and bottom — a tape",
            Note => "a rectangle with a folded corner — a note",
            Card => "a rectangle with a cut corner — a card",
            Callout => "a speech bubble — a callout",
            StickFigure => "a stick figure — a person",
            DataStorage => "flowchart: curved sides — a store of data",
            Delay => "flowchart: a rounded right side — a delay",
            Display => "flowchart: pointed left, rounded right — a display",
            ManualInput => "flowchart: a slanted top — input by hand",
            OffPage => "flowchart: a pentagon pointing down — continues elsewhere",
            BlockArrow => "a block arrow, pointing right",
            DoubleArrow => "a block arrow pointing both ways",
            UpDownArrow => "a block arrow pointing up and down",
            And => "a half-ellipse, flat on the left — a logic AND",
            Or => "a leaf shape, flat on the left — a logic OR",
        }
    }

    /// The paragraph the manual and the ontology emit. What it is for, and the mistake people
    /// make with it.
    pub fn summary(self) -> &'static str {
        match self {
            Entity => "The box of an entity-relationship diagram: a thing the enterprise keeps records of, and the table that keeps them. Its rows are its attributes — each with a type, one or more of them the primary key, some of them foreign keys. Entities are joined by relationships, whose ends say how many. An entity refers to the database or storage it lives in on the infrastructure layer; it is never joined to it by a line.",
            Schema => "A namespace: a database schema, a subject area, a bounded context's tables. A dashed box — the entities inside it belong to it and move with it. It takes no lines of its own: a relationship joins two entities, wherever they are.",
            Node => "Something that computes: a physical server, a VM, a cluster, a container host. Joined to the rest of the infrastructure by network links, which say how much can pass, and by routes, which say what traffic is allowed. Services on the application layer refer to the nodes they run on.",
            Database => "A database server or a managed instance — the engine, not the tables. The entities stored in it are on the data layer and refer to it, which is how two entities that relate to each other can be seen to live in one place, or in two. Traffic is routed to a database; it does not start any.",
            Storage => "Somewhere bytes are kept that is not a database: an object store, a file share, a block volume. Entities that are files or extracts refer to it. Like a database, it answers traffic rather than starting it.",
            Dataset => "A named, versioned table of data: Foundry's dataset, a lakehouse table. A transform writes it along an output line and the next transform reads it along an input line, so a pipeline reads dataset, transform, dataset; a data connection's sync lands one. It is not the storage it sits in — a bucket or a volume is a storage — and it is not on the network. What it holds is an entity on the data layer, which it refers to; an object type on the ontology layer is embodied by the last one.",
            Artifact => "A built, versioned thing, kept until it is put somewhere to run or to be used: a container image, a package, a release, a version of a Foundry Marketplace product. It is what delivery makes — the process or the task on the business layer that builds and releases it refers to it, as what it delivers, and the software on the application layer refers to the artifact it is packaged as. A deploys line takes it to where it lands: the node it runs on, or the project it is installed into. Draw it inside the project or the account that publishes it. It is not on the network and keeps no data.",
            PlatformApplication => "A platform that applications are built and hosted on: a PaaS, a low-code or automation platform, Foundry — a system in which automations are built and run, each applying an ontology in its logic. It is two things. As a grouping it is a dashed box on the application layer: an ontology application drawn inside it runs on it, and moves with it. As a whole it refers to the infrastructure layer and to nothing else: it runs on a node, sits behind a gateway, is kept in a repository, is packaged as an artifact, and uses a database, a storage, a dataset, a data connection or a transform. It does not refer to the ontology: the ontology applications inside it apply that. It takes no lines of its own: join the functions and routes inside its applications. Use a node, on the infrastructure layer, for a server, a VM or a cluster.",
            Repository => "Where source is kept, with its history: a Git repository, a Foundry code repository. An ontology application on the application layer, taken whole, refers to the repository it is kept in — the functions, routes and config drawn inside the application are in that repository with it. It is reached over the network like a storage service: a network link joins it, a route goes to it, and it starts no traffic. Draw it inside the project or the account it belongs to. It is not a dataset or an artifact: it keeps source, not a pipeline's data, and nothing is deployed from it but what is built — draw that as an artifact. A repository refers to nothing.",
            Gateway => "A device or service that traffic passes through and that decides what gets through: a router, a firewall, a load balancer, a VPN endpoint, a NAT. Draw one wherever two networks meet — a route that crosses a boundary without a gateway on it is a hole or an omission.",
            DataConnection => "A connection to a source system that data is brought in through: Foundry's Data Connection source, a replication link, an ingestion endpoint. Draw it inside the project or account that owns it. A network link or a route joins it to the database or the gateway of the system it reads; an input line takes what it reads to the transform that syncs it, and an output line to the dataset the sync writes. It keeps no data itself.",
            Policy => "A rule set on an organization, an account, a workspace or a project, or who is given what on it: a service control policy, a policy assignment, an organization policy, a role assignment, a role definition, a service perimeter. Its type says which, and is written on its tag: give every one its type. Draw it inside the box it is set on: it governs that box and everything in it. A policy set on several boxes is drawn in each, with the one rid. It takes no line and refers to nothing. A rule about traffic between two things is a route, and a firewall around the things on a network is a security group.",
            ManagedService => "A service the provider runs and you configure, which is not a machine, a database, a storage or a gateway of yours: a key vault, a secret store, a DNS zone, a message queue, a log workspace. Its type says which, and is written on its tag: give every one its type. It is on the network — link it, and route to it and from it — and is drawn inside the network, the project, the account and the location it is in. An application, taken whole, refers to it as something it uses. What keeps rows is a database and what keeps files is a storage: draw those as what they are.",
            Transform => "Code that builds data from data: Foundry's transform, the step a pipeline is made of. It is on the infrastructure layer. Its inputs come to it along input lines, from the database or storage that keeps the raw data or from the transform before it; the dataset it writes is the entity it outputs, on the data layer beneath; and the object type it builds refers to it, on the ontology layer above — the transform constructs the object type. An object type that is only ever edited has a transform and no dataset: draw the transform, and let it output nothing.",
            External => "A network you do not run: the public internet, a partner's network, a cloud provider's backbone. Drawn as a cloud; what is inside it is not drawn. It is where routes from outside begin and where routes to third parties end.",
            Network => "A network of your own — a subnet, a VLAN, a VPC, a site's LAN. A dashed box: what is drawn inside it is on that network and moves with it, and a network drawn inside it is part of it. A network drawn partly over a location or an account spans it. Network links between two networks say how they are joined and how much the join can carry.",
            SecurityGroup => "What decides which traffic reaches the things it is attached to: an AWS security group, an Azure network security group, a firewall policy. A dashed box — a node, a database, a storage, a gateway or a data connection drawn inside it is guarded by it and moves with it. A thing may be in several: draw the boxes over each other where they share it. Its rules are the routes drawn to and from the things inside it, each with its protocol and port. Draw it inside the network it is defined in, or partly over each network it spans. It takes no lines of its own.",
            Datacenter => "A building that houses infrastructure: a datacenter of your own, a colocation hall, a server room. A dashed box — what is drawn inside it is hosted in it and moves with it, and a datacenter drawn inside it is part of it. Draw it inside the location it stands in, and outside any account. A network drawn partly over it spans it. It takes no lines of its own: link the networks and gateways inside it.",
            Location => "A place: a city, a cloud region, an availability zone. A dashed box — what is drawn inside it is located there and moves with it, and a location drawn inside it is part of it. A datacenter is drawn inside the location it stands in. Drawn inside an account, it is a location the account uses. It takes no lines of its own: link the networks and gateways inside it.",
            Account => "What a provider bills and administers as one: an AWS account, an Azure subscription, a Google Cloud project — or the organization that holds several. A dashed box — what is drawn inside it is provisioned in it and moves with it. Drawn partly over a location, it spans that location. It takes no lines of its own: link the networks and gateways inside it.",
            Organization => "The body that owns accounts or is given access as one: an AWS organization over its accounts, a Foundry organization inside its enrollment. A dashed box — an account, a workspace or a project drawn inside it is part of it, and anything else is provisioned in it. Drawn inside an account, it is part of that account: Foundry's enrollment is an account, and its organizations are in it. It takes no lines of its own.",
            Workspace => "A space work is done in, under an organization: a Foundry space, a Databricks workspace. A dashed box — a project drawn inside it is part of it, and anything else is provisioned in it. Draw it inside the organization or the account it belongs to. It takes no lines of its own.",
            Project => "What resources are kept in and access is granted on: a Foundry project, an Azure resource group, a Google Cloud project. A dashed box — the datasets, transforms and connections drawn inside it are provisioned in it and move with it. Draw it inside the workspace, the organization or the account it belongs to. It takes no lines of its own.",
            ObjectType => "The schema definition of a real-world entity or event; an object is one instance, an object set many. Carries its properties — one the primary key, one the title — its API name and status. Joined to other object types by link types, implements interfaces, is edited by action types. It refers to the entity on the data layer that backs it.",
            Interface => "An Ontology type that describes the shape of an object type and its capabilities. Abstract: never backed by data, never instantiated directly. Object types implement it, mapping their properties to its; a child interface extends it. An action may act on everything that implements it.",
            ActionType => "The schema definition of a set of changes a user makes at once: parameters in, rules out — create, modify or delete objects, create or delete links, on an object type or on everything implementing an interface — with submission criteria and side effects. Drawn as a node of its own, joined by its verbs to the types it touches.",
            Function => "Code-based logic with input parameters and an output. A function rule lets an action's edits be computed rather than declared: the action calls the function.",
            SharedProperty => "A property defined once and used on many object types, so a field means the same thing everywhere it appears. An object type's property row marks it; draw the shape when the diagram is about the sharing.",
            ValueType => "A semantic wrapper around a field type — its base type, plus constraints (a pattern, a range, allowed values) and meaning. A property adopts it and inherits its rules.",
            ObjectTypeGroup => "A label that categorizes object types. A dashed box: the object types inside it belong to the group, and move with it.",
            Serverless => "Code deployed on its own and run on demand, with no server of its own kept running: an AWS Lambda, an Azure Function, a Cloud Function. It does everything a service does: it answers and makes requests, publishes and subscribes to topics; and it refers to the node it runs on, the gateway it sits behind and the object types it applies. Drawn as a delay, to tell it from a service. Use a service for software that is kept running — a worker, a back end. The ontology layer's function is a different kind: Foundry's code-based logic, which an action calls.",
            Monolith => "One application that holds every capability — ordering, pricing, billing — together with its own user interface and its own API, in one codebase, built, deployed and scaled whole on one host. It does everything a service does: it answers and makes requests, publishes and subscribes to topics, holds streams open; and it refers to the node it runs on, the gateway it sits behind and the object types it applies. Its screens and its API are in it: draw a micro UI or an API beside it only for one that is deployed on its own. Drawn as a cube, to tell it from a service and a microservice. Use a service for a unit that is one of several, and a microservice for one that owns a single capability; a part that is deployed on its own is not in the monolith.",
            Microservice => "A service small enough to own one capability and nothing else — orders, pricing, notifications — deployed, scaled and replaced on its own, with its own data. It does everything a service does: it makes requests, publishes and subscribes to topics, holds streams open; and it refers to the node it runs on, the database it uses, the entities it reads and writes. Drawn as a hexagon, to tell it from a service. If two of them cannot be deployed apart, they are one service.",
            MicroUi => "A piece of the user interface that is built and deployed on its own and composed with others into what the person sees: a micro front end — the basket, the search box, an admin panel. It is where requests begin: it calls APIs and services, holds streams open for live updates, and loads other micro UIs; nothing calls it. It does not publish to a topic or read an entity itself — the service behind it does. It refers to the node or storage it is served from and to the object types and actions it uses, and on the business layer a task refers to the micro UI it is done in.",
            Screen => "One page or view of a user interface, at a route of its own: an order list, an order's detail, a settings page. It is where a person does a task: on the business layer a task refers to the screen that realizes it. A request from one screen to another opens it — put the route in the request's path, /orders/{id} — and a request from a screen to a micro UI loads that piece into it. A screen calls APIs and services and holds streams open; nothing but a screen or a micro UI calls it, and it does not publish or subscribe. It refers to the object types, action types and functions it applies. It is not deployed on its own and refers to nothing on the infrastructure layer: the micro UI or the application it is part of does. Draw it inside the ontology application it belongs to. Use a micro UI for a piece of the interface that is built and deployed on its own.",
            Service => "A unit of software that is deployed, scaled and replaced as one: an application, a back end, a scheduled job. It makes requests, publishes and subscribes to topics, and holds streams open. A service refers to the node it runs on, the entities it reads and writes, and the object types it uses — none of which it is joined to by a line.",
            Api => "The promise a service makes to its callers, separate from the service that keeps it: a REST API, a gRPC service, a GraphQL endpoint. Callers request the API, each request's path a route of it; the API's own request to a service says which service is behind it. Give it its base url: a caller drawn elsewhere as an external system at that address is then found to be a caller of this API. Draw one when the contract matters — when it is versioned, shared, or fronted by a gateway — and leave it out when one service calls another directly.",
            Topic => "Where messages wait between the service that sends them and the services that want them: a topic, a queue, an event stream. Services publish to it and subscribe to it; the publisher does not know who is listening. A topic takes no request: where a message is sent and no answer is waited for, publish to the topic.",
            ExternalSystem => "Software you depend on and do not run: a SaaS product, a payment provider, a partner's system. It is requested like any service and may call back, but nothing inside it is yours to draw. A system of your own that another team reaches at its address is not one: where the base url and the routes requested are those of an API the workbench has, draw that API, by its name, and request it.",
            OntologyApplication => "An application built on a platform to apply an ontology: a Foundry application, an automation, a low-code app. It is two things. As a grouping it is a dashed box — the serverless functions, the APIs that are its routes, and the rest of what makes it up are drawn inside it, are part of it and move with it. As a whole it is software, and it refers to anything on the ontology and infrastructure layers: it applies the ontology's types and functions, runs on a node, sits behind a gateway, is kept in a repository, is packaged as an artifact, and uses a database, a storage, a dataset, a data connection or a transform. It refers to nothing on the data layer: what it reads and writes there is derived from what it uses. Draw it inside the platform application it runs on. A task or a process on the business layer refers to the application that realizes it. It takes no lines of its own: join the functions and routes inside it. Use a system for a boundary that is only a name for what is in it.",
            System => "A boundary around the services, APIs and topics that together are one system — what the business calls by a single name. A dashed box: what is inside moves with it. It makes no calls itself; the services inside it do.",
            Process => "Work that starts, ends and produces a result somebody wants: order to cash, employee onboarding. Drawn as a chevron so a row of them reads as a value chain. A process is started by an event or by another process, and its insides are tasks in sequence. It refers to the services that support it and the object types it is about.",
            Task => "One step of a process: something a person or a system does, small enough to be done in one go. Tasks follow one another in sequence. A task refers to the service or API that supports it, or to the action type that carries it out — by a reference, not by a line.",
            Event => "Something that happens and matters: an order arrives, a payment fails, a deadline passes. An event triggers a process or a task, and work triggers an event when it raises one. It is not a step and takes no time — if it does, it is a task.",
            Decision => "Where the work divides: approved or rejected, in stock or not. A diamond, with one sequence in and one out for each answer — label the outgoing lines with the answers. A decision that has only one way out is a task.",
            Role => "Who does the work, separate from whoever holds the job today: an approver, an account manager, a system acting on its own. A lane: a dashed box, wide, and the tasks drawn inside it are that role's. It takes no lines — the lines join the work, and the lane says whose it is.",
            Stakeholder => "A party with a stake in what the organisation does: a team, a function, a body outside it — security, infrastructure, applications, a regulator. A values line goes from it to each value it weighs the work by. It does no work and is in no sequence: a role does the work, and the same team may be drawn as both. It refers to nothing.",
            Value => "What stakeholders weigh the work by: cost, delivery, risk. Draw each value once and a values line to it from every stakeholder that holds it — a value with lines from several stakeholders is one they hold in common. Say how it is measured in its measure. It is not a step and starts nothing: it takes no sequence and no trigger. It refers to nothing.",
            Grouping => "A dashed box drawn around plain shapes on a freeform diagram. The shapes inside it move with it. On a layer of the architecture the box has a kind of its own: a schema, a network, an object type group, a system, a role.",
            Box => "A rectangle and nothing more. Use it for the parts of a picture the ontology has no word for — a legend, a system you have not classified yet, a thing from another notation. The rules leave plain shapes alone: a line between two of them is a plain link whose look is yours, and nothing is ever refused.",
            RoundedBox => "A rounded rectangle and nothing more. It means whatever its label says.",
            Circle => "An ellipse and nothing more. A node in a sketch, a state, a bubble.",
            Diamond => "A diamond and nothing more. A decision in a flowchart, a junction, a gate.",
            Cylinder => "A cylinder and nothing more. The usual picture of a database. It is not the Database kind — use that, on the infrastructure layer, for a database in the model.",
            Cloud => "A cloud and nothing more. The internet, a third party, somewhere off the diagram.",
            Parallelogram => "A parallelogram and nothing more. A flowchart's input or output.",
            Hexagon => "A hexagon and nothing more.",
            Text => "A label standing on its own, no outline. A title for the diagram, a caption under a group, a note in the margin. It can be related like anything else, so a note can point at what it is about.",
            Square => "A square: a rectangle that is as tall as it is wide, in cells that are twice as tall as they are wide, so it looks square.",
            Ellipse => "An ellipse. Circle is the same shape at the proportions of a circle.",
            Triangle => "A triangle, point up. A warning, a delta, a direction.",
            PredefinedProcess => "The flowchart's predefined process: a rectangle with a second line down each side, meaning a step defined elsewhere. Not the business layer's Process, which has a kind and rules; this is a picture.",
            Document => "The flowchart's document: a page with a wavy foot.",
            InternalStorage => "The flowchart's internal storage: a rectangle with a line across the top and one down the left.",
            Cube => "A cube: a rectangle with its top and right faces showing. A server, a package, anything solid.",
            Step => "A step: a rectangle with a point on the right and a notch on the left, so a row of them reads as a sequence. A plain shape — on the business layer, use Process or Task.",
            Trapezoid => "A trapezoid, narrower at the top. The flowchart's manual operation.",
            Tape => "The flowchart's tape: a rectangle with a wave along the top and the bottom.",
            Note => "A note: a rectangle with its top-right corner folded. A comment on the diagram, pointed at what it is about with a link.",
            Card => "A card: a rectangle with its top-left corner cut. The flowchart's punched card, a ticket, a record.",
            Callout => "A callout: a rectangle with a pointer at the bottom. What someone says about what it points at.",
            StickFigure => "A stick figure: a head, arms and legs. A person, a user, a role — as a picture. The business layer's Role is the typed kind.",
            DataStorage => "The flowchart's data storage: a rectangle whose left side curves in and whose right side curves out.",
            Delay => "The flowchart's delay: a rectangle rounded on the right. A wait.",
            Display => "The flowchart's display: pointed on the left, rounded on the right. A screen, an output someone sees.",
            ManualInput => "The flowchart's manual input: a rectangle whose top slopes up to the right. Something typed in.",
            OffPage => "The flowchart's off-page connector: a pentagon pointing down. The diagram continues on another page — or, here, another tab.",
            BlockArrow => "A block arrow pointing right: a direction drawn as a shape rather than a line. Rotate it by making it a link instead.",
            DoubleArrow => "A block arrow pointing both ways: exchange, both directions, back and forth.",
            UpDownArrow => "A block arrow pointing up and down: exchange between what is above it and what is below it.",
            And => "The logic AND: flat on the left, rounded on the right.",
            Or => "The logic OR: flat on the left, curving to a point on the right.",
        }
    }
}

// ─── relations ──────────────────────────────────────────────────────────────

/// Every way two elements can be joined.
///
/// Each layer has its own lines, and a line of one layer means nothing on another: a
/// relationship has a cardinality, a network link a bandwidth, a request a protocol, and
/// none of those is a property of the others. That is why the layers do not connect.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    // ── the data layer: relationships ───────────────────────────────────────────
    /// The child cannot be identified without the parent: the parent's key is part of the
    /// child's own. Solid, as an entity-relationship diagram draws it.
    Identifying,
    /// The child carries the parent's key as a foreign key but has a key of its own. Dashed.
    NonIdentifying,
    /// The child is a kind of the parent and has every attribute of it beside its own: a
    /// supertype and its subtype, or a table that inherits another (PostgreSQL's
    /// `INHERITS`). One line for both — the layer says what the tables are about, not the
    /// DDL that made them. It runs from the child to the parent, as `extends` does, and
    /// has no cardinality: neither a foreign key nor a count is what it says.
    Subtype,
    // ── the infrastructure layer: networking ────────────────────────────────────
    /// Two things are joined, and this much can pass: a cable, a peering, a VPN, a subnet's
    /// attachment. It has no direction; it has a bandwidth.
    NetworkLink,
    /// Traffic is allowed from here to there, on this protocol and port — a firewall rule, a
    /// listener, a path through a gateway.
    Routes,
    /// Data comes into a transform from here — Foundry's Input: where the raw data is kept, or
    /// the transform before this one.
    Input,
    /// A transform writes this: the dataset it builds, in the storage or the database
    /// that keeps it — or what a data connection's sync lands.
    Output,
    /// An artifact is deployed here: to the node it runs on, or into the project it is
    /// installed in — a Marketplace product into a project. The one line that may end on
    /// a box, since what an install is into is the project, not anything in it.
    Deploys,
    /// What this keeps is copied to that, and kept up to date there: a read replica, a
    /// standby, a bucket's copy in another region. From the source to the copy. Not a
    /// route — a database starts no traffic — and not a network link, which has no
    /// direction and says how much can pass, not that anything is copied.
    Replicates,
    // ── the ontology layer's relations ──────────────────────────────────────────
    /// "The schema definition of a relationship between two object types"; its ends carry
    /// the cardinality — a bar for one, a crow's foot for many.
    LinkType,
    /// An object type implements an interface.
    Implements,
    /// A child interface extends its parent.
    Extends,
    /// An action type's rule creates objects of a type.
    Creates,
    /// An action type's rule modifies objects of a type.
    Modifies,
    /// An action type's rule deletes objects of a type.
    Deletes,
    /// An action type's rule creates links of a link type, on this end of it.
    Links,
    /// An action type's rule deletes links of a link type, on this end of it.
    Unlinks,
    /// A function-backed action calls its function.
    Calls,
    /// A type uses a shared property or a value type.
    Uses,
    // ── the application layer: calls and events ─────────────────────────────────
    /// A call that waits for its answer: HTTP, gRPC, a query.
    Request,
    /// A service puts a message on a topic and does not wait.
    Publishes,
    /// A service takes its messages from a topic.
    Subscribes,
    /// A connection held open, with data moving both ways: a websocket, a gRPC stream.
    Stream,
    // ── the business layer: process ─────────────────────────────────────────────
    /// The order of the work: this, then that.
    Sequence,
    /// What starts the work: an event starts a process, a process raises an event.
    Trigger,
    // ── the business layer: stakes ──────────────────────────────────────────────
    /// A stakeholder weighs the work by a value. Many to many: a value with several lines
    /// to it is one the stakeholders hold in common, read off the lines and never stored.
    Values,
    // ── a frame: what crosses layers, drawn ─────────────────────────────────────
    /// A reference, drawn: what a thing on one layer says of a thing on another, in the
    /// pairs [`refers`] names. Only a frame has both ends on one diagram to draw it between;
    /// what it says is asked of its two ends ([`says`]) and never kept on the line.
    Refers,
    /// What follows from references in a row, drawn: software uses a database, by way of
    /// an object type the frame may leave out. The frame's own line, as `Refers` is.
    Derived,
    /// A plain link: a line whose look you choose, and which means nothing to the rules.
    /// What a freeform diagram joins its shapes with, and always allowed anywhere.
    Link,
}

use RelationKind::*;
/// How a relation is drawn: the line, the two ends, how thick, and in what colour.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Notation {
    pub line: LineStyle,
    pub tail: End,
    pub head: End,
    /// In braille dots: 1, 2 or 3. A kind's own is 1, or 2 for a line that carries — see
    /// [`RelationKind::notation`].
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub width: u8,
    /// A colour, or the relation's default grey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Colour>,
    /// How the line gets from one end to the other.
    #[serde(default, skip_serializing_if = "Route::is_default")]
    pub route: Route,
    /// How big the ends are drawn.
    #[serde(default, skip_serializing_if = "EndSize::is_default")]
    pub end_size: EndSize,
    /// How solid the line is, 10 to 100 %.
    #[serde(default = "hundred", skip_serializing_if = "is_hundred")]
    pub opacity: u8,
}

fn one() -> u8 {
    1
}

fn hundred() -> u8 {
    100
}

fn is_hundred(n: &u8) -> bool {
    *n == 100
}

/// The path a relation's line takes: straight across, in right angles out of one port and
/// into the other, or a curve.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    #[default]
    Straight,
    Orthogonal,
    Curved,
}

impl Route {
    pub const ALL: [Route; 3] = [Route::Straight, Route::Orthogonal, Route::Curved];

    fn is_default(&self) -> bool {
        *self == Route::Straight
    }

    pub fn name(self) -> &'static str {
        match self {
            Route::Straight => "straight",
            Route::Orthogonal => "orthogonal",
            Route::Curved => "curved",
        }
    }

    pub fn parse(s: &str) -> Option<Route> {
        let want = s.trim().to_ascii_lowercase();
        Route::ALL.into_iter().find(|r| r.name().starts_with(&want) && !want.is_empty())
    }
}

/// How big a relation's ends are drawn: three quarters, the usual, or half again.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl EndSize {
    pub const ALL: [EndSize; 3] = [EndSize::Small, EndSize::Normal, EndSize::Large];

    fn is_default(&self) -> bool {
        *self == EndSize::Normal
    }

    pub fn name(self) -> &'static str {
        match self {
            EndSize::Small => "small",
            EndSize::Normal => "normal",
            EndSize::Large => "large",
        }
    }

    pub fn parse(s: &str) -> Option<EndSize> {
        let want = s.trim().to_ascii_lowercase();
        EndSize::ALL.into_iter().find(|e| e.name().starts_with(&want) && !want.is_empty())
    }

    /// How much bigger or smaller than the usual end.
    pub fn scale(self) -> f64 {
        match self {
            EndSize::Small => 0.75,
            EndSize::Normal => 1.0,
            EndSize::Large => 1.5,
        }
    }
}

fn is_one(w: &u8) -> bool {
    *w == 1
}

/// The palette: the ten colours a shape or a link can be painted in, by name.
///
/// Named rather than hex, because a diagram is read on a dark terminal in one palette and the
/// point of a colour here is to *mean* something — a warning, a layer, a highlighted path —
/// not to match a brand. The values are the theme's own accents, so a painted shape sits in
/// the same picture as an unpainted one. `theme::paint` gives the pixels.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Red,
    Orange,
    Yellow,
    Green,
    Aqua,
    Blue,
    Purple,
    Sand,
    White,
    Grey,
}

impl Paint {
    pub const ALL: [Paint; 10] = [
        Paint::Red,
        Paint::Orange,
        Paint::Yellow,
        Paint::Green,
        Paint::Aqua,
        Paint::Blue,
        Paint::Purple,
        Paint::Sand,
        Paint::White,
        Paint::Grey,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Paint::Red => "red",
            Paint::Orange => "orange",
            Paint::Yellow => "yellow",
            Paint::Green => "green",
            Paint::Aqua => "aqua",
            Paint::Blue => "blue",
            Paint::Purple => "purple",
            Paint::Sand => "sand",
            Paint::White => "white",
            Paint::Grey => "grey",
        }
    }

    /// The colour as a web hex string on a dark ground — the value the sheet shows.
    pub fn hex(self) -> &'static str {
        match self {
            Paint::Red => "#cc241d",
            Paint::Orange => "#fe8019",
            Paint::Yellow => "#d79921",
            Paint::Green => "#8ec07c",
            Paint::Aqua => "#83a598",
            Paint::Blue => "#458588",
            Paint::Purple => "#d3869b",
            Paint::Sand => "#a89984",
            Paint::White => "#ebdbb2",
            Paint::Grey => "#928374",
        }
    }

    /// The colour on a dark or a light ground: a name means the same thing on either, and a
    /// pastel that glows on dark is invisible on paper, so each name has two values.
    pub fn on(self, light: bool) -> [u8; 3] {
        let i = Paint::ALL.iter().position(|p| *p == self).unwrap_or(0);
        if light { PAINTS_LIGHT[i] } else { PAINTS_DARK[i] }
    }

    pub fn parse(s: &str) -> Option<Paint> {
        let want = s.trim().to_ascii_lowercase();
        let want = if want == "gray" { "grey".to_string() } else { want };
        if want.is_empty() {
            return None;
        }
        if let Some(p) = Paint::ALL.into_iter().find(|p| p.name() == want) {
            return Some(p);
        }
        let mut hits = Paint::ALL.into_iter().filter(|p| p.name().starts_with(&want));
        let first = hits.next()?;
        hits.next().map_or(Some(first), |_| None)
    }

    pub fn rgb(self) -> [u8; 3] {
        self.on(false)
    }
}

/// The ten paints on a dark ground, in `Paint::ALL` order — gruvbox's accents.
pub const PAINTS_DARK: [[u8; 3]; 10] = [[204, 36, 29], [254, 128, 25], [215, 153, 33], [142, 192, 124], [131, 165, 152], [69, 133, 136], [211, 134, 155], [168, 153, 132], [235, 219, 178], [146, 131, 116]];
/// The same ten on paper — gruvbox's light variants, deep enough to read as ink.
pub const PAINTS_LIGHT: [[u8; 3]; 10] = [[157, 0, 6], [175, 58, 3], [181, 118, 20], [121, 116, 14], [66, 123, 88], [7, 102, 120], [143, 63, 113], [124, 111, 100], [60, 56, 54], [102, 92, 84]];

/// A colour, wherever one is set: one of the palette's names, or any colour by hex. Written
/// to the file as a string either way — `"purple"`, `"#e6e6e6"` — so a file reads the way
/// the sheet does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Colour {
    Named(Paint),
    Hex([u8; 3]),
}

impl Colour {
    /// On a dark ground: what the sheet and the dark pictures use.
    pub fn rgb(self) -> [u8; 3] {
        self.on(false)
    }

    /// On a dark or a light ground: a name takes the ground's value, a hex is itself.
    pub fn on(self, light: bool) -> [u8; 3] {
        match self {
            Colour::Named(p) => p.on(light),
            Colour::Hex(c) => c,
        }
    }

    /// The hex on a given ground — the draw.io file is paper.
    pub fn hex_on(self, light: bool) -> String {
        let c = self.on(light);
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    }

    pub fn hex(self) -> String {
        let c = self.rgb();
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    }

    /// What the sheet shows: the name where there is one, else the hex.
    pub fn name(self) -> String {
        match self {
            Colour::Named(p) => p.name().to_string(),
            Colour::Hex(_) => self.hex(),
        }
    }

    /// A name (or a unique prefix of one), or a hex with or without its `#`, three or six
    /// digits.
    pub fn parse(s: &str) -> Option<Colour> {
        let t = s.trim();
        if let Some(p) = Paint::parse(t) {
            return Some(Colour::Named(p));
        }
        let h = t.trim_start_matches('#');
        let digits: Vec<u8> = h.chars().filter_map(|c| c.to_digit(16).map(|d| d as u8)).collect();
        if digits.len() != h.len() {
            return None;
        }
        match digits.len() {
            6 => Some(Colour::Hex([digits[0] * 16 + digits[1], digits[2] * 16 + digits[3], digits[4] * 16 + digits[5]])),
            3 => Some(Colour::Hex([digits[0] * 17, digits[1] * 17, digits[2] * 17])),
            _ => None,
        }
    }
}

impl From<Paint> for Colour {
    fn from(p: Paint) -> Colour {
        Colour::Named(p)
    }
}

impl From<Colour> for String {
    fn from(c: Colour) -> String {
        c.name()
    }
}

impl TryFrom<String> for Colour {
    type Error = String;
    fn try_from(s: String) -> Result<Colour, String> {
        Colour::parse(&s).ok_or_else(|| format!("not a colour: {s:?}"))
    }
}

/// `a` moved `t` of the way to `b`: what a colour looks like through a fill's opacity, or
/// tinted onto the terminal's ground.
pub fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

/// The eight looks a desktop tool offers as swatches: a fill and a line colour that go
/// together, by the name the eye gives the pair.
pub const LOOKS: [(&str, [u8; 3], [u8; 3]); 8] = [
    ("paper", [255, 255, 255], [0, 0, 0]),
    ("grey", [245, 245, 245], [102, 102, 102]),
    ("blue", [218, 232, 252], [108, 142, 191]),
    ("green", [213, 232, 212], [130, 179, 102]),
    ("orange", [255, 230, 204], [215, 155, 0]),
    ("yellow", [255, 242, 204], [214, 182, 86]),
    ("red", [248, 206, 204], [184, 84, 80]),
    ("purple", [225, 213, 231], [150, 115, 166]),
];

/// The standard picker's swatches: twelve hues by eight lightnesses, the way every colour
/// picker lays them out, plus a row of greys. Generated, not tabled.
pub fn swatches() -> Vec<Vec<[u8; 3]>> {
    let mut rows = Vec::new();
    // Greys, light to dark, white and black at the ends.
    rows.push((0..12).map(|i| { let v = 255 - (i as f64 * 255.0 / 11.0).round() as u8; [v, v, v] }).collect());
    // Lightness from pale to deep; hue round the wheel.
    for row in 0..8 {
        let l = 0.9 - row as f64 * 0.1;
        let s = if row < 2 { 0.6 } else { 0.85 };
        rows.push((0..12).map(|i| hsl(i as f64 * 30.0, s, l)).collect());
    }
    rows
}

fn hsl(h: f64, s: f64, l: f64) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8]
}

#[cfg(test)]
mod colour_tests {
    use super::*;

    #[test]
    fn a_colour_is_a_name_or_a_hex_and_reads_back_from_either() {
        assert_eq!(Colour::parse("purple"), Some(Colour::Named(Paint::Purple)));
        assert_eq!(Colour::parse("#E6E6E6"), Some(Colour::Hex([230, 230, 230])));
        assert_eq!(Colour::parse("abc"), Some(Colour::Hex([170, 187, 204])));
        assert_eq!(Colour::parse("nope"), None);
        assert_eq!(Colour::Named(Paint::Red).hex(), "#cc241d");
        let s = serde_json::to_string(&Colour::Hex([1, 2, 3])).unwrap();
        assert_eq!(s, "\"#010203\"");
        assert_eq!(serde_json::from_str::<Colour>("\"aqua\"").unwrap(), Colour::Named(Paint::Aqua));
        assert!(serde_json::from_str::<Colour>("\"zz\"").is_err());
    }

    #[test]
    fn the_swatches_are_a_grid_with_greys_on_top() {
        let sw = swatches();
        assert_eq!(sw.len(), 9);
        assert!(sw.iter().all(|r| r.len() == 12));
        assert_eq!(sw[0][0], [255, 255, 255]);
        assert_eq!(sw[0][11], [0, 0, 0]);
        assert_eq!(hsl(0.0, 1.0, 0.5), [255, 0, 0]);
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl LineStyle {
    pub const ALL: [LineStyle; 3] = [LineStyle::Solid, LineStyle::Dashed, LineStyle::Dotted];

    pub fn name(self) -> &'static str {
        match self {
            LineStyle::Solid => "solid",
            LineStyle::Dashed => "dashed",
            LineStyle::Dotted => "dotted",
        }
    }

    pub fn parse(s: &str) -> Option<LineStyle> {
        let want = s.trim().to_ascii_lowercase();
        LineStyle::ALL.into_iter().find(|l| l.name() == want || (!want.is_empty() && l.name().starts_with(&want)))
    }
}

/// What sits at an end of a relation.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum End {
    #[default]
    None,
    /// A filled arrowhead — triggering, flow, assignment.
    Arrow,
    /// An open arrowhead (two strokes) — serving, access, influence.
    Open,
    /// A hollow triangle — realization, specialization.
    Triangle,
    /// A filled diamond — composition.
    Diamond,
    /// A hollow diamond — aggregation.
    HollowDiamond,
    /// A dot — the assigned-from end.
    Dot,
    /// A crow's foot — "many", in an entity-relationship diagram.
    Crow,
    /// A bar across the line — "one".
    Bar,
    /// A ring — "zero", optional.
    Circle,
    // The four ends of crow's-foot notation, each two marks: how many at most, nearest the
    // entity, and how few, behind it. An end *is* the cardinality — there is no separate
    // field for it to disagree with.
    /// Two bars — exactly one.
    ExactlyOne,
    /// A ring and a bar — zero or one.
    ZeroOrOne,
    /// A bar and a crow's foot — one or many.
    OneOrMany,
    /// A ring and a crow's foot — zero or many.
    ZeroOrMany,
}

impl End {
    pub const ALL: [End; 14] = [
        End::None,
        End::Arrow,
        End::Open,
        End::Triangle,
        End::Diamond,
        End::HollowDiamond,
        End::Dot,
        End::Crow,
        End::Bar,
        End::Circle,
        End::ExactlyOne,
        End::ZeroOrOne,
        End::OneOrMany,
        End::ZeroOrMany,
    ];

    /// A crow's-foot end taken apart: the mark at the tip, nearest the entity, and the mark
    /// behind it. `None` for an end that is one mark. Every renderer draws a compound end by
    /// drawing these two, so what "zero or many" looks like is decided here and nowhere else.
    pub fn compound(self) -> Option<(End, End)> {
        match self {
            End::ExactlyOne => Some((End::Bar, End::Bar)),
            End::ZeroOrOne => Some((End::Bar, End::Circle)),
            End::OneOrMany => Some((End::Crow, End::Bar)),
            End::ZeroOrMany => Some((End::Crow, End::Circle)),
            _ => None,
        }
    }

    /// The ends that say how many: a bar for one, a crow's foot for many, and the four that
    /// say how few as well. On a relationship and a link type these are not a look — they
    /// are the cardinality, which is the model — and they are the only ends such a line takes.
    pub const CARDINALITIES: [End; 6] = [End::Bar, End::Crow, End::ExactlyOne, End::ZeroOrOne, End::OneOrMany, End::ZeroOrMany];

    pub fn is_cardinality(self) -> bool {
        End::CARDINALITIES.contains(&self)
    }

    /// Whether this end says "many" — a crow's foot, alone or with a minimum behind it.
    pub fn is_many(self) -> bool {
        matches!(self, End::Crow | End::OneOrMany | End::ZeroOrMany)
    }

    /// Every end by name, for the message that says what an end can be.
    pub fn names() -> String {
        End::ALL.iter().map(|e| e.name()).collect::<Vec<_>>().join(", ")
    }

    pub fn name(self) -> &'static str {
        match self {
            End::None => "none",
            End::Arrow => "arrow",
            End::Open => "open-arrow",
            End::Triangle => "triangle",
            End::Diamond => "diamond",
            End::HollowDiamond => "hollow-diamond",
            End::Dot => "dot",
            End::Crow => "crow",
            End::Bar => "bar",
            End::Circle => "circle",
            End::ExactlyOne => "exactly-one",
            End::ZeroOrOne => "zero-or-one",
            End::OneOrMany => "one-or-many",
            End::ZeroOrMany => "zero-or-many",
        }
    }

    /// What it reads as, in the manual.
    pub fn describe(self) -> &'static str {
        match self {
            End::None => "nothing",
            End::Arrow => "a filled arrowhead",
            End::Open => "an open arrowhead",
            End::Triangle => "a hollow triangle",
            End::Diamond => "a filled diamond",
            End::HollowDiamond => "a hollow diamond",
            End::Dot => "a dot",
            End::Crow => "a crow's foot (many)",
            End::Bar => "a bar (one)",
            End::Circle => "a ring (zero, optional)",
            End::ExactlyOne => "two bars (exactly one)",
            End::ZeroOrOne => "a ring and a bar (zero or one)",
            End::OneOrMany => "a bar and a crow's foot (one or many)",
            End::ZeroOrMany => "a ring and a crow's foot (zero or many)",
        }
    }

    pub fn parse(s: &str) -> Option<End> {
        let want = s.trim().to_ascii_lowercase();
        if want.is_empty() {
            return None;
        }
        if let Some(e) = End::ALL.into_iter().find(|e| e.name() == want) {
            return Some(e);
        }
        let mut hits = End::ALL.into_iter().filter(|e| e.name().starts_with(&want));
        let first = hits.next()?;
        hits.next().map_or(Some(first), |_| None)
    }
}

impl RelationKind {
    /// Picker order, family by family ([`Family::ALL`]'s order, which a test holds it to):
    /// each layer's lines in the order of the layers, and last the plain link, which says
    /// nothing at all. The link must stay last: the picker's default is the first allowed
    /// row, and that has to be the most specific one.
    pub const ALL: [RelationKind; 29] = [
        Identifying,
        NonIdentifying,
        Subtype,
        // First of the infrastructure's: a network link is allowed between any two things
        // on the network and would otherwise be the picker's default for two databases,
        // where the line meant is nearly always the copy. It is refused everywhere but
        // database to database and storage to storage, so it leads nowhere else.
        Replicates,
        NetworkLink,
        Routes,
        Input,
        Output,
        Deploys,
        LinkType,
        Implements,
        Extends,
        Uses,
        Creates,
        Modifies,
        Deletes,
        Links,
        Unlinks,
        Calls,
        Request,
        Publishes,
        Subscribes,
        Stream,
        Sequence,
        Trigger,
        Values,
        Refers,
        Derived,
        Link,
    ];

    /// Which family of relation this is — how the picker and the palette group them.
    pub fn family(self) -> Family {
        match self {
            Identifying | NonIdentifying | Subtype => Family::Relationships,
            NetworkLink | Routes | Input | Output | Deploys | Replicates => Family::Networking,
            LinkType | Implements | Extends | Uses => Family::Schema,
            Creates | Modifies | Deletes | Links | Unlinks | Calls => Family::Rules,
            Request | Publishes | Subscribes | Stream => Family::Messaging,
            Sequence | Trigger => Family::Process,
            Values => Family::Stakes,
            Refers | Derived => Family::Crossing,
            Link => Family::Other,
        }
    }

    /// The layer whose line this is. The plain link belongs to none, which is why it is
    /// allowed on all of them; a frame's two lines belong to none because they cross.
    pub fn layer(self) -> Option<Layer> {
        match self.family() {
            Family::Relationships => Some(Layer::Data),
            Family::Networking => Some(Layer::Infrastructure),
            Family::Schema | Family::Rules => Some(Layer::Ontology),
            Family::Messaging => Some(Layer::Application),
            Family::Process | Family::Stakes => Some(Layer::Business),
            Family::Crossing | Family::Other => None,
        }
    }

    /// Whether this relation says anything in particular. The plain link is allowed
    /// everywhere, which is exactly why it is never a suggestion.
    pub fn is_specific(self) -> bool {
        self != Link
    }

    pub fn name(self) -> &'static str {
        match self {
            Identifying => "identifying",
            NonIdentifying => "non-identifying",
            Subtype => "subtype",
            NetworkLink => "network-link",
            Routes => "route",
            Input => "input",
            Output => "output",
            Deploys => "deploys",
            Replicates => "replicates",
            LinkType => "link-type",
            Implements => "implements",
            Extends => "extends",
            Creates => "creates",
            Modifies => "modifies",
            Deletes => "deletes",
            Links => "links",
            Unlinks => "unlinks",
            Calls => "calls",
            Uses => "uses",
            Request => "request",
            Publishes => "publishes",
            Subscribes => "subscribes",
            Stream => "stream",
            Sequence => "sequence",
            Trigger => "trigger",
            Values => "values",
            Refers => "reference",
            Derived => "derived",
            Link => "link",
        }
    }

    /// The verb, for reading a relation aloud: "A *is the parent of* B".
    pub fn verb(self) -> &'static str {
        match self {
            Identifying => "identifies",
            NonIdentifying => "is referenced by",
            Subtype => "is a subtype of",
            NetworkLink => "is networked with",
            Routes => "routes to",
            Input => "is an input to",
            Output => "writes",
            Deploys => "is deployed to",
            Replicates => "replicates to",
            LinkType => "is linked to",
            Implements => "implements",
            Extends => "extends",
            Creates => "creates",
            Modifies => "modifies",
            Deletes => "deletes",
            Links => "links",
            Unlinks => "unlinks",
            Calls => "calls",
            Uses => "uses",
            Request => "requests",
            Publishes => "publishes to",
            Subscribes => "subscribes to",
            Stream => "streams with",
            Sequence => "is followed by",
            Trigger => "triggers",
            Values => "values",
            // What either says of its two ends is `says`; this is the line read with no ends.
            Refers => "refers to",
            Derived => "depends on",
            Link => "is linked to",
        }
    }

    pub fn parse(s: &str) -> Option<RelationKind> {
        let want = s.trim().to_ascii_lowercase();
        if want.is_empty() {
            return None;
        }
        if let Some(k) = RelationKind::ALL.iter().find(|k| k.name() == want) {
            return Some(*k);
        }
        let mut hits = RelationKind::ALL.iter().filter(|k| k.name().starts_with(&want));
        let first = hits.next()?;
        hits.next().map_or(Some(*first), |_| None)
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Identifying => "parent to child — the child's key includes the parent's",
            NonIdentifying => "parent to child — the child holds the parent's key as a foreign key",
            Subtype => "child to parent — the child is a kind of the parent and has all its attributes",
            NetworkLink => "these two are joined, and this much can pass — no direction, a bandwidth",
            Routes => "traffic is allowed from this to that, on a protocol and port",
            Input => "data comes into this transform from that — where it is kept, or the transform before",
            Output => "this transform writes that — the dataset it builds",
            Deploys => "this artifact is deployed there — a node it runs on, or a project it is installed in",
            Replicates => "what this keeps is copied to that and kept up to date — source to copy",
            LinkType => "a link type between two object types — the ends say one or many",
            Implements => "this object type conforms to that interface",
            Extends => "a child interface inheriting its parent's properties",
            Creates => "this action's rule creates objects of that type",
            Modifies => "this action's rule modifies objects of that type",
            Deletes => "this action's rule deletes objects of that type",
            Links => "this action's rule creates links on that type",
            Unlinks => "this action's rule deletes links on that type",
            Calls => "this action is backed by that function",
            Uses => "this type uses that shared property or value type",
            Request => "a call that waits for its answer — HTTP, gRPC, a query",
            Publishes => "this service puts messages on that topic, and does not wait",
            Subscribes => "this service takes its messages from that topic",
            Stream => "a connection held open, both ways — a websocket, a gRPC stream",
            Sequence => "the order of the work — this, then that",
            Trigger => "what starts the work — an event starts a process, work raises an event",
            Values => "this stakeholder weighs the work by that value — cost, delivery, risk",
            Refers => "in a frame: what this refers to on another layer — labelled with the verb",
            Derived => "in a frame: what follows from references in a row — software uses a database",
            Link => "a plain line — its look is yours to set, and it means nothing to the rules",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Identifying => "A relationship in which the child cannot be told apart without its parent: an order line is line 3 *of order 1017*, so the order's key is part of the line's own. Drawn solid, from the parent to the child. The ends are the cardinality, in crow's-foot notation — the mark nearest the entity says how many at most, a bar for one and a crow's foot for many; the mark behind it says how few, a bar for one and a ring for none. Exactly one parent to zero or many children by default; change an end on the sheet (c) to change the answer. Between two entities.",
            NonIdentifying => "A relationship in which the child has an identity of its own and points at the parent: an order has a customer, and is still order 1017 without one. The parent's key is a foreign key on the child, not part of its primary key. Drawn dashed, from the parent to the child, with the cardinality at each end — make the parent's end zero-or-one when the foreign key may be empty. Between two entities. If you are unsure which of the two a relationship is, it is this one.",
            Subtype => "A relationship in which the child is a kind of the parent: an address is a resource, and has every attribute of a resource beside its own. A supertype and its subtype, or a table that inherits another — PostgreSQL's INHERITS. Drawn solid, from the child to the parent, a hollow triangle at the parent. It has no cardinality, and its ends are not changed: a row of the child is a row of the parent. Between two entities. Where the child only holds the parent's key, the relationship is identifying or non-identifying.",
            NetworkLink => "Connectivity: two pieces of infrastructure are joined and traffic can physically or logically pass — a cable, a peering, a VPN tunnel, an attachment to a subnet. It has no direction and no arrowhead. It carries a bandwidth, which says how much can pass; give every network link one. A peering or an attachment has none of its own: give it its medium.",
            Routes => "Permission and direction: traffic may go from this to that, on this protocol and port. A firewall rule, a load balancer's listener, a path through a gateway. Drawn dashed with an arrow, from where the traffic starts. A database or a storage service is routed to, never from — it answers. Where a network link says traffic *can* pass, a route says which traffic *may*. A route table's entry is a route too: from the network it is set on to the gateway it sends traffic to, with the addresses it is for as its destination.",
            Input => "Lineage: what a transform is built from. From the database or the storage that keeps the data to the transform that reads it, and from one transform to the next — the first one's output is the second one's input. Solid, with an arrow the way the data goes. Both its ends are on the infrastructure layer; the dataset a transform writes is on the data layer, and the transform refers to it as its output.",
            Output => "Lineage: what a transform writes. From the transform to the dataset it builds — or to the storage or the database that keeps it — and from a data connection to the dataset its sync lands. Solid, with an arrow the way the data goes. With input lines it reads as a pipeline: dataset, transform, dataset. The final dataset is the one the object type on the ontology layer is embodied by.",
            Deploys => "Delivery: where a built thing lands. From an artifact to the node it runs on, or to the project it is installed into — a version of a Marketplace product into the project that takes it. Dashed, with an arrow from the artifact: it is there once it has been deployed, and not before. It is the one line that may end on a box — a project — because an install is into the project and not into anything in it. The work of building and releasing is on the business layer, as a process that delivers the artifact.",
            Replicates => "Replication: what one database or storage keeps is copied to another and kept up to date there — a read replica, a standby, a bucket's copy in another region. Solid, with an arrow from the source to the copy. Between two databases or two storages. It carries a mode — synchronous or asynchronous — and a role, which says what the copy is for. A copy that is not drawn is counted in the source's replicas fact; one that is drawn is joined by this line. A backup is not a replica: say it in the database's backup fact.",
            LinkType => "The schema definition of a relationship between two object types; a link is one instance. The ends are the cardinality, the way an entity-relationship diagram says it: a bar is one, a crow's foot is many — one-to-many by default, crow to crow for many-to-many (one-to-one is not offered). The centre label is the link type's name; the tail and head labels are the API name on each side. Between object types, or an interface as a link constraint.",
            Implements => "An object type conforms to an interface, mapping its properties to the interface's. Drawn from the object type to the interface, dashed, with a hollow head.",
            Extends => "A child interface inherits its parent's properties and constraints. Interface to interface, solid, hollow head.",
            Creates => "An action type's create rule: the action makes objects of this type from its parameters. From the action to the type, dotted, with a filled head — it makes.",
            Modifies => "An action type's modify rule: the action changes property values on objects of this type. From the action to the type, dotted, with an open head — it touches what is there and makes nothing.",
            Deletes => "An action type's delete rule. From the action to the type, dotted, ending in a ring: none left.",
            Links => "An action type's create-link rule: the action links objects of this type. Draw one to each end of the link type it creates. Dotted, ending in a filled diamond — it joins.",
            Unlinks => "An action type's delete-link rule. Draw one to each end of the link type it removes. Dotted, ending in a hollow diamond — the join undone.",
            Calls => "A function-backed action: its edits are computed by the function rather than declared as rules. From the action to the function.",
            Uses => "A type uses a shared property or a value type. An object type's property row already marks the sharing; draw the line when the shared definition itself is on the diagram.",
            Request => "A synchronous call: the caller asks and waits for the answer. HTTP, gRPC, a database-style query to another service. From the caller to what it calls — a service, an API, an external system. An API's own request to a service says which service stands behind it. Say the protocol, and the method and path where there is one. If the caller does not wait, it is not a request: publish to a topic.",
            Publishes => "A service puts a message — an event, a command — on a topic and carries on. From the service to the topic, dashed. The publisher does not know who is listening: draw the consumers as subscribers of the topic, not as targets of the publisher.",
            Subscribes => "A service takes its messages from a topic. From the service to the topic it listens to, dotted — the arrow is the dependency, not the direction the messages travel. Publishes says who puts messages on a topic; subscribes says who takes them off.",
            Stream => "A connection that stays open with data moving in both directions: a websocket, a gRPC stream, a replication channel. Between two services, APIs or external systems, an arrowhead at both ends. Not a topic — nothing waits in the middle — and not a request, because nobody is waiting for one answer.",
            Sequence => "The order work happens in: this task, then that one; this decision, then one of those. Between processes, tasks and decisions. Label a sequence leaving a decision with the answer it stands for. An event is not in sequence with anything — it triggers.",
            Trigger => "What starts work, and what work sets off. An event triggers a process, a task or a decision; work that raises an event triggers it; and one process triggers the next when the end of the first is the start of the second. Dashed, to tell it from sequence: sequence is the path through a process, a trigger is how you get onto it.",
            Values => "A stakeholder weighs the work by a value: security values risk, infrastructure values cost. From the stakeholder to the value, dotted, with an open head. Draw one from each stakeholder that holds the value — three stakeholders drawn to one value hold it in common. Between a stakeholder and a value, and nothing else.",
            Refers => "A reference, drawn. On a layer a reference is a name under its shape; in a frame both things are on one diagram and the reference is a line between them. It joins two things on different layers, in the pairs that may refer: a task realizes a service, a service applies an object type, an object type is embodied by a database, a database stores an entity, software runs on a node and sits behind a gateway. The line is labelled with the verb, read from its tail to its head — draw it either way round. Solid, with an arrow. Give it a label of its own to say something more particular.",
            Derived => "What follows from references in a row, drawn. A service applies an object type that a database embodies, so the service uses the database — and a frame can show the service and the database with the object type left out. It joins two things on different layers where a chain of references holds between their kinds: an object type is backed by an entity, software uses a database and reads and writes an entity, work concerns an object type and the entity behind it, and is supported by the node and the database its software runs on and uses. Labelled with the verb, read from tail to head. Dashed, with an arrow, to tell it from a reference.",
            Link => "A line and nothing more. What a freeform diagram joins its shapes with, and what joins a note to the thing it is about on any layer. Its look is configured on the link itself — the line solid, dashed or dotted, and either end nothing, an arrow, a triangle, a diamond, a dot, or any of the entity-relationship ends. Always allowed, anywhere.",
        }
    }

    /// What kind of tie this is — which is what its line says, on every layer alike.
    pub fn tie(self) -> Tie {
        match self {
            // Structure, and what waits on the other end.
            // A reference is what a thing rests on.
            Identifying | Subtype | NetworkLink | Input | Output | Replicates | LinkType | Extends | Request | Stream | Sequence | Refers | Link => Tie::Holds,
            // Apart in time, by permission, by conforming, on a condition.
            // What is derived holds only by way of what is between: dashed, as the planes
            // draw it.
            NonIdentifying | Routes | Deploys | Implements | Publishes | Trigger | Derived => Tie::Loose,
            // An action's effect on a type; a dependency.
            Creates | Modifies | Deletes | Links | Unlinks | Calls | Uses | Subscribes | Values => Tie::Leans,
        }
    }

    /// How a line of this kind is drawn. Not a choice per kind but a grammar, the same on all
    /// five layers, so that a line can be read before its label is:
    ///
    /// - **The line** is the tie ([`RelationKind::tie`]). Solid *holds* — structure, and what
    ///   waits: an identifying relationship, a cable, a transform's input, a link type,
    ///   inheritance, a request, an open stream, the next task. Dashed is *loose* — the two could be apart: an entity
    ///   with an identity of its own, a route that is permission and not a cable, a type that
    ///   conforms, a message sent and not waited on, an event that sets work off. Dotted
    ///   *leans* — one acts on the other or depends on it: an action's effect on a type, a
    ///   call, a use, a subscription.
    /// - **The ends**: a filled end *makes or joins* — a request's arrow, a create, a link.
    ///   A hollow or open end only *touches, conforms or undoes* — a modify, an unlink, a
    ///   publish, inheritance's hollow triangle. A ring is none left: a delete. A bar and a
    ///   crow's foot are how many.
    /// - **The weight**: heavier is what *carries* — a network link, which is the cable, and
    ///   a stream, which is held open — against the fine line of everything that is said once.
    ///
    /// (An action's five effects were once all the same dotted arrow, told apart only by
    /// their labels; the ends tell them apart now.)
    pub fn notation(self) -> Notation {
        let n = |tail, head| Notation { line: self.tie().line(), tail, head, width: 1, color: None, route: crate::ontology::Route::Orthogonal, end_size: crate::ontology::EndSize::Normal, opacity: 100 };
        let heavy = |tail, head| Notation { width: 2, ..n(tail, head) };
        match self {
            Identifying | NonIdentifying => n(End::ExactlyOne, End::ZeroOrMany),
            NetworkLink => heavy(End::None, End::None),
            Routes | Input | Output | Deploys | Replicates => n(End::None, End::Arrow),
            LinkType => n(End::Bar, End::Crow),
            Subtype | Implements | Extends => n(End::None, End::Triangle),
            Creates => n(End::None, End::Arrow),
            Modifies => n(End::None, End::Open),
            Deletes => n(End::None, End::Circle),
            Links => n(End::None, End::Diamond),
            Unlinks => n(End::None, End::HollowDiamond),
            Calls => n(End::None, End::Open),
            Uses => n(End::None, End::None),
            Request => n(End::None, End::Arrow),
            Publishes | Subscribes => n(End::None, End::Open),
            Stream => heavy(End::Arrow, End::Arrow),
            Sequence | Trigger => n(End::None, End::Arrow),
            // Held in regard, not made or joined: the open head, as a subscription's.
            Values => n(End::None, End::Open),
            Refers | Derived => n(End::None, End::Arrow),
            Link => n(End::None, End::Arrow),
        }
    }
}

/// The three ties a line can be, and the line each is drawn with. See
/// [`RelationKind::notation`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tie {
    /// Structure, and what waits on the other end. Solid.
    Holds,
    /// The two could be apart — in time, by permission, by condition. Dashed.
    Loose,
    /// One acts on the other, or depends on it. Dotted.
    Leans,
}

impl Tie {
    pub fn line(self) -> LineStyle {
        match self {
            Tie::Holds => LineStyle::Solid,
            Tie::Loose => LineStyle::Dashed,
            Tie::Leans => LineStyle::Dotted,
        }
    }
}

/// Something a line carries beside its two ends: a network link's bandwidth, a request's
/// protocol, a link type's description. A layer's lines are what the layer *is*, and this is
/// the part of a line that a look cannot say — so it is data on the relation, declared here
/// per kind and shown on the sheet. A short one is also printed along the line when the line
/// has no label of its own ([`Fact::on_line`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fact {
    /// What the file and the sheet call it.
    pub key: &'static str,
    /// What it is, in a few words, for the sheet.
    pub what: &'static str,
    /// What one looks like.
    pub example: &'static str,
    /// Whether it is printed along a line that has no label. A bandwidth is; a description
    /// is not — an export's runs to a sentence, and a sentence in the middle of a line
    /// covers the shapes either side of it. Such a fact is read on the sheet.
    ///
    /// On a shape ([`ShapeKind::facts`]) it is whether the fact is written in the shape's
    /// tag, in place of the kind's own word: a database's engine is, its backup is not.
    pub on_line: bool,
    /// What it may be, where that is a list and not anything typed: a database's kind.
    /// Empty for a fact that is typed. A list is advisory like every rule here — a value
    /// that is not on it is kept and listed by `:lint` — and it is what a picture can
    /// choose a mark by, which a typed word is not.
    pub choices: &'static [&'static str],
    /// Which of a workbench's own lists this is chosen from, where it is one of them:
    /// `choices` is then what stands where a workbench says nothing, and
    /// [`Fact::choices_in`] is what to ask. An entity's classification and an
    /// application's criticality are — an enterprise has its own levels and tiers, and
    /// its own words for them.
    pub workbench: Option<Own>,
}

/// A list that is a workbench's own to say ([`Scheme`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Own {
    Classifications,
    Criticalities,
}

impl Own {
    pub const ALL: [Own; 2] = [Own::Classifications, Own::Criticalities];

    /// The file in the workbench's folder the list is kept in: one a line. Not a `.json`
    /// — every `.json` under a workbench is a diagram.
    pub fn file(self) -> &'static str {
        match self {
            Own::Classifications => "data.classifications",
            Own::Criticalities => "application.criticalities",
        }
    }

    /// What stands where the workbench has no such file.
    pub fn default(self) -> &'static [&'static str] {
        match self {
            Own::Classifications => DATA_CLASSIFICATIONS,
            Own::Criticalities => CRITICALITY_TIERS,
        }
    }

    /// What the list is called where it is managed: its tab of the `:lists` dialog, and
    /// the first line of its file.
    pub fn title(self) -> &'static str {
        match self {
            Own::Classifications => "data classifications",
            Own::Criticalities => "criticality tiers",
        }
    }

    /// Which end the list starts at. Its order is part of what it says — a picture can
    /// rank by it — so whoever sets the list is told.
    pub fn order(self) -> &'static str {
        match self {
            Own::Classifications => "least sensitive first",
            Own::Criticalities => "most critical first",
        }
    }

    /// The fact chosen from the list, by its key, and the kinds that carry it: read off
    /// [`ShapeKind::facts`], so that what is said of a list where it is managed is not a
    /// second copy of which kinds are tiered.
    pub fn carried(self) -> (&'static str, Vec<ShapeKind>) {
        let of = |k: &ShapeKind| k.facts().iter().find(|f| f.workbench == Some(self)).map(|f| f.key);
        let kinds: Vec<ShapeKind> = ShapeKind::ALL.into_iter().filter(|k| of(k).is_some()).collect();
        (kinds.first().and_then(of).unwrap_or_default(), kinds)
    }
}

impl Fact {
    /// A fact that is typed.
    const fn typed(key: &'static str, what: &'static str, example: &'static str) -> Fact {
        Fact { key, what, example, on_line: false, choices: &[], workbench: None }
    }

    /// The same, written where the thing is drawn: along the line, or in the shape's tag.
    const fn shown(key: &'static str, what: &'static str, example: &'static str) -> Fact {
        Fact { key, what, example, on_line: true, choices: &[], workbench: None }
    }

    /// A fact chosen from a list, and written where the thing is drawn.
    const fn chosen(key: &'static str, what: &'static str, choices: &'static [&'static str]) -> Fact {
        Fact { key, what, example: choices[0], on_line: true, choices, workbench: None }
    }

    /// A fact chosen from a list a workbench may say for itself, and read on the sheet.
    /// A database's engine tells one database from another and stands in for the kind's
    /// word; a classification or a tier ranks a thing, and an entity tagged `regulated`
    /// no longer says it is an entity.
    const fn of_the_workbench(key: &'static str, what: &'static str, list: Own) -> Fact {
        let choices: &'static [&'static str] = match list {
            Own::Classifications => DATA_CLASSIFICATIONS,
            Own::Criticalities => CRITICALITY_TIERS,
        };
        Fact { key, what, example: choices[0], on_line: false, choices, workbench: Some(list) }
    }

    /// The list this fact is chosen from in a workbench of `scheme`. The one place it is
    /// decided whose list is asked: the sheet, `:lint` and `--check` all ask here.
    pub fn choices_in(&self, scheme: &Scheme) -> &'static [&'static str] {
        match self.workbench {
            Some(list) => scheme.list(list),
            None => self.choices,
        }
    }

    /// Whether a value is one this fact may be in a workbench of `scheme`.
    pub fn takes_in(&self, scheme: &Scheme, value: &str) -> bool {
        let choices = self.choices_in(scheme);
        choices.is_empty() || choices.contains(&value)
    }

    /// Whether a value is one this fact may be: anything, for a fact that is typed.
    #[cfg(test)]
    pub fn takes(&self, value: &str) -> bool {
        self.choices.is_empty() || self.choices.contains(&value)
    }
}

/// What a database is, by how it keeps what is in it. The list a database's `type` is
/// chosen from.
pub const DATABASE_TYPES: &[&str] = &["relational", "document", "key-value", "wide-column", "graph", "time-series", "search", "vector", "warehouse", "ledger"];

/// The engines a database's `engine` is chosen from: what the cloud providers' managed
/// services and the infrastructure-as-code resources for them name, by the engine's own
/// name and not the service's — an RDS instance of PostgreSQL is `postgresql`.
pub const DATABASE_ENGINES: &[&str] = &[
    "postgresql", "mysql", "mariadb", "sql server", "oracle", "db2", "sqlite", "aurora", "cockroachdb", "spanner",
    "mongodb", "cosmos db", "couchbase", "firestore",
    "dynamodb", "redis", "memcached",
    "cassandra", "hbase", "bigtable",
    "neo4j", "neptune",
    "influxdb", "timescaledb",
    "elasticsearch", "opensearch",
    "snowflake", "bigquery", "redshift", "synapse", "databricks sql", "clickhouse",
];

/// How sensitive what an entity keeps records of is, least first. The list an entity's
/// `classification` is chosen from. It was typed, and a check cannot ask whether a path
/// reaches regulated data of a word spelt three ways: a constraint is weighed by the
/// classification of the data reached, so the word has to be one of a few.
///
/// `regulated` is what a law or a contract says how to handle — personal data, card
/// numbers, health records — and is above `confidential`, which is the enterprise's own to
/// protect. These four are what stands where a workbench says nothing: an enterprise has
/// its own levels — one models eight, another three — and says them in its workbench
/// ([`Scheme`]). A value that is not on the list is kept and listed, like a database's
/// engine.
pub const DATA_CLASSIFICATIONS: &[&str] = &["public", "internal", "confidential", "regulated"];

/// What a workbench says for itself of the lists the ontology only gives a default for:
/// its data classifications, least sensitive first, and its criticality tiers, most
/// critical first.
///
/// It is the workbench's and not the app's config, as the portfolio is: the levels are
/// the enterprise's, and a team that shares the folder shares them. It is not in
/// `--ontology`, which is one text for every workbench; the spec gives the defaults and
/// says where a workbench's own are kept.
///
/// The slices are `'static` because a field of the sheet holds its list by reference
/// (`form::Unit::Choice`): a list read from a file is kept for the life of the process,
/// once for each different list ([`Scheme::listed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub classifications: &'static [&'static str],
    pub criticalities: &'static [&'static str],
}

impl Default for Scheme {
    fn default() -> Scheme {
        Scheme { classifications: DATA_CLASSIFICATIONS, criticalities: CRITICALITY_TIERS }
    }
}

impl Scheme {
    /// One of its lists.
    pub fn list(&self, list: Own) -> &'static [&'static str] {
        match list {
            Own::Classifications => self.classifications,
            Own::Criticalities => self.criticalities,
        }
    }

    /// The scheme of a workbench whose files say `text` of each list — `None` where it
    /// has no such file.
    pub fn of(text: impl Fn(Own) -> Option<String>) -> Scheme {
        let list = |list: Own| text(list).and_then(|t| Scheme::listed(&t)).unwrap_or(list.default());
        Scheme { classifications: list(Own::Classifications), criticalities: list(Own::Criticalities) }
    }

    /// The list a file says: one a line, in order, a line that starts with `#` passed
    /// over, and one listed twice taken once. The words are kept as they are written —
    /// they are the enterprise's. `None` for a file with nothing listed: it says nothing,
    /// and the default stands.
    pub fn listed(text: &str) -> Option<&'static [&'static str]> {
        let mut lines: Vec<&str> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            return None;
        }
        // Every list ever read, so that reading one again — the watch does, at each
        // change in the folder — keeps nothing new.
        static KEPT: std::sync::Mutex<Vec<&'static [&'static str]>> = std::sync::Mutex::new(Vec::new());
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(list) = kept.iter().find(|list| **list == lines.as_slice()) {
            return Some(list);
        }
        let list: &'static [&'static str] = std::boxed::Box::leak(lines.iter().map(|l| &*std::boxed::Box::leak(l.to_string().into_boxed_str())).collect::<Vec<&'static str>>().into_boxed_slice());
        kept.push(list);
        Some(list)
    }
}

/// How much the business depends on an application, most first. The list a
/// `criticality` is chosen from: an application's, a system's, a platform application's,
/// a monolith's and a service's.
///
/// Three tiers, by what stops when it does: tier 1 is customer-facing, earns revenue or
/// meets a regulatory obligation; tier 2 supports a core internal function, and the work
/// goes on with effort or delay; tier 3 is supporting or internal tooling, and the work
/// can wait. They are what stands where a workbench says nothing: the tiers are meant
/// to be the ones a continuity or recovery plan already uses, and a workbench says its
/// own ([`Scheme`]).
///
/// A system has one because a traditional application, with no ontology drawn, is drawn
/// as a system; a monolith and a service because either is drawn with nothing round it;
/// a platform application because what runs on it depends on it. A service drawn inside
/// an application or a system that has a tier may still say its own, and nothing
/// compares the two: say it on the whole, and on a part only where the part differs.
pub const CRITICALITY_TIERS: &[&str] = &["tier 1", "tier 2", "tier 3"];

impl RelationKind {
    /// Whether this kind's two ends are a cardinality — one, many, at least one — and so are
    /// said by whoever draws it, where every other kind's ends are fixed by what it is: a
    /// request's arrow, an implements' hollow triangle. A relationship between entities and a
    /// link type between object types; nothing else.
    pub fn ends_are_cardinality(self) -> bool {
        matches!(self, Identifying | NonIdentifying | LinkType)
    }

    /// What a line of this kind carries, in the order it is read aloud. Empty for the kinds
    /// whose ends already say everything — a relationship's cardinality is its ends. A link
    /// type's are what a Foundry export says of one beside its two API names, which are its
    /// end labels: none of them is written along the line.
    pub fn facts(self) -> &'static [Fact] {
        const BANDWIDTH: Fact = Fact::shown("bandwidth", "how much can pass", "10 Gbps");
        const MEDIUM: Fact = Fact::shown("medium", "what carries it", "fibre, VPN, peering");
        // Written along the line: a route table's entry has no protocol or port, and with
        // nothing written it was a dashed line under the link it runs beside.
        const DESTINATION: Fact = Fact::shown("destination", "the addresses it is for, where it is a route table's entry", "0.0.0.0/0");
        const PROTOCOL: Fact = Fact::shown("protocol", "what is spoken", "HTTPS, gRPC, TCP");
        const PORT: Fact = Fact::shown("port", "the port it is allowed on", "443");
        const METHOD: Fact = Fact::shown("method", "the verb, where there is one", "GET");
        const PATH: Fact = Fact::shown("path", "what is asked for", "/orders/{id}");
        const MESSAGE: Fact = Fact::shown("message", "the event or command carried", "order.placed");
        const SCHEMA: Fact = Fact::shown("schema", "the format it is written in", "Avro, JSON");
        const CONDITION: Fact = Fact::shown("condition", "when this way is taken", "approved");
        const DESCRIPTION: Fact = Fact::typed("description", "what the link means", "the orders a customer placed");
        const FOREIGN_KEY: Fact = Fact::typed("foreign key", "the property on the many side that holds the key", "customerId");
        const SOURCE: Fact = Fact::typed("source", "the addresses it is allowed from, where that is a range", "10.0.0.0/16");
        const ENVIRONMENT: Fact = Fact::shown("environment", "which environment it is deployed to", "production");
        const RID: Fact = Fact::typed("rid", "what it is in Foundry", "ri.ontology.main.relation.0a1b");
        const MODE: Fact = Fact::shown("mode", "whether a write waits for the copy", "asynchronous, synchronous");
        const ROLE: Fact = Fact::shown("role", "what the copy is for", "read replica, standby, cross-region copy");
        match self {
            Replicates => &[MODE, ROLE],
            NetworkLink => &[BANDWIDTH, MEDIUM],
            Routes => &[PROTOCOL, PORT, SOURCE, DESTINATION],
            Request => &[PROTOCOL, METHOD, PATH],
            Publishes | Subscribes => &[MESSAGE, SCHEMA],
            Stream => &[PROTOCOL],
            Sequence => &[CONDITION],
            LinkType => &[DESCRIPTION, FOREIGN_KEY, RID],
            Deploys => &[ENVIRONMENT],
            Input | Output | Identifying | NonIdentifying | Subtype | Implements | Extends | Creates | Modifies | Deletes | Links | Unlinks | Calls | Uses | Trigger | Values | Refers | Derived | Link => &[],
        }
    }

    /// The fact a line of this kind is not finished without, if there is one: the question
    /// its layer exists to answer. A network link that does not say how much it carries has
    /// said two things are joined and stopped.
    pub fn essential(self) -> Option<Fact> {
        match self {
            NetworkLink => self.facts().first().copied(),
            _ => None,
        }
    }

    /// The fact that finishes a line of this kind where it has no [`essential`] one to
    /// give: a network link's medium. A peering, a hub's attachment and a subnet's are
    /// joins the provider makes, with no bandwidth of their own; what they are is what
    /// there is to say of them. (Every link was asked for a bandwidth: a landing zone's
    /// peerings were each listed, and the only way to clear the list was to make one up.)
    ///
    /// [`essential`]: RelationKind::essential
    pub fn in_its_place(self) -> Option<Fact> {
        match self {
            NetworkLink => self.facts().get(1).copied(),
            _ => None,
        }
    }
}

impl ShapeKind {
    /// The fact a shape of this kind is not finished without, if there is one: a managed
    /// service's type. Every other kind is one thing; this one is whatever its type says,
    /// and with none it is a box that says only that somebody else runs it.
    pub fn essential(self) -> Option<Fact> {
        match self {
            ManagedService | Policy => self.facts().first().copied(),
            _ => None,
        }
    }

    /// What a shape of this kind carries beside its name, in the order the sheet lists it:
    /// a database's engine, a node's instance type, a topic's retention. The shape's half
    /// of what [`RelationKind::facts`] is for a line — what a thing *is like*, which no
    /// line, reference or box says — declared here per kind and kept on the element by
    /// key (`Element.facts`). It is what a reader of Terraform, Bicep or CloudFormation
    /// has to put somewhere, and the list is what keeps that from being every attribute a
    /// provider has: a new thing worth knowing is a new entry here.
    ///
    /// Three things are deliberately not facts. What a thing is *in* — its region, its
    /// network, its account, its security group — is a box it is drawn inside ([`holds`]);
    /// what may reach it is a route; and what it is called where it was defined — an ARN,
    /// a resource ID, a Terraform address — is its `rid`. A fact that repeated one of those
    /// would be a second answer. An ontology type has none: Foundry's own metadata are
    /// fields of the element. What a team wants to say that is not here is a tag.
    ///
    /// No key is the name of a field every shape's sheet has (`kind`, `size`, `line`): a
    /// test in `ui/form.rs` holds that, since the sheet finds a fact by its key.
    pub fn facts(self) -> &'static [Fact] {
        // A diagram is one case of the code it was read from: parameters at their defaults,
        // each condition taken one way, one account of every one a stack set lands in.
        // These two say which case — so that a reader does not take one shape for the
        // only one, or a shape that is there for one that always is.
        const FOR_EACH: Fact = Fact::typed("for each", "what the code makes one of these for, where it makes several", "every account in Production, each availability zone");
        const WHEN: Fact = Fact::typed("when", "the condition it is made under, where it is not always made", "parDdosEnabled, IsPrimaryRegion");
        const PROVIDER: Fact = Fact::typed("provider", "whose service it is", "AWS, Azure, on-premises");
        const RESOURCE: Fact = Fact::typed("resource", "what it is declared as, in the code that builds it", "aws_db_instance");
        // A rule is a route between two things drawn (`allowed_infrastructure`), and a
        // security group takes no line. Code that admits a group, or a range, none of
        // whose members it defines leaves the route nothing to start from: the rule is
        // then what the group is like, and is said here in words.
        const POLICIES: Fact = Fact::typed("policies", "the rules that hold for everything in it", "allowed locations, no public IP, 12 assignments");
        const GRANTED: Fact = Fact::typed("access", "who is given what on it", "platform team: owner; auditors: reader");
        const LOGS_TO: Fact = Fact::typed("logs to", "where its logs are sent", "the log workspace alz-log-analytics");
        const DENIES: Fact = Fact::typed("denies", "the traffic it refuses by a rule of its own — what no rule lets in is refused without one", "all outbound to the internet");
        const ADMITS: Fact = Fact::typed("admits", "the traffic it lets in from callers that are not drawn — a rule whose caller is drawn is a route", "tcp 3306 from the group default");
        const ENVIRONMENT: Fact = Fact::typed("environment", "what it is used for", "production, staging");
        const OWNER: Fact = Fact::typed("owner", "who answers for it", "the payments team");
        const VERSION: Fact = Fact::typed("version", "which release of it", "16.3");
        const ENCRYPTION: Fact = Fact::typed("encryption", "how what it keeps is encrypted", "at rest, customer-managed key");
        const ACCESS: Fact = Fact::typed("access", "whether it can be reached from outside", "private, public");
        const INSTANCE: Fact = Fact::typed("instance type", "the size it is rented or built at", "t3.large, Standard_D4s_v5");
        const SCHEDULE: Fact = Fact::typed("schedule", "when it runs", "hourly, when an input changes");
        const RETENTION: Fact = Fact::typed("retention", "how long what is in it is kept", "7 days");
        const DURATION: Fact = Fact::typed("duration", "how long it takes, or may take", "2 working days");
        // What the business depends on, as a tier: an application, a system, a platform
        // application, and software that stands as an application by itself — a monolith,
        // a service. One fact, by one key, so that a check asks it of each the same way.
        const CRITICALITY: Fact = Fact::of_the_workbench("criticality", "how much the business depends on it", Own::Criticalities);
        match self {
            // ── data ──
            Entity => const {
                &[
                    Fact::typed("table", "what the table is called in the database", "sales.orders"),
                    Fact::of_the_workbench("classification", "how sensitive what it holds is", Own::Classifications),
                    RETENTION,
                    OWNER,
                ]
            },
            Schema => const { &[OWNER] },
            // ── infrastructure ──
            Node => const {
                &[
                    Fact::shown("type", "what sort of computer it is", "virtual machine, cluster, container host"),
                    INSTANCE,
                    Fact::typed("cpu", "how many processors", "4 vCPU"),
                    Fact::typed("memory", "how much memory", "16 GiB"),
                    Fact::typed("os", "the operating system or image it runs", "Ubuntu 24.04"),
                    Fact::typed("count", "how many of it there are, or between how many", "3, 2 to 6"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Database => const {
                &[
                    Fact::chosen("engine", "the database software", DATABASE_ENGINES),
                    Fact::chosen("type", "how it keeps what is in it", DATABASE_TYPES),
                    VERSION,
                    INSTANCE,
                    Fact::typed("storage", "how much it can keep", "500 GiB"),
                    Fact::typed("availability", "what it survives the loss of", "multi-zone, single zone"),
                    Fact::typed("replicas", "the copies that are read from", "2 read replicas"),
                    ENCRYPTION,
                    Fact::typed("backup", "how long backups are kept", "7 days"),
                    ACCESS,
                    Fact::typed("endpoint", "the address and port it answers on", "orders.db.example.internal:5432"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Storage => const {
                &[
                    Fact::shown("type", "what is kept in it", "object, file, block"),
                    Fact::typed("tier", "how quickly what is in it can be read", "standard, cool, archive"),
                    Fact::typed("capacity", "how much it can keep", "2 TiB"),
                    Fact::typed("versioning", "whether earlier versions are kept", "on"),
                    ENCRYPTION,
                    ACCESS,
                    Fact::typed("lifecycle", "what becomes of what is in it over time", "archive after 90 days"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Dataset => const {
                &[
                    Fact::typed("format", "what it is written as", "Parquet, Delta, CSV"),
                    Fact::typed("partitioning", "what it is divided by", "by day"),
                    RETENTION,
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Artifact => const {
                &[
                    Fact::shown("type", "what was built", "container image, package, product version"),
                    VERSION,
                    Fact::typed("digest", "the hash that identifies the build", "sha256:0a1b…"),
                    Fact::typed("registry", "where it is kept until it is deployed", "registry.example.internal/orders"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Repository => const {
                &[
                    Fact::typed("host", "the service it is kept on", "GitHub, GitLab, Foundry"),
                    Fact::typed("url", "where it is cloned from", "https://git.example.internal/orders.git"),
                    Fact::typed("branch", "the branch that is released", "main"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Gateway => const {
                &[
                    Fact::shown("type", "what it does to traffic", "load balancer, firewall, NAT, VPN, API gateway"),
                    Fact::typed("scheme", "which side it faces", "internet-facing, internal"),
                    Fact::typed("listeners", "the ports and protocols it takes traffic on", "443 HTTPS"),
                    Fact::typed("tls", "the least version of TLS it accepts", "TLS 1.2"),
                    Fact::typed("waf", "whether a web application firewall is on it", "on"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            DataConnection => const {
                &[
                    Fact::shown("source", "the sort of system it reads", "PostgreSQL, SAP, S3"),
                    Fact::typed("sync", "how what it reads is brought in", "batch, streaming, change data capture"),
                    SCHEDULE,
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Policy => const {
                &[
                    Fact::shown("type", "which kind of rule it is", "service control policy, policy assignment, role assignment, role definition, service perimeter"),
                    Fact::typed("effect", "what it does where it holds", "deny, allow, audit"),
                    Fact::typed("principal", "who it is given to, where it gives access", "the platform team, a service account"),
                    Fact::typed("rules", "what it says, in words", "no public IP, allowed locations"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            ManagedService => const {
                &[
                    Fact::shown("type", "which service it is", "key vault, secret store, DNS zone, queue, log workspace"),
                    Fact::typed("tier", "the plan it is on", "standard, premium"),
                    ACCESS,
                    Fact::typed("retention", "how long what is in it is kept", "90 days"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            External => const { &[OWNER] },
            Transform => const {
                &[
                    Fact::typed("language", "what it is written in", "Python, SQL"),
                    Fact::typed("mode", "how much it builds at a run", "batch, incremental, streaming"),
                    SCHEDULE,
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            Network => const {
                &[
                    Fact::shown("type", "what sort of network it is", "VPC, subnet, VLAN"),
                    Fact::typed("cidr", "the addresses in it", "10.0.0.0/16"),
                    Fact::typed("tier", "whether it has a way out to the internet", "public, private"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                    RESOURCE,
                ]
            },
            SecurityGroup => const { &[ADMITS, DENIES, FOR_EACH, WHEN, PROVIDER, RESOURCE] },
            Datacenter => const {
                &[
                    Fact::typed("operator", "who runs the building", "a colocation provider"),
                    Fact::typed("tier", "the availability it is built for", "Tier III"),
                ]
            },
            Location => const {
                &[
                    Fact::shown("type", "what sort of place it is", "region, availability zone, city"),
                    Fact::typed("code", "what the provider calls it", "us-east-1, westeurope"),
                    FOR_EACH,
                    WHEN,
                    PROVIDER,
                ]
            },
            // Each of the four says what its provider calls it, and its tag says that in
            // place of the kind's word: a subscription is an account and a management group
            // an organization, and a reader of Azure looks for the words Azure uses. A fact,
            // not a kind for each provider's word: what may be inside what, and what it says,
            // is the same for a subscription as for any account.
            //
            // And each says what is set on it as a whole: the policies that hold for what is
            // in it, who is given access to it, and where its logs are sent. A box takes no
            // line and makes no reference, so none of the three can be drawn; they are said
            // in words and written under its name (`Element::under_name`), as a security
            // group's rules with no caller are. Most of a landing zone's code is these.
            Account => const { &[Fact::shown("type", "what its provider calls it", "AWS account, subscription, enrollment"), ENVIRONMENT, OWNER, POLICIES, GRANTED, LOGS_TO, FOR_EACH, WHEN, PROVIDER, RESOURCE] },
            Workspace => const { &[Fact::shown("type", "what its provider calls it", "workspace, space"), ENVIRONMENT, OWNER, POLICIES, GRANTED, LOGS_TO, FOR_EACH, WHEN, PROVIDER, RESOURCE] },
            Project => const { &[Fact::shown("type", "what its provider calls it", "resource group, project, compartment"), ENVIRONMENT, OWNER, POLICIES, GRANTED, LOGS_TO, FOR_EACH, WHEN, PROVIDER, RESOURCE] },
            Organization => const { &[Fact::shown("type", "what its provider calls it", "management group, organizational unit, folder"), OWNER, POLICIES, GRANTED, LOGS_TO, FOR_EACH, WHEN, PROVIDER, RESOURCE] },
            // ── ontology: Foundry's metadata are the element's own fields ──
            ObjectType | Interface | ActionType | Function | SharedProperty | ValueType | ObjectTypeGroup => &[],
            // ── application ──
            // A service and a monolith have a tier: either is drawn with no application
            // or system round it, and is then what the business depends on. A microservice
            // is one of many that make an application up, and the tier is that
            // application's or system's.
            Service | Monolith => const {
                &[
                    CRITICALITY,
                    Fact::typed("language", "what it is written in", "Go, Java 21"),
                    Fact::typed("runtime", "what it runs in", "a container, the JVM"),
                    VERSION,
                    OWNER,
                ]
            },
            Microservice => const {
                &[
                    Fact::typed("language", "what it is written in", "Go, Java 21"),
                    Fact::typed("runtime", "what it runs in", "a container, the JVM"),
                    VERSION,
                    OWNER,
                ]
            },
            Serverless => const {
                &[
                    Fact::typed("runtime", "what it runs in", "python3.12, nodejs22"),
                    Fact::typed("memory", "how much memory a run is given", "512 MB"),
                    Fact::typed("timeout", "how long a run may take", "30 s"),
                    OWNER,
                ]
            },
            MicroUi => const { &[Fact::typed("framework", "what it is built with", "React, Angular"), VERSION, OWNER] },
            Screen => const { &[OWNER] },
            // The base URL is the API's as it is an external system's, by the same key:
            // a caller in another team's diagram knows the API by its address, and that
            // is how the two are found to be one (`registry::own_api`).
            Api => const {
                &[
                    Fact::shown("style", "how it is called", "REST, gRPC, GraphQL"),
                    Fact::typed("base url", "the address its routes are under", "https://orders.example.internal/v1"),
                    VERSION,
                    Fact::typed("auth", "how a caller proves who it is", "OAuth 2.0, mutual TLS"),
                    OWNER,
                ]
            },
            Topic => const {
                &[
                    Fact::shown("type", "how messages wait in it", "topic, queue, stream"),
                    Fact::typed("broker", "what it is kept on", "Kafka, SQS, Service Bus"),
                    Fact::typed("partitions", "how many it is divided into", "12"),
                    RETENTION,
                    Fact::typed("ordering", "what order messages are given out in", "first in first out, by key"),
                    OWNER,
                ]
            },
            // What an analysis of a dependency asks of software that is not yours. The base
            // URL is here and not on the line: a request's `path` is the route, one line a
            // route, and the address every one of them is under is the system's, said once.
            ExternalSystem => const {
                &[
                    Fact::typed("base url", "the address its routes are under", "https://api.example.com/v2"),
                    Fact::typed("vendor", "whose it is", "a payment provider"),
                    Fact::typed("auth", "how a caller proves who it is", "API key, OAuth 2.0, mutual TLS"),
                    Fact::typed("data shared", "what is sent to it, and how sensitive that is", "card numbers, personal data"),
                    ENVIRONMENT,
                    VERSION,
                    Fact::typed("contract", "the agreement it is used under", "master services agreement, 99.9 % uptime"),
                    Fact::typed("documentation", "where it is described", "https://docs.example.com/api"),
                    Fact::typed("contact", "who to ask about it there", "support@example.com"),
                    OWNER,
                ]
            },
            // A system has a tier as an application has: a traditional application is drawn
            // as a system, its ontology implicit, and with no tier there a principle that
            // asks the tier had nothing to ask it of.
            OntologyApplication | System => const { &[CRITICALITY, VERSION, OWNER] },
            PlatformApplication => const { &[CRITICALITY, Fact::typed("vendor", "whose it is", "Palantir, ServiceNow"), VERSION, OWNER] },
            // ── business ──
            Process => const { &[OWNER, Fact::typed("frequency", "how often it is done", "daily, 200 a week"), DURATION] },
            Task => const { &[Fact::shown("type", "who or what does it", "manual, automated"), DURATION] },
            Event => const { &[Fact::shown("type", "what sort of happening it is", "start, end, timer, message")] },
            Decision => const { &[Fact::typed("question", "what is asked at it", "is the order over the limit?")] },
            Role => const { &[Fact::shown("type", "what does the work", "person, team, system, outside party")] },
            Stakeholder => const { &[Fact::shown("type", "where it stands", "team, function, customer, regulator")] },
            // Typed, not shown: the tag says `value`, and a measure is read on the sheet.
            Value => const { &[Fact::typed("measure", "how it is measured", "monthly spend, lead time, open findings")] },
            // ── plain shapes: pictures, with nothing to say ──
            _ => &[],
        }
    }
}

/// The families relations come in — the picker's headings, and the palette's.
///
/// One family per layer, because a layer's lines are what the layer *is*: relationships on
/// the data layer, networking on the infrastructure. The ontology has two — how its types
/// fit together, and what an action does when it runs. `Other` is last because it holds the
/// one line that says nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Relationships,
    Networking,
    Schema,
    Rules,
    Messaging,
    Process,
    /// The business layer's second family: who weighs the work, and by what.
    Stakes,
    /// A frame's two lines: what crosses layers, drawn.
    Crossing,
    Other,
}

impl Family {
    pub const ALL: [Family; 9] = [Family::Relationships, Family::Networking, Family::Schema, Family::Rules, Family::Messaging, Family::Process, Family::Stakes, Family::Crossing, Family::Other];

    pub fn name(self) -> &'static str {
        match self {
            Family::Relationships => "relationships",
            Family::Networking => "networking",
            Family::Schema => "ontology schema",
            Family::Rules => "action rules",
            Family::Messaging => "calls and events",
            Family::Process => "process",
            Family::Stakes => "stakes",
            Family::Crossing => "across layers",
            Family::Other => "other",
        }
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Family::Relationships => "how entities relate, and how many of each",
            Family::Networking => "what is joined to what, how much can pass, and what may",
            Family::Schema => "how the ontology's types fit together",
            Family::Rules => "what an action type does to objects when it runs",
            Family::Messaging => "who calls whom, and who publishes and listens",
            Family::Process => "the order of the work, and what starts it",
            Family::Stakes => "who has a stake in the work, and what they value",
            Family::Crossing => "in a frame: what a thing refers to on another layer, and what follows from that",
            Family::Other => "the plain link — allowed anywhere, with no meaning to the rules",
        }
    }
}

/// How many kinds a relation may reach from a shape and still be *suggested* from it.
///
/// A relation that can go to only a handful of kinds from here is a specific claim — an
/// object type implements an interface, an action calls a function, a service publishes to a
/// topic — and those are the lines worth putting first. One that fans out across a whole
/// layer is still offered, just not first: suggesting it would suggest everything. Four keeps
/// an object type's whole schema and a topic's two ends. (It kept a service's calls until
/// the monolith was a kind: a request now reaches six — service, microservice, monolith,
/// serverless function, API, external system — and is offered below with the rest. Five was tried, and made the
/// network link, which reaches the whole infrastructure layer, a suggestion.)
pub const SUGGEST_AT_MOST: usize = 4;

/// The lines worth drawing first from a shape of kind `from`, on a diagram of `view`: each
/// specific relation that may reach at most [`SUGGEST_AT_MOST`] of the kinds the view shows,
/// paired with each of those kinds — in picker order, then palette order.
///
/// Composites and plain shapes are left out as targets: a box around things takes no lines,
/// and a plain shape only the plain one. A plain shape or a freeform tab has no suggestions
/// at all; the rules have nothing to say.
pub fn suggestions(from: ShapeKind, view: View) -> Vec<(RelationKind, ShapeKind)> {
    if view == View::Freeform || from.layer() == Layer::Sketch {
        return Vec::new();
    }
    let targets: Vec<ShapeKind> = ShapeKind::ALL
        .into_iter()
        .filter(|k| view.shows(*k) && !k.is_sketch() && !k.is_composite())
        .collect();
    let mut out = Vec::new();
    for r in RelationKind::ALL.into_iter().filter(|r| r.is_specific()) {
        let reach: Vec<ShapeKind> = targets.iter().copied().filter(|k| allowed(r, from, *k).is_ok()).collect();
        if reach.len() <= SUGGEST_AT_MOST {
            out.extend(reach.into_iter().map(|k| (r, k)));
        }
    }
    out
}

/// How many kinds an arrow on a hovered shape offers: what fits beside the arrow, each with
/// its picture, and few enough to take in without reading. The add dialog has the rest.
pub const NEIGHBOURS: usize = 3;

/// The kinds most worth opening off a shape of kind `from`, on a diagram of `view` — at most
/// [`NEIGHBOURS`], most likely first. What the pointer resting on a hovered shape's arrow
/// is offered.
///
/// It is the grammar asked three times, and no list of its own: first the kinds the
/// suggested lines reach ([`suggestions`]) — an object type's link type, a service's
/// topic; then any kind a specific line may reach from here; then another of the same
/// kind, and the view's kinds in palette order — which is all a freeform tab or a plain
/// shape has, the rules having nothing to say of either. Never a box around things, which
/// takes no line, and never a note or a caption.
pub fn neighbours(from: ShapeKind, view: View) -> Vec<ShapeKind> {
    let shown: Vec<ShapeKind> = ShapeKind::ALL.into_iter().filter(|k| view.shows(*k) && !k.is_composite() && !k.is_annotation()).collect();
    let specific = |k: &ShapeKind| RelationKind::ALL.into_iter().any(|r| r.is_specific() && allowed(r, from, *k).is_ok());
    let mut out: Vec<ShapeKind> = Vec::new();
    let ranked = suggestions(from, view)
        .into_iter()
        .map(|(_, k)| k)
        .chain(shown.iter().copied().filter(specific))
        .chain(std::iter::once(from).filter(|k| !k.is_composite() && !k.is_annotation()))
        .chain(shown.iter().copied());
    for k in ranked {
        if out.len() < NEIGHBOURS && !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

// ─── the rules ──────────────────────────────────────────────────────────────

/// Whether `rel` may join `src` to `dst` — and if not, why not.
///
/// This is the whole grammar, in one function, and it is *advisory*: the app draws whatever
/// you ask it to, and marks a relation the rules refuse rather than refusing it. A diagram is
/// often a sketch before it is a model, and a tool that will not let you draw the wrong line
/// is a tool you stop using. But the mark is always there, `:lint` lists every one, and the
/// relation picker offers the allowed kinds first with the rest dimmed and the reason beside
/// them — which is how the rules teach rather than police.
///
/// The order of the questions is the order of the model: is it a plain line (always fine);
/// are both ends things with a kind; are they on one layer — *layers do not connect*; is the
/// line one of that layer's own; and only then, does that layer's grammar allow the pair.
///
/// The reasons are `&'static str` so that the picker, the status line and `:lint` all print
/// the same words for the same refusal.
pub fn allowed(rel: RelationKind, src: ShapeKind, dst: ShapeKind) -> Result<(), &'static str> {
    if rel == Link {
        // The plain link belongs to no layer and says nothing, so there is nothing to refuse.
        return Ok(());
    }
    // A plain shape means whatever its label says, so a line with a meaning has nothing to
    // attach it to. A note is joined to what it is about by a plain link.
    if src.is_sketch() || dst.is_sketch() {
        return Err("a plain shape or a note has no kind for this line to mean anything — join it with a plain link, or give the shape a kind from this layer");
    }
    let (sl, dl) = (src.layer(), dst.layer());
    // A frame's two lines are the ones that cross: judged by what the two ends may say of
    // each other, which is `says` — the same table a reference is judged by.
    if rel.family() == Family::Crossing {
        if sl == dl {
            return Err(sl.lines());
        }
        return match (rel, says(src, dst)?) {
            (Refers, Said { derived: false, .. }) | (Derived, Said { derived: true, .. }) => Ok(()),
            (Refers, _) => Err("that follows from references in between and is not said outright — draw it as a derived line"),
            _ => Err("that is said outright and is not derived — draw it as a reference"),
        };
    }
    if sl != dl {
        return Err("layers do not connect: a line joins two things on one layer — to say that this depends on something on another layer, refer to it instead (:refer)");
    }
    let home = rel.layer().expect("every line but the plain link and a frame's two has a layer");
    if home != sl {
        return Err(sl.lines());
    }
    match home {
        Layer::Data => allowed_data(src, dst),
        Layer::Infrastructure => allowed_infrastructure(rel, src, dst),
        Layer::Ontology => allowed_ontology(rel, src, dst),
        Layer::Application => allowed_application(rel, src, dst),
        Layer::Business => allowed_business(rel, src, dst),
        Layer::Sketch => unreachable!("no relation has the sketch layer for a home"),
    }
}

/// The data layer's grammar: a relationship joins two entities, whichever of the three kinds
/// of relationship it is. What differs between them is what the line *says*, not where it
/// may go — so there is one rule: the cardinality at each end does the rest for the two
/// that have one, and a subtype's triangle says which end is the parent.
fn allowed_data(src: ShapeKind, dst: ShapeKind) -> Result<(), &'static str> {
    match (src, dst) {
        (Entity, Entity) => Ok(()),
        _ => Err("a relationship joins two entities — a schema holds its entities by having them drawn inside it, and takes no lines of its own"),
    }
}

/// The infrastructure layer's grammar: anything on the network can be linked to anything on
/// it — that is what a network is — but traffic has a direction, and some things only answer.
/// A transform is not on the network: it is code that runs, and what reaches it is data, as
/// an input — from where the data is kept, or from the transform before it.
fn allowed_infrastructure(rel: RelationKind, src: ShapeKind, dst: ShapeKind) -> Result<(), &'static str> {
    const NOT_NETWORKED: &str = "a transform is not on the network — it is code that runs when its inputs change; what it reads comes to it as an input, from the database or storage that keeps it or from the transform before it";
    // A datacenter, a location and an account are where things are, and whose: none is on
    // the network, so neither end of a link or a route can be one. A network is the one
    // boundary that is also a thing.
    const NOT_A_THING: &str = "a security group, a datacenter, a location, an account, an organization, a workspace or a project is a box around what is in it, not a thing on the network — draw the line to the network, the gateway or the dataset inside it";
    let boxed = |k: ShapeKind| matches!(k, SecurityGroup | Datacenter | Location | Account | Organization | Workspace | Project);
    match rel {
        // Asked before the boxes are refused: a deploy into a project is the one line that
        // ends on one.
        Deploys => match (src, dst) {
            (Artifact, Node | Project) => Ok(()),
            (Artifact, Account | Organization | Workspace) => Err("an artifact is installed into a project, not into the account, the organization or the workspace around it — draw the line to the project inside it"),
            (Artifact, _) => Err("an artifact is deployed to where it runs or is installed — a node, or a project; a database, a dataset, a gateway and a network take none"),
            _ => Err("only an artifact is deployed — a built, versioned thing; draw the line from the artifact to the node or the project it lands in"),
        },
        _ if boxed(src) || boxed(dst) => Err(NOT_A_THING),
        NetworkLink | Routes if src == Transform || dst == Transform => Err(NOT_NETWORKED),
        NetworkLink | Routes | Input | Output if src == Policy || dst == Policy => Err("a policy is a rule, not a thing on the network — draw it inside the organization, the account, the workspace or the project it is set on; a rule about traffic between two things is the route between them"),
        NetworkLink | Routes | Input | Output if src == Artifact || dst == Artifact => Err("an artifact is a built thing, kept until it is deployed — it is not on the network and is no part of a pipeline's data; draw a deploys line from it to the node or the project it lands in"),
        Input | Output if src == Repository || dst == Repository => Err("a repository keeps source, not a pipeline's data — a transform reads a dataset, a database or a storage; join the repository to what reaches it with a network link or a route"),
        // Asked before the network's own refusals: none of them is about a copy.
        Replicates => match (src, dst) {
            (Database, Database) | (Storage, Storage) => Ok(()),
            (Database, Storage) => Err("a database copied into storage is a backup, not a replica — say it in the database's backup fact; a replica is another database"),
            (Storage, Database) => Err("a storage is replicated to another storage — what loads a database from files is a transform: draw an input to it and an output from it"),
            (Dataset, _) | (_, Dataset) => Err("a dataset is built by a transform, not replicated — draw an output line to it from the transform that writes it"),
            (Database | Storage, _) => Err("a replica is another of the same — a database is replicated to a database, a storage to a storage"),
            _ => Err("only what keeps data is replicated — draw the line from a database to its replica, or from a storage to its copy; between two things on the network the line is a network link or a route"),
        },
        NetworkLink | Routes if src == Dataset || dst == Dataset => Err("a dataset is not on the network — it is data a transform writes and reads; draw an output line to it from the transform that builds it, and an input line from it to the one that reads it"),
        NetworkLink => Ok(()),
        Routes => match src {
            Database | Storage => Err("a database or a storage service answers traffic, it does not start it — draw the route from the node or gateway that calls it"),
            Repository => Err("a repository answers traffic, it does not start it — draw the route from the node or gateway that reads it"),
            _ => Ok(()),
        },
        Input => match (src, dst) {
            // A data connection keeps nothing, and is where what a sync reads comes from.
            (Database | Storage | Dataset | Transform | DataConnection, Transform) => Ok(()),
            (_, Transform) => Err("a transform's input is data — it comes from the dataset, the database or the storage that keeps it, from a data connection, or from the transform before this one; a node, a gateway and a network keep none"),
            _ => Err("an input is into a transform — from where the data is kept, or from the transform before it; between two things on the network the line is a network link or a route"),
        },
        Output => match (src, dst) {
            (Transform | DataConnection, Dataset | Storage | Database) => Ok(()),
            (Transform | DataConnection, Transform) => Err("what one transform hands the next is an input to the next — draw an input line; an output is to the dataset it writes, or the storage or database that keeps it"),
            (Transform | DataConnection, _) => Err("an output is written to where data is kept — a dataset, a storage or a database; a node, a gateway and a network keep none"),
            _ => Err("an output is written by a transform, or landed by a data connection — draw it from the transform that builds the dataset to the dataset"),
        },
        _ => unreachable!("only the infrastructure's relations are routed here"),
    }
}

/// The ontology layer's grammar: which of Foundry's relations may join which of its types.
fn allowed_ontology(rel: RelationKind, src: ShapeKind, dst: ShapeKind) -> Result<(), &'static str> {
    let typed = |k: ShapeKind| matches!(k, ObjectType | Interface);
    match rel {
        LinkType => match (typed(src), typed(dst)) {
            (true, true) => Ok(()),
            _ => Err("a link type joins two object types — or an interface, as a link constraint"),
        },
        Implements => match (src, dst) {
            (ObjectType, Interface) => Ok(()),
            (Interface, Interface) => Err("an interface extends another; an object type implements one"),
            _ => Err("implements runs from an object type to an interface"),
        },
        Extends => match (src, dst) {
            (Interface, Interface) => Ok(()),
            _ => Err("extends runs from a child interface to its parent"),
        },
        Creates | Modifies | Deletes | Links | Unlinks => match (src, typed(dst)) {
            (ActionType, true) => Ok(()),
            (ActionType, false) => Err("an action's rule acts on an object type, or on everything implementing an interface"),
            _ => Err("only an action type creates, modifies, deletes, links or unlinks"),
        },
        Calls => match (src, dst) {
            (ActionType, Function) => Ok(()),
            _ => Err("calls runs from an action type to the function that backs it"),
        },
        Uses => match (src, dst) {
            (ObjectType | Interface | ActionType, SharedProperty | ValueType) => Ok(()),
            (SharedProperty, ValueType) => Ok(()),
            _ => Err("uses runs from a type to a shared property or a value type"),
        },
        _ => unreachable!("only the ontology's relations are routed here"),
    }
}

/// The application layer's grammar. The distinction it keeps is whether the caller waits: a
/// request goes to something that answers, an event goes through a topic, and a stream is a
/// connection between two things that both talk.
fn allowed_application(rel: RelationKind, src: ShapeKind, dst: ShapeKind) -> Result<(), &'static str> {
    if src == System || dst == System {
        return Err("a system is a boundary — the services drawn inside it make the calls, so join those");
    }
    // An application is a thing when it refers and a box when it is drawn: what calls and
    // is called is a function or a route inside it, and a line to the box would not say
    // which.
    if src == OntologyApplication || dst == OntologyApplication {
        return Err("an ontology application is a box around its functions and routes — those make the calls and take them, so join the function or the API drawn inside it");
    }
    if src == PlatformApplication || dst == PlatformApplication {
        return Err("a platform application is a box around the applications that run on it — it makes no calls and takes none, so join the function or the API drawn inside the application");
    }
    // A micro UI is where a person's requests begin. It calls and is not called — except
    // by another micro UI, which loads it — and what it has to say to a topic, the service
    // behind it says.
    if dst == MicroUi && !matches!(src, MicroUi | Screen) {
        return Err("a micro UI is what a person uses — it makes the calls, it is not called; draw the line from it, or from the micro UI or the screen that loads it");
    }
    if src == MicroUi && matches!(rel, Publishes | Subscribes) {
        return Err("a micro UI talks to the back end by requests and streams — the service behind it is what publishes and subscribes");
    }
    // A screen is the same, a page at a time: it is opened by another screen, or shown by
    // a micro UI, and by nothing behind them.
    if dst == Screen && !matches!(src, MicroUi | Screen) {
        return Err("a screen is what a person sees — it makes the calls, it is not called; draw the line from it, or from the screen that opens it");
    }
    if src == Screen && matches!(rel, Publishes | Subscribes) {
        return Err("a screen talks to the back end by requests and streams — the service behind it is what publishes and subscribes");
    }
    match rel {
        Request => match (src, dst) {
            (Topic, _) => Err("a topic does not call anything — the services that want its messages subscribe to it"),
            (_, Topic) => Err("a topic is published to, not requested — a request waits for an answer and a topic never gives one"),
            _ => Ok(()),
        },
        Publishes => match (src, dst) {
            (Topic, _) => Err("a topic is where messages wait — a service publishes to it"),
            (_, Topic) => Ok(()),
            _ => Err("publishing goes to a topic — draw the topic and let its consumers subscribe; a direct call is a request"),
        },
        Subscribes => match (src, dst) {
            (Topic | Api, _) => Err("a service subscribes — from the service that wants the messages to the topic it listens to"),
            (_, Topic) => Ok(()),
            _ => Err("subscribing is to a topic — from the service that wants the messages to the topic they wait on"),
        },
        Stream => match (src, dst) {
            (Topic, _) | (_, Topic) => Err("a topic is published and subscribed to — a stream is a connection held open between two services, with nothing waiting in the middle"),
            _ => Ok(()),
        },
        _ => unreachable!("only the application's relations are routed here"),
    }
}

/// The business layer's grammar. Sequence is the path through the work; a trigger is how you
/// get onto the path — and an event is never on it.
fn allowed_business(rel: RelationKind, src: ShapeKind, dst: ShapeKind) -> Result<(), &'static str> {
    if src == Role || dst == Role {
        return Err("a role is a lane — draw the task inside it; the lines join the work, and the lane says whose it is");
    }
    let stakes = |k: ShapeKind| matches!(k, Stakeholder | Value);
    match rel {
        Values => match (src, dst) {
            (Stakeholder, Value) => Ok(()),
            (Value, Stakeholder) => Err("a values line goes from the stakeholder to what it values — draw it the other way round"),
            (Stakeholder, Stakeholder) => Err("a stakeholder values a value, not another stakeholder — draw a value they both hold, and a values line to it from each"),
            (Value, Value) => Err("a value is held by stakeholders and does not hold another value — draw a values line to each from the stakeholders that hold it"),
            _ => Err("a values line goes from a stakeholder to a value it weighs the work by — the work is joined by sequence and trigger"),
        },
        _ if stakes(src) || stakes(dst) => Err("a stakeholder or a value is not work — it takes no sequence or trigger; draw a values line from the stakeholder to the value"),
        Sequence => match (src, dst) {
            (Event, _) | (_, Event) => Err("an event is not a step — it triggers work, or work triggers it; sequence is the order of the tasks"),
            _ => Ok(()),
        },
        Trigger => match (src, dst) {
            (Event, Event) => Err("an event does not cause an event by itself — draw the work in between that raises the second"),
            (Event, _) | (_, Event) => Ok(()),
            (Process, Process) => Ok(()),
            _ => Err("inside a process the work is in sequence — a trigger starts work from an event, raises an event, or hands one process on to the next"),
        },
        _ => unreachable!("only the business layer's relations are routed here"),
    }
}

// ─── references ─────────────────────────────────────────────────────────────

/// Whether a `src` may *refer* to a `dst` on another layer — and what the reference says,
/// or why not.
///
/// A line joins two things on one layer. A reference is how a thing on one layer says what
/// it has to do with a thing on a layer **beneath its own** — any of them, never one above
/// and never its own. It is not drawn as a line, because it is not a line of either layer —
/// it has no cardinality, no bandwidth, no protocol. It is a fact about the model, and it is
/// what makes the five layers one model.
///
/// Down is where a reference may go; it is not what a reference may say. The model is a
/// knowledge graph, and a graph in which anything may be said of anything says nothing, so
/// the pairs that may refer are **named here one by one, each with its verb**, and they are
/// the ones people say aloud: work *realizes* software, software *applies* an object type,
/// an object type *is embodied by* a database, a database *stores* an entity — and software
/// *runs on* a node and *sits behind* a gateway. A pair that is not named is refused, however
/// far down it reaches. To let something new be said, add the pair and its verb to the table
/// below, and its reading from the other end to [`read_back`]; do not loosen a catch-all.
///
/// Most of what is named goes one layer down, and what a thing has to do with a layer
/// further down then follows from two steps in a row ([`derived`]): a service applies an
/// object type that a database embodies, so the service uses the database. That is worked
/// out and never kept, so the picture of what was said and the picture of what follows from
/// it cannot disagree. A pair is named across more than one layer only where nothing in
/// between could bear it out. Where software is deployed is the case in hand: software is
/// spoken of as what it means — application *qua ontology*, applying object types — and as
/// something deployed — application *qua deployment*, running on a node — and a service
/// with no object type at all still runs somewhere. An ontology application is the same
/// said of software that is hosted: it *is kept in* a repository and *uses* a dataset —
/// and it says so as a whole, though it is drawn as a box ([`ShapeKind::is_thing`]). The
/// platform application it runs on is on its own layer, so that is said by position
/// ([`holds`]); the platform, as a whole, refers to the infrastructure and nothing else. It may refer to anything on the ontology and infrastructure
/// layers, each pair with its verb, and to nothing on the data layer, which only the
/// infrastructure has. (A service once referred straight to its
/// database and its entities too, and a task to an object type: the same thing said twice,
/// once by the reference and once by the chain. Those stay derived.)
///
/// Like [`allowed`] this is advisory and is the only place the pairing is decided: a
/// reference the table refuses is kept and marked, and the reason says what the thing
/// *does* refer to. `Ok` carries the verb — "A *is embodied by* B".
pub fn refers(src: ShapeKind, dst: ShapeKind) -> Result<&'static str, &'static str> {
    // A box is asked of `is_thing`: an ontology application, taken whole, is one.
    if !src.is_thing() {
        return Err("a note or a boundary refers to nothing — a reference is made by a thing with a kind");
    }
    if !dst.is_thing() {
        return Err("a reference is to a thing with a kind — not to a note, or to the box around things");
    }
    if src.layer() == dst.layer() {
        return Err("that is on the same layer — two things on one layer are joined by a line; a reference is what crosses layers");
    }
    // The kinds that refer to nothing, whatever is beneath them.
    match src {
        Entity => return Err("an entity refers to nothing — the data layer is the lowest of the five; the database or storage that stores an entity refers to it"),
        Node | Gateway | DataConnection | External => return Err("only what keeps data refers to it — a database or a storage service stores entities; a node, a gateway, a data connection and an external network store nothing"),
        Repository => return Err("a repository refers to nothing — it keeps source, not entities; the ontology application kept in it refers to it"),
        Policy => return Err("a policy refers to nothing — it is a rule on the box it is drawn in; draw it inside the organization, the account, the workspace or the project it governs"),
        ManagedService => return Err("a managed service refers to nothing — it stores no entity of the model; the application that uses it refers to it"),
        Interface | ActionType | SharedProperty | ValueType => return Err("on the ontology layer it is the object type that refers — to the database or storage that embodies it, or the transform that constructs it; a function refers to the node it runs on"),
        Artifact => return Err("an artifact refers to nothing — it is a built thing, kept until it is deployed; the software packaged as it and the work that delivers it refer to it"),
        Topic => return Err("a topic refers to nothing — it is where messages wait; the services that publish and subscribe to it apply the ontology"),
        ExternalSystem => return Err("an external system refers to nothing — what it runs on is not part of the model; the task or process that uses it refers to it"),
        Event | Decision => return Err("an event or a decision refers to nothing — the task that handles it refers to the software that realizes it"),
        Stakeholder | Value => return Err("a stakeholder or a value refers to nothing — draw a values line from the stakeholder to the value it holds; the work and the software are joined by the task that realizes it"),
        _ => {}
    }
    // Down, to any layer beneath — never up.
    // The reason says what the thing does refer to, which is the way to turn.
    const SOFTWARE: &str = "software refers to what it applies, on the ontology layer directly beneath, and to the node it runs on — what it has to do with the data is derived from that";
    const APPLICATION: &str = "an ontology application has no direct access to data — refer to the database, the storage or the dataset that keeps it, on the infrastructure layer, or to the object type it applies; what it reads and writes is derived from that";
    // What is an ontology application's, asked for by other software.
    const OF_AN_APPLICATION: &str = "a repository is referred to by an ontology application or a platform application, as a whole — draw the application around this and refer from it; software on its own runs on a node and is packaged as an artifact";
    const SCREEN: &str = "a screen refers to the object types, action types and functions it applies, on the ontology layer directly beneath — it is not deployed on its own, so the micro UI or the application it is part of refers to the infrastructure";
    const PLATFORM: &str = "a platform application refers to the infrastructure layer only — the node it runs on, the repository it is kept in, the database or dataset it uses; the ontology is applied by the ontology applications drawn inside it";
    if !src.layer().is_above(dst.layer()) {
        return Err(match src {
            Function => "a function refers to the node it runs on — the object type refers to the database or storage that embodies it",
            ObjectType => "an object type refers to the database or storage that embodies it or the transform that constructs it, on the infrastructure layer directly beneath — the entity that backs it is derived from that",
            Service | Microservice | Monolith | Serverless | Api | MicroUi => SOFTWARE,
            Screen => SCREEN,
            OntologyApplication => APPLICATION,
            PlatformApplication => PLATFORM,
            _ => "a database or a storage service refers to the entities it stores, and a transform to the ones it outputs, on the data layer directly beneath — and to nothing above it",
        });
    }
    // The pairs that may be said, each with its verb. Everything else is refused.
    match (src, dst) {
        (Database | Storage | Dataset, Entity) => Ok("stores"),
        // Foundry's word: a transform has outputs, and each is a dataset.
        (Transform, Entity) => Ok("outputs"),
        (ObjectType, Database | Storage | Dataset) => Ok("is embodied by"),
        // The transform constructs the object type; said from the object type, which refers.
        (ObjectType, Transform) => Ok("is constructed by"),
        (ObjectType, Entity) => Err("an object type refers to the database or storage that embodies it or the transform that constructs it, on the infrastructure layer directly beneath — the entity that backs it is derived from that"),
        (ObjectType, _) => Err("an object type is embodied by what keeps it — a database or a storage service — or constructed by a transform; not by a node, a gateway or a network"),
        (Function, Node) => Ok("runs on"),
        (Function, _) => Err("a function refers to the node it runs on — the object type refers to the database or storage that embodies it"),
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, ObjectType | ActionType | Function) => Ok("applies"),
        // Where it is deployed: said straight to the infrastructure.
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, Node) => Ok("runs on"),
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, Gateway) => Ok("sits behind"),
        // And what it is shipped as: the artifact that a deploys line takes to that node.
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, Artifact) => Ok("is packaged as"),
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, Repository) => Err(OF_AN_APPLICATION),
        // An application, taken whole, refers to anything on the two layers it is built
        // from — the ontology and the infrastructure — and to nothing on the data layer:
        // only the infrastructure has the data, and an application reaches it through
        // what keeps it. Each pair still has its verb, by what the lower thing is: it
        // applies the ontology; it runs on what hosts it, sits behind a gateway, is kept in
        // a repository, is packaged as an artifact; and it uses the rest. That last is the
        // one pair that may be both said and derived — an application that applies an
        // object type uses the database that embodies it, and may say so outright too. The
        // two cannot disagree, since the verb is the same, and the planes list it once
        // (`planes::compose`).
        (OntologyApplication, ObjectType | Interface | ActionType | Function | SharedProperty | ValueType) => Ok("applies"),
        // The platform it runs on is on its own layer, and is said by position: the
        // application is drawn inside it (`holds`).
        //
        // A platform application says the same of the infrastructure, and of nothing
        // else: what applies the ontology is the application built on it.
        (OntologyApplication | PlatformApplication, Node) => Ok("runs on"),
        (OntologyApplication | PlatformApplication, Gateway) => Ok("sits behind"),
        (OntologyApplication | PlatformApplication, Repository) => Ok("is kept in"),
        (OntologyApplication | PlatformApplication, Artifact) => Ok("is packaged as"),
        (OntologyApplication | PlatformApplication, Database | Storage | Dataset | DataConnection | ManagedService | Transform | External) => Ok("uses"),
        (OntologyApplication | PlatformApplication, Policy) => Err("a policy governs the box it is drawn in, and an application by running on what is in that box — refer to the node it runs on"),
        (OntologyApplication, _) => Err(APPLICATION),
        (PlatformApplication, _) => Err(PLATFORM),
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, Database | Storage | Dataset | ManagedService | Transform | External) => Err("software runs on a node and sits behind a gateway — refer to those; the database or storage it uses is derived from the object types it applies"),
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, Entity) => Err(SOFTWARE),
        (Service | Microservice | Monolith | Serverless | Api | MicroUi, _) => Err("software applies the ontology's object types, action types and functions — an interface, a shared property or a value type is applied through the object type that has it"),
        // A screen shows the ontology and is where a task is done; where it is deployed is
        // said of what it is part of.
        (Screen, ObjectType | ActionType | Function) => Ok("applies"),
        (Screen, _) => Err(SCREEN),
        (Process | Task, Service | Microservice | Monolith | Serverless | MicroUi | Screen | Api | ExternalSystem | OntologyApplication) => Ok("realizes"),
        // Delivery is work: the process that builds and releases, and the task in it, say
        // what they make. Said straight to the infrastructure — nothing between could
        // bear it out, since the software an artifact carries is not what builds it.
        (Process | Task, Artifact) => Ok("delivers"),
        (Process | Task, Topic) => Err("work is realized by software that does something — a service, a micro UI, an API, an external system; a topic only holds messages"),
        (Process | Task, _) => Err("work refers to the software that realizes it, on the application layer directly beneath — what it has to do with anything further down is derived from that"),
        _ => unreachable!("every other kind was refused above"),
    }
}

/// Whether a thing of kind `inside` is in one box of kind `boundary` and no other — so that
/// two diagrams which draw it in two of them cannot both be right. A task is one role's, a
/// node is on one network, a network is provisioned in one account. A type group is the
/// exception: a type is filed in as many groups as want it — and a security group, which a
/// thing has as many of as are attached to it. A plain grouping says nothing, so it cannot
/// be contradicted. One box inside another of its kind is not two boxes — a task in a role
/// in a role is in both — and whoever asks this allows for that.
///
/// It is asked of the pair and not of the box alone, because one pair of an exclusive box
/// is not exclusive: a location in an account *is used by* it, and a cloud region is used
/// by every account that has anything there. Asked of the account alone, a workbench with
/// two accounts' diagrams was told that us-east-2 could be in only one of them.
pub fn holds_alone(boundary: ShapeKind, inside: ShapeKind) -> bool {
    // And a policy is set on as many boxes as it is attached to.
    let shared = matches!((boundary, inside), (Account | Organization | Workspace | Project, Location | Policy));
    boundary.is_composite() && !boundary.is_sketch() && !matches!(boundary, ObjectTypeGroup | SecurityGroup) && !shared
}

/// What a thing of kind `inside` says of a box of kind `boundary` it is drawn wholly inside,
/// read from the thing to the box — "a node *is on* a network", "a network *is provisioned
/// in* an account" — or why being drawn there says nothing true.
///
/// This is the third thing two kinds can have to do with each other, after a line
/// ([`allowed`]) and a reference ([`refers`]): where one is. It is said by position and by
/// nothing else — a box has no member list (`Document::members`), so there is nothing kept
/// that the picture could disagree with — and `Document::held` is the one place a diagram
/// is asked. Dragging a shape into a box is how it is said; dragging it out unsays it.
///
/// The verb comes from the two kinds, never from a label: a box called "AWS Account" that
/// is a network says *is part of*, because a network is what it is. That is why the
/// infrastructure layer has eight boxes where every other layer has one — a network, a
/// security group, a building, a place, and an account, an organization, a workspace and a project are
/// different things to be inside, and a thing is inside several of them at once. The
/// application layer has three for the same reason: a function in an ontology application
/// is part of something that is kept in a repository, an application in a platform
/// application runs on it, and one in a system is part of a name.
///
/// Like `allowed` and `refers` it is advisory: a shape drawn where the table refuses it
/// stays where it is and is listed with the reason.
pub fn holds(boundary: ShapeKind, inside: ShapeKind) -> Result<&'static str, &'static str> {
    const NOT_YOURS: &str = "a network that is not yours is drawn outside your own boxes — join it to what is inside them with a network link or a route";
    if !boundary.is_composite() {
        return Err("only a box around things has anything inside it — a schema, a network, a security group, a datacenter, a location, an account, an organization, a workspace, a project, a group, an ontology application, a platform application, a system or a role");
    }
    if boundary.is_sketch() || inside.is_sketch() {
        return Err("a plain grouping or a plain shape has no kind, so being inside says nothing — give both a kind from this layer");
    }
    if boundary.layer() != inside.layer() {
        return Err("layers do not connect: a box holds what is on its own layer — to say that this depends on something on another layer, refer to it instead (:refer)");
    }
    match (boundary, inside) {
        (Schema, Entity) => Ok("belongs to"),
        (Schema | Network | Datacenter | Location | Account | Organization | Workspace | Project | OntologyApplication | PlatformApplication | System | Role, k) if k == boundary => Ok("is part of"),
        (_, External) => Err(NOT_YOURS),
        // What a security group guards is what takes traffic. It is the one box of the
        // layer a thing is in several of, so two of them are drawn over each other and
        // neither is part of the other.
        // A policy is set on who owns: it governs the box it is drawn in.
        (Account | Organization | Workspace | Project, Policy) => Ok("governs"),
        (_, Policy) => Err("a policy is set on an organization, an account, a workspace or a project — draw it inside the one it governs; what guards the things on a network is a security group"),
        (SecurityGroup, Node | Database | Storage | Gateway | DataConnection | ManagedService) => Ok("is guarded by"),
        (SecurityGroup, SecurityGroup) => Err("a security group has no other inside it — draw the two side by side, or over each other where a thing is in both"),
        (SecurityGroup, Network) => Err("a security group is defined in a network, not around one — draw the security group inside the network, or partly over each network it spans"),
        (SecurityGroup, _) => Err("a security group guards what takes traffic — a node, a database, a storage, a gateway or a data connection; draw this outside it"),
        (Network, SecurityGroup) => Ok("is defined in"),
        (Network, Node | Database | Storage | Repository | Gateway | DataConnection | ManagedService) => Ok("is on"),
        (Network, Artifact) => Err("an artifact is not on the network — it is a built thing, kept in a project or an account; draw it inside that, and outside the network"),
        (Network, Dataset) => Err("a dataset is not on the network — it is data, kept in a project or an account; draw it inside that, and outside the network"),
        (Network, Transform) => Err("a transform is not on the network — it is code that runs when its inputs change; draw it inside the location or the account, and outside the network"),
        (Network, _) => Err("a network is in a datacenter, a location and an account, not around one — draw the network inside it, or partly over it where it spans it"),
        (Datacenter, Location) => Err("a datacenter stands in a location, not around one — draw the datacenter inside the location"),
        (Datacenter | Location, Account) => Err("an account is not in one place — draw the location inside the account, or the account partly over each location it spans"),
        (Datacenter | Location, Organization | Workspace | Project) => Err("an organization, a workspace or a project is not in one place — draw the location inside it, or it partly over each location it spans"),
        // Who owns what, and who is given access to it: an account, an organization, a
        // workspace and a project nest. Which is the outermost is the platform's to say
        // — Foundry's enrollment is an account with its organizations in it, an AWS
        // organization has its accounts in it — so an account and an organization hold
        // each other. A workspace is under either, and a project under any of the three.
        (Account, Organization) | (Organization, Account) => Ok("is part of"),
        (Account | Organization, Workspace) => Ok("is part of"),
        (Account | Organization | Workspace, Project) => Ok("is part of"),
        (Workspace, Account | Organization) => Err("a workspace is under an organization or an account, not around one — draw the workspace inside it"),
        (Project, Account | Organization | Workspace) => Err("a project is the innermost of the four — draw it inside the workspace, the organization or the account it belongs to"),
        (Organization | Workspace | Project, Datacenter) => Err("a datacenter is a building, not something that is provisioned — draw it inside its location, outside the organization, the workspace and the project"),
        (Organization | Workspace | Project, Location) => Ok("is used by"),
        (Organization | Workspace | Project, _) => Ok("is provisioned in"),
        (Datacenter, _) => Ok("is hosted in"),
        (Location, _) => Ok("is located in"),
        (Account, Datacenter) => Err("a datacenter is a building, not something a provider provisions — draw it inside its location, outside the account"),
        (Account, Location) => Ok("is used by"),
        (Account, _) => Ok("is provisioned in"),
        (ObjectTypeGroup, ObjectTypeGroup) => Err("a type group holds types, not other groups — draw the two groups side by side"),
        (ObjectTypeGroup, _) => Ok("is grouped in"),
        // Where an application runs: on the platform it is drawn inside. Said by position,
        // since the two are on one layer and a reference only crosses layers.
        (PlatformApplication, System) => Err("a system is a boundary around applications and platforms, not something hosted on one — draw the platform inside the system"),
        (PlatformApplication, ExternalSystem) => Err("an external system is not yours and does not run on your platform — draw it outside the platform and join the function that calls it by a request"),
        (PlatformApplication, _) => Ok("runs on"),
        (OntologyApplication, PlatformApplication) => Err("a platform application hosts applications, it is not part of one — draw the application inside the platform"),
        (OntologyApplication, System) => Err("a system is a boundary around applications, not a part of one — draw the application inside the system"),
        (OntologyApplication, ExternalSystem) => Err("an external system is not yours and is no part of your application — draw it outside the application and join the function that calls it by a request"),
        // The application as a grouping: its functions, its routes and the rest of it.
        (OntologyApplication, _) => Ok("is part of"),
        (System, _) => Ok("is part of"),
        (Role, _) => Ok("is done by"),
        _ => unreachable!("every box of the five layers is named above, and the plain grouping was refused"),
    }
}

/// Whether a box of this kind, on a summary, stands for what the model draws in it — or
/// why it does not.
///
/// A summary is the high-level diagram of a model: a system drawn there is every service,
/// API and topic the layers draw in it, and a line from any of them is drawn from the
/// system (`summary::Model::lines`). That is true of a box that is a name for its
/// contents or the owner of them, and this is the one place it is decided which those
/// are. It says nothing new of any two kinds: the lines drawn from the box are the
/// model's own, with the verbs [`allowed`], [`refers`] and [`derived`] give of the two
/// things they join, so this is no fourth thing two kinds can have to do with each other
/// — it is which shape a thing is drawn as, where the thing itself is left off.
///
/// A new box is a new row here: stands for its contents, or the reason it does not.
pub fn sums_up(kind: ShapeKind) -> Result<(), &'static str> {
    match kind {
        Schema | ObjectTypeGroup | System | OntologyApplication | PlatformApplication | Datacenter | Location | Account | Organization | Workspace | Project => Ok(()),
        Network => Err("a network is what its nodes are joined by, not a name for them — place the account, the location or the datacenter the network is in, or the nodes themselves"),
        SecurityGroup => Err("a security group guards what is in it and a thing is in several — place the account or the location it is defined in, or the things it guards"),
        Role => Err("a role is who does the work, not the work — place the process or its tasks, and the summary draws what they realize"),
        Grouping => Err("a plain grouping has no kind and the model draws nothing in it — place a system, a schema, an account or another box of a layer"),
        _ => Err("only a box stands for what is drawn in it — this is a thing, and on a summary it stands for itself"),
    }
}

/// Whether a thing of kind `inside` says what [`holds`] says only of the nearest such box
/// it is drawn in, and nothing of the boxes around that one. A node in a project in an
/// account is provisioned in both; a policy drawn in a project in an account is set on
/// the project — it governs what is in the project, not the account the project is in.
pub fn holds_nearest(boundary: ShapeKind, inside: ShapeKind) -> bool {
    matches!((boundary, inside), (Account | Organization | Workspace | Project, Policy))
}

/// What a box of kind `over` says of a box of kind `under` it is drawn partly over: that it
/// *spans* it — a network that reaches two regions, an account used in two. Only a pair
/// named here says anything; two boxes that merely overlap say nothing and are not marked,
/// since a diagram is full of boxes that touch.
///
/// A part does not span what its whole does: a subnet of a network that spans two locations
/// is in one of them. So this is never worked out through `is part of` — a thing spans what
/// it is drawn over.
pub fn spans(over: ShapeKind, under: ShapeKind) -> Option<&'static str> {
    match (over, under) {
        (Network, Datacenter | Location | Account | Organization | Workspace | Project) | (Account | Organization | Workspace | Project, Location) | (SecurityGroup, Network) => Some("spans"),
        _ => None,
    }
}

/// A reference's verb, read from the other end: a database *stores* an entity, so the entity
/// *is stored in* the database. Nothing is kept for this — a reference lives on the thing
/// that makes it, and the thing it points at is asked "what refers to you?" — so the two
/// readings cannot disagree. A test holds that every verb [`refers`] can say, and every one
/// [`derived`] can, has one.
pub fn read_back(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "stores" => "is stored in",
        "outputs" => "is output by",
        "is embodied by" => "embodies",
        "is constructed by" => "constructs",
        "applies" => "is applied by",
        "realizes" => "is realized by",
        "runs on" => "runs",
        "sits behind" => "is in front of",
        "is packaged as" => "packages",
        "is kept in" => "keeps",
        "delivers" => "is delivered by",
        // What is derived reads back too.
        "is backed by" => "backs",
        "uses" => "is used by",
        "reads and writes" => "is read and written by",
        "concerns" => "is the concern of",
        "is supported by" => "supports",
        _ => return None,
    })
}

/// What two references in a row say together, of their two ends — the thing that makes the
/// first, and the thing the second leads to, two layers down:
///
/// - an object type is embodied by a database that stores an entity, or constructed by a
///   transform that outputs one: the object type **is backed by** the entity;
/// - software applies an object type that a database embodies: the software **uses** the
///   database;
/// - work realizes software that applies an object type: the work **concerns** the object type;
/// - work realizes software that runs on a node or sits behind a gateway, or that uses a
///   database, a storage or a dataset: the work **is supported by** that infrastructure — a
///   business is supported by its infrastructure;
/// - work concerns an object type that is backed by an entity: the work **concerns** the
///   entity.
///
/// And once more, of what is derived and the reference after it: software that uses a
/// database which stores an entity **reads and writes** the entity. It is never kept, and
/// none of these is a pair [`refers`] names, so nothing could say otherwise than the chain
/// does. Where software is deployed — it runs on a node, sits behind a gateway — is said,
/// since nothing above the infrastructure could bear it out; what it supports follows.
pub fn derived(first: &str, second: &str) -> Option<&'static str> {
    match (first, second) {
        ("is embodied by", "stores") | ("is constructed by", "outputs") => Some("is backed by"),
        // Through a transform there is no database to use: the software reaches the data
        // by the object type that is backed by it.
        ("applies", "is backed by") => Some("reads and writes"),
        ("applies", "is embodied by") => Some("uses"),
        ("realizes", "applies") => Some("concerns"),
        // The business, seen from the infrastructure: the work is done by software, and the
        // software is deployed there.
        ("realizes", "runs on" | "sits behind") => Some("is supported by"),
        // And by what that software uses: a database, a storage, a dataset is infrastructure
        // as a node is, so the work is supported by it — one verb for the infrastructure
        // under the business, whatever kind it is. A high-level frame draws a process to the
        // database it depends on with the services between left off.
        ("realizes", "uses") => Some("is supported by"),
        // What the work concerns, down to the data: the object type is backed by the
        // entity, so the work concerns the entity too. Through the object type and nothing
        // else — the other chains to an entity (by the software's `reads and writes`, by the
        // database's `stores`) would be a second road to the same pair, and a test holds
        // that every road between two kinds comes to one verb; leaving them out keeps one.
        ("concerns", "is backed by") => Some("concerns"),
        ("uses", "stores") => Some("reads and writes"),
        _ => None,
    }
}

/// What a line across layers says: the verb, read from its tail to its head, and whether it
/// was said outright or follows from references in a row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Said {
    pub verb: &'static str,
    /// Worked out from a chain of references between the two kinds, by way of kinds that
    /// need not be drawn.
    pub derived: bool,
}

/// What a thing of kind `src` says of one of kind `dst` on another layer, read from `src`
/// to `dst` — the question a frame asks of a line drawn across layers, in either direction.
///
/// Downward it is the reference [`refers`] names, or else what [`derived`] makes of
/// references in a row between kinds: a service *uses* a database because there is a kind
/// between them — an object type — that the one applies and the other embodies. Upward it
/// is the same read back ([`read_back`]): the database *is used by* the service. Nothing
/// here is a table of its own: it is `refers` and `derived`, asked of kinds where the
/// planes ask them of things, so a frame cannot say what the five layers could not.
///
/// The chain is between kinds, and the thing in the middle need not be on the frame: that
/// is what a frame is for. `Err` is the reason `refers` gives, said of the upper of the two.
pub fn says(src: ShapeKind, dst: ShapeKind) -> Result<Said, &'static str> {
    let upward = dst.layer().is_above(src.layer());
    let (upper, lower) = if upward { (dst, src) } else { (src, dst) };
    let Some((verb, derived)) = said_down(upper, lower) else {
        // The reason is about the thing that would refer: the upper one.
        return Err(refers(upper, lower).err().unwrap_or("nothing is said of these two — a reference goes from a thing to one on a layer beneath it"));
    };
    match upward {
        false => Ok(Said { verb, derived }),
        true => read_back(verb).map(|verb| Said { verb, derived }).ok_or("that reads one way only — draw the line from the upper thing to the lower"),
    }
}

/// [`says`], downward: the reference, or the first chain that derives something. A chain
/// goes down a layer at every step, so this ends at the ground.
fn said_down(upper: ShapeKind, lower: ShapeKind) -> Option<(&'static str, bool)> {
    if let Ok(verb) = refers(upper, lower) {
        return Some((verb, false));
    }
    if upper.is_sketch() || lower.is_sketch() || !upper.layer().is_above(lower.layer()) {
        return None;
    }
    ShapeKind::ALL
        .into_iter()
        .filter(|m| m.is_thing() && upper.layer().is_above(m.layer()) && m.layer().is_above(lower.layer()))
        .find_map(|m| Some((derived(said_down(upper, m)?.0, said_down(m, lower)?.0)?, true)))
}

/// Why a kind refers to nothing at all, if it does not: the infrastructure, which is what
/// the rest stands on; an external system, an event, a decision. Asked of the same table —
/// it is the reason [`refers`] gives when no kind on any layer is one this may refer to —
/// so the reference picker can say it once instead of beside every row.
pub fn refers_to_nothing(src: ShapeKind) -> Option<&'static str> {
    if ShapeKind::ALL.iter().any(|d| refers(src, *d).is_ok()) {
        return None;
    }
    // Any thing with a kind on another layer will do: the answer is about `src`.
    ShapeKind::ALL.iter().filter(|d| d.is_thing() && d.layer() != src.layer()).find_map(|d| refers(src, *d).err())
}

/// The kinds a relation may take from `src` to `dst`, best first.
///
/// "Best" is the picker order in [`RelationKind::ALL`], which puts the specific relations
/// before the plain link: the link is always allowed and always last, so the default offered
/// is the most meaningful line the rules permit.
#[cfg(test)]
pub fn allowed_kinds(src: ShapeKind, dst: ShapeKind) -> Vec<RelationKind> {
    RelationKind::ALL
        .into_iter()
        .filter(|r| allowed(*r, src, dst).is_ok())
        .collect()
}

// ─── views ──────────────────────────────────────────────────────────────────

/// What a diagram is looking at — which decides what the palette offers.
///
/// There are four kinds of diagram. A *freeform* one is a whiteboard: plain shapes, plain
/// links, nothing refused. An *architecture* one is a layer of the five-layer model, and its
/// view says which: the palette then offers that layer's handful of kinds and the picker that
/// layer's lines — a menu of possibilities rather than of choices. A *frame* is a picture
/// of some of a model on one diagram: things of any of the five layers side by side, each
/// layer's own lines between two things of that layer, and between two layers what on the
/// layers is a reference, drawn as a line ([`RelationKind::Refers`], and
/// [`RelationKind::Derived`] for what follows from references in a row). It is the planes
/// with a hand on them: chosen and arranged, where the planes are everything, composed.
/// A *summary* is the high-level diagram of a model: things of any layer chosen and
/// arranged as on a frame, with a box standing for everything the model draws in it
/// ([`sums_up`]) and no line of its own — every line the model has among what is placed
/// is worked out each time it is drawn (`summary::lines`), and none is kept.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// Plain shapes only — a whiteboard, the way a general-purpose diagram tool works. The
    /// other kind of diagram entirely: nothing here has a layer, so the rules have nothing to
    /// say and never do.
    Freeform,
    /// The default, because the architecture is what the tool is for and the data layer is
    /// the first of the five.
    #[default]
    Data,
    Infrastructure,
    Ontology,
    Application,
    Business,
    /// Some of a model on one diagram, whatever layers its things are on. Last, so that the
    /// five keep their order and every file written before there were frames reads as it did.
    Frame,
    /// The high-level diagram of a model: its boxes and things, and the model's own lines
    /// among them. After the frame, for the reason the frame is after the five.
    Summary,
}

impl View {
    pub const ALL: [View; 8] = [
        View::Freeform,
        View::Data,
        View::Infrastructure,
        View::Ontology,
        View::Application,
        View::Business,
        View::Frame,
        View::Summary,
    ];

    /// The five views of an architecture diagram, in layer order.
    pub const FIVE: [View; 5] = [View::Data, View::Infrastructure, View::Ontology, View::Application, View::Business];

    /// The four kinds of tab, as a new one is offered them: architecture first, because it
    /// is what the tool is for and so what enter-enter makes; then the frame and the
    /// summary, which are drawn from one; freeform last, for the whiteboard beside them.
    /// Each is named by the view a fresh tab of that kind opens on.
    pub const KINDS: [View; 4] = [View::Data, View::Frame, View::Summary, View::Freeform];

    /// Which of the four kinds of tab a diagram with this view belongs to — and what the
    /// workbench marks a diagram's row with.
    pub fn kind(self) -> &'static str {
        match self {
            View::Freeform => "freeform",
            View::Frame => "frame",
            View::Summary => "summary",
            _ => "architecture",
        }
    }

    /// What that kind of tab is, in a line — what the new-tab question says beside it.
    pub fn kind_tagline(self) -> &'static str {
        match self {
            View::Freeform => "simple freeform diagramming",
            View::Frame => "re-present the architecture facts",
            View::Summary => "the model at a high level",
            _ => "an architecture model in five dimensions",
        }
    }

    pub fn name(self) -> &'static str {
        match (self, self.layer()) {
            (_, Some(l)) => l.name(),
            (View::Frame, None) => "frame",
            (View::Summary, None) => "summary",
            (_, None) => "freeform",
        }
    }

    pub fn parse(s: &str) -> Option<View> {
        let want = s.trim().to_ascii_lowercase();
        if want.is_empty() {
            return None;
        }
        View::ALL.into_iter().find(|v| v.name() == want).or_else(|| {
            let mut hits = View::ALL.into_iter().filter(|v| v.name().starts_with(&want));
            let first = hits.next()?;
            hits.next().map_or(Some(first), |_| None)
        })
    }

    pub fn tagline(self) -> &'static str {
        match (self, self.layer()) {
            (_, Some(l)) => l.tagline(),
            (View::Frame, None) => "shapes of any layer on one diagram — a reference is a line here, and so is what is derived",
            (View::Summary, None) => "shapes of any layer — a box stands for what the model draws in it; the lines are the model's",
            (_, None) => "plain shapes, like a whiteboard — no ontology, nothing refused",
        }
    }

    /// The layer this view looks at; none for a freeform diagram, and none for a frame or
    /// a summary, which look at all five.
    pub fn layer(self) -> Option<Layer> {
        match self {
            View::Freeform | View::Frame | View::Summary => None,
            View::Data => Some(Layer::Data),
            View::Infrastructure => Some(Layer::Infrastructure),
            View::Ontology => Some(Layer::Ontology),
            View::Application => Some(Layer::Application),
            View::Business => Some(Layer::Business),
        }
    }

    /// The view of a layer of the architecture. The plain shapes have no view of their own
    /// among the five: they are what a freeform diagram is.
    pub fn of(layer: Layer) -> View {
        match layer {
            Layer::Data => View::Data,
            Layer::Infrastructure => View::Infrastructure,
            Layer::Ontology => View::Ontology,
            Layer::Application => View::Application,
            Layer::Business => View::Business,
            Layer::Sketch => View::Freeform,
        }
    }

    /// Whether this is one of the five layers of an architecture tab. A frame is not: it
    /// draws the architecture's kinds, and is a diagram of its own.
    pub fn is_architecture(self) -> bool {
        self.layer().is_some()
    }

    /// Whether this is a frame.
    pub fn is_frame(self) -> bool {
        self == View::Frame
    }

    /// Whether this is a summary.
    pub fn is_summary(self) -> bool {
        self == View::Summary
    }

    /// Whether this draws things of any of the five layers on one diagram: a frame and a
    /// summary. What the two have in common follows from it — the shapes are copies of
    /// the model's and carry no references, the tab has one diagram and no layers, and
    /// nothing drawn here is the model's to read. What they differ in is their lines: a
    /// frame's are drawn and kept ([`View::is_frame`]), a summary's worked out
    /// ([`View::is_summary`]). Ask this where the question is the first, and one of
    /// those two where it is the second.
    pub fn crosses_layers(self) -> bool {
        matches!(self, View::Frame | View::Summary)
    }

    /// The layers this view is about: its own. (A note is offered on every layer, but that
    /// is a fact about notes — see [`View::shows`] — not about the view.)
    pub fn layers(self) -> &'static [Layer] {
        match self {
            View::Freeform => &[Layer::Sketch],
            View::Data => &[Layer::Data],
            View::Infrastructure => &[Layer::Infrastructure],
            View::Ontology => &[Layer::Ontology],
            View::Application => &[Layer::Application],
            View::Business => &[Layer::Business],
            View::Frame | View::Summary => &Layer::FIVE,
        }
    }

    /// Whether the palette offers this kind here: the layer's own kinds, and — on a layer of
    /// the architecture — the two annotations, because a note is never out of place. The
    /// rest of the plain shapes are deliberately not offered there: the palette is limited so
    /// that what is drawn is a model.
    ///
    /// A frame is offered every kind of the five layers, and the plain box to draw around
    /// things of more than one of them — no layer's boundary is the name for that. A
    /// summary is offered the kinds and the annotations and no plain box: nothing is in
    /// anything there.
    pub fn shows(self, k: ShapeKind) -> bool {
        match (self, self.layer()) {
            (_, Some(l)) => k.layer() == l || k.is_annotation(),
            (View::Frame, None) => !k.is_sketch() || k.is_annotation() || k == Grouping,
            (View::Summary, None) => !k.is_sketch() || k.is_annotation(),
            (_, None) => k.is_sketch(),
        }
    }

    /// Whether the picker offers this line here: the layer's own lines, and the plain link,
    /// which belongs to no layer and so to all of them. The other layers' lines are not
    /// merely refused, they are not on the menu — on the data layer nobody is choosing
    /// between a relationship and a firewall rule.
    ///
    /// A frame's two lines are offered in a frame and nowhere else: on a layer there are
    /// never two layers' things to draw one between. A summary is offered none, the
    /// plain link included: its lines are the model's, and none is drawn there.
    pub fn offers(self, r: RelationKind) -> bool {
        match (self, r.family()) {
            (View::Summary, _) => false,
            (View::Frame, _) | (_, Family::Other) => true,
            (_, Family::Crossing) => false,
            _ => r.layer() == self.layer(),
        }
    }

    /// Whether the picker offers this line between two things of these kinds. On a layer it
    /// is [`View::offers`], whatever the two are. A frame has every layer's lines, and a
    /// list of all of them with most refused for one reason teaches nothing — so between
    /// two things of one layer it is that layer's lines, between two layers the two that
    /// cross, and the plain link either way.
    pub fn offers_between(self, r: RelationKind, src: ShapeKind, dst: ShapeKind) -> bool {
        if !self.is_frame() {
            return self.offers(r);
        }
        match r.family() {
            Family::Other => true,
            Family::Crossing => src.layer() != dst.layer(),
            _ => src.layer() == dst.layer() && r.layer() == Some(src.layer()),
        }
    }

    /// The box-around-things of this view: what wrapping a selection makes. Every layer's
    /// boundary has a name of its own, because there a boundary says what kind it is.
    pub fn grouping(self) -> ShapeKind {
        match self {
            View::Freeform | View::Frame | View::Summary => Grouping,
            View::Data => Schema,
            View::Infrastructure => Network,
            View::Ontology => ObjectTypeGroup,
            View::Application => System,
            View::Business => Role,
        }
    }

    /// The badge the header wears: which of the two kinds of diagram this is, and — for the
    /// architecture kind — which layer it is looking at.
    pub fn badge(self) -> String {
        match self.layer() {
            None => self.kind().into(),
            Some(l) => format!("architecture · {}", l.name()),
        }
    }
}

// ─── one thing, drawn as two kinds ──────────────────────────────────────────

/// A thing drawn as one kind that is a thing of another kind the workbench already has:
/// the two kinds, and what the two shapes have in common that says they are one.
///
/// The rest of the grammar judges a diagram by itself. This is the one rule that needs
/// the workbench: whether a shape is drawn as the right kind depends on what the other
/// diagrams hold. It is declared here, with the kinds and the facts it reads, so that
/// the spec an LLM is given (`emit::spec`, under `same`) and what the app marks
/// (`registry::Registry::own_api`, which reads this and matches nothing of its own) are
/// one statement. A new pair is a new row.
pub struct Same {
    /// The kind it is drawn as.
    pub drawn: ShapeKind,
    /// The kind it is.
    pub is: ShapeKind,
    /// The fact both kinds carry that is compared: where the thing is reached.
    pub at: &'static str,
    /// The line whose ends on each are compared, and the fact of that line that is:
    /// what is asked of the thing.
    pub asked_by: RelationKind,
    pub route: &'static str,
    /// How the two are matched, for whoever draws: what to compare, and how exactly.
    pub when: &'static str,
    /// What is said of a shape that is one, and what to do — the reason `:lint`, the
    /// problems list and `--check` give.
    pub says: &'static str,
}

/// Every such pair. Microservices reach each other at an address, so one service's
/// diagram draws another's API as what its code sees — software at a URL that is not
/// its own.
pub static SAME: &[Same] = &[Same {
    drawn: ShapeKind::ExternalSystem,
    is: ShapeKind::Api,
    at: "base url",
    asked_by: RelationKind::Request,
    route: "path",
    when: "the base url of the external system is the base url of an API the workbench has, or one of the two is under the other (https://orders.example.internal/v1 with the path /orders is https://orders.example.internal with /v1/orders), and every path requested of the external system is a path requested of that API in some diagram of the workbench. A parameter is compared by its place and not its name: /orders/{id} is /orders/{orderId}. With no path requested, the two base urls are the same. The names are not compared.",
    says: "this external system has the base url of an API the workbench has, and every route requested of it is a route of that API — a system of your own is drawn as what it is: take the API (c, :convert), which keeps the requests, or change the base url if it is another system",
}];

/// The rule for a kind a thing is drawn as, if there is one.
pub fn same(drawn: ShapeKind) -> Option<&'static Same> {
    SAME.iter().find(|s| s.drawn == drawn)
}

// ─── the rules, in words ────────────────────────────────────────────────────

/// What a model — or a person — has to know before drawing, that no table of kinds can say.
///
/// Each one is a lesson: the way a diagram goes wrong while looking right. They are emitted
/// with the ontology and printed in the manual, and phrased as the symptom you would see,
/// because the reader meets the symptom before the principle.
pub static RULES: &[&str] = &[
    "EVERY BOX IS A KIND. A rectangle labelled \"CRM\" is a plain shape; a service labelled \"CRM\" \
     has a kind, and the kind decides which lines it can take. Pick the kind before the \
     label.",
    "FIVE LAYERS, FIVE QUESTIONS. Data: what is stored. Infrastructure: what it runs on. \
     Ontology: what it means. Application: what the software does. Business: what the \
     organisation does. A box belongs to the layer whose question it answers: a server goes \
     on the infrastructure layer and a business process on the business layer.",
    "LAYERS DO NOT CONNECT. A line joins two things on one layer, in that layer's own terms: \
     a relationship has a cardinality, a network link a bandwidth, a request a protocol. A \
     service and an entity are on two layers, so no line joins them. \
     What a thing on one layer has to do with a thing on another is a REFERENCE: the service \
     refers to the entities it reads, the entity refers to the database it is stored in.",
    "TWO THINGS RELATE; BOTH REFER. Two entities are joined by a relationship, and both refer \
     to the one database they live in. Two services call each other, and both refer to the \
     node they run on. References answer the questions that cross layers: what breaks if \
     this database goes, which processes depend on this service.",
    "AN ENTITY IS ITS ATTRIBUTES. On the data layer the box is the table: a primary key, and \
     typed attributes. A relationship's ends are its cardinality — a bar for one, a crow's \
     foot for many. If the child's key contains the parent's, the relationship is identifying \
     and solid; otherwise it is non-identifying and dashed. Give every entity a \
     primary key.",
    "YOUR OWN SERVICE IS NOT AN EXTERNAL SYSTEM. One service calls another at an address, and \
     from where it stands the other is software at a URL. Drawn so, the workbench has two \
     shapes for one thing and the call joins nothing. Before drawing an external system, \
     look for an API the workbench has at that base url with those routes: if there is \
     one, draw that API — its kind, its name, its base url — and request it, each \
     request's path the route. Draw an external system only for software nobody in the \
     workbench runs. Give every API its base url, so that a caller can find it.",
    "A LINK CAN CARRY; A ROUTE MAY. On the infrastructure layer a network link says two things \
     are joined and how much can pass — give it a bandwidth, or its medium where it is a \
     peering or an attachment with no bandwidth of its own. A route says which traffic is \
     allowed, in which direction, on which port. A diagram with links and no routes shows a \
     network with no rules; one with routes and no links shows rules with no network.",
    "A COPY IS REPLICATED; A RULE WITH NO CALLER IS A FACT. A read replica or a standby is \
     a database of its own, joined to its source by a replicates line from the source to \
     the copy, with its mode and its role; a copy that is not drawn is counted in the \
     source's replicas fact, and a backup is the backup fact. A security group's rule is a \
     route from the caller to the thing guarded, with its protocol, port and source. Where \
     the code admits a group or a range none of whose members it defines, there is no \
     caller to draw: say the rule in the guarding security group's admits fact. A rule \
     that refuses traffic is its denies fact: a route is traffic that may pass.",
    "IF THE CALLER WAITS, IT IS A REQUEST. On the application layer a request goes to \
     something that answers. If the caller does not wait, the message goes through a topic: \
     the sender publishes, the receivers subscribe, and neither knows the other. Where an \
     arrow from one service straight to another is labelled with an event name, draw the \
     topic between them.",
    "SEQUENCE IS THE PATH; A TRIGGER GETS YOU ONTO IT. On the business layer tasks follow one \
     another in sequence. An event is not a step: it triggers a process, and work that \
     raises one triggers it. If every arrow on the diagram is of one kind, check which are \
     sequence and which are triggers.",
    "A BOX AROUND THINGS IS A BOUNDARY, AND IT HAS A NAME. A schema, a network, a system, a \
     role's lane, an object type group: each layer has its own, and what is drawn inside it \
     belongs to it. It takes no lines — the things inside it do. Group what belongs together, \
     not what is the same kind.",
    "AN ONTOLOGY APPLICATION IS A BOX AND A THING. On the application layer it is a box around \
     the functions, routes and config that make it up: each is part of it. Taken whole it is \
     software built on a platform, and it refers to anything on the ontology and \
     infrastructure layers: it applies the ontology's types and functions, is kept in a \
     repository, and uses a database, a dataset or a data connection. It refers to nothing \
     on the data layer: only the infrastructure has the data. Refer from the application \
     for what is true of all of it, and from the function or the API inside it for what is \
     true of that part. A PLATFORM APPLICATION is a box too, on the same layer: draw the \
     ontology application inside the platform it runs on. The platform refers to the \
     infrastructure layer only — the node it runs on, the database it uses.",
    "WHERE A THING IS DRAWN SAYS WHERE IT IS. The infrastructure layer has eight boxes: a \
     network, a security group, a datacenter, a location, and the four that say whose a thing is and who is \
     given access to it — an account, an organization, a workspace and a project, each \
     drawn inside the one it belongs to. A shape drawn wholly inside one says \
     so by the two kinds — a network is provisioned in an account, is hosted in a \
     datacenter, is located in a location, a node is on a network and is guarded by a security group, a dataset is \
     provisioned in a project — and a network drawn \
     partly over two locations spans both. Nothing is \
     stored for it and no line is drawn for it: move the shape and the statement moves. \
     Give a box the kind of the thing it is; a network labelled as an account is a network. \
     A rule set on an organization, an account, a workspace or a project — a control \
     policy, a role assignment, a perimeter — is a policy drawn inside it, with its type; \
     one set on several is drawn in each, with one rid. What sends a box's logs somewhere — \
     a trail, a sink, a diagnostic setting — is a managed service drawn inside the box, \
     with a route to the store. Where neither is drawn, say it in the box's policies, \
     access and logs to facts.",
    "WHAT A THING IS LIKE IS A FACT, AND ONLY THAT. Each kind lists what it carries: a \
     database its engine, type and version, a node its instance type, a topic its retention. \
     Write each under the kind's own key, in the shape's facts, and leave out what the \
     source does not say. Where a fact has a list of choices, write one of them as the list \
     spells it — an engine named aurora-postgresql is postgresql — and where none fits, \
     write the source's own word. An entity's classification is one of the \
     levels in the workbench's data.classifications file, as that file spells it; where \
     the workbench has no such file it is public, internal, confidential or regulated — \
     regulated where a law or a contract says how it is handled, as personal data and \
     card numbers are. The criticality of an application, a system, a platform application, a \
     monolith or a service is one of the \
     tiers in the workbench's application.criticalities file; where the workbench has no \
     such file it is tier 1 where it is customer-facing, earns revenue or meets a \
     regulatory obligation, tier 2 where it supports a core internal function, and tier 3 \
     where it is supporting or internal tooling. Keep the type a thing is declared as in its resource fact. \
     Four things are written somewhere else. Where a thing is — its region, its network, its \
     account, its security group — is a box: draw the shape inside it. What traffic may \
     reach it is a route from what sends the traffic, with its protocol, its port and, for \
     an address range, its source; a rule of a security group is a route to or from a thing \
     inside the group. What the thing is called where it was defined — an ARN, a resource \
     ID, its address in the code that builds it — is its rid. The tags it was given are its \
     tags, a name and a value each. What depends on what is a line or a reference, in the \
     pairs this ontology names, and nothing else. A diagram is one case of the code: where \
     a thing is made only under a condition, write the condition in its when fact, and \
     where the code makes one for each of several — every account a stack set lands in, \
     each zone — draw one and write what it is repeated over in its for each fact. What \
     the code makes by running a program — a custom resource, a provisioner — is drawn \
     as the thing made, its rid the resource that makes it.",
    "A PLAIN SHAPE IS A PICTURE, AND THAT IS ALLOWED. A freeform diagram is a whiteboard — \
     box, circle, diamond, cylinder, cloud, text — for brainstorming before anything has a \
     kind. The rules do not apply to it: a cylinder labelled 'customers' is not a \
     Database or an Entity. On a layer of the architecture the only plain shapes offered are \
     a note and a caption.",
    "AN OBJECT TYPE IS ITS PROPERTIES. In an ontology the box is the schema: a primary key, a \
     title, and typed properties. A link type's ends are its cardinality — a bar for one, a \
     crow's foot for many — and the label on each end is the API name from that side. Give \
     every object type its properties and every link type its name.",
    "AN ACTION IS A NODE, NOT AN ARROW. An action type touches several object types at once \
     — creates one, modifies another, links a third — and has parameters of its own. Draw it \
     as its own shape and join it by its verbs; an arrow labelled 'update' between two object \
     types hides both the parameters and the other types it edits.",
    "A FRAME DRAWS WHAT THE LAYERS SAY. A frame holds shapes of several layers on one \
     diagram. Join two of them on different layers with a REFERENCE line where one may \
     refer to the other — the service applies the object type — or with a DERIVED line \
     where references in a row lead from one to the other through a kind left off the \
     frame — the service uses the database. The line is labelled with the verb. Between \
     two shapes of one layer, use that layer's own lines.",
    "A SUMMARY HOLDS SHAPES AND NO LINES. A summary is a tab of one diagram, of the view \
     summary, with shapes of any layer and an empty list of relations: its lines are read \
     from the layers each time it is drawn, and the app keeps how each is laid out under \
     laid. Put on it the boxes and things to be shown at \
     a high level, each by the name and kind the layers have; a box stands for what the \
     layers draw inside it. To show a line on a summary, draw the line or the reference \
     on the layers. For a proposal with no design yet, draw the coarse model on the \
     layers — a system with one service in it, the database it uses — in a file whose \
     experimental is true, and the summary over that.",
];

#[cfg(test)]
mod quick {
    use super::*;

    #[test]
    fn the_plain_link_is_always_allowed_and_therefore_always_last() {
        for a in ShapeKind::ALL {
            for b in ShapeKind::ALL {
                assert_eq!(allowed(Link, a, b), Ok(()));
                assert_eq!(*allowed_kinds(a, b).last().unwrap(), Link, "the plain link is last of all");
            }
        }
    }
}
