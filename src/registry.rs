//! The workbench's element registry: read every diagram file under a workbench root once,
//! and compile a single cross-diagram index of every distinct element — a model's own tree
//! holds every element once, and a diagram merely places some of them. `ui::workbench` shows
//! this as an "elements" section, browsable and pickable, under the real folder tree; `App`'s
//! `e` (expand) reads its edges the same way it already reads a Foundry import's, through the
//! shared `foundry_import::Edge` currency — nothing downstream of "here is a `Vec<Edge>`"
//! needs to know whether it came from one Foundry export or many diagrams.
//!
//! A file is a workspace, a workspace is tabs, and an architecture tab is five diagrams, one
//! a layer: every layer of every tab is read. What two things on one layer have to do with
//! each other is a line, and becomes an edge of that line's kind; what a thing has to do with
//! one on the layer beneath is a reference (`Element.refs`), and becomes an edge that says so
//! (`Via::Reference`) — the registry never turns a reference into a kind of line, because
//! there is no such line. And what a thing has to do with the box it is drawn in is said by
//! where it is: an edge that says that (`Via::Within`), from the thing to the box it is
//! directly in, so that `e` can draw the nesting again on another diagram.
//!
//! The edges of two diagrams are added together, and for a line that is all there is to
//! do: one diagram draws a link the other leaves out. A nesting is different, because a
//! thing is in one box of a kind — a task is one role's — so two diagrams that draw it in
//! two say two things that cannot both be so. The registry keeps each nesting with the
//! file that draws it ([`Nesting`]) and [`Registry::elsewhere`] is the one place that
//! disagreement is judged; `:lint` lists what it finds, and refuses nothing.
//!
//! Identity, decided once here ([`Key::of`]): a shape that carries a RID — one that came out
//! of a Foundry export — is that resource and nothing else, whatever it has since been
//! called. Only a shape with none is known by name: its `api_name` or, failing that, its
//! display name — always namespaced by `ShapeKind`, so a `Customer` object type and an
//! unrelated `Customer` entity are never folded into one. A RID is never matched to a name:
//! a hand-drawn `Customer` and the export's `Customer` are two entries until somebody gives
//! the first the RID. Two diagrams that disagree about one entry's own properties are
//! resolved silently here — the sighting with the most properties wins, first seen breaks a
//! tie — since that drift is not the "resolve the conflict" this module means: only a fresh
//! ontology `:import` that says a resource differently from how it is drawn gets the
//! interactive resolution ([`Conflict`], `ui::conflictpick`). What an export defines and
//! nothing draws is not a conflict at all — [`Registry::absorb`] adds it as a real `Entry`,
//! `seen_in: 0`, so it appears in the workbench's elements with nothing drawn yet.
//!
//! A frame is read differently from a layer: it re-presents the model and adds nothing to
//! it. Its shapes make no entries and its lines no edges; a shape on it that the layers
//! have is counted as one more diagram that draws that thing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::foundry_import::{Difference, Edge, Index, Via};
use crate::model::{Document, Element, ElementId, Property, Status};
use crate::ontology::{ShapeKind, View};
use crate::persistence;
use crate::workbench::Node;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ident {
    Rid(String),
    Api(String),
    Name(String),
}

/// An element's identity across every diagram in a workbench — see the module doc for why
/// this is the RID where there is one and `api_name`-or-name where there is not, namespaced
/// by kind.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub kind: ShapeKind,
    pub ident: Ident,
}

impl Key {
    pub fn of(e: &Element) -> Key {
        let ident = match (e.rid.as_deref(), e.api_name.as_deref()) {
            (Some(r), _) if !r.is_empty() => Ident::Rid(r.to_string()),
            (_, Some(a)) if !a.is_empty() => Ident::Api(a.to_string()),
            _ => Ident::Name(e.display()),
        };
        Key { kind: e.kind, ident }
    }

    /// A stable string form — what a `foundry_import::Edge`'s `from`/`to` hold, and what
    /// `App` knows a shape on the diagram as. A RID is its own token, bare: that is what
    /// the export's edges name too, so a line drawn in one diagram and a link the export
    /// defines meet at the same two ends, and `e` can read both at once. Anything known
    /// only by name is spelt so that it can never be mistaken for a RID.
    pub fn token(&self) -> String {
        let (form, ident) = match &self.ident {
            Ident::Rid(r) => return r.clone(),
            Ident::Api(a) => ("api", a.as_str()),
            Ident::Name(n) => ("name", n.as_str()),
        };
        format!("registry:{}:{form}:{ident}", self.kind.slug())
    }
}

/// What a shape says of the thing it draws, apart from where and how it is drawn: what the
/// registry keeps of an entry, and what [`Registry::place`] puts on a shape brought in.
/// Two shapes that are one thing say the same; where they do not, one of the two diagrams
/// is out of date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub rid: Option<String>,
    pub api_name: Option<String>,
    pub properties: Vec<Property>,
    pub status: Status,
    pub facts: std::collections::BTreeMap<String, String>,
    pub tags: std::collections::BTreeMap<String, String>,
}

impl Said {
    pub fn of(e: &Element) -> Said {
        // A RID or an API name of nothing is none: the properties dialog leaves "" behind.
        let some = |s: &Option<String>| s.clone().filter(|s| !s.is_empty());
        Said { rid: some(&e.rid), api_name: some(&e.api_name), properties: e.properties.clone(), status: e.status, facts: e.facts.clone(), tags: e.tags.clone() }
    }

    /// Make `e` say this: the one place a shape is given what another says.
    pub fn put_on(&self, e: &mut Element) {
        e.rid = self.rid.clone();
        e.api_name = self.api_name.clone();
        e.properties = self.properties.clone();
        e.status = self.status;
        e.facts = self.facts.clone();
        e.tags = self.tags.clone();
    }

    /// What two differ in, by the names the properties dialog gives them.
    pub fn differs_in(&self, other: &Said) -> Vec<&'static str> {
        let mut out = Vec::new();
        for (differs, what) in [(self.rid != other.rid, "rid"), (self.api_name != other.api_name, "api name"), (self.properties != other.properties, "properties"), (self.status != other.status, "status"), (self.facts != other.facts, "facts"), (self.tags != other.tags, "tags")] {
            if differs {
                out.push(what);
            }
        }
        out
    }
}

/// One thing two shapes that are one thing say differently: what it is — `rid`, a fact's
/// key, `tag owner`, `property id` — and what each says of it, blank where it says nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Differs {
    pub what: String,
    pub here: String,
    pub there: String,
}

