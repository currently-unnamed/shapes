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
//! the first the RID.
//!
//! What a thing *says* — its properties, facts, tags, status, RID and API name — is the
//! registry's and not any one diagram's: [`Record`], kept in the workbench as a file
//! (`workbench::RECORD`). A shape is judged against the record and against nothing else
//! ([`Registry::drawn_otherwise`]), so there is one direction to a difference: the diagram
//! is out of date, or the record is to be changed. It was once judged against the other
//! diagrams, each in turn the "existing" one to the other — one drift was a problem in
//! every diagram that drew the thing, taking the existing shape in one took the other's
//! and in the other took the first's, and which was existing changed with the order the
//! files were read in. With no file the record is what the diagrams say put together — the
//! sighting with the most properties, first seen breaking a tie, and every fact and tag
//! any of them has, the first to say a key keeping it — and that is what is first
//! written ([`Record::of`], by `App`: when it first changes the folder, or is asked for
//! the registry, and not by opening a workbench). What is *seen* — which
//! files draw a thing, its lines, its boxes — is read off the diagrams every time and is
//! never in the file.
//!
//! A fresh ontology `:import` that says a resource differently from how it is drawn is
//! asked about ([`Conflict`], `ui::conflictpick`). What an export defines and nothing
//! draws is not a conflict at all — [`Registry::absorb`] adds it as a real `Entry`,
//! `seen_in: 0`, so it appears in the workbench's elements with nothing drawn yet.
//!
//! A frame is read differently from a layer: it re-presents the model and adds nothing to
//! it. Its shapes make no entries and its lines no edges; a shape on it that the layers
//! have is counted as one more diagram that draws that thing.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use std::io;
use cap_std::fs::{Dir, OpenOptions};
use cap_fs_ext::{DirExt, OpenOptionsFollowExt, FollowSymlinks};

use serde::{Deserialize, Serialize};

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
        Key::known(e.kind, e.rid.as_deref(), e.api_name.as_deref(), &e.display())
    }

    /// The same of a thing that is not a shape — one the record holds: the one place it
    /// is decided what a thing is known by.
    pub fn known(kind: ShapeKind, rid: Option<&str>, api_name: Option<&str>, name: &str) -> Key {
        let ident = match (rid, api_name) {
            (Some(r), _) if !r.is_empty() => Ident::Rid(r.to_string()),
            (_, Some(a)) if !a.is_empty() => Ident::Api(a.to_string()),
            _ => Ident::Name(name.to_string()),
        };
        Key { kind, ident }
    }

    /// How surely this names one thing, the surest lowest: a RID, an API name, a name.
    /// Of two things of one kind and name the surer is the thing and the other a shape of
    /// it that has not been given what identifies it.
    fn strength(&self) -> u8 {
        match self.ident {
            Ident::Rid(_) => 0,
            Ident::Api(_) => 1,
            Ident::Name(_) => 2,
        }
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

/// Make every shape of `doc` that the registry says otherwise of say what the record
/// says — `:convert` on each. `only` is one thing, by the key of its record; `own` is the
/// file the diagram is kept in. How many were changed: a diagram nothing differs in is not
/// touched. A frame's shapes and a summary's are copies and are left.
pub fn bring_to_record(registry: &Registry, only: Option<&Key>, own: Option<&Path>, doc: &mut Document) -> usize {
    if doc.metadata.view.crosses_layers() {
        return 0;
    }
    let found: Vec<(ElementId, Said)> = doc.elements.iter().filter_map(|e| registry.drawn_otherwise(e, own).filter(|o| only.is_none_or(|k| o.key == *k)).map(|o| (e.id, o.said))).collect();
    for (id, said) in &found {
        if let Some(e) = doc.element_mut(*id) {
            said.put_on(e);
        }
    }
    found.len()
}

/// The same, for a diagram file that is not open: read, every such shape on every layer
/// of every tab made to say it, and written back — only if something in it changed.
pub fn rewrite_to_record(registry: &Registry, only: Option<&Key>, path: &Path) -> Result<usize, String> {
    let mut ws = persistence::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let changed: usize = ws.tabs.iter_mut().flat_map(|t| &mut t.layers).map(|doc| bring_to_record(registry, only, Some(path), doc)).sum();
    if changed > 0 {
        persistence::save(&ws, path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(changed)
}

/// What is said of a shape the workbench's registry says otherwise of — by `:lint`, the
/// problems list and the footer, in the same words.
pub const DRAWN_OTHERWISE: &str = "the workbench's registry has a shape of this kind and name, and says other properties, facts, tags, status or RID of it — a thing is drawn the same in every diagram: take what the registry says (c, :convert), make the registry say what this one says (p), merge the two into the registry (m), or rename this one if it is another thing";

/// What is said of a thing every diagram draws as the registry says — by `:registry`,
/// under what the record says of it.
pub const RECORDED: &str = "the registry's record of this shape, and every diagram that draws it says the same — to change it, open a diagram that draws it, change the shape there, and press g! then p";

/// What is said of a thing some diagrams draw otherwise than the registry says — by
/// `:registry` and by `--check` on a workbench, in the same words.
pub const DRIFTED: &str = "these diagrams draw this shape with other properties, facts, tags, status or RID than the workbench's registry says, and a thing is drawn the same in every diagram — update the diagrams from the registry (:registry, then u), or open one and make the registry say what it says (g!, then p)";

/// What the registry says of a shape on a diagram that does not say the same: the record
/// it is judged against by its key, what that says, what the two differ in, and the files
/// that draw the thing — none where only the workbench's export defines it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Otherwise {
    pub key: Key,
    pub said: Said,
    pub differs_in: Vec<&'static str>,
    /// The same, item by item: what this shape says and what the registry says.
    pub differences: Vec<Differs>,
    pub files: Vec<PathBuf>,
}

/// One thing some diagrams draw otherwise than the registry says: the thing, once, with
/// each file that does and what that file's shape differs in. The workbench's finding
/// and no one file's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drift {
    pub key: Key,
    pub name: String,
    pub said: Said,
    pub places: Vec<(PathBuf, Vec<&'static str>)>,
}

impl Drift {
    /// The drift in a line, as `--check` prints it, the files from the workbench's root.
    pub fn line(&self, root: &Path) -> String {
        let files: Vec<String> = self.places.iter().map(|(p, _)| p.strip_prefix(root).unwrap_or(p).display().to_string()).collect();
        format!("registry: {} ({}) is drawn differently in {}", self.name, self.key.kind.name(), files.join(", "))
    }
}

/// One thing as the record holds it: its kind, its name, and what is said of it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    pub kind: ShapeKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<Property>,
    #[serde(default)]
    pub status: Status,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub facts: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tags: BTreeMap<String, String>,
}

impl Thing {
    pub fn key(&self) -> Key {
        Key::known(self.kind, self.rid.as_deref(), self.api_name.as_deref(), &self.name)
    }

    pub fn said(&self) -> Said {
        let some = |s: &Option<String>| s.clone().filter(|s| !s.is_empty());
        Said { rid: some(&self.rid), api_name: some(&self.api_name), properties: self.properties.clone(), status: self.status, facts: self.facts.clone(), tags: self.tags.clone() }
    }

    fn of(kind: ShapeKind, name: &str, said: Said) -> Thing {
        Thing { kind, name: name.to_string(), rid: said.rid, api_name: said.api_name, properties: said.properties, status: said.status, facts: said.facts, tags: said.tags }
    }
}

/// The record's format. 1: every thing the diagrams draw, with what is said of it, in one
/// file (`workbench::LEGACY_RECORD`). 2: the same, shared out over a folder of buckets
/// (`workbench::RECORD`), each a file of this shape holding the things whose key falls in
/// it ([`bucket`]). A version-1 file still reads, and is split up the first time the record
/// is written.
pub const RECORD_VERSION: u32 = 2;

/// What a bucket's file ends in. Not `.json`: the folder is no part of the portfolio, but
/// a bucket must never be a diagram's row if somebody lists it.
pub const BUCKET_ENDING: &str = "things";

/// The bucket a thing is kept in: the first byte of SHA-256 of its kind and its key, as two
/// hex digits — up to 256 files, each a thing's share of the record.
///
/// Why buckets, and why that many. One file for the whole record was one file every save
/// rewrote and every teammate's change touched: a merge conflict anywhere in it left it
/// unreadable, and the whole registry with it. A file a thing would be thousands of files,
/// each opened at every reading, and home is a network folder. 256 keeps a conflict to a
/// two-hundred-and-fifty-sixth of the record and a save to the buckets it changed, and
/// reads as fast as one file on a share. SHA-256 and not `DefaultHasher`: a thing must be
/// in the same bucket for every build of the app, and only a named hash promises that.
pub fn bucket(key: &Key) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(key.kind.slug().as_bytes());
    h.update([0]);
    h.update(key.token().as_bytes());
    format!("{:02x}", h.finalize()[0])
}

/// What the workbench's folder holds of the record, as it was last read or written: each
/// bucket's file by its name with the digest of its bytes, each that would not read with
/// why, and whether a version-1 file is there. A save writes only the buckets whose bytes
/// would change, and never one that did not read — what is in it is somebody's, and a
/// merge left half-done is put right by hand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnDisk {
    buckets: BTreeMap<String, String>,
    unreadable: BTreeMap<String, String>,
    legacy: Legacy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Legacy {
    #[default]
    None,
    Read,
    /// There and not read: nothing is written, since splitting the record up removes it.
    Unreadable,
}

