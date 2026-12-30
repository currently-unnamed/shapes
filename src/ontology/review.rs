//! What a review is held to: its fields, what a finding weighs, what each decision asks
//! of the findings, the steps of a first draft, and the rules — declared once, here.
//!
//! A review is the tab's (`model::Review`) and is written by a reviewer in `:review`, or
//! as a first draft by whoever is handed the spec: a model given `--ontology` and the
//! diagram. The second is why this is in the ontology. A draft written from a
//! description of the file's fields alone would be sentences nothing can check; so a
//! finding carries a weight, the shapes it is about and the line of `--check` it was
//! made from, and [`judge`] holds the review to [`RULES`] — the same rows `emit::spec`
//! prints under `review`, so what a model is told and what `--check` says are one
//! statement.
//!
//! Advisory, like every rule: the app records whatever review it is given and `--check`
//! lists what does not hold. The one thing a draft cannot do is decide — a decision is
//! sealed to the drawings only by `App::set_review`, and one with no digest is listed.
//!
//! The rules come in three sorts, and when each is asked is deliberate. The form of a
//! finding (a weight, an answer) is asked while the review is a draft: once a reviewer
//! has decided, how they wrote it is theirs, and a review from before findings had a
//! weight is not listed for having none. What a finding points at (a shape, a line of
//! the check, a finding's number) is asked whenever a review is begun: it is true or it
//! is not. What a decision asks of the findings is asked once there is a decision.
//!
//! A folder has a review too (`model::PortfolioReview`): of every diagram under it, as
//! one body of work. It is the same record and is held to the same rules of form and of
//! decision — [`held`] says them once, for both — and to its own of what it points at:
//! diagrams in place of shapes, the lines the check lists between diagrams in place of
//! those it lists of one, and the reviews of the diagrams under it ([`PORTFOLIO_RULES`],
//! [`judge_portfolio`]).

use crate::model::{Decision, Document, Finding, Ref, Review, ReviewState, Weight};
use crate::ontology::View;

/// A rule a review is held to: its name, the rule in a sentence, and what `--check` says
/// of a review it does not hold for — what is wrong and what to do.
pub struct Rule {
    pub name: &'static str,
    pub holds: &'static str,
    pub says: &'static str,
}

pub static WEIGHED: Rule = Rule {
    name: "weighed",
    holds: "Every finding has a weight: must, should or note.",
    says: "has no weight — set its weight to must, should or note",
};
pub static ABOUT: Rule = Rule {
    name: "about",
    holds: "A finding names the shapes it is about, each by its layer and its id there. A finding of the diagram as a whole — of what is not drawn — names none.",
    says: "is about a shape that is not on that layer of this tab — name a shape that is drawn, by its layer and its id, or take the entry out of about",
};
pub static CARRIED: Rule = Rule {
    name: "carried",
    holds: "Every line shapes --check lists of the tab's diagrams is carried by a finding: the line, as it is printed, is the finding's check.",
    says: "the rules refuse this and no finding carries it — add a finding whose check is this line",
};
pub static LISTED: Rule = Rule {
    name: "listed",
    holds: "A finding's check is a line shapes --check lists of the tab now.",
    says: "carries a line the check does not list — remove the finding if the diagram was put right, or copy the line as it is printed now",
};
pub static ANSWERED: Rule = Rule {
    name: "answered",
    holds: "Every finding that weighs must or should is answered by a recommendation.",
    says: "is to be put right and no recommendation answers it — add a recommendation with this finding's number in its answers",
};
pub static ANSWERS: Rule = Rule {
    name: "answers",
    holds: "A recommendation lists the findings it answers, by their numbers, from one.",
    says: "answers no finding — list in its answers the number of each finding it answers",
};
pub static ANSWERS_ONE: Rule = Rule {
    name: "answers a finding",
    holds: "A number in a recommendation's answers is the number of a finding of the review.",
    says: "answers a finding the review does not have — list the numbers of findings that are there",
};
pub static SEALED: Rule = Rule {
    name: "sealed",
    holds: "A review written into the file is left pending. A decision is entered in the app, in :review, which records the digest of the drawings with it.",
    says: "has no digest of the drawings — set the decision to pending in the file, or enter it in :review",
};
pub static APPROVED: Rule = Rule {
    name: "approved",
    holds: "An approved review has no finding that weighs must or should.",
    says: "is to be put right and the review is approved — decide approved with conditions or not approved, or weigh the finding note",
};
pub static IN_THE_WAY: Rule = Rule {
    name: "in the way",
    holds: "A review approved with conditions has no finding that weighs must, but one that is accepted.",
    says: "must be put right first and the review is approved with conditions — decide not approved, weigh the finding should, or accept it in :review",
};
pub static CONDITION: Rule = Rule {
    name: "condition",
    holds: "A review approved with conditions has a finding that weighs should, or one that weighs must and is accepted: the condition.",
    says: "is approved with conditions and no finding weighs should — weigh the finding that is the condition, or decide approved",
};
pub static REFUSED: Rule = Rule {
    name: "refused",
    holds: "A review that is not approved has a finding that weighs must and is not accepted: what is in the way.",
    says: "is not approved and no finding weighs must — weigh the finding that is in the way, or decide again",
};

pub static CITES: Rule = Rule {
    name: "cites",
    holds: "A finding cites entries of the workbench's catalogue of standards, by their ids.",
    says: "cites an entry the workbench's catalogue of standards does not have — write an id shapes --standards <folder> lists, or take it out of cites",
};
pub static ACCEPTED: Rule = Rule {
    name: "accepted",
    holds: "An accepted finding cites the standard it deviates from, and says who accepted it, why, and until when: a day, as 2027-06-30.",
    says: "is accepted and does not say all of it — cite the standard in cites, and give accepted its by, its why and its until: a day, as 2027-06-30",
};
pub static LAPSED: Rule = Rule {
    name: "lapsed",
    holds: "An acceptance stands until its day: one whose day is past is put right, or accepted again.",
    says: "was accepted until a day that is past — put it right, or accept it again in :review with a later day",
};
pub static EARLIER: Rule = Rule {
    name: "standards",
    holds: "A decision is entered against the workbench's catalogue of standards as it asks now.",
    says: "was entered against the workbench's standards as they were, and they ask something else now — review the diagram again: N in :review begins the next review",
};