impl Said {
    /// This, and whatever `other` says that this says nothing of: a RID or an API name
    /// where this has none, a fact or a tag under a key this has not, a property of a name
    /// this has not. Where both speak, this one's is kept. What a merge puts on every
    /// diagram's shape — nothing any of them says is lost but what this one says otherwise.
    pub fn filled_from(&self, other: &Said) -> Said {
        let mut out = self.clone();
        out.rid = out.rid.or(other.rid.clone());
        out.api_name = out.api_name.or(other.api_name.clone());
        for (k, v) in &other.facts {
            out.facts.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for (k, v) in &other.tags {
            out.tags.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for p in &other.properties {
            if !out.properties.iter().any(|mine| mine.name == p.name) {
                out.properties.push(p.clone());
            }
        }
        out
    }

    /// What two differ in, item by item, in the order the properties dialog has them:
    /// `self` is the shape here, `other` the existing one. Where [`Said::differs_in`] says
    /// *facts*, this says which fact and what each has — what converting would change, and
    /// what using this one everywhere would. A property is named and not taken apart: it
    /// is said to be drawn, or drawn another way.
    pub fn differences(&self, other: &Said) -> Vec<Differs> {
        let mut out = Vec::new();
        let mut note = |what: String, here: Option<String>, there: Option<String>| {
            if here != there {
                out.push(Differs { what, here: here.unwrap_or_default(), there: there.unwrap_or_default() });
            }
        };
        note("rid".into(), self.rid.clone(), other.rid.clone());
        note("api name".into(), self.api_name.clone(), other.api_name.clone());
        note("status".into(), Some(self.status.name().to_string()), Some(other.status.name().to_string()));
        let keys = |a: &std::collections::BTreeMap<String, String>, b: &std::collections::BTreeMap<String, String>| a.keys().chain(b.keys()).cloned().collect::<std::collections::BTreeSet<String>>();
        for k in keys(&self.facts, &other.facts) {
            note(k.clone(), self.facts.get(&k).cloned(), other.facts.get(&k).cloned());
        }
        for k in keys(&self.tags, &other.tags) {
            note(format!("tag {k}"), self.tags.get(&k).cloned(), other.tags.get(&k).cloned());
        }
        let mut names: Vec<&str> = Vec::new();
        for p in self.properties.iter().chain(&other.properties) {
            if !names.contains(&p.name.as_str()) {
                names.push(&p.name);
            }
        }
        for name in names {
            let (mine, theirs) = (self.properties.iter().find(|p| p.name == name), other.properties.iter().find(|p| p.name == name));
            let says = |p: Option<&Property>, other: Option<&Property>| p.map(|p| if other.is_some() { format!("{} — drawn another way", p.base_type.name()) } else { p.base_type.name().to_string() });
            if mine != theirs {
                note(format!("property {name}"), says(mine, theirs), says(theirs, mine));
            }
        }
        out
    }
}

/// Whether `e` draws the thing a shape of `kind` known as `key` and called `name` draws:
/// the same kind, and the same identity or the same name — what
/// [`Registry::drawn_otherwise`] takes for a namesake.
fn namesake(e: &Element, kind: ShapeKind, key: &Key, name: &str) -> bool {
    e.kind == kind && (Key::of(e) == *key || e.display() == name)
}

/// Make every namesake in `doc` say `said` — the other way round from `:convert`, which
/// makes one shape say what the workbench says. How many were changed: one that says it
/// already is left alone, so a diagram nothing differs in is not touched.
pub fn make_say(said: &Said, kind: ShapeKind, key: &Key, name: &str, doc: &mut Document) -> usize {
    let mut changed = 0;
    for e in doc.elements.iter_mut().filter(|e| namesake(e, kind, key, name)) {
        if Said::of(e) != *said {
            said.put_on(e);
            changed += 1;
        }
    }
    changed
}

/// The same, for a diagram file that is not open: read, every namesake on every layer of
/// every tab made to say it, and written back — only if something in it changed.
pub fn rewrite_saying(said: &Said, kind: ShapeKind, key: &Key, name: &str, path: &Path) -> Result<usize, String> {
    let mut ws = persistence::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let changed: usize = ws.tabs.iter_mut().flat_map(|t| &mut t.layers).map(|doc| make_say(said, kind, key, name, doc)).sum();
    if changed > 0 {
        persistence::save(&ws, path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(changed)
}

/// What is said of a shape that another diagram of the workbench draws differently — by
/// `:lint`, the problems list and the footer, in the same words.
pub const DRAWN_OTHERWISE: &str = "the workbench already has a shape of this kind and name, and it is drawn there with other properties, facts, tags, status or RID — a thing is drawn the same in every diagram: take the existing shape (c, :convert), merge the two into every diagram (m), make the other diagrams say what this one says (p), or rename this one if it is another thing";

/// A shape of the workbench that a shape on a diagram is the namesake of and does not
/// agree with: what the existing one says, what the two differ in, and the files that draw
/// it so — none where only the workbench's export defines it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Otherwise {
    pub said: Said,
    pub differs_in: Vec<&'static str>,
    /// The same, item by item: what this shape says and what the existing one says.
    pub differences: Vec<Differs>,
    /// Every way another diagram draws it that is not this shape's, the existing one
    /// first: what a merge fills this shape's gaps from.
    pub drawn: Vec<Said>,
    pub files: Vec<PathBuf>,
}

/// One distinct element, as the registry currently understands it — the representative data
/// is whichever sighting had the most properties (the most complete definition), first seen
/// breaking a tie. `seen_in` is how many diagrams draw it at all — shown in the workbench row
/// so more than one is a visible hint that it might be worth checking for drift by hand.
/// `seen_paths` is the coarser, file-level twin of that count — every distinct *file* (not
/// tab, and not layer) it turns up in, for `g/`'s "which diagrams have this" to open straight
/// from, the same granularity `App::workbench_open_diagram` already opens at.
#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    pub name: String,
    pub rid: Option<String>,
    pub api_name: Option<String>,
    pub properties: Vec<Property>,
    pub status: Status,
    /// What the shape carries by its kind's keys, and its tags: every diagram's put
    /// together, the first to say a key keeping it — as silently as the properties are.
    pub facts: std::collections::BTreeMap<String, String>,
    pub tags: std::collections::BTreeMap<String, String>,
    pub seen_in: usize,
    pub seen_paths: Vec<PathBuf>,
    /// What each file says of it, a file once for each different thing it says, in the
    /// order read. The fields above are these put together; this is for asking whether a
    /// shape agrees with the diagrams that draw the same thing ([`Registry::drawn_otherwise`]).
    pub drawn: Vec<(PathBuf, Said)>,
}

impl Entry {
    /// Make a shape this entry: its name and everything the workbench says of it. The
    /// one place a shape is given an entry — one brought in ([`Registry::place`]) and one
    /// already drawn that is named for it (a frame's completion) say the same.
    pub fn put_on(&self, el: &mut Element) {
        el.label = self.name.clone();
        el.properties = self.properties.clone();
        el.rid = self.rid.clone();
        el.api_name = self.api_name.clone();
        el.status = self.status;
        el.facts = self.facts.clone();
        el.tags = self.tags.clone();
    }

    /// Whether a `g/` query names this entry — its label, its kind, its `api_name`, or one
    /// of its properties' names or `api_name`s, so "which diagrams touch `orderId`" answers
    /// with the object type that has it, not just an entry literally called `orderId`.
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return false;
        }
        self.name.to_ascii_lowercase().contains(&q)
            || self.key.kind.name().to_ascii_lowercase().contains(&q)
            || self.api_name.as_deref().is_some_and(|a| a.to_ascii_lowercase().contains(&q))
            || self.properties.iter().any(|p| p.name.to_ascii_lowercase().contains(&q) || p.api_name.as_deref().is_some_and(|a| a.to_ascii_lowercase().contains(&q)))
    }
}

/// What is said of a shape two diagrams draw in two boxes of one kind — by `:lint` and by
/// `--check` on a workbench, in the same words. One sentence for every kind of box: which
/// boxes and which files are said beside it.
pub const CONTRADICTED: &str = "two diagrams of this workbench draw this shape in different boxes of the same kind, and a shape is in one box of a kind — move it into the same box in both diagrams, or out of the box in one of them";

/// One thing the diagrams of a workbench draw in boxes that cannot all be right: what it
/// is called, and each place it is drawn that some other place contradicts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disagreement {
    pub thing: String,
    pub places: Vec<Place>,
}

impl Disagreement {
    /// The disagreement in a line, as `--check` prints it: the thing, and each box it is
    /// drawn in once, in the order they are met. The one place the line is put together
    /// — a portfolio's review carries it word for word (`ontology::review::CARRIED_BETWEEN`).
    pub fn line(&self) -> String {
        let mut boxes: Vec<&str> = Vec::new();
        for p in &self.places {
            if !boxes.contains(&p.boundary.as_str()) {
                boxes.push(&p.boundary);
            }
        }
        let boxes: Vec<String> = boxes.iter().map(|b| format!("in {b}")).collect();
        format!("position: {} is drawn {}", self.thing, boxes.join(" and "))
    }
}

/// Where one diagram draws a thing: the box by name, the file, and the tab and the layer
/// of it. The tab and the layer are what a reader opens the file at — a file of five
/// layers was named and the reader left to find which of them drew the box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub boundary: String,
    pub path: PathBuf,
    pub tab: String,
    pub layer: String,
}

/// One diagram's drawing of a thing directly in a box: both by token, the file, and the
/// tab and the layer of the file it is drawn on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nesting {
    pub thing: String,
    pub boundary: String,
    pub path: PathBuf,
    pub tab: String,
    pub layer: String,
}

