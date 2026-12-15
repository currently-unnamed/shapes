//! `:import <file.json>` — a Palantir Foundry ontology export, read into a resident [`Index`].
//!
//! Foundry's own ontology vocabulary is already this app's `Layer::Ontology` — object types,
//! interfaces, action types, functions, link types, all with the same words (see
//! `ontology::mod`'s doc comment). What an export adds is scale: a real ontology runs to
//! hundreds of object types and action types, and drawing all of it at once is not a diagram,
//! it is a tangle — one box for every object type and action a type group contains, on top
//! of one another. So this reader does not draw anything on its own: it
//! parses the export once into an `Index` and hands `App` a tree of individually pickable
//! resources (`:tree`, one `ModelNode::Resource` per object type and action, grouped by
//! Foundry's own type groups); picking one starts a fresh tab with just that element, and
//! from there `e` (expand) lists what it is really connected to — in the export, not on the
//! diagram yet — so a diagram only ever grows to be exactly the one someone asked for.
//!
//! Everything here is known by its RID — the id a resource has in Foundry — and so is every
//! shape drawn from it: `Element.rid`, saved with the shape. That is the one identity there
//! is. An export's own short ids (an object type's `id`, which its links and rules name it
//! by) are turned into RIDs as it is read and never leave this module; a name or an API name
//! is never matched on, since either can be changed in Foundry. It is what lets a second
//! export be an update of the first: [`Index::changes_since`] says what came, went and
//! changed, [`Defined::differences`] what a drawn shape lacks, [`Defined::apply`] brings it
//! up to date, and [`Index::gone`] is the reason `:lint` gives for a shape the export no
//! longer defines.
//!
//! One thing an export says is not about the ontology layer at all: the datasource an object
//! type is backed by. In the five-layer model that is what *embodies* the object type, one
//! layer down — a storage on the infrastructure layer — and what an object type has to do
//! with it is a reference, never a line (`ontology::refers`). So an [`Edge`] says how it
//! crosses ([`Via`]): as a line of some kind on the one layer, or as a reference to the layer
//! beneath. Nothing here decides whether either is allowed; the ontology does, when it is
//! drawn.
//!
//! The export's own JSON is far larger than anything worth modelling as a strict schema —
//! hundreds of fields this app has no use for, and no promise they stay put across a Foundry
//! release. So this reads `serde_json::Value` by hand, field by field, exactly as lenient
//! about a field that has moved or gone missing as `drawio_import`'s XML reader is about an
//! attribute the file never wrote: default it, skip it, never panic on it.
//!
//! An action's rule tells us how it touches an object type — `addObjectRule` creates one,
//! `modifyObjectRule` / `addOrModifyObjectRuleV2` modifies one, `deleteObjectRule` deletes
//! one, `functionRule` calls a function — but `modifyObjectRule` and `deleteObjectRule` name
//! their target by a *parameter id*, not an object type id, so it takes a second lookup
//! (that parameter's own object-reference type) to resolve. Separately, an action's own
//! `entities.affectedObjectTypes` is Foundry's own declared list of what it touches,
//! independent of how — used here as the honest fallback edge, `Modifies`, for whatever a
//! rule didn't let us classify more precisely (most often a bare `functionRule`, which
//! touches an object type through code this export does not show us the inside of).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::path::Path;

use serde_json::Value;

use crate::model::{BaseType, Document, Element, ElementId, Property, RelationId, Status, Visibility};
use crate::ontology::{End, RelationKind, ShapeKind};
use crate::tree::ModelNode;

#[derive(Debug)]
pub enum ImportError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Io(e) => write!(f, "could not read file: {e}"),
            ImportError::Json(e) => write!(f, "malformed JSON: {e}"),
            ImportError::Invalid(why) => write!(f, "invalid Foundry ontology export: {why}"),
        }
    }
}

pub fn import(path: &Path) -> Result<Index, ImportError> {
    let text = std::fs::read_to_string(path).map_err(ImportError::Io)?;
    from_json(&text)
}

// ─── the JSON, read leniently ──────────────────────────────────────────────

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn opt_s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

/// What a resource's `displayMetadata` says it is, in words — an object type's, an
/// interface's, an action's, a property's and a parameter's are all kept there.
fn described(v: &Value) -> Option<String> {
    opt_s(v.get("displayMetadata").unwrap_or(&Value::Null), "description").map(|d| d.trim().to_string()).filter(|d| !d.is_empty())
}

fn path_at(v: &Value, path: &[&str]) -> Value {
    path.iter().fold(v.clone(), |acc, k| acc.get(k).cloned().unwrap_or(Value::Null))
}

fn status(v: &Value) -> Status {
    match s(v, "type") {
        "experimental" => Status::Experimental,
        "deprecated" => Status::Deprecated,
        _ => Status::Active,
    }
}

fn visibility(v: &Value) -> Visibility {
    match v.get("visibility").and_then(Value::as_str).unwrap_or("") {
        "PROMINENT" => Visibility::Prominent,
        "HIDDEN" => Visibility::Hidden,
        _ => Visibility::Normal,
    }
}

/// A property's `baseType.type` — `SCREAMING_SNAKE`, and `ARRAY`'s real type is one level
/// deeper, in `subType`.
fn property_base_type(bt: &Value) -> (BaseType, bool) {
    match s(bt, "type") {
        "ARRAY" => (scalar_base_type(s(bt.get("subType").unwrap_or(&Value::Null), "type")), true),
        t => (scalar_base_type(t), false),
    }
}

fn scalar_base_type(t: &str) -> BaseType {
    match t {
        "STRING" => BaseType::String,
        "INTEGER" => BaseType::Integer,
        "SHORT" => BaseType::Short,
        "LONG" => BaseType::Long,
        "BYTE" => BaseType::Byte,
        "DOUBLE" => BaseType::Double,
        "FLOAT" => BaseType::Float,
        "DECIMAL" => BaseType::Decimal,
        "BOOLEAN" => BaseType::Boolean,
        "DATE" => BaseType::Date,
        "TIMESTAMP" => BaseType::Timestamp,
        "GEOPOINT" => BaseType::Geopoint,
        "GEOSHAPE" => BaseType::Geoshape,
        "VECTOR" => BaseType::Vector,
        "STRUCT" => BaseType::Struct,
        "ATTACHMENT" => BaseType::Attachment,
        "MEDIA_REFERENCE" => BaseType::MediaReference,
        "TIMESERIES" => BaseType::TimeSeries,
        "GEOTEMPORAL_SERIES" => BaseType::GeotemporalSeries,
        "MARKING" => BaseType::Marking,
        "CIPHER_TEXT" => BaseType::CipherText,
        "OBJECT_REFERENCE" => BaseType::ObjectReference,
        _ => BaseType::String,
    }
}

/// A parameter's `type.type` — `camelCase`, and a `*List` suffix is this app's `array: true`
/// on the singular type rather than a type of its own.
fn parameter_base_type(t: &str) -> (BaseType, bool) {
    match t {
        "string" => (BaseType::String, false),
        "stringList" => (BaseType::String, true),
        "integer" => (BaseType::Integer, false),
        "integerList" => (BaseType::Integer, true),
        "long" => (BaseType::Long, false),
        "longList" => (BaseType::Long, true),
        "double" => (BaseType::Double, false),
        "decimal" => (BaseType::Decimal, false),
        "boolean" => (BaseType::Boolean, false),
        "date" => (BaseType::Date, false),
        "timestamp" => (BaseType::Timestamp, false),
        "attachment" => (BaseType::Attachment, false),
        "mediaReference" => (BaseType::MediaReference, false),
        "objectReference" => (BaseType::ObjectReference, false),
        "objectReferenceList" => (BaseType::ObjectReference, true),
        "objectSetRid" => (BaseType::ObjectReference, true),
        _ => (BaseType::String, false),
    }
}

struct RawProperty {
    id: String,
    api_name: String,
    display_name: String,
    base_type: BaseType,
    array: bool,
    shared: bool,
    status: Status,
    description: Option<String>,
}

fn parse_property(v: &Value) -> RawProperty {
    let (base_type, array) = property_base_type(v.get("baseType").unwrap_or(&Value::Null));
    RawProperty {
        id: s(v, "id").to_string(),
        api_name: s(v, "apiName").to_string(),
        display_name: opt_s(v.get("displayMetadata").unwrap_or(&Value::Null), "displayName").unwrap_or_else(|| s(v, "apiName").to_string()),
        base_type,
        array,
        shared: v.get("sharedPropertyTypeRid").is_some_and(|r| !r.is_null()),
        status: status(v.get("status").unwrap_or(&Value::Null)),
        description: described(v),
    }
}

struct RawObjectType {
    /// What the export's links, rules and parameters name it by — its own, shorter id, good
    /// only inside the one export. Read once, to turn every such mention into the RID.
    id: String,
    /// What it is in Foundry, and what everything outside this module knows it by. An
    /// export that gives an object type no `rid` is taken at its `id`: the reader is as
    /// lenient about that as about any other field, and the id is then all the identity
    /// there is.
    rid: String,
    api_name: String,
    display_name: String,
    plural: Option<String>,
    description: Option<String>,
    aliases: Vec<String>,
    status: Status,
    visibility: Visibility,
    groups: Vec<String>,
    interfaces: Vec<String>,
    primary_keys: Vec<String>,
    title: Option<String>,
    properties: Vec<RawProperty>,
    datasources: Vec<String>,
}

