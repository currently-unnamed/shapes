//! The document: elements, relations, and the little that is known about the diagram as a whole.
//!
//! This is what undo clones, what the file is, and what every view draws. It knows the
//! ontology's *names* — an element has a kind, a relation has a kind — and nothing about the
//! rules; asking whether a relation is allowed is [`lint`](Document::lint)'s job, and it asks
//! the ontology.
//!
//! Positions are in **cells**, world coordinates: `x` grows rightward, `y` grows downward, the
//! way rows do. The camera in the UI decides which part of the world is on screen; nothing
//! here knows the screen exists.

use serde::{Deserialize, Serialize};

use crate::ontology::{self, Colour, Layer, LineStyle, Notation, RelationKind, ShapeKind, View};

pub type ElementId = u32;
pub type RelationId = u32;

/// The file format of a whole workspace — every tab, and which one was open.
///
/// 4: layers. A tab holds `layers` — one diagram if it is freeform, five if it is
///    architecture, one for each layer of the model — and `layer`, the one showing. A
///    version-3 tab held a single `diagram`; it still opens, as a freeform tab or as the
///    layer its view named, with the other four empty.
/// 3: tabs. A file is a workspace of diagrams, the way a draw.io file is a set of pages. A
///    version-2 file (one bare diagram) still opens, as a workspace of one tab.
///
/// 4 (amended): a tab may carry `block` — what its title block says: title, description,
///    project, revision, who drew it, and where the block is put. Absent when nothing is
///    set, so every earlier file opens as it did and is written as it was. No bump — an
///    older build reads the file and drops the field.
/// 4 (amended): a tab may carry `review` — an architect's review of it: whether the review
///    sheet is exported, who reviewed, when, the decision, the summary, the findings, the
///    recommendations, the digest of the drawings the decision was recorded of, and the
///    reviews before it. Absent when nothing is set. No bump — an older build reads the
///    file and drops the field. (`findings` was `notes` for a day, and is still read so.)
/// 4 (amended): a finding of a review may be an object — what it `says`, its `weight`, the
///    shapes it is `about` and the line of `--check` it carries (`check`) — and a
///    recommendation one with the findings it `answers`; a review may carry `drafted_by`.
///    One that only says something is still written as the text it was, so a file with
///    no weighed finding is the bytes it was, and a text is still read. No bump: a bump
///    would shut every file this build saves to an older one, and home is shared. An
///    older build does not open a file whose review has a finding written as an object.
/// 4 (amended): a file may carry `deprecated` — the diagram is kept, and marked as no longer
///    the one to use. Absent means not, so every earlier file opens as it did. No bump.
/// 4 (amended): a finding may carry `files` — the diagrams it is about, by path from the
///    folder. Only a portfolio's review writes it (`PortfolioReview`), so a tab's review
///    is the bytes it was. No bump.
/// 4 (amended): a tab's one diagram may be a `summary` — its view says so — holding shapes
///    of any of the five layers and no relation: its lines are the model's, worked out as
///    it is drawn (`summary::Model::lines`). A file may carry `experimental` — the diagram
///    is a proposal, part of the model and marked as not yet settled. And a review may
///    carry `lines`, the digest of the lines a summary drew when its decision was
///    recorded. A summary's diagram may carry `laid`: how each of its lines is laid out
///    — bends, ports, route, a label's place — by the two shapes the line joins, and
///    nothing of what the line says. A finding may carry `cites` — the entries of the
///    workbench's catalogue of standards it is about, by id — and `accepted`: who
///    accepted what it found, why and until when. A review may carry `standards`, the
///    revision of that catalogue its decision was entered against. Each absent means
///    not, so every earlier file opens
///    as it did. No bump: an
///    older build refuses a file with a summary in it, by the name it does not know, and
///    reads the other two and drops them.
pub const WORKSPACE_VERSION: u32 = 4;

/// What a file holds: the tabs, plus the two things that belong to the whole workspace
/// rather than to any diagram — which tab was open, and whether the grid is shown.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Workspace {
    pub version: u32,
    /// Older files kept the grid here, for every tab at once. Read, applied to each tab's
    /// page on opening, and never written again.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub grid: bool,
    #[serde(default)]
    pub current: usize,
    pub tabs: Vec<Tab>,
    /// Marked in the workbench as no longer the one to use: still there, still opens, and
    /// listed struck through. A property of the file, not of anything drawn in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deprecated: bool,
    /// Marked in the workbench as a proposal: what it draws is part of the model — its
    /// shapes, its lines, where they are — and is not settled yet. A property of the
    /// file, as `deprecated` is; a summary marks what only such files draw.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub experimental: bool,
}

fn yes() -> bool {
    true
}

/// Where a diagram file is in being reviewed: what a workbench files it under.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ReviewState {
    /// Nobody has begun a review of it.
    NoReview,
    /// A review is begun and has no decision yet (`Review::in_progress`).
    InProgress,
    /// Approved, with conditions or without.
    Approved,
    /// Reviewed, and not approved.
    NotApproved,
}

impl ReviewState {
    /// In the order a diagram goes through them, and a workbench lists them.
    pub const ALL: [ReviewState; 4] = [ReviewState::NoReview, ReviewState::InProgress, ReviewState::Approved, ReviewState::NotApproved];

    pub fn name(self) -> &'static str {
        match self {
            ReviewState::NoReview => "no review",
            ReviewState::InProgress => "in progress",
            ReviewState::Approved => "approved",
            ReviewState::NotApproved => "not approved",
        }
    }

    /// The mark a file's row wears for it where the files are not filed by it: a dash,
    /// the pencil a tab wears while its review is in progress, a tick and a cross.
    pub fn mark(self) -> &'static str {
        match self {
            ReviewState::NoReview => "–",
            ReviewState::InProgress => "✎",
            ReviewState::Approved => "✓",
            ReviewState::NotApproved => "✗",
        }
    }
}

impl Workspace {
    /// Where the file is in being reviewed, by the reviews of its tabs as they now
    /// stand — a review filed in the history is not what stands; the next one is. A file
    /// is not approved if any tab's review says so; else in progress if any is begun
    /// and undecided; else approved if any is approved, with conditions or without; else
    /// nobody has reviewed it. The one place it is decided: the workbench's sections,
    /// a row's mark and what the model leaves out all ask it.
    pub fn review_state(&self) -> ReviewState {
        // What one review says is `Review::state`; a file is the furthest along of its tabs,
        // a refusal before anything.
        let states: Vec<ReviewState> = self.tabs.iter().map(|t| t.review.state()).collect();
        [ReviewState::NotApproved, ReviewState::InProgress, ReviewState::Approved].into_iter().find(|s| states.contains(s)).unwrap_or(ReviewState::NoReview)
    }

    /// Whether the file's diagram has been reviewed and not approved — explicitly: a
    /// review with no decision yet, or approved with conditions, is not this. A
    /// workbench leaves such a file out of its model (`registry::build`).
    pub fn not_approved(&self) -> bool {
        self.review_state() == ReviewState::NotApproved
    }
}

/// One tab: a name, and what is in it.
///
/// A tab is one of three things. A *freeform* tab is one diagram, a whiteboard. A *frame*
/// is one diagram too: some of a model, things of any layer together. An
/// *architecture* tab is one model seen five ways: five diagrams, one for each layer, in
/// [`View::FIVE`]'s order — and each of them knows which layer it is by its own view. They
/// are separate diagrams, not one diagram filtered, because the layers do not connect: a
/// layer has its own shapes, its own lines, its own arrangement on the page, and nothing
/// drawn on one can be moved, grouped or joined by something on another. What crosses
/// between them is a reference, and a reference names its layer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Tab {
    pub name: String,
    /// One diagram, or the five layers.
    pub layers: Vec<Document>,
    /// Which of them is showing.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub layer: usize,
    /// What the tab's title block says. On the tab and not on a diagram: an architecture
    /// tab's five layers are one model, and are described once.
    #[serde(default, skip_serializing_if = "TitleBlock::is_default")]
    pub block: TitleBlock,
    /// An architect's review of the tab. On the tab for the block's reason: the five
    /// layers are one model, and are reviewed once.
    #[serde(default, skip_serializing_if = "Review::is_default")]
    pub review: Review,
}

/// What a review came to.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// No decision is recorded.
    #[default]
    Pending,
    Approved,
    /// Approved, subject to what the notes say.
    Conditional,
    Rejected,
}

impl Decision {
    pub const ALL: [Decision; 4] = [Decision::Pending, Decision::Approved, Decision::Conditional, Decision::Rejected];

    pub fn name(self) -> &'static str {
        match self {
            Decision::Pending => "pending",
            Decision::Approved => "approved",
            Decision::Conditional => "approved with conditions",
            Decision::Rejected => "not approved",
        }
    }
}

/// The cells left clear between a kind written on a shape's top edge and the layer's chip
/// after it: one, so the edge shows between them and they read as two things.
pub const EDGE_GAP: usize = 1;

/// An architect's review of a tab, as the reviewer entered it — the record an approval
/// is evidenced by: one reviewer, one decision, a summary, findings and recommendations,
/// and the reviews before it. With `enabled` it is exported as a sheet after the tab's
/// diagrams (`blueprint::review`).
///
/// `of` is the one field nobody types: the digest (`blueprint::digest`) of the tab's
/// drawings as they were when the review was last entered. A decision is of the drawings
/// the reviewer had in front of them, and a diagram goes on being edited; the sheet sets
/// this digest beside the digest of what is exported, and says whether they are the same.
/// Without it an approval would be carried, unchanged, onto drawings nobody approved.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Review {
    /// Whether the review sheet is exported with the tab's sheets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reviewer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// The day of the review, as typed: `2026-12-15`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(default, skip_serializing_if = "Decision::is_default")]
    pub decision: Decision,
    /// What the review came to, in a paragraph.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// What the reviewer found, in the order entered. A finding's number is its place.
    #[serde(default, alias = "notes", skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    /// What is to be done next, numbered the same way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recommendations: Vec<Recommendation>,
    /// Who or what wrote the review's first draft, where that was not the reviewer: a
    /// model's name. The decision is still the reviewer's; the sheet says both.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub drafted_by: String,
    /// The digest of the drawings reviewed. Empty while no decision is recorded.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub of: String,
    /// Of a summary's review: the digest of the lines the model gave its shapes when the
    /// decision was entered (`summary::Summed::digest`). A summary keeps no line, so
    /// `of` — its shapes — is the same while the model under it changes what it says;
    /// this is what tells a reader that it has. Empty for any other tab, and for a
    /// summary sealed with no workbench in hand.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lines: String,
    /// The revision of the workbench's catalogue of standards the decision was entered
    /// against (`standards::Catalogue.revision`), written where `of` is and by nothing
    /// else. Empty with no decision, and in a workbench with no catalogue. A catalogue
    /// that asks something else since is said of the review; the decision stands.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub standards: String,
    /// The reviews before this one, the earliest first: each as it stood when the next
    /// was begun (`Review::renew`), and not changed after. The sheet lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Past>,
}

/// A review that was concluded and followed by another: what it said, and the revision
/// and the drawings it was of. Kept whole in the file; nothing in the app edits one.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Past {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reviewer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(default, skip_serializing_if = "Decision::is_default")]
    pub decision: Decision,
    /// The title block's revision when the review was filed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recommendations: Vec<Recommendation>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub drafted_by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub of: String,
}

/// What a finding asks for, which is what a decision is held to (`ontology::review`):
/// a review that approves has nothing to be put right, one that approves with conditions
/// has its conditions and nothing in the way, one that does not approve says what is.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    /// Not weighed: a finding as it was before findings had a weight, or one just typed.
    #[default]
    None,
    Must,
    Should,
    Note,
}

impl Weight {
    pub const ALL: [Weight; 4] = [Weight::None, Weight::Must, Weight::Should, Weight::Note];

    /// As it is written in the file and shown; nothing for a finding not weighed.
    pub fn name(self) -> &'static str {
        match self {
            Weight::None => "",
            Weight::Must => "must",
            Weight::Should => "should",
            Weight::Note => "note",
        }
    }

    /// What a finding of this weight asks for.
    pub fn what(self) -> &'static str {
        match self {
            Weight::None => "not weighed",
            Weight::Must => "to be put right before the diagram is approved",
            Weight::Should => "to be put right, and a condition of the approval until it is",
            Weight::Note => "an observation, with nothing to be done",
        }
    }

    fn is_default(&self) -> bool {
        *self == Weight::None
    }
}

/// One thing a review found: what it says, and what makes it more than a sentence — how
/// much it weighs, the shapes it is about, and the line of `--check` it carries where the
/// rules found it first. Those three are what `ontology::review::judge` can hold a review
/// to; a finding of words alone could be held to nothing.
///
/// In the file one that only says something is the text it always was (see
/// `WORKSPACE_VERSION`), so the two are written and read by hand.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Finding {
    pub says: String,
    pub weight: Weight,
    /// The shapes it is about, each by its layer and its id there, as a reference names
    /// one. None for a finding of the diagram as a whole — of what is not drawn.
    pub about: Vec<Ref>,
    /// The line `--check` lists that this finding carries, as it is printed. Empty for a
    /// finding the rules did not make.
    pub check: String,
    /// The diagrams it is about, each by its path from the folder reviewed, with `/`
    /// between. A portfolio's review only (`PortfolioReview`): a tab's finding is about
    /// shapes, and names them in `about`.
    pub files: Vec<String>,
    /// The entries of the workbench's catalogue it is about, by their ids
    /// (`standards::Entry.id`): the principle or the standard the finding is a finding
    /// under. Empty where it is under none, and in a workbench with no catalogue.
    pub cites: Vec<String>,
    /// That what it found is to stand for a time, and is not to be put right first: a
    /// deviation from a standard, accepted. `None` for a finding nobody has accepted.
    pub accepted: Option<Accepted>,
}

/// A deviation a reviewer accepted: who, why, and until when. While it stands the line
/// of the check the finding carries is on record and is not listed as a problem, and the
/// finding is not in the way of an approval — it is a condition of it. When its day is
/// past it is listed again (`ontology::review::LAPSED`). An estate that was built before
/// a standard is the case: what it does not meet is known, weighed and dated, and the
/// diagram is not red until the day it is put right.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Accepted {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// The last day it stands, as a review's date is written: `2027-06-30`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub until: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

impl Accepted {
    /// Whether it stands on `today`: it has a last day, and that day is not past. Dates
    /// are written year first, so the words compare as the days do. With no day to
    /// compare with — nothing asked what today is — it stands.
    pub fn stands(&self, today: &str) -> bool {
        !self.until.is_empty() && (today.is_empty() || self.until.as_str() >= today)
    }
}

impl Finding {
    /// What the finding weighs for a decision on `today`: its weight — but one that must
    /// be put right and is accepted, while the acceptance stands, is a condition and is
    /// not in the way. The one place an acceptance changes what a finding asks.
    pub fn weighs(&self, today: &str) -> Weight {
        match (self.weight, &self.accepted) {
            (Weight::Must, Some(a)) if a.stands(today) => Weight::Should,
            (weight, _) => weight,
        }
    }
}

/// One thing a review says is to be done, and the findings it answers, by their numbers
/// (from one, as they are shown).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Recommendation {
    pub says: String,
    pub answers: Vec<usize>,
}

/// A finding or a recommendation as the file has it: a text, or an object.
macro_rules! text_or_object {
    ($of:ident, $whole:ident { $($field:ident: $ty:ty => $skip:expr),* }) => {
        impl From<&str> for $of {
            fn from(says: &str) -> $of {
                $of { says: says.to_string(), ..Default::default() }
            }
        }
        /// In a test, one is the text it says: `assert_eq!(review.findings, ["…"])`.
        #[cfg(test)]
        impl PartialEq<&str> for $of {
            fn eq(&self, says: &&str) -> bool {
                self.says == *says
            }
        }
        impl From<String> for $of {
            fn from(says: String) -> $of {
                $of { says, ..Default::default() }
            }
        }
        #[derive(Serialize, Deserialize)]
        struct $whole {
            says: String,
            $(#[serde(default, skip_serializing_if = $skip)] $field: $ty,)*
        }
        impl Serialize for $of {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                // Only its words: every other field as it is made. Asked field by field
                // — and not by `self == "…"`, which in a test is the words alone.
                if [$(self.$field == <$ty>::default()),*].iter().all(|as_made| *as_made) {
                    return s.serialize_str(&self.says);
                }
                $whole { says: self.says.clone(), $($field: self.$field.clone(),)* }.serialize(s)
            }
        }
        impl<'de> Deserialize<'de> for $of {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<$of, D::Error> {
                #[derive(Deserialize)]
                #[serde(untagged)]
                enum Either {
                    Text(String),
                    Whole($whole),
                }
                Ok(match Either::deserialize(d)? {
                    Either::Text(says) => $of::from(says),
                    Either::Whole(w) => $of { says: w.says, $($field: w.$field,)* },
                })
            }
        }
    };
}

text_or_object!(Finding, WholeFinding { weight: Weight => "Weight::is_default", about: Vec<Ref> => "Vec::is_empty", check: String => "String::is_empty", files: Vec<String> => "Vec::is_empty", cites: Vec<String> => "Vec::is_empty", accepted: Option<Accepted> => "Option::is_none" });
text_or_object!(Recommendation, WholeRecommendation { answers: Vec<usize> => "Vec::is_empty" });

impl Decision {
    fn is_default(&self) -> bool {
        *self == Decision::Pending
    }
}

impl Review {
    fn is_default(&self) -> bool {
        *self == Review::default()
    }

    /// Whether a review has been begun and not concluded: no decision yet, and either
    /// something is written in it — a name, a role, a date, a summary, a finding, a
    /// recommendation — or a review before it has been filed, which is what begins the
    /// next (`renew`). The one place it is decided: the tab's mark and the dialog's strip
    /// ask it. Nothing is stored — a review is in progress because of what it says.
    ///
    /// (The review begun by filing the one before did not count until something more
    /// than the reviewer kept from the last was written. The reviewer had pressed New
    /// review and saved, and the tab said nothing was going on.)
    pub fn in_progress(&self) -> bool {
        let written = [&self.reviewer, &self.role, &self.date, &self.summary, &self.drafted_by].into_iter().any(|s| !s.is_empty()) || !self.findings.is_empty() || !self.recommendations.is_empty();
        self.decision == Decision::Pending && (written || !self.history.is_empty())
    }

    /// Where this review is: not approved, in progress, approved — with conditions or
    /// without — or not begun. The one place one review's state is read: a file's
    /// (`Workspace::review_state`) and a folder's (`PortfolioReview`) both ask it.
    pub fn state(&self) -> ReviewState {
        match self.decision {
            Decision::Rejected => ReviewState::NotApproved,
            Decision::Approved | Decision::Conditional => ReviewState::Approved,
            Decision::Pending if self.in_progress() => ReviewState::InProgress,
            Decision::Pending => ReviewState::NoReview,
        }
    }

    /// Begin the next review: this one is filed in the history as it stands, with the
    /// `revision` it was of, and a new one is begun by the same reviewer — no decision, no
    /// date, nothing found yet. The one place a review becomes history.
    pub fn renew(&mut self, revision: &str) {
        let done = std::mem::take(self);
        self.history = done.history;
        self.history.push(Past { reviewer: done.reviewer.clone(), role: done.role.clone(), date: done.date, decision: done.decision, revision: revision.to_string(), summary: done.summary, findings: done.findings, recommendations: done.recommendations, drafted_by: done.drafted_by, of: done.of });
        (self.enabled, self.reviewer, self.role) = (done.enabled, done.reviewer, done.role);
    }

    /// Take finding `n` (from nought) out: those after it are numbered one less, so
    /// every recommendation that answered it no longer does and one that answered a
    /// later finding answers it by its new number. The one place a finding is removed —
    /// a number left pointing at the finding that took its place would be a
    /// recommendation answering something it was never written for.
    pub fn remove_finding(&mut self, n: usize) {
        if n >= self.findings.len() {
            return;
        }
        self.findings.remove(n);
        for r in &mut self.recommendations {
            r.answers.retain(|a| *a != n + 1);
            for a in &mut r.answers {
                if *a > n + 1 {
                    *a -= 1;
                }
            }
        }
    }
}