#[derive(Default)]
pub struct Registry {
    pub entries: HashMap<Key, Entry>,
    pub edges: Vec<Edge>,
    /// The type groups of the workbench's export, each with the tokens of the object types
    /// in it — how the elements section files object types. Empty with no export: nothing
    /// drawn says which group a type is in, so only the export can.
    pub groups: Vec<(String, Vec<String>)>,
    /// (action, object type) by token, for every action the export says manages one. What
    /// the diagrams draw of the same is in `edges`; [`Registry::actions_of`] reads both.
    pub managed: Vec<(String, String)>,
    /// The diagram files marked deprecated, by path — read off each file as it is compiled,
    /// so the panel can say so on a row without opening the file a second time.
    pub deprecated: HashSet<PathBuf>,
    /// The diagram files a review did not approve (`Workspace::not_approved`), by path.
    /// Nothing they draw is in `entries`, `edges` or `nestings`: a diagram that was
    /// turned down says nothing of the model until it is reviewed again. The panel lists
    /// them apart, under the files and over the shapes.
    pub not_approved: HashSet<PathBuf>,
    /// Where each diagram file is in being reviewed (`Workspace::review_state`), read off
    /// the file as it is compiled: what the panel files it under, or marks its row with.
    /// A file that would not load is not here.
    pub reviews: HashMap<PathBuf, crate::model::ReviewState>,
    /// Where each folder's review of its portfolio is (`model::PortfolioReview`), by the
    /// folder's path: read off the folder's own file as the workbench is compiled, for
    /// the panel to mark the folder's row with. A folder whose review is not begun, or
    /// whose file does not read, is not here.
    pub folder_reviews: HashMap<PathBuf, crate::model::ReviewState>,
    /// What kinds of diagram each file holds — architecture, frame, freeform — one for each
    /// kind of tab in it, in the file's own order: read off the file as it is compiled, as
    /// `deprecated` is, so the panel can mark a row without opening the file again. A file
    /// that would not load is not here, and its row is not marked.
    pub kinds: HashMap<PathBuf, Vec<&'static str>>,
    /// Every nesting the diagrams draw, each with the file that draws it. The `Via::Within`
    /// edges are these with the file left off; an edge is for drawing a nesting again, and
    /// this is for asking which diagram said it.
    pub nestings: Vec<Nesting>,
    /// How the entries are filed, worked out once and asked many times ([`Filing`]).
    pub(crate) filing: std::cell::OnceCell<Filing>,
}

/// The entries filed for the workbench's panel: which actions are under which object type,
/// and which object types are in which type group — by `Key`, so that asking is a lookup.
///
/// Worked out once for a registry, on first asking. The panel asks on every frame it draws,
/// which with the mouse moving is every few milliseconds; answered by searching the entries
/// each time, a real ontology — a couple of thousand types — took over a second a frame, and
/// the pointer's tint trailed the pointer by as long.
#[derive(Default)]
pub(crate) struct Filing {
    /// An object type's actions, in no order.
    actions: HashMap<Key, Vec<Key>>,
    /// Every action that is under some object type.
    nested: HashSet<Key>,
    /// The export's type groups, in its order, each with what it holds.
    groups: Vec<(String, HashSet<Key>)>,
}

impl Registry {
    /// Linear, not a second index keyed by token — the registry is at most a few hundred
    /// distinct elements, and a token round-trips through a plain string anywhere this app
    /// already threads a raw Foundry id, so there is no format to keep in sync by parsing it
    /// back into a `Key` as well.
    pub fn by_token(&self, token: &str) -> Option<&Entry> {
        self.entries.values().find(|e| e.key.token() == token)
    }

    /// The boxes the diagrams draw `thing` in, nearest first: the ones it is directly in,
    /// then the ones those are in. What `e` asks before it puts a shape down beside a box.
    pub fn boxes_of(&self, thing: &str) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        // Asked of the thing first, then of each box found, in the order found.
        for asked in 0.. {
            let from = match asked {
                0 => thing.to_string(),
                _ => match found.get(asked - 1) {
                    Some(b) => b.clone(),
                    None => break,
                },
            };
            for n in self.nestings.iter().filter(|n| n.thing == from) {
                if n.boundary != thing && !found.contains(&n.boundary) {
                    found.push(n.boundary.clone());
                }
            }
        }
        found
    }

    /// Whether some diagram draws `inner` inside `outer`, at any depth.
    pub fn within(&self, inner: &str, outer: &str) -> bool {
        self.boxes_of(inner).iter().any(|b| b == outer)
    }

    /// The diagrams that contradict `thing`, of kind `inside`, being drawn directly in
    /// `boundary`, a box of kind `kind`: each draws it directly in another box of that kind,
    /// and neither box is inside the other. `but` is a file not to ask — the one the drawing
    /// being judged is saved as, which says on disk whatever it said when it was last written.
    ///
    /// The one place two diagrams are found to disagree. Only where a thing of that kind is
    /// in one box of the kind (`ontology::holds_alone`); a thing drawn in no box in one
    /// diagram says nothing there, and is contradicted by nothing.
    pub fn elsewhere(&self, thing: &str, inside: ShapeKind, boundary: &str, kind: ShapeKind, but: Option<&Path>) -> Vec<&Nesting> {
        if !crate::ontology::holds_alone(kind, inside) {
            return Vec::new();
        }
        self.nestings
            .iter()
            .filter(|n| n.thing == thing && n.boundary != boundary && but != Some(n.path.as_path()))
            .filter(|n| self.by_token(&n.boundary).is_some_and(|b| b.key.kind == kind))
            .filter(|n| !self.within(boundary, &n.boundary) && !self.within(&n.boundary, boundary))
            .collect()
    }

    /// The existing shape of the workbench that `e` is the namesake of — same kind, same
    /// name, or the same thing by its key — and says otherwise than, if there is one. `but`
    /// is a file not to ask: the one the diagram being judged is saved as.
    ///
    /// The one place it is judged that a thing is drawn twice. A hand-drawn shape is known
    /// by its kind and name ([`Key::of`]), so two diagrams that draw `Encore` the system
    /// draw one thing — and where they said different things of it the registry kept the
    /// fuller and said nothing, so the diagrams drifted with nobody told. A shape of the
    /// export's name with no RID is asked too: it is that shape until it is renamed, and
    /// converting it is how it is given the RID. A shape that has a RID is the export's to
    /// judge ([`Conflict`]) wherever only the export defines it.
    ///
    /// Of several that differ, the existing one is the fullest — most properties, first
    /// read — as the registry's own choice is.
    pub fn drawn_otherwise(&self, e: &Element, but: Option<&Path>) -> Option<Otherwise> {
        let name = e.display();
        if e.kind.is_sketch() || name.trim().is_empty() {
            return None;
        }
        let (key, mine) = (Key::of(e), Said::of(e));
        let mut namesakes: Vec<&Entry> = self.entries.values().filter(|n| n.key.kind == e.kind && (n.key == key || n.name == name)).collect();
        // The entries are in no order, and which is found first must not change by the run.
        namesakes.sort_by_key(|n| n.key.token());
        let mut found: Vec<(Option<&Path>, Said)> = Vec::new();
        for n in namesakes {
            found.extend(n.drawn.iter().filter(|(path, said)| but != Some(path.as_path()) && *said != mine).map(|(path, said)| (Some(path.as_path()), said.clone())));
            if n.drawn.is_empty() && mine.rid.is_none() {
                let defined = Said { rid: n.rid.clone(), api_name: n.api_name.clone(), properties: n.properties.clone(), status: n.status, facts: n.facts.clone(), tags: n.tags.clone() };
                if defined != mine {
                    found.push((None, defined));
                }
            }
        }
        let mut fullest: Option<&Said> = None;
        for (_, said) in &found {
            if fullest.is_none_or(|f| said.properties.len() > f.properties.len()) {
                fullest = Some(said);
            }
        }
        let said = fullest?.clone();
        let mut files: Vec<PathBuf> = Vec::new();
        for path in found.iter().filter_map(|(path, _)| *path) {
            if !files.iter().any(|f| f == path) {
                files.push(path.to_path_buf());
            }
        }
        let mut drawn = vec![said.clone()];
        for (_, other) in &found {
            if !drawn.contains(other) {
                drawn.push(other.clone());
            }
        }
        Some(Otherwise { differs_in: mine.differs_in(&said), differences: mine.differences(&said), drawn, said, files })
    }

    /// Every disagreement between the workbench's files, as they are saved: each thing
    /// once, in the order it is first met, with every place that some other place
    /// contradicts. [`Registry::elsewhere`] asked of every nesting — nothing is judged here.
    pub fn disagreements(&self) -> Vec<Disagreement> {
        let name = |token: &str| self.by_token(token).map_or_else(|| token.to_string(), |e| e.name.clone());
        let mut found: Vec<(&str, Disagreement)> = Vec::new();
        for n in &self.nestings {
            let (Some(kind), Some(inside)) = (self.by_token(&n.boundary).map(|b| b.key.kind), self.by_token(&n.thing).map(|t| t.key.kind)) else { continue };
            if self.elsewhere(&n.thing, inside, &n.boundary, kind, Some(&n.path)).is_empty() {
                continue;
            }
            let place = Place { boundary: name(&n.boundary), path: n.path.clone(), tab: n.tab.clone(), layer: n.layer.clone() };
            match found.iter_mut().find(|(thing, _)| *thing == n.thing) {
                Some((_, d)) if d.places.contains(&place) => {}
                Some((_, d)) => d.places.push(place),
                None => found.push((&n.thing, Disagreement { thing: name(&n.thing), places: vec![place] })),
            }
        }
        found.into_iter().map(|(_, d)| d).collect()
    }

    /// Same shape as `foundry_import::Index::connections` — every edge touching `token` whose
    /// far end is not already `placed`.
    pub fn connections(&self, token: &str, placed: &HashSet<&str>) -> Vec<Edge> {
        self.edges
            .iter()
            .filter(|e| (e.from == token && e.from != e.to && !placed.contains(e.to.as_str())) || (e.to == token && e.from != e.to && !placed.contains(e.from.as_str())))
            .cloned()
            .collect()
    }

    /// Draws one entry onto `doc`, copying its representative properties — the registry's
    /// counterpart to `foundry_import::add_object_type` and friends, for a `Key` that never
    /// came from any one Foundry export.
    pub fn place(doc: &mut Document, entry: &Entry) -> ElementId {
        let id = doc.add(entry.key.kind, entry.name.clone(), 0.0, 0.0);
        if let Some(el) = doc.element_mut(id) {
            entry.put_on(el);
        }
        id
    }
}

