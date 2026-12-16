//! The title block's dialog and the review's — `:settings` and `:review`.
//!
//! What a tab says of itself on what is exported of it, in two dialogs of one grammar
//! ([`Part`]): the title block, drawn on every sheet, and the review, a sheet of its own
//! after the diagrams. Rows — `j`/`k` to a row, `i` or `enter` to type into it, `h`/`l` on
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

use super::{chrome, theme};
use crate::model::{Decision, Place, Review, TitleBlock};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// Which of the two dialogs this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// `:settings`: the title block.
    Block,
    /// `:review`: the review.
    Review,
}

/// What a click in the dialog lands on: a row, or a button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(usize),
    /// The button: what is typed is kept as it is typed, so all it does is close.
    Go,
    /// The review's second button, `N`: file this review and begin the next.
    New,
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
    Reviewed,
    Decision,
    Summary,
    /// A finding of the review, by its place.
    Finding(usize),
    /// The row a new finding is typed into.
    AddFinding,
    Recommendation(usize),
    AddRecommendation,
}

impl Field {
    /// The title block's rows.
    const BLOCK: [Field; 6] = [Field::Title, Field::Description, Field::Project, Field::Revision, Field::DrawnBy, Field::Place];
    /// The review's rows before what the reviewer writes.
    const REVIEW: [Field; 5] = [Field::Sheet, Field::Reviewer, Field::Role, Field::Reviewed, Field::Decision];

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
            Field::Reviewed => "reviewed on".into(),
            Field::Decision => "decision".into(),
            Field::Summary => "summary".into(),
            Field::Finding(n) | Field::Recommendation(n) => format!("{}", n + 1),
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
            Field::Place => "bottom / side",
            Field::Sheet => "off / on: exported",
            Field::Reviewer => "a name",
            Field::Role => "text",
            Field::Reviewed => "a date: 2026-12-15",
            Field::Decision => "h/l: one of four",
            Field::Summary => "a paragraph",
            Field::Finding(_) | Field::Recommendation(_) => "blank: remove it",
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
    pub editing: Option<String>,
    /// Where each row and button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl State {
    pub fn new(part: Part, block: TitleBlock, review: Review) -> State {
        State { part, block, review, sel: 0, editing: None, drawn: Default::default() }
    }