/// The version of a portfolio's review file (`workbench::REVIEW`).
///
/// 1: the review of a folder — a [`Review`], its fields at the top of the file, and
///    `diagrams`, the digest of each diagram under the folder when the decision was entered.
pub const PORTFOLIO_REVIEW_VERSION: u32 = 1;

fn portfolio_review_version() -> u32 {
    PORTFOLIO_REVIEW_VERSION
}

/// A review of a portfolio: of every diagram under a folder, as one body of work. It is
/// a [`Review`] — one reviewer, one decision, a summary, findings, recommendations and
/// the reviews before it — of a folder in place of a tab, and is kept in that folder
/// (`workbench::REVIEW`), so it is the team's and goes where the folder goes.
///
/// Where a tab's review is sealed to the tab's drawings, this is sealed to the folder's
/// diagrams: `diagrams` has the digest of each as it was on disk when the decision was
/// entered, by its path from the folder, and `review.of` is the digest of that list. Both
/// are stored for the reason `Review.of` is — a decision is of what the reviewer had in
/// front of them — and the list is kept as well as its digest so that a sheet can say
/// which diagram has changed, which is new and which is gone. Written only by
/// `App::set_portfolio_review`.
///
/// It decides nothing about the model: a diagram is left out of a workbench by its own
/// review (`Workspace::not_approved`), never by its folder's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PortfolioReview {
    #[serde(default = "portfolio_review_version")]
    pub version: u32,
    #[serde(flatten)]
    pub review: Review,
    /// The diagrams reviewed: path from the folder, `/` between → the file's digest
    /// (`blueprint::file_digest`). Empty while no decision is recorded.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub diagrams: std::collections::BTreeMap<String, String>,
}

impl Default for PortfolioReview {
    fn default() -> PortfolioReview {
        PortfolioReview { version: PORTFOLIO_REVIEW_VERSION, review: Review::default(), diagrams: Default::default() }
    }
}

/// How a diagram under a folder stands against the folder's review: as it was when the
/// decision was entered, or not. Read off the digests each time, never stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drift {
    Unchanged,
    Changed,
    /// Under the folder now, and not when the decision was entered.
    Added,
    /// Reviewed, and no longer under the folder.
    Removed,
}

impl Drift {
    pub fn name(self) -> &'static str {
        match self {
            Drift::Unchanged => "unchanged",
            Drift::Changed => "changed",
            Drift::Added => "added",
            Drift::Removed => "removed",
        }
    }
}

impl PortfolioReview {
    /// Every diagram reviewed or under the folder `now`, by path, and how each stands:
    /// those under the folder first, in their order, then the ones that are gone. The one
    /// place a diagram's drift is decided — the sheet and the dialog ask it.
    pub fn drift(&self, now: &std::collections::BTreeMap<String, String>) -> Vec<(String, Drift)> {
        let stands = |path: &String, digest: &String| match self.diagrams.get(path) {
            Some(was) if was == digest => Drift::Unchanged,
            Some(_) => Drift::Changed,
            None => Drift::Added,
        };
        let here = now.iter().map(|(path, digest)| (path.clone(), stands(path, digest)));
        let gone = self.diagrams.keys().filter(|path| !now.contains_key(*path)).map(|path| (path.clone(), Drift::Removed));
        here.chain(gone).collect()
    }
}

/// Where a picture's title block is put: along the bottom, or down the right-hand side.
/// A wide diagram wants it under; a tall one beside. `Off` sets the drawing on no sheet at
/// all — no border, no title, no block — for a picture that is to go inside something else.
/// A review sheet is still framed: it has nothing else to say whose it is, and is laid out
/// with the block along the bottom.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    #[default]
    Bottom,
    Side,
    Off,
}

impl Place {
    /// In the order `h`/`l` steps through them in the settings.
    pub const ALL: [Place; 3] = [Place::Bottom, Place::Side, Place::Off];

    pub fn name(self) -> &'static str {
        match self {
            Place::Bottom => "bottom",
            Place::Side => "side",
            Place::Off => "off",
        }
    }

    fn is_default(&self) -> bool {
        *self == Place::Bottom
    }
}

/// What somebody says of a tab for its title block — the part of the block that is typed.
/// The rest of what a block shows (the date, draft or final, the workbench, the file, the
/// layer) is true of one rendering and is found when the picture is made; storing any of
/// it would give the file something to be wrong about.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct TitleBlock {
    /// Blank is the diagram's own title, or the tab's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub drawn_by: String,
    #[serde(default, skip_serializing_if = "Place::is_default")]
    pub place: Place,
}

impl TitleBlock {
    fn is_default(&self) -> bool {
        *self == TitleBlock::default()
    }
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

impl Tab {
    /// A fresh tab looking at `view`: a freeform tab if that is what it is, otherwise an
    /// architecture tab with all five layers empty and that one showing.
    pub fn new(name: impl Into<String>, view: View) -> Tab {
        Tab::holding(name, Document::on(view))
    }

    /// A tab around one diagram — what a file from before tabs had layers holds. A freeform
    /// diagram is the whole tab; a diagram of a layer becomes that layer, with the other
    /// four empty beside it.
    pub fn holding(name: impl Into<String>, diagram: Document) -> Tab {
        let view = diagram.metadata.view;
        match View::FIVE.iter().position(|v| *v == view) {
            None => Tab { name: name.into(), layers: vec![diagram], layer: 0, block: TitleBlock::default(), review: Review::default() },
            Some(at) => {
                let mut layers: Vec<Document> = View::FIVE.into_iter().map(Document::on).collect();
                layers[at] = diagram;
                Tab { name: name.into(), layers, layer: at, block: TitleBlock::default(), review: Review::default() }
            }
        }
    }

    /// The one-diagram tab of an older file, given its five layers if it is architecture.
    /// A tab already whole is returned as it is.
    pub fn settled(mut self) -> Tab {
        if self.layers.len() == 1 && self.layers[0].metadata.view.is_architecture() {
            let only = self.layers.remove(0);
            return Tab { block: self.block, review: self.review, ..Tab::holding(self.name, only) };
        }
        self
    }

    /// The diagram that is showing.
    pub fn current(&self) -> &Document {
        &self.layers[self.layer.min(self.layers.len() - 1)]
    }
}

impl Workspace {
    /// A workspace of one fresh tab — architecture, on the first layer.
    pub fn new() -> Workspace {
        Workspace::single("diagram 1".into(), Document::default())
    }

    pub fn single(name: String, diagram: Document) -> Workspace {
        Workspace { version: WORKSPACE_VERSION, grid: true, current: 0, tabs: vec![Tab::holding(name, diagram)], deprecated: false, experimental: false }
    }
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace::new()
    }
}

/// The file format. Bumped when a saved file would no longer open the way it was saved.
///
/// 3 (amended): a shape may be a `datacenter`, a `location` or an `account` — boxes of the
///    infrastructure layer. Every file written before opens as it did, and nothing new is kept: what a
///    shape is inside is read off where it is drawn. No bump: a file with neither in it is
///    what it was, and an older build refuses one that has, by the name it does not know.
/// 3 (amended): a shape may be a `screen` — a kind of the application layer. Every file
///    written before opens as it did. No bump: a file with none in it is what it was, and
///    an older build refuses one that has, by the name it does not know.
/// 3 (amended): a `platform_application` is a box of the application layer, where 1.8.0
///    had it a shape of the infrastructure. The file names the kind and not its layer, so a
///    file that drew one on the infrastructure layer opens as it was saved: the shape is
///    listed by `:lint` as outside its view, and a reference made to it from an ontology
///    application is kept and marked, both ends being on one layer now. Nothing is
///    rewritten — move the shape to the application layer and draw the application in it.
/// 3 (amended): a shape may be an `ontology_application` — a box of the application layer
///    that refers as a whole — a `repository` or a `platform_application`, of the
///    infrastructure. Every file written before opens as it did, and nothing new is kept: a
///    box's references are the `refs` every shape has. No bump: a file with none of the
///    three in it is what it was, and an older build refuses one that has, by the name it
///    does not know.
/// 3 (amended): a shape may be a `monolith` or a `serverless` — kinds of the application
///    layer. Every file written before opens as it did. No bump: a file with neither in it
///    is what it was, and an older build refuses one that has, by the name it does not know.
/// 3 (amended): a shape may carry `facts` — what its kind declares it has beside its name,
///    a database's engine, a node's instance type — and `tags`, and a shape may be a
///    `security_group`, a box of the infrastructure layer. A route may carry `source` and
///    a deploy `environment`. Each map is absent from the file
///    when empty, so a file with none is byte for byte what it was, and an older file opens
///    with none. No bump: an older build reads the file and drops the maps, and refuses a
///    file with a security group in it by the name it does not know.
/// 3 (amended): an entity's attribute may carry `column_type` — its type as the database
///    has it — and `default`. Absent when not set; an older file opens with neither, and
///    an older build drops them. No bump.
/// 3 (amended): a shape may carry `description` and `aliases` — what an ontology type is, and
///    the other names it is found by — and a link type the facts `description`, `foreign key`
///    and `rid`. Each is absent from the file when empty, and an older file opens with none.
///    No bump — an older build reads the file and drops what it does not know.
/// 3 (amended): the data layer has a third line, `subtype` — a child entity to the entity it
///    is a kind of. Nothing written before has one, so every older file opens as it did.
///    No bump: a file with none in it is what it was, and an older build refuses one that
///    has, by the name it does not know.
/// 3 (amended): the infrastructure layer has six more kinds — `dataset`, `artifact`,
///    `data_connection`, `organization`, `workspace`, `project` — and two more lines,
///    `output` and `deploys`. Nothing
///    written before has any of them, so every older file opens as it did. No bump: a
///    file with none of them in it is what it was, and an older build refuses one that
///    has, by the name it does not know.
/// 3 (amended): a shape may carry `rid` — the RID of the Foundry resource it is. Absent from
///    the file for a shape that has none, so a file with no imported shape is byte for byte
///    what it was; an older file opens with none, and its shapes are simply not matched to
///    an export until they are given one. No bump — an older build reads the file and drops
///    the field.
/// 3 (amended): the page's grid is off unless turned on. A file that omitted `grid` (it was on)
///    now opens with it off; one that said `grid: false` is unchanged. No bump — nothing else
///    about the file moved.
/// 3 (amended): a diagram may be a `frame` — its view says so — holding things of any of
///    the five layers, and a relation may be `refers` or `derived`, a frame's two lines.
///    Every file written before opens as it did. No bump: a file with no frame in it is
///    what it was, and an older build refuses one that has, by the name it does not know.
/// 3 (amended): a title block's `place` may be `off`, a picture with no sheet. No bump: a file
///    that does not say `off` is what it was, and an older build refuses one that does.
/// 3 (amended): an infrastructure diagram may have a `replicates` line — a database or a
///    storage to its copy — and a security group an `admits` fact. No bump: every earlier
///    file opens as it did, and an older build refuses a file with the line in it, by the
///    name it does not know.
/// 3 (amended): a freeform box may embed a base64 PNG or JPEG in its optional image field.
/// 3: the five-layer vocabulary. A diagram is one layer — data, infrastructure, ontology,
///    application or business — or a freeform sketch, and its kinds and relations are that
///    layer's. A format-2 file still opens: `legacy` rewrites it on the way in, keeping the
///    picture and dropping the kinds that no longer exist.
/// 2: the first ontology-typed format — elements have an `ShapeKind`, relations a
///    `RelationKind`, and the document a `View`. (1 was a sketch with bare shapes and is not
///    read: nothing was ever saved in it outside this repository.)
pub const CURRENT_VERSION: u32 = 3;

/// How far a right-angled line runs straight out of a shape before it may turn, across and
/// down, when nothing asks for more: enough to clear the outline and an arrowhead, and the
/// same to the eye both ways — a cell is twice as tall as it is wide.
const STUB: (f64, f64) = (4.0, 2.0);

/// Where on its shape an end of a relation is held.
///
/// 3 (amended): an end may be held at any place on its shape's outline, written as a pair —
/// `[across, down]`, each a share of the shape's box — where a handle is written as its
/// number. Every file written before opens as it did. No bump: a file with no such end in
/// it is what it was, and an older build refuses one that has, by the pair where it reads
/// a number.
///
/// A share and not a place on the page, so that the end goes with its shape when the shape
/// is moved and keeps its place along the side when the shape is resized.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(untagged)]
pub enum Port {
    /// One of the eight handles — see [`Element::handles`].
    Handle(u8),
    /// A place on the outline: how far across the shape's box, and how far down it, 0 to 1.
    At(f64, f64),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Document {
    pub version: u32,
    #[serde(default)]
    pub metadata: Metadata,
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub relations: Vec<Relation>,
    /// Back to front.
    #[serde(default = "default_layers", skip_serializing_if = "is_default_layers")]
    pub layers: Vec<LayerDef>,
    #[serde(default)]
    pub next_element_id: ElementId,
    #[serde(default)]
    pub next_relation_id: RelationId,
    /// Of a summary: how its lines are laid out — see [`Laid`]. The lines themselves are
    /// the model's and are in no file; where each bends and attaches is the summary's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub laid: Vec<Laid>,
}

impl Document {
    /// An empty diagram looking at `view`.
    pub fn on(view: View) -> Document {
        let mut doc = Document::default();
        doc.metadata.view = view;
        doc
    }
}

impl Default for Document {
    fn default() -> Self {
        Document {
            version: CURRENT_VERSION,
            metadata: Metadata::default(),
            elements: Vec::new(),
            relations: Vec::new(),
            layers: default_layers(),
            next_element_id: 0,
            next_relation_id: 0,
            laid: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What kind of diagram this is — decides what the palette offers. See [`View`].
    #[serde(default)]
    pub view: View,
    /// The layer new shapes and relations go on — the one picked in the layer browser.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub layer: u32,
    /// The diagram's own look and page — what the sheet shows when it is on the diagram.
    #[serde(default, skip_serializing_if = "Page::is_default")]
    pub page: Page,
}

/// The diagram's own settings: the grid, the ground, the paper, and the three looks that
/// apply to everything on it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Page {
    /// The faint marks on the canvas. Off unless turned on: the picture is the diagram, and a
    /// grid is a tool for placing things, not part of what is drawn. (Format 3 kept it on by
    /// default and omitted the field when on, so a file that omitted it opens with the grid off
    /// now; one that turned it off still says so and stays off.)
    #[serde(default, skip_serializing_if = "is_false")]
    pub grid: bool,
    /// Cells between grid marks across; down is half that, so the marks square up. Zero is
    /// the usual four.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub grid_size: u32,
    /// How the grid is marked: a dot at each crossing, or ruled lines.
    #[serde(default, skip_serializing_if = "GridStyle::is_default")]
    pub grid_style: GridStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_color: Option<Colour>,
    /// The ground, on screen and in the file — blank is the terminal's own, or paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Colour>,
    /// Draw the page's edge on the canvas, and frame exports to the page rather than to
    /// the diagram's bounds.
    #[serde(default, skip_serializing_if = "is_false")]
    pub page_view: bool,
    #[serde(default, skip_serializing_if = "Paper::is_default")]
    pub paper: Paper,
    #[serde(default, skip_serializing_if = "is_false")]
    pub landscape: bool,
    /// Every rectangle drawn with rounded corners.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rounded: bool,
    /// Every outline drawn by an unsteady hand.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sketch: bool,
    /// Every shape with a shadow beneath it, in the exports.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shadow: bool,
}

impl Element {
    /// Whether a shadow falls from this shape: a box does; a grouping, a figure and bare
    /// text have no body to cast one.
    pub fn casts_shadow(&self) -> bool {
        use ontology::Shape;
        !self.kind.is_composite() && !matches!(self.kind.shape(), Shape::Text | Shape::StickFigure | Shape::Dashed)
    }
}

impl Default for Page {
    fn default() -> Page {
        Page {
            grid: false,
            grid_size: 0,
            grid_style: GridStyle::Auto,
            grid_color: None,
            background: None,
            page_view: false,
            paper: Paper::default(),
            landscape: false,
            rounded: false,
            sketch: false,
            shadow: false,
        }
    }
}

impl Page {
    fn is_default(&self) -> bool {
        *self == Page::default()
    }

    /// Cells between grid dots across, and down.
    pub fn grid_step(&self) -> (i64, i64) {
        let g = if self.grid_size == 0 { 4 } else { self.grid_size as i64 };
        (g, (g / 2).max(1))
    }

    /// The page in cells, the way round it is set.
    pub fn size(&self) -> (f64, f64) {
        self.paper.cells(self.landscape)
    }

    /// How a kind's shape is drawn on this diagram: rounded, every plain rectangle gets
    /// corners. One place, so the canvas and every export agree.
    pub fn shape(&self, kind: ShapeKind) -> ontology::Shape {
        match kind.shape() {
            ontology::Shape::Rectangle if self.rounded => ontology::Shape::RoundedRectangle,
            s => s,
        }
    }
}

fn is_true(b: &bool) -> bool {
    *b
}

/// One row of a shape that has rows: a property of an object type or interface, a parameter
/// of an action type — Foundry's words, unchanged — or an attribute of an entity, which is
/// the same thing one layer down: a name, a type, and whether it is a key.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_name: Option<String>,
    #[serde(default, rename = "type")]
    pub base_type: BaseType,
    /// Holds many values.
    #[serde(default, skip_serializing_if = "is_false")]
    pub array: bool,
    /// The property that identifies an object — one per object type. On an entity, part of
    /// its primary key, which may be several attributes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub primary_key: bool,
    /// An entity's attribute that holds another entity's key — the child's end of a
    /// relationship.
    #[serde(default, skip_serializing_if = "is_false")]
    pub foreign_key: bool,
    /// An entity's attribute that no two rows share.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unique: bool,
    /// The property an object is shown by.
    #[serde(default, skip_serializing_if = "is_false")]
    pub title: bool,
    /// A shared property: one definition, used on many object types.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shared: bool,
    /// A parameter that must be given.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// The value type it adopts, by name — its constraints and meaning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// An entity's attribute's type as its database has it — `varchar(255)`,
    /// `numeric(12,2)` — where the base type says only that it is a string or a decimal.
    /// The row prints it in the base type's place. What DDL is read into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_type: Option<String>,
    /// What an entity's attribute holds when a row is written without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

impl Property {
    pub fn new(name: impl Into<String>) -> Property {
        Property {
            name: name.into(),
            api_name: None,
            base_type: BaseType::String,
            array: false,
            primary_key: false,
            foreign_key: false,
            unique: false,
            title: false,
            shared: false,
            required: false,
            value_type: None,
            status: Status::Active,
            description: None,
            column_type: None,
            default: None,
        }
    }

    /// The row's mark: symbols on the screen, letters on paper, where a sans face has no
    /// glyph for a key.
    pub fn mark(&self, plain: bool) -> &'static str {
        // A key that is also a foreign key is still marked as the key: that it points
        // elsewhere is said beside its type.
        if self.foreign_key && !self.primary_key {
            return if plain { "FK " } else { "⇢ " };
        }
        match (plain, self.primary_key, self.title, self.shared, self.status) {
            (false, true, ..) => "⚿ ",
            (false, _, true, ..) => "✎ ",
            (false, _, _, true, _) => "✱ ",
            (false, .., Status::Deprecated) => "✗ ",
            (false, .., Status::Experimental) => "~ ",
            (true, true, ..) => "PK ",
            (true, _, true, ..) => "T  ",
            (true, _, _, true, _) => "S  ",
            (true, .., Status::Deprecated) => "x  ",
            (true, .., Status::Experimental) => "~  ",
            (true, ..) => "   ",
            _ => "  ",
        }
    }

    /// The type, as the row prints it: the base type — or, on an entity's attribute that
    /// has one, the column's own type, and its default — `[]` for an array, the value type.
    pub fn type_text(&self) -> String {
        let mut ty = self.column_type.clone().unwrap_or_else(|| self.base_type.name().to_string());
        if let Some(d) = &self.default {
            ty.push_str(&format!(" = {d}"));
        }
        if self.array {
            ty.push_str("[]");
        }
        if let Some(v) = &self.value_type {
            ty.push_str(&format!(" ‹{v}›"));
        }
        // An entity's constraints, where the mark has no room for them.
        if self.foreign_key && self.primary_key {
            ty.push_str(" fk");
        }
        if self.unique {
            ty.push_str(" uq");
        }
        ty
    }