/// An address as two of them are compared: no space round it, no `/` at its end, and
/// the scheme and host in one case.
fn address(url: &str) -> String {
    url.trim().trim_end_matches('/').to_lowercase()
}

/// A route as two are compared: from its `/`, without a query or a `/` at its end, and
/// a parameter by its place and not its name — `/orders/{id}` is `/orders/{orderId}`.
fn route(path: &str) -> String {
    let path = path.trim().split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let mut out = String::new();
    if !path.starts_with('/') {
        out.push('/');
    }
    let mut named = false;
    for c in path.chars() {
        match (c, named) {
            ('{', _) => {
                named = true;
                out.push_str("{}");
            }
            ('}', true) => named = false,
            (_, true) => {}
            (c, false) => out.push(c),
        }
    }
    out
}

/// What a diagram asks of one of its shapes, by the rule for the kind it is drawn as
/// (`ontology::same`): the route of every line of the rule's kind that ends on it and
/// has one — the path of each request. Nothing for a kind with no rule.
pub fn routes_asked(doc: &Document, id: ElementId) -> Vec<String> {
    let Some(rule) = doc.element(id).and_then(|e| crate::ontology::same(e.kind)) else { return Vec::new() };
    doc.relations.iter().filter(|r| r.to == id && r.kind == rule.asked_by).filter_map(|r| r.facts.get(rule.route)).filter(|p| !p.trim().is_empty()).cloned().collect()
}

/// Every shape of a diagram that is a thing of another kind the workbench has — an
/// external system that is an API — with that thing, and what is said of it.
pub fn own_apis<'a>(registry: &'a Registry, doc: &Document) -> Vec<(ElementId, &'a Entry, &'static str)> {
    doc.elements.iter().filter_map(|e| Some((e.id, registry.own_api(e, &routes_asked(doc, e.id))?, crate::ontology::same(e.kind)?.says))).collect()
}

/// Make a shape drawn as an external system the API it is: an API, with the API's name
/// and all the workbench says of it. Where it is drawn and its lines are left — a
/// request to an external system is a request to an API. The one place it is done.
pub fn make_own_api(api: &Entry, e: &mut Element) {
    e.kind = api.key.kind;
    api.put_on(e);
}

impl Registry {
    /// The API of the workbench that an external system is, if it is one: the API whose
    /// address the system's is — one base url under the other, so that `…/v1` with
    /// `/orders` and the bare host with `/v1/orders` are the same place — and of whose
    /// routes every route asked of the system is one. With no route asked, the two base
    /// urls have to be the same. The one place it is matched; which kinds, which fact
    /// and which line's are the ontology's to say (`ontology::same`), and are read from
    /// it — `Same::when` is this, in words, for whoever draws.
    ///
    /// Microservices reach each other at an address, and a diagram of one of them draws
    /// the other as what its code sees: software at a URL, not ours. Read into a
    /// workbench that has that service's own diagram, it is a second shape for one
    /// thing, and the request to it joins nothing. The address and the routes are what
    /// the two diagrams have in common, so they are what is matched — never the name,
    /// which each team chose.
    pub fn own_api(&self, e: &Element, asked: &[String]) -> Option<&Entry> {
        let rule = crate::ontology::same(e.kind)?;
        let at = e.facts.get(rule.at).map(|u| address(u)).filter(|u| !u.is_empty())?;
        let under = |outer: &str, inner: &str| inner == outer || inner.strip_prefix(outer).is_some_and(|rest| rest.starts_with('/'));
        let mut found: Vec<&Entry> = self
            .entries
            .values()
            .filter(|api| api.key.kind == rule.is)
            .filter(|api| {
                let Some(base) = api.facts.get(rule.at).map(|u| address(u)).filter(|u| !u.is_empty()) else { return false };
                if asked.is_empty() {
                    return base == at;
                }
                if !under(&base, &at) && !under(&at, &base) {
                    return false;
                }
                let token = api.key.token();
                let has: HashSet<String> = self
                    .edges
                    .iter()
                    .filter(|edge| edge.to == token && edge.via == Via::Line(rule.asked_by))
                    .filter_map(|edge| edge.facts.get(rule.route))
                    .map(|p| format!("{base}{}", route(p)))
                    .collect();
                asked.iter().all(|p| has.contains(&format!("{at}{}", route(p))))
            })
            .collect();
        found.sort_by(|a, b| (&a.name, &a.rid).cmp(&(&b.name, &b.rid)));
        found.into_iter().next()
    }
}

/// How many steps each thing of a model is from the nearest of `from`, by token: along
/// `edges` either way — a line, a nesting and a reference are each a step — with `from`
/// themselves at nought. What nothing joins to any of them is not in it.
///
/// What a frame asks to say which of the model's shapes are nearest what it already
/// draws. Breadth first, each edge looked at twice: the model is a few thousand edges.
pub fn steps_from<'a>(edges: impl Iterator<Item = &'a Edge>, from: impl Iterator<Item = String>) -> HashMap<String, usize> {
    let mut beside: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in edges.filter(|e| e.from != e.to) {
        beside.entry(&e.from).or_default().push(&e.to);
        beside.entry(&e.to).or_default().push(&e.from);
    }
    let mut steps: HashMap<String, usize> = from.map(|token| (token, 0)).collect();
    let mut edge: Vec<String> = steps.keys().cloned().collect();
    let mut n = 0;
    while !edge.is_empty() {
        n += 1;
        let mut next = Vec::new();
        for at in &edge {
            for far in beside.get(at.as_str()).into_iter().flatten() {
                if !steps.contains_key(*far) {
                    steps.insert(far.to_string(), n);
                    next.push(far.to_string());
                }
            }
        }
        edge = next;
    }
    steps
}

/// One resource a fresh export says differently from how the workbench draws it: which,
/// what is different, and where. A resource is one conflict however many diagrams draw it —
/// the question is whether to take what Foundry now says of it, and the answer is the same
/// for every shape that is it.
#[derive(Clone, Debug)]
pub struct Conflict {
    pub rid: String,
    pub kind: ShapeKind,
    /// What the export calls it now.
    pub name: String,
    /// What the first shape found drawn of it lacks — the diff the resolver shows. Another
    /// diagram may have drifted differently; taking the import's settles them all alike.
    pub differences: Vec<Difference>,
    /// How many shapes draw it differently, open or on disk.
    pub shapes: usize,
    /// The files that hold such a shape and are not open: what taking the import's rewrites
    /// on disk. A diagram that is open is brought up to date where it is, as an edit.
    pub files: Vec<PathBuf>,
}

/// Note, in `into`, every shape of `doc` that `index` defines and says differently — a
/// conflict the first time its resource is met, one more shape of it after. `file` is where
/// the diagram is kept, if it is not open.
pub fn note_conflicts(index: &Index, doc: &Document, file: Option<&Path>, into: &mut Vec<Conflict>) {
    for el in &doc.elements {
        let Some(defined) = el.rid.as_deref().and_then(|rid| index.definition(rid)) else { continue };
        let differences = defined.differences(el);
        if differences.is_empty() {
            continue;
        }
        let at = match into.iter().position(|c| c.rid == defined.rid) {
            Some(at) => at,
            None => {
                into.push(Conflict { rid: defined.rid.clone(), kind: defined.kind, name: defined.display_name.clone(), differences, shapes: 0, files: Vec::new() });
                into.len() - 1
            }
        };
        into[at].shapes += 1;
        if let Some(file) = file.filter(|f| !into[at].files.iter().any(|known| known == f)) {
            into[at].files.push(file.to_path_buf());
        }
    }
}