/// Every rule, in the order a draft meets them: the findings, the recommendations, the
/// decision.
pub static RULES: &[&Rule] = &[&WEIGHED, &ABOUT, &CITES, &CARRIED, &LISTED, &ACCEPTED, &LAPSED, &ANSWERED, &ANSWERS, &ANSWERS_ONE, &SEALED, &EARLIER, &APPROVED, &IN_THE_WAY, &CONDITION, &REFUSED];

pub static NAMES: Rule = Rule {
    name: "names",
    holds: "A finding of a portfolio's review names the diagrams it is about, each by its path from the folder. A finding of the portfolio as a whole names none.",
    says: "is about a file that is not a diagram under this folder — name a diagram by its path from the folder, or take the entry out of files",
};
pub static CARRIED_BETWEEN: Rule = Rule {
    name: "carried between",
    holds: "Every line shapes --check lists between the diagrams under the folder is carried by a finding: the line, as it is printed, is the finding's check.",
    says: "two diagrams under the folder contradict each other and no finding carries it — add a finding whose check is this line",
};
pub static LISTED_BETWEEN: Rule = Rule {
    name: "listed between",
    holds: "A finding's check is a line shapes --check lists between the diagrams under the folder now.",
    says: "carries a line the check does not list — remove the finding if the diagrams were put right, or copy the line as it is printed now",
};
pub static PORTFOLIO_SEALED: Rule = Rule {
    name: "sealed",
    holds: "A review written into the file is left pending. A decision is entered in the app, in :portfolioreview, which records the digest of every diagram under the folder with it.",
    says: "has no digest of the diagrams — set the decision to pending in the file, or enter it in :portfolioreview",
};
pub static REVIEWED: Rule = Rule {
    name: "reviewed",
    holds: "Every diagram under an approved portfolio has a review of its own that is approved, with conditions or without.",
    says: "has no approved review of its own and the portfolio is approved — review the diagram, or decide the portfolio again",
};
pub static STANDS: Rule = Rule {
    name: "stands",
    holds: "No diagram under an approved portfolio has been changed since its own review.",
    says: "has changed since its own review and the portfolio is approved — review the diagram again, or decide the portfolio again",
};

/// Every rule a portfolio's review is held to, in the order a draft meets them. The rules
/// of form and of decision are the tab's own rows; what a finding points at, and what an
/// approval asks of the diagrams under the folder, are the portfolio's.
pub static PORTFOLIO_RULES: &[&Rule] = &[&WEIGHED, &NAMES, &CITES, &CARRIED_BETWEEN, &LISTED_BETWEEN, &ACCEPTED, &LAPSED, &ANSWERED, &ANSWERS, &ANSWERS_ONE, &PORTFOLIO_SEALED, &APPROVED, &IN_THE_WAY, &CONDITION, &REFUSED, &REVIEWED, &STANDS];

/// What each decision of a portfolio's review asks — or, of pending, what it is.
pub fn decided_portfolio(d: Decision) -> &'static str {
    match d {
        Decision::Pending => "no decision is recorded: a draft, or a review in progress",
        Decision::Approved => "no finding weighs must or should, and every diagram under the folder is approved and unchanged since its own review",
        Decision::Conditional => "a finding weighs should or is accepted and none weighs must that is not, and every diagram under the folder is approved and unchanged since its own review",
        Decision::Rejected => "a finding weighs must; the diagrams stay in the workbench's model",
    }
}

/// What each decision asks of the findings — or, of pending, what it is.
pub fn decided(d: Decision) -> &'static str {
    match d {
        Decision::Pending => "no decision is recorded: a draft, or a review in progress",
        Decision::Approved => "no finding weighs must or should",
        Decision::Conditional => "a finding weighs should, or weighs must and is accepted, and none weighs must that is not",
        Decision::Rejected => "a finding weighs must and is not accepted; a workbench leaves the diagram out of its model until it is reviewed again",
    }
}

/// The review's fields in a saved file, and what goes in each. The names are the file's
/// own — a test holds each list to what the struct is written as.
pub const FILE_REVIEW: &[(&str, &str)] = &[
    ("enabled", "true to export the review as a sheet after the tab's diagrams"),
    ("reviewer", "the reviewer's name: the person who decides"),
    ("role", "the reviewer's role"),
    ("drafted_by", "who or what wrote the first draft, where that is not the reviewer: a model's name"),
    ("date", "the day of the review: 2026-12-15"),
    ("decision", "one of the decisions, by its file name; left out while pending"),
    ("summary", "what the diagram is of, what was found, and which decision the findings are those of, in a paragraph or several"),
    ("findings", "a list of findings; a finding's number is its place, from one"),
    ("recommendations", "a list of recommendations, numbered the same way"),
    ("of", "the digest of the drawings the decision is of: written by the app when a decision is entered, and by nothing else"),
    ("standards", "the revision of the workbench's catalogue of standards the decision was entered against: written by the app, and by nothing else"),
    ("lines", "of a summary's review, the digest of the lines the model gave its shapes when the decision was entered: written by the app, and by nothing else"),
    ("history", "the reviews before this one, each as it stood: written by the app when the next review is begun"),
];

pub const FILE_FINDING: &[(&str, &str)] = &[
    ("says", "the finding: what is so, of which thing by its name, and what follows from it for the system — a sentence or several"),
    ("weight", "must, should or note"),
    ("about", "the shapes it is about: a list, each with the layer's name and the id of the shape there, as a shape's refs are written"),
    ("check", "the line of shapes --check this finding carries, as it is printed (says, in the JSON); left out of a finding the check did not make"),
    ("cites", "the entries of the workbench's catalogue of standards it is about: a list of ids, as shapes --standards <folder> lists them; left out where it is under none"),
    ("accepted", "that what it found stands for a time: by, the name of who accepted it; why; and until, the last day it stands, as 2027-06-30. Entered by the reviewer in :review, and left out of a draft"),
];

pub const FILE_RECOMMENDATION: &[(&str, &str)] = &[
    ("says", "what is to be done, and to which thing by its name"),
    ("answers", "the numbers of the findings it answers, from one"),
];

