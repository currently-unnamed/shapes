//! The title block's dialog and the review's — `:settings`, `:review` and
//! `:portfolioreview`.
//!
//! What a tab says of itself on what is exported of it, in dialogs of one grammar
//! ([`Part`]): the title block, drawn on every sheet, and the review, a sheet of its own
//! after the diagrams — and the review of a folder's portfolio, which is the review's
//! dialog over a folder in place of a tab (`Part::Portfolio`): its rows, its pane and its
//! keys, with nothing of the tab's read or written. Rows — `j`/`k` to a row, `i` or `enter` to type into it, `h`/`l` on
//! a row that is chosen. Under the rows of the review is a pane with the whole of what the
//! cursor's row says, wrapped, and what is being typed into it: a summary or a finding is
//! a paragraph, and a row shows a line of it. The state holds a copy of the tab's block
//! and of its review and writes nothing: `App::set_block` and `App::set_review` are the
//! writers, and are given the copies after every change. A click on a row is that row's
//! key — `i` on one that is typed, `l` on one that is chosen — and the buttons are `esc`
//! and, for the review, `N`.
//!
//! They were one dialog for a day, the review's rows under the block's: a review is
//! worked on for an hour and a title block is set once, and the reviewer had to know to
//! look under Settings. The file keeps its name from when the title block was all there was.

use super::input::Input;
use super::{canvas, chrome, markdown, theme};
use crate::model::{Decision, Document, Place, Review, TitleBlock, Weight};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// Which of the dialogs this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// `:settings`: the title block.
    Block,
    /// `:review`: the review.
    Review,
    /// `:portfolioreview`: the review of every diagram under a folder
    /// (`model::PortfolioReview`). The same rows as the tab's; what it is of is
    /// `State.folder`, and `App::set_portfolio_review` writes it when the dialog closes.
    Portfolio,
}

impl Part {
    /// Whether the dialog is a review's — a tab's or a folder's: the review's rows, its
    /// pane, its history and its buttons.
    pub fn reviews(self) -> bool {
        self != Part::Block
    }
}

/// What a click in the dialog lands on: a row, or a button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(usize),
    /// The button: what is typed is kept as it is typed, so all it does is close.
    Go,
    /// The review's second button, `N`: file this review and begin the next.
    New,
    /// The review's `s`: save the review as it stands, with its diagram, and close.
    Save,
    /// The ✕ at the end of a finding's or a recommendation's row: `d` on that row.
    Remove(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Title,
    Description,
    Project,
    Revision,
    DrawnBy,
    Place,
    /// Whether the review sheet is exported.
    Sheet,
    Reviewer,
    Role,
    /// Who or what wrote the first draft, where that was not the reviewer.
    DraftedBy,
    Reviewed,
    Decision,
    Summary,
    /// A finding of the review, by its place.
    Finding(usize),
    /// The entries of the workbench's standards a finding is about, by id: a row under
    /// the finding, there once it cites something, is accepted, or `c` asked for it.
    Cites(usize),
    /// Who accepted what a finding found, until when, and why: three rows under a
    /// finding that is accepted (`a`), and under no other.
    AcceptedBy(usize),
    Until(usize),
    Why(usize),
    /// The row a new finding is typed into.
    AddFinding,
    Recommendation(usize),
    AddRecommendation,
}

impl Field {
    /// The title block's rows.
    const BLOCK: [Field; 6] = [Field::Title, Field::Description, Field::Project, Field::Revision, Field::DrawnBy, Field::Place];
    /// The review's rows before what the reviewer writes.
    const REVIEW: [Field; 6] = [Field::Sheet, Field::Reviewer, Field::Role, Field::DraftedBy, Field::Reviewed, Field::Decision];

    fn name(self) -> String {
        match self {
            Field::Title => "title".into(),
            Field::Description => "description".into(),
            Field::Project => "project".into(),
            Field::Revision => "revision".into(),
            Field::DrawnBy => "drawn by".into(),
            Field::Place => "block".into(),
            Field::Sheet => "review sheet".into(),
            Field::Reviewer => "reviewed by".into(),
            Field::Role => "role".into(),
            Field::DraftedBy => "drafted by".into(),
            Field::Reviewed => "reviewed on".into(),
            Field::Decision => "decision".into(),
            Field::Summary => "summary".into(),
            Field::Finding(n) | Field::Recommendation(n) => format!("{}", n + 1),
            Field::Cites(_) => " cites".into(),
            Field::AcceptedBy(_) => " accepted by".into(),
            Field::Until(_) => " until".into(),
            Field::Why(_) => " why".into(),
            Field::AddFinding | Field::AddRecommendation => "add".into(),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Field::Title => "blank: the tab's name",
            Field::Description => "a sentence or two",
            Field::Project => "text",
            Field::Revision => "A, B, 1.2",
            Field::DrawnBy => "a name",
            Field::Place => "bottom / side / off",
            Field::Sheet => "off / on: exported",
            Field::Reviewer => "a name",
            Field::Role => "text",
            Field::DraftedBy => "blank: the reviewer",
            Field::Reviewed => "a date: 2026-12-15",
            Field::Decision => "h/l: one of four",
            Field::Summary => "a paragraph",
            Field::Finding(_) => "h/l a accept c cite",
            Field::Cites(_) => "ids: D2 AWS/REL5",
            Field::AcceptedBy(_) => "a name",
            Field::Until(_) => "a day: 2027-06-30",
            Field::Why(_) => "a sentence",
            Field::Recommendation(_) => "1-9 answers d delete",
            Field::AddFinding => "a finding",
            Field::AddRecommendation => "a recommendation",
        }
    }