fn parse_object_type(v: &Value) -> RawObjectType {
    let dm = v.get("displayMetadata").cloned().unwrap_or(Value::Null);
    RawObjectType {
        id: s(v, "id").to_string(),
        rid: opt_s(v, "rid").unwrap_or_else(|| s(v, "id").to_string()),
        api_name: s(v, "apiName").to_string(),
        display_name: opt_s(&dm, "displayName").unwrap_or_else(|| s(v, "apiName").to_string()),
        plural: opt_s(&dm, "pluralDisplayName"),
        description: described(v),
        aliases: arr(v, "aliases").iter().filter_map(Value::as_str).map(str::to_string).collect(),
        status: status(v.get("status").unwrap_or(&Value::Null)),
        visibility: visibility(&dm),
        groups: arr(v, "typeGroups").iter().filter_map(Value::as_str).map(str::to_string).collect(),
        interfaces: arr(v, "interfaces").iter().map(|i| s(i, "interfaceTypeRid").to_string()).filter(|s| !s.is_empty()).collect(),
        primary_keys: arr(v, "primaryKeys").iter().filter_map(Value::as_str).map(str::to_string).collect(),
        title: opt_s(v, "titlePropertyId"),
        properties: arr(v, "properties").iter().map(parse_property).collect(),
        datasources: arr(v, "datasources").iter().map(|d| s(d, "backingResourceRid").to_string()).filter(|s| !s.is_empty()).collect(),
    }
}

struct RawInterface {
    rid: String,
    api_name: String,
    display_name: String,
    description: Option<String>,
    status: Status,
    extends: Vec<String>,
    properties: Vec<RawProperty>,
}

fn parse_interface(v: &Value) -> RawInterface {
    let dm = v.get("displayMetadata").cloned().unwrap_or(Value::Null);
    RawInterface {
        rid: s(v, "rid").to_string(),
        api_name: s(v, "apiName").to_string(),
        display_name: opt_s(&dm, "displayName").unwrap_or_else(|| s(v, "apiName").to_string()),
        description: described(v),
        status: status(v.get("status").unwrap_or(&Value::Null)),
        extends: arr(v, "extendsInterfaces").iter().filter_map(Value::as_str).map(str::to_string).collect(),
        properties: arr(v, "properties")
            .iter()
            .map(|p| RawProperty {
                id: s(p, "apiName").to_string(),
                api_name: s(p, "apiName").to_string(),
                display_name: opt_s(p.get("displayMetadata").unwrap_or(&Value::Null), "displayName").unwrap_or_else(|| s(p, "apiName").to_string()),
                base_type: BaseType::String,
                array: false,
                shared: p.get("isSharedProperty").and_then(Value::as_bool).unwrap_or(false),
                status: Status::Active,
                description: described(p),
            })
            .collect(),
    }
}

struct RawGroup {
    rid: String,
    display_name: String,
}

fn parse_group(v: &Value) -> RawGroup {
    RawGroup {
        rid: s(v, "rid").to_string(),
        display_name: opt_s(v.get("displayMetadata").unwrap_or(&Value::Null), "displayName").unwrap_or_else(|| s(v, "rid").to_string()),
    }
}

/// A link type between two object types. `from`/`to` carry the direction the cardinality
/// notation is drawn in — the "one" or "A" side is `from`, the "many" or "B" side is `to` —
/// and each side's own label is the API name *it* uses to reach the other, which is where
/// Foundry's own `*ToB*`/`manyToOne*` metadata names sit.
struct RawLink {
    from: String,
    to: String,
    from_label: String,
    to_label: String,
    /// What the link means, in the export's own words — often a full sentence. A fact of
    /// the line, read on its sheet; never a label on it.
    description: Option<String>,
    rid: Option<String>,
    many_to_many: bool,
    /// The many side's own property id that carries the one side's key — only a one-to-many
    /// link has one; a many-to-many's pairing lives in a join table this diagram never draws,
    /// so nothing on either object type is "the" foreign key for it.
    fk_property_id: Option<String>,
}

fn parse_link(v: &Value) -> Option<RawLink> {
    let def = v.get("definition")?;
    let description = opt_s(v, "description").map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    let rid = opt_s(v, "rid");
    match s(def, "type") {
        "oneToMany" => {
            let d = def.get("oneToMany")?;
            Some(RawLink {
                from: s(d, "objectTypeIdOneSide").to_string(),
                to: s(d, "objectTypeIdManySide").to_string(),
                from_label: s(&path_at(d, &["oneToManyLinkMetadata"]), "apiName").to_string(),
                to_label: s(&path_at(d, &["manyToOneLinkMetadata"]), "apiName").to_string(),
                description: description.clone(),
                rid: rid.clone(),
                many_to_many: false,
                fk_property_id: opt_s(d, "manySideForeignKeyPropertyId"),
            })
        }
        "manyToMany" => {
            let d = def.get("manyToMany")?;
            Some(RawLink {
                from: s(d, "objectTypeIdA").to_string(),
                to: s(d, "objectTypeIdB").to_string(),
                from_label: s(&path_at(d, &["objectTypeAToBLinkMetadata"]), "apiName").to_string(),
                to_label: s(&path_at(d, &["objectTypeBToALinkMetadata"]), "apiName").to_string(),
                description: description.clone(),
                rid: rid.clone(),
                many_to_many: true,
                fk_property_id: None,
            })
        }
        // An intermediary many-to-many (through a join object type this diagram does not
        // draw separately) still names its A/B sides directly — collapses to the same shape.
        "intermediary" => {
            let d = def.get("intermediary")?;
            Some(RawLink {
                from: s(d, "objectTypeIdA").to_string(),
                to: s(d, "objectTypeIdB").to_string(),
                from_label: s(&path_at(d, &["objectTypeAToBLinkMetadata"]), "apiName").to_string(),
                to_label: s(&path_at(d, &["objectTypeBToALinkMetadata"]), "apiName").to_string(),
                description: description.clone(),
                rid: rid.clone(),
                many_to_many: true,
                fk_property_id: None,
            })
        }
        _ => None,
    }
}

struct RawParameter {
    id: String,
    display_name: String,
    base_type: BaseType,
    array: bool,
    required: bool,
    object_type_id: Option<String>,
    description: Option<String>,
}

fn parse_parameter(v: &Value) -> RawParameter {
    let p = v.get("parameter").cloned().unwrap_or(Value::Null);
    let ty = p.get("type").cloned().unwrap_or(Value::Null);
    let (base_type, array) = parameter_base_type(s(&ty, "type"));
    let object_type_id = opt_s(ty.get("objectReference").unwrap_or(&Value::Null), "objectTypeId");
    let required = s(
        &path_at(&p, &["validation", "defaultValidation", "validation", "required"]),
        "type",
    ) == "required";
    RawParameter {
        id: s(&p, "id").to_string(),
        display_name: opt_s(p.get("displayMetadata").unwrap_or(&Value::Null), "displayName").unwrap_or_else(|| s(&p, "id").to_string()),
        base_type,
        array,
        required,
        object_type_id,
        description: described(&p),
    }
}

/// How an action's rule touches an object type, or calls out to a function — resolved to a
/// concrete target, not the parameter indirection Foundry's own `modifyObjectRule` and
/// `deleteObjectRule` store it as.
enum RuleEdge {
    Creates(String),
    Modifies(String),
    Deletes(String),
    Calls(String),
}

struct RawActionType {
    /// Its RID — or, in an export that gives it none, its API name.
    rid: String,
    api_name: String,
    display_name: String,
    description: Option<String>,
    status: Status,
    parameters: Vec<RawParameter>,
    edges: Vec<RuleEdge>,
    /// Foundry's own declared list of what this action touches, independent of how — the
    /// `Modifies` fallback for whatever no rule classified, and how the tree files an action
    /// under the groups its object types belong to (an action has no group of its own).
    affected_object_types: Vec<String>,
}

fn parse_action_type(v: &Value) -> RawActionType {
    let m = v.get("metadata").cloned().unwrap_or(Value::Null);
    let dm = m.get("displayMetadata").cloned().unwrap_or(Value::Null);
    let parameters: Vec<RawParameter> = arr(&m, "formContentInOrder")
        .iter()
        .filter(|item| s(item, "type") == "parameter")
        .map(parse_parameter)
        .collect();
    let by_param_id: HashMap<&str, &RawParameter> = parameters.iter().map(|p| (p.id.as_str(), p)).collect();
    let resolve = |param_id: &str| -> Option<String> { by_param_id.get(param_id).and_then(|p| p.object_type_id.clone()) };

    let logic = path_at(v, &["actionTypeLogic", "logic"]);
    let mut edges = Vec::new();
    for rule in arr(&logic, "rules") {
        match s(rule, "type") {
            "addObjectRule" => {
                if let Some(id) = opt_s(rule.get("addObjectRule").unwrap_or(&Value::Null), "objectTypeId") {
                    edges.push(RuleEdge::Creates(id));
                }
            }
            "modifyObjectRule" => {
                if let Some(id) = opt_s(rule.get("modifyObjectRule").unwrap_or(&Value::Null), "objectToModify").and_then(|p| resolve(&p)) {
                    edges.push(RuleEdge::Modifies(id));
                }
            }
            "addOrModifyObjectRuleV2" => {
                if let Some(id) = opt_s(rule.get("addOrModifyObjectRuleV2").unwrap_or(&Value::Null), "objectToModify").and_then(|p| resolve(&p)) {
                    edges.push(RuleEdge::Modifies(id));
                }
            }
            "deleteObjectRule" => {
                if let Some(id) = opt_s(rule.get("deleteObjectRule").unwrap_or(&Value::Null), "objectToDelete").and_then(|p| resolve(&p)) {
                    edges.push(RuleEdge::Deletes(id));
                }
            }
            "functionRule" => {
                if let Some(rid) = opt_s(rule.get("functionRule").unwrap_or(&Value::Null), "functionRid") {
                    edges.push(RuleEdge::Calls(rid));
                }
            }
            _ => {}
        }
    }

    RawActionType {
        rid: opt_s(&m, "rid").unwrap_or_else(|| s(&m, "apiName").to_string()),
        api_name: s(&m, "apiName").to_string(),
        display_name: opt_s(&dm, "displayName").unwrap_or_else(|| s(&m, "apiName").to_string()),
        description: described(&m),
        status: status(m.get("status").unwrap_or(&Value::Null)),
        parameters,
        edges,
        affected_object_types: arr(&path_at(&m, &["entities"]), "affectedObjectTypes").iter().filter_map(Value::as_str).map(str::to_string).collect(),
    }
}

