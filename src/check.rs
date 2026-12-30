//! `shapes --check`: a file, or a workbench, judged and said — in lines or as JSON.
//!
//! Nothing is judged here. A diagram's own findings are `ontology::emit::findings` and
//! `reference_findings`; what two diagrams of a workbench say against each other is
//! `Registry::disagreements`, and
//! `Registry::drift` where a diagram draws a thing otherwise than the workbench's registry
//! says; what a tab's review does not hold to is
//! `ontology::review::judge`, asked with the lines the tab's diagrams were just given, so
//! a review is held to the check it is a review of; what a folder's review of its
//! portfolio does not hold to is `ontology::review::judge_portfolio`. This module puts the two side by side and keeps them apart,
//! because they are findings of two different things: one is a file's, and is put right in
//! that file; the other is the workbench's, and no one file has it.
//!
//! They were once printed in one run — every file under its name, and then the
//! disagreements straight after the last file's lines under a heading no wider than a
//! file's. A reader, and a script that grouped lines by the last `name.json:` it had seen,
//! took the workbench's findings for the last file's, and went looking in a diagram that
//! drew none of it. So the workbench's findings are a block of their own after an empty
//! line, each file that is party to one says so under its own name and no other file does,
//! and the last line says how many of each there were.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::model::{Decision, Document};
use crate::ontology::review;
use crate::ontology::emit::{self, Finding};
use crate::registry::{self, Disagreement, Drift, CONTRADICTED, DRIFTED};
use crate::persistence;

/// One layer of a tab, checked: its lines as they are printed, and the same as findings.
struct Layer {
    name: String,
    /// `emit::report` and then `emit::references`: the layer's lines.
    lines: String,
    findings: Vec<Finding>,
    /// What the workbench's catalogue of standards asks of the layer's shapes and they
    /// do not have (`standards::gaps`): each is among `findings` too, by its line.
    gaps: Vec<crate::standards::Gap>,
}

struct Tab {
    name: String,
    layers: Vec<Layer>,
    /// What the tab's review does not hold to, each as it is printed and by its rule's
    /// name. Empty for a tab nobody has reviewed.
    review: Vec<Finding>,
    /// The tab's review, where one is begun: its decision, and the decision its
    /// findings as weighed are those of.
    reviewed: Option<(Decision, Option<Decision>)>,
    /// Whether the tab has more layers than one, and so says which each is.
    layered: bool,
    /// The lines a finding of the tab's review has accepted, while the acceptance
    /// stands: listed, said to be accepted, and not what makes a file unclean.
    accepted: std::collections::BTreeMap<String, crate::model::Accepted>,
}

/// One file, checked.
struct File {
    path: PathBuf,
    /// As it is printed: from the workbench's root, or as it was typed.
    shown: String,
    /// Why it would not open. A file that will not open is not clean.
    error: Option<String>,
    tabs: Vec<Tab>,
    /// The shapes this file draws in a box another diagram contradicts, by name.
    party_to: Vec<String>,
}

impl File {
    fn clean(&self) -> bool {
        self.error.is_none() && self.tabs.iter().all(|t| t.review.is_empty() && t.layers.iter().all(|l| l.findings.iter().all(|f| t.accepted.contains_key(&f.line))))
    }
}

/// One folder's review of its portfolio, checked.
struct Portfolio {
    /// The folder as it is printed: from the workbench's root, `.` for the root itself.
    shown: String,
    /// Why its file would not read.
    error: Option<String>,
    /// What the review does not hold to (`review::judge_portfolio`).
    findings: Vec<Finding>,
    /// Its decision, and the decision its findings as weighed are those of.
    reviewed: Option<(Decision, Option<Decision>)>,
}

impl Portfolio {
    fn clean(&self) -> bool {
        self.error.is_none() && self.findings.is_empty()
    }
}

/// The review of the portfolio under `folder`, held to its rules — `None` where the
/// folder keeps none, or one nobody has begun. `registry` is the folder's own, where it
/// is the folder that was asked.
fn check_portfolio(folder: &Path, shown: String, registry: Option<&registry::Registry>, now: &review::Now) -> Option<Portfolio> {
    let kept = match crate::workbench::review_of(folder) {
        Ok(kept) => kept?,
        Err(e) => return Some(Portfolio { shown, error: Some(e), findings: Vec::new(), reviewed: None }),
    };
    let r = &kept.review;
    if !r.in_progress() && r.decision == Decision::Pending {
        return None;
    }
    let findings = review::judge_portfolio(r, &crate::portfolio::under(folder, registry), now).into_iter().map(|p| Finding { kind: p.rule.name, check: p.rule.name, line: p.line_of("portfolio review") }).collect();
    Some(Portfolio { shown, error: None, findings, reviewed: Some((r.decision, review::supports(r, now.today))) })
}

/// What was asked to be checked, checked.
pub struct Checked {
    asked: PathBuf,
    /// A workbench was asked: every file is under its name, and the last line counts.
    folder: bool,
    files: Vec<File>,
    /// The workbench the diagrams were compared in, and what was found — `None` for a
    /// file checked alone, which is compared with nothing.
    between: Option<(PathBuf, Vec<Disagreement>)>,
    /// What the diagrams draw otherwise than the workbench's registry says, a thing
    /// once: all of it for a workbench, what the file is party to for a file checked in
    /// one. The workbench's finding, as what is between diagrams is.
    drift: Vec<Drift>,
    /// Why the registry's record would not read, where it is there and does not.
    record_error: Option<String>,
    /// The reviews of the portfolios under a workbench that was asked: its own, and that
    /// of each folder in it that keeps one. None for a file checked alone.
    portfolios: Vec<Portfolio>,
    /// The catalogue of standards of the workbench the diagrams were checked in: what a
    /// check is said to show, and what is wrong with the catalogue itself. Empty for a
    /// file checked alone, and for a workbench that names no pages.
    catalogue: std::sync::Arc<crate::standards::Catalogue>,
}

fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

fn check_file(path: &Path, shown: String, registry: Option<&registry::Registry>, today: &str) -> File {
    let mut file = File { path: path.to_path_buf(), shown, error: None, tabs: Vec::new(), party_to: Vec::new() };
    let ws = match persistence::load(path) {
        Ok(ws) => ws,
        Err(e) => {
            file.error = Some(e.to_string());
            return file;
        }
    };
    for t in &ws.tabs {
        let mut tab = Tab { name: t.name.clone(), layers: Vec::new(), review: Vec::new(), reviewed: None, layered: t.layers.len() > 1, accepted: crate::standards::accepted_lines(&t.review, today) };
        let all: Vec<&Document> = t.layers.iter().collect();
        let scheme = registry.map(|reg| reg.scheme).unwrap_or_default();
        // What the workbench's standards ask of the tab's shapes, once for the tab: a
        // shape's tier and classification are read across its layers.
        let asked = registry.map(|reg| crate::standards::gaps(&reg.catalogue, &all, &scheme, ws.experimental)).unwrap_or_default();
        // Every layer is checked, and each says which it is: an empty one has nothing
        // wrong with it and nothing worth a line — but a tab of nothing but empty layers
        // still says that it was read.
        let mut drawn: Vec<&Document> = t.layers.iter().filter(|d| !d.elements.is_empty()).collect();
        let none = drawn.is_empty();
        if none {
            drawn.push(t.current());
        }
        for d in drawn {
            // And what it refers to on the other layers: still there, and something its
            // kind may refer to.
            let refs = emit::reference_findings(d, &all);
            let mut findings = emit::findings_in(d, &scheme);
            findings.extend(refs);
            // And, in a workbench, an external system that is an API the workbench has:
            // a line each, after the diagram's own.
            let own: Vec<emit::Finding> = registry
                .map(|reg| registry::own_apis(reg, d))
                .unwrap_or_default()
                .into_iter()
                .map(|(id, api, says)| {
                    let name = d.element(id).map(|e| e.display()).unwrap_or_default();
                    let files = api.seen_paths.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ");
                    emit::Finding { kind: "own api", check: crate::ontology::doc::OWN_API.name, line: format!("own api: {name} is the API {} ({files}) — {says}", api.name) }
                })
                .collect();
            // And what the workbench's standards ask of this layer's shapes, last.
            let gaps: Vec<crate::standards::Gap> = asked.iter().filter(|g| std::ptr::eq(all[g.at], d)).cloned().collect();
            let own = own.into_iter().chain(gaps.iter().map(|g| emit::Finding { kind: "standard", check: crate::ontology::doc::STANDARD.name, line: g.line.clone() })).collect::<Vec<_>>();
            let said: String = own.iter().map(|f| format!("{}\n", f.line)).collect();
            findings.extend(own);
            tab.layers.push(Layer { name: d.metadata.view.name().to_string(), lines: format!("{}{}{said}", emit::report_in(d, &scheme), emit::references(d, &all)), findings, gaps });
        }
        tab.layered &= !none;
        // The tab's review, held to its rules and to the lines just listed: every one is
        // to be carried by a finding, and a finding carries only one that is listed.
        let refused: Vec<String> = tab.layers.iter().flat_map(|l| l.findings.iter().map(|f| f.line.clone())).collect();
        let now = review::Now { today, catalogue: registry.map(|reg| &*reg.catalogue) };
        tab.review = review::judge(&t.review, &all, &refused, &now).into_iter().map(|p| Finding { kind: p.rule.name, check: p.rule.name, line: p.line() }).collect();
        if t.review.in_progress() || t.review.decision != Decision::Pending {
            tab.reviewed = Some((t.review.decision, review::supports(&t.review, today)));
        }
        file.tabs.push(tab);
    }
    file
}

/// Check `path` — a file, or a folder as a workbench. `workbench` is the folder a single
/// file is to be compared in; with a folder it is the folder itself and is not given.
/// `Err` is a request that cannot be carried out, in words.
pub fn run(path: &Path, workbench: Option<&Path>) -> Result<Checked, String> {
    run_on(path, workbench, &crate::blueprint::today())
}