    pub fn typed(self) -> bool {
        !matches!(self, Field::Place | Field::Sheet | Field::Decision)
    }
}

pub struct State {
    pub part: Part,
    pub block: TitleBlock,
    pub review: Review,
    pub sel: usize,
    pub editing: Option<Input>,
    /// A finding or a recommendation is being added — which of the two rows `add` was
    /// stepped into. While it is, the list has one more row, numbered, with nothing in
    /// it yet: that is the row being typed into, and `add` is the row under it. The
    /// review itself is not touched until what is typed is kept.
    adding: Option<Field>,
    /// The finding whose `cites` row is shown though it cites nothing yet: `c` asked for
    /// it. Put away when the row is left empty.
    citing: Option<usize>,
    /// The summary, stepped into: text of several lines, edited in the pane under the
    /// rows by the markdown page's own editor — as a note's words are on the diagram.
    /// `enter` is a new line there and `esc` keeps it. Every other row is one line
    /// (`editing`).
    pub area: Option<markdown::State>,
    /// Where the summary's text was drawn in the pane, and the first of its rows shown:
    /// written by the draw, for a click to find a letter and for the next draw to keep
    /// the same rows in sight.
    area_at: std::cell::Cell<Option<(Rect, usize)>>,
    /// The button went down in the summary's text and is still down: a drag marks.
    pub area_marking: bool,
    /// Where each row and button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// The folder a portfolio's review is of, and what the strip says of the diagrams
    /// under it — how many, and how many in each state of review — as they were when the
    /// dialog was raised. `None` for a tab's dialog.
    pub folder: Option<(std::path::PathBuf, String)>,
}

/// What the mouse did in the summary's text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AreaMouse {
    Click,
    Word,
    Paragraph,
    Drag,
}

impl State {
    pub fn new(part: Part, block: TitleBlock, review: Review) -> State {
        State { part, block, review, sel: 0, editing: None, adding: None, citing: None, area: None, area_at: Default::default(), area_marking: false, drawn: Default::default(), folder: None }
    }

    /// The review of the portfolio under `folder`: the review's dialog, of a folder.
    /// `under` is what its strip says of the diagrams there.
    pub fn portfolio(folder: std::path::PathBuf, under: String, review: Review) -> State {
        State { folder: Some((folder, under)), ..State::new(Part::Portfolio, TitleBlock::default(), review) }
    }

    /// The rows, top to bottom. The block's six; or the review's five, its summary, a
    /// row a finding and the row one is added in, and the same of the recommendations.
    /// The one place the rows are listed.
    pub fn rows(&self) -> Vec<Field> {
        if self.part == Part::Block {
            return Field::BLOCK.to_vec();
        }
        // One more of whichever is being added: its row, numbered, before it is kept.
        let more = |add: Field| (self.adding == Some(add)) as usize;
        // Under a finding, what it cites and who accepted it: rows only where there is
        // something in them, so a review of plain findings is the list it was.
        let findings = (0..self.review.findings.len() + more(Field::AddFinding)).flat_map(|n| {
            let f = self.review.findings.get(n);
            let accepted = f.is_some_and(|f| f.accepted.is_some());
            let cites = f.is_some_and(|f| !f.cites.is_empty()) || accepted || (f.is_some() && self.citing == Some(n));
            [Some(Field::Finding(n)), cites.then_some(Field::Cites(n)), accepted.then_some(Field::AcceptedBy(n)), accepted.then_some(Field::Until(n)), accepted.then_some(Field::Why(n))].into_iter().flatten()
        });
        let recommendations = (0..self.review.recommendations.len() + more(Field::AddRecommendation)).map(Field::Recommendation);
        Field::REVIEW.into_iter().chain([Field::Summary]).chain(findings).chain([Field::AddFinding]).chain(recommendations).chain([Field::AddRecommendation]).collect()
    }

