//! A workbench's own principles and standards: read from its pages, and asked of its
//! diagrams.
//!
//! The ontology is the app's — the kinds, the lines, what may refer to what — and is the
//! same for every workbench. What an enterprise holds its designs to on top of that is
//! its own: "every database says its backup", "a production node is in a security
//! group". Those are written where the enterprise already writes them, in the markdown
//! pages of its workbench, and this module reads them there. Nothing of any enterprise's
//! is in the app: with no [`PAGES`] file a workbench has no catalogue and nothing here
//! says anything.
//!
//! Three things are read off a page, and they are all this module knows of it:
//!
//! - an **entry**: a heading that starts with an id (`#### D2. Every entity is
//!   identified`) and the labelled bullets under it ([`LABELS`]). An entry is what a
//!   review's finding cites (`Finding.cites`);
//! - the **checks** an entry is shown by: names of the app's own checks
//!   (`ontology::doc::CHECKS`), so a principle the app already checks is said once, by
//!   the app, and the page only points at it;
//! - what an entry **asks** of a diagram ([`Requirement`]): that a kind says a fact, is
//!   drawn in a box, or refers to a kind — in the ontology's own words for each, and
//!   nothing else. A requirement adds to what a diagram is asked; it cannot change what
//!   the grammar allows. There is no way to write one that names a kind or a fact the
//!   ontology does not declare: such a line is listed as a problem of the catalogue.
//!
//! [`gaps`] is the one place a diagram is held to the catalogue, and what it lists is
//! advisory like every rule here: `--check` prints it, the problems list shows it, and a
//! review carries it as a finding — which may be accepted for a time
//! (`model::Accepted`), and is then on record and no longer listed as a problem.
//!
//! The pages are read as they are written. That ties the app to a layout — a heading
//! with an id, bullets with a bold label — and to nothing else on the page: the prose,
//! the tables and the order are the enterprise's. A second file in a schema of the
//! app's was the other way, and it would have been a second copy of every standard to
//! keep in step with the first.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::model::{Document, Element, ElementId, Ref};
use crate::ontology::{Scheme, ShapeKind, View};

/// The file in a workbench's folder that names the pages its catalogue is read from:
/// one a line, by its path from the folder, with a prefix before `=` where two pages
/// number their entries alike. Not a `.json` — every `.json` under a workbench is a
/// diagram — and in the workbench, not beside the app, as its lists are: a team that
/// shares the folder shares what its designs are held to.
pub const PAGES: &str = "standards.pages";

/// The labels read under an entry's heading, and what each is. Any other bullet is the
/// page's own and is passed over.
pub const LABELS: &[(&str, &str)] = &[
    ("Statement", "the entry in a sentence; Standard is read the same"),
    ("Level", "where it applies, in the page's own words"),
    ("Binds", "who it binds, in the page's own words"),
    ("Keeps", "the ids of the entries it keeps to, with a comma between: a standard's principles"),
    ("Test", "how it is shown to hold, in the page's own words"),
    ("Check", "the names of the checks of shapes --check that show it holds, with a comma between"),
    ("Requires", "what it asks of a diagram, one requirement or several with a semicolon between; a gap is a must on a proposal and a should on what exists"),
    ("Recommends", "the same, asked less firmly: a gap is a should on a proposal and a note on what exists"),
    ("Applies", "a condition every requirement of the entry is under; before a page's first entry, of the page"),
];

/// The forms a requirement takes. `kind` is a kind's name, or several with `or` between.
pub const FORMS: &[(&str, &str)] = &[
    ("<kind> says <fact>", "every shape of the kind has the fact, by the key the ontology declares for the kind"),
    ("<kind> is in <kind>", "every shape of the kind is drawn inside a box of the second kind"),
    ("<kind> refers to <kind>", "every shape of the kind has a reference to a shape of the second kind"),
    ("<kind> is referred to by <kind>", "a shape of the second kind has a reference to every shape of the kind"),
];

/// The conditions a requirement may be under, after `when`, with `and` between.
pub const CONDITIONS: &[(&str, &str)] = &[
    ("<fact> is <value>", "the shape's own fact has the value: provider is aws"),
    ("classification is <level>", "the most sensitive classification among the shape and what it refers to, down the layers, is the level; with `or above`, that level or a more sensitive one"),
    ("tier is <tier>", "the most critical tier among the shape and what refers to it, down the layers, is the tier; with `or above`, that tier or a more critical one"),
    ("proposed", "the diagram's file is marked experimental"),
    ("existing", "the diagram's file is not marked experimental"),
];

/// One principle or standard, as its page says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Entry {
    /// What it is cited by: the heading's id, after the page's prefix where it has one —
    /// `D2`, `AWS/REL5`.
    pub id: String,
    pub title: String,
    /// The page it is on, by its path from the workbench's folder, and the heading's line.
    pub page: String,
    pub line: usize,
    pub says: String,
    pub level: String,
    pub binds: String,
    pub keeps: Vec<String>,
    pub test: String,
    /// The app's checks that show it holds, by name.
    pub checks: Vec<String>,
    pub asks: Vec<Requirement>,
}