fn from_json(text: &str) -> Result<Index, ImportError> {
    let v: Value = serde_json::from_str(text).map_err(ImportError::Json)?;
    let object_types: Vec<RawObjectType> = arr(&v, "objectTypes").iter().map(parse_object_type).collect();
    if object_types.is_empty() {
        return Err(ImportError::Invalid("no object types — not a Foundry ontology export".into()));
    }
    let groups: Vec<RawGroup> = arr(&v, "typeGroups").iter().map(parse_group).collect();
    let interfaces: Vec<RawInterface> = arr(&v, "interfaces").iter().map(parse_interface).collect();
    let links: Vec<RawLink> = arr(&v, "relations").iter().filter_map(parse_link).collect();
    let action_types: Vec<RawActionType> = arr(&v, "actionTypes").iter().map(parse_action_type).collect();
    Ok(Index::new(groups, object_types, interfaces, links, action_types))
}

// ─── the resident index: what `:tree` offers and `e` expands ───────────────

/// How a connection crosses from one thing to the other: as a line, of one of the kinds a
/// line can be, between two things on one layer — or as a reference, from a thing to what it
/// rests on in the layer directly beneath. An object type and the datasource that backs it
/// are the second sort, and that is why this is not simply a `RelationKind`: a kind of line
/// for it would be a line between two layers, which the model does not have. What the
/// reference *says* is not written here either — `ontology::refers` has the verb.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Via {
    Line(RelationKind),
    /// `from` refers to `to`.
    Reference,
    /// `from` has to do with `to` by references in a row, through things between them: what
    /// `ontology::derived` makes of the chain. Never read from an export or a file — it is
    /// worked out when a frame asks what a shape could be joined to, and is no edge of the
    /// registry's.
    Derived,
    /// `from` is drawn inside `to`, a box: a network in a datacenter, a datacenter in a
    /// location. Said by position and by nothing else (`ontology::holds` has the verb), so
    /// an export never gives one — the registry reads it off where the workbench's diagrams
    /// draw their shapes (`Document::nested`), and `e` draws it again by putting the one
    /// inside the other. Never a line.
    Within,
}

/// One real connection between two resources in the export — the whole of what `e` (expand)
/// can add. `from`/`to` are always the direction the relation actually means (a link type's
/// cardinality, an action's verb): which one is "the far end" from wherever the cursor
/// started depends on which of the two `id` equals, not on `from`/`to` themselves.
#[derive(Clone)]
pub struct Edge {
    pub via: Via,
    pub from: String,
    pub to: String,
    pub tail_label: Option<String>,
    pub head_label: Option<String>,
    /// A label at the middle of the line. An export never gives one — what it says of a
    /// link in words is a fact (see `facts`); a line drawn by hand may have one.
    pub center_label: Option<String>,
    /// What the line carries, by the keys its kind declares (`RelationKind::facts`): a link
    /// type's description, its foreign key, its RID.
    pub facts: BTreeMap<String, String>,
    pub many_to_many: bool,
    /// Set only on a `LinkType` edge whose one-to-many foreign key names a real property on
    /// `to` (the many side) — its API name, the same name the property browser shows, so a
    /// row there can be matched back to this edge without knowing Foundry's own property id.
    pub fk_property_api_name: Option<String>,
}

/// The group for what is in no type group — in the model tree and in the workbench's
/// elements alike.
pub const UNGROUPED: &str = "(ungrouped)";

/// Whether a line of this kind is an action managing an object type: creating, modifying or
/// deleting it. The one place that is said — the model tree and the workbench's elements
/// both nest an action under what it manages.
pub fn manages(via: Via) -> bool {
    matches!(via, Via::Line(RelationKind::Creates | RelationKind::Modifies | RelationKind::Deletes))
}

pub(crate) fn plain_edge(via: Via, from: String, to: String) -> Edge {
    Edge { via, from, to, tail_label: None, head_label: None, center_label: None, facts: BTreeMap::new(), many_to_many: false, fk_property_api_name: None }
}

impl Edge {
    /// The tail/head API names of a real export run long — too long for a line drawn
    /// straight across a gutter no wider than `layout::GUT_X`. (Its `description` runs to a
    /// full sentence, and is not a label at all: it is a fact, read on the line's sheet.) Squeezed into that, the text bleeds into the boxes on either
    /// side; worse, once two placed elements are no longer side by side at all, the line
    /// between them goes diagonal and the label smears across it at an angle, unreadable
    /// either way. A long label gets the room a straight vertical line's label has instead —
    /// `place_expanded` is the other half of this, deciding where the far end lands.
    pub fn prefers_vertical(&self) -> bool {
        [self.tail_label.as_deref(), self.head_label.as_deref(), self.center_label.as_deref()]
            .into_iter()
            .flatten()
            .any(|s| s.chars().count() as f64 > crate::layout::GUT_X)
    }
}

/// One object type, interface or action type this export defines, in this app's own terms —
/// what a shape drawn of it is compared with and brought up to date from, and what
/// `registry::Registry::absorb` registers. See `Index::defined`.
#[derive(Clone, Debug, PartialEq)]
pub struct Defined {
    pub kind: ShapeKind,
    /// Its identity: the only thing a shape is matched to it by.
    pub rid: String,
    pub api_name: String,
    pub display_name: String,
    /// An object type's only; nothing else has one.
    pub plural: Option<String>,
    pub description: Option<String>,
    /// An object type's only.
    pub aliases: Vec<String>,
    pub properties: Vec<Property>,
    pub status: Status,
    /// An object type's only: the export says nothing of anything else's.
    pub visibility: Option<Visibility>,
}

/// One thing an export says of a resource that a shape drawn of it does not: `+` for a row
/// the shape lacks, `-` for one the export no longer has, `~` for anything said differently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub mark: char,
    pub text: String,
}

/// Whether two rows are the same as far as an export can say. What it never says — a
/// value type, a uniqueness or a foreign key somebody marked here — is the diagram's own
/// and is not a difference; nor is `required` on anything but an action's parameter, which
/// is the only row the export says it of.
fn said_alike(kind: ShapeKind, drawn: &Property, export: &Property) -> bool {
    marked_alike(kind, drawn, export) && described_alike(&drawn.description, &export.description)
}

/// Whether what is written here of something is what the export says of it. An export that
/// says nothing leaves what was written here alone, so that is no difference.
fn described_alike(drawn: &Option<String>, export: &Option<String>) -> bool {
    export.is_none() || drawn == export
}

fn marked_alike(kind: ShapeKind, a: &Property, b: &Property) -> bool {
    a.name == b.name
        && a.base_type == b.base_type
        && a.array == b.array
        && a.primary_key == b.primary_key
        && a.title == b.title
        && a.shared == b.shared
        && a.status == b.status
        && (kind != ShapeKind::ActionType || a.required == b.required)
}

fn typed(p: &Property) -> String {
    format!("{}{}", p.base_type.name(), if p.array { "[]" } else { "" })
}

impl Defined {
    /// What the export says of this resource that `el` — a shape drawn of it — does not, in
    /// the order the properties dialog reads: its names, its status, then its rows. Empty
    /// when the shape is up to date. Rows are matched by API name, the one name a rename
    /// in Foundry leaves alone; where a shape is drawn and how it looks are never compared.
    pub fn differences(&self, el: &Element) -> Vec<Difference> {
        let mut out = Vec::new();
        let mut changed = |what: &str, old: &str, new: &str| {
            if old != new {
                out.push(Difference { mark: '~', text: format!("{what}: {} → {}", if old.is_empty() { "(none)" } else { old }, if new.is_empty() { "(none)" } else { new }) });
            }
        };
        changed("name", &el.label, &self.display_name);
        changed("api name", el.api_name.as_deref().unwrap_or(""), &self.api_name);
        if self.kind == ShapeKind::ObjectType {
            changed("plural", el.plural.as_deref().unwrap_or(""), self.plural.as_deref().unwrap_or(""));
        }
        changed("status", el.status.name(), self.status.name());
        if let Some(v) = self.visibility {
            changed("visibility", el.visibility.name(), v.name());
        }
        if self.kind == ShapeKind::ObjectType {
            changed("aliases", &el.aliases.join(", "), &self.aliases.join(", "));
        }
        // Named, not quoted: a description is a paragraph, and two of them are not a row.
        if !described_alike(&el.description, &self.description) {
            out.push(Difference { mark: '~', text: "description: changed".into() });
        }
        let named = |rows: &[Property], api: &Option<String>| api.as_ref().and_then(|a| rows.iter().position(|p| p.api_name.as_ref() == Some(a)));
        for p in &self.properties {
            match named(&el.properties, &p.api_name).map(|i| &el.properties[i]) {
                None => out.push(Difference { mark: '+', text: format!("{}: {}", p.name, typed(p)) }),
                Some(old) if said_alike(self.kind, old, p) => {}
                Some(old) if typed(old) != typed(p) => out.push(Difference { mark: '~', text: format!("{}: {} → {}", p.name, typed(old), typed(p)) }),
                Some(old) if old.name != p.name => out.push(Difference { mark: '~', text: format!("{} → {}: {}", old.name, p.name, typed(p)) }),
                Some(old) if marked_alike(self.kind, old, p) => out.push(Difference { mark: '~', text: format!("{}: {} — its description changed", p.name, typed(p)) }),
                Some(_) => out.push(Difference { mark: '~', text: format!("{}: {} — its marks changed", p.name, typed(p)) }),
            }
        }
        for old in &el.properties {
            if named(&self.properties, &old.api_name).is_none() {
                out.push(Difference { mark: '-', text: format!("{}: {}", old.name, typed(old)) });
            }
        }
        out
    }

