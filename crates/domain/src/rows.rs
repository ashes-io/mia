//! Which rows a conversation has: one for whatever is said, one for each stretch of work in
//! between, and one for each turn that is over, which stands for all that was done in it.

use std::mem;

use crate::{Act, Entry, Inquiry, Live, Notice, Passage, Subject};

/// Where an entry stands in its transcript, counted from the first one that was known here.
/// Earlier ones that are loaded later have places below zero, so the others keep theirs.
pub type Place = isize;

/// One row of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Something that stands for itself, whether the turn it belongs to is folded or not.
    Entry(Place),
    /// What the agent says to the user.
    Said(Place),
    /// Something that is of no interest once the turn is over.
    Aside(Place),
    /// What the agent did or thought without a word to the user in between.
    Steps(Vec<Step>),
    /// What the agent did in a turn that is over. The rows it shows come after it.
    Turn(Turn),
    /// What the agent is saying.
    Writing,
    /// How things stand now. Always the last row.
    Now,
}

/// One thing that the agent did or thought.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Entry(Place),
    /// Something done in mia that others see. It stays in sight when the turn folds.
    Act(Place),
    /// What the agent is thinking.
    Thinking,
    /// A tool at work, by the name of its call.
    Running(String),
}

/// A turn that is over, or the part of it before or after somebody else said something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// All its rows, as they were while it went on. There is at least one.
    rows: Vec<Row>,
    is_open: bool,
}

impl Turn {
    /// Whether all its rows are shown.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The places of its entries.
    pub fn places(&self) -> impl Iterator<Item = Place> {
        self.rows.iter().flat_map(places)
    }

    /// The place of its first entry.
    pub fn begin(&self) -> Place {
        self.places()
            .next()
            .expect("a turn that is over has entries")
    }

    /// The place of its last entry.
    pub fn end(&self) -> Place {
        self.places()
            .last()
            .expect("a turn that is over has entries")
    }

    /// All of it if it is open, and otherwise what was said last and what was done in mia.
    fn shown(&self) -> Vec<Row> {
        if self.is_open {
            return self.rows.clone();
        }
        let is_said = |row: &Row| matches!(row, Row::Said(_));
        let last_said = self.rows.iter().rposition(is_said);
        let mut shown = Vec::new();
        for (nth, row) in self.rows.iter().enumerate() {
            match row {
                Row::Steps(steps) => {
                    let acts = steps.iter().filter(|step| matches!(step, Step::Act(_)));
                    acts.for_each(|act| add_step(&mut shown, act.clone()));
                }
                _ if Some(nth) == last_said => shown.push(row.clone()),
                _ => {}
            }
        }
        shown
    }
}

/// How many rows came to be when earlier entries became known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Earlier {
    /// Before the row that was the first.
    pub before: usize,
    /// So many rows right after it are gone, because the first is a turn that says more now.
    pub gone: usize,
    /// In their place, or else before the others of the turn.
    pub within: usize,
}

/// The rows of one conversation. Whatever goes on now stands below the transcript, and keeps its
/// row when it becomes a part of that.
#[derive(Default)]
pub struct Rows {
    rows: Vec<Row>,
    /// How many rows would be there if nothing went on now.
    settled: usize,
    /// How many steps the last of those would have, if it is one of steps.
    settled_steps: usize,
    /// The first row of the turn that is not over.
    present: usize,
    /// The user has written something for the shell, and what came of it is not known yet.
    awaits_shell: bool,
}

impl Rows {
    /// From the first to the last.
    pub fn all(&self) -> &[Row] {
        &self.rows
    }