/// What a requirement asks a shape to have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// A fact, by its key.
    Says(String),
    /// To be drawn inside a box of one of these kinds.
    IsIn(Vec<ShapeKind>),
    /// A reference to a shape of one of these kinds.
    RefersTo(Vec<ShapeKind>),
    /// A reference from a shape of one of these kinds.
    ReferredBy(Vec<ShapeKind>),
}

/// What a requirement is under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    Fact(String, String),
    /// The level, and whether a more sensitive one counts.
    Classification(String, bool),
    /// The tier, and whether a more critical one counts.
    Tier(String, bool),
    Proposed,
    Existing,
}

/// One thing an entry asks of a diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    /// As the page writes it, with the conditions of its entry and its page after it.
    pub text: String,
    pub kinds: Vec<ShapeKind>,
    pub asks: Asks,
    pub when: Vec<Cond>,
    /// `Requires`, and not `Recommends`.
    pub required: bool,
}

/// A workbench's catalogue: every entry of its pages, in the pages' order, and what
/// could not be read of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalogue {
    pub entries: Vec<Entry>,
    /// What is wrong with the catalogue itself, each as it is listed: a page that is not
    /// there, an id on two pages, a requirement that names what the ontology has not.
    pub problems: Vec<String>,
    /// A digest of what the catalogue asks — the ids, the levels, the checks and the
    /// requirements, and none of the prose — so that a review can say which catalogue it
    /// was decided against (`Review.standards`) and a reworded sentence does not make
    /// every review an old one. Empty for a workbench with no catalogue.
    pub revision: String,
}

/// What an entry says while its label has been read and its words have not: the label
/// with nothing after it, the statement set out under it as a list or a table.
const SET_OUT: &str = "\u{0}";

/// An entry part way through being read: the entry, the conditions its requirements are
/// under, and each requirement as written with whether it is required.
type Open = (Entry, Vec<String>, Vec<(String, bool)>);

/// Whether a heading's first word is an entry's id: capitals and then digits, and a full
/// stop — `G1.`, `SEC10.`. A numbered section (`2.1`) and a word are not.
fn id_of(word: &str) -> Option<&str> {
    let id = word.strip_suffix('.')?;
    let letters = id.chars().take_while(|c| c.is_ascii_uppercase()).count();
    let digits = id.len() - letters;
    ((1..=6).contains(&letters) && (1..=3).contains(&digits) && id[letters..].chars().all(|c| c.is_ascii_digit())).then_some(id)
}

/// A bullet with a bold label: `- **Level:** Required.` — the label and what follows it.
fn labelled(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start().strip_prefix("- ").unwrap_or(line.trim_start()).strip_prefix("**")?;
    let (label, said) = rest.split_once("**")?;
    Some((label.trim().trim_end_matches(':').trim(), said.trim().trim_start_matches(':').trim()))
}

/// A kind by the name a page gives it: its name or its slug, in any case, with a space,
/// a hyphen or an underscore between its words.
fn kind_named(word: &str) -> Option<ShapeKind> {
    let plain = |s: &str| s.trim().to_ascii_lowercase().replace(['-', '_'], " ");
    let want = plain(word);
    ShapeKind::ALL.iter().copied().find(|k| plain(k.slug()) == want || plain(k.name()) == want)
}

/// Several kinds, `or` or a comma between. `Err` is the word that names none.
fn kinds_named(words: &str) -> Result<Vec<ShapeKind>, String> {
    words.replace(" or ", ",").split(',').map(str::trim).filter(|w| !w.is_empty()).map(|w| kind_named(w).ok_or_else(|| w.to_string())).collect()
}

fn names(kinds: &[ShapeKind]) -> String {
    kinds.iter().map(|k| k.name().to_lowercase()).collect::<Vec<_>>().join(" or ")
}

impl Cond {
    /// One condition as a page writes it. `Err` is what is wrong with it.
    fn parse(text: &str) -> Result<Cond, String> {
        let text = text.trim();
        match text {
            "proposed" => return Ok(Cond::Proposed),
            "existing" => return Ok(Cond::Existing),
            _ => {}
        }
        let Some((what, value)) = text.split_once(" is ") else {
            return Err(format!("the condition {text:?} is not one — write <fact> is <value>, classification is <level>, tier is <tier>, proposed or existing"));
        };
        let (value, above) = match value.trim().strip_suffix(" or above") {
            Some(v) => (v.trim().to_string(), true),
            None => (value.trim().to_string(), false),
        };
        Ok(match what.trim() {
            "classification" => Cond::Classification(value, above),
            "tier" | "criticality" => Cond::Tier(value, above),
            fact => Cond::Fact(fact.to_string(), value),
        })
    }
}