/// A portfolio's review in its file (`workbench::REVIEW`), and what goes in each field.
pub const FILE_PORTFOLIO_REVIEW: &[(&str, &str)] = &[
    ("version", "1"),
    ("enabled", "true to export the review as the last sheet of the portfolio"),
    ("reviewer", "the reviewer's name: the person who decides"),
    ("role", "the reviewer's role"),
    ("drafted_by", "who or what wrote the first draft, where that is not the reviewer: a model's name"),
    ("date", "the day of the review: 2026-12-15"),
    ("decision", "one of the decisions, by its file name; left out while pending"),
    ("summary", "what the portfolio is of, what was found across its diagrams, and which decision the findings are those of, in a paragraph or several"),
    ("findings", "a list of findings; a finding's number is its place, from one"),
    ("recommendations", "a list of recommendations, numbered the same way"),
    ("of", "the digest of the diagrams the decision is of: written by the app when a decision is entered, and by nothing else"),
    ("diagrams", "each diagram under the folder by its path, with its digest when the decision was entered: written by the app, and by nothing else"),
    ("history", "the reviews before this one, each as it stood: written by the app when the next review is begun"),
];

pub const FILE_PORTFOLIO_FINDING: &[(&str, &str)] = &[
    ("says", "the finding: what is so, of which diagrams or of which thing by its name, and what follows from it for the portfolio — a sentence or several"),
    ("weight", "must, should or note"),
    ("files", "the diagrams it is about: a list, each by its path from the folder, with / between"),
    ("check", "the line shapes --check lists between diagrams that this finding carries, as it is printed (says, in the JSON); left out of a finding the check did not make"),
    ("cites", "the entries of the workbench's catalogue of standards it is about: a list of ids, as shapes --standards <folder> lists them; left out where it is under none"),
    ("accepted", "that what it found stands for a time: by, the name of who accepted it; why; and until, the last day it stands, as 2027-06-30. Entered by the reviewer in :review, and left out of a draft"),
];

/// A first draft of a portfolio's review, step by step.
pub const PORTFOLIO_STEPS: &[&str] = &[
    "Run shapes --check <folder> --json and read every finding listed between diagrams, and the review of each diagram.",
    "Write a finding for each line listed between diagrams: copy the line into check, name in files the diagrams it concerns, and say in says what is wrong and what follows from it.",
    "Add a finding for each thing no one diagram shows and a reviewer would list: a system drawn in one diagram and missing from the one that depends on it, two diagrams that name one thing differently, a diagram with no review of its own. Name in files the diagrams it concerns.",
    "Weigh every finding: must, should or note.",
    "Write a recommendation for every finding that weighs must or should, with the finding's number in answers.",
    "Write the summary: what the portfolio is of, what was found, and which decision the findings are those of.",
    "Set drafted_by to your name. Leave decision, of, diagrams and history out: the reviewer enters the decision in :portfolioreview.",
    "Run the check again. Nothing is listed under portfolio review when the draft follows the rules.",
];

/// A first draft, step by step, for whoever writes one from the diagram and the spec.
pub const STEPS: &[&str] = &[
    "Run shapes --check <file> --workbench <folder> --json and read every finding listed of the tab.",
    "Write a finding for each line listed: copy the line into check, name in about the shapes it concerns, and say in says what is wrong and what follows from it. Where the JSON gives the line cites or keeps, copy those ids into the finding's cites.",
    "In a workbench with a catalogue of standards, run shapes --standards <folder>. For each entry that applies to the design and has no checks and no asks, see whether the diagram shows it; where it does not, add a finding of the diagram as a whole that cites the entry.",
    "Add a finding for each thing the rules do not list and a reviewer would: a thing with one of what it needs two of, data with no owner, a thing nothing reaches. Name in about the shapes it concerns.",
    "Weigh every finding: must, should or note. A finding of a standard starts at the weight the JSON gives it.",
    "Write a recommendation for every finding that weighs must or should, with the finding's number in answers.",
    "Leave accepted out of every finding: a deviation is accepted by the reviewer, in :review.",
    "Write the summary: what the diagram is of, what was found, and which decision the findings are those of.",
    "Set drafted_by to your name. Leave decision, of and history out: the reviewer enters the decision in :review.",
    "Run the check again. Nothing is listed under review when the draft follows the rules.",
];

/// One thing a review does not hold to: the rule, and which part of the review it is
/// said of — `finding 2`, `recommendation 1`, `the review`, or the line of the check
/// nothing carries.
pub struct Problem {
    pub rule: &'static Rule,
    pub of: String,
}

impl Problem {
    /// As `--check` prints it of a tab's review.
    pub fn line(&self) -> String {
        self.line_of("review")
    }

    /// As `--check` prints it, after whose review it is: `review`, `portfolio review`.
    pub fn line_of(&self, whose: &str) -> String {
        // A line nothing carries is said after the instruction: it is what to copy.
        match [CARRIED.says, CARRIED_BETWEEN.says].contains(&self.rule.says) {
            true => format!("{whose}: {} — {}", self.rule.says, self.of),
            false => format!("{whose}: {} {}", self.of, self.rule.says),
        }
    }
}

/// What a shape a finding is about is called, on the layer it is named on; `None` if it
/// is not there. A frame and a freeform tab have one diagram, and a shape is looked for
/// on it whichever layer is named.
pub fn named(layers: &[&Document], r: &Ref) -> Option<String> {
    let on = match layers {
        [only] => Some(*only),
        _ => layers.iter().copied().find(|d| d.metadata.view == View::of(r.layer)),
    };
    on.and_then(|d| d.element(r.id)).map(|e| e.display())
}

/// Whether a review is begun: one in progress, or one with a decision. A tab nobody has
/// reviewed is held to nothing.
fn begun(review: &Review) -> bool {
    review.in_progress() || review.decision != Decision::Pending
}

/// The decision the findings, as they are weighed, are those of: not approved with a
/// must among them, approved with conditions with a should, else approved. `None` while
/// the review is not begun or a finding is not weighed — there is nothing to read it off.
pub fn supports(review: &Review, today: &str) -> Option<Decision> {
    let any = |w: Weight| review.findings.iter().any(|f| f.weighs(today) == w);
    if !begun(review) || any(Weight::None) {
        None
    } else if any(Weight::Must) {
        Some(Decision::Rejected)
    } else if any(Weight::Should) {
        Some(Decision::Conditional)
    } else {
        Some(Decision::Approved)
    }
}