    /// The rows, top to bottom. The block's six; or the review's five, its summary, a
    /// row a finding and the row one is added in, and the same of the recommendations.
    /// The one place the rows are listed.
    pub fn rows(&self) -> Vec<Field> {
        if self.part == Part::Block {
            return Field::BLOCK.to_vec();
        }
        let findings = (0..self.review.findings.len()).map(Field::Finding);
        let recommendations = (0..self.review.recommendations.len()).map(Field::Recommendation);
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

    pub fn value(&self, f: Field) -> &str {
        match f {
            Field::Title => &self.block.title,
            Field::Description => &self.block.description,
            Field::Project => &self.block.project,
            Field::Revision => &self.block.revision,
            Field::DrawnBy => &self.block.drawn_by,
            Field::Place => self.block.place.name(),
            Field::Sheet => if self.review.enabled { "on" } else { "off" },
            Field::Reviewer => &self.review.reviewer,
            Field::Role => &self.review.role,
            Field::Reviewed => &self.review.date,
            Field::Decision => self.review.decision.name(),
            Field::Summary => &self.review.summary,
            Field::Finding(n) => self.review.findings.get(n).map_or("", |s| s.as_str()),
            Field::Recommendation(n) => self.review.recommendations.get(n).map_or("", |s| s.as_str()),
            Field::AddFinding | Field::AddRecommendation => "",
        }
    }

    /// `h`/`l` on a row that is chosen: `by` is one step right or left. The block's place
    /// and the review sheet have two, so either way is the other; the decision has four.
    /// A decision chosen with no date yet is dated today — the day it is recorded.
    pub fn cycle(&mut self, by: isize) {
        match self.field() {
            Field::Place => {
                self.block.place = match self.block.place {
                    Place::Bottom => Place::Side,
                    Place::Side => Place::Bottom,
                }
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
            _ => {}
        }
    }

    pub fn step_in(&mut self) {
        if self.field().typed() {
            self.editing = Some(self.value(self.field()).to_string());
        }
    }

    /// Keep what was typed in the row it was typed into. A finding or a recommendation
    /// typed blank is taken out, and a new one typed blank is not added.
    pub fn commit(&mut self, text: &str) {
        let text = text.trim().to_string();
        let listed = |list: &mut Vec<String>, n: usize, text: String| if text.is_empty() { drop(list.remove(n)) } else { list[n] = text };
        match self.field() {
            Field::Title => self.block.title = text,
            Field::Description => self.block.description = text,
            Field::Project => self.block.project = text,
            Field::Revision => self.block.revision = text,
            Field::DrawnBy => self.block.drawn_by = text,
            Field::Reviewer => self.review.reviewer = text,
            Field::Role => self.review.role = text,
            Field::Reviewed => self.review.date = text,
            Field::Summary => self.review.summary = text,
            Field::Finding(n) => listed(&mut self.review.findings, n, text),
            Field::Recommendation(n) => listed(&mut self.review.recommendations, n, text),
            // The cursor goes down with the row, to the next one to type.
            Field::AddFinding if !text.is_empty() => {
                self.review.findings.push(text);
                self.sel += 1;
            }
            Field::AddRecommendation if !text.is_empty() => {
                self.review.recommendations.push(text);
                self.sel += 1;
            }
            Field::AddFinding | Field::AddRecommendation | Field::Place | Field::Sheet | Field::Decision => {}
        }
        self.editing = None;
    }

    /// Whether the review can be filed and the next begun: it has a decision.
    pub fn renewable(&self) -> bool {
        self.part == Part::Review && self.review.decision != Decision::Pending
    }

    /// `N`: file this review in the history, as it stands and with the revision it was
    /// of, and begin the next. Nothing without a decision — there is nothing to file.
    pub fn renew(&mut self) {
        if self.renewable() && self.editing.is_none() {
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
                Field::AddFinding if self.review.findings.is_empty() => lines.extend([Lay::Blank, Lay::Part("findings".into())]),
                Field::Recommendation(0) => lines.extend([Lay::Blank, Lay::Part("recommendations".into())]),
                Field::AddRecommendation if self.review.recommendations.is_empty() => lines.extend([Lay::Blank, Lay::Part("recommendations".into())]),
                _ => {}
            }
            lines.push(Lay::Row(i, f));
        }
        if self.part == Part::Review && !self.review.history.is_empty() {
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
        if self.part == Part::Review { PANE } else { 0 }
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
/// The pane under the review's rows: a rule's worth of air, and this many lines of text.
const PANE: u16 = 6;

pub struct Dialog<'a> {
    pub state: &'a State,
    /// The tab's name, for the review's strip.
    pub tab: &'a str,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let t = theme::t();
        let title = match s.part {
            Part::Block => "diagram settings — the title block of this tab".to_string(),
            Part::Review => format!("review {} — {}", s.review.history.len() + 1, self.tab),
        };
        let inner = chrome::panel(buf, area, &title, t.green);
        let hint = match (s.editing.is_some(), s.part) {
            (true, _) => " type, then enter or esc to leave the field",
            (false, Part::Block) => " click a row to change it   j/k field   i type   h/l choose   esc close",
            (false, Part::Review) => " click a row to change it   j/k row   i type   h/l choose   N new review   esc close",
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
            drawn.push((Rect { x: body.x, y: body.y + n as u16, width: body.width, height: 1 }, Hit::Row(i)));
            let on = i == s.sel;
            let name = format!("{}{:<12}", chrome::marker(on), f.name());
            let (value, vs) = match (&s.editing, on) {
                (Some(text), true) => (format!("{text}█"), Style::new().fg(t.green).bold()),
                _ => (s.value(f).to_string(), if on { Style::new().fg(t.ink).bold() } else { Style::new().fg(t.muted) }),
            };
            let ns = if on { Style::new().fg(t.inverse).bg(t.green).bold() } else { Style::new().fg(t.green) };
            // What is being typed shows its end, where the typing is; what is read, its start.
            let value: String = if s.editing.is_some() && on { chrome::fit_end(&value, across) } else { chrome::fit(&value, across) };
            let pad = across.saturating_sub(value.chars().count());
            lines.push(Line::from(vec![Span::styled(name, ns), Span::raw("  "), Span::styled(value, vs), Span::raw(" ".repeat(pad)), Span::styled(format!("  {}", f.unit()), Style::new().fg(t.dim))]));
        }
        while lines.len() < room.min(all.len()) {
            lines.push(Line::raw(""));
        }
        // The pane: the whole of what the cursor's row says, or of what is being typed
        // into it, wrapped — its last lines, where it is longer than the pane.
        if pane > 0 {
            let f = s.field();
            let (text, style) = match &s.editing {
                Some(text) => (format!("{text}█"), Style::new().fg(t.green)),
                None => (s.value(f).to_string(), Style::new().fg(t.ink)),
            };
            let what = match f {
                Field::Finding(n) => format!("finding {}", n + 1),
                Field::Recommendation(n) => format!("recommendation {}", n + 1),
                Field::AddFinding => "a new finding".into(),
                Field::AddRecommendation => "a new recommendation".into(),
                f => f.name(),
            };
            lines.push(Line::raw(""));
            lines.push(Line::styled(format!(" {what}"), Style::new().fg(t.dim)));
            let wrapped = chrome::wrap(&text, (body.width as usize).saturating_sub(4).max(1));
            let keep = pane.saturating_sub(2);
            for l in wrapped.iter().skip(wrapped.len().saturating_sub(keep)) {
                lines.push(Line::styled(format!("   {l}"), style));
            }
            for _ in wrapped.len().min(keep)..keep {
                lines.push(Line::raw(""));
            }
        }
        // The buttons, under the rows: what `esc` and `N` do, for a hand on the mouse.
        let y = body.y + lines.len() as u16 + 1;
        lines.push(Line::raw(""));
        let mut buttons = vec![(" Done ", Hit::Go, t.green)];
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_what_is_typed_into_it_and_the_block_s_place_has_two() {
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
        assert_eq!((s.block.place, s.value(Field::Place)), (Place::Side, "side"));
        s.cycle(1);
        assert_eq!(s.block.place, Place::Bottom);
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
        s.review = Review { enabled: true, reviewer: "R. E. Viewer".into(), role: "architect".into(), date: "2026-12-15".into(), decision: Decision::Conditional, summary: "Sound.".into(), findings: vec!["One zone.".into()], recommendations: vec!["Add one.".into()], of: "abc".into(), history: Vec::new() };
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