    /// Adds entries at the end and brings what goes on now up to date. Returns the first row that
    /// may look different. A turn that ends with this folds if it `may`, and otherwise stays as
    /// it is.
    pub fn follow<'a>(
        &mut self,
        entries: impl Iterator<Item = (Place, &'a Entry)>,
        live: &Live,
        may_fold: bool,
    ) -> usize {
        self.rows.truncate(self.settled);
        let settled_steps = self.settled_steps;
        if let Some(Row::Steps(steps)) = self.rows.last_mut() {
            steps.truncate(settled_steps);
        }
        // Another step may join the last row.
        let changed = match self.rows.last() {
            Some(Row::Steps(_)) => self.rows.len() - 1,
            _ => self.rows.len(),
        };
        let present = self.present;
        let has_folded = add_entries(
            &mut self.rows,
            &mut self.present,
            &mut self.awaits_shell,
            entries,
            may_fold,
        );
        self.settled = self.rows.len();
        self.settled_steps = match self.rows.last() {
            Some(Row::Steps(steps)) => steps.len(),
            _ => 0,
        };
        add_live(&mut self.rows, live);
        if has_folded { present } else { changed }
    }

    /// Adds entries at the beginning. What somebody may be reading stays as it is: the first row
    /// is never joined by others, unless it is a turn of which the beginning becomes known.
    pub fn precede<'a>(&mut self, entries: impl Iterator<Item = (Place, &'a Entry)>) -> Earlier {
        let mut earlier = Vec::new();
        let mut present = 0;
        add_entries(&mut earlier, &mut present, &mut false, entries, true);
        let (mut gone, mut within) = (0, Vec::new());
        match self.rows.first_mut() {
            _ if self.present == 0 => self.present = present,
            Some(Row::Turn(turn)) => {
                let begun = earlier.split_off(present);
                let of_others = begun.iter().rposition(|row| !folds(row));
                let (others, own) = begun.split_at(of_others.map_or(0, |nth| nth + 1));
                earlier.extend(fold(others.to_vec()));
                if !turn.is_open {
                    gone = turn.shown().len();
                }
                turn.rows.splice(0..0, own.to_vec());
                within = match turn.is_open {
                    true => own.to_vec(),
                    false => turn.shown(),
                };
                self.present = self.present + earlier.len() + within.len() - gone;
            }
            Some(first) => {
                if !folds(first) {
                    let begun = earlier.split_off(present);
                    earlier.extend(fold(begun));
                }
                self.present += earlier.len();
            }
            None => {}
        }
        let added = Earlier {
            before: earlier.len(),
            gone,
            within: within.len(),
        };
        self.settled = self.settled + added.before + added.within - gone;
        let after_first = 1.min(self.rows.len());
        self.rows.splice(after_first..after_first + gone, within);
        self.rows.splice(0..0, earlier);
        added
    }

    /// Opens a turn, or folds it again. Returns how many rows after it are replaced, and by how
    /// many.
    pub fn toggle(&mut self, nth: usize) -> (usize, usize) {
        let Some(Row::Turn(turn)) = self.rows.get_mut(nth) else {
            return (0, 0);
        };
        let before = turn.shown().len();
        turn.is_open = !turn.is_open;
        let shown = turn.shown();
        let after = shown.len();
        self.rows.splice(nth + 1..nth + 1 + before, shown);
        self.settled = self.settled + after - before;
        self.present = self.present + after - before;
        (before, after)
    }

    /// The row in which an entry is shown, or the folded turn it belongs to.
    pub fn of(&self, place: Place) -> Option<usize> {
        let shows = |row: &Row| places(row).any(|it| it == place);
        let shown = self.rows.iter().position(shows);
        shown.or_else(|| {
            let has = |row: &Row| matches!(row, Row::Turn(turn) if turn.rows.iter().any(shows));
            self.rows.iter().position(has)
        })
    }
}

/// The entries that a row shows.
fn places(row: &Row) -> impl Iterator<Item = Place> {
    let (one, steps) = match row {
        Row::Entry(place) | Row::Said(place) | Row::Aside(place) => (Some(*place), &[][..]),
        Row::Steps(steps) => (None, &steps[..]),
        Row::Turn(_) | Row::Writing | Row::Now => (None, &[][..]),
    };
    let steps = steps.iter().filter_map(|step| match step {
        Step::Entry(place) | Step::Act(place) => Some(*place),
        Step::Thinking | Step::Running(_) => None,
    });
    one.into_iter().chain(steps)
}

/// Whether a row is a part of what a turn that is over folds into one.
fn folds(row: &Row) -> bool {
    matches!(row, Row::Said(_) | Row::Aside(_) | Row::Steps(_))
}