    /// The row as the schema dialog prints it: a mark, the name, and the type at the right edge —
    /// `⚿ code        string`. `width` is the room in cells.
    pub fn row(&self, width: usize) -> String {
        self.row_marked(width, false)
    }

    /// The same, with letters for marks where symbols will not print.
    pub fn row_marked(&self, width: usize, plain: bool) -> String {
        let mark = self.mark(plain);
        let ty = self.type_text();
        let name = if self.required { format!("{}*", self.name) } else { self.name.clone() };
        let room = width.saturating_sub(mark.chars().count() + ty.chars().count() + 1);
        // Cut by the app's one cut, which keeps the whole name for the pointer resting on it.
        let name: String = crate::ui::chrome::fit(&name, room);
        format!("{mark}{name:<room$} {ty}", room = room)
    }
}

/// Foundry's property base types — the vocabulary of every property.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BaseType {
    #[default]
    String,
    Integer,
    Short,
    Long,
    Byte,
    Double,
    Float,
    Decimal,
    Boolean,
    Date,
    Timestamp,
    Geopoint,
    Geoshape,
    Vector,
    Struct,
    Attachment,
    MediaReference,
    TimeSeries,
    GeotemporalSeries,
    Marking,
    CipherText,
    /// A reference to an object of another type — what a parameter takes.
    ObjectReference,
}

impl BaseType {
    pub const ALL: [BaseType; 22] = [
        BaseType::String,
        BaseType::Integer,
        BaseType::Short,
        BaseType::Long,
        BaseType::Byte,
        BaseType::Double,
        BaseType::Float,
        BaseType::Decimal,
        BaseType::Boolean,
        BaseType::Date,
        BaseType::Timestamp,
        BaseType::Geopoint,
        BaseType::Geoshape,
        BaseType::Vector,
        BaseType::Struct,
        BaseType::Attachment,
        BaseType::MediaReference,
        BaseType::TimeSeries,
        BaseType::GeotemporalSeries,
        BaseType::Marking,
        BaseType::CipherText,
        BaseType::ObjectReference,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BaseType::String => "string",
            BaseType::Integer => "integer",
            BaseType::Short => "short",
            BaseType::Long => "long",
            BaseType::Byte => "byte",
            BaseType::Double => "double",
            BaseType::Float => "float",
            BaseType::Decimal => "decimal",
            BaseType::Boolean => "boolean",
            BaseType::Date => "date",
            BaseType::Timestamp => "timestamp",
            BaseType::Geopoint => "geopoint",
            BaseType::Geoshape => "geoshape",
            BaseType::Vector => "vector",
            BaseType::Struct => "struct",
            BaseType::Attachment => "attachment",
            BaseType::MediaReference => "media reference",
            BaseType::TimeSeries => "time series",
            BaseType::GeotemporalSeries => "geotemporal series",
            BaseType::Marking => "marking",
            BaseType::CipherText => "cipher text",
            BaseType::ObjectReference => "object reference",
        }
    }

    /// A name, or a unique prefix of one — `int` is integer, `ti` says which.
    pub fn parse(s: &str) -> Option<BaseType> {
        let want = s.trim().to_ascii_lowercase().replace(['-', '_'], " ");
        if want.is_empty() {
            return None;
        }
        if let Some(b) = BaseType::ALL.into_iter().find(|b| b.name() == want) {
            return Some(b);
        }
        let mut hits = BaseType::ALL.into_iter().filter(|b| b.name().starts_with(&want));
        let first = hits.next()?;
        hits.next().map_or(Some(first), |_| None)
    }

    /// The next in the list, for cycling.
    pub fn next(self) -> BaseType {
        let i = BaseType::ALL.iter().position(|b| *b == self).unwrap_or(0);
        BaseType::ALL[(i + 1) % BaseType::ALL.len()]
    }
}

/// Foundry's development stages.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    #[default]
    Active,
    Experimental,
    Deprecated,
}

impl Status {
    pub const ALL: [Status; 3] = [Status::Active, Status::Experimental, Status::Deprecated];

    fn is_default(&self) -> bool {
        *self == Status::Active
    }

    pub fn name(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Experimental => "experimental",
            Status::Deprecated => "deprecated",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        let want = s.trim().to_ascii_lowercase();
        Status::ALL.into_iter().find(|v| !want.is_empty() && v.name().starts_with(&want))
    }

    /// What is written under a shape for its status — a word, where there is room for one
    /// and nothing else is: only for a type still being tried. A deprecated one wears its
    /// mark on its tag and fades; an active one says nothing.
    pub fn said(self) -> Option<&'static str> {
        (self == Status::Experimental).then_some("experimental")
    }

    /// The mark a row wears for being experimental, on the screen: `~`, for not settled
    /// yet. Plain ASCII, so that it is drawn by every font a terminal has.
    pub const TRYING: &'static str = "~";

    /// The mark a deprecated type or property wears: ✗ on the screen, x on paper, where a
    /// sans face may have no ✗. Every picture draws it in red — a dagger in the tag's grey
    /// read as a cross, or as a footnote, and was missed. `None` for anything still in use.
    pub fn mark(self, plain: bool) -> Option<&'static str> {
        match self {
            Status::Deprecated => Some(if plain { "x" } else { "✗" }),
            _ => None,
        }
    }
}

/// How prominently a type is shown.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Visibility {
    Prominent,
    #[default]
    Normal,
    Hidden,
}

impl Visibility {
    pub const ALL: [Visibility; 3] = [Visibility::Prominent, Visibility::Normal, Visibility::Hidden];

    fn is_default(&self) -> bool {
        *self == Visibility::Normal
    }

    pub fn name(self) -> &'static str {
        match self {
            Visibility::Prominent => "prominent",
            Visibility::Normal => "normal",
            Visibility::Hidden => "hidden",
        }
    }

    pub fn parse(s: &str) -> Option<Visibility> {
        let want = s.trim().to_ascii_lowercase();
        Visibility::ALL.into_iter().find(|v| !want.is_empty() && v.name().starts_with(&want))
    }
}

impl Element {
    /// Whether this kind carries rows at all — an entity's attributes, an object type's
    /// properties, an interface's, an action's parameters.
    ///
    /// The rows are the shape's *schema*: data on it, read and edited in the dialog that
    /// hangs from its schema marker (`P`), and written out by the documentation exports.
    /// They are not drawn in the shape, on screen or in any picture — a diagram of a model
    /// says what there is and how it is joined, and forty columns in a box say neither. (A
    /// shape with rows was once a compartment box, grown to hold them: a class diagram
    /// inside every entity, and the diagram around it lost in them.)
    pub fn takes_rows(&self) -> bool {
        matches!(self.kind, ShapeKind::Entity | ShapeKind::ObjectType | ShapeKind::Interface | ShapeKind::ActionType)
    }

    /// What the rows read, in the layer's own word: an entity has attributes, an action
    /// parameters, an object type properties.
    pub fn rows_word(&self) -> &'static str {
        match self.kind {
            ShapeKind::ActionType => "parameters",
            ShapeKind::Entity => "attributes",
            _ => "properties",
        }
    }

    /// The line the outline is drawn with: the one it asked for. An experimental type was
    /// once dashed whatever it asked — but Foundry makes every new type experimental, so a
    /// whole ontology came in as dashed boxes, and a dashed box is already what a grouping
    /// looks like. That it is experimental is said in a word under the shape instead
    /// ([`Status::said`]); the outline is the shape's own.
    pub fn drawn_line(&self) -> LineStyle {
        self.line
    }

    /// How solid the shape is drawn: a deprecated type fades, whatever it asked.
    pub fn drawn_opacity(&self) -> u8 {
        if self.status == Status::Deprecated { self.opacity.min(50) } else { self.opacity }
    }

    /// The kind's tag as the box prints it: `object ✗` on a deprecated type, the mark last
    /// so a picture can find it and draw it red.
    pub fn tag(&self) -> String {
        self.tag_marked(false)
    }

    /// The same, with a letter for the mark where the face may not have the symbol.
    pub fn tag_marked(&self, plain: bool) -> String {
        let word = self.tag_word();
        match self.status.mark(plain) {
            Some(m) => format!("{word} {m}"),
            None => word.to_string(),
        }
    }

    /// Whether the shape has room for its kind's tag on the row above its name: four rows
    /// tall, and wider than the tag by a cell either side of it. The one place that is
    /// decided — the canvas writes the tag where this says; where it does not, the tag is
    /// on the shape's top edge if that has room (`Document::edge_tag`), and failing that
    /// the pointer resting on the shape is told its kind ([`Element::kind_said`]).
    pub fn tag_fits(&self) -> bool {
        let inner_w = (self.w as usize).saturating_sub(2).max(1);
        !self.kind.is_sketch() && self.h >= 4.0 && inner_w > self.tag().chars().count() + 1
    }

    /// The shape's kind in words, and the fact its tag would say beside it: `gateway —
    /// load balancer`. What is said of a shape too small to wear its tag.
    pub fn kind_said(&self) -> String {
        match self.fact_said() {
            Some(fact) => format!("{} — {fact}", self.kind.name()),
            None => self.kind.name().to_string(),
        }
    }

    /// What the shape's tag says in place of its kind's word: the first of the facts its
    /// kind writes there (`Fact::on_line`) that it has — `postgresql` on a database,
    /// `load balancer` on a gateway. The outline already says which kind it is; the tag
    /// has room for one word, and this is the one that tells two of a kind apart. A fact
    /// left over from a kind it used to be says nothing.
    /// The word on the shape's tag: the fact it says there, or with none its kind's. For
    /// a box as for any shape, on the screen and on paper. (A box and every picture wrote
    /// the kind's word whatever the shape said: a subscription read `account` and a subnet
    /// `network`, on the one surface that is read with nobody to ask.)
    pub fn tag_word(&self) -> &str {
        self.fact_said().unwrap_or(self.kind.short())
    }

    pub fn fact_said(&self) -> Option<&str> {
        self.kind.facts().iter().filter(|f| f.on_line).find_map(|f| self.facts.get(f.key)).map(String::as_str)
    }

    /// What a box writes under its name on a sheet: a security group, the rules whose
    /// callers are not drawn (`admits`). Every other rule of a group is a route and is
    /// seen as one; this is the only one with no line to be seen by, so a sheet that
    /// left it off would show a guarded thing nothing is let in to. The one place it is
    /// decided what is written there.
    pub fn under_name(&self) -> Option<String> {
        // A security group's rules that are not lines: what it lets in from callers not
        // drawn, and what it refuses — a route is only ever traffic that may pass. And what
        // is set on an account, an organization, a workspace or a project as a whole,
        // which a box has no line or reference to say.
        let keys: &[&str] = match self.kind {
            ShapeKind::SecurityGroup => &["admits", "denies"],
            ShapeKind::Account | ShapeKind::Organization | ShapeKind::Workspace | ShapeKind::Project => &["policies", "access", "logs to"],
            _ => return None,
        };
        let said: Vec<String> = keys.iter().filter_map(|k| self.facts.get(*k).map(|v| format!("{k} {v}"))).collect();
        (!said.is_empty()).then(|| said.join(" · "))
    }

    /// Set what the shape carries under `key`; an empty value takes it away.
    pub fn set_fact(&mut self, key: &str, value: &str) {
        match value.trim() {
            "" => {
                self.facts.remove(key);
            }
            v => {
                self.facts.insert(key.to_string(), v.to_string());
            }
        }
    }

    /// The tags as the sheet shows and takes them: `env=prod, owner=data`, in order.
    pub fn tags_said(&self) -> String {
        self.tags.iter().map(|(k, v)| if v.is_empty() { k.clone() } else { format!("{k}={v}") }).collect::<Vec<_>>().join(", ")
    }

    /// Replace the tags with what was typed: `name=value` pairs between commas, a name
    /// alone for a tag with no value. Blank takes them all away.
    pub fn set_tags(&mut self, typed: &str) {
        self.tags = typed
            .split(',')
            .filter_map(|pair| {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                (!k.trim().is_empty()).then(|| (k.trim().to_string(), v.trim().to_string()))
            })
            .collect();
    }
}

/// How a grid is marked. `Auto` is each surface's own way — dots on the screen, where a rule
/// would fight the braille, and ruled on paper, the way a desktop tool draws it; `Dots` and
/// `Lines` say one way for every surface.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum GridStyle {
    #[default]
    Auto,
    Dots,
    Lines,
}

impl GridStyle {
    pub const ALL: [GridStyle; 3] = [GridStyle::Auto, GridStyle::Dots, GridStyle::Lines];

    fn is_default(&self) -> bool {
        *self == GridStyle::Auto
    }

    pub fn name(self) -> &'static str {
        match self {
            GridStyle::Auto => "auto",
            GridStyle::Dots => "dots",
            GridStyle::Lines => "lines",
        }
    }

    /// Ruled on the screen and in the terminal picture?
    pub fn ruled_on_screen(self) -> bool {
        self == GridStyle::Lines
    }

    /// Ruled on paper?
    pub fn ruled_on_paper(self) -> bool {
        self != GridStyle::Dots
    }

    pub fn parse(s: &str) -> Option<GridStyle> {
        let want = s.trim().to_ascii_lowercase();
        GridStyle::ALL.into_iter().find(|g| !want.is_empty() && g.name().starts_with(&want))
    }
}

/// A paper size, in the pixels of a 100 % export — a cell ten wide and twenty tall — so a
/// page is a whole number of cells.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Paper {
    #[default]
    UsLetter,
    UsLegal,
    UsTabloid,
    UsExecutive,
    A0,
    A1,
    A2,
    A3,
    A4,
    A5,
    A6,
    A7,
    B4,
    B5,
    Wide16x9,
    Wide16x10,
    Screen4x3,
    /// Width and height, in cells.
    Custom(u32, u32),
}

impl Paper {
    pub const ALL: [Paper; 17] = [
        Paper::UsLetter,
        Paper::UsLegal,
        Paper::UsTabloid,
        Paper::UsExecutive,
        Paper::A0,
        Paper::A1,
        Paper::A2,
        Paper::A3,
        Paper::A4,
        Paper::A5,
        Paper::A6,
        Paper::A7,
        Paper::B4,
        Paper::B5,
        Paper::Wide16x9,
        Paper::Wide16x10,
        Paper::Screen4x3,
    ];

    fn is_default(&self) -> bool {
        *self == Paper::default()
    }

    pub fn name(self) -> String {
        match self {
            Paper::UsLetter => "us-letter".into(),
            Paper::UsLegal => "us-legal".into(),
            Paper::UsTabloid => "us-tabloid".into(),
            Paper::UsExecutive => "us-executive".into(),
            Paper::A0 => "a0".into(),
            Paper::A1 => "a1".into(),
            Paper::A2 => "a2".into(),
            Paper::A3 => "a3".into(),
            Paper::A4 => "a4".into(),
            Paper::A5 => "a5".into(),
            Paper::A6 => "a6".into(),
            Paper::A7 => "a7".into(),
            Paper::B4 => "b4".into(),
            Paper::B5 => "b5".into(),
            Paper::Wide16x9 => "16:9".into(),
            Paper::Wide16x10 => "16:10".into(),
            Paper::Screen4x3 => "4:3".into(),
            Paper::Custom(w, h) => format!("{w}x{h}"),
        }
    }

    /// The page in portrait, in pixels at 100 %.
    pub fn px(self) -> (u32, u32) {
        match self {
            Paper::UsLetter => (850, 1100),
            Paper::UsLegal => (850, 1400),
            Paper::UsTabloid => (1100, 1700),
            Paper::UsExecutive => (700, 1000),
            // The ISO sizes to the nearest whole cell — twenty pixels tall — so a page is
            // a whole number of rows; within a millimetre or two of the real sheet.
            Paper::A0 => (3300, 4680),
            Paper::A1 => (2340, 3300),
            Paper::A2 => (1650, 2340),
            Paper::A3 => (1170, 1660),
            Paper::A4 => (830, 1160),
            Paper::A5 => (580, 820),
            Paper::A6 => (410, 580),
            Paper::A7 => (290, 420),
            Paper::B4 => (980, 1400),
            Paper::B5 => (690, 980),
            Paper::Wide16x9 => (1600, 900),
            Paper::Wide16x10 => (1920, 1200),
            Paper::Screen4x3 => (1600, 1200),
            Paper::Custom(w, h) => (w * 10, h * 20),
        }
    }

    /// The page in cells, turned for landscape.
    pub fn cells(self, landscape: bool) -> (f64, f64) {
        let (w, h) = self.px();
        let (w, h) = ((w as f64 / 10.0).round(), (h as f64 / 20.0).round());
        if landscape { (h, w) } else { (w, h) }
    }

    /// A name, or `WxH` in cells for a custom page.
    pub fn parse(s: &str) -> Option<Paper> {
        let want = s.trim().to_ascii_lowercase();
        if let Some(p) = Paper::ALL.into_iter().find(|p| p.name() == want) {
            return Some(p);
        }
        if let Some((w, h)) = want.split_once('x')
            && let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>())
            && w >= 8
            && h >= 4
        {
            return Some(Paper::Custom(w, h));
        }
        let mut hits = Paper::ALL.into_iter().filter(|p| p.name().starts_with(&want));
        let first = hits.next()?;
        hits.next().map_or(Some(first), |_| None)
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A layer: a named stack that shapes and relations sit on, drawn in order — index 0 at the
/// back — and shown or hidden, unlocked or locked, as one. Most diagram tools have layers
/// and hide them behind "to front" and "to back"; here they are a thing you can see, in the
/// layer browser, the way a picture editor shows them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct LayerDef {
    pub id: u32,
    pub name: String,
    #[serde(default = "yes_", skip_serializing_if = "is_true")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
}

fn yes_() -> bool {
    true
}


fn is_false(b: &bool) -> bool {
    !*b
}

/// The one layer every diagram starts with — and the reason `layers` stays out of a file that
/// never made another: a diagram with the default layer is byte-identical to one from before
/// layers existed.
pub fn default_layers() -> Vec<LayerDef> {
    vec![LayerDef { id: 0, name: "layer 1".into(), visible: true, locked: false }]
}

fn is_default_layers(v: &[LayerDef]) -> bool {
    *v == default_layers()
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Element {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<crate::bitmap::Bitmap>,
    pub id: ElementId,
    pub kind: ShapeKind,
    #[serde(default)]
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// How the label is set: where in the box, and — for the rendering — in what font and
    /// size. Absent from the file while it is the default.
    #[serde(default, skip_serializing_if = "TextStyle::is_default")]
    pub text: TextStyle,
    /// A colour for the outline, instead of the layer's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Colour>,
    /// What the shape is filled with: the layer's own tint, nothing, or a colour.
    #[serde(default, skip_serializing_if = "Fill::is_auto")]
    pub fill: Fill,
    /// Whether the outline is drawn at all. Off, the fill and the label remain.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub outline: bool,
    /// How the outline is drawn: solid, dashed or dotted.
    #[serde(default, skip_serializing_if = "is_solid")]
    pub line: LineStyle,
    /// How solid the whole shape is, 10 to 100 %.
    #[serde(default = "full", skip_serializing_if = "is_full")]
    pub opacity: u8,
    /// The lean across: how many cells the bottom edge sits to the right of the top edge.
    /// A rectangle so leaned is a parallelogram; anything leans the same way.
    #[serde(default, skip_serializing_if = "is_flat")]
    pub skew: f64,
    /// The lean down: how many cells the right edge sits below the left edge.
    #[serde(default, skip_serializing_if = "is_flat")]
    pub skew_y: f64,
    /// The outline's thickness in braille dots: 1, 2 or 3.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub stroke: u8,
    /// An ontology type's rows: an object type's properties, an interface's, an action
    /// type's parameters — and an entity's attributes. Its schema: data, read in the dialog
    /// its schema marker opens, and never drawn in the shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<Property>,
    /// The name code reads this type by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_name: Option<String>,
    /// The name shown for many of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plural: Option<String>,
    /// What the type is, in a sentence or several: read on the sheet, never drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Other names an object type is found by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// What this is where it was defined: a Foundry resource's RID — or, for a thing of
    /// the infrastructure, its ARN, its resource ID, or its address in the code that
    /// builds it, whichever the source it was read from knows it by. It is the thing's
    /// identity there, and so the only thing an ontology export is ever matched by — `e`
    /// finds its connections by it, an import brings it up to date by it, and `:lint` says
    /// by it that the export no longer defines it. Never guessed from a name: an API name
    /// can be changed in Foundry and a display name can be anyone's, and a shape matched to
    /// the wrong type would be rewritten as it. A shape drawn by hand has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rid: Option<String>,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    pub status: Status,
    #[serde(default, skip_serializing_if = "Visibility::is_default")]
    pub visibility: Visibility,
    /// Which layer it sits on — a [`LayerDef::id`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub layer: u32,
    /// Locked: it stays where it is and as it is until unlocked. The cursor can still land
    /// on it, and it can still be related to.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// What this refers to on the tab's other layers — the entity stored in *that*
    /// database, the service running on *that* node. Never a line: see
    /// [`ontology::refers`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<Ref>,
    /// What the shape carries beside its name — a database's engine, a node's instance
    /// type — by the key its kind declares ([`ShapeKind::facts`]). Sorted, so a file is
    /// the same bytes every time it is written.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub facts: std::collections::BTreeMap<String, String>,
    /// The tags it wears where it is provisioned, and any a team gives it here: a name
    /// and a value each, anybody's to choose. The one thing on a shape no table declares.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tags: std::collections::BTreeMap<String, String>,
}

/// A reference to an element on another layer of the same tab: which layer, and which
/// element there. A layer is its own diagram with its own ids, so the id alone would not
/// say enough.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ref {
    pub layer: Layer,
    pub id: ElementId,
}