    /// Bring `el` up to date: everything [`Defined::differences`] compares, as the export
    /// has it. A row the shape keeps holds on to what the export never says of it (see
    /// [`said_alike`]) — and its description, where the export gives it none; a row the export no longer has goes, one drawn here by hand
    /// included — the difference listed it, so it was not taken unseen.
    pub fn apply(&self, el: &mut Element) {
        el.label = self.display_name.clone();
        el.api_name = Some(self.api_name.clone());
        if self.kind == ShapeKind::ObjectType {
            el.plural = self.plural.clone();
        }
        el.status = self.status;
        if let Some(v) = self.visibility {
            el.visibility = v;
        }
        if self.kind == ShapeKind::ObjectType {
            el.aliases = self.aliases.clone();
        }
        if self.description.is_some() {
            el.description = self.description.clone();
        }
        let rows = self
            .properties
            .iter()
            .map(|p| match el.properties.iter().find(|old| old.api_name.is_some() && old.api_name == p.api_name) {
                Some(old) => Property {
                    description: p.description.clone().or_else(|| old.description.clone()),
                    value_type: old.value_type.clone(),
                    unique: old.unique,
                    foreign_key: old.foreign_key,
                    required: if self.kind == ShapeKind::ActionType { p.required } else { old.required },
                    ..p.clone()
                },
                None => p.clone(),
            })
            .collect();
        el.properties = rows;
    }
}

/// What one export defines that the one before it did not, no longer does, or defines
/// differently — by RID, so a type renamed in Foundry is one that changed and not one that
/// went and another that came. Names, with the kind, sorted: this is read, not acted on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// Connections — link types, an action's rules, what implements what — that came or
    /// went. Counted, not named: a line has no name of its own to be listed by.
    pub connections_added: usize,
    pub connections_removed: usize,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty() && self.connections_added == 0 && self.connections_removed == 0
    }

    /// In a line, for the footer: "2 new, 1 changed, 1 gone".
    pub fn in_short(&self) -> String {
        let mut parts = Vec::new();
        for (n, word) in [(self.added.len(), "new"), (self.changed.len(), "changed"), (self.removed.len(), "gone")] {
            if n > 0 {
                parts.push(format!("{n} {word}"));
            }
        }
        match self.connections_added + self.connections_removed {
            0 => {}
            _ => parts.push(format!("connections +{} −{}", self.connections_added, self.connections_removed)),
        }
        match parts.is_empty() {
            true => "nothing changed".into(),
            false => parts.join(", "),
        }
    }
}

/// The reason `:lint` gives for a shape whose RID the workbench's export does not define.
pub const GONE: &str = "the workbench's ontology export no longer defines this — it was deleted in Foundry, or the export was taken from another ontology. Delete it here too, or keep it and mark it deprecated; :import a newer export if this one is out of date";

/// The whole export, parsed once and kept — never drawn in full. `:tree` walks its resources
/// by group; `e` walks its edges from whichever one is already on the diagram.
pub struct Index {
    object_types: HashMap<String, RawObjectType>,
    interfaces: HashMap<String, RawInterface>,
    actions: HashMap<String, RawActionType>,
    groups: Vec<RawGroup>,
    edges: Vec<Edge>,
}

impl Index {
    fn new(groups: Vec<RawGroup>, object_types: Vec<RawObjectType>, interfaces: Vec<RawInterface>, links: Vec<RawLink>, actions: Vec<RawActionType>) -> Index {
        // Everything is known by its RID from here on. An export names an object type by
        // its own short id wherever it mentions one — a link's two sides, a rule's target —
        // and `build_edges` turns each such mention into the RID through this, once.
        let rid_of: HashMap<String, String> = object_types.iter().map(|o| (o.id.clone(), o.rid.clone())).collect();
        let object_types: HashMap<String, RawObjectType> = object_types.into_iter().map(|o| (o.rid.clone(), o)).collect();
        let interfaces: HashMap<String, RawInterface> = interfaces.into_iter().map(|i| (i.rid.clone(), i)).collect();
        let actions: HashMap<String, RawActionType> = actions.into_iter().map(|a| (a.rid.clone(), a)).collect();
        let edges = build_edges(&rid_of, &object_types, &interfaces, &actions, &links);
        Index { object_types, interfaces, actions, groups, edges }
    }

    /// Every group, sorted by name, holding one node per object type it contains, each in
    /// turn holding its own actions and link types — Group > Object Type > Action Type or
    /// Link Type, the same hierarchy the export itself has. `(ungrouped)` last, for what
    /// belongs to none.
    pub fn tree(&self) -> Vec<ModelNode> {
        self.grouped().into_iter().map(|(name, ids)| ModelNode::Folder { name, children: self.object_type_nodes(ids), expanded: false }).collect()
    }

    /// The same filing by RID alone, for a list that has its own rows to file — the
    /// workbench's elements. An object type in two groups is in both.
    pub fn type_groups(&self) -> Vec<(String, Vec<String>)> {
        self.grouped().into_iter().map(|(name, ids)| (name, ids.into_iter().map(str::to_string).collect())).collect()
    }

    /// Every action with an object type it manages — creates, modifies or deletes — as
    /// (action, object type), by RID: what nests an action under an object type.
    pub fn managed(&self) -> Vec<(String, String)> {
        self.edges.iter().filter(|e| manages(e.via) && self.actions.contains_key(&e.from) && self.object_types.contains_key(&e.to)).map(|e| (e.from.clone(), e.to.clone())).collect()
    }

    /// Which object types are in which type group — the one place that is worked out: the
    /// groups by name, each with what it holds, one that holds nothing left out, and
    /// [`UNGROUPED`] last for what is in none.
    fn grouped(&self) -> Vec<(String, Vec<&str>)> {
        let mut sorted_groups: Vec<&RawGroup> = self.groups.iter().collect();
        sorted_groups.sort_by(|a, b| a.display_name.cmp(&b.display_name));
        let group_index: HashMap<&str, usize> = sorted_groups.iter().enumerate().map(|(i, g)| (g.rid.as_str(), i)).collect();

        let mut buckets: Vec<Vec<&str>> = vec![Vec::new(); sorted_groups.len()];
        let mut ungrouped: Vec<&str> = Vec::new();
        for (id, o) in &self.object_types {
            let idxs: Vec<usize> = o.groups.iter().filter_map(|g| group_index.get(g.as_str()).copied()).collect();
            if idxs.is_empty() {
                ungrouped.push(id.as_str());
            } else {
                for i in idxs {
                    buckets[i].push(id.as_str());
                }
            }
        }

        let mut out = Vec::new();
        for (group, ids) in sorted_groups.iter().zip(buckets) {
            if ids.is_empty() {
                continue;
            }
            out.push((group.display_name.clone(), ids));
        }
        if !ungrouped.is_empty() {
            out.push((UNGROUPED.to_string(), ungrouped));
        }
        out
    }

    fn object_type_nodes(&self, ids: Vec<&str>) -> Vec<ModelNode> {
        let mut nodes: Vec<(&str, ModelNode)> = ids
            .into_iter()
            .filter_map(|id| {
                let o = self.object_types.get(id)?;
                let children = self.resource_children(id);
                let expanded = false;
                Some((o.display_name.as_str(), ModelNode::Resource { name: o.display_name.clone(), id: id.to_string(), children, expanded }))
            })
            .collect();
        nodes.sort_by(|a, b| a.0.cmp(b.0));
        nodes.into_iter().map(|(_, n)| n).collect()
    }

    /// An object type's own actions (`Creates`/`Modifies`/`Deletes` edges that name it) and
    /// link types (either end), sorted together by name — everything else an edge can touch
    /// (an interface, a function, the storage that embodies it) stays `e`-only, since neither has its own
    /// place in this hierarchy.
    fn resource_children(&self, ot_id: &str) -> Vec<ModelNode> {
        let mut seen_actions: HashSet<&str> = HashSet::new();
        let mut children: Vec<(String, ModelNode)> = Vec::new();
        for edge in &self.edges {
            match edge.via {
                via if manages(via) && edge.to == ot_id => {
                    if !seen_actions.insert(edge.from.as_str()) {
                        continue;
                    }
                    let Some(a) = self.actions.get(&edge.from) else { continue };
                    children.push((a.display_name.clone(), ModelNode::Resource { name: a.display_name.clone(), id: edge.from.clone(), children: Vec::new(), expanded: false }));
                }
                Via::Line(RelationKind::LinkType) if edge.from == ot_id || edge.to == ot_id => {
                    let other_id = if edge.from == ot_id { &edge.to } else { &edge.from };
                    let Some(other) = self.object_types.get(other_id) else { continue };
                    let name = format!("→ {}", other.display_name);
                    children.push((name.clone(), ModelNode::Link { name, from: edge.from.clone(), to: edge.to.clone() }));
                }
                _ => {}
            }
        }
        children.sort_by(|a, b| a.0.cmp(&b.0));
        children.into_iter().map(|(_, n)| n).collect()
    }