    /// What is under the pointer that a click would take, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn field(&self) -> Field {
        let rows = self.rows();
        rows[self.sel.min(rows.len() - 1)]
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.rows().len() as isize;
        self.sel = (self.sel as isize + delta).rem_euclid(n) as usize;
    }

    pub fn value(&self, f: Field) -> std::borrow::Cow<'_, str> {
        let accepted = |n: usize| self.review.findings.get(n).and_then(|f| f.accepted.as_ref());
        std::borrow::Cow::Borrowed(match f {
            Field::Cites(n) => return self.review.findings.get(n).map(|f| f.cites.join(" ")).unwrap_or_default().into(),
            Field::AcceptedBy(n) => accepted(n).map_or("", |a| a.by.as_str()),
            Field::Until(n) => accepted(n).map_or("", |a| a.until.as_str()),
            Field::Why(n) => accepted(n).map_or("", |a| a.why.as_str()),
            Field::Title => &self.block.title,
            Field::Description => &self.block.description,
            Field::Project => &self.block.project,
            Field::Revision => &self.block.revision,
            Field::DrawnBy => &self.block.drawn_by,
            Field::Place => self.block.place.name(),
            Field::Sheet => if self.review.enabled { "on" } else { "off" },
            Field::Reviewer => &self.review.reviewer,
            Field::Role => &self.review.role,
            Field::DraftedBy => &self.review.drafted_by,
            Field::Reviewed => &self.review.date,
            Field::Decision => self.review.decision.name(),
            Field::Summary => &self.review.summary,
            Field::Finding(n) => self.review.findings.get(n).map_or("", |f| f.says.as_str()),
            Field::Recommendation(n) => self.review.recommendations.get(n).map_or("", |r| r.says.as_str()),
            Field::AddFinding | Field::AddRecommendation => "",
        })
    }

    /// The finding the cursor is on, or is on a row under: its place.
    fn finding(&self) -> Option<usize> {
        match self.field() {
            Field::Finding(n) | Field::Cites(n) | Field::AcceptedBy(n) | Field::Until(n) | Field::Why(n) if n < self.review.findings.len() => Some(n),
            _ => None,
        }
    }

    /// Put the cursor on a row, wherever the rows now have it.
    fn stand_on(&mut self, row: Field) {
        if let Some(at) = self.rows().iter().position(|f| *f == row) {
            self.sel = at;
        }
    }

    /// `a` on a finding: what it found is accepted — to stand for a time, and not to be
    /// put right first. Three rows open under the finding, who accepted it filled in
    /// with the reviewer, and the cursor is in the day it stands until, typing. `a` on
    /// one that is accepted takes the acceptance off.
    pub fn accept(&mut self) {
        let Some(n) = self.finding().filter(|_| !self.typing()) else { return };
        let reviewer = self.review.reviewer.clone();
        let f = &mut self.review.findings[n];
        match f.accepted.take() {
            Some(_) => self.stand_on(Field::Finding(n)),
            None => {
                f.accepted = Some(crate::model::Accepted { by: reviewer, ..Default::default() });
                self.stand_on(Field::Until(n));
                self.step_in();
            }
        }
    }

    /// `c` on a finding: type the entries of the workbench's standards it is about.
    pub fn cite(&mut self) {
        let Some(n) = self.finding().filter(|_| !self.typing()) else { return };
        self.citing = Some(n);
        self.stand_on(Field::Cites(n));
        self.step_in();
    }

    /// `h`/`l` on a row that is chosen: `by` is one step right or left. The block's place
    /// and the review sheet have two, so either way is the other; the decision has four,
    /// and so has a finding's weight — a finding is typed and weighed on the one row.
    /// A decision chosen with no date yet is dated today — the day it is recorded.
    pub fn cycle(&mut self, by: isize) {
        match self.field() {
            Field::Place => {
                let all = Place::ALL;
                let at = all.iter().position(|p| *p == self.block.place).unwrap_or(0) as isize;
                self.block.place = all[(at + by).rem_euclid(all.len() as isize) as usize];
            }
            Field::Sheet => self.review.enabled = !self.review.enabled,
            Field::Decision => {
                let all = Decision::ALL;
                let at = all.iter().position(|d| *d == self.review.decision).unwrap_or(0) as isize;
                self.review.decision = all[(at + by).rem_euclid(all.len() as isize) as usize];
                if self.review.decision != Decision::Pending && self.review.date.is_empty() {
                    self.review.date = crate::blueprint::today();
                }
            }
            Field::Finding(n) => {
                if let Some(f) = self.review.findings.get_mut(n) {
                    let all = Weight::ALL;
                    let at = all.iter().position(|w| *w == f.weight).unwrap_or(0) as isize;
                    f.weight = all[(at + by).rem_euclid(all.len() as isize) as usize];
                }
            }
            _ => {}
        }
    }

    /// A digit on a recommendation's row: whether it answers the finding of that number
    /// is turned over. A number with no finding is not taken.
    pub fn answer(&mut self, finding: usize) {
        let findings = self.review.findings.len();
        let Field::Recommendation(n) = self.field() else { return };
        let Some(r) = self.review.recommendations.get_mut(n).filter(|_| finding >= 1 && finding <= findings) else { return };
        match r.answers.iter().position(|a| *a == finding) {
            Some(at) => drop(r.answers.remove(at)),
            None => {
                r.answers.push(finding);
                r.answers.sort();
            }
        }
    }

    /// A row's name: a finding's number, and its weight after it once it has one.
    fn label(&self, f: Field) -> String {
        match f {
            Field::Finding(n) => match self.review.findings.get(n).map(|f| f.weight.name()) {
                Some(weight) if !weight.is_empty() => format!("{} {weight}", n + 1),
                _ => f.name(),
            },
            f => f.name(),
        }
    }

    /// What the pane says over the cursor's row: which row it is, and of a finding or a
    /// recommendation what it carries beside its words — the weight and what that asks
    /// for, the shapes it is about by their names on `layers`, whether it carries a line
    /// of the check, the findings answered.
    fn heading(&self, layers: &[&Document], catalogue: Option<&crate::standards::Catalogue>) -> String {
        let entries = catalogue.map(|c| c.entries.as_slice()).unwrap_or_default();
        match self.field() {
            // Typing what a finding cites: the entries whose id begins as the last word
            // typed does, so an id is found without the page open.
            Field::Cites(n) => match &self.editing {
                Some(typed) if !entries.is_empty() => {
                    let said = typed.to_string();
                    let last = said.rsplit([' ', ',']).next().unwrap_or_default().to_lowercase();
                    let found: Vec<String> = entries.iter().filter(|e| e.id.to_lowercase().contains(&last)).take(6).map(|e| format!("{} {}", e.id, e.title)).collect();
                    match found.is_empty() {
                        true => format!("finding {} cites — no entry of the workbench's standards has {last:?} in its id", n + 1),
                        false => format!("finding {} cites — {}", n + 1, found.join("   ")),
                    }
                }
                _ => format!("finding {} cites — the entries of the workbench's standards it is about, by id", n + 1),
            },
            Field::AcceptedBy(n) => format!("finding {} is accepted — by whom", n + 1),
            Field::Until(n) => format!("finding {} is accepted — the last day it stands; listed again the day after", n + 1),
            Field::Why(n) => format!("finding {} is accepted — why it may stand until then", n + 1),
            Field::Finding(n) => {
                let mut said = vec![format!("finding {}", n + 1)];
                if let Some(f) = self.review.findings.get(n) {
                    if f.weight != Weight::None {
                        said.push(format!("{}: {}", f.weight.name(), f.weight.what()));
                    }
                    if !f.files.is_empty() {
                        said.push(format!("about {}", f.files.join(", ")));
                    }
                    if !f.about.is_empty() {
                        let names: Vec<String> = f.about.iter().map(|r| crate::ontology::review::named(layers, r).unwrap_or_else(|| "a shape that is not there".into())).collect();
                        said.push(format!("about {}", names.join(", ")));
                    }
                    if !f.check.is_empty() {
                        said.push("listed by --check".into());
                    }
                    if !f.cites.is_empty() {
                        let cited: Vec<String> = f.cites.iter().map(|id| match entries.iter().find(|e| e.id == *id) {
                            Some(e) => format!("{id} {}", e.title),
                            None if entries.is_empty() => id.clone(),
                            None => format!("{id} (not in the workbench's standards)"),
                        }).collect();
                        said.push(format!("cites {}", cited.join(", ")));
                    }
                    if let Some(a) = &f.accepted {
                        said.push(format!("accepted until {}", if a.until.is_empty() { "a day not yet given" } else { a.until.as_str() }));
                    }
                }
                said.join(" — ")
            }
            Field::Recommendation(n) => match self.review.recommendations.get(n).map(|r| r.answers.as_slice()) {
                Some([]) | None => format!("recommendation {}", n + 1),
                Some(answers) => format!("recommendation {} — answers finding {}", n + 1, answers.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
            },
            Field::AddFinding => "a new finding".into(),
            Field::AddRecommendation => "a new recommendation".into(),
            f => f.name(),
        }
    }

    /// `i`, `enter` or a click on a row that is typed: type into it. On `add` a new row
    /// is begun — numbered as the next of its list, typed into at once, `add` moved
    /// down under it — so what is being written is seen where it will be.
    ///
    /// (`add` was typed into itself, and the row took its number when enter kept it: a
    /// click on add showed a cursor on a row called add, and nothing that looked like
    /// the finding it was about to be.)
    pub fn step_in(&mut self) {
        match self.field() {
            add @ (Field::AddFinding | Field::AddRecommendation) => {
                // The cursor's place in the rows is now the new row's.
                self.adding = Some(add);
                self.editing = Some(Input::new(""));
            }
            // The summary is a paragraph or several: a textarea, in the pane.
            Field::Summary => self.area = Some(markdown::State::editing(&self.review.summary)),
            f if f.typed() => self.editing = Some(Input::new(self.value(f).into_owned())),
            _ => {}
        }
    }

    /// Whether a row is being typed into: a field, or the summary's textarea.
    pub fn typing(&self) -> bool {
        self.editing.is_some() || self.area.is_some()
    }

    /// Keep the summary as it is typed, line breaks and all, and leave the textarea.
    pub fn commit_area(&mut self) {
        if let Some(ed) = self.area.take() {
            self.review.summary = ed.text().trim().to_string();
        }
        self.area_marking = false;
    }

    /// The mouse in the summary's text, at a screen cell: a click puts the cursor on
    /// the letter there, a double click marks the word, a triple its paragraph, a drag marks from where the
    /// button went down — by the layout the text was drawn with. Whether the cell was
    /// in the text at all; a drag is taken wherever it has got to.
    pub fn area_mouse(&mut self, col: u16, row: u16, what: AreaMouse) -> bool {
        let (Some(ed), Some((at, top))) = (&mut self.area, self.area_at.get()) else { return false };
        let inside = col >= at.x && col < at.right() && row >= at.y && row < at.bottom();
        if !inside && what != AreaMouse::Drag {
            return false;
        }
        let frame = canvas::text_box(at.x as f64, at.y as f64 - top as f64, at.width as usize);
        let place = canvas::edit_place(&frame, &ed.text(), (col as f64, row as f64), (0.0, 0.0));
        match what {
            AreaMouse::Click => ed.put_cursor(place),
            AreaMouse::Word => ed.mark_word(place),
            AreaMouse::Paragraph => ed.mark_paragraph(place),
            AreaMouse::Drag => ed.mark_to(place),
        }
        self.area_marking = matches!(what, AreaMouse::Click | AreaMouse::Drag);
        true
    }

    /// The finding or the recommendation the cursor is on, if it is on one: which list,
    /// its place there, and what it says. What `d` asks about.
    pub fn listed(&self) -> Option<(bool, usize, &str)> {
        match self.field() {
            Field::Finding(n) => self.review.findings.get(n).map(|f| (true, n, f.says.as_str())),
            Field::Recommendation(n) => self.review.recommendations.get(n).map(|r| (false, n, r.says.as_str())),
            _ => None,
        }
    }

    /// Take a finding or a recommendation out of its list: those after it are numbered
    /// one less, and the cursor is on the row that took its place.
    pub fn remove(&mut self, finding: bool, n: usize) {
        if self.typing() {
            return;
        }
        match finding {
            true => self.review.remove_finding(n),
            false if n < self.review.recommendations.len() => drop(self.review.recommendations.remove(n)),
            false => {}
        }
    }

    /// Keep what was typed in the row it was typed into. A finding or a recommendation
    /// typed blank is taken out, and a new one typed blank is not added.
    pub fn commit(&mut self, text: &str) {
        let text = text.trim().to_string();
        // A row past the list's end is the one being added: kept, it is the list's next.
        // One typed over keeps what it carries beside its words.
        let field = self.field();
        let review = &mut self.review;
        let kept = !text.is_empty();
        match field {
            Field::Title => self.block.title = text,
            Field::Description => self.block.description = text,
            Field::Project => self.block.project = text,
            Field::Revision => self.block.revision = text,
            Field::DrawnBy => self.block.drawn_by = text,
            Field::Reviewer => review.reviewer = text,
            Field::Role => review.role = text,
            Field::DraftedBy => review.drafted_by = text,
            Field::Reviewed => review.date = text,
            Field::Summary => review.summary = text,
            Field::Finding(n) => match (text.is_empty(), n < review.findings.len()) {
                (true, true) => review.remove_finding(n),
                (false, true) => review.findings[n].says = text,
                (false, false) => review.findings.push(text.into()),
                (true, false) => {}
            },
            Field::Recommendation(n) => match (text.is_empty(), n < review.recommendations.len()) {
                (true, true) => drop(review.recommendations.remove(n)),
                (false, true) => review.recommendations[n].says = text,
                (false, false) => review.recommendations.push(text.into()),
                (true, false) => {}
            },
            // The ids as they are typed, a space or a comma between. Left empty on a
            // finding nobody accepted, the row is put away and the cursor is the finding's.
            Field::Cites(n) => {
                if let Some(f) = review.findings.get_mut(n) {
                    f.cites = text.split([' ', ',']).map(str::trim).filter(|id| !id.is_empty()).map(str::to_string).collect();
                }
                self.citing = None;
                if !self.rows().contains(&Field::Cites(n)) {
                    self.stand_on(Field::Finding(n));
                }
            }
            Field::AcceptedBy(n) | Field::Until(n) | Field::Why(n) => {
                if let Some(a) = review.findings.get_mut(n).and_then(|f| f.accepted.as_mut()) {
                    match field {
                        Field::AcceptedBy(_) => a.by = text,
                        Field::Until(_) => a.until = text,
                        _ => a.why = text,
                    }
                }
            }
            Field::AddFinding | Field::AddRecommendation | Field::Place | Field::Sheet | Field::Decision => {}
        }
        // One just added and kept: the cursor goes down to add, for the next. Typed
        // blank it is not added, and add is back in the row the cursor is on.
        if self.adding.take().is_some() && kept {
            self.sel += 1;
        }
        self.editing = None;
    }

    /// Whether the review can be filed and the next begun: it has a decision.
    pub fn renewable(&self) -> bool {
        self.part.reviews() && self.review.decision != Decision::Pending
    }

    /// `N`: file this review in the history, as it stands and with the revision it was
    /// of, and begin the next. Nothing without a decision — there is nothing to file.
    pub fn renew(&mut self) {
        if self.renewable() && !self.typing() {
            self.review.renew(&self.block.revision);
            self.sel = Field::REVIEW.len();
        }
    }

    /// The dialog's lines, top to bottom: a heading, a row by its place in
    /// [`State::rows`], a past review, or nothing.
    fn lines(&self) -> Vec<Lay> {
        let mut lines = vec![Lay::Blank];
        for (i, f) in self.rows().into_iter().enumerate() {
            match f {
                Field::Summary => lines.push(Lay::Blank),
                Field::Finding(0) => lines.extend([Lay::Blank, Lay::Part("findings".into())]),
                Field::AddFinding if self.review.findings.is_empty() && self.adding != Some(Field::AddFinding) => lines.extend([Lay::Blank, Lay::Part("findings".into())]),
                Field::Recommendation(0) => lines.extend([Lay::Blank, Lay::Part("recommendations".into())]),
                Field::AddRecommendation if self.review.recommendations.is_empty() && self.adding != Some(Field::AddRecommendation) => lines.extend([Lay::Blank, Lay::Part("recommendations".into())]),
                _ => {}
            }
            lines.push(Lay::Row(i, f));
        }
        if self.part.reviews() && !self.review.history.is_empty() {
            lines.extend([Lay::Blank, Lay::Part("history — the reviews before this one, on the sheet".into())]);
            for (n, past) in self.review.history.iter().enumerate() {
                let revision = if past.revision.is_empty() { String::new() } else { format!("revision {}   ", past.revision) };
                lines.push(Lay::Part(format!("  {}   {}   {revision}{}   {}", n + 1, past.date, past.decision.name(), past.reviewer)));
            }
        }
        lines
    }

    /// The rows the pane under the review's rows has.
    fn pane(&self) -> u16 {
        if self.part.reviews() { PANE } else { 0 }
    }

    /// How tall the dialog is with every row shown.
    pub fn height(&self) -> u16 {
        self.lines().len() as u16 + self.pane() + 5
    }
}