/// The rows of a turn that is over. What others said in it stays, and so does everything if
/// nothing would be folded away, or if the agent neither did nor said anything.
fn fold(rows: Vec<Row>) -> Vec<Row> {
    let mut folded = Vec::new();
    let stretches = rows.chunk_by(|one, next| folds(one) && folds(next));
    for stretch in stretches {
        let turn = Turn {
            rows: stretch.to_vec(),
            is_open: false,
        };
        let shown = turn.shown();
        let has_work = |row: &Row| matches!(row, Row::Said(_) | Row::Steps(_));
        if stretch.iter().all(folds) && stretch.iter().any(has_work) && shown != stretch {
            folded.push(Row::Turn(turn));
            folded.extend(shown);
        } else {
            folded.extend_from_slice(stretch);
        }
    }
    folded
}

/// Returns whether a turn has folded. `present` is where the turn begins that is not over.
fn add_entries<'a>(
    rows: &mut Vec<Row>,
    present: &mut usize,
    awaits_shell: &mut bool,
    entries: impl Iterator<Item = (Place, &'a Entry)>,
    may_fold: bool,
) -> bool {
    let mut has_folded = false;
    for (place, entry) in entries {
        match entry {
            Entry::User(words) => {
                *awaits_shell = words.for_shell().is_some();
                rows.push(Row::Entry(place));
            }
            // The user wants to see what it printed.
            Entry::Tool { .. } if mem::take(awaits_shell) => rows.push(Row::Entry(place)),
            entry if is_step(entry) => add_step(rows, Step::Entry(place)),
            Entry::Act(Act::Proposed(..) | Act::Began(_)) => rows.push(Row::Entry(place)),
            Entry::Act(_) => add_step(rows, Step::Act(place)),
            Entry::Passage(_) => rows.push(Row::Said(place)),
            Entry::Answered { .. }
            | Entry::Notice(
                Notice::Compacted
                | Notice::Remark(_)
                | Notice::NoSuchCommand(_)
                | Notice::NoGoal
                | Notice::Nudged(_),
            ) => {
                rows.push(Row::Aside(place));
            }
            Entry::Ended { .. } => {
                *awaits_shell = false;
                if may_fold {
                    let turn = rows.split_off(*present);
                    rows.extend(fold(turn));
                    has_folded = true;
                }
                rows.push(Row::Entry(place));
                *present = rows.len();
            }
            _ => rows.push(Row::Entry(place)),
        }
    }
    has_folded
}

fn add_live(rows: &mut Vec<Row>, live: &Live) {
    match &live.writing {
        Some(Passage::Text(_)) => rows.push(Row::Writing),
        Some(Passage::Reasoning(_)) => add_step(rows, Step::Thinking),
        None => {}
    }
    for running in &live.running {
        add_step(rows, Step::Running(running.call.id.clone()));
    }
    rows.push(Row::Now);
}

fn add_step(rows: &mut Vec<Row>, step: Step) {
    match rows.last_mut() {
        Some(Row::Steps(steps)) => steps.push(step),
        _ => rows.push(Row::Steps(vec![step])),
    }
}