    /// The exact edge a tree `Link` node names — `from`/`to` there are already the export's
    /// own direction, so this is a direct lookup, not a search either way round.
    pub fn find_link(&self, from: &str, to: &str) -> Option<Edge> {
        self.edges.iter().find(|e| e.via == Via::Line(RelationKind::LinkType) && e.from == from && e.to == to).cloned()
    }

    /// The link a foreign-key property on `ot_id` (named by its API name, the same name the
    /// property browser shows) backs, if any — what `e` on that row in `props` expands.
    pub fn foreign_key_edge(&self, ot_id: &str, property_api_name: &str) -> Option<Edge> {
        self.edges.iter().find(|e| e.via == Via::Line(RelationKind::LinkType) && e.to == ot_id && e.fk_property_api_name.as_deref() == Some(property_api_name)).cloned()
    }

    fn object_type(&self, id: &str) -> Option<&RawObjectType> {
        self.object_types.get(id)
    }

    fn interface(&self, id: &str) -> Option<&RawInterface> {
        self.interfaces.get(id)
    }

    fn action(&self, id: &str) -> Option<&RawActionType> {
        self.actions.get(id)
    }

    /// One of the resources this export defines — an object type, an interface or an action
    /// type — drawn on `doc` with what the export says of it. `None` for an id it does not
    /// define: one it only points at (see [`add_opaque`]), or one it never heard of.
    pub fn place(&self, doc: &mut Document, id: &str) -> Option<ElementId> {
        let d = self.definition(id)?;
        let at = doc.add(d.kind, d.display_name.clone(), 0.0, 0.0);
        let el = doc.element_mut(at).expect("just added");
        // The one way a shape is made as the export has it — the same that brings a drawn
        // one up to date, so the two cannot come to differ.
        d.apply(el);
        el.rid = Some(d.rid.clone());
        Some(at)
    }

    /// Every object type, interface and action type this export defines — its RID, names,
    /// status, and its properties already converted to this app's own `Property` — sorted by
    /// RID, so nothing read from it depends on a hash's order. It is how the workbench's
    /// registry absorbs what nothing draws yet, and how one export is compared with the one
    /// before, without this module's own `Raw*` types ever leaving it.
    pub fn defined(&self) -> Vec<Defined> {
        let mut out: Vec<Defined> = self.object_types.values().map(defined_object_type).collect();
        out.extend(self.interfaces.values().map(defined_interface));
        out.extend(self.actions.values().map(defined_action_type));
        out.sort_by(|a, b| a.rid.cmp(&b.rid));
        out
    }

    /// Whether this export defines the resource with this RID, rather than only pointing at
    /// it or never having heard of it.
    pub fn defines(&self, rid: &str) -> bool {
        self.object_types.contains_key(rid) || self.interfaces.contains_key(rid) || self.actions.contains_key(rid)
    }

    /// What this export says of the resource with this RID — `None` for one it does not
    /// define: one it only points at (a function, a dataset), or one that is not in it.
    pub fn definition(&self, rid: &str) -> Option<Defined> {
        if let Some(o) = self.object_type(rid) {
            Some(defined_object_type(o))
        } else if let Some(i) = self.interface(rid) {
            Some(defined_interface(i))
        } else {
            self.action(rid).map(defined_action_type)
        }
    }

    /// The reason a shape is no longer what this export says there is, if it is not: it
    /// has a RID, it is of a kind an export defines, and this export does not define it.
    /// A shape with no RID was drawn by hand and is nobody's to judge; a function or a
    /// storage is only ever pointed at, so an export has no say in whether it still exists.
    /// The one place this is decided — the header's count, `:lint` and the problems panel
    /// all ask here.
    pub fn gone(&self, el: &Element) -> Option<&'static str> {
        let rid = el.rid.as_deref()?;
        let defined_kind = matches!(el.kind, ShapeKind::ObjectType | ShapeKind::Interface | ShapeKind::ActionType);
        (defined_kind && self.definition(rid).is_none()).then_some(GONE)
    }

    /// What this export defines that `before` did not, no longer does, or says differently.
    pub fn changes_since(&self, before: &Index) -> Changes {
        let called = |d: &Defined| format!("{} · {}", d.display_name, d.kind.name());
        let (now, was) = (self.defined(), before.defined());
        let mut out = Changes::default();
        for d in &now {
            match was.iter().find(|w| w.rid == d.rid) {
                None => out.added.push(called(d)),
                Some(w) if w != d => out.changed.push(called(d)),
                Some(_) => {}
            }
        }
        out.removed = was.iter().filter(|w| !now.iter().any(|d| d.rid == w.rid)).map(called).collect();
        for names in [&mut out.added, &mut out.changed, &mut out.removed] {
            names.sort();
        }
        // A connection is the same one if it joins the same two things the same way and
        // reads the same: a link type renamed at one end is one gone and one come.
        let said = |e: &Edge| (format!("{:?}", e.via), e.from.clone(), e.to.clone(), e.tail_label.clone(), e.head_label.clone(), e.center_label.clone(), e.many_to_many);
        let (now, was): (BTreeSet<_>, BTreeSet<_>) = (self.edges.iter().map(said).collect(), before.edges.iter().map(said).collect());
        out.connections_added = now.difference(&was).count();
        out.connections_removed = was.difference(&now).count();
        out
    }

    /// The kind a resource id names, for a row that has not been placed yet — an object
    /// type, an interface or an action are named in the export; anything else is an opaque
    /// id an edge points at — a function's, from `Calls`; a datasource's, from the reference
    /// an object type makes to what embodies it — told apart by how the edge crosses. A
    /// datasource is a `Dataset`: what Foundry backs an object type with. (It was a
    /// `Storage` until the layer had a dataset of its own; a diagram drawn then still has
    /// the storage, matched by its RID as it always was.)
    pub fn kind_of(&self, id: &str, via: Via) -> ShapeKind {
        if self.object_types.contains_key(id) {
            ShapeKind::ObjectType
        } else if self.interfaces.contains_key(id) {
            ShapeKind::Interface
        } else if self.actions.contains_key(id) {
            ShapeKind::ActionType
        } else if via == Via::Line(RelationKind::Calls) {
            ShapeKind::Function
        } else {
            ShapeKind::Dataset
        }
    }

    pub fn display_name(&self, id: &str) -> String {
        if let Some(o) = self.object_type(id) {
            return o.display_name.clone();
        }
        if let Some(i) = self.interface(id) {
            return i.display_name.clone();
        }
        if let Some(a) = self.action(id) {
            return a.display_name.clone();
        }
        opaque_label(id).to_string()
    }

    /// Every edge the export has.
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// Every edge touching `id`, whatever is at its far end — what a shape just put down is
    /// joined by to the shapes already there.
    pub fn edges_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Edge> {
        self.edges.iter().filter(move |e| e.from != e.to && (e.from == id || e.to == id))
    }

    /// Every edge touching `id` whose far end is not already in `placed` — the whole of what
    /// `e` has left to offer from here.
    pub fn connections<'a>(&'a self, id: &str, placed: &HashSet<&str>) -> Vec<&'a Edge> {
        self.edges
            .iter()
            .filter(|e| (e.from == id && e.from != e.to && !placed.contains(e.to.as_str())) || (e.to == id && e.from != e.to && !placed.contains(e.from.as_str())))
            .collect()
    }
}

fn build_edges(rid_of: &HashMap<String, String>, object_types: &HashMap<String, RawObjectType>, interfaces: &HashMap<String, RawInterface>, actions: &HashMap<String, RawActionType>, links: &[RawLink]) -> Vec<Edge> {
    let mut edges = Vec::new();
    for link in links {
        // A side this export does not define is a link to nowhere: left out.
        let (Some(from), Some(to)) = (rid_of.get(&link.from), rid_of.get(&link.to)) else { continue };
        let fk_property_api_name = link.fk_property_id.as_ref().and_then(|fk_id| {
            object_types.get(to)?.properties.iter().find(|p| &p.id == fk_id).map(|p| p.api_name.clone())
        });
        // What the export says of the link beside its two API names, under the keys a link
        // type declares.
        let facts: BTreeMap<String, String> = [("description", &link.description), ("foreign key", &fk_property_api_name), ("rid", &link.rid)]
            .into_iter()
            .filter_map(|(key, said)| Some((key.to_string(), said.clone()?)))
            .collect();
        edges.push(Edge {
            via: Via::Line(RelationKind::LinkType),
            from: from.clone(),
            to: to.clone(),
            tail_label: Some(link.from_label.clone()).filter(|s| !s.is_empty()),
            head_label: Some(link.to_label.clone()).filter(|s| !s.is_empty()),
            center_label: None,
            facts,
            many_to_many: link.many_to_many,
            fk_property_api_name,
        });
    }
    for (oid, o) in object_types {
        for iface_rid in &o.interfaces {
            if interfaces.contains_key(iface_rid) {
                edges.push(plain_edge(Via::Line(RelationKind::Implements), oid.clone(), iface_rid.clone()));
            }
        }
        for ds in &o.datasources {
            edges.push(plain_edge(Via::Reference, oid.clone(), ds.clone()));
        }
    }
    for (rid, iface) in interfaces {
        for parent in &iface.extends {
            if interfaces.contains_key(parent) {
                edges.push(plain_edge(Via::Line(RelationKind::Extends), rid.clone(), parent.clone()));
            }
        }
    }
    for (aid, a) in actions {
        let mut done: BTreeSet<&str> = BTreeSet::new();
        for edge in &a.edges {
            let (kind, oid) = match edge {
                RuleEdge::Creates(oid) => (RelationKind::Creates, oid),
                RuleEdge::Modifies(oid) => (RelationKind::Modifies, oid),
                RuleEdge::Deletes(oid) => (RelationKind::Deletes, oid),
                RuleEdge::Calls(fn_rid) => {
                    edges.push(plain_edge(Via::Line(RelationKind::Calls), aid.clone(), fn_rid.clone()));
                    continue;
                }
            };
            if let Some(rid) = rid_of.get(oid) {
                edges.push(plain_edge(Via::Line(kind), aid.clone(), rid.clone()));
                done.insert(oid);
            }
        }
        for oid in &a.affected_object_types {
            if done.contains(oid.as_str()) {
                continue;
            }
            if let Some(rid) = rid_of.get(oid) {
                edges.push(plain_edge(Via::Line(RelationKind::Modifies), aid.clone(), rid.clone()));
            }
        }
    }
    edges
}