/// The same, on a day that is given: an acceptance stands until its day.
pub fn run_on(path: &Path, workbench: Option<&Path>, today: &str) -> Result<Checked, String> {
    if path.is_dir() {
        if workbench.is_some() {
            return Err(format!("{} is a folder and is checked as a workbench — give --workbench with a file", path.display()));
        }
        let built = registry::build(path);
        let mut files: Vec<File> = registry::diagram_files(path).iter().map(|f| check_file(f, f.strip_prefix(path).unwrap_or(f).display().to_string(), Some(&built), today)).collect();
        let found = built.disagreements();
        for f in &mut files {
            f.party_to = found.iter().filter(|d| d.places.iter().any(|p| p.path == f.path)).map(|d| d.thing.clone()).collect();
        }
        // Each folder's review of its portfolio: the root's against the registry just
        // built, a folder's under it against that folder read as a workbench — the lines
        // its review carries are the ones a check of that folder lists.
        let now = review::Now { today, catalogue: Some(&*built.catalogue) };
        let portfolios = crate::portfolio::folders(path)
            .iter()
            .filter_map(|folder| match folder == path {
                true => check_portfolio(folder, ".".into(), Some(&built), &now),
                false => check_portfolio(folder, crate::blueprint::path_from(path, folder), None, &now),
            })
            .collect();
        return Ok(Checked { asked: path.to_path_buf(), folder: true, files, between: Some((path.to_path_buf(), found)), drift: built.drift(), record_error: built.record_error.clone(), portfolios, catalogue: built.catalogue.clone() });
    }
    // In a workbench the file is read against what the workbench has; alone, against
    // nothing.
    let built = workbench.filter(|root| root.is_dir()).map(registry::build);
    let mut file = check_file(path, path.display().to_string(), built.as_ref(), today);
    let between = match workbench {
        None => None,
        Some(root) => {
            if !root.is_dir() {
                return Err(format!("{} is not a folder — give --workbench the workbench's folder", root.display()));
            }
            if !registry::diagram_files(root).iter().any(|f| same_file(f, path)) {
                return Err(format!("{} is not a diagram of the workbench {} — give the folder it is in, or check the file without --workbench", path.display(), root.display()));
            }
            // Only what this file is party to: the rest is another file's to put right.
            let found: Vec<Disagreement> = built.as_ref().map(|reg| reg.disagreements()).unwrap_or_default().into_iter().filter(|d| d.places.iter().any(|p| same_file(&p.path, path))).collect();
            file.party_to = found.iter().map(|d| d.thing.clone()).collect();
            Some((root.to_path_buf(), found))
        }
    };
    // Of what the registry says otherwise, only what this file draws.
    let drift = match (&between, &built) {
        (Some(_), Some(reg)) => reg.drift().into_iter().filter(|d| d.places.iter().any(|(p, _)| same_file(p, path))).collect(),
        _ => Vec::new(),
    };
    let record_error = built.as_ref().and_then(|reg| reg.record_error.clone());
    let catalogue = built.as_ref().map(|reg| reg.catalogue.clone()).unwrap_or_default();
    Ok(Checked { asked: path.to_path_buf(), folder: false, files: vec![file], between, drift, record_error, portfolios: Vec::new(), catalogue })
}

impl Checked {
    /// Nothing refused in any file, nothing two diagrams say against each other, and
    /// nothing drawn otherwise than the registry says.
    pub fn clean(&self) -> bool {
        self.files.iter().all(File::clean) && self.between.as_ref().is_none_or(|(_, found)| found.is_empty()) && self.drift.is_empty() && self.record_error.is_none() && self.portfolios.iter().all(Portfolio::clean) && self.catalogue.problems.is_empty()
    }

    /// A place as it is written: the file from the workbench's root, the tab where the
    /// file has more than one, and the layer.
    fn place(&self, root: &Path, p: &registry::Place, tabs: &HashMap<PathBuf, usize>) -> (String, Option<String>) {
        let file = p.path.strip_prefix(root).unwrap_or(&p.path).display().to_string();
        let tab = (tabs.get(&p.path).copied().unwrap_or(1) > 1).then(|| p.tab.clone());
        (file, tab)
    }

    /// How many tabs each file a disagreement names has: a tab is named only where there
    /// is another it could be.
    fn tab_counts(&self, found: &[Disagreement]) -> HashMap<PathBuf, usize> {
        let mut out = HashMap::new();
        for p in found.iter().flat_map(|d| &d.places) {
            out.entry(p.path.clone()).or_insert_with(|| match self.files.iter().find(|f| f.path == p.path) {
                Some(f) => f.tabs.len(),
                None => persistence::load(&p.path).map_or(1, |ws| ws.tabs.len()),
            });
        }
        out
    }