/// What a review is judged in the light of, beside what it is of: the day, which an
/// acceptance stands until, and the workbench's catalogue of standards, which a finding
/// cites. Handed in — the judge asks no clock and reads no disk. With no day nothing
/// has lapsed, and with no catalogue nothing is asked of what is cited.
#[derive(Clone, Copy, Default)]
pub struct Now<'a> {
    pub today: &'a str,
    pub catalogue: Option<&'a crate::standards::Catalogue>,
}

/// Whether a word is a day as a review writes one: `2027-06-30`.
fn a_day(word: &str) -> bool {
    let b = word.as_bytes();
    b.len() == 10 && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

/// A tab's review, held to the rules: everything that does not hold, in the rules' own
/// order. `layers` are the tab's diagrams and `refused` the lines `--check` lists of
/// them. The one place a tab's review is judged.
pub fn judge(review: &Review, layers: &[&Document], refused: &[String], now: &Now) -> Vec<Problem> {
    held(review, &Points { about: &ABOUT, there: &|f| f.about.iter().all(|r| named(layers, r).is_some()), carried: &CARRIED, listed: &LISTED, sealed: &SEALED }, refused, now)
}

/// One diagram under a folder, as a portfolio's review is held to it.
pub struct Diagram {
    /// Its path from the folder, `/` between.
    pub path: String,
    /// Where its own review is (`Workspace::review_state`).
    pub state: ReviewState,
    /// Whether its drawings are not the ones its own review was of.
    pub changed: bool,
}

/// What is under a folder, for its review to be held to: the diagrams, and the lines
/// `--check` lists between them. Handed in whole — the judge reads no disk.
#[derive(Default)]
pub struct Under {
    pub diagrams: Vec<Diagram>,
    pub between: Vec<String>,
}

/// A portfolio's review, held to its rules: everything that does not hold, in the rules'
/// own order. The one place a portfolio's review is judged.
pub fn judge_portfolio(review: &Review, under: &Under, now: &Now) -> Vec<Problem> {
    let is_under = |f: &Finding| f.files.iter().all(|file| under.diagrams.iter().any(|d| d.path == *file));
    let mut out = held(review, &Points { about: &NAMES, there: &is_under, carried: &CARRIED_BETWEEN, listed: &LISTED_BETWEEN, sealed: &PORTFOLIO_SEALED }, &under.between, now);
    // What an approval asks of the diagrams: each approved, and as it was approved.
    if matches!(review.decision, Decision::Approved | Decision::Conditional) {
        for d in &under.diagrams {
            if d.state != ReviewState::Approved {
                out.push(Problem { rule: &REVIEWED, of: d.path.clone() });
            }
        }
        for d in &under.diagrams {
            if d.changed {
                out.push(Problem { rule: &STANDS, of: d.path.clone() });
            }
        }
    }
    out
}

/// What a review's findings point at, which is where a tab's review and a portfolio's
/// differ: the rule for what a finding is about and whether what it names is there, the
/// rules for the lines of the check, and the rule for the seal.
struct Points<'a> {
    about: &'static Rule,
    there: &'a dyn Fn(&Finding) -> bool,
    carried: &'static Rule,
    listed: &'static Rule,
    sealed: &'static Rule,
}

