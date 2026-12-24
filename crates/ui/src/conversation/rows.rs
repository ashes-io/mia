//! Which rows a conversation has: one for whatever is said, and one for each stretch of work in
//! between.

use std::ops::Range;

use mia_domain::{Entry, Inquiry, InquiryId, Live, Passage, Subject};

use crate::closeup::Place;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Something that stands for itself.
    Entry(Place),
    /// What the agent did or thought without a word to the user in between.
    Steps(Vec<Step>),
    /// What the agent is saying.
    Writing,
    Inquiry(InquiryId),
    /// How things stand now. Always the last row.
    Now,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Entry(Place),
    /// What the agent is thinking.
    Thinking,
    /// A tool at work, by the name of its call.
    Running(String),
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
}

impl Rows {
    pub fn all(&self) -> &[Row] {
        &self.rows
    }

    /// Adds entries at the end and brings what goes on now up to date. Returns the first row that
    /// may look different.
    pub fn follow<'a>(
        &mut self,
        entries: impl Iterator<Item = (Place, &'a Entry)>,
        live: &Live,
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
        add_entries(&mut self.rows, entries);
        self.settled = self.rows.len();
        self.settled_steps = match self.rows.last() {
            Some(Row::Steps(steps)) => steps.len(),
            _ => 0,
        };
        add_live(&mut self.rows, live);
        changed
    }

    /// Adds entries at the beginning. Returns how many rows that makes. They never join the row
    /// that was the first, so that it stays as it is while somebody reads it.
    pub fn precede<'a>(&mut self, entries: impl Iterator<Item = (Place, &'a Entry)>) -> usize {
        let mut earlier = Vec::new();
        add_entries(&mut earlier, entries);
        let added = earlier.len();
        self.rows.splice(0..0, earlier);
        self.settled += added;
        added
    }

    /// The row in which an entry is shown.
    pub fn of(&self, place: Place) -> Option<usize> {
        let range = |row: &Row| -> Option<Range<Place>> {
            match row {
                Row::Entry(place) => Some(*place..place + 1),
                Row::Steps(steps) => {
                    let mut places = steps.iter().filter_map(|step| match step {
                        Step::Entry(place) => Some(*place),
                        _ => None,
                    });
                    let first = places.next()?;
                    Some(first..places.next_back().unwrap_or(first) + 1)
                }
                _ => None,
            }
        };
        let after = self.rows.partition_point(|row| {
            // What goes on now comes after every entry.
            range(row).is_some_and(|range| range.end <= place)
        });
        let row = self.rows.get(after)?;
        range(row)?.contains(&place).then_some(after)
    }
}

fn add_entries<'a>(rows: &mut Vec<Row>, entries: impl Iterator<Item = (Place, &'a Entry)>) {
    for (place, entry) in entries {
        match is_step(entry) {
            true => add_step(rows, Step::Entry(place)),
            false => rows.push(Row::Entry(place)),
        }
    }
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
    for inquiry in &live.inquiries {
        rows.push(Row::Inquiry(inquiry.id.clone()));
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
        Entry::Tool { .. } | Entry::Act(_) | Entry::Passage(Passage::Reasoning(_)) => true,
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
    use mia_domain::{Decision, Outcome, Response, Running, ToolCall, ToolEnd, ToolKind};

    use super::*;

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

    #[test]
    fn work_between_two_things_said_is_one_row() {
        let entries = [
            Entry::User("Fix it".into()),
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
            Entry::Ended {
                outcome: Outcome::Completed,
                usage: None,
            },
        ];
        let mut rows = Rows::default();
        rows.follow(from(0, &entries), &Live::default());
        let expected = [
            Row::Entry(0),
            steps(1..5),
            Row::Entry(5),
            steps([6]),
            Row::Entry(7),
            Row::Entry(8),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
        let rows_of: Vec<_> = (-1..10).map(|place| rows.of(place)).collect();
        let some = |row| Some(row);
        assert_eq!(
            rows_of,
            [
                None,
                some(0),
                some(1),
                some(1),
                some(1),
                some(1),
                some(2),
                some(3),
                some(4),
                some(5),
                None
            ]
        );
    }

    #[test]
    fn what_goes_on_keeps_its_row_when_it_is_over() {
        let mut rows = Rows::default();
        let mut live = Live::default();
        rows.follow(from(0, &[Entry::User("Fix it".into())]), &live);

        live.writing = Some(Passage::Text("I will".into()));
        assert_eq!(rows.follow(from(1, &[]), &live), 1);
        assert_eq!(rows.all(), [Row::Entry(0), Row::Writing, Row::Now]);

        live.writing = None;
        live.running = vec![running("1"), running("2")];
        assert_eq!(rows.follow(from(1, &[text("I will.")]), &live), 1);
        let both = ["1", "2"].map(|id| Step::Running(id.into()));
        assert_eq!(
            rows.all(),
            [
                Row::Entry(0),
                Row::Entry(1),
                Row::Steps(both.to_vec()),
                Row::Now
            ]
        );

        live.running.remove(0);
        live.writing = Some(Passage::Reasoning("Hm".into()));
        assert_eq!(rows.follow(from(2, &[tool("1")]), &live), 2);
        let mixed = vec![Step::Entry(2), Step::Thinking, Step::Running("2".into())];
        assert_eq!(
            rows.all(),
            [Row::Entry(0), Row::Entry(1), Row::Steps(mixed), Row::Now]
        );

        // The retry makes the thought void.
        live.writing = None;
        live.running.clear();
        assert_eq!(rows.follow(from(3, &[]), &live), 2);
        assert_eq!(
            rows.all(),
            [Row::Entry(0), Row::Entry(1), steps([2]), Row::Now]
        );
    }

    #[test]
    fn earlier_entries_leave_the_rows_after_them_alone() {
        let mut rows = Rows::default();
        rows.follow(from(0, &[tool("3"), text("Done.")]), &Live::default());
        let earlier = [Entry::User("Fix it".into()), tool("1"), tool("2")];
        assert_eq!(rows.precede(from(-3, &earlier)), 2);
        let expected = [
            Row::Entry(-3),
            steps([-2, -1]),
            steps([0]),
            Row::Entry(1),
            Row::Now,
        ];
        assert_eq!(rows.all(), expected);
        assert_eq!(rows.of(-1), Some(1));

        assert_eq!(rows.follow(from(2, &[tool("4")]), &Live::default()), 4);
        assert_eq!(rows.all()[4..], [steps([2]), Row::Now]);
    }
}