/// A reference, looked up: what it is called on the layer it points at, and what the rules
/// make of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referred {
    /// The element that refers.
    pub from: ElementId,
    pub to: Ref,
    /// What the target is called; `None` if it is no longer there.
    pub name: Option<String>,
    /// The verb, if the reference is good — "is stored in" — or why it is not.
    pub says: Result<&'static str, &'static str>,
}

/// Why a reference whose target has been deleted is marked. Deleting the target does not
/// reach into another layer to tidy up — that layer has its own undo, and a reference that
/// vanished silently is worse than one that says it is broken.
pub const REFERENCE_GONE: &str = "what it referred to is no longer there — R refers it elsewhere, or takes the reference away";

fn one() -> u8 {
    1
}

fn full() -> u8 {
    100
}

fn is_full(n: &u8) -> bool {
    *n == 100
}

fn is_solid(l: &LineStyle) -> bool {
    *l == LineStyle::Solid
}

/// Where to in the drawing order ([`Document::reorder`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Front,
    Back,
    Forward,
    Backward,
}

/// What a grouping lays under the things in it ([`Document::grounds`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    /// Its layer's colour, held well back toward the page.
    Tint,
    /// The page again: it stands on a wash, and is told from it by being plain.
    Page,
    /// The colour it was given.
    Own(Colour),
}

/// What a shape is filled with. Written as one string — `auto`, `none`, a colour — so the
/// file reads the way the sheet does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Fill {
    /// The layer's own colour: its pastel in the exports, a tint of its accent on screen.
    #[default]
    Auto,
    /// Nothing: the grid shows through.
    None,
    Colour(Colour),
}

impl Fill {
    fn is_auto(&self) -> bool {
        *self == Fill::Auto
    }

    pub fn name(self) -> String {
        match self {
            Fill::Auto => "auto".into(),
            Fill::None => "none".into(),
            Fill::Colour(c) => c.name(),
        }
    }

    /// `auto` (or blank), `none`, or anything `Colour` reads.
    pub fn parse(s: &str) -> Option<Fill> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(Fill::Auto),
            "none" | "no" | "transparent" => Some(Fill::None),
            _ => Colour::parse(s).map(Fill::Colour),
        }
    }

    /// The colour, if there is one to pick.
    pub fn colour(self) -> Option<Colour> {
        match self {
            Fill::Colour(c) => Some(c),
            _ => None,
        }
    }
}

impl From<Fill> for String {
    fn from(f: Fill) -> String {
        f.name()
    }
}

impl TryFrom<String> for Fill {
    type Error = String;
    fn try_from(s: String) -> Result<Fill, String> {
        Fill::parse(&s).ok_or_else(|| format!("not a fill: {s:?}"))
    }
}

impl Element {
    /// Which of the eight looks this shape wears, by its fill and line colour together —
    /// or `custom` when the pair is not one of them.
    pub fn look(&self) -> &'static str {
        ontology::LOOKS
            .iter()
            .find(|(_, fill, line)| self.fill == Fill::Colour(Colour::Hex(*fill)) && self.color == Some(Colour::Hex(*line)))
            .map(|(name, _, _)| *name)
            .unwrap_or("custom")
    }

    /// Put on a look: its fill and its line colour, together.
    pub fn set_look(&mut self, name: &str) -> Result<(), String> {
        let want = name.trim().to_ascii_lowercase();
        let (_, fill, line) = ontology::LOOKS
            .iter()
            .find(|(n, _, _)| *n == want)
            .ok_or_else(|| format!("no look called {name:?} — {}", ontology::LOOKS.iter().map(|l| l.0).collect::<Vec<_>>().join(", ")))?;
        self.fill = Fill::Colour(Colour::Hex(*fill));
        self.color = Some(Colour::Hex(*line));
        Ok(())
    }

    /// What the fill is, on a dark or a light ground: `auto` is the layer's pastel; `none` is
    /// nothing; a colour takes the ground's value.
    pub fn fill_on(&self, light: bool) -> Option<[u8; 3]> {
        match self.fill {
            Fill::Auto => self.kind.pastel(),
            Fill::None => None,
            Fill::Colour(c) => Some(c.on(light)),
        }
    }
}

impl Element {
    /// The height, in cells, that holds this shape's type, its name and the names of what it
    /// refers to, each set as the pictures set them. In cells because that is what a shape's
    /// size is; the pictures measure their own text and wrap it to fit, so this errs toward
    /// room: a line too many is a taller shape, a line too few is a name left out.
    fn height_for(&self, names: &[String], shape: ontology::Shape) -> f64 {
        // A corner text is three quarters the size of a cell's worth of name, and its glyphs
        // run to about seven pixels each in a cell ten wide, inside half a cell of margin.
        let per_line = (((self.w - 1.0) * 10.0 / 7.0).floor() as usize).max(4);
        let mut lines = 1;
        let mut used = 0;
        for name in names {
            let n = name.chars().count();
            // ", " between two on a line.
            if used > 0 && used + 2 + n > per_line {
                lines += 1;
                used = n;
            } else {
                used += if used > 0 { 2 + n } else { n };
            }
        }
        // The name's own lines: wrapped to the shape's inside, as a label is.
        let inner = ((self.w - 2.0).max(1.0)) as usize;
        let mut name_lines = 1;
        let mut run = 0;
        for word in self.label.split_whitespace() {
            let n = word.chars().count();
            if run > 0 && run + 1 + n > inner {
                name_lines += 1;
                run = n;
            } else {
                run += if run > 0 { 1 + n } else { n };
            }
        }
        // The type's row — two under a cap, which is where a cylinder's type is set.
        let type_rows = if shape == ontology::Shape::Cylinder { 2.0 } else { 1.0 };
        // A line of references is a little under a cell; the rest is the margin at the foot.
        (type_rows + name_lines as f64 + lines as f64 * 0.8625 + 0.6).ceil()
    }
}

fn is_one(w: &u8) -> bool {
    *w == 1
}

/// How a label is set inside its shape.
///
/// Alignment is honoured on screen. Font and size cannot be — a terminal has one font and one
/// size — so they are honoured where they can be, in the rendering, and shown in the panel so
/// the diagram carries them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// A family this machine has, by name — see `fonts::families`. `None` is the rendering's
    /// own font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Pixels per em in the rendering. `None` is the rendering's own size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
    #[serde(default, skip_serializing_if = "Align::is_default")]
    pub align: Align,
    #[serde(default, skip_serializing_if = "VAlign::is_default")]
    pub valign: VAlign,
    /// How far the label sits from where its alignment puts it, in cells — anywhere, the
    /// outside of the shape included. Set by dragging it (`T`).
    #[serde(default, skip_serializing_if = "is_still")]
    pub offset: (f64, f64),
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    /// The label's own colour; blank is the ink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Colour>,
    /// A filled band under the label — what makes one legible on a busy line or a grid.
    #[serde(default, skip_serializing_if = "is_false")]
    pub band: bool,
    /// Wrap to the width, or one line cut short with an ellipsis.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub wrap: bool,
    /// The width the label wraps to, in cells; blank is the shape's own inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Cells kept clear between the label and the shape's edge.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub padding: u32,
}

impl Default for TextStyle {
    fn default() -> TextStyle {
        TextStyle {
            font: None,
            size: None,
            align: Align::default(),
            valign: VAlign::default(),
            offset: (0.0, 0.0),
            bold: false,
            italic: false,
            underline: false,
            color: None,
            band: false,
            wrap: true,
            width: None,
            padding: 0,
        }
    }
}

fn is_flat(k: &f64) -> bool {
    *k == 0.0
}

fn is_still(o: &(f64, f64)) -> bool {
    *o == (0.0, 0.0)
}

fn all_still(o: &[(f64, f64); 3]) -> bool {
    o.iter().all(is_still)
}

impl TextStyle {
    pub fn is_default(&self) -> bool {
        *self == TextStyle::default()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    #[default]
    Centre,
    Right,
}

impl Align {
    pub const ALL: [Align; 3] = [Align::Left, Align::Centre, Align::Right];

    pub fn name(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Centre => "centre",
            Align::Right => "right",
        }
    }

    pub fn parse(s: &str) -> Option<Align> {
        let want = s.trim().to_ascii_lowercase();
        let want = if want == "center" { "centre".to_string() } else { want };
        Align::ALL.into_iter().find(|a| a.name() == want || (!want.is_empty() && a.name().starts_with(&want)))
    }

    fn is_default(&self) -> bool {
        *self == Align::default()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum VAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

impl VAlign {
    pub const ALL: [VAlign; 3] = [VAlign::Top, VAlign::Middle, VAlign::Bottom];

    pub fn name(self) -> &'static str {
        match self {
            VAlign::Top => "top",
            VAlign::Middle => "middle",
            VAlign::Bottom => "bottom",
        }
    }

    pub fn parse(s: &str) -> Option<VAlign> {
        let want = s.trim().to_ascii_lowercase();
        VAlign::ALL.into_iter().find(|a| a.name() == want || (!want.is_empty() && a.name().starts_with(&want)))
    }

    fn is_default(&self) -> bool {
        *self == VAlign::default()
    }
}

impl Element {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    /// Whether a point lies inside this element's box.
    pub fn contains(&self, (px, py): (f64, f64)) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    /// Whether all of this element is inside `boundary` — and is the smaller of the two, so
    /// that two boxes drawn one exactly on the other are not each inside the other. What
    /// "drawn in a box" means, for [`Document::held`] and for whatever asks whether a
    /// nesting is already drawn.
    pub fn inside(&self, boundary: &Element) -> bool {
        self.x >= boundary.x && self.y >= boundary.y && self.right() <= boundary.right() && self.bottom() <= boundary.bottom() && self.w * self.h < boundary.w * boundary.h
    }

    /// The eight handles of the element's box, clockwise from the top-left corner: TL, top,
    /// TR, right, BR, bottom, BL, left. A handle is a PORT: where a relation may attach.
    pub fn handles(&self) -> [(f64, f64); 8] {
        let (x, y, r, b) = (self.x, self.y, self.right(), self.bottom());
        let (mx, my) = ((x + r) / 2.0, (y + b) / 2.0);
        [(x, y), (mx, y), (r, y), (r, my), (r, b), (mx, b), (x, b), (x, my)]
    }

    /// Which way is out of this element at `p`, a place on its outline: off the side of its
    /// box that `p` is on, or — on an outline that does not follow the box, an ellipse's —
    /// off the side it is nearest, by its share of the way there from the middle. `None` at
    /// a corner, which is two sides at once and so neither.
    pub fn out_at(&self, p: (f64, f64)) -> Option<crate::shapes::Out> {
        use crate::shapes::Out;
        let (left, right) = ((p.0 - self.x).abs() < 0.5, (p.0 - self.right()).abs() < 0.5);
        let (top, bottom) = ((p.1 - self.y).abs() < 0.5, (p.1 - self.bottom()).abs() < 0.5);
        let (cx, cy) = self.center();
        let (fx, fy) = (if self.w > 0.0 { (p.0 - cx) / self.w } else { 0.0 }, if self.h > 0.0 { (p.1 - cy) / self.h } else { 0.0 });
        let sideways = if fx < 0.0 { Out::Left } else { Out::Right };
        let upright = if fy < 0.0 { Out::Up } else { Out::Down };
        match (left || right, top || bottom) {
            (true, false) => Some(sideways),
            (false, true) => Some(upright),
            (true, true) => None,
            (false, false) if fx.abs() > fy.abs() => Some(sideways),
            (false, false) if fx.abs() < fy.abs() => Some(upright),
            (false, false) => None,
        }
    }

    /// Where a port of this element is on the page.
    pub fn port_point(&self, p: Port) -> (f64, f64) {
        match p {
            Port::Handle(h) => self.handles()[(h as usize).min(7)],
            Port::At(across, down) => (self.x + across * self.w, self.y + down * self.h),
        }
    }

    /// The port that holds a line at `p`, a place on this element's outline. The shares are
    /// kept to a thousandth: closer than a dot of the picture on any shape that fits a
    /// screen, and short enough to read in the file and to type in the sheet.
    pub fn port_at(&self, p: (f64, f64)) -> Port {
        let share = |v: f64, from: f64, over: f64| if over > 0.0 { (((v - from) / over) * 1000.0).round() / 1000.0 } else { 0.5 };
        Port::At(share(p.0, self.x, self.w), share(p.1, self.y, self.h))
    }

    /// The handle nearest a point on the element's edge — which port an unanchored relation
    /// is drawn from.
    pub fn nearest_handle(&self, p: (f64, f64)) -> usize {
        self.handles()
            .iter()
            .enumerate()
            .map(|(i, h)| (i, (h.0 - p.0).powi(2) + ((h.1 - p.1) * 2.0).powi(2)))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map_or(0, |(i, _)| i)
    }

    /// The name a status line or picker calls it by: its label, or its kind when unlabelled.
    pub fn display(&self) -> String {
        match self.label.trim().is_empty() {
            true => format!("({})", self.kind.short()),
            // A note of several lines is named on one: a status line has one.
            false if self.label.contains('\n') => self.label.split_whitespace().collect::<Vec<_>>().join(" "),
            false => self.label.clone(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Relation {
    pub id: RelationId,
    pub kind: RelationKind,
    pub from: ElementId,
    pub to: ElementId,
    /// The label at the centre of the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The labels at either end — a cardinality, a role, a port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_label: Option<String>,
    /// A look of its own, overriding the kind's notation. What a plain link is configured
    /// with; absent on every relation whose kind decides how it is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Notation>,
    /// Where on each element the relation is attached: a handle, or any place on its
    /// outline — see [`Port`]. `None` is unanchored: the line leaves wherever the edge
    /// faces the other element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<Port>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<Port>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub layer: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// How far each node's label sits from its place on the line — tail, centre, head.
    #[serde(default, skip_serializing_if = "all_still")]
    pub offsets: [(f64, f64); 3],
    /// How the three labels are set: font, size, bold, italic, colour, band. Alignment and
    /// the offset are not used here — a relation's labels have places of their own.
    #[serde(default, skip_serializing_if = "TextStyle::is_default")]
    pub text: TextStyle,
    /// Where along the line the centre label sits, in per cent from the tail; blank is
    /// half way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_at: Option<u8>,
    /// Where an orthogonal route turns: cells from the tail along its first leg; blank is
    /// half way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<i64>,
    /// What the line carries beside its ends — a bandwidth, a protocol — by the key its
    /// kind declares ([`RelationKind::facts`]). Sorted, so a file is the same bytes every
    /// time it is written.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub facts: std::collections::BTreeMap<String, String>,
    /// Places the line is made to pass through, tail to head — its bends. With none the
    /// line takes its route's own path; with some it runs straight from each to the next,
    /// so a line can be led round a shape, or two lines between the same pair spread apart.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<(f64, f64)>,
}

/// How the line from one shape of a summary to another is laid out: where it attaches,
/// bends and turns, where its labels sit and how it is routed and lettered. A summary's
/// lines are worked out from the model and never stored (`summary::Model::lines`); this
/// is the part of a line that is the picture's and not the model's, kept by the two
/// shapes it runs between so that it is still the line's when the model next says it.
/// It says nothing: no kind, no verb, no fact.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Laid {
    pub from: ElementId,
    pub to: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Notation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<Port>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<Port>,
    #[serde(default, skip_serializing_if = "all_still")]
    pub offsets: [(f64, f64); 3],
    #[serde(default, skip_serializing_if = "TextStyle::is_default")]
    pub text: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_at: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<(f64, f64)>,
}

impl Laid {
    /// How `r` is laid out, where it is laid out in any way of its own; `None` of a
    /// line that goes as its kind and its two shapes send it.
    pub fn of(r: &Relation) -> Option<Laid> {
        let laid = Laid { from: r.from, to: r.to, style: r.style, from_port: r.from_port, to_port: r.to_port, offsets: r.offsets, text: r.text.clone(), label_at: r.label_at, elbow: r.elbow, bends: r.bends.clone() };
        let plain = Laid { from: r.from, to: r.to, style: None, from_port: None, to_port: None, offsets: [(0.0, 0.0); 3], text: TextStyle::default(), label_at: None, elbow: None, bends: Vec::new() };
        (laid != plain).then_some(laid)
    }

    /// Lay `r` out so.
    pub fn onto(&self, r: &mut Relation) {
        (r.style, r.from_port, r.to_port, r.offsets, r.label_at, r.elbow) = (self.style, self.from_port, self.to_port, self.offsets, self.label_at, self.elbow);
        (r.text, r.bends) = (self.text.clone(), self.bends.clone());
    }
}

impl Relation {
    pub fn offset_at(&self, node: Node) -> (f64, f64) {
        self.offsets[node.index()]
    }

    pub fn offset_mut(&mut self, node: Node) -> &mut (f64, f64) {
        &mut self.offsets[node.index()]
    }
}

/// Which way to move something in the drawing order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Raise {
    /// Above everything on its layer.
    Front,
    /// Beneath everything on its layer.
    Back,
    /// One step up.
    Forward,
    /// One step down.
    Backward,
}

/// The three nodes of a link: where it starts, its centre, and where it ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Node {
    Tail,
    #[default]
    Centre,
    Head,
}

impl Node {
    pub fn index(self) -> usize {
        match self {
            Node::Tail => 0,
            Node::Centre => 1,
            Node::Head => 2,
        }
    }

    pub const ALL: [Node; 3] = [Node::Tail, Node::Centre, Node::Head];

    pub fn name(self) -> &'static str {
        match self {
            Node::Tail => "tail",
            Node::Centre => "centre",
            Node::Head => "head",
        }
    }
}

impl Relation {
    /// How it is drawn. A plain link's look is its own, if it has one. Every other kind's is
    /// the kind's — its line, its colour and its ends are the grammar, what makes a `creates`
    /// read as one wherever it is drawn, and are not to be had otherwise by setting them.
    /// What is its own is how it is laid: its route, its weight, how big its ends are, how
    /// solid it is. And, on a relationship or a link type, the two ends: they are the
    /// cardinality, which is the model and not a look.
    ///
    /// (Any relation could be given any look once: an orange dotted `creates` beside a grey
    /// dashed one said two things where the model said one. A look saved that way is still
    /// in its file; it is not drawn.)
    pub fn notation(&self) -> Notation {
        let kind = self.kind.notation();
        match self.style {
            None => kind,
            Some(own) if self.kind == RelationKind::Link => own,
            Some(own) => {
                let cardinal = |mine: ontology::End, its: ontology::End| if self.kind.ends_are_cardinality() && mine.is_cardinality() { mine } else { its };
                Notation { line: kind.line, color: kind.color, tail: cardinal(own.tail, kind.tail), head: cardinal(own.head, kind.head), ..own }
            }
        }
    }