fn is_step(entry: &Entry) -> bool {
    match entry {
        Entry::Tool { .. } | Entry::Act(Act::Page(_)) | Entry::Passage(Passage::Reasoning(_)) => {
            true
        }
        // Allowing a tool belongs to its call. An answer to a question is something said.
        Entry::Answered {
            inquiry: Inquiry { subject, .. },
            ..
        } => !matches!(subject, Subject::Decisions(_)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Crash, Decision, InquiryId, Outcome, PageAct, Response, Running, ToolCall, ToolEnd,
        ToolKind,
    };

    fn call(id: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            kind: ToolKind::Run,
            title: "ls".into(),
            input: String::new(),
            changes: Vec::new(),
        }
    }

    fn tool(id: &str) -> Entry {
        Entry::Tool {
            call: call(id),
            end: ToolEnd::Succeeded,
            output: String::new(),
        }
    }

    fn running(id: &str) -> Running {
        Running {
            call: call(id),
            output: String::new(),
        }
    }

    fn text(text: &str) -> Entry {
        Entry::Passage(Passage::Text(text.into()))
    }

    fn thought(text: &str) -> Entry {
        Entry::Passage(Passage::Reasoning(text.into()))
    }

    fn answered(subject: Subject) -> Entry {
        Entry::Answered {
            inquiry: Inquiry {
                id: InquiryId("1".into()),
                subject,
            },
            response: Response::Approval("yes".into()),
        }
    }

    /// Entries as a session has them, counted from `first`.
    fn from(first: Place, entries: &[Entry]) -> impl Iterator<Item = (Place, &Entry)> {
        (first..).zip(entries)
    }

    fn steps(steps: impl IntoIterator<Item = Place>) -> Row {
        Row::Steps(steps.into_iter().map(Step::Entry).collect())
    }

    fn ended() -> Entry {
        Entry::Ended {
            outcome: Outcome::Completed,
            usage: None,
        }
    }

    fn user(text: &str) -> Entry {
        Entry::User(text.into())
    }

    fn turn(is_open: bool, rows: impl IntoIterator<Item = Row>) -> Row {
        Row::Turn(Turn {
            rows: rows.into_iter().collect(),
            is_open,
        })
    }

    /// The rows after the user has seen all of this happen.
    fn after(entries: &[Entry]) -> Rows {
        let mut rows = Rows::default();
        rows.follow(from(0, entries), &Live::default(), true);
        rows
    }

    #[test]
    fn work_between_two_things_said_is_one_row() {
        let entries = [
            user("Fix it"),
            thought("Where?"),
            tool("1"),
            answered(Subject::Tool {
                call: call("2"),
                reason: None,
                approvals: Vec::new(),
            }),
            tool("2"),
            text("Done."),
            tool("3"),
            answered(Subject::Decisions(vec![Decision::default()])),
        ];
        let rows = after(&entries);
        let expected = [
            Row::Entry(0),
            steps(1..5),
            Row::Said(5),
            steps([6]),
            Row::Aside(7),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
        let rows_of: Vec<_> = (-1..9).map(|place| rows.of(place)).collect();
        let of = [None, Some(0), Some(1), Some(1), Some(1), Some(1)];
        let and = [Some(2), Some(3), Some(4), None];
        assert_eq!(rows_of, [&of[..], &and[..]].concat());
    }

    #[test]
    fn a_turn_that_is_over_shows_only_what_was_said_last() {
        let entries = [
            user("Fix it"),
            tool("1"),
            text("Almost."),
            tool("2"),
            text("Done."),
            tool("3"),
            ended(),
        ];
        let mut rows = after(&entries[..6]);
        let changed = rows.follow(from(6, &entries[6..]), &Live::default(), true);
        // Every row of the turn may look different now.
        assert_eq!(changed, 0);
        let all = [
            steps([1]),
            Row::Said(2),
            steps([3]),
            Row::Said(4),
            steps([5]),
        ];
        let folded = [
            Row::Entry(0),
            turn(false, all.clone()),
            Row::Said(4),
            Row::Entry(6),
            Row::Now,
        ];
        assert_eq!(rows.all(), folded);
        // What is folded is found where it is folded.
        assert_eq!(
            [rows.of(3), rows.of(4), rows.of(6)],
            [Some(1), Some(2), Some(3)]
        );

        assert_eq!(rows.toggle(1), (1, 5));
        let mut open = vec![Row::Entry(0), turn(true, all.clone())];
        open.extend(all);
        open.extend([Row::Entry(6), Row::Now]);
        assert_eq!(rows.all(), open);
        assert_eq!(rows.of(3), Some(4));

        // The next turn begins below it, however it is shown.
        rows.follow(from(7, &[user("Thanks")]), &Live::default(), true);
        assert_eq!(rows.all()[7..], [Row::Entry(6), Row::Entry(7), Row::Now]);
        assert_eq!(rows.toggle(1), (5, 1));
        rows.follow(from(8, &[tool("4"), ended()]), &Live::default(), true);
        let mut expected = folded[..4].to_vec();
        expected.extend([
            Row::Entry(7),
            turn(false, [steps([8])]),
            Row::Entry(9),
            Row::Now,
        ]);
        assert_eq!(rows.all(), expected);
    }

    #[test]
    fn a_turn_without_work_has_nothing_to_fold() {
        let act = Entry::Act(Act::LookedAround);
        let rows = after(&[user("Hello"), text("Hello."), act, ended()]);
        let acts = Row::Steps(vec![Step::Act(2)]);
        let expected = [Row::Entry(0), Row::Said(1), acts, Row::Entry(3), Row::Now];
        assert_eq!(rows.all(), expected);
    }

    #[test]
    fn a_remark_before_the_first_word_is_no_work_to_fold() {
        let remark = Entry::Notice(Notice::Remark("There is no sandbox".into()));
        let rows = after(&[remark, user("Hello"), text("Hello."), ended()]);
        let expected = [
            Row::Aside(0),
            Row::Entry(1),
            Row::Said(2),
            Row::Entry(3),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
    }

    #[test]
    fn what_was_done_in_mia_stays_in_sight_when_a_turn_folds() {
        let act = || Entry::Act(Act::LookedAround);
        let page = Entry::Act(Act::Page(PageAct::Used));
        let known = [act(), page, act(), text("Handed out."), act(), ended()];
        let earlier = [user("Fix it"), tool("1"), act()];
        let acts = |places: &[Place]| Row::Steps(places.iter().copied().map(Step::Act).collect());

        let mut rows = after(&known);
        assert_eq!(
            rows.all()[1..],
            [
                acts(&[0, 2]),
                Row::Said(3),
                acts(&[4]),
                Row::Entry(5),
                Row::Now,
            ]
        );
        let added = Earlier {
            before: 1,
            gone: 3,
            within: 3,
        };
        assert_eq!(rows.precede(from(-3, &earlier)), added);
        assert_eq!(
            rows.all()[2..],
            [
                acts(&[-1, 0, 2]),
                Row::Said(3),
                acts(&[4]),
                Row::Entry(5),
                Row::Now,
            ]
        );
        assert_eq!([rows.of(-2), rows.of(-1)], [Some(1), Some(2)]);
    }

    #[test]
    fn what_others_say_during_a_turn_and_how_it_broke_off_stay_in_sight() {
        let crash = Notice::Crashed(Crash::default());
        let rows = after(&[
            user("Fix it"),
            tool("1"),
            Entry::Notice(Notice::Compacted),
            user("And test it"),
            tool("2"),
            Entry::Notice(crash),
            ended(),
        ]);
        let expected = [
            Row::Entry(0),
            turn(false, [steps([1]), Row::Aside(2)]),
            Row::Entry(3),
            turn(false, [steps([4])]),
            Row::Entry(5),
            Row::Entry(6),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
    }

    #[test]
    fn a_turn_stays_as_it_is_while_somebody_reads_it() {
        let mut rows = after(&[user("Fix it"), tool("1"), text("Done.")]);
        assert_eq!(rows.follow(from(3, &[ended()]), &Live::default(), false), 3);
        let unfolded = [Row::Entry(0), steps([1]), Row::Said(2), Row::Entry(3)];
        assert_eq!(rows.all()[..4], unfolded);

        // The next one folds without it.
        let next = [user("More"), tool("2"), ended()];
        rows.follow(from(4, &next), &Live::default(), true);
        assert_eq!(rows.all()[..4], unfolded);
        assert_eq!(rows.all()[5], turn(false, [steps([5])]));
    }

    #[test]
    fn what_goes_on_keeps_its_row_when_it_is_over() {
        let mut rows = Rows::default();
        let mut live = Live::default();
        rows.follow(from(0, &[user("Fix it")]), &live, true);

        live.writing = Some(Passage::Text("I will".into()));
        assert_eq!(rows.follow(from(1, &[]), &live, true), 1);
        assert_eq!(rows.all(), [Row::Entry(0), Row::Writing, Row::Now]);

        live.writing = None;
        live.running = vec![running("1"), running("2")];
        assert_eq!(rows.follow(from(1, &[text("I will.")]), &live, true), 1);
        let both = ["1", "2"].map(|id| Step::Running(id.into()));
        assert_eq!(
            rows.all(),
            [
                Row::Entry(0),
                Row::Said(1),
                Row::Steps(both.to_vec()),
                Row::Now
            ]
        );

        live.running.remove(0);
        live.writing = Some(Passage::Reasoning("Hm".into()));
        assert_eq!(rows.follow(from(2, &[tool("1")]), &live, true), 2);
        let mixed = vec![Step::Entry(2), Step::Thinking, Step::Running("2".into())];
        assert_eq!(
            rows.all(),
            [Row::Entry(0), Row::Said(1), Row::Steps(mixed), Row::Now]
        );

        // The retry makes the thought void.
        live.writing = None;
        live.running.clear();
        assert_eq!(rows.follow(from(3, &[]), &live, true), 2);
        assert_eq!(
            rows.all(),
            [Row::Entry(0), Row::Said(1), steps([2]), Row::Now]
        );
    }

    #[test]
    fn earlier_entries_leave_the_rows_after_them_alone() {
        let mut rows = after(&[tool("3"), text("Done.")]);
        let earlier = [user("Fix it"), tool("1"), tool("2")];
        let added = Earlier {
            before: 2,
            gone: 0,
            within: 0,
        };
        assert_eq!(rows.precede(from(-3, &earlier)), added);
        let expected = [
            Row::Entry(-3),
            steps([-2, -1]),
            steps([0]),
            Row::Said(1),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
        assert_eq!(rows.of(-1), Some(1));

        let more = rows.follow(from(2, &[tool("4")]), &Live::default(), true);
        assert_eq!(more, 4);
        assert_eq!(rows.all()[4..], [steps([2]), Row::Now]);

        // It is one turn, also for folding.
        rows.follow(from(3, &[ended()]), &Live::default(), true);
        let all = [steps([-2, -1]), steps([0]), Row::Said(1), steps([2])];
        let expected = [
            Row::Entry(-3),
            turn(false, all),
            Row::Said(1),
            Row::Entry(3),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
    }

    #[test]
    fn a_folded_turn_grows_when_its_beginning_becomes_known() {
        let known = [tool("3"), ended(), user("Next")];
        let earlier = [
            user("One"),
            text("1"),
            ended(),
            user("Two"),
            tool("1"),
            text("Wait."),
        ];
        let before = [
            Row::Entry(-6),
            Row::Said(-5),
            Row::Entry(-4),
            Row::Entry(-3),
        ];
        let all = [steps([-2]), Row::Said(-1), steps([0])];
        let rest = [Row::Entry(1), Row::Entry(2), Row::Now];

        let mut rows = after(&known);
        // Until now nothing was known that it had said.
        let added = Earlier {
            before: 4,
            gone: 0,
            within: 1,
        };
        assert_eq!(rows.precede(from(-6, &earlier)), added);
        let mut folded = before.to_vec();
        folded.extend([turn(false, all.clone()), Row::Said(-1)]);
        folded.extend(rest.clone());
        assert_eq!(rows.all(), folded);

        let mut rows = after(&known);
        rows.toggle(0);
        let added = Earlier {
            before: 4,
            gone: 0,
            within: 2,
        };
        assert_eq!(rows.precede(from(-6, &earlier)), added);
        let mut open = before.to_vec();
        open.push(turn(true, all.clone()));
        open.extend(all);
        open.extend(rest);
        assert_eq!(rows.all(), open);
        assert_eq!(rows.toggle(4), (3, 1));
        assert_eq!(rows.all(), folded);
        // What comes after that goes to its own turn.
        rows.follow(from(3, &[tool("4"), ended()]), &Live::default(), true);
        assert_eq!(rows.all()[8], turn(false, [steps([3])]));
    }

    #[test]
    fn earlier_turns_are_folded() {
        let mut rows = after(&[ended(), user("Next")]);
        let earlier = [user("One"), tool("1"), text("Done.")];
        assert_eq!(rows.precede(from(-3, &earlier)).before, 3);
        let folded = turn(false, [steps([-2]), Row::Said(-1)]);
        let expected = [Row::Entry(-3), folded, Row::Said(-1), Row::Entry(0)];
        assert_eq!(rows.all()[..4], expected);
    }
}