    /// The report in lines, as `--check` prints it.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for f in &self.files {
            if self.folder {
                out.push_str(&format!("{}:\n", f.shown));
            }
            if let Some(e) = &f.error {
                out.push_str(&format!("{}: {e}\n", f.shown));
            }
            for t in &f.tabs {
                if f.tabs.len() > 1 {
                    out.push_str(&format!("tab {}:\n", t.name));
                }
                for l in &t.layers {
                    if t.layered {
                        out.push_str(&format!("{}:\n", l.name));
                    }
                    // A line a finding of the review has accepted is still listed, and
                    // says under it who accepted it and until when.
                    for line in l.lines.lines() {
                        out.push_str(&format!("{line}\n"));
                        if let Some(a) = t.accepted.get(line) {
                            out.push_str(&format!("  accepted by {} until {} — {}\n", a.by, a.until, a.why));
                        }
                    }
                }
                // A draft says which decision its findings are those of; then what the
                // review does not hold to, a line each.
                if let Some((Decision::Pending, Some(supported))) = t.reviewed {
                    out.push_str(&format!("review: no decision — the findings as weighed are those of a review that is {}\n", supported.name()));
                }
                for f in &t.review {
                    out.push_str(&format!("{}\n", f.line));
                }
            }
            if self.folder && !f.party_to.is_empty() {
                out.push_str(&format!("between diagrams: {} — listed at the end, under between diagrams\n", f.party_to.join(", ")));
            }
        }
        match &self.between {
            None => out.push_str(&format!("not compared with other diagrams — shapes --check {} --workbench <folder> compares it\n", self.asked.display())),
            Some((root, found)) if found.is_empty() => {
                if !self.folder {
                    out.push_str(&format!("between diagrams of {}: nothing another diagram contradicts\n", root.display()));
                }
            }
            Some((root, found)) => {
                let tabs = self.tab_counts(found);
                out.push_str(&format!("\nbetween diagrams of {}:\n", root.display()));
                for d in found {
                    out.push_str(&format!("{}\n", d.line()));
                    for p in &d.places {
                        let (file, tab) = self.place(root, p, &tabs);
                        let tab = tab.map(|t| format!(", tab {t}")).unwrap_or_default();
                        out.push_str(&format!("  in {} — {file}{tab}, {}\n", p.boundary, p.layer));
                    }
                }
                out.push_str(&format!("  {CONTRADICTED}\n"));
            }
        }
        // What is drawn otherwise than the registry says: a block of its own, the thing
        // once and under it each file with what its shape differs in.
        if let Some((root, _)) = self.between.as_ref().filter(|_| !self.drift.is_empty() || self.record_error.is_some()) {
            out.push_str(&format!("\nregistry of {}:\n", root.display()));
            if let Some(e) = &self.record_error {
                out.push_str(&format!("registry: {e}\n"));
            }
            for d in &self.drift {
                out.push_str(&format!("{}\n", d.line(root)));
                for (path, differs) in &d.places {
                    out.push_str(&format!("  {} — {}\n", path.strip_prefix(root).unwrap_or(path).display(), differs.join(", ")));
                }
            }
            if !self.drift.is_empty() {
                out.push_str(&format!("  {DRIFTED}\n"));
            }
        }
        // What is wrong with the workbench's catalogue of standards itself: a block of
        // its own — it is put right in a page, or in the file that names the pages.
        if let Some((root, _)) = self.between.as_ref().filter(|_| !self.catalogue.problems.is_empty()) {
            out.push_str(&format!("\nstandards of {}:\n", root.display()));
            for p in &self.catalogue.problems {
                out.push_str(&format!("standards: {p}\n"));
            }
        }
        // A folder's review of its portfolio: a block of its own, as what is between
        // diagrams is — it is no one file's.
        for p in &self.portfolios {
            out.push_str(&format!("\nportfolio review of {}:\n", p.shown));
            if let Some(e) = &p.error {
                out.push_str(&format!("{e}\n"));
            }
            if let Some((Decision::Pending, Some(supported))) = p.reviewed {
                out.push_str(&format!("portfolio review: no decision — the findings as weighed are those of a review that is {}\n", supported.name()));
            }
            for f in &p.findings {
                out.push_str(&format!("{}\n", f.line));
            }
            if p.clean() {
                out.push_str("portfolio review: nothing the rules refuse\n");
            }
        }
        if self.folder {
            let refused = self.files.iter().filter(|f| !f.clean()).count();
            let between = self.between.as_ref().map_or(0, |(_, found)| found.len());
            let files = |n: usize| format!("{n} file{}", if n == 1 { "" } else { "s" });
            out.push('\n');
            if self.clean() {
                out.push_str(&format!("ok: {}, nothing the rules refuse\n", files(self.files.len())));
            } else {
                // The portfolios' reviews are counted only where one is refused: a workbench
                // with none says what it always said.
                let reviews = match self.portfolios.iter().filter(|p| !p.clean()).count() {
                    0 => String::new(),
                    1 => ", 1 portfolio review".to_string(),
                    n => format!(", {n} portfolio reviews"),
                };
                // And what the registry says otherwise of, likewise only where there is some.
                let drawn = match self.drift.len() {
                    0 => String::new(),
                    1 => ", 1 shape drawn differently from the registry".to_string(),
                    n => format!(", {n} shapes drawn differently from the registry"),
                };
                out.push_str(&format!("refused: {refused} of {}, {between} shape{} between diagrams{drawn}{reviews}\n", files(self.files.len()), if between == 1 { "" } else { "s" }));
            }
        }
        out
    }

    /// The same as JSON, for a script: every finding with its scope — `file` for one that
    /// is put right in the file it is listed under, `review` for one that is put right in
    /// a tab's review, `workbench` for one that no one file has (under `between_diagrams`, and under `registry` a shape drawn otherwise than the registry says), `portfolio` for one that
    /// is put right in a folder's review of its portfolio. Every object is a sorted map, as `--ontology`'s are, so the same workbench is
    /// the same bytes.
    pub fn json(&self) -> Value {
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|f| {
                let mut findings = Vec::new();
                let mut reviews = Vec::new();
                for t in &f.tabs {
                    for l in &t.layers {
                        findings.extend(l.findings.iter().map(|x| {
                            let mut one = json!({ "scope": "file", "tab": t.name, "layer": l.name, "kind": x.kind, "check": x.check, "says": x.line });
                            // Of a standard: the entry that asks, and what a finding of
                            // it weighs to begin with. Of the app's own check: the
                            // entries of the catalogue that check is said to show.
                            match l.gaps.iter().find(|g| g.line == x.line) {
                                Some(g) => {
                                    one["cites"] = json!([g.entry]);
                                    one["weight"] = json!(g.weight.name());
                                }
                                None => {
                                    let keeps = self.catalogue.shown_by(x.check);
                                    if !keeps.is_empty() {
                                        one["keeps"] = json!(keeps);
                                    }
                                }
                            }
                            if let Some(a) = t.accepted.get(&x.line) {
                                one["accepted"] = json!({ "by": a.by, "until": a.until, "why": a.why });
                            }
                            one
                        }));
                    }
                    findings.extend(t.review.iter().map(|x| json!({ "scope": "review", "tab": t.name, "layer": null, "kind": x.kind, "check": x.check, "says": x.line })));
                    if let Some((decision, supported)) = t.reviewed {
                        reviews.push(json!({ "tab": t.name, "decision": decision.name(), "findings_support": supported.map(Decision::name) }));
                    }
                }
                json!({ "file": f.shown, "clean": f.clean(), "error": f.error, "findings": findings, "reviews": reviews, "between_diagrams": f.party_to })
            })
            .collect();
        let between = self.between.as_ref().map(|(root, found)| {
            let tabs = self.tab_counts(found);
            found
                .iter()
                .map(|d| {
                    let places: Vec<Value> = d
                        .places
                        .iter()
                        .map(|p| {
                            let (file, _) = self.place(root, p, &tabs);
                            json!({ "box": p.boundary, "file": file, "tab": p.tab, "layer": p.layer })
                        })
                        .collect();
                    json!({ "scope": "workbench", "kind": "position", "shape": d.thing, "says": d.line(), "places": places, "why": CONTRADICTED })
                })
                .collect::<Vec<Value>>()
        });
        let registry: Option<Vec<Value>> = self.between.as_ref().map(|(root, _)| {
            self.drift
                .iter()
                .map(|d| {
                    let places: Vec<Value> = d.places.iter().map(|(path, differs)| json!({ "file": path.strip_prefix(root).unwrap_or(path).display().to_string(), "differs_in": differs })).collect();
                    json!({ "scope": "workbench", "kind": "drawn differently", "shape": d.name, "shape_kind": d.key.kind.slug(), "says": d.line(root), "places": places, "why": DRIFTED })
                })
                .collect()
        });
        let portfolios: Vec<Value> = self
            .portfolios
            .iter()
            .map(|p| {
                let findings: Vec<Value> = p.findings.iter().map(|x| json!({ "scope": "portfolio", "kind": x.kind, "says": x.line })).collect();
                json!({ "folder": p.shown, "clean": p.clean(), "error": p.error, "decision": p.reviewed.map(|(d, _)| d.name()), "findings_support": p.reviewed.and_then(|(_, s)| s).map(Decision::name), "findings": findings })
            })
            .collect();
        json!({
            "checked": self.asked.display().to_string(),
            "portfolio_reviews": portfolios,
            "workbench": self.between.as_ref().map(|(root, _)| root.display().to_string()),
            "clean": self.clean(),
            "files": files,
            "between_diagrams": between,
            "registry": registry,
            "registry_error": self.record_error,
            "standards": (!self.catalogue.is_empty()).then(|| json!({ "revision": self.catalogue.revision, "entries": self.catalogue.entries.len(), "problems": self.catalogue.problems })),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Workspace;
    use crate::ontology::{ShapeKind, View};

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("shapes-check-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// A file of one infrastructure diagram: an account, and in it a region with a node in
    /// the region — or with `account` none, the region and the node alone.
    fn estate(path: &Path, account: Option<&str>, region: &str) {
        let mut doc = Document::on(View::Infrastructure);
        let mut boxed = |kind, name: &str, (x, y, w, h): (f64, f64, f64, f64)| {
            let id = doc.add(kind, name, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        };
        if let Some(account) = account {
            boxed(ShapeKind::Account, account, (0.0, 0.0, 120.0, 40.0));
        }
        boxed(ShapeKind::Location, region, (6.0, 6.0, 60.0, 24.0));
        boxed(ShapeKind::Node, "worker", (12.0, 12.0, 16.0, 5.0));
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    /// A file of one business diagram: a role's lane with a task in it.
    fn lane(path: &Path, role: &str, task: &str) {
        let mut doc = Document::on(View::Business);
        let mut boxed = |kind, name: &str, (x, y, w, h): (f64, f64, f64, f64)| {
            let id = doc.add(kind, name, x, y);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        };
        boxed(ShapeKind::Role, role, (4.0, 4.0, 100.0, 10.0));
        boxed(ShapeKind::Task, task, (8.0, 7.0, 16.0, 5.0));
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    /// A workbench whose catalogue asks every database for its backup, and a file of one
    /// infrastructure diagram with a database that says none — reviewed as `review` says.
    fn held_to_a_standard(tag: &str, review: crate::model::Review) -> (PathBuf, PathBuf) {
        let root = tmp(tag);
        std::fs::write(root.join(crate::standards::PAGES), "# the pages\nstandards.md\n").unwrap();
        std::fs::write(root.join("standards.md"), "# Standards\n\n#### REL5. Backups are kept apart\n\n- **Standard:** A database has a backup.\n- **Requires:** database says backup\n\n#### D2. Every entity is identified\n\n- **Statement:** Every entity has a key.\n- **Check:** primary key\n").unwrap();
        let mut doc = Document::on(View::Infrastructure);
        let db = doc.add(ShapeKind::Database, "orders-pg", 0.0, 0.0);
        doc.element_mut(db).unwrap().facts.insert("engine".into(), "postgresql".into());
        let mut ws = Workspace::single("t".into(), doc);
        ws.tabs[0].review = review;
        let file = root.join("orders.json");
        persistence::save(&ws, &file).unwrap();
        (root, file)
    }

    const GAP: &str = "standard REL5: orders-pg says no backup — Backups are kept apart (asked of database says backup)";

    #[test]
    fn a_shape_that_lacks_what_a_standard_asks_is_listed_with_the_entry_and_a_weight() {
        let (root, file) = held_to_a_standard("standard", Default::default());
        let checked = run_on(&file, Some(&root), "2026-12-30").unwrap();
        assert!(!checked.clean());
        assert!(checked.text().contains(&format!("{GAP}\n")), "{}", checked.text());
        let j = checked.json();
        let found = &j["files"][0]["findings"][0];
        assert_eq!((found["kind"].as_str(), found["check"].as_str(), found["says"].as_str(), found["weight"].as_str()), (Some("standard"), Some("standard"), Some(GAP), Some("should")), "{found}");
        assert_eq!(found["cites"], json!(["REL5"]));
        assert_eq!((j["standards"]["entries"].as_u64(), j["standards"]["problems"].as_array().map(Vec::len)), (Some(2), Some(0)));
        // Alone, a file is held to no workbench's standards.
        assert!(run_on(&file, None, "2026-12-30").unwrap().clean());
        // A proposal is held to it more firmly.
        let mut ws = persistence::load(&file).unwrap();
        ws.experimental = true;
        persistence::save(&ws, &file).unwrap();
        assert_eq!(run_on(&file, Some(&root), "2026-12-30").unwrap().json()["files"][0]["findings"][0]["weight"], "must");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_accepted_deviation_is_listed_and_said_to_be_accepted_and_the_file_is_clean_until_its_day() {
        use crate::model::{Accepted, Finding as Found, Recommendation, Review, Weight};
        let finding = Found { weight: Weight::Must, check: GAP.into(), cites: vec!["REL5".into()], accepted: Some(Accepted { by: "R. E. Viewer".into(), until: "2027-06-30".into(), why: "Replaced in the spring.".into() }), ..Found::from("The orders database has no backup.") };
        let review = Review { reviewer: "R. E. Viewer".into(), summary: "One database.".into(), findings: vec![finding], recommendations: vec![Recommendation { says: "Set up the backup.".into(), answers: vec![1] }], ..Review::default() };
        let (root, file) = held_to_a_standard("accepted", review);
        let checked = run_on(&file, Some(&root), "2026-12-30").unwrap();
        assert!(checked.clean(), "{}", checked.text());
        assert!(checked.text().contains(&format!("{GAP}\n  accepted by R. E. Viewer until 2027-06-30 — Replaced in the spring.\n")), "{}", checked.text());
        assert!(checked.text().contains("those of a review that is approved with conditions"), "{}", checked.text());
        assert_eq!(checked.json()["files"][0]["findings"][0]["accepted"]["until"], "2027-06-30");
        // The day after its last, it is a problem again and the review says so.
        let later = run_on(&file, Some(&root), "2027-07-01").unwrap();
        assert!(!later.clean());
        assert!(later.text().contains(&format!("review: finding 1 {}", review::LAPSED.says)), "{}", later.text());
        assert!(!later.text().contains("accepted by"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_wrong_with_a_catalogue_is_the_workbenchs_and_a_check_names_the_entries_it_shows() {
        let (root, _) = held_to_a_standard("catalogue", Default::default());
        std::fs::write(root.join(crate::standards::PAGES), "standards.md\ngone.md\n").unwrap();
        let mut doc = Document::on(View::Data);
        let entity = doc.add(ShapeKind::Entity, "Order", 0.0, 0.0);
        doc.element_mut(entity).unwrap().properties.push(crate::model::Property::new("placed"));
        persistence::save(&Workspace::single("t".into(), doc), &root.join("data.json")).unwrap();
        let checked = run_on(&root, None, "2026-12-30").unwrap();
        assert!(checked.text().contains(&format!("\nstandards of {}:\nstandards: gone.md is listed in standards.pages", root.display())), "{}", checked.text());
        let j = checked.json();
        let keyless = j["files"].as_array().unwrap().iter().flat_map(|f| f["findings"].as_array().unwrap().clone()).find(|f| f["check"] == "primary key").expect("the entity has no key");
        assert_eq!(keyless["keeps"], json!(["D2"]), "{keyless}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_region_two_accounts_use_is_no_disagreement_between_their_diagrams() {
        let root = tmp("region");
        estate(&root.join("estates.json"), Some("AWS Account"), "us-east-2 (Ohio)");
        estate(&root.join("zamboni.json"), Some("Zamboni prod account"), "us-east-2 (Ohio)");
        estate(&root.join("janus.json"), None, "us-east-2 (Ohio)");
        let checked = run(&root, None).unwrap();
        assert!(checked.clean(), "{}", checked.text());
        assert!(checked.text().ends_with("\nok: 3 files, nothing the rules refuse\n"), "{}", checked.text());
        assert!(!checked.text().contains("between diagrams"));
    }

    #[test]
    fn what_two_diagrams_say_against_each_other_is_a_block_of_its_own_and_only_their_files_name_it() {
        let root = tmp("between");
        lane(&root.join("a.json"), "Clerk", "File");
        lane(&root.join("b.json"), "Approver", "File");
        // The last file checked, and no party to it: the one the findings were once read as.
        lane(&root.join("c.json"), "Auditor", "Audit");
        let checked = run(&root, None).unwrap();
        assert!(!checked.clean());
        let text = checked.text();
        // A file of five layers says which each of its lines is on.
        let ok = "business:\nok: 2 elements, 0 relations, nothing the rules refuse\n";
        let party = "between diagrams: File — listed at the end, under between diagrams\n";
        let expected = format!(
            "a.json:\n{ok}{party}b.json:\n{ok}{party}c.json:\n{ok}\nbetween diagrams of {}:\nposition: File is drawn in Clerk and in Approver\n  in Clerk — a.json, business\n  in Approver — b.json, business\n  {CONTRADICTED}\n\nrefused: 0 of 3 files, 1 shape between diagrams\n",
            root.display()
        );
        assert_eq!(text, expected);

        // As JSON the two scopes are two lists, and the file that is no party names nothing.
        let j = checked.json();
        assert_eq!(j["clean"], false);
        assert_eq!(j["between_diagrams"][0]["scope"], "workbench");
        assert_eq!(j["between_diagrams"][0]["shape"], "File");
        assert_eq!(j["between_diagrams"][0]["places"][1], json!({ "box": "Approver", "file": "b.json", "tab": "t", "layer": "business" }));
        assert_eq!(j["files"][0]["between_diagrams"], json!(["File"]));
        assert_eq!(j["files"][2], json!({ "file": "c.json", "clean": true, "error": null, "findings": [], "reviews": [], "between_diagrams": [] }));
        // The same workbench is the same bytes.
        assert_eq!(serde_json::to_string(&j).unwrap(), serde_json::to_string(&run(&root, None).unwrap().json()).unwrap());
    }

    #[test]
    fn a_folder_s_review_of_its_portfolio_is_held_to_its_rules_in_a_block_of_its_own() {
        use crate::model::{Finding as Found, PortfolioReview, Recommendation, Review, Weight};
        let root = tmp("portfolio");
        lane(&root.join("a.json"), "Clerk", "File");
        lane(&root.join("b.json"), "Approver", "File");
        std::fs::create_dir_all(root.join("team")).unwrap();
        lane(&root.join("team").join("c.json"), "Auditor", "Audit");
        // Nobody has reviewed either folder: nothing is said of a review.
        let none = run(&root, None).unwrap();
        assert!(!none.text().contains("portfolio review") && none.json()["portfolio_reviews"] == json!([]));
        let between = "position: File is drawn in Clerk and in Approver".to_string();
        assert!(none.text().contains(&format!("{between}\n")), "{}", none.text());
        assert_eq!(none.json()["between_diagrams"][0]["says"], between);

        // A draft that carries nothing: the line between the diagrams is to be carried.
        let keep = |folder: &Path, review: Review| crate::workbench::save_review(folder, &PortfolioReview { review, ..Default::default() }).unwrap();
        keep(&root, Review { drafted_by: "a model".into(), findings: vec!["The clerk files.".into()], ..Review::default() });
        let checked = run(&root, None).unwrap();
        let text = checked.text();
        assert!(text.contains("\nportfolio review of .:\n"), "{text}");
        assert!(text.contains(&format!("portfolio review: finding 1 {}\n", review::WEIGHED.says)), "{text}");
        assert!(text.contains(&format!("portfolio review: {} — {between}\n", review::CARRIED_BETWEEN.says)), "{text}");
        assert!(text.ends_with("refused: 0 of 3 files, 1 shape between diagrams, 1 portfolio review\n"), "{text}");
        let j = checked.json();
        assert_eq!((j["portfolio_reviews"][0]["folder"].as_str(), j["portfolio_reviews"][0]["decision"].as_str(), j["portfolio_reviews"][0]["clean"].as_bool()), (Some("."), Some("pending"), Some(false)));
        let kinds: Vec<&str> = j["portfolio_reviews"][0]["findings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["weighed", "carried between"]);
        assert_eq!(j["portfolio_reviews"][0]["findings"][0]["scope"], "portfolio");

        // The draft as the steps have it: nothing listed, and it says what it supports.
        let good = Review {
            drafted_by: "a model".into(),
            findings: vec![Found { weight: Weight::Must, files: vec!["a.json".into(), "b.json".into()], check: between.clone(), ..Found::from("File is in two lanes.") }],
            recommendations: vec![Recommendation { says: "Move File into one lane in both.".into(), answers: vec![1] }],
            ..Review::default()
        };
        keep(&root, good.clone());
        let text = run(&root, None).unwrap().text();
        assert!(text.contains("portfolio review of .:\nportfolio review: no decision — the findings as weighed are those of a review that is not approved\nportfolio review: nothing the rules refuse\n"), "{text}");
        assert!(text.ends_with("refused: 0 of 3 files, 1 shape between diagrams\n"), "{text}");

        // A decision written into the file has no digest; and one that approves is asked
        // for the diagrams' own reviews. A folder under the root has its review judged
        // against what a check of that folder lists.
        keep(&root.join("team"), Review { decision: Decision::Approved, ..Review::default() });
        let checked = run(&root, None).unwrap();
        let text = checked.text();
        assert!(text.contains(&format!("\nportfolio review of team:\nportfolio review: the decision {}\nportfolio review: c.json {}\n", review::PORTFOLIO_SEALED.says, review::REVIEWED.says)), "{text}");
        assert_eq!(checked.json()["portfolio_reviews"][1]["folder"], "team");
        // The same workbench is the same bytes.
        assert_eq!(serde_json::to_string(&checked.json()).unwrap(), serde_json::to_string(&run(&root, None).unwrap().json()).unwrap());
        // A file checked alone is not held to its folder's review.
        assert!(!run(&root.join("a.json"), Some(&root)).unwrap().text().contains("portfolio review"));
    }

    #[test]
    fn a_file_checked_alone_says_it_was_not_compared_and_in_its_workbench_lists_only_its_own() {
        let root = tmp("alone");
        lane(&root.join("a.json"), "Clerk", "File");
        lane(&root.join("b.json"), "Approver", "File");
        lane(&root.join("c.json"), "Auditor", "Audit");
        let a = root.join("a.json");
        let alone = run(&a, None).unwrap();
        assert!(alone.clean());
        assert!(alone.text().ends_with(&format!("not compared with other diagrams — shapes --check {} --workbench <folder> compares it\n", a.display())), "{}", alone.text());
        assert_eq!(alone.json()["between_diagrams"], Value::Null);

        let within = run(&a, Some(&root)).unwrap();
        assert!(!within.clean());
        assert!(within.text().contains("position: File is drawn in Clerk and in Approver\n  in Clerk — a.json, business\n  in Approver — b.json, business\n"), "{}", within.text());
        // A file no other contradicts is clean in its workbench, and says it was compared.
        let c = run(&root.join("c.json"), Some(&root)).unwrap();
        assert!(c.clean());
        assert!(c.text().ends_with(&format!("between diagrams of {}: nothing another diagram contradicts\n", root.display())), "{}", c.text());
        // A file that is not the workbench's cannot be compared in it.
        let other = tmp("alone-elsewhere");
        lane(&other.join("d.json"), "Clerk", "File");
        assert!(run(&other.join("d.json"), Some(&root)).is_err_and(|e| e.contains("is not a diagram of the workbench")));
        assert!(run(&root, Some(&root)).is_err());
    }

    #[test]
    fn a_draft_of_a_review_is_held_to_its_rules_and_to_the_lines_the_check_lists() {
        use crate::model::{Finding as Found, Recommendation, Ref, Review, Weight};
        use crate::ontology::{Layer as On, RelationKind};
        let root = tmp("review");
        let path = root.join("a.json");
        // A relationship is the data layer's line, drawn here on the infrastructure: one
        // line of the check.
        let mut doc = Document::on(View::Infrastructure);
        let node = doc.add(ShapeKind::Node, "worker", 0.0, 0.0);
        let other = doc.add(ShapeKind::Storage, "bucket", 40.0, 0.0);
        doc.connect(RelationKind::Identifying, node, other).unwrap();
        let listed = emit::findings(&doc);
        assert_eq!(listed.len(), 1, "the fixture has one line the rules refuse");
        let line = listed[0].line.clone();
        let mut ws = Workspace::single("t".into(), doc);
        let save = |ws: &Workspace| persistence::save(ws, &path).unwrap();

        // Nobody has reviewed it: the review says nothing.
        save(&ws);
        assert!(!run(&path, None).unwrap().text().contains("review:"));

        // A draft that says a thing and no more: not weighed, and the line not carried.
        ws.tabs[0].review = Review { drafted_by: "a model".into(), findings: vec!["The worker is alone.".into()], ..Review::default() };
        save(&ws);
        let checked = run(&path, None).unwrap();
        let text = checked.text();
        assert!(text.contains("review: finding 1 has no weight — set its weight to must, should or note\n"), "{text}");
        assert!(text.contains(&format!("review: {} — {line}\n", review::CARRIED.says)), "{text}");
        let j = checked.json();
        let of_review: Vec<&Value> = j["files"][0]["findings"].as_array().unwrap().iter().filter(|f| f["scope"] == "review").collect();
        assert_eq!(of_review.len(), 2);
        assert_eq!((of_review[0]["kind"].as_str(), of_review[0]["tab"].as_str()), (Some("weighed"), Some("t")));
        assert_eq!(j["files"][0]["reviews"], json!([{ "tab": "t", "decision": "pending", "findings_support": null }]));

        // The draft as the rules have it: only the diagram's own line is left, and the
        // check says which decision the findings are those of.
        ws.tabs[0].review.findings = vec![
            Found { says: "The relationship is a line of the data layer.".into(), weight: Weight::Must, about: vec![Ref { layer: On::Infrastructure, id: node }], check: line.clone(), ..Found::default() },
            Found { weight: Weight::Note, ..Found::from("The worker is named for what it does.") },
        ];
        ws.tabs[0].review.recommendations = vec![Recommendation { says: "Draw a network link.".into(), answers: vec![1] }];
        save(&ws);
        let checked = run(&path, None).unwrap();
        let text = checked.text();
        assert_eq!(text.matches("review:").count(), 1, "{text}");
        assert!(text.contains("review: no decision — the findings as weighed are those of a review that is not approved\n"), "{text}");
        assert_eq!(checked.json()["files"][0]["reviews"][0]["findings_support"], "not approved");
        assert!(!checked.clean(), "the diagram's own line is still refused");

        // A decision written into the file was not entered in the app.
        ws.tabs[0].review.decision = Decision::Rejected;
        save(&ws);
        assert!(run(&path, None).unwrap().text().contains("review: the decision has no digest of the drawings"));
    }

    #[test]
    fn a_file_that_will_not_open_is_said_and_is_not_clean() {
        let root = tmp("broken");
        std::fs::write(root.join("x.json"), "{ not a diagram").unwrap();
        let checked = run(&root.join("x.json"), None).unwrap();
        assert!(!checked.clean());
        assert!(checked.json()["files"][0]["error"].is_string());
    }

    /// A file of one application diagram: a system, saying who owns it.
    fn system(path: &Path, name: &str, owner: &str) {
        let mut doc = Document::on(View::Application);
        let id = doc.add(ShapeKind::System, name, 0.0, 0.0);
        doc.element_mut(id).unwrap().facts.insert("owner".into(), owner.into());
        persistence::save(&Workspace::single("t".into(), doc), path).unwrap();
    }

    #[test]
    fn a_shape_drawn_otherwise_than_the_registry_says_is_the_workbench_s_finding_and_listed_once() {
        let root = tmp("registry");
        system(&root.join("a.json"), "Encore", "platform");
        system(&root.join("b.json"), "Encore", "payments");
        system(&root.join("c.json"), "Encore", "payments");
        let checked = run(&root, None).unwrap();
        let text = checked.text();
        assert!(!checked.clean(), "{text}");
        let block = format!("\nregistry of {}:\nregistry: Encore (System) is drawn differently in b.json, c.json\n  b.json — facts\n  c.json — facts\n  {DRIFTED}\n", root.display());
        assert!(text.contains(&block), "{text}");
        assert!(text.ends_with("\nrefused: 0 of 3 files, 0 shapes between diagrams, 1 shape drawn differently from the registry\n"), "{text}");
        let json = checked.json();
        assert_eq!((json["registry"][0]["shape"].as_str(), json["registry"][0]["places"][1]["file"].as_str(), json["registry"][0]["scope"].as_str()), (Some("Encore"), Some("c.json"), Some("workbench")));

        // A file checked in the workbench is told of what it draws, and of nothing else.
        let one = |file: &str| run(&root.join(file), Some(&root)).unwrap();
        assert!(one("a.json").clean(), "{}", one("a.json").text());
        assert!(!one("b.json").clean() && one("b.json").text().contains("registry: Encore (System) is drawn differently in b.json, c.json"));

        // The registry made to say what the two say, it is the one that is out of date.
        let mut reg = registry::build(&root);
        let payments = persistence::load(&root.join("b.json")).unwrap().tabs[0].layers.iter().flat_map(|d| &d.elements).next().unwrap().clone();
        assert!(reg.set(&registry::Key::of(&payments), &registry::Said::of(&payments)));
        registry::Record::of(&reg).save(&root, &reg.record_disk).unwrap();
        let text = run(&root, None).unwrap().text();
        assert!(text.contains("registry: Encore (System) is drawn differently in a.json\n  a.json — facts\n"), "{text}");
    }
}