impl OnDisk {
    /// Why what is said of `key` cannot be written, if it cannot: its bucket does not read,
    /// or a version-1 file is there and does not.
    pub fn refuses(&self, key: &Key) -> Option<&str> {
        if let Some(why) = self.unreadable.get(crate::workbench::RECORD) { return Some(why); }
        match self.legacy {
            Legacy::Unreadable => self.unreadable.get(crate::workbench::LEGACY_RECORD).map(String::as_str),
            _ => self.unreadable.get(&bucket(key)).map(String::as_str),
        }
    }

    /// Whether a version-1 file is there to be split up: the next write is owed whether
    /// or not anything said has changed. Without it the split waited for a decision — a
    /// save or a move changes nothing the record says — and a workbench kept its one file,
    /// and its conflicts, however often it was saved.
    pub fn splitting(&self) -> bool {
        self.legacy == Legacy::Read
    }

    /// Every file of the record that does not read, with why, in a line — `None` where all
    /// of them read.
    fn error(&self) -> Option<String> {
        (!self.unreadable.is_empty()).then(|| self.unreadable.values().cloned().collect::<Vec<_>>().join("; "))
    }
}

/// One file of the record as it was read: the digest of its bytes and the things in it,
/// or why it does not read.
type Read = Result<(String, Vec<Thing>), String>;

fn read_record_file(path: &Path, file: std::fs::File) -> Read {
    use sha2::{Digest, Sha256};
    let bytes = persistence::read_bounded(file).map_err(|e| format!("{}: {e}", path.display()))?;
    let digest = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let record: Record = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((digest, record.things))
}

/// The record's files, as they were last read: a bucket nobody has written since is not
/// read again (see [`Readings`]).
static RECORD_FILES: std::sync::LazyLock<Readings<Read>> = std::sync::LazyLock::new(Readings::default);

/// The workbench's registry as it is kept: what is said of each thing its diagrams draw,
/// a thing once. The files are the workbench's and shared, as `portfolio.folders` is — in
/// the folder, not beside the app — and are the same bytes for the same things: each
/// bucket's things are in the order of their kind and key, and every map in one is sorted.
///
/// In memory it is the whole record; on disk it is shared out over buckets ([`bucket`]),
/// and [`Record::save`] writes only those that changed.
///
/// Only what is *said* is here. Which diagrams draw a thing, its lines and its boxes are
/// read off the diagrams, so the file cannot disagree with them about what is drawn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Record {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub things: Vec<Thing>,
}

impl Record {
    /// The record a workbench keeps. `Ok(None)` where it keeps none yet; `Err` is a file
    /// of it that is there and does not read, in words.
    #[cfg(test)]
    pub fn load(root: &Path) -> Result<Option<Record>, String> {
        let (record, disk) = Record::read(root);
        match disk.error() {
            Some(why) => Err(why),
            None => Ok(record),
        }
    }