/// A review held to the rules both kinds share — the form of a finding and of a
/// recommendation, and what a decision asks of the findings — and to what `points` says
/// of what its findings point at. `refused` are the lines the check lists of what is
/// reviewed. Said once, so that a rule of form cannot hold for a tab and not for a folder.
fn held(review: &Review, points: &Points, refused: &[String], now: &Now) -> Vec<Problem> {
    if !begun(review) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut said = |rule: &'static Rule, of: String| out.push(Problem { rule, of });
    let draft = review.decision == Decision::Pending;
    let finding = |n: usize| format!("finding {}", n + 1);
    let recommendation = |n: usize| format!("recommendation {}", n + 1);
    let asks = |w: Weight| matches!(w, Weight::Must | Weight::Should);
    // What a decision is held to is what each finding weighs today: one that is
    // accepted is a condition, and not in the way, while its day is not past.
    let weighs = |w: Weight| review.findings.iter().any(|f| f.weighs(now.today) == w);
    let catalogue = now.catalogue.filter(|c| !c.entries.is_empty());

    for (n, f) in review.findings.iter().enumerate() {
        if draft && f.weight == Weight::None {
            said(&WEIGHED, finding(n));
        }
        if !(points.there)(f) {
            said(points.about, finding(n));
        }
        if catalogue.is_some_and(|c| f.cites.iter().any(|id| c.entry(id).is_none())) {
            said(&CITES, finding(n));
        }
    }
    for line in refused {
        if !review.findings.iter().any(|f| f.check == *line) {
            said(points.carried, line.clone());
        }
    }
    for (n, f) in review.findings.iter().enumerate() {
        if !f.check.is_empty() && !refused.contains(&f.check) {
            said(points.listed, finding(n));
        }
    }
    for (n, f) in review.findings.iter().enumerate() {
        let Some(a) = &f.accepted else { continue };
        if f.cites.is_empty() || a.by.is_empty() || a.why.is_empty() || !a_day(&a.until) {
            said(&ACCEPTED, finding(n));
        } else if !a.stands(now.today) {
            said(&LAPSED, finding(n));
        }
    }
    for (n, f) in review.findings.iter().enumerate() {
        if draft && asks(f.weight) && !review.recommendations.iter().any(|r| r.answers.contains(&(n + 1))) {
            said(&ANSWERED, finding(n));
        }
    }
    for (n, r) in review.recommendations.iter().enumerate() {
        if draft && r.answers.is_empty() {
            said(&ANSWERS, recommendation(n));
        }
        if r.answers.iter().any(|a| *a == 0 || *a > review.findings.len()) {
            said(&ANSWERS_ONE, recommendation(n));
        }
    }
    if !draft && review.of.is_empty() {
        said(points.sealed, "the decision".into());
    }
    // Only of a decision that says which catalogue it was entered against: one from
    // before the workbench had any was entered against none, and what the catalogue
    // asks of its diagram is listed as lines no finding carries.
    if !draft && !review.standards.is_empty() && catalogue.is_some_and(|c| c.revision != review.standards) {
        said(&EARLIER, "the decision".into());
    }
    // A decision that wants a finding of some weight is not asked for one while a
    // finding has no weight: it may be that one.
    let all_weighed = !weighs(Weight::None);
    match review.decision {
        Decision::Pending => {}
        Decision::Approved => {
            for (n, f) in review.findings.iter().enumerate() {
                if asks(f.weighs(now.today)) {
                    said(&APPROVED, finding(n));
                }
            }
        }
        Decision::Conditional => {
            for (n, f) in review.findings.iter().enumerate() {
                if f.weighs(now.today) == Weight::Must {
                    said(&IN_THE_WAY, finding(n));
                }
            }
            if all_weighed && !weighs(Weight::Should) {
                said(&CONDITION, "the review".into());
            }
        }
        Decision::Rejected => {
            if all_weighed && !weighs(Weight::Must) {
                said(&REFUSED, "the review".into());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PortfolioReview, Recommendation};
    use crate::ontology::{Layer, ShapeKind};

    fn weighed(says: &str, weight: Weight) -> Finding {
        Finding { weight, ..Finding::from(says) }
    }

    // Most of what is held is held whatever the day and whatever the workbench asks.
    fn judge(review: &Review, layers: &[&Document], refused: &[String]) -> Vec<Problem> {
        super::judge(review, layers, refused, &Now::default())
    }

    fn judge_portfolio(review: &Review, under: &Under) -> Vec<Problem> {
        super::judge_portfolio(review, under, &Now::default())
    }

    fn supports(review: &Review) -> Option<Decision> {
        super::supports(review, "")
    }

    /// A catalogue of one entry, `A1`, and a deviation from it accepted until `until`.
    fn catalogue() -> crate::standards::Catalogue {
        crate::standards::Catalogue::of("p.md", |_| Some("#### A1. Backups are kept\n\n- **Statement:** A database has a backup.\n- **Requires:** database says backup\n".into()))
    }

    fn accepted(until: &str) -> Option<crate::model::Accepted> {
        Some(crate::model::Accepted { by: "R. E. Viewer".into(), until: until.into(), why: "The estate is replaced in the spring.".into() })
    }

    fn names(found: &[Problem]) -> Vec<&'static str> {
        found.iter().map(|p| p.rule.name).collect()
    }

    /// A draft that follows every rule, over a diagram with one node on it and one line
    /// the check lists.
    fn draft(doc: &mut Document) -> (Review, Vec<String>) {
        let node = doc.add(ShapeKind::Node, "worker", 0.0, 0.0);
        let line = "relation 1: a calls b — refused".to_string();
        let review = Review {
            reviewer: "R. E. Viewer".into(),
            drafted_by: "a model".into(),
            summary: "One node, and one line the rules refuse.".into(),
            findings: vec![
                Finding { weight: Weight::Must, about: vec![Ref { layer: Layer::Infrastructure, id: node }], check: line.clone(), says: "The call is refused.".into(), ..Finding::default() },
                weighed("The worker is the only node.", Weight::Should),
                weighed("The node is named for what it does.", Weight::Note),
            ],
            recommendations: vec![Recommendation { says: "Draw the request to the API.".into(), answers: vec![1] }, Recommendation { says: "Draw a second node.".into(), answers: vec![2] }],
            ..Review::default()
        };
        (review, vec![line])
    }

    #[test]
    fn a_draft_that_follows_the_rules_has_nothing_listed_and_says_which_decision_it_supports() {
        let mut doc = Document::on(View::Infrastructure);
        let (review, refused) = draft(&mut doc);
        assert!(judge(&review, &[&doc], &refused).is_empty(), "{:?}", names(&judge(&review, &[&doc], &refused)));
        assert_eq!(supports(&review), Some(Decision::Rejected));
        let mut milder = review.clone();
        milder.findings[0].weight = Weight::Should;
        assert_eq!(supports(&milder), Some(Decision::Conditional));
        milder.findings[1].weight = Weight::None;
        assert_eq!(supports(&milder), None, "a finding not weighed supports nothing");
        assert_eq!(supports(&Review::default()), None);
    }

    #[test]
    fn an_accepted_finding_is_a_condition_and_not_in_the_way_until_its_day_is_past() {
        let doc = Document::on(View::Infrastructure);
        let cat = catalogue();
        let mut review = Review { decision: Decision::Conditional, of: "abc".into(), findings: vec![Finding { weight: Weight::Must, cites: vec!["A1".into()], accepted: accepted("2027-06-30"), ..Finding::from("The orders database has no backup.") }], ..Review::default() };
        let on = |review: &Review, today: &'static str| names(&super::judge(review, &[&doc], &[], &Now { today, catalogue: Some(&cat) }));
        assert!(on(&review, "2026-12-30").is_empty(), "{:?}", on(&review, "2026-12-30"));
        assert_eq!(super::supports(&review, "2026-12-30"), Some(Decision::Conditional));
        // It is not nothing: the review cannot be approved outright while it stands.
        review.decision = Decision::Approved;
        assert_eq!(on(&review, "2026-12-30"), ["approved"]);
        // Past its day it is what it was: listed, and in the way.
        review.decision = Decision::Conditional;
        assert_eq!(on(&review, "2027-07-01"), ["lapsed", "in the way", "condition"]);
        assert_eq!(super::supports(&review, "2027-07-01"), Some(Decision::Rejected));
        // And one nobody accepted is in the way today.
        review.findings[0].accepted = None;
        assert_eq!(on(&review, "2026-12-30"), ["in the way", "condition"]);
    }

    #[test]
    fn a_tab_nobody_has_reviewed_is_held_to_nothing_even_where_the_rules_refuse_a_line() {
        let doc = Document::on(View::Infrastructure);
        assert!(judge(&Review::default(), &[&doc], &["relation 1: refused".to_string()]).is_empty());
    }

    #[test]
    fn every_rule_is_one_the_judge_can_say_and_each_is_said_of_the_part_it_is_about() {
        let mut doc = Document::on(View::Infrastructure);
        let (good, refused) = draft(&mut doc);
        let judged = |r: &Review| judge(r, &[&doc], &refused);
        let mut seen: Vec<&'static str> = Vec::new();
        let mut expect = |r: &Review, rule: &Rule, line: &str| {
            let found = judged(r);
            assert_eq!(names(&found), [rule.name], "{line}");
            assert_eq!(found[0].line(), line);
            seen.push(rule.name);
        };

        let mut r = good.clone();
        r.findings[2].weight = Weight::None;
        expect(&r, &WEIGHED, "review: finding 3 has no weight — set its weight to must, should or note");

        let mut r = good.clone();
        r.findings[0].about.push(Ref { layer: Layer::Data, id: 99 });
        expect(&r, &ABOUT, &format!("review: finding 1 {}", ABOUT.says));

        let mut r = good.clone();
        r.findings[0].check.clear();
        expect(&r, &CARRIED, &format!("review: {} — relation 1: a calls b — refused", CARRIED.says));

        let mut r = good.clone();
        r.findings[1].check = "relation 7: gone".into();
        expect(&r, &LISTED, &format!("review: finding 2 {}", LISTED.says));

        let mut r = good.clone();
        r.recommendations[1].answers = vec![1];
        expect(&r, &ANSWERED, &format!("review: finding 2 {}", ANSWERED.says));

        let mut r = good.clone();
        r.recommendations.push("Name an owner.".into());
        expect(&r, &ANSWERS, &format!("review: recommendation 3 {}", ANSWERS.says));

        let mut r = good.clone();
        r.recommendations[0].answers.push(4);
        expect(&r, &ANSWERS_ONE, &format!("review: recommendation 1 {}", ANSWERS_ONE.says));

        // A decision written into the file: nothing sealed it.
        let mut r = good.clone();
        r.decision = Decision::Rejected;
        expect(&r, &SEALED, &format!("review: the decision {}", SEALED.says));

        let sealed = Review { of: "abc".into(), ..good.clone() };
        let mut r = Review { decision: Decision::Approved, ..sealed.clone() };
        r.findings.truncate(1);
        r.recommendations.truncate(1);
        expect(&r, &APPROVED, &format!("review: finding 1 {}", APPROVED.says));

        let mut r = Review { decision: Decision::Conditional, ..sealed.clone() };
        r.findings[1].weight = Weight::Note;
        r.findings[0].weight = Weight::Note;
        expect(&r, &CONDITION, &format!("review: the review {}", CONDITION.says));
        r.findings[0].weight = Weight::Must;
        r.findings[1].weight = Weight::Should;
        expect(&r, &IN_THE_WAY, &format!("review: finding 1 {}", IN_THE_WAY.says));

        let mut r = Review { decision: Decision::Rejected, ..sealed.clone() };
        r.findings[0].weight = Weight::Should;
        expect(&r, &REFUSED, &format!("review: the review {}", REFUSED.says));

        // What a finding cites, and what is accepted: held in the light of the
        // workbench's catalogue and of the day.
        let cat = catalogue();
        let now = Now { today: "2026-12-30", catalogue: Some(&cat) };
        let mut listed = |r: &Review, rule: &Rule, line: &str| {
            let found = super::judge(r, &[&doc], &refused, &now);
            assert_eq!(names(&found), [rule.name], "{line}");
            assert_eq!(found[0].line(), line);
            seen.push(rule.name);
        };
        let mut r = good.clone();
        r.findings[1].cites = vec!["A1".into(), "Z9".into()];
        listed(&r, &CITES, &format!("review: finding 2 {}", CITES.says));
        let mut r = good.clone();
        r.findings[1].accepted = accepted("2027-06-30");
        listed(&r, &ACCEPTED, &format!("review: finding 2 {}", ACCEPTED.says));
        r.findings[1].cites = vec!["A1".into()];
        r.findings[1].accepted = accepted("in the spring");
        listed(&r, &ACCEPTED, &format!("review: finding 2 {}", ACCEPTED.says));
        r.findings[1].accepted = accepted("2026-12-29");
        listed(&r, &LAPSED, &format!("review: finding 2 {}", LAPSED.says));
        r.findings[1].accepted = accepted("2026-12-30");
        assert!(super::judge(&r, &[&doc], &refused, &now).is_empty(), "the last day is a day it stands");
        let r = Review { decision: Decision::Rejected, standards: "as it was".into(), ..sealed.clone() };
        listed(&r, &EARLIER, &format!("review: the decision {}", EARLIER.says));
        let r = Review { standards: cat.revision.clone(), ..r };
        assert!(super::judge(&r, &[&doc], &refused, &now).is_empty());

        for rule in RULES {
            assert!(seen.contains(&rule.name), "no review was listed for {:?}", rule.name);
        }
    }

    #[test]
    fn a_decided_review_from_before_findings_had_a_weight_is_listed_for_nothing_of_its_form() {
        let doc = Document::on(View::Infrastructure);
        for decision in [Decision::Approved, Decision::Conditional, Decision::Rejected] {
            let review = Review { decision, of: "abc".into(), findings: vec!["One zone.".into()], recommendations: vec!["Add one.".into()], ..Review::default() };
            assert!(judge(&review, &[&doc], &[]).is_empty(), "{decision:?}: {:?}", names(&judge(&review, &[&doc], &[])));
        }
    }

    #[test]
    fn a_reason_is_a_sentence_and_no_two_rules_have_one_name() {
        for (i, rule) in RULES.iter().enumerate() {
            assert!(rule.holds.split_whitespace().count() >= 8 && rule.holds.ends_with('.'), "{}: {}", rule.name, rule.holds);
            assert!(rule.says.split_whitespace().count() >= 8 && rule.says.contains(" — "), "{}: {}", rule.name, rule.says);
            assert!(RULES[..i].iter().all(|other| other.name != rule.name), "{}", rule.name);
        }
        assert!(STEPS.len() >= 6);
    }

    #[test]
    fn the_fields_the_spec_names_are_the_fields_the_file_has() {
        let keys = |v: serde_json::Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        let sorted = |fields: &[(&str, &str)]| -> Vec<String> {
            let mut names: Vec<String> = fields.iter().map(|(n, _)| n.to_string()).collect();
            names.sort();
            names
        };
        let finding = Finding { says: "x".into(), weight: Weight::Must, about: vec![Ref { layer: Layer::Data, id: 1 }], check: "y".into(), files: Vec::new(), cites: vec!["D2".into()], accepted: Some(crate::model::Accepted { by: "a".into(), until: "2027-06-30".into(), why: "b".into() }) };
        let recommendation = Recommendation { says: "x".into(), answers: vec![1] };
        assert_eq!(keys(serde_json::to_value(&finding).unwrap()), sorted(FILE_FINDING));
        assert_eq!(keys(serde_json::to_value(&recommendation).unwrap()), sorted(FILE_RECOMMENDATION));
        let mut review = Review { enabled: true, reviewer: "a".into(), role: "b".into(), drafted_by: "c".into(), date: "d".into(), decision: Decision::Approved, summary: "e".into(), findings: vec![finding], recommendations: vec![recommendation], of: "f".into(), lines: "l".into(), standards: "s".into(), history: Vec::new() };
        review.renew("A");
        review = Review { date: "d".into(), decision: Decision::Approved, summary: "e".into(), findings: vec!["g".into()], recommendations: vec!["h".into()], drafted_by: "c".into(), of: "f".into(), lines: "l".into(), standards: "s".into(), ..review };
        assert_eq!(keys(serde_json::to_value(&review).unwrap()), sorted(FILE_REVIEW));
        // A weight's name in the file is the name it is shown by.
        for w in Weight::ALL {
            let written = serde_json::to_value(w).unwrap();
            assert!(w == Weight::None || written == w.name(), "{w:?}");
        }
    }

    #[test]
    fn a_finding_of_words_alone_is_written_as_the_text_it_was_and_either_is_read() {
        let plain: Finding = "One zone.".into();
        assert_eq!(serde_json::to_string(&plain).unwrap(), "\"One zone.\"");
        let weighed = weighed("One zone.", Weight::Should);
        let written = serde_json::to_string(&weighed).unwrap();
        assert_eq!(written, r#"{"says":"One zone.","weight":"should"}"#);
        assert_eq!(serde_json::from_str::<Finding>(&written).unwrap(), weighed);
        // A review as an earlier build wrote it.
        let old: Review = serde_json::from_str(r#"{"reviewer":"Ada","findings":["One zone."],"recommendations":["Add one."]}"#).unwrap();
        assert_eq!((old.findings[0].says.as_str(), old.findings[0].weight, old.recommendations[0].answers.len()), ("One zone.", Weight::None, 0));
        assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"reviewer":"Ada","findings":["One zone."],"recommendations":["Add one."]}"#);
    }

    /// A draft of a portfolio's review that follows every rule, and what is under its
    /// folder: two approved diagrams and one line the check lists between them.
    fn portfolio() -> (Review, Under) {
        let line = "position: Review is drawn in Approver and in Clerk".to_string();
        let review = Review {
            reviewer: "R. E. Viewer".into(),
            summary: "Two diagrams, and one task they put in two lanes.".into(),
            findings: vec![Finding { weight: Weight::Must, files: vec!["a.json".into(), "team/b.json".into()], check: line.clone(), ..Finding::from("Review is in two lanes.") }, weighed("Both name the approver.", Weight::Note)],
            recommendations: vec![Recommendation { says: "Move Review into one lane in both.".into(), answers: vec![1] }],
            ..Review::default()
        };
        let diagram = |path: &str| Diagram { path: path.into(), state: ReviewState::Approved, changed: false };
        (review, Under { diagrams: vec![diagram("a.json"), diagram("team/b.json")], between: vec![line] })
    }

    #[test]
    fn every_portfolio_rule_is_one_the_judge_can_say_and_each_is_said_of_the_part_it_is_about() {
        let (good, under) = portfolio();
        assert!(judge_portfolio(&good, &under).is_empty(), "{:?}", names(&judge_portfolio(&good, &under)));
        assert!(judge_portfolio(&Review::default(), &under).is_empty(), "a folder nobody has reviewed is held to nothing");
        let mut seen: Vec<&'static str> = Vec::new();
        let mut expect = |r: &Review, under: &Under, rule: &Rule, line: &str| {
            let found = judge_portfolio(r, under);
            assert_eq!(names(&found), [rule.name], "{line}");
            assert_eq!(found[0].line_of("portfolio review"), line);
            seen.push(rule.name);
        };

        let mut r = good.clone();
        r.findings[1].weight = Weight::None;
        expect(&r, &under, &WEIGHED, &format!("portfolio review: finding 2 {}", WEIGHED.says));

        let mut r = good.clone();
        r.findings[0].files.push("gone.json".into());
        expect(&r, &under, &NAMES, &format!("portfolio review: finding 1 {}", NAMES.says));

        let mut r = good.clone();
        r.findings[0].check.clear();
        expect(&r, &under, &CARRIED_BETWEEN, &format!("portfolio review: {} — position: Review is drawn in Approver and in Clerk", CARRIED_BETWEEN.says));

        let mut r = good.clone();
        r.findings[1].check = "position: gone".into();
        expect(&r, &under, &LISTED_BETWEEN, &format!("portfolio review: finding 2 {}", LISTED_BETWEEN.says));

        let mut r = good.clone();
        r.recommendations[0].answers = vec![2];
        expect(&r, &under, &ANSWERED, &format!("portfolio review: finding 1 {}", ANSWERED.says));

        let mut r = good.clone();
        r.recommendations.push("Name an owner.".into());
        expect(&r, &under, &ANSWERS, &format!("portfolio review: recommendation 2 {}", ANSWERS.says));

        let mut r = good.clone();
        r.recommendations[0].answers.push(3);
        expect(&r, &under, &ANSWERS_ONE, &format!("portfolio review: recommendation 1 {}", ANSWERS_ONE.says));

        let mut r = good.clone();
        r.decision = Decision::Rejected;
        expect(&r, &under, &PORTFOLIO_SEALED, &format!("portfolio review: the decision {}", PORTFOLIO_SEALED.says));

        let sealed = Review { of: "abc".into(), ..good.clone() };
        let r = Review { decision: Decision::Approved, ..sealed.clone() };
        expect(&r, &under, &APPROVED, &format!("portfolio review: finding 1 {}", APPROVED.says));

        let mut r = Review { decision: Decision::Conditional, ..sealed.clone() };
        r.findings[1].weight = Weight::Should;
        expect(&r, &under, &IN_THE_WAY, &format!("portfolio review: finding 1 {}", IN_THE_WAY.says));
        r.findings[0].weight = Weight::Note;
        r.findings[1].weight = Weight::Note;
        expect(&r, &under, &CONDITION, &format!("portfolio review: the review {}", CONDITION.says));

        let mut r = Review { decision: Decision::Rejected, ..sealed.clone() };
        r.findings[0].weight = Weight::Should;
        expect(&r, &under, &REFUSED, &format!("portfolio review: the review {}", REFUSED.says));

        // What an approval asks of the diagrams under the folder: of each, by its path.
        let mut approved = Review { decision: Decision::Conditional, ..sealed.clone() };
        approved.findings[0].weight = Weight::Should;
        let mut one = portfolio().1;
        one.diagrams[1].state = ReviewState::InProgress;
        expect(&approved, &one, &REVIEWED, &format!("portfolio review: team/b.json {}", REVIEWED.says));
        let mut one = portfolio().1;
        one.diagrams[0].changed = true;
        expect(&approved, &one, &STANDS, &format!("portfolio review: a.json {}", STANDS.says));
        // A review that is not approved, or not decided, asks nothing of them.
        one.diagrams[1].state = ReviewState::NoReview;
        assert!(judge_portfolio(&Review { decision: Decision::Rejected, ..sealed.clone() }, &one).is_empty());
        assert!(judge_portfolio(&good, &one).is_empty());

        let cat = catalogue();
        let now = Now { today: "2026-12-30", catalogue: Some(&cat) };
        let mut listed = |r: &Review, rule: &Rule, line: &str| {
            let found = super::judge_portfolio(r, &under, &now);
            assert_eq!(names(&found), [rule.name], "{line}");
            assert_eq!(found[0].line_of("portfolio review"), line);
            seen.push(rule.name);
        };
        let mut r = good.clone();
        r.findings[0].cites = vec!["Z9".into()];
        listed(&r, &CITES, &format!("portfolio review: finding 1 {}", CITES.says));
        r.findings[0].cites = vec!["A1".into()];
        r.findings[0].accepted = Some(crate::model::Accepted::default());
        listed(&r, &ACCEPTED, &format!("portfolio review: finding 1 {}", ACCEPTED.says));
        r.findings[0].accepted = accepted("2026-01-31");
        listed(&r, &LAPSED, &format!("portfolio review: finding 1 {}", LAPSED.says));

        for rule in PORTFOLIO_RULES {
            assert!(seen.contains(&rule.name), "no portfolio review was listed for {:?}", rule.name);
        }
    }

    #[test]
    fn a_portfolio_s_rules_are_sentences_and_its_fields_are_the_fields_its_file_has() {
        for (i, rule) in PORTFOLIO_RULES.iter().enumerate() {
            assert!(rule.holds.split_whitespace().count() >= 8 && rule.holds.ends_with('.'), "{}: {}", rule.name, rule.holds);
            assert!(rule.says.split_whitespace().count() >= 8 && rule.says.contains(" — "), "{}: {}", rule.name, rule.says);
            assert!(PORTFOLIO_RULES[..i].iter().all(|other| other.name != rule.name), "{}", rule.name);
        }
        assert!(PORTFOLIO_STEPS.len() >= 6);
        let keys = |v: serde_json::Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        let sorted = |fields: &[(&str, &str)]| -> Vec<String> {
            let mut names: Vec<String> = fields.iter().map(|(n, _)| n.to_string()).collect();
            names.sort();
            names
        };
        let finding = Finding { weight: Weight::Must, files: vec!["a.json".into()], check: "y".into(), cites: vec!["D2".into()], accepted: Some(crate::model::Accepted::default()), ..Finding::from("x") };
        assert_eq!(keys(serde_json::to_value(&finding).unwrap()), sorted(FILE_PORTFOLIO_FINDING));
        let mut review = Review { enabled: true, reviewer: "a".into(), role: "b".into(), drafted_by: "c".into(), date: "d".into(), decision: Decision::Approved, summary: "e".into(), findings: vec![finding], recommendations: vec![Recommendation { says: "x".into(), answers: vec![1] }], of: "f".into(), lines: String::new(), standards: String::new(), history: Vec::new() };
        review.renew("");
        review = Review { date: "d".into(), decision: Decision::Approved, summary: "e".into(), findings: vec!["g".into()], recommendations: vec!["h".into()], drafted_by: "c".into(), of: "f".into(), ..review };
        let whole = PortfolioReview { review, diagrams: [("a.json".to_string(), "0".to_string())].into(), ..PortfolioReview::default() };
        let written = serde_json::to_value(&whole).unwrap();
        assert_eq!(keys(written.clone()), sorted(FILE_PORTFOLIO_REVIEW));
        // And it is read back as it was written: the review's fields are the file's own.
        assert_eq!(serde_json::from_value::<PortfolioReview>(written).unwrap(), whole);
    }

    #[test]
    fn a_tab_s_finding_is_the_bytes_it_was_now_that_a_portfolio_s_names_files() {
        let shape = Finding { weight: Weight::Must, about: vec![Ref { layer: Layer::Data, id: 1 }], check: "y".into(), ..Finding::from("x") };
        assert_eq!(serde_json::to_string(&shape).unwrap(), r#"{"says":"x","weight":"must","about":[{"layer":"data","id":1}],"check":"y"}"#);
    }

    #[test]
    fn a_finding_taken_out_takes_its_number_out_of_every_answer() {
        let mut doc = Document::on(View::Infrastructure);
        let (mut review, _) = draft(&mut doc);
        review.recommendations.push(Recommendation { says: "Both.".into(), answers: vec![1, 3] });
        review.remove_finding(0);
        let answers: Vec<&[usize]> = review.recommendations.iter().map(|r| r.answers.as_slice()).collect();
        assert_eq!(answers, [&[][..], &[1], &[2]]);
    }
}