    pub fn label_at(&self, node: Node) -> Option<&str> {
        match node {
            Node::Tail => self.tail_label.as_deref(),
            Node::Centre => self.label.as_deref(),
            Node::Head => self.head_label.as_deref(),
        }
    }

    /// What the line carries, read aloud in its kind's order: `HTTPS GET /orders`. Only the
    /// facts the kind declares — one left over from a kind it used to be says nothing here —
    /// and of those only the ones short enough to be written along a line (`Fact::on_line`).
    pub fn facts_said(&self) -> Option<String> {
        let said: Vec<&str> = self.kind.facts().iter().filter(|f| f.on_line).filter_map(|f| self.facts.get(f.key)).map(String::as_str).collect();
        if said.is_empty() { None } else { Some(said.join(" ")) }
    }

    /// What is written at a node of the line: its label there — and at the centre, where
    /// there is no label, what the line carries. A link with a bandwidth and no name is
    /// labelled by its bandwidth, because that is what it is.
    pub fn caption(&self, node: Node) -> Option<String> {
        match (self.label_at(node), node) {
            (Some(l), _) => Some(l.to_string()),
            (None, Node::Centre) => self.facts_said(),
            (None, _) => None,
        }
    }

    /// Set what the line carries under `key`; an empty value takes it away.
    pub fn set_fact(&mut self, key: &str, value: &str) {
        match value.trim() {
            "" => {
                self.facts.remove(key);
            }
            v => {
                self.facts.insert(key.to_string(), v.to_string());
            }
        }
    }

    pub fn set_label_at(&mut self, node: Node, text: &str) {
        let v = if text.trim().is_empty() { None } else { Some(text.trim().to_string()) };
        match node {
            Node::Tail => self.tail_label = v,
            Node::Centre => self.label = v,
            Node::Head => self.head_label = v,
        }
    }
}

/// One relation the rules refuse, and why — what `:lint` lists and the canvas marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub relation: RelationId,
    pub why: &'static str,
}

/// How far along its line each relation's centre label sits, where that is not half way —
/// what [`Document::label_spots`] works out, once for a whole diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LabelSpots(std::collections::HashMap<RelationId, f64>);

impl LabelSpots {
    /// The place of `r`'s centre label, from 0 at its tail to 1 at its head.
    pub fn at(&self, r: &Relation) -> f64 {
        self.0.get(&r.id).copied().unwrap_or(0.5)
    }
}

/// One thing a shape's position says: that it is in a box, or lies across one — and what
/// that means for the two kinds, or why it means nothing true. See [`Document::held`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub thing: ElementId,
    pub boundary: ElementId,
    /// The verb, read from the thing to the box — "is provisioned in" — or the reason.
    pub says: Result<&'static str, &'static str>,
    /// The thing is a box drawn partly over this one, not inside it.
    pub spans: bool,
}

impl Document {
    pub fn alloc_element_id(&mut self) -> ElementId {
        let id = self.next_element_id;
        self.next_element_id += 1;
        id
    }

    pub fn alloc_relation_id(&mut self) -> RelationId {
        let id = self.next_relation_id;
        self.next_relation_id += 1;
        id
    }

    /// Place an element of `kind` at `(x, y)`, at the kind's own default size.
    /// Where a relation node's label sits: its place along the line, plus wherever it has
    /// been dragged to. Shared by the screen and every export.
    ///
    /// This works out every centre label's place to find one ([`Document::label_spots`]);
    /// a surface that draws them all asks for the spots once and uses
    /// [`Document::label_point_in`].
    pub fn label_point(&self, r: &Relation, node: Node) -> Option<(f64, f64)> {
        self.label_point_in(&self.label_spots(), r, node)
    }

    /// [`Document::label_point`], with the centre labels' places already worked out.
    pub fn label_point_in(&self, spots: &LabelSpots, r: &Relation, node: Node) -> Option<(f64, f64)> {
        let pts = self.route(r)?;
        let t = match node {
            Node::Tail => 0.18,
            Node::Centre => spots.at(r),
            Node::Head => 0.82,
        };
        let (x, y) = crate::shapes::along(&pts, t);
        let (dx, dy) = r.offset_at(node);
        Some((x + dx, y + dy))
    }

    /// How far along its line each relation's centre label sits. The one place that is
    /// decided, for the screen and every picture.
    ///
    /// A label put somewhere by hand stays there: one with a `label at`, or one that has
    /// been dragged, is half way or where it was told, whatever is under it. Every other
    /// label starts half way and, if that puts it on another line, another label or a
    /// shape, slides along its own line to the nearest place that is clearer. A stretch of
    /// the line that no other line runs along counts as clear, so where several lines share
    /// a run — five links into one gateway — each is labelled on the part that is its own.
    ///
    /// Half way was the whole rule once, and on a diagram with a shared run every label
    /// landed on the run, one over another, and on whatever crossed it.
    ///
    /// The labels are placed in file order, each avoiding those before it, so the same
    /// file gives the same picture. The two shapes a line joins are not in its way: a
    /// label between two shapes that stand close is half way, over both.
    pub fn label_spots(&self) -> LabelSpots {
        /// The cells kept clear beside a label, each side.
        const MARGIN: f64 = 1.0;
        /// How far a label may slide from half way, and by how much a step: a label at the
        /// very end of a line reads as the end's.
        const REACH: usize = 20;
        const STEP: f64 = 0.02;
        type Rect = (f64, f64, f64, f64);
        let meet = |a: Rect, b: Rect| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
        // Where the words go, on the screen — a row above the line — and on paper, on it.
        let rect = |p: (f64, f64), w: f64| -> Rect { (p.0 - w / 2.0 - MARGIN, p.1 - 1.6, p.0 + w / 2.0 + MARGIN, p.1 + 1.0) };
        let routes: Vec<(RelationId, Vec<(f64, f64)>)> = self.relations.iter().filter_map(|r| Some((r.id, self.route(r)?))).collect();
        let route_of = |id: RelationId| routes.iter().find(|(i, _)| *i == id).map(|(_, pts)| pts);
        let words = |r: &Relation| self.caption(r, Node::Centre).map(|t| (t.chars().count() as f64).min(40.0));
        let by_hand = |r: &Relation| r.label_at.is_some() || r.offset_at(Node::Centre) != (0.0, 0.0);
        // A box around things is in the way where its name is written and along its four
        // edges, not across its whole: a label inside it is on nothing.
        let shapes: Vec<(ElementId, Rect)> = self
            .elements
            .iter()
            .flat_map(|e| match e.kind.is_composite() {
                true => vec![
                    (e.id, (e.x, e.y - 0.5, e.x + 4.0 + e.label.chars().count().max(e.kind.short().chars().count()) as f64, e.y + 2.0)),
                    (e.id, (e.x, e.y - 0.5, e.right(), e.y + 0.5)),
                    (e.id, (e.x, e.bottom() - 0.5, e.right(), e.bottom() + 0.5)),
                    (e.id, (e.x - 0.5, e.y, e.x + 0.5, e.bottom())),
                    (e.id, (e.right() - 0.5, e.y, e.right() + 0.5, e.bottom())),
                ],
                false => vec![(e.id, (e.x, e.y, e.right(), e.bottom() + 0.5))],
            })
            .collect();
        // A junction's dot is what says two lines join there; words over it would hide that.
        let joins: Vec<Rect> = self.junctions().into_iter().map(|(x, y)| (x - 1.5, y - 1.0, x + 1.5, y + 1.0)).collect();
        let mut placed: Vec<Rect> = Vec::new();
        let mut spots = LabelSpots::default();
        // Those placed by hand first: they are where they are, and the rest go round them.
        for r in self.relations.iter().filter(|r| by_hand(r)) {
            let t = r.label_at.map_or(0.5, |p| p as f64 / 100.0);
            spots.0.insert(r.id, t);
            if let (Some(pts), Some(w)) = (route_of(r.id), words(r)) {
                let (x, y) = crate::shapes::along(pts, t);
                let (dx, dy) = r.offset_at(Node::Centre);
                placed.push(rect((x + dx, y + dy), w));
            }
        }
        for r in self.relations.iter().filter(|r| !by_hand(r)) {
            let (Some(pts), Some(w)) = (route_of(r.id), words(r)) else { continue };
            let cost = |t: f64| -> f64 {
                let at = rect(crate::shapes::along(pts, t), w);
                let lines = routes.iter().filter(|(id, other)| *id != r.id && other.windows(2).any(|s| crate::shapes::segment_meets_rect(s[0], s[1], at))).count();
                let boxes = shapes.iter().filter(|(id, b)| *id != r.from && *id != r.to && meet(at, *b)).count();
                let labels = placed.iter().chain(&joins).filter(|b| meet(at, **b)).count();
                (lines * 3 + (boxes + labels) * 6) as f64 + (t - 0.5).abs()
            };
            let mut best = (0.5, cost(0.5));
            // Nothing in the way half way: that is where it goes, and nothing else is asked.
            if best.1 > 0.0 {
                for k in 1..=REACH {
                    for t in [0.5 - k as f64 * STEP, 0.5 + k as f64 * STEP] {
                        let c = cost(t);
                        if c < best.1 {
                            best = (t, c);
                        }
                    }
                }
            }
            if best.0 != 0.5 {
                spots.0.insert(r.id, best.0);
            }
            placed.push(rect(crate::shapes::along(pts, best.0), w));
        }
        spots
    }

    /// Take a relation's centre label in hand where it stands: if the app placed it, keep
    /// that place as its `label at`, so that it is now placed by hand and is where it was.
    /// Asked before a label is first moved.
    ///
    /// Without this the first cell of a drag sent the label somewhere else. A label with an
    /// offset is placed by hand, and one placed by hand starts from half way — so a label
    /// the app had slid along its line to a clear stretch jumped back to the middle the
    /// moment it was nudged, and was dragged from there. `label at` is whole per cent, so
    /// what the rounding loses is made up in the offset: the label does not move at all.
    pub fn hold_label(&mut self, id: RelationId) {
        let Some(r) = self.relation(id) else { return };
        if r.label_at.is_some() || r.offset_at(Node::Centre) != (0.0, 0.0) {
            return;
        }
        let t = self.label_spots().at(r);
        if t == 0.5 {
            return;
        }
        let Some(pts) = self.route(r) else { return };
        let pct = (t * 100.0).round().clamp(5.0, 95.0);
        let (was, now) = (crate::shapes::along(&pts, t), crate::shapes::along(&pts, pct / 100.0));
        if let Some(r) = self.relation_mut(id) {
            r.label_at = Some(pct as u8);
            *r.offset_mut(Node::Centre) = (was.0 - now.0, was.1 - now.1);
        }
    }