impl Requirement {
    /// One requirement as a page writes it, lower case, under `applies`. `Err` is what
    /// is wrong with it and what to write.
    fn parse(text: &str, applies: &[&str], required: bool) -> Result<Requirement, String> {
        let text = text.trim().trim_end_matches('.').to_lowercase();
        let (head, own) = match text.split_once(" when ") {
            Some((head, conds)) => (head.trim(), Some(conds.trim())),
            None => (text.as_str(), None),
        };
        let conds: Vec<&str> = own.into_iter().chain(applies.iter().copied()).collect();
        let mut when = Vec::new();
        for c in conds.iter().flat_map(|c| c.split(" and ")) {
            when.push(Cond::parse(c)?);
        }
        let kinds = |words: &str| kinds_named(words).map_err(|w| format!("{w:?} is no kind of the ontology — name a kind as shapes --ontology lists it"));
        let (subject, asks) = if let Some((s, o)) = head.split_once(" is referred to by ") {
            (s, Asks::ReferredBy(kinds(o)?))
        } else if let Some((s, o)) = head.split_once(" refers to ") {
            (s, Asks::RefersTo(kinds(o)?))
        } else if let Some((s, o)) = head.split_once(" is in ") {
            (s, Asks::IsIn(kinds(o)?))
        } else if let Some((s, o)) = head.split_once(" says ") {
            (s, Asks::Says(o.trim().to_string()))
        } else {
            return Err(format!("{head:?} asks nothing shapes can read — write <kind> says <fact>, <kind> is in <kind>, <kind> refers to <kind> or <kind> is referred to by <kind>"));
        };
        let kinds = kinds(subject)?;
        // A fact is one the ontology declares for the kind: a requirement cannot ask for
        // what a shape has no place to say.
        if let Asks::Says(fact) = &asks
            && let Some(k) = kinds.iter().find(|k| !k.facts().iter().any(|f| f.key == fact))
        {
            let has = k.facts().iter().map(|f| f.key).collect::<Vec<_>>().join(", ");
            return Err(format!("{} has no fact {fact:?} — its facts are: {has}", k.name().to_lowercase()));
        }
        let text = match conds.is_empty() {
            true => head.to_string(),
            false => format!("{head} when {}", conds.join(" and ")),
        };
        Ok(Requirement { text, kinds, asks, when, required })
    }

    /// What a shape that does not meet it is said to lack: `says no backup`.
    fn lacks(&self) -> String {
        match &self.asks {
            Asks::Says(fact) => format!("says no {fact}"),
            Asks::IsIn(kinds) => format!("is in no {}", names(kinds)),
            Asks::RefersTo(kinds) => format!("refers to no {}", names(kinds)),
            Asks::ReferredBy(kinds) => format!("is referred to by no {}", names(kinds)),
        }
    }
}

impl Catalogue {
    /// Whether the workbench has no catalogue at all.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.problems.is_empty()
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The entries a check of the app's is said to show, by their ids.
    pub fn shown_by(&self, check: &str) -> Vec<String> {
        self.entries.iter().filter(|e| e.checks.iter().any(|c| c == check)).map(|e| e.id.clone()).collect()
    }