/// Bring every shape of `doc` that is one of `rids` up to date with what `index` says of
/// it. How many were changed: a shape already as the export has it is left alone, so a
/// diagram nothing differs in is not touched — and not an undo step, nor a file written.
pub fn bring_up_to_date(index: &Index, rids: &HashSet<String>, doc: &mut Document) -> usize {
    let mut changed = 0;
    for el in &mut doc.elements {
        let Some(defined) = el.rid.as_ref().filter(|rid| rids.contains(*rid)).and_then(|rid| index.definition(rid)) else { continue };
        if !defined.differences(el).is_empty() {
            defined.apply(el);
            changed += 1;
        }
    }
    changed
}

/// The same, for a diagram file that is not open: read, brought up to date on every layer
/// of every tab, and written back — only if something in it changed.
pub fn rewrite(index: &Index, rids: &HashSet<String>, path: &Path) -> Result<usize, String> {
    let mut ws = persistence::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let changed: usize = ws.tabs.iter_mut().flat_map(|t| &mut t.layers).map(|doc| bring_up_to_date(index, rids, doc)).sum();
    if changed > 0 {
        persistence::save(&ws, path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(changed)
}

impl Registry {
    /// What a resident export defines and nothing under the workbench draws: each becomes a
    /// real `Entry` — `seen_in: 0`, since it is known and not drawn — so it shows up in the
    /// workbench's elements section and is placeable (`Registry::place`) without anyone
    /// walking the tree by hand first. One that is drawn is left exactly as the diagrams
    /// have it: whether to take what the export now says of it is a [`Conflict`], asked.
    pub fn absorb(&mut self, index: &Index) {
        for d in index.defined() {
            let key = Key { kind: d.kind, ident: Ident::Rid(d.rid.clone()) };
            self.entries.entry(key.clone()).or_insert_with(|| Entry {
                key,
                name: d.display_name,
                rid: Some(d.rid),
                api_name: Some(d.api_name),
                properties: d.properties,
                status: d.status,
                facts: Default::default(),
                tags: Default::default(),
                seen_in: 0,
                seen_paths: Vec::new(),
                drawn: Vec::new(),
            });
        }
        // An export-defined entry's token is its RID, so the export's own filing names the
        // entries as it stands.
        self.groups = index.type_groups();
        self.managed = index.managed();
        // What was filed before this was filed without them.
        self.filing = Default::default();
    }

    fn filing(&self) -> &Filing {
        self.filing.get_or_init(|| {
            // What each entry is known as, once: the export and the lines both name their
            // ends by token.
            let by_token: HashMap<String, &Key> = self.entries.keys().map(|k| (k.token(), k)).collect();
            let drawn = self.edges.iter().filter(|e| crate::foundry_import::manages(e.via)).map(|e| (e.from.as_str(), e.to.as_str()));
            let mut actions: HashMap<Key, Vec<Key>> = HashMap::new();
            let mut nested = HashSet::new();
            for (action, object) in self.managed.iter().map(|(a, o)| (a.as_str(), o.as_str())).chain(drawn) {
                let (Some(action), Some(object)) = (by_token.get(action), by_token.get(object)) else { continue };
                if action.kind != ShapeKind::ActionType || object.kind != ShapeKind::ObjectType {
                    continue;
                }
                let under = actions.entry((*object).clone()).or_default();
                if !under.contains(action) {
                    under.push((*action).clone());
                    nested.insert((*action).clone());
                }
            }
            let groups = self.groups.iter().map(|(name, members)| (name.clone(), members.iter().filter_map(|t| by_token.get(t.as_str()).map(|k| (*k).clone())).collect())).collect();
            Filing { actions, nested, groups }
        })
    }

    /// The actions that manage this object type — create, modify or delete it — whether
    /// the export says so or a diagram draws it, each once, in no order.
    pub fn actions_of(&self, object: &Key) -> Vec<&Entry> {
        self.filing().actions.get(object).into_iter().flatten().filter_map(|k| self.entries.get(k)).collect()
    }

    /// Whether this action is under some object type, and so is listed there and not under
    /// its own kind as well.
    pub fn is_nested(&self, action: &Key) -> bool {
        self.filing().nested.contains(action)
    }

    /// The export's type groups, in its order, each with the object types in it.
    pub fn type_groups(&self) -> &[(String, HashSet<Key>)] {
        &self.filing().groups
    }
}

/// Every diagram file under a workbench's root, in the panel's order.
pub fn diagram_files(root: &Path) -> Vec<PathBuf> {
    // The folders of the portfolio only: what is drawn in a folder that is not the
    // workbench's — a tool's own `.json` under `.claude` — is no element of it.
    diagram_paths(&crate::workbench::scan_portfolio(root))
}

/// Every `.json` file under a scanned tree, depth-first — reuses `workbench::scan`'s own walk
/// rather than a second directory-walking function.
fn diagram_paths(nodes: &[Node]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            Node::Folder { children, .. } => out.extend(diagram_paths(children)),
            Node::Diagram { path, .. } => out.push(path.clone()),
            Node::Page { .. } => {}
        }
    }
    out
}

fn plain(via: Via, from: &Key, to: &Key) -> Edge {
    Edge { via, from: from.token(), to: to.token(), tail_label: None, head_label: None, center_label: None, facts: Default::default(), many_to_many: false, fk_property_api_name: None }
}

/// Every file read and parsed, in the order given: `None` for one that would not load.
///
/// Reading a workbench is mostly this — opening each file and parsing its JSON — and each
/// file is independent of the rest, so they are shared out over `threads` threads, each
/// taking the next file nobody has. It happens when a workbench opens and after every save,
/// rename and move, with the app waiting on it; a few files are not worth a thread, and are
/// read where they stand.
fn load_all(paths: &[PathBuf], threads: usize) -> Vec<Option<crate::model::Workspace>> {
    /// Fewer than this, and starting threads costs more than the reading.
    const WORTH_SHARING: usize = 8;
    let threads = threads.min(paths.len());
    if threads < 2 || paths.len() < WORTH_SHARING {
        return paths.iter().map(|p| persistence::load(p).ok()).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut loaded: Vec<Option<crate::model::Workspace>> = paths.iter().map(|_| None).collect();
    let read: Vec<Vec<(usize, crate::model::Workspace)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(path) = paths.get(i) else { break };
                        if let Ok(ws) = persistence::load(path) {
                            mine.push((i, ws));
                        }
                    }
                    mine
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    for (i, ws) in read.into_iter().flatten() {
        loaded[i] = Some(ws);
    }
    loaded
}

