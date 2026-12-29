//! A portfolio: every diagram under a folder, exported together.
//!
//! A folder of a workbench is a body of work — the landing zone, a system's audit pack —
//! and is handed on whole. Exporting it writes every sheet of every diagram under the
//! folder into one new folder named after it, each numbered as evidence: `3 of 12`, on the
//! sheet and at the front of its file's name, so that the files sort in the order they
//! are counted and a sheet lifted out of the set still says which it was and of how many.
//!
//! What is exported is what is on disk. A sheet is a layer with anything drawn, as it is
//! for one tab's export (`App::export_now`); a diagram with nothing drawn is no evidence
//! and is left out, and so is a file that does not open — it is counted, and said.
//!
//! A folder may keep a review of its portfolio (`model::PortfolioReview`, in
//! `workbench::REVIEW`): of every diagram under it, as one body of work. Where it is to
//! be exported it is the last sheet of the set. [`under`] is what such a review is held
//! to, and [`folders`] where one may be kept.

use std::path::{Path, PathBuf};

use crate::blueprint::{self, Stamp};
use crate::export::{self, Format, Options};
use crate::model::Workspace;
use crate::workbench::{self, Node};

/// What was written, to say.
#[derive(Debug, PartialEq)]
pub struct Written {
    /// The folder the sheets are in.
    pub folder: PathBuf,
    pub sheets: usize,
    /// How many files they are in: as many as the sheets, unless they were collated.
    pub files: usize,
    /// How many diagram files they came from.
    pub diagrams: usize,
    /// Files under the folder that would not open, by name.
    pub unread: Vec<String>,
}

/// Every diagram file under `folder`, in the workbench's own order: at each level its
/// folders first, then its files, both by name.
pub fn diagrams(folder: &Path) -> Vec<PathBuf> {
    fn walk(nodes: &[Node], out: &mut Vec<PathBuf>) {
        // A folder's own diagrams before those of the folders in it: the order they are read in.
        for n in nodes {
            if let Node::Diagram { path, .. } = n {
                out.push(path.clone());
            }
        }
        for n in nodes {
            if let Node::Folder { children, .. } = n {
                walk(children, out);
            }
        }
    }
    let mut out = Vec::new();
    // Of the folders in the workbench's portfolio: one taken out of it is not exported.
    walk(&workbench::scan_portfolio(folder), &mut out);
    // Nor is a diagram a review did not approve: it is listed apart in the workbench, and
    // is no part of what the workbench puts forward. A file that will not open is left
    // in, to be said to be unread where it is exported.
    out.retain(|path| !crate::persistence::load(path).is_ok_and(|ws| ws.not_approved()));
    out
}

/// What is under `folder`, for its review to be held to (`ontology::review::judge_portfolio`):
/// each diagram of the portfolio that opens — where its own review is, and whether it has
/// changed since — and the lines `--check` lists between them. `registry` is the folder's,
/// where whoever asks has built it already; else the folder is read as a workbench here,
/// so the lines are the ones `shapes --check <folder>` prints.
pub fn under(folder: &Path, registry: Option<&crate::registry::Registry>) -> crate::ontology::review::Under {
    use crate::ontology::review::{Diagram, Under};
    let diagrams = diagrams(folder)
        .iter()
        .filter_map(|path| crate::persistence::load(path).ok().map(|ws| Diagram { path: blueprint::path_from(folder, path), state: ws.review_state(), changed: blueprint::changed_since_review(&ws) }))
        .collect();
    let built;
    let registry = match registry {
        Some(registry) => registry,
        None => {
            built = crate::registry::build(folder);
            &built
        }
    };
    Under { diagrams, between: registry.disagreements().iter().map(|d| d.line()).collect() }
}

/// Every folder that may keep a review of its portfolio, under `root` and `root` itself:
/// the folders of the workbench's portfolio, in the panel's order.
pub fn folders(root: &Path) -> Vec<PathBuf> {
    fn walk(nodes: &[Node], out: &mut Vec<PathBuf>) {
        for n in nodes {
            if let Node::Folder { path, children, .. } = n {
                out.push(path.clone());
                walk(children, out);
            }
        }
    }
    let mut out = vec![root.to_path_buf()];
    walk(&workbench::scan_portfolio(root), &mut out);
    out
}