    /// The catalogue of a workbench whose [`PAGES`] file says `pages` and whose page at
    /// a path reads as `read` gives — `None` for one that is not there. Reads no disk
    /// itself, so a test hands it the words.
    pub fn of(pages: &str, read: impl Fn(&str) -> Option<String>) -> Catalogue {
        let mut cat = Catalogue::default();
        for line in pages.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (prefix, path) = match line.split_once('=') {
                Some((prefix, path)) => (prefix.trim(), path.trim()),
                None => ("", line),
            };
            match read(path) {
                Some(text) => cat.read_page(prefix, path, &text),
                None => cat.problems.push(format!("{path} is listed in {PAGES} and is not a file of the workbench — write its path from the workbench's folder, or take the line out")),
            }
        }
        // An id is one entry's: a finding that cites it means one thing.
        let mut seen: HashMap<&str, &str> = HashMap::new();
        let mut twice = Vec::new();
        for e in &cat.entries {
            if let Some(first) = seen.insert(&e.id, &e.page).filter(|_| !twice.contains(&e.id)) {
                cat.problems.push(format!("{} is an entry of {first} and of {} — give one page a prefix in {PAGES}, as AWS = {}", e.id, e.page, e.page));
                twice.push(e.id.clone());
            }
        }
        let ids: HashSet<&str> = cat.entries.iter().map(|e| e.id.as_str()).collect();
        let checks: Vec<&str> = crate::ontology::doc::CHECKS.iter().map(|c| c.name).collect();
        for e in &cat.entries {
            for kept in e.keeps.iter().filter(|k| !ids.contains(k.as_str())) {
                cat.problems.push(format!("{} keeps {kept}, which is no entry of the catalogue — write an entry's id, or list its page in {PAGES}", e.id));
            }
            for check in e.checks.iter().filter(|c| !checks.contains(&c.as_str())) {
                cat.problems.push(format!("{} names the check {check:?}, which shapes --check does not have — its checks are: {}", e.id, checks.join(", ")));
            }
        }
        cat.revision = cat.digest();
        cat
    }

    /// One page's entries, added to the catalogue with `prefix` before each id.
    fn read_page(&mut self, prefix: &str, path: &str, text: &str) {
        let mut page_applies: Vec<String> = Vec::new();
        // The entry being read, the conditions its requirements are under, and its
        // requirements as written — parsed when the entry ends, with every condition.
        let mut open: Option<Open> = None;
        let close = |open: &mut Option<Open>, page_applies: &[String], cat: &mut Catalogue| {
            let Some((mut entry, applies, asked)) = open.take() else { return };
            let under: Vec<&str> = applies.iter().chain(page_applies).map(String::as_str).collect();
            for (text, required) in asked {
                match Requirement::parse(&text, &under, required) {
                    Ok(r) => entry.asks.push(r),
                    Err(why) => cat.problems.push(format!("{} in {path}: {why}", entry.id)),
                }
            }
            // Set out as a table under its label, it is read on its page: the entry
            // says its title.
            if entry.says == SET_OUT {
                entry.says = entry.title.clone();
            }
            if entry.says.is_empty() {
                cat.problems.push(format!("{} in {path} has no Statement and no Standard — write one under its heading, as a bullet: - **Statement:** …", entry.id));
            }
            cat.entries.push(entry);
        };
        // The label whose words run on to the next line, for a sentence broken over two.
        let mut running: Option<&'static str> = None;
        for (n, line) in text.lines().enumerate() {
            if line.starts_with('#') {
                close(&mut open, &page_applies, self);
                running = None;
                let words = line.trim_start_matches('#').trim();
                let (first, title) = words.split_once(' ').unwrap_or((words, ""));
                if let Some(id) = id_of(first) {
                    let id = if prefix.is_empty() { id.to_string() } else { format!("{prefix}/{id}") };
                    open = Some((Entry { id, title: title.trim().to_string(), page: path.to_string(), line: n + 1, ..Entry::default() }, Vec::new(), Vec::new()));
                }
                continue;
            }
            let Some((label, said)) = labelled(line) else {
                // A line under a label that is not a bullet of its own goes on with it: a
                // sentence broken over two lines, or the statement set out as a list
                // under its label, an item each. A table is not read.
                let more = line.trim();
                let item = line.starts_with([' ', '\t']).then(|| more.strip_prefix("- ")).flatten();
                match (running, &mut open) {
                    (Some("says"), Some((entry, _, _))) if !more.is_empty() && (item.is_some() || !more.starts_with(['-', '|', '*'])) => {
                        let said = if entry.says == SET_OUT { String::new() } else { format!("{} ", entry.says) };
                        entry.says = format!("{said}{}", item.unwrap_or(more));
                    }
                    // An empty line ends a sentence, and not a statement that has not begun.
                    (Some("says"), Some((entry, _, _))) if more.is_empty() && entry.says == SET_OUT => {}
                    _ => running = None,
                }
                continue;
            };
            running = None;
            let label = label.to_lowercase();
            let Some((entry, applies, asked)) = &mut open else {
                if label == "applies" {
                    page_applies.push(said.trim_end_matches('.').to_lowercase());
                }
                continue;
            };
            let list = |said: &str| said.split(',').map(|w| w.trim().trim_end_matches('.').to_string()).filter(|w| !w.is_empty()).collect::<Vec<_>>();
            match label.as_str() {
                "statement" | "standard" => {
                    entry.says = if said.is_empty() { SET_OUT.to_string() } else { said.to_string() };
                    running = Some("says");
                }
                "level" => entry.level = said.to_string(),
                "binds" => entry.binds = said.to_string(),
                "keeps" => entry.keeps = list(said),
                "test" => entry.test = said.to_string(),
                "check" => entry.checks = list(said).into_iter().map(|c| c.trim_matches('`').to_lowercase()).collect(),
                "requires" | "recommends" => asked.extend(said.split(';').map(str::trim).filter(|r| !r.is_empty()).map(|r| (r.trim_matches('`').to_string(), label == "requires"))),
                "applies" => applies.push(said.trim_end_matches('.').to_lowercase()),
                _ => {}
            }
        }
        close(&mut open, &page_applies, self);
    }

    fn digest(&self) -> String {
        use sha2::{Digest, Sha256};
        if self.entries.is_empty() {
            return String::new();
        }
        let mut h = Sha256::new();
        for e in &self.entries {
            for part in [e.id.as_str(), e.level.as_str()].into_iter().chain(e.checks.iter().map(String::as_str)).chain(e.asks.iter().map(|r| r.text.as_str())) {
                h.update(part.as_bytes());
                h.update([0]);
            }
            h.update([1]);
        }
        h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect()
    }

    /// The catalogue as `shapes --standards` prints it, for whoever drafts a design or a
    /// review against it: every entry with what it says and asks, how a page is read,
    /// and what is wrong with the catalogue. Every object a sorted map.
    pub fn json(&self) -> Value {
        let pairs = |rows: &[(&str, &str)]| Value::Object(rows.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>());
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                let mut m = Map::new();
                m.insert("id".into(), json!(e.id));
                m.insert("title".into(), json!(e.title));
                m.insert("page".into(), json!(e.page));
                m.insert("says".into(), json!(e.says));
                for (key, said) in [("level", &e.level), ("binds", &e.binds), ("test", &e.test)] {
                    if !said.is_empty() {
                        m.insert(key.into(), json!(said));
                    }
                }
                if !e.keeps.is_empty() {
                    m.insert("keeps".into(), json!(e.keeps));
                }
                if !e.checks.is_empty() {
                    m.insert("checks".into(), json!(e.checks));
                }
                if !e.asks.is_empty() {
                    m.insert("asks".into(), e.asks.iter().map(|r| json!({ "of": r.text, "firmly": if r.required { "requires" } else { "recommends" } })).collect());
                }
                Value::Object(m)
            })
            .collect();
        json!({
            "revision": self.revision,
            "entries": entries,
            "problems": self.problems,
            "read": {
                "pages": format!("the file {PAGES} in the workbench's folder names the pages: one a line, by its path from the folder, with a prefix and = before it where two pages number their entries alike"),
                "entry": "a heading whose first word is an id — capitals, digits and a full stop, as D2. — and the bullets under it that start with a bold label",
                "labels": pairs(LABELS),
                "requirements": pairs(FORMS),
                "conditions": pairs(CONDITIONS),
            },
            "use": [
                "A finding of a review cites the entries it is about, by id, in cites.",
                "shapes --check <file> --workbench <folder> --json lists each requirement a diagram does not meet as a finding of kind standard, with the entry in cites and the weight a gap starts at in weight. Copy the line into the finding's check and the ids into its cites.",
                "A finding the app's own check makes names in keeps the entries that check shows. Cite them.",
                "An entry with no checks and no asks is shown by evidence: where the design does not give it, write a finding of the diagram as a whole that cites the entry.",
                "Leave accepted out of a finding. A deviation is accepted by the reviewer, in :review.",
            ],
        })
    }
}