// ─── placing one resource on a document ────────────────────────────────────

fn defined_object_type(o: &RawObjectType) -> Defined {
    Defined {
        kind: ShapeKind::ObjectType,
        rid: o.rid.clone(),
        api_name: o.api_name.clone(),
        display_name: o.display_name.clone(),
        plural: o.plural.clone(),
        description: o.description.clone(),
        aliases: o.aliases.clone(),
        properties: properties_from(&o.properties, &o.primary_keys, &o.title),
        status: o.status,
        visibility: Some(o.visibility),
    }
}

fn defined_interface(i: &RawInterface) -> Defined {
    Defined { kind: ShapeKind::Interface, rid: i.rid.clone(), api_name: i.api_name.clone(), display_name: i.display_name.clone(), plural: None, description: i.description.clone(), aliases: Vec::new(), properties: properties_from(&i.properties, &[], &None), status: i.status, visibility: None }
}

fn defined_action_type(a: &RawActionType) -> Defined {
    Defined { kind: ShapeKind::ActionType, rid: a.rid.clone(), api_name: a.api_name.clone(), display_name: a.display_name.clone(), plural: None, description: a.description.clone(), aliases: Vec::new(), properties: properties_from_parameters(&a.parameters), status: a.status, visibility: None }
}

/// A property's own conversion — the one place Foundry's property shape becomes this
/// app's. A `Defined` holds these, to compare a drawn shape with and to draw one from.
fn properties_from(props: &[RawProperty], primary_keys: &[String], title: &Option<String>) -> Vec<Property> {
    props
        .iter()
        .map(|p| Property {
            name: p.display_name.clone(),
            api_name: Some(p.api_name.clone()),
            base_type: p.base_type,
            array: p.array,
            primary_key: primary_keys.iter().any(|k| k == &p.id),
            foreign_key: false,
            unique: false,
            title: title.as_deref() == Some(p.id.as_str()),
            shared: p.shared,
            required: false,
            value_type: None,
            status: p.status,
            description: p.description.clone(),
            column_type: None,
            default: None,
        })
        .collect()
}

/// An action type's parameters, the same idea as `properties_from` for an object type's
/// properties — this app has one row shape for both.
fn properties_from_parameters(params: &[RawParameter]) -> Vec<Property> {
    params
        .iter()
        .map(|p| Property {
            name: p.display_name.clone(),
            api_name: Some(p.id.clone()),
            base_type: p.base_type,
            array: p.array,
            primary_key: false,
            foreign_key: false,
            unique: false,
            title: false,
            shared: false,
            required: p.required,
            value_type: None,
            status: Status::Active,
            description: p.description.clone(),
            column_type: None,
            default: None,
        })
        .collect()
}

/// What an id the export only points at is called: a function's rid, or a datasource's.
/// Only the rid survives to here — the export names the function it calls and the dataset
/// that backs a type, but never either's display name — so the shape is labelled by the
/// rid's last, most legible segment.
fn opaque_label(rid: &str) -> &str {
    rid.rsplit('.').next().unwrap_or(rid)
}

/// A function or a datasource, which the export only points at: a shape of the `kind`
/// [`Index::kind_of`] said it is, named as [`Index::display_name`] names it. The caller
/// gives the document — a function goes on the ontology layer beside the action that calls
/// it, a datasource's storage on the infrastructure layer beneath. The rid is all the export
/// knows of it, and it is kept on the shape: that is what it is found again by.
pub(crate) fn add_opaque(doc: &mut Document, kind: ShapeKind, rid: &str) -> ElementId {
    let id = doc.add(kind, opaque_label(rid).to_string(), 0.0, 0.0);
    if let Some(el) = doc.element_mut(id) {
        el.rid = Some(rid.to_string());
    }
    id
}