    /// The record a workbench keeps, of every file of it that reads, and what is on disk.
    /// `None` where it keeps no file. A bucket that does not read is left out, and so the
    /// things in it are the diagrams' own until it is put right; the rest of the record
    /// stands. A version-1 file is read first and a bucket's thing stands over its own:
    /// both are there only after a split was cut short, or an older copy of the app wrote
    /// the old file again.
    ///
    /// A write the [`Writer`] has not finished is read as done ([`PENDING`]): what a save
    /// planned is the record, whether or not its files have landed yet.
    pub fn read(root: &Path) -> (Option<Record>, OnDisk) {
        let mut disk = OnDisk::default();
        let blocked = |why: io::Error| {
            let mut disk = OnDisk::default();
            disk.unreadable.insert(crate::workbench::RECORD.to_string(), format!("cannot open registry folder: {why}"));
            (None, disk)
        };
        let bench = match Dir::open_ambient_dir(root, cap_std::ambient_authority()) {
            Ok(dir) => dir,
            Err(why) => return blocked(why),
        };
        let buckets = match bench.open_dir_nofollow(crate::workbench::RECORD) {
            Ok(dir) => Some(dir),
            Err(why) if why.kind() == io::ErrorKind::NotFound => None,
            Err(why) => return blocked(why),
        };
        let mut things: BTreeMap<(&'static str, String), Thing> = BTreeMap::new();
        let mut kept = false;
        let take = |found: &[Thing], things: &mut BTreeMap<(&'static str, String), Thing>| {
            for t in found {
                things.insert((t.kind.slug(), t.key().token()), t.clone());
            }
        };
        let at = SystemTime::now();
        let pending = pending_under(root);
        // A file as it is, or as a write not yet finished will leave it: `None` where it
        // is not there, or will not be.
        let file = |path: &Path, dir: Option<&Dir>| -> Option<Arc<Read>> {
            match pending.get(path) {
                Some(planned) => planned.put.as_ref().map(|put| Arc::new(Ok((put.digest.clone(), put.things.clone())))),
                None => {
                    let dir = dir?;
                    let name = path.file_name()?;
                    let result: io::Result<_> = (|| {
                        regular_record(dir, name.as_ref())?;
                        let file = dir.open_with(name, OpenOptions::new().read(true).follow(FollowSymlinks::No))?.into_std();
                        let stamp = Stamp::from_meta(&file.metadata()?).ok_or_else(|| io::Error::other("choose a regular registry file"))?;
                        Ok(RECORD_FILES.cached(path, stamp, at, || read_record_file(path, file)))
                    })();
                    match result {
                        Ok(read) => Some(read),
                        Err(why) if why.kind() == io::ErrorKind::NotFound => None,
                        Err(why) => Some(Arc::new(Err(format!("{}: {why}", path.display())))),
                    }
                }
            }
        };
        let legacy = root.join(crate::workbench::LEGACY_RECORD);
        let mut seen: HashSet<PathBuf> = HashSet::new();
        if let Some(read) = file(&legacy, Some(&bench)) {
            kept = true;
            seen.insert(legacy.clone());
            match &*read {
                Ok((_, found)) => {
                    disk.legacy = Legacy::Read;
                    take(found, &mut things);
                }
                Err(why) => {
                    disk.legacy = Legacy::Unreadable;
                    disk.unreadable.insert(crate::workbench::LEGACY_RECORD.to_string(), why.clone());
                }
            }
        }
        let folder = root.join(crate::workbench::RECORD);
        let mut names = BTreeSet::new();
        if let Some(dir) = &buckets {
            let entries = match dir.entries() { Ok(entries) => entries, Err(why) => return blocked(why) };
            for entry in entries {
                let entry = match entry { Ok(entry) => entry, Err(why) => return blocked(why) };
                names.extend(bucket_name(&entry.file_name().to_string_lossy()));
            }
        }
        names.extend(pending.keys().filter(|p| p.parent() == Some(folder.as_path())).filter_map(|p| bucket_name(&p.file_name()?.to_string_lossy())));
        for name in names {
            let path = folder.join(format!("{name}.{BUCKET_ENDING}"));
            let Some(read) = file(&path, buckets.as_ref()) else { continue };
            kept = true;
            seen.insert(path);
            match &*read {
                Ok((digest, found)) => {
                    disk.buckets.insert(name, digest.clone());
                    take(found, &mut things);
                }
                Err(why) => {
                    disk.unreadable.insert(name, why.clone());
                }
            }
        }
        RECORD_FILES.forget_under(&folder, &seen);
        let record = kept.then(|| Record { version: RECORD_VERSION, things: things.into_values().collect() });
        (record, disk)
    }

    /// Write the record over what `disk` says is there, here and now, and say what is
    /// there after: [`Record::plan`], carried out. What the app writes goes by a
    /// [`Writer`] instead, off the loop's thread.
    pub fn save(&self, root: &Path, disk: &OnDisk) -> std::io::Result<OnDisk> {
        let (plan, now) = self.plan(root, disk)?;
        carry_out(&plan)?;
        Ok(now)
    }

    /// What writing the record over what `disk` says is there comes to, file by file, and
    /// what is there after — worked out, and nothing written: each bucket whose bytes would
    /// change, and no other; a bucket nothing is in any more removed; a bucket that did not
    /// read left as it is, with what would go in it. A version-1 file is split up — every
    /// bucket written — and then removed, last. With a version-1 file that does not read
    /// nothing is planned, and why is the error.
    pub fn plan(&self, root: &Path, disk: &OnDisk) -> std::io::Result<(Vec<Arc<Planned>>, OnDisk)> {
        use sha2::{Digest, Sha256};
        if disk.legacy == Legacy::Unreadable || disk.unreadable.contains_key(crate::workbench::RECORD) {
            return Err(std::io::Error::other(disk.error().unwrap_or_default()));
        }
        let bench = Arc::new(Dir::open_ambient_dir(root, cap_std::ambient_authority())?);
        let mut shared: BTreeMap<String, Vec<Thing>> = BTreeMap::new();
        for t in &self.things {
            shared.entry(bucket(&t.key())).or_default().push(t.clone());
        }
        let folder = root.join(crate::workbench::RECORD);
        let mut plan: Vec<Arc<Planned>> = Vec::new();
        let mut now = OnDisk { unreadable: disk.unreadable.clone(), ..OnDisk::default() };
        for (name, mut things) in shared {
            if disk.unreadable.contains_key(&name) {
                continue;
            }
            things.sort_by_cached_key(|t| (t.kind.slug(), t.key().token()));
            let mut json = serde_json::to_string_pretty(&Record { version: RECORD_VERSION, things: things.clone() }).expect("a record always serializes");
            json.push('\n');
            if json.len() as u64 > persistence::FILE_LIMIT {
                return Err(io::Error::other("registry bucket exceeds 64 MiB"));
            }
            let digest: String = Sha256::digest(json.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
            if disk.buckets.get(&name) != Some(&digest) {
                plan.push(Arc::new(Planned { bench: bench.clone(), path: folder.join(format!("{name}.{BUCKET_ENDING}")), put: Some(Put { bytes: json.into_bytes(), digest: digest.clone(), things }) }));
            }
            now.buckets.insert(name, digest);
        }
        for name in disk.buckets.keys().filter(|name| !now.buckets.contains_key(*name)) {
            plan.push(Arc::new(Planned { bench: bench.clone(), path: folder.join(format!("{name}.{BUCKET_ENDING}")), put: None }));
        }
        // Not while a bucket does not read: what that bucket was to hold of the old file
        // is still only in the old file.
        match disk.legacy {
            Legacy::Read if disk.unreadable.is_empty() => plan.push(Arc::new(Planned { bench: bench.clone(), path: root.join(crate::workbench::LEGACY_RECORD), put: None })),
            legacy => now.legacy = legacy,
        }
        Ok((plan, now))
    }

    /// The record of a registry as it now stands: every thing some diagram draws, with
    /// what its entry says. A thing nothing draws any more is left out — unless a file
    /// would not read, when what the record had is kept: the thing may be in that file.
    /// What only the export defines is the export's and is not here.
    pub fn of(registry: &Registry) -> Record {
        let mut things: Vec<Thing> = Vec::new();
        let mut held: HashSet<Key> = HashSet::new();
        for e in registry.entries.values().filter(|e| !e.drawn.is_empty()) {
            let thing = Thing::of(e.key.kind, &e.name, e.said());
            if held.insert(thing.key()) {
                things.push(thing);
            }
        }
        if registry.unread {
            for t in registry.record.iter().flat_map(|r| &r.things) {
                if held.insert(t.key()) {
                    things.push(t.clone());
                }
            }
        }
        things.sort_by_cached_key(|t| (t.kind.slug(), t.key().token()));
        Record { version: RECORD_VERSION, things }
    }

    /// The things of `rids` brought up to date with what `index` says of them, as their
    /// shapes are when an import's is taken: the record follows the export. How many
    /// were changed.
    pub fn bring_up_to_date(&mut self, index: &Index, rids: &HashSet<String>) -> usize {
        let mut changed = 0;
        for t in &mut self.things {
            let Some(defined) = t.rid.as_ref().filter(|rid| rids.contains(*rid)).and_then(|rid| index.definition(rid)) else { continue };
            // On a shape, since that is what a definition is applied to: what the export
            // never says of it is kept.
            let mut scratch = Document::on(View::Ontology);
            let id = scratch.add(t.kind, t.name.clone(), 0.0, 0.0);
            let Some(e) = scratch.element_mut(id) else { continue };
            t.said().put_on(e);
            defined.apply(e);
            let now = Thing::of(t.kind, &e.display(), Said::of(e));
            if now != *t {
                *t = now;
                changed += 1;
            }
        }
        changed
    }
}

/// One file a save of the record comes to: its bytes, with the digest and the things
/// they are, or nothing — the file removed.
pub struct Planned {
    bench: Arc<Dir>,
    path: PathBuf,
    put: Option<Put>,
}

struct Put {
    bytes: Vec<u8>,
    digest: String,
    things: Vec<Thing>,
}

/// All registry I/O uses a single component relative to an open directory. A path
/// checked before the writer thread runs can point somewhere else when it wakes.
fn regular_record(dir: &Dir, name: &Path) -> io::Result<cap_std::fs::Metadata> {
    let meta = dir.symlink_metadata(name)?;
    if !meta.is_file() { return Err(io::Error::other("replace the registry entry with a regular file")); }
    Ok(meta)
}

fn write_bucket(dir: &Dir, name: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let permissions = match regular_record(dir, name) {
        Ok(meta) => Some(meta.permissions()),
        Err(why) if why.kind() == io::ErrorKind::NotFound => None,
        Err(why) => return Err(why),
    };
    let (temp, mut file) = loop {
        let temp = format!(".{}-{}.writing", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        match dir.open_with(&temp, OpenOptions::new().create_new(true).write(true)) {
            Ok(file) => break (temp, file),
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(why) => return Err(why),
        }
    };
    let written = (|| {
        if let Some(permissions) = permissions { file.set_permissions(permissions)?; }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        dir.rename(&temp, dir, name)
    })();
    if written.is_err() { let _ = dir.remove_file(temp); }
    written
}

/// Carry out a plan: the buckets written at once, across threads — each is a file of its
/// own, and writing one waits on the disk — then the files that go, the version-1 file
/// last, once everything it held is in its bucket.
fn carry_out(plan: &[Arc<Planned>]) -> std::io::Result<()> {
    let Some(first) = plan.first() else { return Ok(()) };
    let bench = &first.bench;
    let puts: Vec<_> = plan.iter().filter(|p| p.put.is_some()).collect();
    if !puts.is_empty() {
        match bench.create_dir(crate::workbench::RECORD) {
            Err(why) if why.kind() != io::ErrorKind::AlreadyExists => return Err(why),
            _ => {}
        }
    }
    let buckets = match bench.open_dir_nofollow(crate::workbench::RECORD) {
        Ok(dir) => Some(dir),
        Err(why) if why.kind() == io::ErrorKind::NotFound && puts.is_empty() => None,
        Err(why) => return Err(why),
    };
    if let Some(dir) = &buckets {
        let paths: Vec<_> = puts.iter().map(|p| p.path.clone()).collect();
        let bytes: HashMap<_, _> = puts.iter().filter_map(|p| Some((p.path.as_path(), p.put.as_ref()?.bytes.as_slice()))).collect();
        // A write on a share is mostly waiting on the disk.
        for written in read_all(&paths, 16, |path| write_bucket(dir, path.file_name().unwrap().as_ref(), bytes[path])) {
            written?;
        }
    }
    for gone in plan.iter().filter(|p| p.put.is_none()) {
        let name: &Path = gone.path.file_name().unwrap().as_ref();
        let dir = if name == Path::new(crate::workbench::LEGACY_RECORD) { bench } else if let Some(dir) = &buckets { dir } else { continue };
        match regular_record(dir, name).and_then(|_| dir.remove_file(name)) {
            Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
            _ => {}
        }
    }
    Ok(())
}

/// What the [`Writer`] has been handed and not yet written, by path: read by
/// [`Record::read`] as written. A save's files are only the record once they land, and the
/// app reads the folder again at once — after a decision, to show it — so without this a
/// reading begun before the write finished would find the record as it was and, kept,
/// write that back over the decision.
static PENDING: std::sync::LazyLock<std::sync::Mutex<HashMap<PathBuf, Arc<Planned>>>> = std::sync::LazyLock::new(Default::default);

fn pending() -> std::sync::MutexGuard<'static, HashMap<PathBuf, Arc<Planned>>> {
    PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What is pending of the workbench at `root`: its record's buckets and its version-1 file.
fn pending_under(root: &Path) -> HashMap<PathBuf, Arc<Planned>> {
    let (folder, legacy) = (root.join(crate::workbench::RECORD), root.join(crate::workbench::LEGACY_RECORD));
    pending().iter().filter(|(path, _)| path.parent() == Some(folder.as_path()) || **path == legacy).map(|(p, w)| (p.clone(), w.clone())).collect()
}

/// A plan handed over: read as written from now on.
fn hold(plan: &[Arc<Planned>]) {
    let mut held = pending();
    for p in plan {
        held.insert(p.path.clone(), p.clone());
    }
}

/// A plan written, or given up: what the folder says is the record again — but not where
/// a later plan for the same file is still to be written.
fn release(plan: &[Arc<Planned>]) {
    let mut held = pending();
    for p in plan {
        if held.get(&p.path).is_some_and(|now| Arc::ptr_eq(now, p)) {
            held.remove(&p.path);
        }
    }
}

/// The name of the writer's thread, for the panic hook in `main`: a panic there loses a
/// write, and must not put the terminal back under a running app.
pub const WRITER: &str = "shapes-record";

/// The record written off the loop's thread. Writing every bucket of a record of
/// thousands of things takes a second on a laptop's disk and longer on a share, and the
/// app stood still for it: on the split of a version-1 file, on an import that changed
/// many things, on a folder of diagrams moved or deleted. A save is now worked out on the
/// loop's thread ([`Record::plan`], milliseconds), held as written ([`PENDING`]) and
/// handed to one thread, which writes the plans in the order given.
///
/// `App.record_writer` is `None` unless `main` starts one, so a test's app writes where
/// it stands and can read the files back at once.
pub struct Writer {
    send: Option<std::sync::mpsc::Sender<Vec<Arc<Planned>>>>,
    /// Plans handed over and not yet written.
    writing: Arc<std::sync::atomic::AtomicUsize>,
    /// Why a write failed, for the loop to say.
    failed: Arc<std::sync::Mutex<Vec<String>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Writer {
    pub fn start() -> Option<Writer> {
        let (send, plans) = std::sync::mpsc::channel::<Vec<Arc<Planned>>>();
        let writing = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let failed: Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let (count, said) = (writing.clone(), failed.clone());
        let thread = std::thread::Builder::new()
            .name(WRITER.into())
            .spawn(move || {
                for plan in plans {
                    if let Err(why) = carry_out(&plan) {
                        said.lock().unwrap_or_else(|p| p.into_inner()).push(why.to_string());
                    }
                    release(&plan);
                    count.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }
            })
            .ok()?;
        Some(Writer { send: Some(send), writing, failed, thread: Some(thread) })
    }

    /// Write `record` over what `disk` says is there, and say what will be there. Returns
    /// at once: the files are written on the thread, and read as written until they are.
    /// `Err` is a record that is not to be written at all (a version-1 file that does not
    /// read); a write that fails is said later ([`Writer::failures`]).
    pub fn write(&self, record: &Record, root: &Path, disk: &OnDisk) -> std::io::Result<OnDisk> {
        let (plan, now) = record.plan(root, disk)?;
        if plan.is_empty() {
            return Ok(now);
        }
        hold(&plan);
        self.writing.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let handed = self.send.as_ref().map(|send| send.send(plan.clone()));
        if !matches!(handed, Some(Ok(()))) {
            // The thread is gone: written here, as with no writer.
            self.writing.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            let written = carry_out(&plan);
            release(&plan);
            written?;
        }
        Ok(now)
    }

    /// Whether a write is still to land.
    pub fn writing(&self) -> bool {
        self.writing.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    /// Whether a write has failed since the last asking — a look, which takes nothing.
    pub fn has_failed(&self) -> bool {
        !self.failed.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
    }

    /// Why each write that failed did, since the last asking.
    pub fn failures(&self) -> Vec<String> {
        std::mem::take(&mut *self.failed.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Wait for every write handed over to land, and say why any did not.
    pub fn finish(mut self) -> Vec<String> {
        self.send = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.failures()
    }
}

/// The bucket a file of the record's folder is, by its name: two hex digits and the
/// ending. Anything else in the folder — a merge's `.orig`, a save's file beside — is not.
fn bucket_name(file: &str) -> Option<String> {
    let name = file.strip_suffix(BUCKET_ENDING)?.strip_suffix('.')?;
    (name.len() == 2 && name.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| name.to_string())
}

/// What a file looks like from outside: its size, when it was written, and — where the
/// system says — which file it is and when that last changed. Two the same is the same
/// bytes, by the same rule `watch.rs` looks at a folder with.
///
/// The node and the time it changed are a Unix system's: a save is a rename
/// (`persistence::write_atomic`), so a file saved is a new node, and the time a node
/// changed is set by the system and by no tool — `touch` and an unpacked archive set the
/// time written, not that. Where there is no node a file is known by size and time alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    written: SystemTime,
    #[cfg(unix)]
    node: (u64, u64, i64, i64),
}

impl Stamp {
    /// The stamp of the file at `path`, or `None` where it is not there or the system
    /// does not say when it was written — such a file is read every time.
    fn of(path: &Path) -> Option<Stamp> {
        Self::from_meta(&std::fs::metadata(path).ok()?)
    }

    fn from_meta(meta: &std::fs::Metadata) -> Option<Stamp> {
        if !meta.is_file() { return None; }
        #[cfg(unix)]
        let node = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        Some(Stamp {
            len: meta.len(),
            written: meta.modified().ok()?,
            #[cfg(unix)]
            node,
        })
    }

    /// Whether `other` is this file under another name: the same node, of the same size,
    /// written at the same time. Not the time the node changed, which a rename sets on
    /// some systems. Never where there is no node: two files of one size written in one
    /// moment are two files.
    fn moved_to(&self, other: &Stamp) -> bool {
        #[cfg(unix)]
        return self.len == other.len && self.written == other.written && (self.node.0, self.node.1) == (other.node.0, other.node.1);
        #[cfg(not(unix))]
        return { let _ = other; false };
    }
}

/// How long ago a file must have been written, when it is read, for what was read to be
/// kept on its stamp. A file written inside this may be written again inside the same
/// tick of a coarse clock — a share keeps the time to two seconds — and look as it did;
/// it is read again until it is older. A file just saved is so read twice, which is the
/// one file there was to read.
const SETTLED: std::time::Duration = std::time::Duration::from_secs(3);

struct Kept<T> {
    stamp: Stamp,
    settled: bool,
    value: Arc<T>,
}

/// What was read of each file, by its path, with the stamp it had: a file whose stamp is
/// the same is not read again. One for the whole app, and not one a registry, so that the
/// watch's thread, a switch's reading ahead, `--check` and a portfolio export all have
/// what the others read. A file that has gone from under the folder being read is
/// forgotten as it is read.
///
/// It is what lets a workbench of thousands of shapes be read again at every save, rename
/// and move: the files that changed are read, and what the others said is folded in again
/// from here (`build`), which is a moment's work beside opening and parsing them.
struct Readings<T> {
    kept: std::sync::Mutex<HashMap<PathBuf, Kept<T>>>,
}

impl<T> Default for Readings<T> {
    fn default() -> Self {
        Readings { kept: std::sync::Mutex::new(HashMap::new()) }
    }
}

impl<T> Readings<T> {
    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Kept<T>>> {
        // A panic while holding it leaves nothing half-done: a value is put in whole.
        self.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What was read of `path`, if it has not changed since.
    fn fresh(&self, path: &Path, stamp: Stamp) -> Option<Arc<T>> {
        self.kept().get(path).filter(|k| k.settled && k.stamp == stamp).map(|k| k.value.clone())
    }

    /// What was read of the file whose stamp is `stamp` under another path — a file
    /// renamed or moved is the node it was, with the bytes it had ([`Stamp::moved_to`]).
    fn moved(&self, stamp: Stamp) -> Option<Arc<T>> {
        self.kept().values().find(|k| k.settled && k.stamp.moved_to(&stamp)).map(|k| k.value.clone())
    }

    /// Keep what was read of `path`, whose stamp was `stamp` before it was read at `at`.
    fn keep(&self, path: PathBuf, stamp: Stamp, at: SystemTime, value: Arc<T>) {
        let settled = stamp.written.checked_add(SETTLED).is_some_and(|by| by <= at);
        self.kept().insert(path, Kept { stamp, settled, value });
    }

    /// One file, read only if it has changed: `None` where it is not there.
    fn cached(&self, path: &Path, stamp: Stamp, at: SystemTime, read: impl FnOnce() -> T) -> Arc<T> {
        if let Some(value) = self.fresh(path, stamp) {
            return value;
        }
        let value = Arc::new(read());
        self.keep(path.to_path_buf(), stamp, at, value.clone());
        value
    }

    /// Forget every file under `folder` that is not one of `there`.
    fn forget_under(&self, folder: &Path, there: &HashSet<PathBuf>) {
        self.kept().retain(|path, _| !path.starts_with(folder) || there.contains(path));
    }
}

/// One distinct element, as the registry currently understands it — what the record says
/// of it, or with no record of it what its sightings say put together: whichever had the
/// most properties (the most complete definition), first seen breaking a tie. `seen_in` is how many diagrams draw it at all — shown in the workbench row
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
    /// order read. The fields above are the record's, or with none these put together;
    /// this is for asking which diagrams do not say what the record says
    /// ([`Registry::drift`]). Empty for a thing only the export defines.
    pub drawn: Vec<(PathBuf, Said)>,
}

impl Entry {
    /// What the registry says of it.
    pub fn said(&self) -> Said {
        let some = |s: &Option<String>| s.clone().filter(|s| !s.is_empty());
        Said { rid: some(&self.rid), api_name: some(&self.api_name), properties: self.properties.clone(), status: self.status, facts: self.facts.clone(), tags: self.tags.clone() }
    }

    /// Make the registry say this of it.
    fn take(&mut self, said: &Said) {
        self.rid = said.rid.clone();
        self.api_name = said.api_name.clone();
        self.properties = said.properties.clone();
        self.status = said.status;
        self.facts = said.facts.clone();
        self.tags = said.tags.clone();
    }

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
    /// The workbench's own lists — its data classifications and criticality tiers — as
    /// its folder has them ([`workbench::scheme`]). Here because the registry is what is
    /// read of a workbench and goes where it goes: kept on a switch, brought by the watch.
    pub scheme: crate::ontology::Scheme,
    /// The workbench's catalogue of principles and standards, as its pages have it
    /// ([`crate::standards::read`]) — here for the reason the scheme is. Empty for a
    /// workbench that names no pages.
    pub catalogue: std::sync::Arc<crate::standards::Catalogue>,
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
    /// The diagram files marked experimental, by path, read off each file the same way: a
    /// proposal. What they draw is in `entries`, `edges` and `nestings` like any
    /// diagram's — a proposal is part of the model — and a thing only such files draw is
    /// not settled ([`Registry::proposed`]).
    pub experimental: HashSet<PathBuf>,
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
    /// The record the workbench keeps, as its file had it when this was compiled — `None`
    /// where it keeps none yet, and the entries are what the diagrams say put together.
    pub record: Option<Record>,
    /// Why the record's file would not read, where it is there and does not. The entries
    /// are then the diagrams' own, and nothing is written over the file.
    pub record_error: Option<String>,
    /// What the folder holds of the record, file by file: what a save is written over.
    pub record_disk: OnDisk,
    /// How many diagram files were opened and parsed to compile this: the rest had not
    /// changed since they were last read, and what they say was taken from then.
    pub files_read: usize,
    /// Some diagram file would not read: what it draws is not known, so a thing the
    /// record has and nothing read draws is not taken for gone.
    pub unread: bool,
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
    /// Whether a thing is not settled: it says so itself (`Status::Experimental`), or
    /// every diagram that draws it on a layer is marked experimental — a proposal. A
    /// thing a settled diagram draws as well is settled, and one only the export defines
    /// is the export's. The one place it is decided, for what a summary marks.
    pub fn proposed(&self, entry: &Entry) -> bool {
        entry.status == Status::Experimental || (!entry.drawn.is_empty() && entry.drawn.iter().all(|(path, _)| self.experimental.contains(path)))
    }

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

    /// The entry a shape of `kind`, known as `key` and called `name`, is judged against:
    /// its own, or a namesake's — the same kind and name — that names the thing more
    /// surely. A hand-drawn `Customer` is the `Customer` that has a RID until it is
    /// renamed, and taking what the registry says is how it is given the RID; two that
    /// each have a RID are two things, and each is judged against its own. With no entry
    /// of its own it is a namesake's, the surest. The one place a shape is matched to
    /// what the registry holds.
    fn record_for(&self, kind: ShapeKind, key: &Key, name: &str) -> Option<&Entry> {
        let own = self.entries.get(key);
        // The entries are in no order, and which is found first must not change by the run.
        let surest = self.entries.values().filter(|n| n.key.kind == kind && n.key != *key && n.name == name).min_by_key(|n| (n.key.strength(), n.key.token()));
        match surest {
            Some(n) if own.is_none() || n.key.strength() < key.strength() => Some(n),
            _ => own,
        }
    }

    /// What the registry says of the thing `e` draws, where `e` does not say the same.
    /// `own` is the file the diagram being judged is kept in.
    ///
    /// The one place it is judged that a shape is not drawn as the workbench has it, and
    /// it is judged against the record and nothing else — never against another diagram,
    /// so a difference has one direction. Two things are not judged. A thing only `own`
    /// draws is that diagram's to say: there is nobody to differ from, and the record
    /// follows the file when it is saved (`Registry::follow`). And a shape that has a RID
    /// is the export's to judge ([`Conflict`]) wherever only the export defines the
    /// thing; one of the export's name with no RID is asked, and converting it is how it
    /// is given the RID.
    pub fn drawn_otherwise(&self, e: &Element, own: Option<&Path>) -> Option<Otherwise> {
        let name = e.display();
        if e.kind.is_sketch() || name.trim().is_empty() {
            return None;
        }
        let (key, mine) = (Key::of(e), Said::of(e));
        let record = self.record_for(e.kind, &key, &name)?;
        if match record.drawn.is_empty() {
            true => mine.rid.is_some(),
            false => record.drawn.iter().all(|(path, _)| own == Some(path.as_path())),
        } {
            return None;
        }
        let said = record.said();
        if said == mine {
            return None;
        }
        let mut files: Vec<PathBuf> = Vec::new();
        for (path, _) in record.drawn.iter().filter(|(path, _)| own != Some(path.as_path())) {
            if !files.contains(path) {
                files.push(path.clone());
            }
        }
        Some(Otherwise { key: record.key.clone(), differs_in: mine.differs_in(&said), differences: mine.differences(&said), said, files })
    }

    /// Every thing some diagram draws otherwise than the registry says, as the files are
    /// saved: each thing once, by name, with every file that differs. Judged as
    /// [`Registry::drawn_otherwise`] judges a shape — the same record, the same two
    /// things left alone — of each file's sighting.
    pub fn drift(&self) -> Vec<Drift> {
        let mut drawn: Vec<&Entry> = self.entries.values().filter(|e| !e.drawn.is_empty() && !e.key.kind.is_sketch() && !e.name.trim().is_empty()).collect();
        drawn.sort_by_cached_key(|e| (e.name.clone(), e.key.token()));
        let mut out: Vec<Drift> = Vec::new();
        for e in drawn {
            let Some(record) = self.record_for(e.key.kind, &e.key, &e.name) else { continue };
            let said = record.said();
            for (path, sighting) in &e.drawn {
                let alone = match record.drawn.is_empty() {
                    true => sighting.rid.is_some(),
                    false => record.drawn.iter().all(|(p, _)| p == path),
                };
                if alone || *sighting == said {
                    continue;
                }
                let at = match out.iter().position(|d| d.key == record.key) {
                    Some(at) => at,
                    None => {
                        out.push(Drift { key: record.key.clone(), name: record.name.clone(), said: said.clone(), places: Vec::new() });
                        out.len() - 1
                    }
                };
                if !out[at].places.iter().any(|(p, _)| p == path) {
                    out[at].places.push((path.clone(), sighting.differs_in(&said)));
                }
            }
        }
        out
    }

    /// Make the registry say `said` of the thing whose record is known as `key`: the
    /// one place a record is changed by a decision. In memory; `App` writes the file.
    pub fn set(&mut self, key: &Key, said: &Said) -> bool {
        match self.entries.get_mut(key) {
            Some(e) => {
                e.take(said);
                true
            }
            None => false,
        }
    }

    /// The record follows a file just saved, for every thing that file alone draws:
    /// nobody else says anything of it, so what the file says is what is so. Whether
    /// anything changed.
    pub fn follow(&mut self, saved: &Path) -> bool {
        let mut changed = false;
        for e in self.entries.values_mut() {
            let Some((_, first)) = e.drawn.first() else { continue };
            if e.drawn.iter().all(|(path, _)| path == saved) && e.said() != *first {
                let first = first.clone();
                e.take(&first);
                changed = true;
            }
        }
        changed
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

/// `read` of every file, in the order given.
///
/// Reading a workbench is mostly this — opening each file and parsing its JSON — and each
/// file is independent of the rest, so they are shared out over `threads` threads, each
/// taking the next file nobody has. A few files are not worth a thread, and are read where
/// they stand.
fn read_all<T: Send>(paths: &[PathBuf], threads: usize, read: impl Fn(&Path) -> T + Sync) -> Vec<T> {
    /// Fewer than this, and starting threads costs more than the reading.
    const WORTH_SHARING: usize = 8;
    let threads = threads.min(paths.len());
    if threads < 2 || paths.len() < WORTH_SHARING {
        return paths.iter().map(|p| read(p)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let read = &read;
    let done: Vec<Vec<(usize, T)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(path) = paths.get(i) else { break };
                        mine.push((i, read(path)));
                    }
                    mine
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    let mut done: Vec<(usize, T)> = done.into_iter().flatten().collect();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, t)| t).collect()
}

/// One shape as a file draws it: what it is known as, its name, its RID and API name as
/// the file has them — empty or not, since that is what an entry first takes — and what
/// it says.
struct Sighting {
    key: Key,
    name: String,
    rid: Option<String>,
    api_name: Option<String>,
    said: Said,
}

/// What one diagram file says of the model, read off it alone: everything [`build`] takes
/// from a file, in the file's own order, so that a file nobody has changed is not opened
/// again. Nothing in it names the file: a file renamed or moved is the same reading under
/// its new path ([`Readings::moved`]).
struct Reading {
    deprecated: bool,
    experimental: bool,
    kinds: Vec<&'static str>,
    review: crate::model::ReviewState,
    /// Turned down by a review: nothing below is read of it.
    not_approved: bool,
    /// Every shape on a layer, layer after layer, tab after tab.
    shapes: Vec<Sighting>,
    edges: Vec<Edge>,
    /// Each nesting: the thing, the box, the tab and the layer.
    nestings: Vec<(String, String, String, String)>,
    /// What the frames draw, by what each shape is known as.
    framed: Vec<Key>,
}

impl Reading {
    fn of(ws: crate::model::Workspace) -> Reading {
        let mut kinds: Vec<&'static str> = Vec::new();
        for kind in ws.tabs.iter().filter_map(|t| t.layers.first()).map(|d| d.metadata.view.kind()) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        let mut out = Reading { deprecated: ws.deprecated, experimental: ws.experimental, kinds, review: ws.review_state(), not_approved: ws.not_approved(), shapes: Vec::new(), edges: Vec::new(), nestings: Vec::new(), framed: Vec::new() };
        // A diagram a review did not approve is no part of the model: not a shape of
        // it, not a line, not a sighting. It is still a file of the workbench — its row
        // says what kinds of tab it holds — and is listed apart.
        if out.not_approved {
            return out;
        }
        for tab in ws.tabs {
            // A frame re-presents the model and is no part of it: the model is the layers.
            // Read as one, a frame that says a service uses a database would make that an
            // edge of the workbench with nothing on any layer to bear it out, and a shape
            // sketched on a frame an element of it. What a frame draws of the model is
            // counted by `build`, as a sighting of something the layers have. A summary
            // is the same: it draws what the model has, and says nothing of its own.
            if tab.layers.first().is_some_and(|d| d.metadata.view.crosses_layers()) {
                out.framed.extend(tab.layers[0].elements.iter().map(Key::of));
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
                    out.shapes.push(Sighting { key, name: e.display(), rid: e.rid.clone(), api_name: e.api_name.clone(), said: Said::of(e) });
                }
                known.push(local);
            }
            for (doc, local) in tab.layers.iter().zip(&known) {
                for r in &doc.relations {
                    let (Some(from_key), Some(to_key)) = (local.get(&r.from), local.get(&r.to)) else { continue };
                    out.edges.push(Edge { tail_label: r.tail_label.clone(), head_label: r.head_label.clone(), center_label: r.label.clone(), facts: r.facts.clone(), ..plain(Via::Line(r.kind), from_key, to_key) });
                }
                // Where a shape is drawn is a statement too: each in the box it is directly
                // in. Read off position here, as everywhere — nothing in the file says it.
                for (thing, boundary) in doc.nested() {
                    if let (Some(from_key), Some(to_key)) = (local.get(&thing), local.get(&boundary)) {
                        out.edges.push(plain(Via::Within, from_key, to_key));
                        out.nestings.push((from_key.token(), to_key.token(), tab.name.clone(), doc.metadata.view.name().to_string()));
                    }
                }
                // A reference whose target has been deleted names nothing, and is no edge.
                for e in &doc.elements {
                    for to in &e.refs {
                        let target = tab.layers.iter().position(|d| d.metadata.view == View::of(to.layer)).and_then(|at| known[at].get(&to.id));
                        if let (Some(from_key), Some(to_key)) = (local.get(&e.id), target) {
                            out.edges.push(plain(Via::Reference, from_key, to_key));
                        }
                    }
                }
            }
        }
        out
    }
}

/// What was read of one diagram file: `None` for one that would not load.
type FileReading = Arc<Option<Reading>>;

/// What was read of each diagram file.
static DIAGRAMS: std::sync::LazyLock<Readings<Option<Reading>>> = std::sync::LazyLock::new(Readings::default);

/// What every diagram file under `root` says, in the panel's order, each read only if it
/// has changed since it was last read — and how many were. A file that changed is read
/// on the cores; a file renamed or moved is the reading it had.
fn readings(root: &Path) -> (Vec<(PathBuf, FileReading)>, usize) {
    let paths = diagram_files(root);
    let at = SystemTime::now();
    let stamps: Vec<Option<Stamp>> = paths.iter().map(|p| Stamp::of(p)).collect();
    let mut found: Vec<Option<FileReading>> = Vec::with_capacity(paths.len());
    for (path, stamp) in paths.iter().zip(&stamps) {
        let Some(stamp) = *stamp else {
            found.push(None);
            continue;
        };
        let here = DIAGRAMS.fresh(path, stamp).or_else(|| {
            let moved = DIAGRAMS.moved(stamp)?;
            DIAGRAMS.keep(path.clone(), stamp, at, moved.clone());
            Some(moved)
        });
        found.push(here);
    }
    let missing: Vec<usize> = (0..paths.len()).filter(|i| found[*i].is_none()).collect();
    let asked: Vec<PathBuf> = missing.iter().map(|i| paths[*i].clone()).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let read = read_all(&asked, threads, |p| persistence::load(p).ok().map(Reading::of));
    for (i, reading) in missing.iter().zip(read) {
        let reading = Arc::new(reading);
        if let Some(stamp) = stamps[*i] {
            DIAGRAMS.keep(paths[*i].clone(), stamp, at, reading.clone());
        }
        found[*i] = Some(reading);
    }
    DIAGRAMS.forget_under(root, &paths.iter().cloned().collect());
    (paths.into_iter().zip(found.into_iter().map(|r| r.expect("every file was found or read"))).collect(), missing.len())
}

/// Read every diagram under `root` and compile the registry — called when a workbench
/// opens and after every rescan. A file that fails to load (mid-edit, or not really this
/// app's format despite the `.json` extension) is skipped, not refused — the same leniency
/// `workbench::scan` already reads the folder with.
///
/// Only the files that changed since they were last read are opened ([`readings`]); what
/// each says is folded together here every time, in the files' order — which sighting of
/// an element stands for it depends on that order, so nothing is folded in by itself.
pub fn build(root: &Path) -> Registry {
    let mut entries: HashMap<Key, Entry> = HashMap::new();
    let mut edges = Vec::new();
    let mut nestings = Vec::new();
    let mut deprecated = HashSet::new();
    let mut experimental = HashSet::new();
    let mut not_approved = HashSet::new();
    let mut reviews = HashMap::new();
    let mut kinds: HashMap<PathBuf, Vec<&'static str>> = HashMap::new();
    // What the frames draw, by file: looked up once every layer has been read.
    let mut framed: Vec<(PathBuf, Key)> = Vec::new();
    let (read, files_read) = readings(root);
    let mut unread = false;
    for (path, reading) in read {
        let Some(reading) = reading.as_ref() else {
            unread = true;
            continue;
        };
        if reading.deprecated {
            deprecated.insert(path.clone());
        }
        if reading.experimental {
            experimental.insert(path.clone());
        }
        kinds.insert(path.clone(), reading.kinds.clone());
        reviews.insert(path.clone(), reading.review);
        if reading.not_approved {
            not_approved.insert(path);
            continue;
        }
        for s in &reading.shapes {
            let sighting = (path.clone(), s.said.clone());
            match entries.get_mut(&s.key) {
                Some(existing) => {
                    if !existing.drawn.contains(&sighting) {
                        existing.drawn.push(sighting);
                    }
                    if s.said.properties.len() > existing.properties.len() {
                        existing.name = s.name.clone();
                        existing.rid = s.rid.clone();
                        existing.api_name = s.api_name.clone();
                        existing.properties = s.said.properties.clone();
                        existing.status = s.said.status;
                    }
                    for (k, v) in &s.said.facts {
                        existing.facts.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                    for (k, v) in &s.said.tags {
                        existing.tags.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                    existing.seen_in += 1;
                    if !existing.seen_paths.contains(&path) {
                        existing.seen_paths.push(path.clone());
                    }
                }
                None => {
                    entries.insert(
                        s.key.clone(),
                        Entry {
                            key: s.key.clone(),
                            name: s.name.clone(),
                            rid: s.rid.clone(),
                            api_name: s.api_name.clone(),
                            properties: s.said.properties.clone(),
                            status: s.said.status,
                            facts: s.said.facts.clone(),
                            tags: s.said.tags.clone(),
                            seen_in: 1,
                            seen_paths: vec![path.clone()],
                            drawn: vec![sighting],
                        },
                    );
                }
            }
        }
        edges.extend(reading.edges.iter().cloned());
        nestings.extend(reading.nestings.iter().map(|(thing, boundary, tab, layer)| Nesting { thing: thing.clone(), boundary: boundary.clone(), path: path.clone(), tab: tab.clone(), layer: layer.clone() }));
        framed.extend(reading.framed.iter().map(|key| (path.clone(), key.clone())));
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
    // What the record says of a thing stands over what its sightings say put together:
    // by its key, or — a shape that has not yet been given what identifies it — by its
    // kind and name, where the record names the thing more surely.
    let (record, record_disk) = Record::read(root);
    let record_error = record_disk.error();
    if let Some(record) = &record {
        let by_key: HashMap<Key, &Thing> = record.things.iter().map(|t| (t.key(), t)).collect();
        let mut by_name: HashMap<(ShapeKind, &str), Vec<(Key, &Thing)>> = HashMap::new();
        for t in &record.things {
            by_name.entry((t.kind, t.name.as_str())).or_default().push((t.key(), t));
        }
        for e in entries.values_mut() {
            let thing = match by_key.get(&e.key) {
                Some(t) => Some(*t),
                None => by_name.get(&(e.key.kind, e.name.as_str())).and_then(|named| named.iter().filter(|(k, _)| k.strength() < e.key.strength()).min_by_key(|(k, _)| (k.strength(), k.token())).map(|(_, t)| *t)),
            };
            if let Some(t) = thing {
                e.name = t.name.clone();
                e.take(&t.said());
            }
        }
    }
    Registry { scheme: crate::workbench::scheme(root), catalogue: std::sync::Arc::new(crate::standards::read(root)), entries, edges, deprecated, experimental, not_approved, reviews, folder_reviews, kinds, nestings, record, record_error, record_disk, files_read, unread, ..Registry::default() }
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

    fn load_all(paths: &[PathBuf], threads: usize) -> Vec<Option<Workspace>> {
        read_all(paths, threads, |p| persistence::load(p).ok())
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

    #[test]
    fn the_record_follows_the_export_for_what_is_taken_so_the_shapes_brought_up_to_date_agree_with_it() {
        let index = export();
        let mut doc = Document::on(View::Ontology);
        let mine = stale_customer(&mut doc, Some(CUSTOMER));
        let stale = doc.element(mine).unwrap().clone();
        let mut record = Record { version: RECORD_VERSION, things: vec![Thing::of(stale.kind, &stale.display(), Said::of(&stale))] };
        let rids: HashSet<String> = [CUSTOMER.to_string()].into();
        assert_eq!(record.bring_up_to_date(&index, &rids), 1);
        bring_up_to_date(&index, &rids, &mut doc);
        assert_eq!(record.things[0].said(), Said::of(doc.element(mine).unwrap()), "the record and the shape took the same");
        assert_eq!(record.bring_up_to_date(&index, &rids), 0);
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
        // And what keeping each file's reading buys a workbench read again after a save:
        // every file read, then one.
        for p in &paths {
            settle(p);
        }
        let started = std::time::Instant::now();
        let cold = build(&root);
        println!("build, every file read ({}): {:?}", cold.files_read, started.elapsed());
        write_doc(&paths[0], |doc| {
            doc.add(ShapeKind::ObjectType, "Saved", 0.0, 0.0);
        });
        let started = std::time::Instant::now();
        let warm = build(&root);
        println!("build after one file saved ({} read, {} shapes): {:?}", warm.files_read, warm.entries.len(), started.elapsed());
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

    /// A file of one application layer: a system of this name, saying these facts.
    fn system(path: &Path, name: &str, facts: &[(&str, &str)]) {
        let mut doc = Document::on(View::Application);
        let id = doc.add(ShapeKind::System, name, 0.0, 0.0);
        for (k, v) in facts {
            doc.element_mut(id).unwrap().facts.insert(k.to_string(), v.to_string());
        }
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_redirected_registry_or_bucket_is_refused_even_after_planning() {
        use std::os::unix::fs::symlink;
        let root = tmp("redirect-root");
        let outside = tmp("redirect-other");
        system(&root.join("a.json"), "Encore", &[]);
        let reg = build(&root);
        let (put, disk) = Record::of(&reg).plan(&root, &reg.record_disk).unwrap();
        let (delete, _) = Record::default().plan(&root, &disk).unwrap();
        let folder = root.join(crate::workbench::RECORD);
        symlink(&outside, &folder).unwrap();
        assert!(carry_out(&put).is_err());
        assert!(carry_out(&delete).is_err());
        assert!(Record::load(&root).is_err());
        assert_eq!(outside.read_dir().unwrap().count(), 0);
        std::fs::remove_file(&folder).unwrap();
        carry_out(&put).unwrap();
        let bucket = &put[0].path;
        let marker = outside.join("marker");
        std::fs::write(&marker, b"untouched").unwrap();
        std::fs::remove_file(bucket).unwrap();
        symlink(&marker, bucket).unwrap();
        assert!(Record::load(&root).is_err());
        assert!(carry_out(&put).is_err());
        assert!(carry_out(&delete).is_err());
        assert!(bucket.is_symlink());
        assert_eq!(std::fs::read(marker).unwrap(), b"untouched");
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(outside).unwrap();
    }

    fn drifting(root: &Path) -> Vec<(String, Vec<String>)> {
        build(root).drift().iter().map(|d| (d.name.clone(), d.places.iter().map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned()).collect())).collect()
    }

    #[test]
    fn a_shape_is_judged_against_the_record_and_never_against_another_diagram() {
        let root = tmp("record");
        system(&root.join("a.json"), "Encore", &[("owner", "platform")]);
        system(&root.join("b.json"), "Encore", &[("owner", "payments")]);
        // With no record it is the first read that stands, and the other that differs:
        // one thing, listed once, and one file out of date — not each to the other.
        assert_eq!(drifting(&root), [("Encore".to_string(), vec!["b.json".to_string()])]);
        let shape = |file: &str| persistence::load(&root.join(file)).unwrap().tabs[0].layers.iter().flat_map(|d| &d.elements).next().unwrap().clone();
        let reg = build(&root);
        assert!(reg.drawn_otherwise(&shape("a.json"), Some(&root.join("a.json"))).is_none());
        assert_eq!(reg.drawn_otherwise(&shape("b.json"), Some(&root.join("b.json"))).map(|o| o.differs_in), Some(vec!["facts"]));

        // Decided the other way and kept: from then it is a.json that differs, whatever
        // order the files are read in, and b.json is as the registry has it.
        let mut reg = reg;
        let key = Key::of(&shape("b.json"));
        assert!(reg.set(&key, &Said::of(&shape("b.json"))));
        Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        assert_eq!(drifting(&root), [("Encore".to_string(), vec!["a.json".to_string()])]);
        let reg = build(&root);
        assert!(reg.drawn_otherwise(&shape("b.json"), Some(&root.join("b.json"))).is_none());
        assert!(reg.drawn_otherwise(&shape("a.json"), Some(&root.join("a.json"))).is_some());
        // The diagram brought to the record, nothing is left — and the file is rewritten
        // only where something in it changed.
        assert_eq!((rewrite_to_record(&reg, None, &root.join("a.json")), rewrite_to_record(&reg, None, &root.join("b.json"))), (Ok(1), Ok(0)));
        assert!(drifting(&root).is_empty());
        assert_eq!(shape("a.json").facts.get("owner").map(String::as_str), Some("payments"));
    }

    /// Every file of the record's folder, by name, with its bytes.
    fn buckets(root: &Path) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(root.join(crate::workbench::RECORD)).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect()
    }

    #[test]
    fn the_record_is_the_same_bytes_for_the_same_things_and_holds_what_the_diagrams_draw() {
        let root = tmp("record-bytes");
        system(&root.join("a.json"), "Encore", &[("owner", "platform"), ("vendor", "Encore Ltd")]);
        system(&root.join("b.json"), "Ledger", &[]);
        let first = build(&root);
        Record::of(&first).save(&root, &first.record_disk).unwrap();
        let written = buckets(&root);
        assert!(!written.is_empty() && written.keys().all(|name| bucket_name(name).is_some()), "{written:?}");
        // Compiled again with the record in hand, and written again: the same bytes.
        let again = build(&root);
        assert_eq!(again.record.as_ref(), Some(&Record::of(&again)));
        Record::of(&again).save(&root, &again.record_disk).unwrap();
        assert_eq!(written, buckets(&root));
        assert_eq!(again.record.unwrap().things.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Encore", "Ledger"]);
        // No sighting is in it: which files draw a thing is read off the files.
        assert!(written.values().all(|bytes| !String::from_utf8_lossy(bytes).contains(".json")));

        // What no diagram draws any more is out of the record the next time it is made —
        // but not while a file does not read: the thing may be in that file.
        std::fs::write(root.join("b.json"), "{ not a diagram").unwrap();
        let broken = build(&root);
        assert!(broken.unread);
        assert_eq!(Record::of(&broken).things.len(), 2);
        std::fs::remove_file(root.join("b.json")).unwrap();
        let gone = build(&root);
        assert_eq!(Record::of(&gone).things.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Encore"]);
        // And its bucket goes with it, unless Encore shares it.
        Record::of(&gone).save(&root, &gone.record_disk).unwrap();
        let ledger = Key { kind: ShapeKind::System, ident: Ident::Name("Ledger".into()) };
        let encore = Key { kind: ShapeKind::System, ident: Ident::Name("Encore".into()) };
        assert_eq!(buckets(&root).contains_key(&format!("{}.{BUCKET_ENDING}", bucket(&ledger))), bucket(&ledger) == bucket(&encore));
        // The folder is no row of the workbench.
        assert!(crate::workbench::scan(&root).iter().all(|n| n.name() != crate::workbench::RECORD));
    }

    #[test]
    fn a_thing_is_in_the_same_bucket_in_every_build_of_the_app() {
        // Written down, so that a change to how a bucket is chosen is seen: every
        // workbench's record would be in the wrong files after it.
        let key = |kind, ident| bucket(&Key { kind, ident });
        assert_eq!(key(ShapeKind::System, Ident::Name("Encore".into())), "2e");
        assert_eq!(key(ShapeKind::ObjectType, Ident::Rid(CUSTOMER.into())), "96");
        assert_eq!((bucket_name("3f.things"), bucket_name("3f.things.orig"), bucket_name(".3f.things.12.writing"), bucket_name("3F.things"), bucket_name("abc.things")), (Some("3f".into()), None, None, None, None));
    }

    /// A file of one application layer: a system of each name, saying who owns it.
    fn systems(path: &Path, owned: &[(&str, &str)]) {
        let mut doc = Document::on(View::Application);
        for (n, (name, owner)) in owned.iter().enumerate() {
            let id = doc.add(ShapeKind::System, *name, n as f64 * 20.0, 0.0);
            doc.element_mut(id).unwrap().facts.insert("owner".into(), owner.to_string());
        }
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    fn owner(reg: &Registry, name: &str) -> String {
        reg.entries.values().find(|e| e.name == name).and_then(|e| e.facts.get("owner").cloned()).unwrap_or_default()
    }

    #[test]
    fn a_save_writes_only_the_buckets_whose_things_changed() {
        let root = tmp("record-few");
        let names: Vec<String> = (0..40).map(|n| format!("System {n}")).collect();
        let owned: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "platform")).collect();
        systems(&root.join("estate.json"), &owned);
        let reg = build(&root);
        let disk = Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        let before = buckets(&root);
        assert!(before.len() > 10, "forty things are in many buckets: {}", before.len());
        let written = |root: &Path| -> BTreeMap<String, SystemTime> { std::fs::read_dir(root.join(crate::workbench::RECORD)).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().modified().unwrap())).collect() };
        let times = written(&root);

        // Nothing changed: nothing written.
        let mut reg = build(&root);
        assert_eq!(reg.record_disk, disk);
        let again = Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        assert_eq!((again, written(&root)), (disk, times.clone()));

        // One thing decided: its bucket is written, and no other.
        let shape = persistence::load(&root.join("estate.json")).unwrap().tabs[0].layers.iter().flat_map(|d| &d.elements).find(|e| e.display() == "System 7").unwrap().clone();
        let mut said = Said::of(&shape);
        said.facts.insert("owner".into(), "payments".into());
        assert!(reg.set(&Key::of(&shape), &said));
        Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        let after = buckets(&root);
        let changed: Vec<&String> = after.keys().filter(|name| before.get(*name) != after.get(*name)).collect();
        assert_eq!(changed, [&format!("{}.{BUCKET_ENDING}", bucket(&Key::of(&shape)))]);
        let now = written(&root);
        assert_eq!(now.iter().filter(|(name, at)| times.get(*name) != Some(at)).count(), 1, "the other buckets were not written over");
        assert_eq!(owner(&build(&root), "System 7"), "payments");
    }

    #[test]
    fn a_bucket_left_in_conflict_holds_back_its_own_shapes_and_no_others() {
        let root = tmp("record-conflict");
        let encore = Key { kind: ShapeKind::System, ident: Ident::Name("Encore".into()) };
        // A second thing in another bucket.
        let other = (0..).map(|n| format!("Ledger {n}")).find(|name| bucket(&Key { kind: ShapeKind::System, ident: Ident::Name(name.clone()) }) != bucket(&encore)).unwrap();
        systems(&root.join("a.json"), &[("Encore", "platform"), (&other, "platform")]);
        systems(&root.join("b.json"), &[("Encore", "payments"), (&other, "payments")]);
        // Both decided for b.json.
        let mut reg = build(&root);
        for e in persistence::load(&root.join("b.json")).unwrap().tabs[0].layers.iter().flat_map(|d| &d.elements) {
            assert!(reg.set(&Key::of(e), &Said::of(e)));
        }
        Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        let held = build(&root);
        assert_eq!((owner(&held, "Encore"), owner(&held, &other)), ("payments".into(), "payments".into()));

        // A merge leaves Encore's bucket in conflict.
        let conflicted = root.join(crate::workbench::RECORD).join(format!("{}.{BUCKET_ENDING}", bucket(&encore)));
        std::fs::write(&conflicted, "<<<<<<< HEAD\n").unwrap();
        let reg = build(&root);
        assert!(reg.record_error.as_deref().is_some_and(|why| why.contains(&*conflicted.to_string_lossy())), "{:?}", reg.record_error);
        assert_eq!(owner(&reg, "Encore"), "platform", "Encore is the diagrams' own, the first read standing");
        assert_eq!(owner(&reg, &other), "payments", "and the rest of the record still stands");
        assert!(reg.record_disk.refuses(&encore).is_some());
        assert!(reg.record_disk.refuses(&Key { kind: ShapeKind::System, ident: Ident::Name(other.clone()) }).is_none());
        // Kept again, the bucket in conflict is left as it is.
        Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        assert_eq!(std::fs::read_to_string(&conflicted).unwrap(), "<<<<<<< HEAD\n");
        assert!(Record::load(&root).is_err());
    }

    #[test]
    fn a_record_kept_in_one_file_is_read_and_shared_out_at_the_first_write() {
        let root = tmp("record-legacy");
        systems(&root.join("a.json"), &[("Encore", "platform"), ("Ledger", "platform")]);
        let reg = build(&root);
        // The record as a version-1 file had it, with a decision of its own.
        let mut old = Record::of(&reg);
        old.version = 1;
        old.things[0].facts.insert("owner".into(), "payments".into());
        let legacy = root.join(crate::workbench::LEGACY_RECORD);
        std::fs::write(&legacy, serde_json::to_string_pretty(&old).unwrap()).unwrap();
        let reg = build(&root);
        assert_eq!(owner(&reg, &old.things[0].name), "payments", "the old file is read");
        assert!(!root.join(crate::workbench::RECORD).exists(), "reading writes nothing");

        Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        assert!(!legacy.exists() && !buckets(&root).is_empty(), "split up, and the old file gone");
        let reg = build(&root);
        assert_eq!((owner(&reg, &old.things[0].name), reg.record.unwrap().things.len()), ("payments".into(), 2));

        // An old file that does not read is never split up, nor written over.
        std::fs::write(&legacy, "<<<<<<< HEAD").unwrap();
        let reg = build(&root);
        assert!(reg.record_error.is_some());
        let before = buckets(&root);
        assert!(Record::of(&reg).save(&root, &reg.record_disk).is_err());
        assert_eq!((std::fs::read_to_string(&legacy).unwrap(), buckets(&root)), ("<<<<<<< HEAD".to_string(), before));
    }

    #[test]
    fn a_write_not_yet_landed_is_read_as_written_and_a_later_one_for_the_same_file_stands() {
        let root = tmp("record-pending");
        systems(&root.join("a.json"), &[("Encore", "platform"), ("Ledger", "platform")]);
        let reg = build(&root);
        let (plan, _) = Record::of(&reg).plan(&root, &reg.record_disk).unwrap();
        assert!(!plan.is_empty());
        hold(&plan);
        assert!(!root.join(crate::workbench::RECORD).exists(), "nothing is on disk yet");
        let (held, disk) = Record::read(&root);
        assert_eq!(held.map(|r| r.things.len()), Some(2), "and the record is what was planned");
        assert_eq!(build(&root).record_disk, disk, "for a reading of the folder too");

        // A second plan for one of the same files, handed over before the first lands.
        let mut later = Record::of(&reg);
        later.things.retain(|t| t.name == "Encore");
        later.things[0].facts.insert("owner".into(), "payments".into());
        let (second, _) = later.plan(&root, &OnDisk::default()).unwrap();
        hold(&second);
        carry_out(&plan).unwrap();
        release(&plan);
        let encore = bucket(&Key { kind: ShapeKind::System, ident: Ident::Name("Encore".into()) });
        let path = root.join(crate::workbench::RECORD).join(format!("{encore}.{BUCKET_ENDING}"));
        assert!(pending_under(&root).contains_key(&path), "the first landing does not let go of the second");
        assert_eq!(owner(&build(&root), "Encore"), "payments");
        carry_out(&second).unwrap();
        release(&second);
        assert!(pending_under(&root).is_empty());
        assert_eq!(owner(&build(&root), "Encore"), "payments", "and on disk it says the same");
    }

    #[test]
    fn the_writer_writes_what_it_is_handed_off_the_callers_thread_and_finishes_before_it_goes() {
        let root = tmp("record-writer");
        let names: Vec<String> = (0..60).map(|n| format!("System {n}")).collect();
        let owned: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "platform")).collect();
        systems(&root.join("estate.json"), &owned);
        let reg = build(&root);
        let writer = Writer::start().unwrap();
        let disk = writer.write(&Record::of(&reg), &root, &reg.record_disk).unwrap();
        // Whether or not it has landed, the folder reads as written.
        assert_eq!(build(&root).record_disk, disk);
        assert!(writer.finish().is_empty());
        assert!(pending_under(&root).is_empty(), "nothing is held once it is written");
        assert_eq!(Record::load(&root).unwrap(), Some(Record::of(&reg)));
        assert_eq!(buckets(&root).len(), disk.buckets.len());
    }

    /// Set a file's time written an hour back: settled, so what is read of it is kept.
    fn settle(path: &Path) {
        let hour_ago = SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(hour_ago).unwrap();
    }

    /// An entry as `said` compares it: its key, the files it is seen in, and how many.
    type Seen = (String, Vec<PathBuf>, usize);

    /// What a registry says, as a comparison of two: every entry, and the lines and boxes.
    fn said(reg: &Registry) -> (Vec<Seen>, usize, usize) {
        let mut entries: Vec<Seen> = reg.entries.values().map(|e| (e.key.token(), e.seen_paths.clone(), e.seen_in)).collect();
        entries.sort();
        (entries, reg.edges.len(), reg.nestings.len())
    }

    #[test]
    fn a_file_nobody_has_changed_is_not_read_again_and_one_moved_is_the_reading_it_had() {
        let root = many("unchanged", 3, 2);
        for i in 0..3 {
            settle(&root.join(format!("d{i:03}.json")));
        }
        assert_eq!(build(&root).files_read, 3);
        let reg = build(&root);
        assert_eq!((reg.files_read, reg.entries.len()), (0, 6), "nothing changed, nothing read");

        // One changed: that one is read, and what it now says is what the registry says.
        write_doc(&root.join("d001.json"), |doc| {
            doc.add(ShapeKind::ObjectType, "Renamed", 0.0, 0.0);
        });
        settle(&root.join("d001.json"));
        let reg = build(&root);
        assert_eq!(reg.files_read, 1);
        assert!(reg.entries.values().any(|e| e.name == "Renamed") && !reg.entries.values().any(|e| e.name == "T1-0"));

        // One just written is read until it is settled: a coarse clock may not show the next.
        write_doc(&root.join("d002.json"), |doc| {
            doc.add(ShapeKind::ObjectType, "Fresh", 0.0, 0.0);
        });
        assert_eq!((build(&root).files_read, build(&root).files_read), (1, 1));
        settle(&root.join("d002.json"));
        build(&root);

        // Renamed, a file is the node it was: read again only where the system cannot say so.
        std::fs::rename(root.join("d000.json"), root.join("moved.json")).unwrap();
        let reg = build(&root);
        assert_eq!(reg.files_read, if cfg!(unix) { 0 } else { 1 });
        let moved = reg.entries.values().find(|e| e.name == "T0-0").unwrap();
        assert_eq!(moved.seen_paths, [root.join("moved.json")], "under its new name");

        // Deleted, it is gone; and what was folded from what was kept is what a cold reading says.
        std::fs::remove_file(root.join("d002.json")).unwrap();
        let warm = build(&root);
        assert!(!warm.entries.values().any(|e| e.name == "Fresh"));
        DIAGRAMS.forget_under(&root, &HashSet::new());
        let cold = build(&root);
        assert_eq!(cold.files_read, 2);
        assert_eq!(said(&warm), said(&cold));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_shape_with_nothing_to_identify_it_is_judged_against_its_namesake_that_has() {
        let root = tmp("record-surer");
        write_doc(&root.join("by-hand.json"), |doc| {
            doc.add(ShapeKind::ObjectType, "Customer", 0.0, 0.0);
        });
        write_doc(&root.join("known.json"), |doc| {
            let id = doc.add(ShapeKind::ObjectType, "Customer", 0.0, 0.0);
            doc.element_mut(id).unwrap().rid = Some("ri.ontology.main.object-type.customer".into());
        });
        // Two entries — a name is never matched to a RID — and one direction: the shape
        // drawn by hand is the one to be given the RID.
        let reg = build(&root);
        assert_eq!(reg.entries.len(), 2);
        assert_eq!(drifting(&root), [("Customer".to_string(), vec!["by-hand.json".to_string()])]);
        assert_eq!(rewrite_to_record(&reg, None, &root.join("by-hand.json")), Ok(1));
        let reg = build(&root);
        assert_eq!((reg.entries.len(), reg.drift().len()), (1, 0), "given the RID, it is the one thing");
    }
}

#[cfg(test)]
mod save_timing {
    use super::*;
    use crate::model::Workspace;

    /// `cargo test --release timing_of_saving -- --ignored --nocapture`: what a save of a
    /// record of 4000 things costs the loop's thread, with a writer and without.
    #[test]
    #[ignore]
    fn timing_of_saving_the_record() {
        let root = std::env::temp_dir().join(format!("shapes-save-timing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut doc = Document::on(View::Application);
        for n in 0..4000 {
            let id = doc.add(ShapeKind::System, format!("System {n}"), (n % 50) as f64 * 20.0, (n / 50) as f64 * 8.0);
            doc.element_mut(id).unwrap().facts.insert("owner".into(), "platform".into());
        }
        persistence::save(&Workspace::single("t".into(), doc), &root.join("estate.json")).unwrap();
        let reg = build(&root);
        let writer = Writer::start().unwrap();
        let t = std::time::Instant::now();
        let disk = writer.write(&Record::of(&reg), &root, &reg.record_disk).unwrap();
        println!("every bucket, handed to the writer: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        assert!(writer.finish().is_empty());
        println!("  and written, on its thread: {:?}", t.elapsed());
        let mut rec = Record::of(&reg);
        rec.things[0].facts.insert("owner".into(), "payments".into());
        let t = std::time::Instant::now();
        rec.save(&root, &disk).unwrap();
        println!("one bucket written where it stands: {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&root);
    }
}