/// A name as part of a file's: lower-case, and nothing a shell would mind.
fn slug(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' }).collect();
    s.trim_matches('-').to_string()
}

/// What a portfolio is called: its folder's name.
pub fn name(folder: &Path) -> String {
    folder.file_name().map(|n| n.to_string_lossy().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "portfolio".into())
}

/// Export every sheet of every diagram under `folder` into `<into>/<the folder's name>`,
/// with the dialog's options. `workbench` is what the sheets' WORKBENCH cell says, and
/// `sheet` is told each sheet as it is started — which, of how many — for whoever is
/// waiting to show. `root` is the workbench the folder is in, where it is in one: a
/// summary's lines are that workbench's model's, read here as the diagrams are.
pub fn export(folder: &Path, into: &Path, o: &Options, workbench: &str, root: Option<&Path>, sheet: &dyn Fn(usize, usize)) -> Result<Written, String> {
    if !matches!(o.format, Format::Png | Format::Svg | Format::Pdf | Format::Html) {
        return Err("a portfolio is pictures — choose png, svg, pdf or html".into());
    }
    let files = diagrams(folder);
    if files.is_empty() {
        return Err(format!("no diagrams under {} — a portfolio is a folder with diagram files in it", folder.display()));
    }
    let mut unread: Vec<String> = Vec::new();
    let mut read: Vec<(PathBuf, Workspace)> = Vec::new();
    for path in files {
        match crate::persistence::load(&path) {
            Ok(ws) => read.push((path, ws)),
            Err(_) => unread.push(path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        }
    }
    // Every sheet there is to write, counted before any is written: each says "of n".
    // A sheet is a layer of a tab, or — `None` — the tab's review, after its layers.
    let mut sheets: Vec<(usize, usize, Option<usize>)> = Vec::new();
    for (f, (_, ws)) in read.iter().enumerate() {
        for (t, tab) in ws.tabs.iter().enumerate() {
            // From the top of the model down, as one tab's export has them.
            let drawn = blueprint::sheets(&tab.layers);
            sheets.extend(drawn.iter().map(|&l| (f, t, Some(l))));
            if tab.review.enabled && !drawn.is_empty() {
                sheets.push((f, t, None));
            }
        }
    }
    if sheets.is_empty() {
        return Err(format!("nothing is drawn in the diagrams under {}", folder.display()));
    }
    // The model a summary's lines are read from: the workbench's, and its export where it
    // keeps one — read only where some sheet is a summary.
    let summaries = sheets.iter().any(|&(f, t, l)| l.is_some_and(|l| read[f].1.tabs[t].layers[l].metadata.view.is_summary()));
    let model = root.filter(|_| summaries).map(|root| (crate::registry::build(root), crate::foundry_import::import(&workbench::export_path(root)).ok()));
    let (registry, index) = (model.as_ref().map(|m| &m.0), model.as_ref().and_then(|m| m.1.as_ref()));
    // The folder's own review of the portfolio, where it is to be exported: the last
    // sheet of the set, after every diagram's, and counted with them.
    let reviewed = workbench::review_of(folder).ok().flatten().filter(|kept| kept.review.enabled);
    let total = sheets.len() + reviewed.is_some() as usize;
    let called = name(folder);
    let out = into.join(&called);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let digits = total.to_string().len();
    let mut from: Vec<usize> = Vec::new();
    // Collated, the sheets are kept until each file's are all drawn: the file a sheet
    // goes in, and its pages so far, in the order of their evidence.
    let mut collated: Vec<(PathBuf, Vec<export::Picture>)> = Vec::new();
    let mut files = 0;
    for (n, &(f, t, l)) in sheets.iter().enumerate() {
        sheet(n + 1, total);
        let (path, ws) = &read[f];
        let tab = &ws.tabs[t];
        // Its number among its own tab's sheets, as a tab's export has it.
        let drawn = blueprint::sheets(&tab.layers);
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let doc = l.map(|l| &tab.layers[l]);
        let docs: Vec<&crate::model::Document> = tab.layers.iter().collect();
        // What a summary's review is told of its lines now, and the summary with them.
        let lines_now = tab.layers.first().and_then(|d| crate::summary::summed(d, registry, index)).map(|s| s.digest());
        let shown = doc.map(|d| crate::summary::drawn(d, registry, index));
        let stamp = Stamp {
            workbench: workbench.to_string(),
            file: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            layer: doc.map_or("review".to_string(), blueprint::layers_on),
            sheet: blueprint::numbered(&tab.layers, tab.review.enabled, l),
            portfolio: called.clone(),
            evidence: format!("{} of {total}", n + 1),
            // A review is of the tab and of no one layer: the block's title or the tab's name.
            ..Stamp::of(&tab.block, doc.and_then(|d| d.metadata.title.as_deref()).unwrap_or(&tab.name), o.draft)
        };
        // The file: its evidence number, the diagram's file, the tab where a file has
        // several, and the layer where a tab has several — or that it is the review.
        let mut parts = vec![format!("{:0digits$}", n + 1), slug(&stem)];
        if ws.tabs.len() > 1 {
            parts.push(slug(&tab.name));
        }
        match doc {
            Some(doc) if tab.layers.len() > 1 => parts.push(doc.metadata.view.name().to_string()),
            Some(_) => {}
            None => parts.push("review".to_string()),
        }
        let to = out.join(format!("{}.{}", parts.join("-"), o.format.extension()));
        let title = stamp.title.clone();
        // The sheet's picture: the drawing on its sheet, or the review on the same sheet.
        let page = |o: &Options| match &shown {
            Some(doc) => export::sheet_picture(doc, o),
            None => {
                let said = blueprint::Reviewed::tab(&tab.review, drawn.iter().map(|&i| blueprint::layers_on(&tab.layers[i])).collect(), blueprint::digest(&tab.layers)).with_lines(lines_now.clone());
                export::review_picture(&said, o.block.as_ref().unwrap_or(&Stamp::default()), o)
            }
        };
        let o = Options { referred: doc.map(|d| d.referred(&docs)).unwrap_or_default(), block: Some(stamp), ..o.clone() };
        if !from.contains(&f) {
            from.push(f);
        }
        if !o.collated() {
            match &shown {
                Some(doc) => export::write(doc, &title, &o, &to)?,
                None => export::write_as(&page(&o), &title, o.format, &to)?,
            };
            files += 1;
            continue;
        }
        // One file for the portfolio, named after it; or one a diagram, named as its
        // first sheet would have been without the tab and the layer — so the files sort
        // in the order their sheets are counted.
        let into = match o.collate {
            export::Collate::Evidence => out.join(format!("{}.pdf", slug(&called))),
            _ => out.join(format!("{:0digits$}-{}.pdf", sheets.iter().position(|s| s.0 == f).unwrap_or(n) + 1, slug(&stem))),
        };
        let page = page(&o);
        match collated.iter_mut().find(|(file, _)| *file == into) {
            Some((_, pages)) => pages.push(page),
            None => collated.push((into, vec![page])),
        }
    }
    if let Some(kept) = &reviewed {
        sheet(total, total);
        // Of the folder and of no one file: the sheet is named for the portfolio, and its
        // FILE is the review's own.
        let stamp = Stamp {
            workbench: workbench.to_string(),
            file: workbench::REVIEW.to_string(),
            layer: "portfolio review".to_string(),
            sheet: "1 of 1".to_string(),
            portfolio: called.clone(),
            evidence: format!("{total} of {total}"),
            ..Stamp::of(&crate::model::TitleBlock::default(), &called, o.draft)
        };
        let page = export::review_picture(&blueprint::Reviewed::portfolio(kept, folder), &stamp, o);
        // In the one file where the portfolio is one file; else a file of its own, the
        // last by its number.
        let whole = out.join(format!("{}.pdf", slug(&called)));
        match (o.collated() && o.collate == export::Collate::Evidence, collated.iter_mut().find(|(file, _)| *file == whole)) {
            (true, Some((_, pages))) => pages.push(page),
            _ => {
                let to = out.join(format!("{total:0digits$}-{}-portfolio-review.{}", slug(&called), o.format.extension()));
                export::write_as(&page, &stamp.title, o.format, &to)?;
                files += 1;
            }
        }
    }
    for (file, pages) in &collated {
        export::write_pdf(pages, file)?;
        files += 1;
    }
    Ok(Written { folder: out, sheets: total, files, diagrams: from.len(), unread })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, Tab};
    use crate::ontology::{ShapeKind, View};

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("shapes-portfolio-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("audit").join("network")).unwrap();
        root
    }

    fn save(path: &Path, tabs: Vec<Tab>) {
        let ws = Workspace { tabs, ..Workspace::new() };
        std::fs::write(path, serde_json::to_string(&ws).unwrap()).unwrap();
    }

    fn on(view: View, label: &str) -> Document {
        let mut d = Document::on(view);
        d.add(ShapeKind::Box, label, 2.0, 2.0);
        d
    }

    #[test]
    fn a_portfolio_is_every_sheet_under_a_folder_numbered_as_evidence_in_a_folder_of_its_name() {
        let root = folder("all");
        let audit = root.join("audit");
        // Two layers drawn in one file; a freeform tab in another, a folder down; a file
        // with nothing drawn; and one that is not a diagram at all.
        let mut two = Tab::holding("zone", on(View::Data, "accounts"));
        two.layers[View::FIVE.iter().position(|v| *v == View::Infrastructure).unwrap()] = on(View::Infrastructure, "vpc");
        save(&audit.join("b-zone.json"), vec![two]);
        save(&audit.join("network").join("edge.json"), vec![Tab::holding("edge", on(View::Freeform, "router"))]);
        save(&audit.join("a-empty.json"), vec![Tab::new("nothing", View::Data)]);
        std::fs::write(audit.join("c-broken.json"), "{ not a diagram").unwrap();

        let o = Options { format: Format::Svg, ..Options::blueprint() };
        let done = export(&audit, &root.join("out"), &o, "bench", None, &|_, _| {}).unwrap();
        assert_eq!(done, Written { folder: root.join("out").join("audit"), sheets: 3, files: 3, diagrams: 2, unread: vec!["c-broken.json".into()] });
        let mut names: Vec<String> = std::fs::read_dir(&done.folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        names.sort();
        // The folder's own diagrams first, then the folders in it; a layer where a tab has
        // several, the upper layer before the lower.
        assert_eq!(names, ["1-b-zone-infrastructure.svg", "2-b-zone-data.svg", "3-edge.svg"]);
        let read = |n: &str| std::fs::read_to_string(done.folder.join(n)).unwrap();
        let (first, last) = (read("1-b-zone-infrastructure.svg"), read("3-edge.svg"));
        for said in [">PORTFOLIO<", ">EVIDENCE<", ">audit<", ">1 of 3<", ">vpc<", ">bench<", ">b-zone.json<", ">1 of 2<", ">FINAL<"] {
            assert!(first.contains(said), "the first sheet does not say {said}");
        }
        assert!(last.contains(">3 of 3<") && last.contains(">router<") && last.contains(">1 of 1<"));
        let second = read("2-b-zone-data.svg");
        assert!(second.contains(">2 of 3<") && second.contains(">2 of 2<") && second.contains(">accounts<"));
        // As PDFs, collated: a file a diagram with a page a sheet, or the whole of it in one.
        let pages = |file: &Path| String::from_utf8_lossy(&std::fs::read(file).unwrap()).matches("/Type /Page ").count();
        let pdf = |collate| Options { format: Format::Pdf, collate, ..Options::blueprint() };
        let by_diagram = export(&audit, &root.join("sheets"), &pdf(export::Collate::Sheets), "bench", None, &|_, _| {}).unwrap();
        assert_eq!((by_diagram.sheets, by_diagram.files), (3, 2));
        assert_eq!((pages(&by_diagram.folder.join("1-b-zone.pdf")), pages(&by_diagram.folder.join("3-edge.pdf"))), (2, 1), "named by its first sheet's number");
        let whole = export(&audit, &root.join("whole"), &pdf(export::Collate::Evidence), "bench", None, &|_, _| {}).unwrap();
        assert_eq!((whole.sheets, whole.files, pages(&whole.folder.join("audit.pdf"))), (3, 1, 3));
        // In the order of the evidence: the upper layer's page is before the lower's.
        let text = String::from_utf8_lossy(&std::fs::read(whole.folder.join("audit.pdf")).unwrap()).to_string();
        assert!(text.find("(vpc)").unwrap() < text.find("(accounts)").unwrap() && text.find("(accounts)").unwrap() < text.find("(router)").unwrap());
        // Any other format is a file a sheet, whatever was asked.
        let svg = export(&audit, &root.join("svg"), &Options { format: Format::Svg, collate: export::Collate::Evidence, ..Options::blueprint() }, "bench", None, &|_, _| {}).unwrap();
        assert_eq!(svg.files, 3);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_tab_s_review_is_a_sheet_after_its_diagrams_and_a_piece_of_evidence_of_its_own() {
        let root = folder("review");
        let audit = root.join("audit");
        let mut tab = Tab::holding("zone", on(View::Data, "accounts"));
        tab.review = crate::model::Review {
            enabled: true,
            reviewer: "R. E. Viewer".into(),
            decision: crate::model::Decision::Approved,
            findings: vec!["One region.".into()],
            of: blueprint::digest(&tab.layers),
            ..Default::default()
        };
        // A review that is not turned on is not exported; neither is one of nothing drawn.
        let mut off = Tab::holding("edge", on(View::Freeform, "router"));
        off.review.reviewer = "N. O. Body".into();
        let mut empty = Tab::new("blank", View::Freeform);
        empty.review.enabled = true;
        save(&audit.join("a-zone.json"), vec![tab]);
        save(&audit.join("b-edge.json"), vec![off, empty]);
        let done = export(&audit, &root.join("out"), &Options { format: Format::Svg, ..Options::blueprint() }, "bench", None, &|_, _| {}).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&done.folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        names.sort();
        assert_eq!(names, ["1-a-zone-data.svg", "2-a-zone-review.svg", "3-b-edge-edge.svg"]);
        let read = |n: &str| std::fs::read_to_string(done.folder.join(n)).unwrap();
        let (drawing, review) = (read("1-a-zone-data.svg"), read("2-a-zone-review.svg"));
        assert!(drawing.contains(">1 of 2<"), "the drawing is one of two sheets");
        for said in [">2 of 2<", ">2 of 3<", ">APPROVED<", ">R. E. Viewer<", ">One region.<", ">unchanged since the review<", ">review<", ">a-zone.json<", ">data<"] {
            assert!(review.contains(said), "the review sheet does not say {said}");
        }
        // Collated, it is the page after its diagram's.
        let pdf = export(&audit, &root.join("pdf"), &Options { format: Format::Pdf, collate: export::Collate::Sheets, ..Options::blueprint() }, "bench", None, &|_, _| {}).unwrap();
        let pages = String::from_utf8_lossy(&std::fs::read(pdf.folder.join("1-a-zone.pdf")).unwrap()).matches("/Type /Page ").count();
        assert_eq!((pdf.sheets, pdf.files, pages), (3, 2, 2));
        std::fs::remove_dir_all(&root).ok();
    }

    /// `SHAPES_EYEBALL=<folder> SHAPES_OUT=<dir> cargo test eyeball_a_portfolio -- --ignored`:
    /// a real folder, exported as the app would, to look at. `SHAPES_COLLATE=sheets` or
    /// `evidence` writes it as PDFs, collated.
    #[test]
    #[ignore]
    fn eyeball_a_portfolio() {
        let (Ok(from), Ok(out)) = (std::env::var("SHAPES_EYEBALL"), std::env::var("SHAPES_OUT")) else { return };
        let o = match std::env::var("SHAPES_COLLATE").as_deref() {
            Ok("sheets") => Options { format: Format::Pdf, collate: export::Collate::Sheets, ..Options::blueprint() },
            Ok("evidence") => Options { format: Format::Pdf, collate: export::Collate::Evidence, ..Options::blueprint() },
            _ => Options::blueprint(),
        };
        println!("{:?}", export(Path::new(&from), Path::new(&out), &o, &name(Path::new(&from)), None, &|_, _| {}));
    }

    #[test]
    fn a_portfolio_with_nothing_to_show_writes_nothing_and_says_why() {
        let root = folder("none");
        let o = Options { format: Format::Png, ..Options::blueprint() };
        assert!(export(&root.join("audit"), &root.join("out"), &o, "", None, &|_, _| {}).unwrap_err().contains("no diagrams under"));
        save(&root.join("audit").join("empty.json"), vec![Tab::new("nothing", View::Data)]);
        assert!(export(&root.join("audit"), &root.join("out"), &o, "", None, &|_, _| {}).unwrap_err().contains("nothing is drawn"));
        let xml = Options { format: Format::Xml, ..Options::blueprint() };
        assert!(export(&root.join("audit"), &root.join("out"), &xml, "", None, &|_, _| {}).unwrap_err().contains("choose png, svg, pdf or html"));
        assert!(!root.join("out").exists(), "no folder is made for nothing");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn evidence_numbers_are_as_wide_as_the_last_so_the_files_sort_as_they_are_counted() {
        let root = folder("wide");
        for i in 0..11 {
            save(&root.join("audit").join(format!("d{i:02}.json")), vec![Tab::holding("t", on(View::Freeform, "x"))]);
        }
        let o = Options { format: Format::Svg, ..Options::blueprint() };
        let done = export(&root.join("audit"), &root.join("out"), &o, "", None, &|_, _| {}).unwrap();
        assert!(done.folder.join("01-d00.svg").is_file() && done.folder.join("11-d10.svg").is_file());
        std::fs::remove_dir_all(&root).ok();
    }
    #[test]
    fn a_folder_s_review_of_its_portfolio_is_the_last_piece_of_evidence_and_lists_its_diagrams() {
        use crate::model::{Decision, PortfolioReview, Review};
        let root = folder("portfolio-review");
        let audit = root.join("audit");
        let mut zone = Tab::holding("zone", on(View::Freeform, "accounts"));
        zone.review = Review { decision: Decision::Approved, of: blueprint::digest(&zone.layers), ..Default::default() };
        save(&audit.join("a-zone.json"), vec![zone]);
        save(&audit.join("network").join("edge.json"), vec![Tab::holding("edge", on(View::Freeform, "router"))]);
        let o = Options { format: Format::Svg, ..Options::blueprint() };
        let names = |folder: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
            names.sort();
            names
        };
        // A review as the app seals it: of both diagrams, as they are on disk.
        let diagrams = blueprint::portfolio_digests(&audit);
        let mut kept = PortfolioReview { review: Review { reviewer: "R. E. Viewer".into(), decision: Decision::Conditional, summary: "Sound as a set.".into(), of: blueprint::set_digest(&diagrams), ..Default::default() }, diagrams, ..Default::default() };
        workbench::save_review(&audit, &kept).unwrap();
        // Not turned on, it is no sheet; and its file is no diagram of the portfolio.
        let done = export(&audit, &root.join("off"), &o, "bench", None, &|_, _| {}).unwrap();
        assert_eq!((done.sheets, names(&done.folder)), (2, vec!["1-a-zone.svg".to_string(), "2-edge.svg".to_string()]));
        assert_eq!(super::diagrams(&audit).len(), 2);

        kept.review.enabled = true;
        workbench::save_review(&audit, &kept).unwrap();
        let done = export(&audit, &root.join("on"), &o, "bench", None, &|_, _| {}).unwrap();
        assert_eq!((done.sheets, done.files, done.diagrams), (3, 3, 2));
        assert_eq!(names(&done.folder), ["1-a-zone.svg", "2-edge.svg", "3-audit-portfolio-review.svg"]);
        let read = |n: &str| std::fs::read_to_string(done.folder.join(n)).unwrap();
        assert!(read("1-a-zone.svg").contains(">1 of 3<"), "every sheet counts the review");
        let sheet = read("3-audit-portfolio-review.svg");
        for said in [">3 of 3<", ">PORTFOLIO REVIEW 1 — DECISION<", ">APPROVED WITH CONDITIONS<", ">unchanged since the review<", ">R. E. Viewer<", ">Sound as a set.<", ">DIAGRAMS<", ">a-zone.json<", ">network/edge.json<", ">approved<", ">no review<", ">unchanged<", ">portfolio.review<", ">audit<"] {
            assert!(sheet.contains(said), "the portfolio's review sheet does not say {said}");
        }
        // A diagram changed and one added since: the sheet says so, of each.
        save(&audit.join("network").join("edge.json"), vec![Tab::holding("edge", on(View::Freeform, "switch"))]);
        save(&audit.join("b-new.json"), vec![Tab::holding("new", on(View::Freeform, "queue"))]);
        let done = export(&audit, &root.join("changed"), &o, "bench", None, &|_, _| {}).unwrap();
        let sheet = std::fs::read_to_string(done.folder.join("4-audit-portfolio-review.svg")).unwrap();
        for said in ["CHANGED SINCE THE REVIEW", "1 changed, 1 added", ">changed<", ">added<", ">b-new.json<"] {
            assert!(sheet.contains(said), "the sheet does not say {said}");
        }
        // One PDF for the portfolio has it as its last page; a file a diagram, as a file of its own.
        let pages = |file: &Path| String::from_utf8_lossy(&std::fs::read(file).unwrap()).matches("/Type /Page ").count();
        let pdf = |collate| Options { format: Format::Pdf, collate, ..Options::blueprint() };
        let whole = export(&audit, &root.join("whole"), &pdf(export::Collate::Evidence), "bench", None, &|_, _| {}).unwrap();
        assert_eq!((whole.sheets, whole.files, pages(&whole.folder.join("audit.pdf"))), (4, 1, 4));
        let by_diagram = export(&audit, &root.join("sheets"), &pdf(export::Collate::Sheets), "bench", None, &|_, _| {}).unwrap();
        assert_eq!((by_diagram.sheets, by_diagram.files), (4, 4));
        assert!(by_diagram.folder.join("4-audit-portfolio-review.pdf").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_review_that_says_nothing_is_no_file_and_one_that_does_not_read_is_said() {
        use crate::model::PortfolioReview;
        let root = folder("review-file");
        assert_eq!(workbench::review_of(&root), Ok(None));
        workbench::save_review(&root, &PortfolioReview::default()).unwrap();
        assert!(!root.join(workbench::REVIEW).exists());
        let kept = PortfolioReview { review: crate::model::Review { reviewer: "Ada".into(), ..Default::default() }, ..Default::default() };
        workbench::save_review(&root, &kept).unwrap();
        assert_eq!(workbench::review_of(&root), Ok(Some(kept)));
        // Emptied, its file goes; the folder is as it was.
        workbench::save_review(&root, &PortfolioReview::default()).unwrap();
        assert!(!root.join(workbench::REVIEW).exists());
        std::fs::write(root.join(workbench::REVIEW), "{ not a review").unwrap();
        assert!(workbench::review_of(&root).is_err_and(|why| why.contains(workbench::REVIEW)));
        // And a review as someone wrote it by hand, a finding as an object: read.
        std::fs::write(root.join(workbench::REVIEW), r#"{"drafted_by":"a model","findings":[{"says":"Two names.","weight":"should","files":["a.json"]}]}"#).unwrap();
        let drafted = workbench::review_of(&root).unwrap().unwrap();
        assert_eq!((drafted.version, drafted.review.findings[0].files.as_slice(), drafted.review.in_progress()), (crate::model::PORTFOLIO_REVIEW_VERSION, &["a.json".to_string()][..], true));
        std::fs::remove_dir_all(&root).ok();
    }

}