/// The catalogue of the workbench at `root`, as its folder has it. One with no [`PAGES`]
/// file has none.
pub fn read(root: &Path) -> Catalogue {
    match std::fs::read_to_string(root.join(PAGES)) {
        Ok(pages) => Catalogue::of(&pages, |page| std::fs::read_to_string(root.join(page)).ok()),
        Err(_) => Catalogue::default(),
    }
}

/// One requirement a shape does not meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// Which of the tab's diagrams the shape is on, and the shape.
    pub at: usize,
    pub thing: ElementId,
    /// The entry that asks, by its id.
    pub entry: String,
    /// What a finding of it weighs until a reviewer says otherwise.
    pub weight: crate::model::Weight,
    /// As `--check` prints it, and as a finding carries it. The one home of the words.
    pub line: String,
}

/// A tab's diagrams, with what its shapes refer to worked out once.
struct Tab<'a> {
    layers: &'a [&'a Document],
    scheme: &'a Scheme,
    proposed: bool,
    /// Each shape's tier, where something that carries one refers to it, down the
    /// layers: the most critical, as its place on the workbench's list.
    tiers: HashMap<(usize, ElementId), usize>,
    /// What each diagram's shapes are drawn in, asked once: `held` walks every pair.
    held: Vec<Vec<crate::model::Held>>,
}

impl<'a> Tab<'a> {
    fn new(layers: &'a [&'a Document], scheme: &'a Scheme, proposed: bool) -> Tab<'a> {
        let mut tab = Tab { layers, scheme, proposed, tiers: HashMap::new(), held: layers.iter().map(|d| d.held()).collect() };
        for (at, d) in layers.iter().enumerate() {
            for e in &d.elements {
                let Some(tier) = e.facts.get("criticality").and_then(|said| place(scheme.criticalities, said)) else { continue };
                let mut reached = HashSet::new();
                tab.below((at, e), &mut reached);
                for key in reached {
                    let most = tab.tiers.entry(key).or_insert(tier);
                    *most = (*most).min(tier);
                }
            }
        }
        tab
    }

    fn target(&self, r: &Ref) -> Option<(usize, &'a Element)> {
        let at = self.layers.iter().position(|d| d.metadata.view == View::of(r.layer))?;
        self.layers[at].element(r.id).map(|e| (at, e))
    }

