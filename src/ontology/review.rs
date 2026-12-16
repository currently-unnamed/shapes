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

use crate::model::{Decision, Document, Ref, Review, Weight};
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
    holds: "A review approved with conditions has no finding that weighs must.",
    says: "must be put right first and the review is approved with conditions — decide not approved, or weigh the finding should",
};
pub static CONDITION: Rule = Rule {
    name: "condition",
    holds: "A review approved with conditions has a finding that weighs should: the condition.",
    says: "is approved with conditions and no finding weighs should — weigh the finding that is the condition, or decide approved",
};
pub static REFUSED: Rule = Rule {
    name: "refused",
    holds: "A review that is not approved has a finding that weighs must: what is in the way.",
    says: "is not approved and no finding weighs must — weigh the finding that is in the way, or decide again",
};

/// Every rule, in the order a draft meets them: the findings, the recommendations, the
/// decision.
pub static RULES: &[&Rule] = &[&WEIGHED, &ABOUT, &CARRIED, &LISTED, &ANSWERED, &ANSWERS, &ANSWERS_ONE, &SEALED, &APPROVED, &IN_THE_WAY, &CONDITION, &REFUSED];

/// What each decision asks of the findings — or, of pending, what it is.
pub fn decided(d: Decision) -> &'static str {
    match d {
        Decision::Pending => "no decision is recorded: a draft, or a review in progress",
        Decision::Approved => "no finding weighs must or should",
        Decision::Conditional => "a finding weighs should and none weighs must",
        Decision::Rejected => "a finding weighs must; a workbench leaves the diagram out of its model until it is reviewed again",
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
    ("history", "the reviews before this one, each as it stood: written by the app when the next review is begun"),
];

pub const FILE_FINDING: &[(&str, &str)] = &[
    ("says", "the finding: what is so, of which thing by its name, and what follows from it for the system — a sentence or several"),
    ("weight", "must, should or note"),
    ("about", "the shapes it is about: a list, each with the layer's name and the id of the shape there, as a shape's refs are written"),
    ("check", "the line of shapes --check this finding carries, as it is printed (says, in the JSON); left out of a finding the check did not make"),
];

pub const FILE_RECOMMENDATION: &[(&str, &str)] = &[
    ("says", "what is to be done, and to which thing by its name"),
    ("answers", "the numbers of the findings it answers, from one"),
];

/// A first draft, step by step, for whoever writes one from the diagram and the spec.
pub const STEPS: &[&str] = &[
    "Run shapes --check <file> --workbench <folder> --json and read every finding listed of the tab.",
    "Write a finding for each line listed: copy the line into check, name in about the shapes it concerns, and say in says what is wrong and what follows from it.",
    "Add a finding for each thing the rules do not list and a reviewer would: a thing with one of what it needs two of, data with no owner, a thing nothing reaches. Name in about the shapes it concerns.",
    "Weigh every finding: must, should or note.",
    "Write a recommendation for every finding that weighs must or should, with the finding's number in answers.",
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
    /// As `--check` prints it.
    pub fn line(&self) -> String {
        match self.rule.name == CARRIED.name {
            true => format!("review: {} — {}", self.rule.says, self.of),
            false => format!("review: {} {}", self.of, self.rule.says),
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
pub fn supports(review: &Review) -> Option<Decision> {
    let any = |w: Weight| review.findings.iter().any(|f| f.weight == w);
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

/// A tab's review, held to the rules: everything that does not hold, in the rules' own
/// order. `layers` are the tab's diagrams and `refused` the lines `--check` lists of
/// them. The one place a review is judged.
pub fn judge(review: &Review, layers: &[&Document], refused: &[String]) -> Vec<Problem> {
    if !begun(review) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut said = |rule: &'static Rule, of: String| out.push(Problem { rule, of });
    let draft = review.decision == Decision::Pending;
    let finding = |n: usize| format!("finding {}", n + 1);
    let recommendation = |n: usize| format!("recommendation {}", n + 1);
    let asks = |w: Weight| matches!(w, Weight::Must | Weight::Should);
    let weighs = |w: Weight| review.findings.iter().any(|f| f.weight == w);

    for (n, f) in review.findings.iter().enumerate() {
        if draft && f.weight == Weight::None {
            said(&WEIGHED, finding(n));
        }
        if f.about.iter().any(|r| named(layers, r).is_none()) {
            said(&ABOUT, finding(n));
        }
    }
    for line in refused {
        if !review.findings.iter().any(|f| f.check == *line) {
            said(&CARRIED, line.clone());
        }
    }
    for (n, f) in review.findings.iter().enumerate() {
        if !f.check.is_empty() && !refused.contains(&f.check) {
            said(&LISTED, finding(n));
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
        said(&SEALED, "the decision".into());
    }
    // A decision that wants a finding of some weight is not asked for one while a
    // finding has no weight: it may be that one.
    let all_weighed = !weighs(Weight::None);
    match review.decision {
        Decision::Pending => {}
        Decision::Approved => {
            for (n, f) in review.findings.iter().enumerate() {
                if asks(f.weight) {
                    said(&APPROVED, finding(n));
                }
            }
        }
        Decision::Conditional => {
            for (n, f) in review.findings.iter().enumerate() {
                if f.weight == Weight::Must {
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
    use crate::model::{Finding, Recommendation};
    use crate::ontology::{Layer, ShapeKind};

    fn weighed(says: &str, weight: Weight) -> Finding {
        Finding { weight, ..Finding::from(says) }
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
                Finding { weight: Weight::Must, about: vec![Ref { layer: Layer::Infrastructure, id: node }], check: line.clone(), says: "The call is refused.".into() },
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
        let finding = Finding { says: "x".into(), weight: Weight::Must, about: vec![Ref { layer: Layer::Data, id: 1 }], check: "y".into() };
        let recommendation = Recommendation { says: "x".into(), answers: vec![1] };
        assert_eq!(keys(serde_json::to_value(&finding).unwrap()), sorted(FILE_FINDING));
        assert_eq!(keys(serde_json::to_value(&recommendation).unwrap()), sorted(FILE_RECOMMENDATION));
        let mut review = Review { enabled: true, reviewer: "a".into(), role: "b".into(), drafted_by: "c".into(), date: "d".into(), decision: Decision::Approved, summary: "e".into(), findings: vec![finding], recommendations: vec![recommendation], of: "f".into(), history: Vec::new() };
        review.renew("A");
        review = Review { date: "d".into(), decision: Decision::Approved, summary: "e".into(), findings: vec!["g".into()], recommendations: vec!["h".into()], drafted_by: "c".into(), of: "f".into(), ..review };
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