/// A `LinkType` edge's tail/head labels, its facts and its many-to-many cardinality — what
/// `Index::connections` cannot carry on the relation itself, applied after
/// `Document::connect` the same way a freshly drawn one would be configured by hand. The
/// export's description of the link is one of the facts: it is read on the line's sheet,
/// and the middle of the line is left to the two API names at its ends.
pub(crate) fn apply_link_notation(doc: &mut Document, rel: RelationId, edge: &Edge) {
    let Some(rel) = doc.relation_mut(rel) else { return };
    rel.tail_label = edge.tail_label.clone();
    rel.head_label = edge.head_label.clone();
    rel.label = edge.center_label.clone();
    for (key, said) in &edge.facts {
        if rel.kind.facts().iter().any(|f| f.key == key) {
            rel.set_fact(key, said);
        }
    }
    if edge.many_to_many {
        let mut notation = RelationKind::LinkType.notation();
        notation.tail = End::Crow;
        notation.head = End::Crow;
        rel.style = Some(notation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        r#"{
            "version": 2,
            "typeGroups": [
                {"rid": "g.crm", "displayMetadata": {"displayName": "CRM"}},
                {"rid": "g.billing", "displayMetadata": {"displayName": "Billing"}}
            ],
            "objectTypes": [
                {
                    "id": "ot.customer", "apiName": "Customer",
                    "displayMetadata": {"displayName": "Customer", "pluralDisplayName": "Customers"},
                    "status": {"type": "active"}, "typeGroups": ["g.crm"], "interfaces": [],
                    "primaryKeys": ["p.id"], "titlePropertyId": "p.name",
                    "properties": [
                        {"id": "p.id", "apiName": "id", "displayMetadata": {"displayName": "Id", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}},
                        {"id": "p.name", "apiName": "name", "displayMetadata": {"displayName": "Name", "visibility": "PROMINENT"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}
                    ],
                    "datasources": [{"backingResourceRid": "ri.foundry.main.dataset.customers"}]
                },
                {
                    "id": "ot.order", "apiName": "Order",
                    "displayMetadata": {"displayName": "Order"},
                    "status": {"type": "experimental"}, "typeGroups": ["g.billing"], "interfaces": [],
                    "primaryKeys": ["p.oid"], "titlePropertyId": null,
                    "properties": [
                        {"id": "p.oid", "apiName": "id", "displayMetadata": {"displayName": "Id", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}
                    ],
                    "datasources": []
                },
                {
                    "id": "ot.loose", "apiName": "Loose",
                    "displayMetadata": {"displayName": "Loose"},
                    "status": {"type": "active"}, "typeGroups": [], "interfaces": [],
                    "primaryKeys": [], "titlePropertyId": null, "properties": [], "datasources": []
                }
            ],
            "interfaces": [
                {
                    "rid": "iface.identifiable", "apiName": "Identifiable",
                    "displayMetadata": {"displayName": "Identifiable"}, "status": {"type": "active"},
                    "extendsInterfaces": [], "properties": []
                }
            ],
            "relations": [
                {
                    "description": null,
                    "definition": {"type": "oneToMany", "oneToMany": {
                        "objectTypeIdOneSide": "ot.customer", "objectTypeIdManySide": "ot.order",
                        "oneToManyLinkMetadata": {"apiName": "orders"},
                        "manyToOneLinkMetadata": {"apiName": "customer"}
                    }}
                }
            ],
            "actionTypes": [
                {
                    "metadata": {
                        "rid": "at.create-order", "apiName": "createOrder",
                        "displayMetadata": {"displayName": "Create Order"},
                        "status": {"type": "active"},
                        "entities": {"affectedObjectTypes": ["ot.order"]},
                        "formContentInOrder": [
                            {"type": "parameter", "parameter": {"id": "customer", "displayMetadata": {"displayName": "Customer"}, "type": {"type": "objectReference", "objectReference": {"objectTypeId": "ot.customer"}}, "validation": {"defaultValidation": {"validation": {"required": {"type": "required"}}}}}}
                        ]
                    },
                    "actionTypeLogic": {"logic": {"rules": [
                        {"type": "addObjectRule", "addObjectRule": {"objectTypeId": "ot.order"}}
                    ]}}
                },
                {
                    "metadata": {
                        "rid": "at.close-order", "apiName": "closeOrder",
                        "displayMetadata": {"displayName": "Close Order"},
                        "status": {"type": "active"},
                        "entities": {"affectedObjectTypes": ["ot.order"]},
                        "formContentInOrder": [
                            {"type": "parameter", "parameter": {"id": "order", "displayMetadata": {"displayName": "Order"}, "type": {"type": "objectReference", "objectReference": {"objectTypeId": "ot.order"}}, "validation": {"defaultValidation": {"validation": {"required": {"type": "required"}}}}}}
                        ]
                    },
                    "actionTypeLogic": {"logic": {"rules": [
                        {"type": "modifyObjectRule", "modifyObjectRule": {"objectToModify": "order"}}
                    ]}}
                },
                {
                    "metadata": {
                        "rid": "at.delete-order", "apiName": "deleteOrder",
                        "displayMetadata": {"displayName": "Delete Order"},
                        "status": {"type": "active"},
                        "entities": {"affectedObjectTypes": ["ot.order"]},
                        "formContentInOrder": [
                            {"type": "parameter", "parameter": {"id": "order", "displayMetadata": {"displayName": "Order"}, "type": {"type": "objectReference", "objectReference": {"objectTypeId": "ot.order"}}, "validation": {"defaultValidation": {"validation": {"required": {"type": "required"}}}}}}
                        ]
                    },
                    "actionTypeLogic": {"logic": {"rules": [
                        {"type": "deleteObjectRule", "deleteObjectRule": {"objectToDelete": "order"}}
                    ]}}
                },
                {
                    "metadata": {
                        "rid": "at.recalc", "apiName": "recalc",
                        "displayMetadata": {"displayName": "Recalculate"},
                        "status": {"type": "active"},
                        "entities": {"affectedObjectTypes": ["ot.order"]},
                        "formContentInOrder": []
                    },
                    "actionTypeLogic": {"logic": {"rules": [
                        {"type": "functionRule", "functionRule": {"functionRid": "ri.function-registry.main.function.abc"}}
                    ]}}
                }
            ],
            "sharedProperties": []
        }"#
        .to_string()
    }

    #[test]
    fn a_malformed_or_unrelated_file_is_refused_not_panicked_on() {
        assert!(matches!(from_json("not json"), Err(ImportError::Json(_))));
        assert!(matches!(from_json("{}"), Err(ImportError::Invalid(_))));
    }

    #[test]
    fn the_tree_is_group_over_object_type_over_its_own_actions_and_links() {
        let index = from_json(&fixture()).unwrap();
        let tree = index.tree();
        let names: Vec<&str> = tree
            .iter()
            .map(|n| match n {
                ModelNode::Folder { name, .. } => name.as_str(),
                _ => panic!("expected a folder"),
            })
            .collect();
        assert_eq!(names, vec!["Billing", "CRM", "(ungrouped)"], "sorted by name, ungrouped last");

        let object_types = |folder: &str| -> Vec<&ModelNode> {
            let ModelNode::Folder { children, .. } = tree.iter().find(|n| matches!(n, ModelNode::Folder { name, .. } if name == folder)).unwrap() else { unreachable!() };
            children.iter().collect()
        };
        let billing = object_types("Billing");
        assert_eq!(billing.len(), 1, "just Order — its four actions are nested under it, not siblings of it");
        let ModelNode::Resource { name, id, children: order_children, .. } = billing[0] else { panic!("expected a resource") };
        assert_eq!((name.as_str(), id.as_str()), ("Order", "ot.order"));
        // Its four actions, plus the same link Customer has — the many side of it too.
        let child_names: Vec<&str> = order_children
            .iter()
            .map(|c| match c {
                ModelNode::Resource { name, .. } | ModelNode::Link { name, .. } => name.as_str(),
                ModelNode::Folder { .. } => panic!("expected an action or a link"),
            })
            .collect();
        assert_eq!(child_names, vec!["Close Order", "Create Order", "Delete Order", "Recalculate", "→ Customer"], "sorted by name, the link last");

        let crm = object_types("CRM");
        let ModelNode::Resource { name: cname, children: customer_children, .. } = crm[0] else { panic!("expected a resource") };
        assert_eq!(cname, "Customer");
        assert!(matches!(&customer_children[0], ModelNode::Link { name, .. } if name == "→ Order"), "Customer's own link to Order, nested under it");

        let ungrouped = object_types("(ungrouped)");
        assert!(matches!(ungrouped[0], ModelNode::Resource { name, .. } if name == "Loose"));
    }

    #[test]
    fn a_link_type_only_shows_up_once_both_its_object_types_are_placed() {
        let index = from_json(&fixture()).unwrap();
        let none: HashSet<&str> = HashSet::new();
        let from_customer = index.connections("ot.customer", &none);
        assert!(from_customer.iter().any(|e| e.via == Via::Line(RelationKind::LinkType) && e.to == "ot.order"), "the link is there before anything else is placed");

        let mut placed = HashSet::new();
        placed.insert("ot.order");
        assert!(index.connections("ot.customer", &placed).iter().all(|e| e.via != Via::Line(RelationKind::LinkType)), "once the other end is already on the diagram, expanding stops offering it again");
    }

    #[test]
    fn an_action_s_rules_resolve_to_the_precise_verb_and_a_function_rule_falls_back_honestly() {
        let index = from_json(&fixture()).unwrap();
        let none: HashSet<&str> = HashSet::new();
        let verb = |action_id: &str| -> Vec<(Via, String)> {
            index.connections(action_id, &none).into_iter().filter(|e| e.from == action_id).map(|e| (e.via, e.to.clone())).collect()
        };
        // An action is known by its RID, as everything is — not by the API name it is called by.
        assert_eq!(verb("at.create-order"), vec![(Via::Line(RelationKind::Creates), "ot.order".to_string())]);
        assert_eq!(verb("at.close-order"), vec![(Via::Line(RelationKind::Modifies), "ot.order".to_string())]);
        assert_eq!(verb("at.delete-order"), vec![(Via::Line(RelationKind::Deletes), "ot.order".to_string())]);
        assert!(verb("createOrder").is_empty(), "the API name names nothing");
        assert_eq!(
            verb("at.recalc"),
            vec![(Via::Line(RelationKind::Calls), "ri.function-registry.main.function.abc".to_string()), (Via::Line(RelationKind::Modifies), "ot.order".to_string())],
            "a bare function rule still gets the honest fallback to the object type Foundry declared it affects"
        );
        assert_eq!(index.kind_of("ri.function-registry.main.function.abc", Via::Line(RelationKind::Calls)), ShapeKind::Function);
    }

    #[test]
    fn placing_a_resource_carries_its_real_properties() {
        let index = from_json(&fixture()).unwrap();
        let mut doc = Document::default();
        let id = index.place(&mut doc, "ot.customer").unwrap();
        let el = doc.element(id).unwrap();
        assert_eq!(el.display(), "Customer");
        assert_eq!(el.properties.len(), 2);
        assert!(el.properties.iter().any(|p| p.name == "Name" && p.title));
    }

    /// The fixture, with what a real export says in words: a description on an object type,
    /// on one of its properties and on the link, and the object type's aliases.
    fn described_fixture() -> String {
        fixture()
            .replace(r#""displayMetadata": {"displayName": "Customer", "pluralDisplayName": "Customers"},"#, r#""displayMetadata": {"displayName": "Customer", "pluralDisplayName": "Customers", "description": "Someone who buys."}, "aliases": ["Client", "Account"],"#)
            .replace(r#"{"displayName": "Name", "visibility": "PROMINENT"}"#, r#"{"displayName": "Name", "visibility": "PROMINENT", "description": "As it is printed on an invoice."}"#)
            .replace(r#""description": null,"#, r#""rid": "ri.ontology.main.relation.co", "description": "Connects a customer to every order that customer has placed with us.","#)
    }

    #[test]
    fn a_link_s_description_is_a_fact_on_its_sheet_and_never_a_label_on_the_line() {
        let index = from_json(&described_fixture()).unwrap();
        let edge = index.find_link("ot.customer", "ot.order").unwrap();
        assert_eq!(edge.center_label, None, "an export gives a line no label in the middle");
        let mut doc = Document::on(crate::ontology::View::Ontology);
        let (c, o) = (index.place(&mut doc, "ot.customer").unwrap(), index.place(&mut doc, "ot.order").unwrap());
        let rel = doc.connect(RelationKind::LinkType, c, o).unwrap();
        apply_link_notation(&mut doc, rel, &edge);
        let r = doc.relation(rel).unwrap();
        assert_eq!((r.tail_label.as_deref(), r.head_label.as_deref()), (Some("orders"), Some("customer")), "the API name at each end is still a label");
        assert_eq!(r.facts.get("description").map(String::as_str), Some("Connects a customer to every order that customer has placed with us."));
        assert_eq!(r.facts.get("rid").map(String::as_str), Some("ri.ontology.main.relation.co"));
        for node in [crate::model::Node::Tail, crate::model::Node::Centre, crate::model::Node::Head] {
            assert!(!r.caption(node).is_some_and(|c| c.contains("Connects")), "nothing written along the line is the description: {:?}", r.caption(node));
        }
        assert_eq!(r.caption(crate::model::Node::Centre), None, "and the middle of the line is bare");
    }

    #[test]
    fn a_shape_is_placed_with_its_description_and_aliases_and_a_newer_export_s_are_a_difference() {
        let index = from_json(&described_fixture()).unwrap();
        let mut doc = Document::default();
        let id = index.place(&mut doc, "ot.customer").unwrap();
        let el = doc.element_mut(id).unwrap();
        assert_eq!(el.description.as_deref(), Some("Someone who buys."));
        assert_eq!(el.aliases, ["Client", "Account"]);
        assert_eq!(el.properties.iter().find(|p| p.name == "Name").unwrap().description.as_deref(), Some("As it is printed on an invoice."));
        let defined = index.definition("ot.customer").unwrap();
        assert!(defined.differences(el).is_empty(), "as the export has it");

        // A shape drawn from an export that said none of it: each is listed, by name.
        let before = from_json(&fixture()).unwrap();
        let mut old = Document::default();
        let id = before.place(&mut old, "ot.customer").unwrap();
        let el = old.element_mut(id).unwrap();
        el.properties[0].description = Some("written here".into());
        let said: Vec<String> = defined.differences(el).into_iter().map(|d| format!("{} {}", d.mark, d.text)).collect();
        assert_eq!(said, ["~ aliases: (none) → Client, Account", "~ description: changed", "~ Name: string — its description changed"]);
        defined.apply(el);
        assert!(defined.differences(el).is_empty());
        assert_eq!(el.properties[0].description.as_deref(), Some("written here"), "what the export does not describe keeps what was written here");
    }

    /// The fixture as Foundry would hand it over a release later: the customer has a RID
    /// that is not its id and has been renamed, its API name included; it has gained a row
    /// and its name row is now an integer; the loose type is gone; an invoice has come.
    fn later() -> String {
        fixture()
            .replace(r#""id": "ot.customer", "apiName": "Customer","#, r#""rid": "ri.ot.customer", "id": "ot.customer", "apiName": "Client","#)
            .replace(r#"{"displayName": "Customer", "pluralDisplayName": "Customers"}"#, r#"{"displayName": "Client", "pluralDisplayName": "Clients"}"#)
            .replace(
                r#"{"id": "p.name", "apiName": "name", "displayMetadata": {"displayName": "Name", "visibility": "PROMINENT"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}"#,
                r#"{"id": "p.name", "apiName": "name", "displayMetadata": {"displayName": "Name", "visibility": "PROMINENT"}, "status": {"type": "active"}, "baseType": {"type": "INTEGER"}},
                   {"id": "p.email", "apiName": "email", "displayMetadata": {"displayName": "Email", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}"#,
            )
            .replace(r#""id": "ot.loose", "apiName": "Loose","#, r#""id": "ot.invoice", "apiName": "Invoice","#)
            .replace(r#"{"displayName": "Loose"}"#, r#"{"displayName": "Invoice"}"#)
    }

    #[test]
    fn everything_is_known_by_its_rid_and_an_exports_own_ids_never_leave_it() {
        let index = from_json(&later()).unwrap();
        assert!(index.defines("ri.ot.customer") && !index.defines("ot.customer"), "the id is the export's own shorthand");
        // The link names its sides by id; the edge names them by RID.
        let none: HashSet<&str> = HashSet::new();
        let link = index.connections("ri.ot.customer", &none).into_iter().find(|e| e.via == Via::Line(RelationKind::LinkType)).expect("the link still finds its one side");
        assert_eq!((link.from.as_str(), link.to.as_str()), ("ri.ot.customer", "ot.order"), "and an object type with no rid of its own is taken at its id");
        // What is placed carries the RID, saved with it: that is what it is found again by.
        let mut doc = Document::default();
        let id = index.place(&mut doc, "ri.ot.customer").unwrap();
        assert_eq!(doc.element(id).unwrap().rid.as_deref(), Some("ri.ot.customer"));
        let action = index.place(&mut doc, "at.create-order").unwrap();
        assert_eq!(doc.element(action).unwrap().rid.as_deref(), Some("at.create-order"));
        let dataset = add_opaque(&mut doc, ShapeKind::Storage, "ri.foundry.main.dataset.customers");
        assert_eq!(doc.element(dataset).unwrap().rid.as_deref(), Some("ri.foundry.main.dataset.customers"));
    }

    #[test]
    fn a_shape_differs_from_the_export_in_what_the_export_says_and_in_nothing_else() {
        let (before, after) = (from_json(&fixture()).unwrap(), from_json(&later()).unwrap());
        let mut doc = Document::default();
        let id = before.place(&mut doc, "ot.customer").unwrap();
        let el = doc.element_mut(id).unwrap();
        assert!(before.definition("ot.customer").unwrap().differences(el).is_empty(), "as placed, it is as the export has it");
        // What the export never says is the diagram's own, and no difference: where the
        // shape is, a description, a mark the export has no word for.
        (el.x, el.y) = (40.0, 9.0);
        el.properties[0].description = Some("minted by the CRM".into());
        el.properties[0].unique = true;
        assert!(before.definition("ot.customer").unwrap().differences(el).is_empty());

        // The newer export knows it by a RID; given that, it is the same resource, renamed.
        el.rid = Some("ri.ot.customer".into());
        let now = after.definition("ri.ot.customer").unwrap();
        let said: Vec<String> = now.differences(el).into_iter().map(|d| format!("{} {}", d.mark, d.text)).collect();
        assert_eq!(
            said,
            ["~ name: Customer → Client", "~ api name: Customer → Client", "~ plural: Customers → Clients", "~ Name: string → integer", "+ Email: string"],
            "in the order the properties dialog reads"
        );
        now.apply(el);
        assert!(now.differences(el).is_empty(), "taken, it is up to date");
        assert_eq!((el.label.as_str(), el.x, el.y), ("Client", 40.0, 9.0));
        assert_eq!(el.properties.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Id", "Name", "Email"]);
        assert_eq!((el.properties[0].description.as_deref(), el.properties[0].unique), (Some("minted by the CRM"), true), "what was written here is kept on the row");

        // A row drawn by hand is one the export does not have: listed, and gone if taken.
        el.properties.push(Property::new("nickname"));
        assert_eq!(now.differences(el), [Difference { mark: '-', text: "nickname: string".into() }]);
    }

    #[test]
    fn two_exports_are_compared_by_rid_so_a_renamed_type_changed_and_did_not_come_and_go() {
        let before = from_json(&fixture().replace(r#""id": "ot.customer","#, r#""rid": "ri.ot.customer", "id": "ot.customer","#)).unwrap();
        let after = from_json(&later()).unwrap();
        let changes = after.changes_since(&before);
        assert_eq!(changes.added, ["Invoice · Object Type"]);
        assert_eq!(changes.changed, ["Client · Object Type"], "renamed, API name and all: the same RID, so the same type");
        assert_eq!(changes.removed, ["Loose · Object Type"]);
        assert_eq!((changes.connections_added, changes.connections_removed), (0, 0), "every connection still joins the same two RIDs");
        assert_eq!(changes.in_short(), "1 new, 1 changed, 1 gone");
        assert!(after.changes_since(&after).is_empty(), "and an export read twice changed nothing");
        assert_eq!(after.changes_since(&after).in_short(), "nothing changed");
    }

    #[test]
    fn only_a_shape_with_a_rid_of_a_kind_an_export_defines_can_be_gone_from_it() {
        let (before, after) = (from_json(&fixture()).unwrap(), from_json(&later()).unwrap());
        let mut doc = Document::default();
        let loose = before.place(&mut doc, "ot.loose").unwrap();
        let order = before.place(&mut doc, "ot.order").unwrap();
        let by_hand = doc.add(ShapeKind::ObjectType, "Loose", 0.0, 0.0);
        let dataset = add_opaque(&mut doc, ShapeKind::Storage, "ri.foundry.main.dataset.retired");
        let gone = |index: &Index, id| index.gone(doc.element(id).unwrap());
        assert!(gone(&before, loose).is_none() && gone(&before, order).is_none());
        assert_eq!(gone(&after, loose), Some(GONE), "defined before, and not any more");
        assert!(gone(&after, order).is_none(), "still defined");
        assert!(gone(&after, by_hand).is_none(), "no RID: drawn by hand, and nobody's to judge");
        assert!(gone(&after, dataset).is_none(), "an export only ever points at a dataset — it has no say in whether one exists");
        assert!(GONE.contains(":import") && GONE.len() > 80, "the reason says what to do about it");
    }

    #[test]
    fn a_long_api_name_prefers_a_vertical_line_and_a_long_description_does_not() {
        let short = plain_edge(Via::Line(RelationKind::LinkType), "a".into(), "b".into());
        assert!(!short.prefers_vertical(), "short or absent labels fit a horizontal gutter fine");

        let mut described = short.clone();
        described.facts.insert("description".into(), "Connects a purchase order to the individual tagged assets acquired under its expected hardware commitment.".into());
        assert!(!described.prefers_vertical(), "a description is not a label: it takes no room on the diagram");

        let mut long_end = short.clone();
        long_end.tail_label = Some("acquiringPurchaseOrderIdentifier".into());
        assert!(long_end.prefers_vertical(), "a long API name is enough");
    }

    #[test]
    fn a_datasource_is_a_reference_to_a_dataset_and_never_a_kind_of_line() {
        let index = from_json(&fixture()).unwrap();
        let none: HashSet<&str> = HashSet::new();
        let backing: Vec<&Edge> = index.connections("ot.customer", &none).into_iter().filter(|e| e.via == Via::Reference).collect();
        assert_eq!(backing.len(), 1, "Customer has the one datasource");
        assert_eq!((backing[0].from.as_str(), backing[0].to.as_str()), ("ot.customer", "ri.foundry.main.dataset.customers"), "the object type refers; the dataset is referred to");
        let kind = index.kind_of(&backing[0].to, Via::Reference);
        assert_eq!(kind, ShapeKind::Dataset, "what backs an object type in Foundry is a dataset");
        assert_eq!(index.display_name(&backing[0].to), "customers", "named by the legible end of its rid");
        // The ontology is asked, not told: this is only a reference because the rules say an
        // object type refers to a dataset — and, for the same pair, pass no line.
        assert!(crate::ontology::refers(ShapeKind::ObjectType, kind).is_ok());
        let mut doc = Document::default();
        let id = add_opaque(&mut doc, kind, &backing[0].to);
        assert_eq!(doc.element(id).map(|e| (e.kind, e.display())), Some((ShapeKind::Dataset, "customers".to_string())));
    }
}