    /// A shape and everything it refers to, and that refers to, down the layers.
    fn below(&self, (at, e): (usize, &'a Element), reached: &mut HashSet<(usize, ElementId)>) {
        if reached.insert((at, e.id)) {
            for t in e.refs.iter().filter_map(|r| self.target(r)) {
                self.below(t, reached);
            }
        }
    }

    /// The most sensitive classification among a shape and what it refers to, down the
    /// layers, as its place on the workbench's list.
    fn classification(&self, at: usize, e: &'a Element) -> Option<usize> {
        let mut reached = HashSet::new();
        self.below((at, e), &mut reached);
        reached.iter().filter_map(|(at, id)| self.layers[*at].element(*id)).filter_map(|e| e.facts.get("classification")).filter_map(|said| place(self.scheme.classifications, said)).max()
    }

    fn holds(&self, at: usize, e: &Element, cond: &Cond) -> bool {
        match cond {
            Cond::Proposed => self.proposed,
            Cond::Existing => !self.proposed,
            Cond::Fact(key, value) => e.facts.get(key.as_str()).is_some_and(|said| said.trim().eq_ignore_ascii_case(value)),
            // Least sensitive first: a more sensitive level is further along.
            Cond::Classification(level, above) => match (self.classification(at, e), place(self.scheme.classifications, level)) {
                (Some(has), Some(asked)) => has == asked || (*above && has > asked),
                _ => false,
            },
            // Most critical first: a more critical tier is nearer the start.
            Cond::Tier(tier, above) => match (self.tiers.get(&(at, e.id)), place(self.scheme.criticalities, tier)) {
                (Some(has), Some(asked)) => *has == asked || (*above && *has < asked),
                _ => false,
            },
        }
    }

    fn meets(&self, at: usize, e: &Element, asks: &Asks) -> bool {
        let doc = self.layers[at];
        match asks {
            Asks::Says(fact) => e.facts.get(fact.as_str()).is_some_and(|said| !said.trim().is_empty()),
            Asks::IsIn(kinds) => self.held[at].iter().any(|h| h.thing == e.id && !h.spans && doc.element(h.boundary).is_some_and(|b| kinds.contains(&b.kind))),
            Asks::RefersTo(kinds) => e.refs.iter().filter_map(|r| self.target(r)).any(|(_, t)| kinds.contains(&t.kind)),
            Asks::ReferredBy(kinds) => self.layers.iter().enumerate().any(|(from, d)| d.elements.iter().filter(|o| kinds.contains(&o.kind)).any(|o| o.refs.iter().filter_map(|r| self.target(r)).any(|(to, t)| to == at && t.id == e.id && from != at))),
        }
    }
}

/// Where a word is on one of the workbench's lists, in any case.
fn place(list: &[&str], said: &str) -> Option<usize> {
    list.iter().position(|l| l.eq_ignore_ascii_case(said.trim()))
}

/// What a finding of a gap weighs until a reviewer says otherwise: a proposal is held to
/// a standard more firmly than what is already running, which was built before it.
pub fn starts_at(required: bool, proposed: bool) -> crate::model::Weight {
    use crate::model::Weight;
    match (required, proposed) {
        (true, true) => Weight::Must,
        (true, false) | (false, true) => Weight::Should,
        (false, false) => Weight::Note,
    }
}

/// Every requirement of the catalogue that a tab's diagrams do not meet: a shape and an
/// entry once, in the layers' order and then the shapes'. `layers` are the tab's
/// diagrams, `proposed` whether its file is marked experimental. The one place a diagram
/// is held to a workbench's standards.
///
/// A frame, a summary and a sketch are held to nothing: their shapes are copies or are
/// no model's, and carry no references to read a classification or a tier by.
pub fn gaps(cat: &Catalogue, layers: &[&Document], scheme: &Scheme, proposed: bool) -> Vec<Gap> {
    if cat.entries.iter().all(|e| e.asks.is_empty()) {
        return Vec::new();
    }
    let tab = Tab::new(layers, scheme, proposed);
    let mut out: Vec<Gap> = Vec::new();
    for (at, d) in layers.iter().enumerate().filter(|(_, d)| d.metadata.view.is_architecture()) {
        for e in d.elements_in_order() {
            for entry in &cat.entries {
                for r in entry.asks.iter().filter(|r| r.kinds.contains(&e.kind)) {
                    if !r.when.iter().all(|c| tab.holds(at, e, c)) || tab.meets(at, e, &r.asks) {
                        continue;
                    }
                    let line = format!("standard {}: {} {} — {} (asked of {})", entry.id, e.display(), r.lacks(), entry.title, r.text);
                    if !out.iter().any(|g| g.line == line) {
                        out.push(Gap { at, thing: e.id, entry: entry.id.clone(), weight: starts_at(r.required, proposed), line });
                    }
                }
            }
        }
    }
    out
}

/// The day, as a review writes one — asked of the system once in a while and not at
/// every drawing: `blueprint::today` runs a command.
pub fn today() -> String {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static KEPT: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    match kept.as_ref() {
        Some((at, day)) if at.elapsed() < Duration::from_secs(600) => day.clone(),
        _ => {
            let day = crate::blueprint::today();
            *kept = Some((Instant::now(), day.clone()));
            day
        }
    }
}

/// The lines of a tab's check that a finding of its review has accepted and whose time
/// has not run out on `today`: on record, and not listed as a problem.
pub fn accepted_lines(review: &crate::model::Review, today: &str) -> BTreeMap<String, crate::model::Accepted> {
    review.findings.iter().filter(|f| !f.check.is_empty()).filter_map(|f| f.accepted.clone().filter(|a| a.stands(today)).map(|a| (f.check.clone(), a))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Weight;
    use crate::ontology::Layer;

    const PAGE: &str = "# Standards\n\n- **Applies:** provider is aws\n\n## 1. Purpose\n\nWords.\n\n#### REL5. Backups are kept apart\n\n- **Binds:** Workload.\n- **Standard:** A database has a backup\n  in another account.\n- **Level:** Required for Tier 1.\n- **Keeps:** I3.\n- **Requires:** database says backup when tier is tier 1\n- **Recommends:** database is in security group\n- **Test:** Each database says its backup. *In the model.*\n\n#### I3. Recover by design\n\n- **Statement:** A system recovers.\n- **Check:** primary key\n";

    fn catalogue() -> Catalogue {
        Catalogue::of("# the pages\nAWS = aws.md\n", |p| (p == "aws.md").then(|| PAGE.to_string()))
    }

    #[test]
    fn a_page_is_read_by_its_headings_and_its_labelled_bullets() {
        let cat = catalogue();
        assert_eq!(cat.entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["AWS/REL5", "AWS/I3"], "a numbered section is no entry");
        let e = cat.entry("AWS/REL5").unwrap();
        assert_eq!((e.title.as_str(), e.says.as_str(), e.level.as_str(), e.binds.as_str()), ("Backups are kept apart", "A database has a backup in another account.", "Required for Tier 1.", "Workload."));
        assert_eq!(e.asks.len(), 2);
        assert_eq!(e.asks[0].text, "database says backup when tier is tier 1 and provider is aws", "the page's condition is every requirement's");
        assert!(e.asks[0].required && !e.asks[1].required);
        assert_eq!(cat.shown_by("primary key"), ["AWS/I3"]);
        // The prefix is the page's, so what a standard keeps is looked for as written.
        assert_eq!(cat.problems, ["AWS/REL5 keeps I3, which is no entry of the catalogue — write an entry's id, or list its page in standards.pages"]);
    }

    #[test]
    fn a_statement_set_out_under_its_label_is_read_as_a_list_and_a_table_is_its_title() {
        let cat = Catalogue::of("p.md", |_| Some("#### A1. Access is least\n\n- **Standard:**\n  - *Workload:* one account a service.\n  - *Platform:* a separate provider.\n- **Level:** Required.\n\n#### A2. Zones by tier\n\n- **Standard:**\n\n  | Tier 1 | Tier 2 |\n  |---|---|\n  | Three zones. | Two. |\n\n- **Level:** Required.\n".into()));
        assert!(cat.problems.is_empty(), "{:?}", cat.problems);
        assert_eq!(cat.entries[0].says, "*Workload:* one account a service. *Platform:* a separate provider.");
        assert_eq!((cat.entries[1].says.as_str(), cat.entries[1].level.as_str()), ("Zones by tier", "Required."));
    }

    #[test]
    fn what_the_ontology_does_not_declare_cannot_be_asked_for() {
        let bad = |asks: &str| Catalogue::of("p.md", |_| Some(format!("#### A1. An entry\n\n- **Statement:** Words.\n- **Requires:** {asks}\n"))).problems;
        assert!(bad("database says colour")[0].contains("database has no fact \"colour\" — its facts are:"), "{:?}", bad("database says colour"));
        assert!(bad("widget says backup")[0].contains("\"widget\" is no kind of the ontology"));
        assert!(bad("database must be nice")[0].contains("asks nothing shapes can read"));
        assert!(bad("database says backup when sunny")[0].contains("is not one"));
        assert!(bad("database or storage says encryption; node is in security group or network").is_empty());
        let none = Catalogue::of("gone.md", |_| None);
        assert!(none.problems[0].starts_with("gone.md is listed in standards.pages and is not a file of the workbench"));
        let twice = Catalogue::of("a.md\nb.md", |_| Some("#### A1. One\n\n- **Statement:** Words.\n".into()));
        assert_eq!(twice.problems, ["A1 is an entry of a.md and of b.md — give one page a prefix in standards.pages, as AWS = b.md"]);
    }

    #[test]
    fn every_problem_of_a_catalogue_says_what_to_do() {
        let cat = Catalogue::of("gone.md\np.md", |p| (p == "p.md").then(|| "#### A1. One\n\n- **Keeps:** Z9\n- **Check:** nothing\n- **Requires:** widget says x\n".to_string()));
        assert_eq!(cat.problems.len(), 5, "{:?}", cat.problems);
        for p in &cat.problems {
            assert!(p.contains(" — "), "{p}");
        }
    }

    /// A tab of an application over a database over an entity: the service is tier 1 and
    /// the entity confidential, and both are read by the database between them.
    fn tab(provider: &str) -> Vec<Document> {
        let mut data = Document::on(View::Data);
        let entity = data.add(ShapeKind::Entity, "Order", 0.0, 0.0);
        data.element_mut(entity).unwrap().facts.insert("classification".into(), "Confidential".into());
        let mut infra = Document::on(View::Infrastructure);
        let db = infra.add(ShapeKind::Database, "orders-pg", 0.0, 0.0);
        let e = infra.element_mut(db).unwrap();
        e.facts.insert("provider".into(), provider.into());
        e.refs.push(Ref { layer: Layer::Data, id: entity });
        let mut app = Document::on(View::Application);
        let service = app.add(ShapeKind::Service, "orders", 0.0, 0.0);
        let e = app.element_mut(service).unwrap();
        e.facts.insert("criticality".into(), "Tier 1".into());
        e.refs.push(Ref { layer: Layer::Infrastructure, id: db });
        vec![data, infra, app]
    }

    #[test]
    fn a_gap_is_a_shape_that_does_not_have_what_an_entry_asks_of_its_kind() {
        let cat = catalogue();
        let docs = tab("AWS");
        let layers: Vec<&Document> = docs.iter().collect();
        let found = gaps(&cat, &layers, &Scheme::default(), true);
        assert_eq!(
            found.iter().map(|g| g.line.as_str()).collect::<Vec<_>>(),
            [
                "standard AWS/REL5: orders-pg says no backup — Backups are kept apart (asked of database says backup when tier is tier 1 and provider is aws)",
                "standard AWS/REL5: orders-pg is in no security group — Backups are kept apart (asked of database is in security group when provider is aws)",
            ]
        );
        assert_eq!((found[0].at, found[0].weight, found[1].weight), (1, Weight::Must, Weight::Should), "a proposal is held to it firmly");
        let existing = gaps(&cat, &layers, &Scheme::default(), false);
        assert_eq!((existing[0].weight, existing[1].weight), (Weight::Should, Weight::Note), "what exists was built before the standard");
        // Said, it is no gap; on another provider the page does not apply.
        let mut said = tab("aws");
        said[1].elements[0].facts.insert("backup".into(), "daily, cross-account".into());
        assert_eq!(gaps(&cat, &said.iter().collect::<Vec<_>>(), &Scheme::default(), true).len(), 1);
        assert!(gaps(&cat, &tab("azure").iter().collect::<Vec<_>>(), &Scheme::default(), true).is_empty());
    }

    #[test]
    fn a_tier_comes_down_the_references_and_a_classification_comes_up_them() {
        let asked = |asks: &str| Catalogue::of("p.md", |_| Some(format!("#### A1. An entry\n\n- **Statement:** Words.\n- **Requires:** {asks}\n")));
        let docs = tab("aws");
        let layers: Vec<&Document> = docs.iter().collect();
        let n = |asks: &str| gaps(&asked(asks), &layers, &Scheme::default(), false).len();
        assert_eq!(n("database says backup when tier is tier 1"), 1);
        assert_eq!(n("database says backup when tier is tier 2"), 0);
        assert_eq!(n("database says backup when tier is tier 2 or above"), 1);
        assert_eq!(n("database says backup when classification is confidential"), 1);
        assert_eq!(n("database says backup when classification is internal or above"), 1);
        assert_eq!(n("database says backup when classification is regulated"), 0);
        assert_eq!(n("database says backup when proposed"), 0);
        assert_eq!(n("database says backup when existing and provider is aws"), 1);
        assert_eq!(n("database refers to entity"), 0);
        assert_eq!(n("database is referred to by service"), 0);
        assert_eq!(n("database is referred to by monolith"), 1);
        assert_eq!(n("entity is referred to by database"), 0);
        assert_eq!(n("service refers to node"), 1);
    }

    #[test]
    fn the_revision_follows_what_is_asked_and_not_how_it_is_worded() {
        let of = |page: &str| Catalogue::of("p.md", |_| Some(page.to_string())).revision;
        let was = of("#### A1. One\n\n- **Statement:** Words.\n- **Requires:** database says backup\n");
        assert_eq!(was.len(), 12);
        assert_eq!(was, of("#### A1. One, reworded\n\n- **Statement:** Other words.\n- **Requires:** database says backup\n"));
        assert_ne!(was, of("#### A1. One\n\n- **Statement:** Words.\n- **Requires:** database says encryption\n"));
        assert_eq!(Catalogue::of("", |_| None).revision, "", "no catalogue, no revision");
    }
}