    /// Where lines join: each place two lines of one kind that share a shape stop running
    /// together — one turns off, or the other arrives. Drawn as a dot, by every surface, so
    /// that a line turning off a shared run can be told from one that crosses it: a
    /// crossing has no dot.
    ///
    /// Only lines of one kind with a shape in common join. Two lines to different shapes
    /// that happen to lie on one another are not a junction — they are a diagram to tidy —
    /// and a dot there would say they were connected. Only level and upright runs are
    /// read: that is what a shared run is made of, and two slanted lines lie on one
    /// another only by accident.
    ///
    /// The end of a shared run that is on the shape both lines go to is not a junction: it
    /// is the shape. And where both lines turn a corner together the run goes on.
    pub fn junctions(&self) -> Vec<(f64, f64)> {
        /// A run shorter than this is two lines touching, not running together.
        const RUN: f64 = 0.5;
        const NEAR: f64 = 0.01;
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < NEAR && (a.1 - b.1).abs() < NEAR;
        let routes: Vec<(&Relation, Vec<(f64, f64)>)> = self.relations.iter().filter_map(|r| Some((r, self.route(r)?))).collect();
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (i, (a, pa)) in routes.iter().enumerate() {
            for (b, pb) in &routes[i + 1..] {
                let share = a.from == b.from || a.from == b.to || a.to == b.from || a.to == b.to;
                if a.kind != b.kind || !share {
                    continue;
                }
                // Each stretch the two run along together, by its two ends.
                let mut ends: Vec<(f64, f64)> = Vec::new();
                for s in pa.windows(2) {
                    for t in pb.windows(2) {
                        let level = |p: (f64, f64), q: (f64, f64)| (p.1 - q.1).abs() < NEAR;
                        let upright = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).abs() < NEAR;
                        if level(s[0], s[1]) && level(t[0], t[1]) && level(s[0], t[0]) {
                            let (lo, hi) = (s[0].0.min(s[1].0).max(t[0].0.min(t[1].0)), s[0].0.max(s[1].0).min(t[0].0.max(t[1].0)));
                            if hi - lo > RUN {
                                ends.extend([(lo, s[0].1), (hi, s[0].1)]);
                            }
                        } else if upright(s[0], s[1]) && upright(t[0], t[1]) && upright(s[0], t[0]) {
                            let (lo, hi) = (s[0].1.min(s[1].1).max(t[0].1.min(t[1].1)), s[0].1.max(s[1].1).min(t[0].1.max(t[1].1)));
                            if hi - lo > RUN {
                                ends.extend([(s[0].0, lo), (s[0].0, hi)]);
                            }
                        }
                    }
                }
                let terminal = |p: (f64, f64), pts: &[(f64, f64)]| pts.first().is_some_and(|e| near(*e, p)) || pts.last().is_some_and(|e| near(*e, p));
                for (k, p) in ends.iter().enumerate() {
                    // Met twice, it is a corner both turn: the run goes on round it.
                    let goes_on = ends.iter().enumerate().any(|(j, q)| j != k && near(*p, *q));
                    if !goes_on && !terminal(*p, pa) && !terminal(*p, pb) && !out.iter().any(|q| near(*p, *q)) {
                        out.push(*p);
                    }
                }
            }
        }
        out
    }

    /// Where a relation's three nodes are marked while it is focused: on the line itself,
    /// wherever their labels have been dragged to. The one place the marks are put — both
    /// renderers draw them from here, and a double click reads back which one it landed on.
    pub fn node_marks(&self, r: &Relation) -> Option<[(Node, (f64, f64)); 3]> {
        let pts = self.route(r)?;
        Some([(Node::Tail, 0.18), (Node::Centre, 0.5), (Node::Head, 0.82)].map(|(node, t)| (node, crate::shapes::along(&pts, t))))
    }

    /// The line a relation is drawn along, end to end: two points for a straight one, the
    /// corners of an orthogonal one, a sampled curve. Every surface draws from this.
    pub fn route(&self, r: &Relation) -> Option<Vec<(f64, f64)>> {
        let (p1, p2) = self.end_points(r)?;
        // An orthogonal route leaves squarely from the edge it starts on: down from a top
        // or bottom edge, across from a side — not along the edge itself.
        let across_first = self.element(r.from).map(|e| e.out_at(p1).map(|out| out.across()));
        // A line with bends goes where it is led, from each to the next. An orthogonal one
        // stays at right angles while it does: each leg is one corner — across, then up or
        // down, or the other way about, whichever way the line leaves its first shape — so
        // dragging a bend moves two legs and leaves every angle square. Any other line runs
        // straight from bend to bend.
        if !r.bends.is_empty() {
            let through: Vec<(f64, f64)> = std::iter::once(p1).chain(r.bends.iter().copied()).chain(std::iter::once(p2)).collect();
            if r.notation().route != ontology::Route::Orthogonal {
                return Some(through);
            }
            let across = across_first.flatten().unwrap_or((through[1].0 - p1.0).abs() >= (through[1].1 - p1.1).abs() * 2.0);
            let mut out = vec![p1];
            for leg in through.windows(2) {
                let (a, b) = (leg[0], leg[1]);
                let corner = if across { (b.0, a.1) } else { (a.0, b.1) };
                // Two points in line need no corner between them.
                if corner != a && corner != b {
                    out.push(corner);
                }
                out.push(b);
            }
            return Some(out);
        }
        Some(self.lead(self.element(r.from), p1, self.element(r.to), p2, r.notation().route, r.elbow))
    }

    /// The line from `p1` on one shape to `p2` on another, with no bends to lead it: the one
    /// place that is drawn, for a relation and for a line still in the hand, so that what is
    /// shown while it is pulled is what is made when it is let go. An end with no shape — the
    /// pointer, on the way — is a place and nothing more.
    ///
    /// A right-angled line leaves and arrives squarely ([`crate::shapes::squared`]). How far
    /// it runs out of a shape before it may turn is the `elbow`, at the tail, when there is
    /// one; else half way to the other shape, where that shape is ahead of it, so the turn
    /// is in the middle of the gap; else a short stub, enough to clear the outline.
    ///
    /// That line is the one drawn wherever it goes through nothing. Where a shape or a box's
    /// name is in its way ([`Document::in_the_way`]) it is led round ([`crate::shapes::around`]).
    /// Only a right-angled line: a straight one and a curved one are asked for, and go where
    /// they are put, and so does a line with bends, which [`Document::route`] never brings here.
    pub fn lead(&self, from: Option<&Element>, p1: (f64, f64), to: Option<&Element>, p2: (f64, f64), route: ontology::Route, elbow: Option<i64>) -> Vec<(f64, f64)> {
        use crate::shapes::Out;
        let (out1, out2) = (from.and_then(|e| e.out_at(p1)), to.and_then(|e| e.out_at(p2)));
        let plain = crate::shapes::route_from(p1, p2, route, elbow, out1.map(|o| o.across()));
        if route != ontology::Route::Orthogonal {
            return plain;
        }
        let reach = |out: Out, p: (f64, f64), other: Option<&Element>| {
            let (stub, gap) = match out {
                Out::Right => (STUB.0, other.map(|o| o.x - p.0)),
                Out::Left => (STUB.0, other.map(|o| p.0 - o.right())),
                Out::Down => (STUB.1, other.map(|o| o.y - p.1)),
                Out::Up => (STUB.1, other.map(|o| p.1 - o.bottom())),
            };
            gap.filter(|g| *g > stub * 2.0).map_or(stub, |g| g / 2.0)
        };
        let tail = out1.map(|out| (out, elbow.map_or_else(|| reach(out, p1, to), |e| e as f64)));
        let head = out2.map(|out| (out, reach(out, p2, from)));
        let squared = crate::shapes::squared(p1, tail, p2, head, plain);
        // The line as it always was, where nothing is in its way; led round what is, where
        // something is. With no way round, it is drawn through: a line is never left out.
        let in_the_way = self.in_the_way(from, to, p1, p2, true);
        if !crate::shapes::crosses(&squared, &in_the_way) {
            return squared;
        }
        // Led round, the line could come back through the shape it left, which the line
        // above never does: its own two shapes are in its way as well. Round every box
        // with no box in it first; where there is no such way, round the shapes and the
        // names alone, through the boxes.
        let ends = [from, to].into_iter().flatten().filter(|e| !e.kind.is_composite()).map(|e| (e.x, e.y, e.w, e.h));
        let led = |mut walls: Vec<crate::shapes::Rect>| {
            walls.extend(ends.clone());
            crate::shapes::around(p1, out1, p2, out2, &walls)
        };
        led(in_the_way).or_else(|| led(self.in_the_way(from, to, p1, p2, false))).unwrap_or(squared)
    }

    /// What a line from `from` to `to` is led round: the one place that is decided.
    ///
    /// - Every shape that is drawn and is not a box around things.
    /// - The name of every box, which is written at its top left-hand corner.
    /// - With `boxes`, every box that has no box inside it — a subnet, a security group
    ///   round one node, a project with nothing drawn in it. Such a box is read as one
    ///   thing, and a line through it reads as a line to something in it. A box with boxes
    ///   in it is crossed: a line into a network crosses the network's edge, and the
    ///   account's it is in.
    ///
    /// A shape drawn round either end is crossed whatever it is: the line has to. The two
    /// ends are not listed: [`Document::lead`] adds them where the line is led round
    /// something.
    ///
    /// Only what lies near the two ends is looked at ([`REACH`]): a line is led round what is
    /// between its shapes, and a diagram has too many shapes to ask each line about all of
    /// them every time it is drawn.
    ///
    /// (Boxes were all crossed at first. A line then ran through the middle of a subnet it
    /// had nothing to do with, under the subnet's name.)
    fn in_the_way(&self, from: Option<&Element>, to: Option<&Element>, p1: (f64, f64), p2: (f64, f64), boxes: bool) -> Vec<crate::shapes::Rect> {
        /// How far beyond its two ends a line looks for what is in its way, across and down.
        const REACH: (f64, f64) = (40.0, 20.0);
        let (lo, hi) = ((p1.0.min(p2.0) - REACH.0, p1.1.min(p2.1) - REACH.1), (p1.0.max(p2.0) + REACH.0, p1.1.max(p2.1) + REACH.1));
        let near = |e: &&Element| e.x < hi.0 && e.right() > lo.0 && e.y < hi.1 && e.bottom() > lo.1;
        let holds = |e: &Element, t: &Element| t.id != e.id && e.x <= t.x && e.y <= t.y && e.right() >= t.right() && e.bottom() >= t.bottom();
        let around = |e: &Element| [from, to].into_iter().flatten().any(|t| holds(e, t));
        let is_end = |e: &Element| [from, to].into_iter().flatten().any(|t| t.id == e.id);
        let drawn: Vec<&Element> = self.elements.iter().filter(|e| self.element_visible(e.id)).collect();
        let innermost = |e: &Element| !drawn.iter().any(|t| t.kind.is_composite() && holds(e, t));
        drawn
            .iter()
            .copied()
            .filter(near)
            .filter(|e| !is_end(e))
            .filter_map(|e| {
                if !e.kind.is_composite() || (boxes && innermost(e)) {
                    return (!around(e)).then_some((e.x, e.y, e.w, e.h));
                }
                // The kind's tag and the name under it: two rows, as wide as the longer.
                let wide = e.display().chars().count().max(e.tag_word().chars().count()) as f64;
                let rows = if e.under_name().is_some() { 3.0f64 } else { 2.0 };
                (wide > 0.0).then_some((e.x + 1.0, e.y, (wide + 2.0).min(e.w - 1.0), rows.min(e.h)))
            })
            .collect()
    }

    pub fn add(&mut self, kind: ShapeKind, label: impl Into<String>, x: f64, y: f64) -> ElementId {
        let (w, h) = kind.default_size();
        let id = self.alloc_element_id();
        let layer = self.metadata.layer;
        self.elements.push(Element {
            image: None,
            id,
            kind,
            label: label.into(),
            x,
            y,
            w,
            h,
            text: TextStyle::default(),
            color: None,
            fill: Fill::Auto,
            outline: true,
            line: LineStyle::Solid,
            opacity: 100,
            skew: 0.0,
            skew_y: 0.0,
            properties: Vec::new(),
            api_name: None,
            plural: None,
            description: None,
            aliases: Vec::new(),
            rid: None,
            status: Status::Active,
            visibility: Visibility::Normal,
            stroke: 1,
            layer,
            locked: false,
            refs: Vec::new(),
            facts: Default::default(),
            tags: Default::default(),
        });
        id
    }

    /// Put a bend in a relation at `at`, in its place along the line: between whichever two
    /// of its points — its ends and the bends it has — `at` lies nearest to the leg of.
    /// Returns the new bend's index.
    pub fn add_bend(&mut self, rel: RelationId, at: (f64, f64)) -> Option<usize> {
        let r = self.relation(rel)?;
        let (p1, p2) = self.end_points(r)?;
        let pts: Vec<(f64, f64)> = std::iter::once(p1).chain(r.bends.iter().copied()).chain(std::iter::once(p2)).collect();
        // How far `at` is from a leg, in what the eye sees: a cell is twice as tall as wide.
        let off = |a: (f64, f64), b: (f64, f64)| {
            let (ax, ay, bx, by, px, py) = (a.0, a.1 * 2.0, b.0, b.1 * 2.0, at.0, at.1 * 2.0);
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = dx * dx + dy * dy;
            let t = if len2 < f64::EPSILON { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) };
            ((px - ax - dx * t).powi(2) + (py - ay - dy * t).powi(2)).sqrt()
        };
        let leg = (0..pts.len() - 1).min_by(|i, j| off(pts[*i], pts[*i + 1]).partial_cmp(&off(pts[*j], pts[*j + 1])).unwrap_or(std::cmp::Ordering::Equal))?;
        self.relation_mut(rel)?.bends.insert(leg, at);
        Some(leg)
    }

    /// Let go of the port at the end of a line its bend `at` is next to — the first bend's
    /// is the tail, the last one's the head; an only bend is next to both, and it is the
    /// nearer end that is let go, since that is the leg that was taken hold of. An end held
    /// at a port stays there whatever is done to the line; one let go leaves its shape
    /// toward the bend ([`Document::end_points`]) and so follows it. Taking hold of a line
    /// by the bend beside an end is asking for that end to come along.
    pub fn loosen_ends_at(&mut self, rel: RelationId, at: usize) {
        let Some((bend, n, ends)) = self.relation(rel).and_then(|r| Some((*r.bends.get(at)?, r.bends.len(), self.end_points(r)?))) else { return };
        // As the eye has it: a cell is twice as tall as it is wide.
        let far = |p: (f64, f64)| (p.0 - bend.0).powi(2) + ((p.1 - bend.1) * 2.0).powi(2);
        let (tail, head) = match n {
            1 => (far(ends.0) <= far(ends.1), far(ends.1) < far(ends.0)),
            _ => (at == 0, at + 1 == n),
        };
        let Some(r) = self.relation_mut(rel) else { return };
        if tail {
            r.from_port = None;
        }
        if head {
            r.to_port = None;
        }
    }

    /// Carry the bends of every relation whose two ends both moved by `(dx, dy)` along with
    /// them. A bend is a place on the page, so a line whose whole length moves has to take
    /// its bends with it; one with an end left behind keeps them, and stretches.
    ///
    /// `led` is a picked set being moved: there a line with one end in the set takes the
    /// bends on that end's half of it — the first of them from a tail that moved, the last
    /// from a head, the middle one of an odd number with them — and leaves the rest by the
    /// end that stayed. By their order along the line and not by how near they are, so that
    /// which bends go is the same at every step of a drag. (Left where they were, the bends
    /// beside a set that had moved away led the line back to where the set had been, and
    /// each line had to be straightened by hand.)
    pub fn shift_bends(&mut self, moved: &[ElementId], dx: f64, dy: f64, led: bool) {
        for r in &mut self.relations {
            let (tail, head) = (moved.contains(&r.from), moved.contains(&r.to));
            let n = r.bends.len();
            let go = match (tail, head) {
                (true, true) => 0..n,
                (true, false) if led => 0..n.div_ceil(2),
                (false, true) if led => n / 2..n,
                _ => 0..0,
            };
            for b in &mut r.bends[go] {
                *b = (b.0 + dx, b.1 + dy);
            }
        }
    }

    /// Make `from` refer to `to`, or stop it if it already does. Returns whether it now
    /// refers. Like `connect`, this never asks the rules: a reference they refuse is kept
    /// and marked.
    pub fn toggle_ref(&mut self, from: ElementId, to: Ref) -> bool {
        let Some(e) = self.element_mut(from) else { return false };
        match e.refs.iter().position(|r| *r == to) {
            Some(at) => {
                e.refs.remove(at);
                false
            }
            None => {
                e.refs.push(to);
                true
            }
        }
    }

    /// Make room in a shape for what it refers to: if its type, its name and the names of
    /// the things it refers to — wrapped to its width, the way the pictures set them inside
    /// it — need more height than it has, it is made that much taller. Never shorter: a
    /// height its drawer chose is theirs, and a reference taken away leaves it be. Returns
    /// whether it grew.
    ///
    /// A shape says what it rests on inside itself, and one that rests on many things is a
    /// taller shape: a database that stores eight tables is not the size of one that stores
    /// one. Without this the names were squeezed against the shape's own, or counted and
    /// left out. It is asked for when a reference is made — by `R`, and when an example is
    /// built — and is part of that step. `names` are what its references are called, in
    /// order, which only the tab's other layers know.
    pub fn make_room(&mut self, id: ElementId, names: &[String]) -> bool {
        let page = self.metadata.page.clone();
        let Some(e) = self.element_mut(id) else { return false };
        if e.kind.is_sketch() || e.kind.is_composite() || names.is_empty() {
            return false;
        }
        let needed = e.height_for(names, page.shape(e.kind));
        let grew = e.h < needed;
        if grew {
            e.h = needed;
        }
        grew
    }

    /// Every reference made on this diagram, looked up among the tab's `layers` and judged.
    /// This is the only place a reference is checked: the chips on the canvas, `:lint`, the
    /// header's count and `--check` all read it.
    pub fn referred(&self, layers: &[&Document]) -> Vec<Referred> {
        let mut out = Vec::new();
        for e in self.elements_in_order() {
            for to in &e.refs {
                let target = layers
                    .iter()
                    .find(|d| d.metadata.view == View::of(to.layer))
                    .and_then(|d| d.element(to.id));
                out.push(Referred {
                    from: e.id,
                    to: *to,
                    name: target.map(|t| t.display()),
                    says: match target {
                        Some(t) => ontology::refers(e.kind, t.kind),
                        None => Err(REFERENCE_GONE),
                    },
                });
            }
        }
        out
    }

    pub fn element(&self, id: ElementId) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn element_mut(&mut self, id: ElementId) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    /// Remove an element and every relation that touched it — a dangling relation is a line
    /// to nowhere, and the file loader would rightly refuse it.
    pub fn remove_element(&mut self, id: ElementId) {
        self.elements.retain(|e| e.id != id);
        self.relations.retain(|r| r.from != id && r.to != id);
    }

    pub fn relation(&self, id: RelationId) -> Option<&Relation> {
        self.relations.iter().find(|r| r.id == id)
    }

    pub fn relation_mut(&mut self, id: RelationId) -> Option<&mut Relation> {
        self.relations.iter_mut().find(|r| r.id == id)
    }

    pub fn remove_relation(&mut self, id: RelationId) {
        self.relations.retain(|r| r.id != id);
    }

    /// Join two elements. Refuses a relation from an element to itself — the one line that can
    /// never mean anything — and a relation between elements that do not exist.
    pub fn connect(&mut self, kind: RelationKind, from: ElementId, to: ElementId) -> Result<RelationId, &'static str> {
        if from == to {
            return Err("an element cannot relate to itself");
        }
        if self.element(from).is_none() || self.element(to).is_none() {
            return Err("no such element");
        }
        let id = self.alloc_relation_id();
        let layer = self.metadata.layer;
        self.relations.push(Relation { id, kind, from, to, label: None, tail_label: None, head_label: None, style: None, from_port: None, to_port: None, layer, locked: false, offsets: [(0.0, 0.0); 3], text: TextStyle::default(), label_at: None, elbow: None, facts: Default::default(), bends: Vec::new() });
        Ok(id)
    }

    /// Every relation touching an element: outgoing first, then incoming, each in file order.
    /// This is the order `Tab` walks them in, so it has to be stable.
    pub fn incident(&self, id: ElementId) -> Vec<RelationId> {
        let out = self.relations.iter().filter(|r| r.from == id).map(|r| r.id);
        let inc = self.relations.iter().filter(|r| r.to == id && r.from != id).map(|r| r.id);
        out.chain(inc).collect()
    }

    /// The far end of a relation, seen from `here`.
    pub fn other_end(&self, rel: RelationId, here: ElementId) -> Option<ElementId> {
        let r = self.relation(rel)?;
        Some(if r.from == here { r.to } else { r.from })
    }

    /// What is written at a node of a line: its own caption ([`Relation::caption`]) — and,
    /// at the centre of a frame's line that has none, the verb its two ends say of each
    /// other ([`ontology::says`]), read from tail to head. The verb is asked each time and
    /// kept nowhere, so the line cannot say other than the rules do; a line the rules have
    /// no verb for is bare, and marked.
    pub fn caption(&self, r: &Relation, node: Node) -> Option<String> {
        r.caption(node).or_else(|| {
            if node != Node::Centre || r.kind.family() != ontology::Family::Crossing {
                return None;
            }
            let (a, b) = (self.element(r.from)?, self.element(r.to)?);
            ontology::says(a.kind, b.kind).ok().map(|s| s.verb.to_string())
        })
    }

    /// The layer a shape is marked with: its own, on a frame or a summary — where things
    /// of several layers stand together and each says which it is of — and none on a
    /// layer, where every shape is of the one. The one place it is decided, for every
    /// picture.
    pub fn layer_mark(&self, e: &Element) -> Option<Layer> {
        (self.metadata.view.crosses_layers() && Layer::FIVE.contains(&e.kind.layer())).then(|| e.kind.layer())
    }

    /// A shape's kind as it is written on its top edge, where the shape is too small to
    /// wear it inside (`Element::tag_fits`): the tag with a space either side, if the
    /// edge has room for it between its corners — and for the layer's chip after it, a
    /// cell clear, where a frame writes one there. `None` for a shape that wears its kind
    /// inside, for a box, which always has its kind on its edge, for a plain shape, whose
    /// kind is its outline, and for one too narrow even for this: that one says its kind
    /// when the pointer rests on it. The one place it is decided — the canvas writes it
    /// and the pointer's tip stands aside for it.
    pub fn edge_tag(&self, e: &Element) -> Option<String> {
        if e.kind.is_sketch() || e.kind.is_composite() || e.tag_fits() {
            return None;
        }
        let tag = format!(" {} ", e.tag());
        let chip = self.layer_mark(e).map_or(0, |l| l.tag().chars().count() + 2 + EDGE_GAP);
        ((e.w as usize).saturating_sub(2) >= tag.chars().count() + chip).then_some(tag)
    }

    /// A shape's kind as paper writes it in its corner: the kind's tag — and on a frame its
    /// layer after it, since paper may be read with no legend beside it.
    pub fn kind_tag(&self, e: &Element) -> String {
        match self.layer_mark(e) {
            Some(l) => format!("{} · {}", e.tag_word(), l.tag()),
            None => e.tag_word().to_string(),
        }
    }

    /// Whether the rules allow a relation as drawn.
    pub fn check(&self, r: &Relation) -> Result<(), &'static str> {
        let (Some(a), Some(b)) = (self.element(r.from), self.element(r.to)) else {
            return Err("a relation to an element that is not there");
        };
        ontology::allowed(r.kind, a.kind, b.kind)
    }

    /// Every relation the rules refuse, in file order. None of a summary's: its lines
    /// are the model's, lifted to the shapes that stand for their ends, and each was
    /// judged where it was drawn, on its layer.
    pub fn lint(&self) -> Vec<Problem> {
        if self.metadata.view.is_summary() {
            return Vec::new();
        }
        self.relations
            .iter()
            .filter_map(|r| self.check(r).err().map(|why| Problem { relation: r.id, why }))
            .collect()
    }

    /// Where a relation's line starts and ends: at its ports where it has them, else where
    /// each element's edge faces the other. The one place this is decided.
    pub fn end_points(&self, r: &Relation) -> Option<((f64, f64), (f64, f64))> {
        let (a, b) = (self.element(r.from)?, self.element(r.to)?);
        // An end with no port leaves its shape toward wherever the line goes next: the
        // other shape — or, on a line with bends, the first bend it meets. A right-angled
        // line led by a bend leaves level with that bend, sliding along the edge as the
        // bend is moved, so that it runs straight out to it and makes no corner to get
        // there; any other leaves on the way from the shape's middle.
        let square = !r.bends.is_empty() && r.notation().route == ontology::Route::Orthogonal;
        let leave = |e: &Element, toward: (f64, f64)| match square {
            true => crate::shapes::facing_point(e.x, e.y, e.w, e.h, toward),
            false => crate::shapes::edge_point(e.x, e.y, e.w, e.h, toward),
        };
        // That is a place on the shape's box, and the line ends on the shape: from there it
        // is carried in to the outline — straight in off a side, so a right-angled line stays
        // level with its bend; toward the middle from anywhere else, along the way it came.
        let land = |e: &Element, toward: (f64, f64)| {
            let p = leave(e, toward);
            let (cx, cy) = e.center();
            let (side, level) = (p.0 == e.x || p.0 == e.right(), p.1 == e.y || p.1 == e.bottom());
            let inward = match (square, side, level) {
                (true, true, false) => (cx, p.1),
                (true, false, true) => (p.0, cy),
                _ => (cx, cy),
            };
            crate::shapes::landing(&self.metadata.page, e, p, inward)
        };
        let p1 = match r.from_port {
            Some(p) => a.port_point(p),
            None => land(a, r.bends.first().copied().unwrap_or_else(|| b.center())),
        };
        let p2 = match r.to_port {
            Some(p) => b.port_point(p),
            None => land(b, r.bends.last().copied().unwrap_or_else(|| a.center())),
        };
        Some((p1, p2))
    }

    /// Which handle of `el` the relation is on — its port, or the handle nearest where its
    /// line leaves, for an unanchored end and for one held at a place between handles.
    /// `None` if the relation does not touch the element.
    pub fn port_on(&self, r: &Relation, el: ElementId) -> Option<usize> {
        let e = self.element(el)?;
        let (p1, p2) = self.end_points(r)?;
        if r.from == el {
            Some(match r.from_port {
                Some(Port::Handle(h)) => h as usize,
                _ => e.nearest_handle(p1),
            })
        } else if r.to == el {
            Some(match r.to_port {
                Some(Port::Handle(h)) => h as usize,
                _ => e.nearest_handle(p2),
            })
        } else {
            None
        }
    }

    /// Every relation attached at handle `port` of `el`, outgoing first.
    pub fn at_port(&self, el: ElementId, port: usize) -> Vec<RelationId> {
        self.incident(el)
            .into_iter()
            .filter(|&rid| self.relation(rid).and_then(|r| self.port_on(r, el)) == Some(port))
            .collect()
    }

    /// Elements outside what the diagram's view is about — listed by `:lint`, never refused.
    pub fn out_of_view(&self) -> Vec<ElementId> {
        let v = self.metadata.view;
        self.elements.iter().filter(|e| !v.shows(e.kind)).map(|e| e.id).collect()
    }

    /// The elements drawn inside a composite — by position, not by a stored list. A grouping
    /// *is* the box, so what is in it is what is in the box: nothing to keep in sync, nothing
    /// that can go stale when something is dragged out.
    pub fn members(&self, group: ElementId) -> Vec<ElementId> {
        let Some(g) = self.element(group) else { return Vec::new() };
        if !g.kind.is_composite() {
            return Vec::new();
        }
        self.elements
            .iter()
            .filter(|e| e.id != group && g.contains(e.center()))
            // A composite inside a composite is a member; a composite *containing* this
            // one is not, even though its centre may well lie inside.
            .filter(|e| !(e.kind.is_composite() && e.contains(g.center()) && e.w * e.h >= g.w * g.h))
            .map(|e| e.id)
            .collect()
    }

    /// What every shape on this diagram says of the boxes it is drawn in, and of the boxes it
    /// is drawn across — judged, nearest box first. The one place position is read as a
    /// statement: `:lint`, the header's count, the trace and `--check` all read this.
    ///
    /// It is a stricter reading than [`Document::members`], and deliberately a second one.
    /// `members` answers "what moves with this box" and takes a shape by its centre, so that
    /// one hanging over the edge still comes along. That is too generous for a claim about
    /// the model: a region whose centre falls inside a core network would be *in* it. Here a
    /// shape is in a box only when all of it is, and a box lying partly over another *spans*
    /// it, in the pairs `ontology::spans` names and no others. A shape that is not a box and
    /// hangs over an edge says nothing.
    ///
    /// Nothing is kept: drag the shape out and the statement is gone. Plain shapes and notes
    /// say nothing wherever they are, and so does a shape of another layer — on a frame a box
    /// is drawn around whatever is being shown.
    ///
    /// A shape in a subnet in a network is on the subnet; that it is on the network follows,
    /// and is not said a second time. So of the boxes of one kind that a shape is inside,
    /// only the innermost is reported.
    pub fn held(&self) -> Vec<Held> {
        let within = |e: &Element, b: &Element| e.inside(b);
        let overlap = |e: &Element, b: &Element| e.x < b.right() && b.x < e.right() && e.y < b.bottom() && b.y < e.bottom();
        let speaks = |e: &Element| !e.kind.is_sketch();
        let mut boxes: Vec<&Element> = self.elements.iter().filter(|b| b.kind.is_composite() && speaks(b)).collect();
        boxes.sort_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
        let mut out = Vec::new();
        for e in self.elements_in_order().into_iter().filter(|e| speaks(e)) {
            let around: Vec<&&Element> = boxes.iter().filter(|b| b.id != e.id && b.kind.layer() == e.kind.layer() && within(e, b)).collect();
            for b in &around {
                let said_nearer = around.iter().any(|n| n.id != b.id && n.kind == b.kind && within(n, b));
                // And of the boxes a thing speaks only to the nearest of (`holds_nearest`:
                // a policy and who owns), only that one — whatever its kind.
                let set_nearer = ontology::holds_nearest(b.kind, e.kind) && around.iter().any(|n| n.id != b.id && ontology::holds_nearest(n.kind, e.kind) && within(n, b));
                if !said_nearer && !set_nearer {
                    out.push(Held { thing: e.id, boundary: b.id, says: ontology::holds(b.kind, e.kind), spans: false });
                }
            }
            if !e.kind.is_composite() {
                continue;
            }
            for b in boxes.iter().filter(|b| b.id != e.id && overlap(e, b) && !within(e, b) && !within(b, e)) {
                if let Some(verb) = ontology::spans(e.kind, b.kind) {
                    out.push(Held { thing: e.id, boundary: b.id, says: Ok(verb), spans: true });
                }
            }
        }
        out
    }

    /// The box each shape is drawn directly in: of the boxes [`Document::held`] says it is
    /// in, and may be, the smallest — a network in a datacenter in a location is directly in
    /// the datacenter. `(thing, box)`, a shape in no box left out.
    ///
    /// This is `held` read for another purpose, not a second judgement: the workbench's
    /// registry keeps a nesting as an edge so that `e` can draw it again somewhere else, and
    /// one step at a time is what can be drawn again — the datacenter is put around the
    /// network, and the location around the datacenter when that is asked for in its turn.
    /// A box lying across another is not here: nothing is inside anything.
    pub fn nested(&self) -> Vec<(ElementId, ElementId)> {
        let area = |id: ElementId| self.element(id).map_or(f64::MAX, |e| e.w * e.h);
        let mut nearest: Vec<(ElementId, ElementId)> = Vec::new();
        for h in self.held().into_iter().filter(|h| !h.spans && h.says.is_ok()) {
            match nearest.iter_mut().find(|(thing, _)| *thing == h.thing) {
                Some((_, boundary)) if area(h.boundary) < area(*boundary) => *boundary = h.boundary,
                Some(_) => {}
                None => nearest.push((h.thing, h.boundary)),
            }
        }
        nearest
    }

    // ─── layers and drawing order ──────────────────────────────────────────

    pub fn layer(&self, id: u32) -> Option<&LayerDef> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// Where a layer sits in the stack: 0 is the back.
    fn layer_index(&self, id: u32) -> usize {
        self.layers.iter().position(|l| l.id == id).unwrap_or(0)
    }

    /// Whether an element is drawn and can be stood on: its layer is visible.
    pub fn element_visible(&self, id: ElementId) -> bool {
        self.element(id).is_some_and(|e| self.layer(e.layer).is_none_or(|l| l.visible))
    }

    /// A relation shows when its own layer does and both its ends do.
    pub fn relation_visible(&self, id: RelationId) -> bool {
        self.relation(id).is_some_and(|r| {
            self.layer(r.layer).is_none_or(|l| l.visible) && self.element_visible(r.from) && self.element_visible(r.to)
        })
    }

    /// Whether an element may be changed: neither it nor its layer is locked.
    pub fn element_locked(&self, id: ElementId) -> bool {
        self.element(id).is_some_and(|e| e.locked || self.layer(e.layer).is_some_and(|l| l.locked))
    }

    pub fn relation_locked(&self, id: RelationId) -> bool {
        self.relation(id).is_some_and(|r| r.locked || self.layer(r.layer).is_some_and(|l| l.locked))
    }

    /// The elements in drawing order: back layer first, and within a layer in the order they
    /// sit in the document — which `raise` rearranges.
    pub fn elements_in_order(&self) -> Vec<&Element> {
        let mut v: Vec<&Element> = self.elements.iter().collect();
        v.sort_by_key(|e| self.layer_index(e.layer));
        v
    }

    /// What each grouping lays under what is in it, largest first: a wash of its layer's
    /// colour on the page, the page again inside a wash, turn about — so wherever one
    /// grouping holds another the two grounds differ, and how deep a thing is held is read
    /// off what it stands on without a border being counted. A fill of `none` lays nothing
    /// and is left out; a colour is that colour, and counts as a wash for what is inside.
    ///
    /// Which grouping is under which is by its centre, as it is drawn. `seen` says which
    /// groupings are drawn at all: one that is hidden lays nothing for the next to turn on.
    ///
    /// The one place the turn is decided — the clean picture and the screen both lay what
    /// this says, each in its own colours.
    pub fn grounds(&self, seen: impl Fn(&Element) -> bool) -> Vec<(&Element, Ground)> {
        let mut groupings: Vec<&Element> = self.elements.iter().filter(|e| e.kind.is_composite() && seen(e)).collect();
        groupings.sort_by(|a, b| (b.w * b.h).partial_cmp(&(a.w * a.h)).unwrap_or(std::cmp::Ordering::Equal));
        let mut out: Vec<(&Element, Ground)> = Vec::new();
        for g in groupings {
            let on_tint = out.iter().rev().find(|(o, _)| o.contains(g.center())).is_some_and(|(_, laid)| *laid != Ground::Page);
            let laid = match g.fill {
                Fill::None => continue,
                Fill::Auto if on_tint => Ground::Page,
                Fill::Auto => Ground::Tint,
                Fill::Colour(c) => Ground::Own(c),
            };
            out.push((g, laid));
        }
        out
    }

    pub fn relations_in_order(&self) -> Vec<&Relation> {
        let mut v: Vec<&Relation> = self.relations.iter().collect();
        v.sort_by_key(|r| self.layer_index(r.layer));
        v
    }

    /// Move an element in the drawing order, among the elements of its own layer.
    pub fn raise_element(&mut self, id: ElementId, how: Raise) {
        let Some(pos) = self.elements.iter().position(|e| e.id == id) else { return };
        let layer = self.elements[pos].layer;
        let same: Vec<usize> = self.elements.iter().enumerate().filter(|(_, e)| e.layer == layer).map(|(i, _)| i).collect();
        let e = self.elements.remove(pos);
        let at = match how {
            Raise::Front => *same.last().unwrap_or(&pos),
            Raise::Back => *same.first().unwrap_or(&pos),
            Raise::Forward => same.iter().find(|&&i| i > pos).copied().unwrap_or(pos),
            Raise::Backward => same.iter().rev().find(|&&i| i < pos).copied().unwrap_or(pos),
        };
        self.elements.insert(at.min(self.elements.len()), e);
    }

    pub fn raise_relation(&mut self, id: RelationId, how: Raise) {
        let Some(pos) = self.relations.iter().position(|r| r.id == id) else { return };
        let layer = self.relations[pos].layer;
        let same: Vec<usize> = self.relations.iter().enumerate().filter(|(_, r)| r.layer == layer).map(|(i, _)| i).collect();
        let r = self.relations.remove(pos);
        let at = match how {
            Raise::Front => *same.last().unwrap_or(&pos),
            Raise::Back => *same.first().unwrap_or(&pos),
            Raise::Forward => same.iter().find(|&&i| i > pos).copied().unwrap_or(pos),
            Raise::Backward => same.iter().rev().find(|&&i| i < pos).copied().unwrap_or(pos),
        };
        self.relations.insert(at.min(self.relations.len()), r);
    }

    /// A new layer on top of the stack, named, and made current.
    pub fn add_layer(&mut self, name: &str) -> u32 {
        let id = self.layers.iter().map(|l| l.id + 1).max().unwrap_or(1);
        self.layers.push(LayerDef { id, name: name.to_string(), visible: true, locked: false });
        self.metadata.layer = id;
        id
    }

    /// Remove a layer; what was on it goes to the layer beneath (or above, for the bottom
    /// one). The last layer cannot go.
    pub fn remove_layer(&mut self, id: u32) -> Result<(), &'static str> {
        if self.layers.len() == 1 {
            return Err("the only layer — a diagram needs one");
        }
        let Some(i) = self.layers.iter().position(|l| l.id == id) else { return Err("no such layer") };
        let onto = if i > 0 { self.layers[i - 1].id } else { self.layers[1].id };
        for e in &mut self.elements {
            if e.layer == id {
                e.layer = onto;
            }
        }
        for r in &mut self.relations {
            if r.layer == id {
                r.layer = onto;
            }
        }
        self.layers.remove(i);
        if self.metadata.layer == id {
            self.metadata.layer = onto;
        }
        Ok(())
    }

    /// Move a layer one step up (`+1`) or down (`-1`) the stack.
    pub fn shift_layer(&mut self, id: u32, by: isize) {
        let Some(i) = self.layers.iter().position(|l| l.id == id) else { return };
        let j = i as isize + by;
        if j >= 0 && (j as usize) < self.layers.len() {
            self.layers.swap(i, j as usize);
        }
    }

    /// Change where shapes stand in the drawing order: `elements` is that order, the first
    /// drawn first and so furthest back, and a click takes the one drawn last. All the way
    /// is to the front or the back of everything; a step is past the next shape on the same
    /// drawing layer — the one a step could show a difference with — and the shapes moved
    /// keep their order among themselves. Whether anything moved.
    pub fn reorder(&mut self, ids: &[ElementId], to: Order) -> bool {
        let before: Vec<ElementId> = self.elements.iter().map(|e| e.id).collect();
        match to {
            Order::Front | Order::Back => {
                let (moved, rest): (Vec<Element>, Vec<Element>) = std::mem::take(&mut self.elements).into_iter().partition(|e| ids.contains(&e.id));
                self.elements = match to {
                    Order::Front => rest.into_iter().chain(moved).collect(),
                    _ => moved.into_iter().chain(rest).collect(),
                };
            }
            Order::Forward | Order::Backward => {
                // Each from the far side first, so that two picked together do not step
                // over one another.
                let n = self.elements.len();
                let walk: Vec<usize> = if to == Order::Forward { (0..n).rev().collect() } else { (0..n).collect() };
                for i in walk {
                    if !ids.contains(&self.elements[i].id) {
                        continue;
                    }
                    let layer = self.elements[i].layer;
                    let next = |j: &usize| self.elements[*j].layer == layer;
                    let to_j = if to == Order::Forward { (i + 1..n).find(next) } else { (0..i).rev().find(next) };
                    if let Some(j) = to_j.filter(|j| !ids.contains(&self.elements[*j].id)) {
                        let e = self.elements.remove(i);
                        self.elements.insert(j, e);
                    }
                }
            }
        }
        before != self.elements.iter().map(|e| e.id).collect::<Vec<_>>()
    }

    /// How many things sit on a layer.
    pub fn layer_count(&self, id: u32) -> (usize, usize) {
        (self.elements.iter().filter(|e| e.layer == id).count(), self.relations.iter().filter(|r| r.layer == id).count())
    }

    /// The bounding box of everything, or `None` when empty.
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut it = self.elements.iter();
        let first = it.next()?;
        let mut b = (first.x, first.y, first.right(), first.bottom());
        for e in it {
            b.0 = b.0.min(e.x);
            b.1 = b.1.min(e.y);
            b.2 = b.2.max(e.right());
            b.3 = b.3.max(e.bottom());
        }
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::ShapeKind::*;
    use super::Document;

    #[test]
    fn document_round_trips_through_json() {
        let mut doc = Document::default();
        let a = doc.add(Service, "CRM", 1.0, 2.0);
        let d = doc.add(ExternalSystem, "billing", 20.0, 2.0);
        doc.connect(RelationKind::Request, a, d).unwrap();
        doc.metadata.view = View::Application;

        let json = serde_json::to_string(&doc).expect("serialize");
        let restored: Document = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored, doc);
        assert!(json.contains("\"external_system\""), "kinds are written by name: {json}");
    }

    #[test]
    fn a_default_text_style_stays_out_of_the_file_and_a_set_one_round_trips() {
        let mut doc = Document::default();
        let a = doc.add(Task, "Approve", 0.0, 0.0);
        let json = serde_json::to_string(&doc).unwrap();
        assert!(!json.contains("\"text\""), "nothing to say, nothing written: {json}");
        let e = doc.element_mut(a).unwrap();
        e.text.align = Align::Left;
        e.text.font = Some("Menlo".into());
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"align\":\"left\"") && json.contains("\"font\":\"Menlo\""), "{json}");
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn a_partial_file_still_loads_via_serde_default() {
        let old = r#"{ "version": 2, "elements": [
            { "id": 0, "kind": "node", "x": 0.0, "y": 0.0, "w": 4.0, "h": 4.0 } ] }"#;
        let doc: Document = serde_json::from_str(old).expect("deserialize");
        assert_eq!(doc.elements[0].label, "");
        assert_eq!(doc.metadata.view, View::Data);
    }

    #[test]
    fn removing_an_element_removes_the_relations_that_touched_it() {
        let mut doc = Document::default();
        let a = doc.add(Task, "", 0.0, 0.0);
        let b = doc.add(Task, "", 10.0, 0.0);
        doc.connect(RelationKind::Sequence, a, b).unwrap();
        doc.remove_element(a);
        assert_eq!(doc.elements.len(), 1);
        assert!(doc.relations.is_empty(), "no line to nowhere survives");
    }

    #[test]
    fn a_relation_to_itself_is_refused() {
        let mut doc = Document::default();
        let a = doc.add(Task, "", 0.0, 0.0);
        assert!(doc.connect(RelationKind::Sequence, a, a).is_err());
    }

    #[test]
    fn lint_names_the_relation_the_rules_refuse_and_why() {
        let mut doc = Document::default();
        let p = doc.add(Task, "", 0.0, 0.0);
        let n = doc.add(Node, "", 30.0, 0.0);
        let bad = doc.connect(RelationKind::Sequence, p, n).unwrap();
        let ok = doc.connect(RelationKind::Link, p, n).unwrap();
        let problems = doc.lint();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].relation, bad);
        assert!(!problems.iter().any(|p| p.relation == ok));
        assert!(problems[0].why.contains("layers do not connect"), "{}", problems[0].why);
    }

    #[test]
    fn the_page_stays_out_of_the_file_until_set_and_a_paper_has_a_size_in_cells() {
        let mut doc = Document::default();
        doc.add(Node, "a", 0.0, 0.0);
        assert!(!serde_json::to_string(&doc).unwrap().contains("\"page\""));
        doc.metadata.page.paper = Paper::A4;
        doc.metadata.page.landscape = true;
        doc.metadata.page.grid_color = Colour::parse("#e6e6e6");
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"paper\":\"a4\"") && json.contains("\"grid_color\":\"#e6e6e6\""), "{json}");
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), doc);
        assert_eq!(Paper::A4.cells(false), (83.0, 58.0));
        assert_eq!(Paper::A4.cells(true), (58.0, 83.0));
        assert_eq!(Paper::Custom(42, 150).cells(true), (150.0, 42.0), "custom is stored in cells, portrait");
        assert_eq!(Paper::parse("16:9"), Some(Paper::Wide16x9));
        assert_eq!(Paper::parse("120x40"), Some(Paper::Custom(120, 40)));
        assert_eq!(Paper::parse("us-l"), None, "letter or legal: ambiguous");
        assert_eq!(Paper::parse("us-le"), None);
        assert_eq!(Paper::parse("us-lett"), Some(Paper::UsLetter));
    }

    #[test]
    fn a_shape_s_look_stays_out_of_the_file_until_set_and_reads_back_as_strings() {
        let mut doc = Document::default();
        let id = doc.add(Node, "a", 0.0, 0.0);
        let json = serde_json::to_string(&doc).unwrap();
        assert!(!json.contains("fill") && !json.contains("outline") && !json.contains("opacity") && !json.contains("\"line\""), "{json}");
        let e = doc.element_mut(id).unwrap();
        e.fill = Fill::Colour(Colour::Hex([1, 2, 3]));
        e.outline = false;
        e.line = LineStyle::Dashed;
        e.opacity = 50;
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"fill\":\"#010203\"") && json.contains("\"outline\":false") && json.contains("\"line\":\"dashed\"") && json.contains("\"opacity\":50"), "{json}");
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), doc);
        assert_eq!(Fill::parse("none"), Some(Fill::None));
        assert_eq!(Fill::parse("Auto"), Some(Fill::Auto));
        assert_eq!(Fill::parse("red"), Some(Fill::Colour(Colour::Named(crate::ontology::Paint::Red))));
    }

    #[test]
    fn layers_stay_out_of_a_file_until_a_second_one_exists() {
        let mut doc = Document::default();
        doc.add(Node, "a", 0.0, 0.0);
        let json = serde_json::to_string(&doc).unwrap();
        assert!(!json.contains("\"layers\"") && !json.contains("\"layer\""), "{json}");
        let top = doc.add_layer("annotations");
        let b = doc.add(Text, "note", 0.0, 10.0);
        assert_eq!(doc.element(b).unwrap().layer, top, "new shapes go on the current layer");
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("annotations"));
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn raising_reorders_within_a_layer_only_and_hidden_layers_hide_their_relations() {
        let mut doc = Document::default();
        let a = doc.add(Box, "a", 0.0, 0.0);
        let b = doc.add(Box, "b", 0.0, 0.0);
        let c = doc.add(Box, "c", 0.0, 0.0);
        doc.raise_element(a, Raise::Front);
        let order: Vec<ElementId> = doc.elements_in_order().iter().map(|e| e.id).collect();
        assert_eq!(order, vec![b, c, a]);
        doc.raise_element(a, Raise::Backward);
        let order: Vec<ElementId> = doc.elements_in_order().iter().map(|e| e.id).collect();
        assert_eq!(order, vec![b, a, c]);
        doc.raise_element(c, Raise::Back);
        let order: Vec<ElementId> = doc.elements_in_order().iter().map(|e| e.id).collect();
        assert_eq!(order, vec![c, b, a]);
        // A second layer sits above the first whatever the document order says.
        let top = doc.add_layer("top");
        let d = doc.add(Box, "d", 0.0, 0.0);
        doc.raise_element(d, Raise::Back);
        let order: Vec<ElementId> = doc.elements_in_order().iter().map(|e| e.id).collect();
        assert_eq!(order.last(), Some(&d), "back of the top layer is still above the bottom layer");
        let r = doc.connect(RelationKind::Link, a, d).unwrap();
        assert!(doc.relation_visible(r));
        doc.layers.iter_mut().find(|l| l.id == top).unwrap().visible = false;
        assert!(!doc.element_visible(d) && doc.element_visible(a));
        assert!(!doc.relation_visible(r), "a relation to a hidden shape is hidden");
        // Removing the top layer drops its things onto the one beneath.
        doc.remove_layer(top).unwrap();
        assert_eq!(doc.element(d).unwrap().layer, 0);
        assert!(doc.remove_layer(0).is_err(), "the last layer stays");
    }

    #[test]
    fn a_grouping_holds_what_is_drawn_inside_it_by_position() {
        let mut doc = Document::default();
        let g = doc.add(Grouping, "crm", 0.0, 0.0);
        let inside = doc.add(Service, "", 2.0, 2.0);
        let outside = doc.add(Service, "", 100.0, 2.0);
        assert_eq!(doc.members(g), vec![inside]);
        doc.element_mut(outside).unwrap().x = 4.0;
        assert_eq!(doc.members(g).len(), 2, "moving in is joining");
        assert!(doc.members(inside).is_empty(), "only a composite has members");
    }

    /// A gateway with three networks above it, each linked to it along one rail: down from
    /// the gateway's top, along, and up into the network — and a fourth line that crosses
    /// the rail on its way somewhere else.
    fn rail() -> (Document, [RelationId; 4]) {
        let mut doc = Document::on(View::Infrastructure);
        let gw = doc.add(ShapeKind::Gateway, "gw", 100.0, 20.0);
        let nets: Vec<ElementId> = [10.0, 40.0, 70.0].into_iter().map(|x| doc.add(ShapeKind::Node, "n", x, 0.0)).collect();
        let mut lines = Vec::new();
        for (n, x) in nets.iter().zip([18.0, 48.0, 78.0]) {
            let id = doc.connect(RelationKind::NetworkLink, gw, *n).unwrap();
            let r = doc.relation_mut(id).unwrap();
            r.bends = vec![(108.0, 12.0), (x, 12.0)];
            r.facts.insert("medium".into(), "service insertion".into());
            lines.push(id);
        }
        let (above, below) = (doc.add(ShapeKind::Node, "above", 55.0, 0.0), doc.add(ShapeKind::Node, "below", 55.0, 30.0));
        let across = doc.connect(RelationKind::NetworkLink, above, below).unwrap();
        doc.relation_mut(across).unwrap().bends = vec![(63.0, 15.0)];
        (doc, [lines[0], lines[1], lines[2], across])
    }

    #[test]
    fn lines_that_run_together_into_one_shape_are_dotted_where_one_turns_off_and_a_crossing_is_not() {
        let (doc, _) = rail();
        let mut dots = doc.junctions();
        dots.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Where the second and the third line leave the rail. Not where the first turns —
        // that is its own corner — not at the gateway, where all three end, not at the
        // corner all three turn together, and not where the fourth line crosses.
        assert_eq!(dots, vec![(48.0, 12.0), (78.0, 12.0)]);
        // Two lines of one kind with no shape in common do not join, wherever they lie.
        let mut apart = Document::on(View::Infrastructure);
        let ids: Vec<ElementId> = [(0.0, 0.0), (60.0, 0.0), (0.0, 20.0), (60.0, 20.0)].into_iter().map(|(x, y)| apart.add(ShapeKind::Node, "n", x, y)).collect();
        for (a, b, x) in [(ids[0], ids[1], 20.0), (ids[2], ids[3], 40.0)] {
            let id = apart.connect(RelationKind::NetworkLink, a, b).unwrap();
            apart.relation_mut(id).unwrap().bends = vec![(x, 12.0), (x + 20.0, 12.0)];
        }
        assert!(apart.junctions().is_empty(), "{:?}", apart.junctions());
    }

    #[test]
    fn a_label_slides_along_its_own_line_off_other_lines_and_labels_and_one_placed_by_hand_stays() {
        let (mut doc, [first, second, third, across]) = rail();
        let spots = doc.label_spots();
        let at = |doc: &Document, spots: &LabelSpots, id: RelationId| doc.label_point_in(spots, doc.relation(id).unwrap(), super::Node::Centre).unwrap();
        // No two of the three labels in one place, though half way along each is on the rail.
        let places = [at(&doc, &spots, first), at(&doc, &spots, second), at(&doc, &spots, third)];
        for (i, p) in places.iter().enumerate() {
            for q in &places[i + 1..] {
                assert!((p.0 - q.0).abs() > 17.0 || (p.1 - q.1).abs() > 1.0, "two labels on one another: {places:?}");
            }
            assert!(doc.junctions().iter().all(|j| (j.0 - p.0).abs() > 8.0 || (j.1 - p.1).abs() > 1.0), "a label over a junction: {p:?}");
        }
        // The first line is the only one on the far stretch of the rail: its label is there.
        assert!(places[0].0 < 48.0 && places[0].1 == 12.0, "{places:?}");
        // A line with nothing in its way is labelled half way, as it always was.
        let mut alone = Document::on(View::Infrastructure);
        let (a, b) = (alone.add(ShapeKind::Node, "a", 0.0, 0.0), alone.add(ShapeKind::Node, "b", 60.0, 0.0));
        let id = alone.connect(RelationKind::NetworkLink, a, b).unwrap();
        alone.relation_mut(id).unwrap().facts.insert("medium".into(), "fibre".into());
        assert_eq!(alone.label_spots(), LabelSpots::default());
        // Placed by hand, a label is where it was put, whatever is under it.
        doc.relation_mut(second).unwrap().label_at = Some(50);
        let spots = doc.label_spots();
        assert_eq!(spots.at(doc.relation(second).unwrap()), 0.5);
        let _ = across;
    }

    /// An account holding two regions, a core network lying across both, a VPC in one region
    /// and a segment in the core network below them — a landing zone, as small as it gets.
    fn landing_zone() -> (Document, [ElementId; 6]) {
        let mut doc = Document::on(View::Infrastructure);
        let mut place = |kind, label: &str, x, y, w, h| {
            let id = doc.add(kind, label, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
            id
        };
        let account = place(ShapeKind::Account, "account", 0.0, 0.0, 100.0, 40.0);
        let ohio = place(ShapeKind::Location, "ohio", 4.0, 2.0, 40.0, 20.0);
        let oregon = place(ShapeKind::Location, "oregon", 50.0, 2.0, 40.0, 20.0);
        let core = place(ShapeKind::Network, "core", 2.0, 10.0, 94.0, 26.0);
        let vpc = place(ShapeKind::Network, "vpc", 6.0, 4.0, 12.0, 5.0);
        let segment = place(ShapeKind::Network, "segment", 6.0, 26.0, 12.0, 5.0);
        (doc, [account, ohio, oregon, core, vpc, segment])
    }

    #[test]
    fn a_shape_is_in_a_box_when_all_of_it_is_and_a_box_across_another_spans_it() {
        let (doc, [account, ohio, oregon, core, vpc, segment]) = landing_zone();
        let held = doc.held();
        let said = |thing, boundary| held.iter().find(|h| h.thing == thing && h.boundary == boundary).map(|h| (h.says, h.spans));
        assert_eq!(said(vpc, ohio), Some((Ok("is located in"), false)));
        assert_eq!(said(vpc, account), Some((Ok("is provisioned in"), false)));
        assert_eq!(said(ohio, account), Some((Ok("is used by"), false)));
        assert_eq!(said(core, account), Some((Ok("is provisioned in"), false)));
        // The core network lies across both regions: it spans them, and is in neither — and
        // a region is not in it, though its centre is. `members` would have said it was.
        assert_eq!(said(core, ohio), Some((Ok("spans"), true)));
        assert_eq!(said(core, oregon), Some((Ok("spans"), true)));
        assert_eq!(said(ohio, core), None);
        assert!(doc.members(core).contains(&ohio), "the box still moves what its centre takes in");
        // A part does not span what its whole does.
        assert_eq!(said(segment, core), Some((Ok("is part of"), false)));
        assert_eq!(said(segment, ohio), None);
        assert_eq!(said(vpc, core), None, "the VPC is above the core network, not in it");
        assert!(held.iter().all(|h| h.says.is_ok()));
    }

    #[test]
    fn position_says_nothing_kept_so_dragging_out_unsays_it_and_a_refusal_is_listed_not_prevented() {
        let (mut doc, [account, ohio, _, core, vpc, _]) = landing_zone();
        let before = serde_json::to_string(&doc).unwrap();
        doc.held();
        assert_eq!(serde_json::to_string(&doc).unwrap(), before, "asking writes nothing");
        // Out of the region, still in the account.
        doc.element_mut(vpc).unwrap().y = 38.0 - 5.0;
        doc.element_mut(vpc).unwrap().x = 80.0;
        let held = doc.held();
        assert!(!held.iter().any(|h| h.thing == vpc && h.boundary == ohio));
        assert!(held.iter().any(|h| h.thing == vpc && h.boundary == account && h.says == Ok("is provisioned in")));
        // An account drawn inside a region is kept where it is, and marked.
        let inner = doc.add(ShapeKind::Account, "inner", 30.0, 4.0);
        let e = doc.element_mut(inner).unwrap();
        (e.w, e.h) = (10.0, 5.0);
        let bad: Vec<_> = doc.held().into_iter().filter(|h| h.says.is_err()).collect();
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert_eq!((bad[0].thing, bad[0].boundary), (inner, ohio));
        let _ = core;
    }

    #[test]
    fn of_boxes_of_one_kind_only_the_innermost_is_said_and_a_note_says_nothing() {
        let mut doc = Document::on(View::Infrastructure);
        let mut place = |kind, label: &str, x, y, w, h| {
            let id = doc.add(kind, label, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
            id
        };
        let vpc = place(ShapeKind::Network, "vpc", 0.0, 0.0, 60.0, 30.0);
        let subnet = place(ShapeKind::Network, "subnet", 2.0, 2.0, 40.0, 20.0);
        let node = place(ShapeKind::Node, "web", 4.0, 4.0, 16.0, 5.0);
        let note = place(ShapeKind::Note, "todo", 22.0, 4.0, 16.0, 6.0);
        let held = doc.held();
        assert!(held.iter().any(|h| h.thing == node && h.boundary == subnet && h.says == Ok("is on")));
        assert!(!held.iter().any(|h| h.thing == node && h.boundary == vpc), "that follows from the subnet being part of it");
        assert!(held.iter().any(|h| h.thing == subnet && h.boundary == vpc && h.says == Ok("is part of")));
        assert!(!held.iter().any(|h| h.thing == note), "a note is not part of the model");
    }

    #[test]
    fn an_end_is_held_at_a_handle_or_at_any_place_on_the_outline_and_an_older_file_still_opens() {
        let mut doc = Document::default();
        let a = doc.add(ShapeKind::Service, "a", 10.0, 10.0);
        let b = doc.add(ShapeKind::Service, "b", 60.0, 10.0);
        let r = doc.connect(RelationKind::Request, a, b).unwrap();
        let e = doc.element(a).unwrap().clone();
        // A handle is written as its number, as it always was; a place as a pair.
        doc.relation_mut(r).unwrap().from_port = Some(Port::Handle(3));
        doc.relation_mut(r).unwrap().to_port = Some(Port::At(0.25, 1.0));
        let json = serde_json::to_value(doc.relation(r).unwrap()).unwrap();
        assert_eq!((json["from_port"].clone(), json["to_port"].clone()), (serde_json::json!(3), serde_json::json!([0.25, 1.0])));
        let back: Relation = serde_json::from_value(json).unwrap();
        assert_eq!(&back, doc.relation(r).unwrap());
        // A place is a share of the box: it moves with the shape and keeps its share of a
        // side that is resized.
        assert_eq!(e.port_point(Port::At(0.25, 1.0)), (e.x + e.w / 4.0, e.bottom()));
        assert_eq!(e.port_at((e.x + e.w / 4.0, e.bottom())), Port::At(0.25, 1.0));
        // Between handles, the handle it is nearest is the one it shows on.
        let near_left = doc.port_on(doc.relation(r).unwrap(), b);
        assert_eq!(near_left, Some(doc.element(b).unwrap().nearest_handle(doc.end_points(doc.relation(r).unwrap()).unwrap().1)));
    }

    #[test]
    fn a_relation_leaves_from_its_port_when_it_has_one_and_the_facing_edge_when_not() {
        let mut doc = Document::default();
        let a = doc.add(Box, "", 0.0, 0.0);
        let b = doc.add(Box, "", 40.0, 0.0);
        let r = doc.connect(RelationKind::Link, a, b).unwrap();
        let rel = doc.relation(r).unwrap().clone();
        let (p1, _) = doc.end_points(&rel).unwrap();
        assert_eq!(p1, (16.0, 2.5), "unanchored: the right edge, facing b");
        assert_eq!(doc.port_on(&rel, a), Some(3), "…which is the right handle");
        assert_eq!(doc.at_port(a, 3), vec![r]);
        doc.relation_mut(r).unwrap().from_port = Some(Port::Handle(1));
        let rel = doc.relation(r).unwrap().clone();
        assert_eq!(doc.end_points(&rel).unwrap().0, (8.0, 0.0), "anchored: the top handle");
        assert_eq!(doc.at_port(a, 3), Vec::<RelationId>::new());
        assert_eq!(doc.at_port(a, 1), vec![r]);
    }

    #[test]
    fn incident_lists_outgoing_before_incoming_in_a_stable_order() {
        let mut doc = Document::default();
        let a = doc.add(Task, "", 0.0, 0.0);
        let r = doc.add(Decision, "", 20.0, 0.0);
        let l = doc.add(Event, "", 0.0, 20.0);
        let inc = doc.connect(RelationKind::Trigger, l, a).unwrap();
        let out = doc.connect(RelationKind::Sequence, a, r).unwrap();
        assert_eq!(doc.incident(a), vec![out, inc]);
        assert_eq!(doc.other_end(inc, a), Some(l));
    }

    /// Two nodes level with each other, eighty cells apart, and a routes line between them.
    fn two_apart() -> (Document, ElementId, ElementId, RelationId) {
        let mut doc = Document::on(View::Infrastructure);
        let (a, b) = (doc.add(Node, "a", 0.0, 10.0), doc.add(Node, "b", 80.0, 10.0));
        let r = doc.connect(RelationKind::Routes, a, b).unwrap();
        (doc, a, b, r)
    }

    fn square(pts: &[(f64, f64)]) -> bool {
        pts.windows(2).all(|s| s[0].0 == s[1].0 || s[0].1 == s[1].1)
    }

    #[test]
    fn a_line_is_right_angled_and_goes_round_a_shape_between_its_ends() {
        let (mut doc, _, _, r) = two_apart();
        let clear = doc.route(doc.relation(r).unwrap()).unwrap();
        assert!(square(&clear), "right-angled with nothing asked: {clear:?}");
        let c = doc.add(Database, "in the way", 40.0, 10.0);
        let e = doc.element(c).unwrap();
        let wall = (e.x, e.y, e.w, e.h);
        assert!(crate::shapes::crosses(&clear, &[wall]), "the line as it was goes through it");
        let led = doc.route(doc.relation(r).unwrap()).unwrap();
        assert!(!crate::shapes::crosses(&led, &[wall]), "{led:?}");
        assert!(square(&led), "{led:?}");
        assert_eq!((led[0], led[led.len() - 1]), (clear[0], clear[clear.len() - 1]), "its ends have not moved");
        // Out of the way again, the line is as it was.
        doc.element_mut(c).unwrap().y = 60.0;
        assert_eq!(doc.route(doc.relation(r).unwrap()).unwrap(), clear);
    }

    #[test]
    fn a_line_crosses_a_box_with_boxes_in_it_and_goes_round_its_name() {
        let (mut doc, _, _, r) = two_apart();
        let clear = doc.route(doc.relation(r).unwrap()).unwrap();
        let level = clear[0].1;
        // A network across the line's way with a subnet in it, both clear of the line's
        // level and the name well above it: crossed, edge and all.
        let n = doc.add(Network, "core network", 30.0, level - 14.0);
        (doc.element_mut(n).unwrap().w, doc.element_mut(n).unwrap().h) = (30.0, 40.0);
        let sub = doc.add(Network, "subnet", 34.0, level + 8.0);
        (doc.element_mut(sub).unwrap().w, doc.element_mut(sub).unwrap().h) = (20.0, 8.0);
        assert_eq!(doc.route(doc.relation(r).unwrap()).unwrap(), clear, "a box round boxes is not in a line's way");
        // The same network with its name on the line's level: the line goes round the words.
        doc.element_mut(n).unwrap().y = level - 1.0;
        let led = doc.route(doc.relation(r).unwrap()).unwrap();
        let e = doc.element(n).unwrap();
        let name = (e.x + 1.0, e.y, "core network".len() as f64 + 2.0, 2.0);
        assert!(crate::shapes::crosses(&clear, &[name]) && !crate::shapes::crosses(&led, &[name]), "{led:?}");
        assert!(square(&led));
    }

    #[test]
    fn a_line_goes_round_a_box_with_no_box_in_it_and_through_it_where_there_is_no_way_round() {
        let (mut doc, _, b, r) = two_apart();
        let clear = doc.route(doc.relation(r).unwrap()).unwrap();
        let level = clear[0].1;
        // A subnet the line has nothing to do with, a node in it, across the line's way.
        let sub = doc.add(Network, "subnet", 30.0, level - 10.0);
        (doc.element_mut(sub).unwrap().w, doc.element_mut(sub).unwrap().h) = (30.0, 20.0);
        let wall = { let e = doc.element(sub).unwrap(); (e.x, e.y, e.w, e.h) };
        let led = doc.route(doc.relation(r).unwrap()).unwrap();
        assert!(crate::shapes::crosses(&clear, &[wall]) && !crate::shapes::crosses(&led, &[wall]), "round the whole of it: {led:?}");
        assert!(square(&led));
        // A box of the same kind drawn round the far end is the line's way in, not in its way.
        let (x, y, w, h) = { let e = doc.element(b).unwrap(); (e.x, e.y, e.w, e.h) };
        let own = doc.add(Network, "its own", x - 4.0, y - 4.0);
        (doc.element_mut(own).unwrap().w, doc.element_mut(own).unwrap().h) = (w + 8.0, h + 8.0);
        let into = doc.route(doc.relation(r).unwrap()).unwrap();
        assert_eq!(into[into.len() - 1], clear[clear.len() - 1], "it still arrives: {into:?}");
        assert!(!crate::shapes::crosses(&into, &[wall]));
        // A ring of boxes shut round the far end's box leaves no way but through one.
        for (dx, dy, bw, bh) in [(-12.0, -12.0, w + 24.0, 4.0), (-12.0, h + 8.0, w + 24.0, 4.0), (-12.0, -12.0, 4.0, h + 24.0), (w + 8.0, -12.0, 4.0, h + 24.0)] {
            let ring = doc.add(Network, "", x + dx, y + dy);
            (doc.element_mut(ring).unwrap().w, doc.element_mut(ring).unwrap().h) = (bw, bh);
        }
        let through = doc.route(doc.relation(r).unwrap()).unwrap();
        assert!(square(&through) && through[through.len() - 1] == clear[clear.len() - 1], "drawn through, never left out: {through:?}");
    }

    #[test]
    fn a_line_told_to_be_straight_and_a_line_with_bends_go_where_they_are_put() {
        let (mut doc, _, _, r) = two_apart();
        let c = doc.add(Database, "in the way", 40.0, 10.0);
        let wall = { let e = doc.element(c).unwrap(); (e.x, e.y, e.w, e.h) };
        let mut look = doc.relation(r).unwrap().notation();
        look.route = ontology::Route::Straight;
        doc.relation_mut(r).unwrap().style = Some(look);
        let straight = doc.route(doc.relation(r).unwrap()).unwrap();
        assert!(straight.len() == 2 && crate::shapes::crosses(&straight, &[wall]), "end to end, through it: {straight:?}");
        doc.relation_mut(r).unwrap().style = None;
        let mid = (wall.0 + wall.2 / 2.0, wall.1 + wall.3 / 2.0);
        doc.relation_mut(r).unwrap().bends = vec![mid];
        assert!(doc.route(doc.relation(r).unwrap()).unwrap().contains(&mid), "a bend is where the line was led by hand");
    }

    #[test]
    fn a_line_between_a_shape_and_one_drawn_inside_a_box_is_not_turned_back_by_the_box() {
        // A gateway in a subnet in a network, and a node outside all of it: the line goes in
        // through both edges, as it has to.
        let mut doc = Document::on(View::Infrastructure);
        let (out, g) = (doc.add(Node, "out", 0.0, 20.0), doc.add(Gateway, "in", 90.0, 20.0));
        for (name, grow) in [("subnet", 6.0), ("vnet", 14.0)] {
            let (x, y, w, h) = { let e = doc.element(g).unwrap(); (e.x, e.y, e.w, e.h) };
            let b = doc.add(Network, name, x - grow, y - grow);
            (doc.element_mut(b).unwrap().w, doc.element_mut(b).unwrap().h) = (w + grow * 2.0, h + grow * 2.0);
        }
        let r = doc.connect(RelationKind::Routes, out, g).unwrap();
        let route = doc.route(doc.relation(r).unwrap()).unwrap();
        assert!(square(&route) && route.len() <= 4, "straight in, no way round looked for: {route:?}");
    }

    #[test]
    fn a_box_s_tag_says_what_its_provider_calls_it_on_the_screen_and_on_paper() {
        let mut doc = Document::on(View::Infrastructure);
        let a = doc.add(Account, "connectivity", 0.0, 0.0);
        assert_eq!((doc.element(a).unwrap().tag_word(), doc.kind_tag(doc.element(a).unwrap())), ("account", "account".to_string()));
        doc.element_mut(a).unwrap().facts.insert("type".into(), "subscription".into());
        assert_eq!((doc.element(a).unwrap().tag_word(), doc.kind_tag(doc.element(a).unwrap())), ("subscription", "subscription".to_string()));
        // Each of the four boxes that say whose a thing is has the fact, and writes it there.
        for k in [Account, Organization, Workspace, Project] {
            assert!(k.facts().iter().any(|f| f.key == "type" && f.on_line), "{}", k.name());
        }
    }
}