/// Read every diagram under `root` once and compile the registry — called when a workbench
/// opens and after every rescan. A file that fails to load (mid-edit, or not really this
/// app's format despite the `.json` extension) is skipped, not refused — the same leniency
/// `workbench::scan` already reads the folder with.
pub fn build(root: &Path) -> Registry {
    let mut entries: HashMap<Key, Entry> = HashMap::new();
    let mut edges = Vec::new();
    let mut nestings = Vec::new();
    let mut deprecated = HashSet::new();
    let mut not_approved = HashSet::new();
    let mut reviews = HashMap::new();
    let mut kinds: HashMap<PathBuf, Vec<&'static str>> = HashMap::new();
    // What the frames draw, by file: looked up once every layer has been read.
    let mut framed: Vec<(PathBuf, Key)> = Vec::new();
    let paths = diagram_files(root);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Read and parsed across the cores; folded together here, on one, in the files' own
    // order — which sighting of an element stands for it depends on that order.
    for (path, ws) in paths.iter().cloned().zip(load_all(&paths, threads)) {
        let Some(ws) = ws else { continue };
        if ws.deprecated {
            deprecated.insert(path.clone());
        }
        let held = kinds.entry(path.clone()).or_default();
        for kind in ws.tabs.iter().filter_map(|t| t.layers.first()).map(|d| d.metadata.view.kind()) {
            if !held.contains(&kind) {
                held.push(kind);
            }
        }
        // A diagram a review did not approve is no part of the model: not a shape of
        // it, not a line, not a sighting. It is still a file of the workbench — its row
        // says what kinds of tab it holds — and is listed apart.
        reviews.insert(path.clone(), ws.review_state());
        if ws.not_approved() {
            not_approved.insert(path);
            continue;
        }
        for tab in ws.tabs {
            // A frame re-presents the model and is no part of it: the model is the layers.
            // Read as one, a frame that says a service uses a database would make that an
            // edge of the workbench with nothing on any layer to bear it out, and a shape
            // sketched on a frame an element of it. What a frame draws of the model is
            // counted below, as a sighting of something the layers have.
            if tab.layers.first().is_some_and(|d| d.metadata.view.is_frame()) {
                framed.extend(tab.layers[0].elements.iter().map(|e| (path.clone(), Key::of(e))));
                continue;
            }
            // An id is a layer's own, so what an element is known as is kept a layer at a
            // time: a line is looked up on its own layer, a reference on the one it names.
            let mut known: Vec<HashMap<ElementId, Key>> = Vec::new();
            for doc in &tab.layers {
                let mut local: HashMap<ElementId, Key> = HashMap::new();
                for e in &doc.elements {
                    let key = Key::of(e);
                    local.insert(e.id, key.clone());
                    let sighting = (path.clone(), Said::of(e));
                    match entries.get_mut(&key) {
                        Some(existing) => {
                            if !existing.drawn.contains(&sighting) {
                                existing.drawn.push(sighting);
                            }
                            if e.properties.len() > existing.properties.len() {
                                existing.name = e.display();
                                existing.rid = e.rid.clone();
                                existing.api_name = e.api_name.clone();
                                existing.properties = e.properties.clone();
                                existing.status = e.status;
                            }
                            for (k, v) in &e.facts {
                                existing.facts.entry(k.clone()).or_insert_with(|| v.clone());
                            }
                            for (k, v) in &e.tags {
                                existing.tags.entry(k.clone()).or_insert_with(|| v.clone());
                            }
                            existing.seen_in += 1;
                            if !existing.seen_paths.contains(&path) {
                                existing.seen_paths.push(path.clone());
                            }
                        }
                        None => {
                            entries.insert(
                                key.clone(),
                                Entry {
                                    key,
                                    name: e.display(),
                                    rid: e.rid.clone(),
                                    api_name: e.api_name.clone(),
                                    properties: e.properties.clone(),
                                    status: e.status,
                                    facts: e.facts.clone(),
                                    tags: e.tags.clone(),
                                    seen_in: 1,
                                    seen_paths: vec![path.clone()],
                                    drawn: vec![sighting],
                                },
                            );
                        }
                    }
                }
                known.push(local);
            }
            for (doc, local) in tab.layers.iter().zip(&known) {
                for r in &doc.relations {
                    let (Some(from_key), Some(to_key)) = (local.get(&r.from), local.get(&r.to)) else { continue };
                    edges.push(Edge { tail_label: r.tail_label.clone(), head_label: r.head_label.clone(), center_label: r.label.clone(), facts: r.facts.clone(), ..plain(Via::Line(r.kind), from_key, to_key) });
                }
                // Where a shape is drawn is a statement too: each in the box it is directly
                // in. Read off position here, as everywhere — nothing in the file says it.
                for (thing, boundary) in doc.nested() {
                    if let (Some(from_key), Some(to_key)) = (local.get(&thing), local.get(&boundary)) {
                        edges.push(plain(Via::Within, from_key, to_key));
                        nestings.push(Nesting { thing: from_key.token(), boundary: to_key.token(), path: path.clone(), tab: tab.name.clone(), layer: doc.metadata.view.name().to_string() });
                    }
                }
                // A reference whose target has been deleted names nothing, and is no edge.
                for e in &doc.elements {
                    for to in &e.refs {
                        let target = tab.layers.iter().position(|d| d.metadata.view == View::of(to.layer)).and_then(|at| known[at].get(&to.id));
                        if let (Some(from_key), Some(to_key)) = (local.get(&e.id), target) {
                            edges.push(plain(Via::Reference, from_key, to_key));
                        }
                    }
                }
            }
        }
    }
    // A frame's shape is a sighting of the thing it is known as, where the layers have it:
    // "which diagrams draw this" lists the frame, and no entry is made for what they lack.
    for (path, key) in framed {
        if let Some(existing) = entries.get_mut(&key) {
            existing.seen_in += 1;
            if !existing.seen_paths.contains(&path) {
                existing.seen_paths.push(path);
            }
        }
    }
    // Each folder's review of its portfolio: the root's own, and those of its folders.
    let folder_reviews = crate::portfolio::folders(root)
        .into_iter()
        .filter_map(|folder| {
            let state = crate::workbench::review_of(&folder).ok()??.review.state();
            (state != crate::model::ReviewState::NoReview).then_some((folder, state))
        })
        .collect();
    Registry { entries, edges, deprecated, not_approved, reviews, folder_reviews, kinds, nestings, ..Registry::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ref, Tab, Workspace};
    use crate::ontology::{Layer, RelationKind, ShapeKind};

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("shapes-registry-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// A file of one architecture tab, its ontology layer drawn by `build`.
    fn write_doc(path: &Path, build: impl FnOnce(&mut Document)) {
        let mut doc = Document::on(View::Ontology);
        build(&mut doc);
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    #[test]
    fn a_shape_drawn_in_a_box_is_an_edge_to_the_box_it_is_directly_in_and_to_no_other() {
        let root = tmp("within");
        let mut doc = Document::on(View::Infrastructure);
        let mut boxed = |kind, name: &str, (x, y, w, h): (f64, f64, f64, f64)| {
            let id = doc.add(kind, name, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        };
        boxed(ShapeKind::Location, "Chicago", (0.0, 0.0, 100.0, 40.0));
        boxed(ShapeKind::Datacenter, "ORD", (4.0, 4.0, 80.0, 30.0));
        boxed(ShapeKind::Network, "ORD network", (8.0, 8.0, 40.0, 14.0));
        // An account in a location is refused: drawn, and no edge.
        boxed(ShapeKind::Account, "stray", (86.0, 4.0, 10.0, 6.0));
        persistence::save(&Workspace::single("t".into(), doc), &root.join("zone.json")).unwrap();
        let reg = build(&root);
        let name = |token: &str| reg.by_token(token).unwrap().name.clone();
        let mut within: Vec<(String, String)> = reg.edges.iter().filter(|e| e.via == Via::Within).map(|e| (name(&e.from), name(&e.to))).collect();
        within.sort();
        assert_eq!(within, [("ORD".to_string(), "Chicago".to_string()), ("ORD network".to_string(), "ORD".to_string())], "the network is in the location by way of the datacenter, and that is not said twice");
    }

    /// A file of one business layer: each role a lane with the tasks named drawn in it,
    /// and a role named after `in` drawn around the lane before it.
    fn lanes(path: &Path, roles: &[(&str, &[&str])], around: Option<&str>) {
        let mut doc = Document::on(View::Business);
        let mut boxed = |kind, name: &str, (x, y, w, h): (f64, f64, f64, f64)| {
            let id = doc.add(kind, name, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        };
        for (row, (role, tasks)) in roles.iter().enumerate() {
            let y = 4.0 + row as f64 * 14.0;
            boxed(ShapeKind::Role, role, (4.0, y, 100.0, 10.0));
            for (col, task) in tasks.iter().enumerate() {
                boxed(ShapeKind::Task, task, (8.0 + col as f64 * 20.0, y + 3.0, 16.0, 5.0));
            }
        }
        if let Some(outer) = around {
            boxed(ShapeKind::Role, outer, (0.0, 0.0, 110.0, 8.0 + roles.len() as f64 * 14.0));
        }
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    #[test]
    fn two_diagrams_that_draw_one_task_in_two_roles_disagree_and_a_role_around_a_role_is_not_a_second() {
        let root = tmp("disagree");
        lanes(&root.join("a.json"), &[("Approver", &["Review"]), ("Clerk", &["File"])], Some("Back office"));
        lanes(&root.join("b.json"), &[("Approver", &["Review", "File"])], None);
        // A step less than a.json draws: the task straight in the role around its lane.
        lanes(&root.join("c.json"), &[("Back office", &["File"])], None);
        let reg = build(&root);
        let token = |kind, name: &str| Key { kind, ident: Ident::Name(name.into()) }.token();
        let (file, review) = (token(ShapeKind::Task, "File"), token(ShapeKind::Task, "Review"));
        let role = |name: &str| token(ShapeKind::Role, name);
        assert_eq!(reg.boxes_of(&file)[..1], [role("Clerk")], "nearest first, in the files' order");
        assert!(reg.within(&role("Clerk"), &role("Back office")) && !reg.within(&role("Back office"), &role("Clerk")));

        let other = |boundary: &str, but: Option<&str>| -> Vec<(String, String)> {
            let but = but.map(|f| root.join(f));
            let mut found: Vec<(String, String)> =
                reg.elsewhere(&file, ShapeKind::Task, &role(boundary), ShapeKind::Role, but.as_deref()).into_iter().map(|n| (reg.by_token(&n.boundary).unwrap().name.clone(), n.path.file_name().unwrap().to_string_lossy().into_owned())).collect();
            found.sort();
            found
        };
        assert_eq!(other("Clerk", Some("a.json")), [("Approver".to_string(), "b.json".to_string())], "the clerk's in one, the approver's in another; the role around the clerk is no third");
        assert_eq!(other("Approver", Some("b.json")), [("Clerk".to_string(), "a.json".to_string())], "and the same from the other side; c.json's back office is around the approver in a.json, and so is no second box");
        assert_eq!(other("Back office", Some("c.json")), [], "a step less is not a disagreement, with the clerk or with the approver a.json draws in it");
        // The file a drawing was opened from is not asked; with none named, every file is.
        assert_eq!(other("Clerk", None), [("Approver".to_string(), "b.json".to_string())]);
        assert_eq!(other("Approver", None), [("Clerk".to_string(), "a.json".to_string())]);
        // The whole workbench, as `--check <folder>` says it: the one task, and the two
        // places that contradict each other — not the back office, which contradicts neither.
        let all = reg.disagreements();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].thing, "File");
        let place = |boundary: &str, file: &str| Place { boundary: boundary.into(), path: root.join(file), tab: "t".into(), layer: View::Business.name().to_string() };
        assert_eq!(all[0].places, [place("Clerk", "a.json"), place("Approver", "b.json")]);
        // With b.json gone the files agree.
        std::fs::remove_file(root.join("b.json")).unwrap();
        assert!(build(&root).disagreements().is_empty());
        // Review is the approver's wherever it is drawn.
        assert!(reg.elsewhere(&review, ShapeKind::Task, &role("Approver"), ShapeKind::Role, None).is_empty());
        // A type is filed in as many groups as want it: nothing to disagree about.
        assert!(!crate::ontology::holds_alone(ShapeKind::ObjectTypeGroup, ShapeKind::ObjectType) && crate::ontology::holds_alone(ShapeKind::Role, ShapeKind::Task));
        assert!(reg.elsewhere(&file, ShapeKind::Task, &role("Clerk"), ShapeKind::ObjectTypeGroup, None).is_empty());
    }

    #[test]
    fn two_diagrams_sharing_an_api_name_merge_to_one_entry() {
        let root = tmp("api");
        write_doc(&root.join("a.json"), |d| {
            let id = d.add(ShapeKind::ObjectType, "Customer", 0.0, 0.0);
            d.element_mut(id).unwrap().api_name = Some("customer".into());
        });
        write_doc(&root.join("b.json"), |d| {
            let id = d.add(ShapeKind::ObjectType, "Customer (renamed label)", 0.0, 0.0);
            let el = d.element_mut(id).unwrap();
            el.api_name = Some("customer".into());
            el.properties = vec![Property::new("id")];
        });
        let reg = build(&root);
        assert_eq!(reg.entries.len(), 1, "one api_name, one entry, despite the differing label");
        let entry = reg.entries.values().next().unwrap();
        assert_eq!(entry.properties.len(), 1, "the richer sighting's properties won");
        assert_eq!(entry.seen_in, 2);
        let mut paths = entry.seen_paths.clone();
        paths.sort();
        assert_eq!(paths, vec![root.join("a.json"), root.join("b.json")], "one file each, not two sightings of the same one");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn seen_paths_counts_files_not_tabs_or_elements() {
        let root = tmp("paths");
        // Two sightings in the same file — a second tab, and a second element in it — must
        // still be one path, the granularity `workbench_open_diagram` opens at.
        let mut ws = Workspace::single("first".into(), Document::on(View::Ontology));
        let mut second = Document::on(View::Ontology);
        second.add(ShapeKind::ObjectType, "Customer", 0.0, 0.0);
        second.add(ShapeKind::ObjectType, "Customer", 10.0, 0.0);
        ws.tabs.push(Tab::holding("second", second));
        persistence::save(&ws, &root.join("only.json")).unwrap();
        let reg = build(&root);
        let entry = reg.entries.values().find(|e| e.name == "Customer").unwrap();
        assert_eq!(entry.seen_in, 2, "two sightings");
        assert_eq!(entry.seen_paths, vec![root.join("only.json")], "but one file");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_entry_matches_a_grep_on_its_label_kind_api_name_or_a_property() {
        let e = Entry {
            rid: None,
            key: Key { kind: ShapeKind::ObjectType, ident: Ident::Api("cust".into()) },
            name: "Customer".into(),
            api_name: Some("cust".into()),
            properties: vec![Property { api_name: Some("orderId".into()), ..Property::new("Order Id") }],
            status: Status::Active,
            facts: Default::default(),
            tags: Default::default(),
            seen_in: 1,
            seen_paths: Vec::new(),
            drawn: Vec::new(),
        };
        assert!(e.matches("custom"), "label, case-insensitively");
        assert!(e.matches("OBJECT TYPE"), "the kind's own name");
        assert!(e.matches("cust"), "the api_name");
        assert!(e.matches("orderid"), "a property's api_name, not just its display name");
        assert!(!e.matches("nothing here"));
        assert!(!e.matches(""), "an empty query names nothing, rather than everything");
    }

    #[test]
    fn matching_names_merge_when_neither_has_an_api_name_but_different_kinds_never_do() {
        let root = tmp("name");
        write_doc(&root.join("a.json"), |d| {
            d.add(ShapeKind::Interface, "Customer", 0.0, 0.0);
        });
        write_doc(&root.join("b.json"), |d| {
            d.add(ShapeKind::Interface, "Customer", 10.0, 10.0);
            d.add(ShapeKind::ObjectType, "Customer", 20.0, 20.0);
        });
        let reg = build(&root);
        assert_eq!(reg.entries.len(), 2, "the interface merges by name; the object type is a different kind entirely");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_relation_in_one_diagram_becomes_a_real_edge_once_scanned() {
        let root = tmp("edge");
        write_doc(&root.join("only.json"), |d| {
            let a = d.add(ShapeKind::ObjectType, "Order", 0.0, 0.0);
            let b = d.add(ShapeKind::ObjectType, "Customer", 10.0, 0.0);
            d.connect(RelationKind::LinkType, a, b).unwrap();
        });
        let reg = build(&root);
        assert_eq!(reg.edges.len(), 1);
        let order = reg.entries.values().find(|e| e.name == "Order").unwrap();
        let placed: HashSet<&str> = HashSet::new();
        let conns = reg.connections(&order.key.token(), &placed);
        assert_eq!(conns.len(), 1);
        assert_eq!(conns[0].via, Via::Line(RelationKind::LinkType));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn every_layer_of_a_tab_is_read_and_a_reference_between_two_is_an_edge_that_is_no_line() {
        let root = tmp("layers");
        // One architecture tab: an object type on the ontology layer, the storage that
        // embodies it on the infrastructure layer, and the reference from the one to the
        // other — and a second reference, to something since deleted.
        let mut tab = Tab::new("model", View::Ontology);
        let at = |view| View::FIVE.iter().position(|v| *v == view).unwrap();
        let lake = tab.layers[at(View::Infrastructure)].add(ShapeKind::Storage, "Lake", 0.0, 0.0);
        let ontology = &mut tab.layers[at(View::Ontology)];
        let customer = ontology.add(ShapeKind::ObjectType, "Customer", 0.0, 0.0);
        ontology.toggle_ref(customer, Ref { layer: Layer::Infrastructure, id: lake });
        ontology.toggle_ref(customer, Ref { layer: Layer::Infrastructure, id: lake + 40 });
        let ws = Workspace { tabs: vec![tab], ..Workspace::new() };
        persistence::save(&ws, &root.join("model.json")).unwrap();

        let reg = build(&root);
        let named = |name: &str| reg.entries.values().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} is on a layer that was not read"));
        let (customer, lake) = (named("Customer"), named("Lake"));
        assert_eq!((customer.key.kind, lake.key.kind), (ShapeKind::ObjectType, ShapeKind::Storage));
        assert_eq!(reg.edges.len(), 1, "the reference that names something; the one that names nothing is no edge");
        let edge = &reg.edges[0];
        assert_eq!(edge.via, Via::Reference, "what crosses layers is a reference, and the registry says so rather than naming a line");
        assert_eq!((edge.from.clone(), edge.to.clone()), (customer.key.token(), lake.key.token()), "from the thing that refers, to what it rests on");
        // Reached from either end, as a line is.
        let none: HashSet<&str> = HashSet::new();
        assert_eq!(reg.connections(&lake.key.token(), &none).len(), 1);
        std::fs::remove_dir_all(&root).ok();
    }

    /// An export of two object types, with RIDs that are not their ids — as a real one has.
    fn export() -> Index {
        let path = std::env::temp_dir().join(format!("shapes-registry-export-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::write(
            &path,
            r#"{
                "version": 2,
                "objectTypes": [
                    {
                        "rid": "ri.ontology.main.object-type.customer", "id": "customer", "apiName": "Customer",
                        "displayMetadata": {"displayName": "Customer"},
                        "status": {"type": "active"}, "typeGroups": [], "interfaces": [],
                        "primaryKeys": ["p.id"], "titlePropertyId": null,
                        "properties": [
                            {"id": "p.id", "apiName": "id", "displayMetadata": {"displayName": "Id", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}},
                            {"id": "p.name", "apiName": "name", "displayMetadata": {"displayName": "Name", "visibility": "NORMAL"}, "status": {"type": "active"}, "baseType": {"type": "STRING"}}
                        ],
                        "datasources": []
                    },
                    {
                        "rid": "ri.ontology.main.object-type.invoice", "id": "invoice", "apiName": "Invoice",
                        "displayMetadata": {"displayName": "Invoice"},
                        "status": {"type": "active"}, "typeGroups": [], "interfaces": [],
                        "primaryKeys": [], "titlePropertyId": null, "properties": [], "datasources": []
                    }
                ],
                "interfaces": [], "relations": [], "actionTypes": [], "sharedProperties": []
            }"#,
        )
        .unwrap();
        let index = crate::foundry_import::import(&path).unwrap();
        std::fs::remove_file(&path).ok();
        index
    }

    const CUSTOMER: &str = "ri.ontology.main.object-type.customer";

    /// A customer as an older export had it: the one row, and a description written here.
    fn stale_customer(doc: &mut Document, rid: Option<&str>) -> ElementId {
        let id = doc.add(ShapeKind::ObjectType, "Customer", 30.0, 12.0);
        let el = doc.element_mut(id).unwrap();
        el.rid = rid.map(str::to_string);
        el.api_name = Some("Customer".into());
        el.properties = vec![Property { api_name: Some("id".into()), primary_key: true, description: Some("the CRM's own key".into()), ..Property::new("Id") }];
        id
    }

    #[test]
    fn a_shape_is_matched_to_an_export_by_its_rid_and_by_nothing_else() {
        let index = export();
        let mut doc = Document::on(View::Ontology);
        stale_customer(&mut doc, Some(CUSTOMER));
        // The same name, the same API name, the same kind — and no RID: drawn by hand, and
        // nobody's to say it is the export's Customer.
        stale_customer(&mut doc, None);
        let mut conflicts = Vec::new();
        note_conflicts(&index, &doc, None, &mut conflicts);
        assert_eq!(conflicts.len(), 1, "only the shape that carries the RID is the export's");
        assert_eq!((conflicts[0].rid.as_str(), conflicts[0].shapes), (CUSTOMER, 1));
        assert_eq!(conflicts[0].differences, [Difference { mark: '+', text: "Name: string".into() }], "the row the export has gained, and nothing else");

        // A second diagram drawing it is the same conflict, one shape more — and its file is
        // noted once, however many shapes of it the file holds.
        let file = Path::new("billing.json");
        note_conflicts(&index, &doc, Some(file), &mut conflicts);
        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0].shapes, conflicts[0].files.as_slice()), (2, [file.to_path_buf()].as_slice()));
    }

    #[test]
    fn taking_the_imports_brings_a_shape_up_to_date_and_keeps_what_the_export_never_says() {
        let index = export();
        let mut doc = Document::on(View::Ontology);
        let mine = stale_customer(&mut doc, Some(CUSTOMER));
        let by_hand = stale_customer(&mut doc, None);
        let rids: HashSet<String> = [CUSTOMER.to_string()].into();
        assert_eq!(bring_up_to_date(&index, &rids, &mut doc), 1);
        let el = doc.element(mine).unwrap();
        assert_eq!(el.properties.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Id", "Name"]);
        assert_eq!(el.properties[0].description.as_deref(), Some("the CRM's own key"), "what was written here stays on the row it was written on");
        assert_eq!((el.x, el.y), (30.0, 12.0), "and where it is drawn is not the export's to say");
        assert_eq!(doc.element(by_hand).unwrap().properties.len(), 1, "the one drawn by hand is left alone");
        // Up to date now: nothing to note, and nothing a second pass would change.
        let mut conflicts = Vec::new();
        note_conflicts(&index, &doc, None, &mut conflicts);
        assert!(conflicts.is_empty());
        assert_eq!(bring_up_to_date(&index, &rids, &mut doc), 0);
    }

    /// A folder of `n` diagrams, each drawing `shapes` object types of its own.
    fn many(tag: &str, n: usize, shapes: usize) -> PathBuf {
        let root = tmp(tag);
        for i in 0..n {
            write_doc(&root.join(format!("d{i:03}.json")), |doc| {
                for j in 0..shapes {
                    doc.add(ShapeKind::ObjectType, format!("T{i}-{j}"), j as f64 * 20.0, 0.0);
                }
            });
        }
        root
    }

    #[test]
    fn files_read_across_threads_come_back_in_the_order_asked_and_a_bad_one_is_a_gap() {
        let root = many("shared", 24, 3);
        std::fs::write(root.join("d005.json"), "not a diagram").unwrap();
        let paths = diagram_files(&root);
        let (one, many) = (load_all(&paths, 1), load_all(&paths, 6));
        assert_eq!(one.len(), 24);
        assert!(one == many, "the same files, in the same places, however many threads read them");
        assert!(many[5].is_none() && many.iter().filter(|w| w.is_some()).count() == 23, "the one that would not load is skipped where it stood");
        assert_eq!(build(&root).entries.len(), 23 * 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `cargo test --release timing -- --ignored --nocapture`: what sharing the reading of
    /// a workbench's files over the cores buys.
    #[test]
    #[ignore]
    fn timing_of_reading_a_large_workbench() {
        let root = many("timing", 300, 60);
        let paths = diagram_files(&root);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        // Once unmeasured, so that neither run is the one that finds the files cold.
        load_all(&paths, cores);
        for threads in [1, cores] {
            let started = std::time::Instant::now();
            let read = load_all(&paths, threads).iter().filter(|w| w.is_some()).count();
            println!("{read} files on {threads} thread(s): {:?}", started.elapsed());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_that_is_not_open_is_rewritten_only_if_something_in_it_changed() {
        let root = tmp("rewrite");
        let (stale, other) = (root.join("crm.json"), root.join("other.json"));
        write_doc(&stale, |d| {
            stale_customer(d, Some(CUSTOMER));
        });
        write_doc(&other, |d| {
            d.add(ShapeKind::ObjectType, "Unrelated", 0.0, 0.0);
        });
        let untouched = std::fs::read(&other).unwrap();
        let index = export();
        let rids: HashSet<String> = [CUSTOMER.to_string()].into();
        assert_eq!(rewrite(&index, &rids, &stale), Ok(1));
        assert_eq!(rewrite(&index, &rids, &other), Ok(0));
        assert_eq!(std::fs::read(&other).unwrap(), untouched, "a file with nothing to change is not written");
        let ws = persistence::load(&stale).unwrap();
        let drawn = ws.tabs[0].layers.iter().flat_map(|d| &d.elements).find(|e| e.rid.as_deref() == Some(CUSTOMER)).expect("the RID is saved with the shape");
        assert_eq!(drawn.properties.len(), 2);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn absorb_adds_what_nothing_draws_and_leaves_what_is_drawn_as_it_is_drawn() {
        let root = tmp("absorb");
        write_doc(&root.join("crm.json"), |d| {
            stale_customer(d, Some(CUSTOMER));
        });
        let mut reg = build(&root);
        reg.absorb(&export());
        let drawn = reg.by_token(CUSTOMER).expect("a RID is its own token, bare — what the export's edges name too");
        assert_eq!((drawn.properties.len(), drawn.seen_in), (1, 1), "as the diagram has it: whether to take the export's is asked, not assumed");
        let new = reg.by_token("ri.ontology.main.object-type.invoice").expect("defined by the export and drawn nowhere");
        assert_eq!((new.name.as_str(), new.seen_in), ("Invoice", 0), "known, but nothing has drawn it yet");
        assert!(new.seen_paths.is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_rid_is_the_identity_whatever_the_shape_has_since_been_called() {
        let mut doc = Document::on(View::Ontology);
        let a = stale_customer(&mut doc, Some(CUSTOMER));
        let b = stale_customer(&mut doc, Some(CUSTOMER));
        let by_hand = stale_customer(&mut doc, None);
        doc.element_mut(b).unwrap().label = "Client".into();
        doc.element_mut(b).unwrap().api_name = Some("Client".into());
        let key = |id| Key::of(doc.element(id).unwrap());
        assert_eq!(key(a), key(b), "renamed in one diagram, it is still the one resource");
        assert_ne!(key(a), key(by_hand), "and a name is never matched to a RID");
        assert!(key(by_hand).token().starts_with("registry:"), "so that it can never be mistaken for one");
    }
}