/// A line of the dialog.
#[derive(Clone)]
enum Lay {
    Blank,
    Part(String),
    Row(usize, Field),
}

pub const WIDTH: u16 = 96;
/// How wide the ✕ at the end of a finding's row is: the mark and a cell either side, as
/// a tab's is.
const REMOVE: u16 = 3;
/// The pane under the review's rows: a rule's worth of air, and this many lines of text.
const PANE: u16 = 6;

pub struct Dialog<'a> {
    pub state: &'a State,
    /// The tab's name, for the review's strip — or, of a portfolio's review, the folder's.
    pub tab: &'a str,
    /// The tab's diagrams: what the shapes a finding is about are called.
    pub layers: Vec<&'a Document>,
    /// The workbench's catalogue of standards, where it has one: what an id a finding
    /// cites is the id of.
    pub catalogue: Option<&'a crate::standards::Catalogue>,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let t = theme::t();
        let title = match s.part {
            Part::Block => "diagram settings — the title block of this tab".to_string(),
            Part::Review => format!("review {} — {}{}", s.review.history.len() + 1, self.tab, if s.review.in_progress() { " — in progress" } else { "" }),
            Part::Portfolio => format!("portfolio review {} — {}{}{}", s.review.history.len() + 1, self.tab, s.folder.as_ref().map(|(_, under)| format!(" — {under}")).unwrap_or_default(), if s.review.in_progress() { " — in progress" } else { "" }),
        };
        let inner = chrome::panel(buf, area, &title, t.green);
        let hint = match (s.typing(), s.part) {
            (true, _) if s.area.is_some() => " type   enter: new line   arrows, click: move   double click: mark a word   esc: done",
            (true, _) => " type   ← → home end, click: move   double click: mark a word   enter or esc: done",
            (false, Part::Block) => " click a row to change it   j/k field   i type   h/l choose   esc close",
            (false, Part::Review) => " i type  j/k row  h/l weigh  a accept  c cite  1-9 answers  d delete  s save draft  N new review  esc close",
            (false, Part::Portfolio) => " i type  j/k row  h/l weigh  a accept  c cite  1-9 answers  d delete  N new review  s or esc: save and close",
        };
        let body = chrome::hint(buf, inner, hint);
        // The rows that fit, with the cursor's among them: a review with many findings is
        // taller than the screen, and the window goes down with the cursor.
        let all = s.lines();
        let pane = s.pane().min(body.height.saturating_sub(4)) as usize;
        let room = (body.height as usize).saturating_sub(2 + pane).max(1);
        let on = all.iter().position(|l| matches!(l, Lay::Row(i, _) if *i == s.sel)).unwrap_or(0);
        let from = if all.len() <= room { 0 } else { (on + 2).saturating_sub(room).min(all.len() - room) };
        let mut lines: Vec<Line> = Vec::new();
        let mut drawn = Vec::new();
        let across = (body.width as usize).saturating_sub(13 + 2 + 24);
        let mut typed_at = None;
        let mut area_rows: Option<Rect> = None;
        for (n, lay) in all.iter().skip(from).take(room).enumerate() {
            let (i, f) = match lay {
                Lay::Blank => {
                    lines.push(Line::raw(""));
                    continue;
                }
                Lay::Part(name) => {
                    lines.push(Line::styled(format!(" {}", chrome::fit(name, body.width.saturating_sub(2) as usize)), Style::new().fg(t.dim)));
                    continue;
                }
                Lay::Row(i, f) => (*i, *f),
            };
            // A finding or a recommendation that is kept ends in a ✕ that deletes it: said
            // before its row, which is under it, so a press there is the ✕'s.
            let removable = !s.typing() && matches!(f, Field::Finding(_) | Field::Recommendation(_));
            if removable && body.width > 16 {
                drawn.push((Rect { x: body.right() - REMOVE, y: body.y + n as u16, width: REMOVE, height: 1 }, Hit::Remove(i)));
            }
            drawn.push((Rect { x: body.x, y: body.y + n as u16, width: body.width, height: 1 }, Hit::Row(i)));
            let on = i == s.sel;
            let name = format!("{}{:<12}", chrome::marker(on), s.label(f));
            // The row being typed into is left empty here and painted by its field after
            // the rows are drawn: the field knows where its cursor is.
            let (value, vs) = match (&s.editing, on) {
                (Some(_), true) => {
                    typed_at = Some(body.y + n as u16);
                    (String::new(), super::input::typed())
                }
                // A row is one line: a summary of several is read across.
                _ => (s.value(f).replace('\n', " "), if on { Style::new().fg(t.ink).bold() } else { Style::new().fg(t.muted) }),
            };
            let ns = if on { Style::new().fg(t.inverse).bg(t.green).bold() } else { Style::new().fg(t.green) };
            // What is being typed shows its end, where the typing is; what is read, its start.
            let value: String = if s.editing.is_some() && on { chrome::fit_end(&value, across) } else { chrome::fit(&value, across) };
            let pad = across.saturating_sub(value.chars().count());
            let mut row = vec![Span::styled(name, ns), Span::raw("  "), Span::styled(value, vs), Span::raw(" ".repeat(pad))];
            if removable {
                // The unit, out to where the ✕ is: the last cells of the row.
                let unit = format!("  {:<w$}", f.unit(), w = 22 - REMOVE as usize);
                row.extend([Span::styled(unit, Style::new().fg(t.dim)), Span::styled(format!(" {} ", super::markdown::CLOSE), Style::new().fg(t.red))]);
            } else {
                row.push(Span::styled(format!("  {}", f.unit()), Style::new().fg(t.dim)));
            }
            lines.push(Line::from(row));
        }
        while lines.len() < room.min(all.len()) {
            lines.push(Line::raw(""));
        }
        // The pane: the whole of what the cursor's row says, or of what is being typed
        // into it, wrapped — its last lines, where it is longer than the pane.
        if pane > 0 {
            let f = s.field();
            let (text, style) = match &s.editing {
                Some(text) => (text.shown(), Style::new().fg(t.ink)),
                None => (s.value(f).to_string(), Style::new().fg(t.ink)),
            };
            let what = chrome::fit(&s.heading(&self.layers, self.catalogue), body.width.saturating_sub(2) as usize);
            lines.push(Line::raw(""));
            lines.push(Line::styled(format!(" {what}"), Style::new().fg(t.dim)));
            let keep = pane.saturating_sub(2);
            if s.area.is_some() {
                // The textarea: its rows are left empty here and drawn by the editor's
                // own layout once the dialog's lines are down.
                area_rows = Some(Rect { x: body.x + 3, y: body.y + lines.len() as u16, width: body.width.saturating_sub(4).max(1), height: keep as u16 });
                lines.extend((0..keep).map(|_| Line::raw("")));
            } else {
                // A line each of what the row says, each wrapped: a summary's line
                // breaks are kept.
                let wrapped: Vec<String> = text.split('\n').flat_map(|line| match line.trim().is_empty() {
                    true => vec![String::new()],
                    false => chrome::wrap(line, (body.width as usize).saturating_sub(4).max(1)),
                }).collect();
                for l in wrapped.iter().skip(wrapped.len().saturating_sub(keep)) {
                    lines.push(Line::styled(format!("   {l}"), style));
                }
                for _ in wrapped.len().min(keep)..keep {
                    lines.push(Line::raw(""));
                }
            }
        }
        // The buttons, under the rows: what `esc` and `N` do, for a hand on the mouse.
        let y = body.y + lines.len() as u16 + 1;
        lines.push(Line::raw(""));
        let mut buttons = vec![(" Done ", Hit::Go, t.green)];
        // A review is worked on over days: saved as it stands, with its diagram's file.
        if s.part == Part::Review {
            buttons.push((" s  Save draft ", Hit::Save, t.muted));
        }
        if s.renewable() {
            buttons.push((" N  New review ", Hit::New, t.muted));
        }
        let mut spans = vec![Span::raw(" ")];
        let mut x = body.x + 1;
        for (label, hit, ground) in buttons {
            if y < body.bottom() {
                drawn.push((Rect { x, y, width: label.chars().count() as u16, height: 1 }, hit));
            }
            spans.push(Span::styled(label, Style::new().fg(t.inverse).bg(ground).bold()));
            spans.push(Span::raw("  "));
            x += label.chars().count() as u16 + 2;
        }
        lines.push(Line::from(spans));
        *s.drawn.borrow_mut() = drawn;
        Paragraph::new(lines).render(body, buf);
        // What is being typed, in its row: after the row's name and the gap, as wide as a
        // value is, with the cursor where it is.
        if let (Some(y), Some(field)) = (typed_at, &s.editing) {
            field.paint(buf, body.x + 13 + 2, y, across, super::input::typed());
        }
        // The summary's textarea: its words as they wrap, as many rows as the pane has
        // with the cursor's among them, what is marked on the selection's ground, and the
        // cursor a block where it is. One layout draws it and finds a click in it.
        let was = s.area_at.replace(None).map_or(0, |(_, top)| top);
        if let (Some(at), Some(ed)) = (area_rows, &s.area) {
            let text = ed.text();
            let whole = canvas::text_box(at.x as f64, at.y as f64, at.width as usize);
            let (rows, caret) = canvas::edit_lines(&whole, &text, ed.cursor());
            // The rows in sight: where they were, moved only as far as the cursor's row needs.
            let on = (caret.1 - at.y as f64).max(0.0) as usize;
            let was = was.min(rows.len().saturating_sub(1));
            let top = if on < was { on } else if on >= was + at.height as usize { on + 1 - at.height as usize } else { was };
            s.area_at.set(Some((at, top)));
            let shown = |y: f64| { let row = y - at.y as f64 - top as f64; (row >= 0.0 && row < at.height as f64).then(|| at.y + row as u16) };
            let inked = Style::new().fg(t.ink);
            for (x, y, words) in &rows {
                if let Some(y) = shown(*y) {
                    buf.set_stringn(x.round() as u16, y, words, at.width as usize, inked);
                }
            }
            if let Some(stretch) = ed.stretch() {
                for (x, y, c) in canvas::edit_marked(&whole, &text, stretch) {
                    if let Some(y) = shown(y) {
                        buf.set_string(x.round() as u16, y, c.to_string(), super::input::marked());
                    }
                }
            } else if let (Some(y), true) = (shown(caret.1), super::input::blink()) {
                let x = (caret.0.round() as u16).min(at.right().saturating_sub(1));
                let under = buf[(x, y)].symbol().chars().next().filter(|c| *c != ' ');
                match under {
                    Some(c) => buf.set_string(x, y, c.to_string(), Style::new().fg(t.inverse).bg(t.green).bold()),
                    None => buf.set_string(x, y, "█", Style::new().fg(t.green)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_what_is_typed_into_it_and_the_block_s_place_has_three() {
        let mut s = State::new(Part::Block, TitleBlock::default(), Review::default());
        assert_eq!(s.rows().len(), 6, "the title block's rows and no others");
        s.step_in();
        assert_eq!(s.editing.as_deref(), Some(""));
        s.commit("  Landing zone ");
        assert_eq!((s.block.title.as_str(), s.editing.is_none()), ("Landing zone", true));
        s.cycle(1);
        assert_eq!(s.block.place, Place::Bottom, "h and l do nothing on a row that is typed");
        s.move_by(-1);
        assert_eq!(s.field(), Field::Place);
        s.step_in();
        assert!(s.editing.is_none(), "and the place is chosen, not typed");
        s.cycle(1);
        assert_eq!((s.block.place, &*s.value(Field::Place)), (Place::Side, "side"));
        s.cycle(1);
        assert_eq!((s.block.place, &*s.value(Field::Place)), (Place::Off, "off"));
        s.cycle(1);
        assert_eq!(s.block.place, Place::Bottom);
        s.cycle(-1);
        assert_eq!(s.block.place, Place::Off, "and h steps back");
    }

    fn on(s: &mut State, f: Field) {
        s.sel = s.rows().iter().position(|row| *row == f).unwrap();
    }

    #[test]
    fn a_finding_is_a_row_and_one_typed_blank_is_taken_out() {
        let mut s = State::new(Part::Review, TitleBlock::default(), Review::default());
        on(&mut s, Field::AddFinding);
        s.step_in();
        s.commit("  The gateway has no second zone. ");
        assert_eq!(s.review.findings, ["The gateway has no second zone."]);
        assert_eq!(s.field(), Field::AddFinding, "and the cursor is on the row for the next");
        s.step_in();
        s.commit("");
        assert_eq!(s.review.findings.len(), 1, "nothing typed adds nothing");
        s.move_by(1);
        assert_eq!(s.field(), Field::AddRecommendation);
        s.step_in();
        s.commit("Draw the second zone.");
        assert_eq!(s.review.recommendations, ["Draw the second zone."]);
        on(&mut s, Field::Finding(0));
        s.step_in();
        s.commit(" ");
        assert!(s.review.findings.is_empty() && s.review.recommendations.len() == 1);
        on(&mut s, Field::Summary);
        s.step_in();
        s.commit("Sound, with one gap.");
        assert_eq!(s.review.summary, "Sound, with one gap.");
    }

    #[test]
    fn a_decision_is_one_of_four_and_is_dated_the_day_it_is_chosen() {
        let mut s = State::new(Part::Review, TitleBlock::default(), Review::default());
        on(&mut s, Field::Decision);
        s.cycle(-1);
        assert_eq!(s.review.decision, Decision::Rejected);
        assert_eq!(s.review.date.len(), 10, "dated today");
        s.review.date = "2026-01-02".into();
        s.cycle(1);
        s.cycle(1);
        assert_eq!((s.review.decision, s.review.date.as_str()), (Decision::Approved, "2026-01-02"), "a date typed is kept");
        on(&mut s, Field::Sheet);
        s.cycle(1);
        assert!(s.review.enabled);
    }

    #[test]
    fn a_review_with_a_decision_is_filed_and_the_next_begun_by_the_same_reviewer() {
        let block = TitleBlock { revision: "B".into(), ..Default::default() };
        let mut s = State::new(Part::Review, block, Review::default());
        s.renew();
        assert!(s.review.history.is_empty(), "with no decision there is nothing to file");
        s.review = Review { enabled: true, reviewer: "R. E. Viewer".into(), role: "architect".into(), date: "2026-12-15".into(), decision: Decision::Conditional, summary: "Sound.".into(), findings: vec!["One zone.".into()], recommendations: vec!["Add one.".into()], drafted_by: String::new(), of: "abc".into(), lines: String::new(), standards: String::new(), history: Vec::new() };
        s.renew();
        let past = &s.review.history[0];
        assert_eq!((past.decision, past.revision.as_str(), past.date.as_str(), past.of.as_str(), past.findings.len()), (Decision::Conditional, "B", "2026-12-15", "abc", 1));
        let now = &s.review;
        assert_eq!((now.enabled, now.reviewer.as_str(), now.role.as_str(), now.decision), (true, "R. E. Viewer", "architect", Decision::Pending));
        assert!(now.date.is_empty() && now.summary.is_empty() && now.findings.is_empty() && now.recommendations.is_empty() && now.of.is_empty());
        assert_eq!(s.field(), Field::Summary, "and the cursor is where the next is written");
        assert!(!s.renewable());
    }
}
