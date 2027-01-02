//! What is told in a conversation besides the words of the user and the agent: messages, what has
//! happened on GitHub, and what mia itself has to say.

use mia_domain::{
    Crash, Detail, EventKind, Fate, GitHubEvent, Kind, Message, Notice, Nudge, PageNews, Permit,
    Verdict,
};

use crate::Language;

impl Language {
    /// What the sender does with a message.
    pub fn message(self, message: &Message) -> &'static str {
        match message.kind {
            Kind::Job => self.hands_out_a_job(),
            Kind::Question => self.asks(),
            Kind::Reply {
                automatic: false, ..
            } => self.replies(),
            Kind::Reply {
                automatic: true, ..
            } => self.cannot_answer_says_mia(),
            Kind::Handoff => self.hands_this_over(),
            Kind::Report(Verdict::Succeeded) => self.reports_done(),
            Kind::Report(Verdict::Failed) => self.reports_not_done(),
            Kind::Report(Verdict::Missing(_)) => self.has_not_reported_says_mia(),
            Kind::Landing(fate) => match fate {
                Fate::PutOff => self.changes_were_put_off(),
                Fate::SentBack => self.sent_back_to_work(),
                Fate::Proposed => self.changes_were_proposed(),
                Fate::Merged => self.changes_were_merged(),
                Fate::Discarded => self.changes_were_discarded(),
            },
            Kind::SentBack => self.sent_back_to_work(),
            Kind::HandedIn => self.hands_in_its_work(),
            Kind::Judgement { passed: true } => self.finds_the_work_good(),
            Kind::Judgement { passed: false } => self.finds_faults(),
            Kind::Joined => self.work_was_joined(),
            Kind::Undecided => self.sent_back_too_often(),
            Kind::Note => self.mentions_you(),
            Kind::Post(_) => self.names_you_on_the_board(),
        }
    }

    /// What came of something on GitHub.
    pub fn detail(self, detail: &Detail) -> String {
        match detail {
            Detail::Draft => self.is_a_draft().into(),
            Detail::Merged => self.was_merged().into(),
            Detail::NotMerged => self.was_not_merged().into(),
            Detail::Approved => self.approved().into(),
            Detail::ChangesRequested => self.changes_requested().into(),
            Detail::ChecksPassed => self.checks_passed().into(),
            Detail::ChecksFailed(checks) => self.checks_failed(&self.list(checks)),
            Detail::Label(label) => label.clone(),
        }
    }

    /// What happened on GitHub.
    pub fn event(self, kind: EventKind) -> &'static str {
        match kind {
            EventKind::PullRequestOpened => self.pull_request_opened(),
            EventKind::PullRequestReviewed => self.reviewed(),
            EventKind::PullRequestCommented | EventKind::IssueCommented => self.comment_is_new(),
            EventKind::PullRequestClosed => self.pull_request_closed(),
            EventKind::ChecksFinished => self.checks_finished(),
            EventKind::IssueOpened => self.issue_opened(),
            EventKind::IssueLabeled => self.label_is_new(),
            EventKind::IssueAssigned => self.assigned_to_you(),
        }
    }

    /// What has happened, what came of it, and who did it.
    pub fn happened(self, event: &GitHubEvent) -> String {
        let kind = self.event(event.kind);
        let detail = event.detail.as_ref().map(|detail| self.detail(detail));
        let parts = [Some(kind), detail.as_deref(), event.by.as_deref()];
        parts
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ·  ")
    }

    /// What a notice says, a line for each thing it tells.
    pub fn notice(self, notice: &Notice) -> Vec<String> {
        let words = match notice {
            Notice::Compacted => self.the_agent_made_room(),
            Notice::OnTerminal => self.went_on_in_the_terminal(),
            Notice::Remark(words) => return vec![words.clone()],
            Notice::NoSuchCommand(name) => return vec![self.no_such_command(name)],
            Notice::NoGoal => self.no_goal(),
            Notice::Crashed(crash) => return vec![self.crashed(crash)],
            Notice::Nudged(nudge) => match nudge {
                Nudge::GoOn => self.mia_let_it_go_on(),
                Nudge::ReportMissing => self.mia_asked_for_the_report(),
                Nudge::ReplyMissing(_) => self.mia_reminded_of_the_question(),
                Nudge::Silence => self.mia_said_how_the_mission_stands(),
                Nudge::ContextFull => self.mia_said_that_the_context_is_full(),
                Nudge::Pages(news) => {
                    return news.iter().map(|news| self.page_news(news)).collect();
                }
            },
        };
        vec![words.into()]
    }

    /// What has come of what the agent needed the user for in the browser.
    pub fn page_news(self, news: &PageNews) -> String {
        match news {
            PageNews::Allowed(Permit::Host { host }) => self.page_of_host_allowed(host),
            PageNews::Refused(Permit::Host { host }) => self.page_of_host_refused(host),
            PageNews::Allowed(Permit::Upload { files, to }) => {
                self.upload_allowed(&self.files(files), to)
            }
            PageNews::Refused(Permit::Upload { files, to }) => {
                self.upload_refused(&self.files(files), to)
            }
            PageNews::Back(_) => self.page_given_back().into(),
            PageNews::Gone(_) => self.page_closed_meanwhile().into(),
        }
    }

    /// That the program of the agent has ended, and how.
    pub fn crashed(self, crash: &Crash) -> String {
        match crash.code {
            Some(code) => self.program_ended_with(&code.to_string()),
            None => self.program_was_killed().into(),
        }
    }
}
