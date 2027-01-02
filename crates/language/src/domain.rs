//! What the things of mia's domain are called, and how they stand.

use std::path::{Path, PathBuf};

use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Bot, BotFile, BotId, BotTemplate, BuiltIn, ChainId, ConnectError, Contents, Dialog, Extent,
    Failure, Fate, Gender, Hurdle, Inquiry, Installation, ItemError, Landing, LandingState,
    Mission, MissionLimit, Mode, Need, NoPicture, NoReport, Obstacle, Outcome, Party,
    PermissionMode, Permit, Presence, Profile, Proposal, Refused, Role, ScriptError, ScriptFault,
    Session, SessionState, Setback, Space, Standstill, Subject, TemplateSettings, ToolKind,
    Verdict, Wish, Words, Workbench,
};

use crate::Language;

impl Language {
    /// What the user has said, with the number of the pictures that belong to it.
    pub fn words(self, words: &Words) -> String {
        match (words.text.trim(), words.pictures.len()) {
            (text, 0) => text.to_owned(),
            ("", count) => self.pictures(count),
            (text, count) => self.words_and_pictures(count, text),
        }
    }

    /// What the user has answered. There is no text if it was all in a picture.
    pub fn you_decided(self, answer: &str) -> String {
        match answer {
            "" => self.you_showed_it().into(),
            text => self.you_said(text),
        }
    }

    /// The distinct task title of a Home session when it differs from its bot's name.
    pub fn home_task_title<'a>(self, session: &'a Session, bot: &Bot) -> Option<&'a str> {
        let title = session.title.trim();
        let bot_name = self.bot(bot);
        (!title.is_empty() && title != bot_name && title != bot.name.trim()).then_some(title)
    }

    /// What a session is called where it is listed. A Home goes by its task title when it has one,
    /// or otherwise by the name of its bot.
    pub fn session(self, session: &Session, workbench: &Workbench) -> String {
        if let Role::Home(space) = session.role
            && let Some(bot) = workbench.bot(space.bot)
        {
            return self
                .home_task_title(session, bot)
                .map_or_else(|| self.bot(bot), str::to_owned);
        }
        if session.title.trim().is_empty() {
            self.untitled_session().into()
        } else {
            session.title.clone()
        }
    }

    pub fn bot(self, bot: &Bot) -> String {
        if bot.name.trim().is_empty() {
            self.unnamed_bot().into()
        } else {
            bot.name.clone()
        }
    }

    /// What one of a bot's or project's memory files is called.
    pub fn bot_file(self, file: &BotFile) -> String {
        match file {
            BotFile::Identity => self.identity().into(),
            BotFile::Memory => self.memory().into(),
            BotFile::ShortTermMemory => self.short_term_memory().into(),
            BotFile::Topic(topic) | BotFile::ProjectTopic(topic) => topic.clone(),
            BotFile::ProjectMemory => self.project_memory().into(),
            BotFile::ProjectShortTermMemory => self.project_short_term_memory().into(),
        }
    }

    /// Built-in given names matching `gender`, so a random bot's name fits its person portrait.
    pub fn given_names(self, gender: Gender) -> impl Iterator<Item = &'static str> {
        let pool = match gender {
            Gender::Male => self.male_names(),
            Gender::Female => self.female_names(),
        };
        pool.split_whitespace()
    }

    /// Localized position title of a built-in template.
    pub fn builtin_position(self, id: &str) -> Option<&'static str> {
        Some(match id.trim() {
            "tech-lead" => self.tech_lead(),
            "architect" => self.architect(),
            "researcher" => self.researcher(),
            "spec-analyst" => self.spec_analyst(),
            "issue-sorter" => self.issue_sorter(),
            "builder" => self.builder(),
            "frontend-engineer" => self.frontend_engineer(),
            "backend-engineer" => self.backend_engineer(),
            "systems-engineer" => self.systems_engineer(),
            "devops-engineer" => self.devops_engineer(),
            "docs-keeper" => self.docs_keeper(),
            "release-manager" => self.release_manager(),
            "reviewer" => self.reviewer(),
            "design-critic" => self.design_critic(),
            "qa-engineer" => self.qa_engineer(),
            "bug-hunter" => self.bug_hunter(),
            "acceptance-auditor" => self.acceptance_auditor(),
            "security-auditor" => self.security_auditor(),
            _ => return None,
        })
    }

    /// Localized one-sentence job description of a built-in template.
    pub fn builtin_job(self, id: &str) -> Option<&'static str> {
        Some(match id.trim() {
            "tech-lead" => self.tech_lead_job(),
            "architect" => self.architect_job(),
            "researcher" => self.researcher_job(),
            "spec-analyst" => self.spec_analyst_job(),
            "issue-sorter" => self.issue_sorter_job(),
            "builder" => self.builder_job(),
            "frontend-engineer" => self.frontend_engineer_job(),
            "backend-engineer" => self.backend_engineer_job(),
            "systems-engineer" => self.systems_engineer_job(),
            "devops-engineer" => self.devops_engineer_job(),
            "docs-keeper" => self.docs_keeper_job(),
            "release-manager" => self.release_manager_job(),
            "reviewer" => self.reviewer_job(),
            "design-critic" => self.design_critic_job(),
            "qa-engineer" => self.qa_engineer_job(),
            "bug-hunter" => self.bug_hunter_job(),
            "acceptance-auditor" => self.acceptance_auditor_job(),
            "security-auditor" => self.security_auditor_job(),
            _ => return None,
        })
    }

    /// All built-in and custom role templates with localized positions and jobs for this language,
    /// user agent/model overrides applied, and built-in English identities preserved verbatim.
    pub fn effective_templates(self, settings: &TemplateSettings) -> Vec<BotTemplate> {
        settings.effective_with(|tpl| {
            let position = self.builtin_position(tpl.id).unwrap_or(tpl.position);
            let job = self.builtin_job(tpl.id).unwrap_or(tpl.job);
            (position, job)
        })
    }

    /// All enabled built-in and custom role templates localized for this language.
    pub fn effective_enabled_templates(self, settings: &TemplateSettings) -> Vec<BotTemplate> {
        settings.effective_enabled_with(|tpl| {
            let position = self.builtin_position(tpl.id).unwrap_or(tpl.position);
            let job = self.builtin_job(tpl.id).unwrap_or(tpl.job);
            (position, job)
        })
    }

    /// Whether `current` is empty or matches the localized position of built-in template `id` in
    /// any supported language.
    pub fn is_builtin_position(id: &str, current: &str) -> bool {
        let current = current.trim();
        current.is_empty()
            || Self::all().any(|lang| {
                lang.builtin_position(id)
                    .is_some_and(|pos| pos.eq_ignore_ascii_case(current))
            })
    }

    /// The position of a bot as it stands right behind its name, or nothing if it has none.
    pub fn behind_name(self, bot: &Bot) -> String {
        match self.position_of(bot) {
            "" => String::new(),
            position => self.in_brackets(position),
        }
    }

    /// The position of a bot, in this language if it still is that of its template.
    pub fn position_of(self, bot: &Bot) -> &str {
        let template = bot.template.as_deref();
        let same = template.filter(|id| Self::is_builtin_position(id, &bot.position));
        let known = same.and_then(|id| self.builtin_position(id));
        known.unwrap_or(bot.position.trim())
    }

    /// What a bot is for, in this language if it still is what its template says.
    pub fn job_of(self, bot: &Bot) -> &str {
        let same = |id: &&str| Self::all().any(|l| l.builtin_job(id) == Some(&*bot.job));
        let known = bot.template.as_deref().filter(same);
        known
            .and_then(|id| self.builtin_job(id))
            .unwrap_or(&bot.job)
    }

    /// One of the spaces of a bot, where all of them stand side by side.
    pub fn space(self, space: Space, workbench: &Workbench) -> String {
        let bot = workbench.bot(space.bot).map(|bot| self.bot(bot));
        let project = workbench.project_name(space.project);
        joined([bot, project].into_iter().flatten())
    }

    /// What there is in some spaces that goes with them.
    pub fn contents(self, contents: Contents) -> String {
        let Contents {
            sessions,
            open_items,
            automations,
            missions,
        } = contents;
        let things = [
            (sessions > 0).then(|| self.sessions_that_go(sessions)),
            (open_items > 0).then(|| self.open_items_that_go(open_items)),
            (automations > 0).then(|| self.automations_that_go(automations)),
            (missions > 0).then(|| self.missions_that_go(missions)),
        ];
        self.row(&things.into_iter().flatten().collect::<Vec<_>>())
    }

    /// What it needs the user for, and what it belongs to.
    pub fn need(self, need: &Need, workbench: &Workbench, now: Timestamp) -> (String, String) {
        /// So many of several workers are named.
        const NAMED: usize = 3;

        let bot = |bot: BotId| {
            workbench
                .bot(bot)
                .map(|it| self.bot(it) + &self.behind_name(it))
        };
        let whose = |session: &Session| {
            // A Home goes by its bot.
            let is_home = matches!(session.role, Role::Home(_));
            let title = (!is_home).then(|| self.session(session, workbench));
            joined(session.bot().and_then(bot).into_iter().chain(title))
        };
        match need {
            Need::Decision { item, decision } => {
                let title = format!("#{} {}", item.number, item.title);
                let about = joined(bot(item.owner.bot).into_iter().chain([title]));
                (decision.question.clone(), about)
            }
            Need::Changes { worker, .. } => (self.what_becomes(worker).into(), whose(worker)),
            Need::Session(session) => (self.doing(&session.state, now), whose(session)),
            Need::Page { session, request } => (self.wish(&request.wish), whose(session)),
            Need::Automation {
                automation,
                setback,
            } => {
                let name = automation.plan.name.clone();
                let about = joined(bot(automation.space.bot).into_iter().chain([name]));
                (self.failure(&setback.failure), about)
            }
            Need::Chain { chain, .. } => {
                (self.at_limit().into(), self.bots_in(chain.id, workbench))
            }
            Need::Mission { mission, .. } => (
                self.mission_needs_you(mission, workbench),
                bot(mission.space.bot).unwrap_or_default(),
            ),
            Need::Proposal(proposal) => (
                self.proposal(proposal, workbench),
                bot(proposal.space.bot).unwrap_or_default(),
            ),
            Need::Unconfirmed { to, messages } => {
                let to = self.party(*to, workbench);
                let about = self.bots_in(messages[0].chain, workbench);
                (self.did_it_arrive(messages.len(), &to), about)
            }
            Need::CutOff(workers) => {
                let titles = workers.iter().map(|it| self.session(it, workbench));
                let what = self.cut_off(workers.len(), &workers[0].title);
                (what, joined(titles.take(NAMED)))
            }
        }
    }

    /// What the user is told when a mission does not get on without them.
    pub fn mission_needs_you(self, mission: &Mission, workbench: &Workbench) -> String {
        let goal = workbench.item(mission.terms.goal);
        let goal = goal.map_or("", |item| &item.title);
        match mission.standstill() {
            Some(Standstill::Hurdle { .. }) => self.work_cannot_be_joined(goal),
            _ => self.mission_has_stopped(goal),
        }
    }

    /// Why a mission does not get on without the user.
    pub fn standstill(self, why: Standstill) -> String {
        match why {
            Standstill::Limit(MissionLimit::Turns) => self.mission_out_of_turns().into(),
            Standstill::Limit(MissionLimit::Tokens) => self.mission_out_of_tokens().into(),
            Standstill::Limit(MissionLimit::Time) => self.mission_out_of_time().into(),
            Standstill::Silence => self.mission_is_silent().into(),
            Standstill::NoJudge => self.nobody_judges_the_work().into(),
            Standstill::NoLead => self.mission_lacks_a_lead().into(),
            Standstill::NotPassed => self.mission_does_not_pass().into(),
            Standstill::Script(error) => self.script_error(error),
            Standstill::Hurdle { hurdle, .. } => self.why_it_cannot_be_joined(&self.hurdle(hurdle)),
        }
    }

    /// What the user is asked when a bot has proposed a mission.
    pub fn proposal(self, proposal: &Proposal, workbench: &Workbench) -> String {
        let goal = workbench.item(proposal.terms.goal);
        self.mission_is_proposed(goal.map_or("", |item| &item.title))
    }

    /// Why a script cannot go on, and below that where it is.
    pub fn script_error(self, error: &ScriptError) -> String {
        let words = match &error.fault {
            ScriptFault::Wrong(why) => self.script_is_wrong(why),
            ScriptFault::AgentFailed { why, .. } => self.script_agent_has_failed(why),
            ScriptFault::Changed => self.script_is_not_the_same_every_time().into(),
            ScriptFault::TwoWithOneName(name) => self.script_name_stands_for_two(name),
            ScriptFault::NoSuchDuty(duty) => self.script_duty_does_not_exist(duty),
            ScriptFault::NoSuchEntry(entry) => self.script_entry_does_not_exist(entry),
            ScriptFault::TooManyAgents(most) => self.script_asks_for_too_many(*most),
            ScriptFault::TooManySteps(most) => self.script_has_taken_too_many_steps(*most),
            ScriptFault::TooLong(seconds) => self.script_has_taken_too_long(*seconds),
            ScriptFault::Broken(why) => self.script_cannot_be_run(why),
        };
        match error.position {
            Some(at) => format!("{words}\n{}", self.script_place(at.column, at.line)),
            None => words,
        }
    }

    /// How things are in a session: what came of the job of a worker that rests after it and of
    /// its changes, that a bot has yet to hear its first word, and otherwise what the agent is
    /// doing.
    pub fn progress(self, session: &Session, now: Timestamp) -> String {
        let rests = matches!(
            session.state,
            SessionState::Idle(_) | SessionState::Stopped { .. }
        );
        match session.verdict.filter(|_| rests) {
            Some(verdict) => {
                let landing = session.landing.as_ref();
                let landing = landing.and_then(|landing| self.landing(landing));
                let verdict = self.verdict(verdict).into();
                joined([Some(verdict), landing].into_iter().flatten())
            }
            None if session.waits_for_first_word() => self.waits_for_first_word().into(),
            None => self.doing(&session.state, now),
        }
    }

    /// What became of changes, unless that is up to the bot or the worker for now.
    fn landing(self, landing: &Landing) -> Option<String> {
        let words = match landing.state {
            LandingState::WithBot | LandingState::Decided(Fate::SentBack) => return None,
            LandingState::Undecided => self.changes_wait_for_you(),
            LandingState::Decided(Fate::PutOff) => self.changes_put_off(),
            LandingState::Decided(Fate::Proposed) => self.in_a_pull_request(),
            LandingState::Decided(Fate::Merged) => self.merged(),
            LandingState::Decided(Fate::Discarded) => self.discarded(),
        };
        Some(words.into())
    }

    fn verdict(self, verdict: Verdict) -> &'static str {
        match verdict {
            Verdict::Succeeded => self.done(),
            Verdict::Failed => self.work_not_done(),
            Verdict::Missing(why) => match why {
                NoReport::Withheld => self.ended_without_a_report(),
                NoReport::NotStarted => self.could_not_start(),
                NoReport::ProgramEnded => self.its_program_ended(),
                NoReport::AtLimit => self.its_agent_is_at_its_limit(),
                NoReport::KeepsFailing => self.its_agent_kept_failing(),
                NoReport::StoppedByBot => self.stopped_by_its_bot(),
                NoReport::StoppedByUser => self.stopped_by_you(),
                NoReport::NotTrusted => self.stopped_for_want_of_trust(),
                NoReport::MiaEnded => self.cut_off_when_mia_ended(),
            },
        }
    }

    /// Whoever sends or gets a message. A bot goes by its name, whatever its session is about.
    pub fn party(self, party: Party, workbench: &Workbench) -> String {
        let session = match party {
            Party::Bot(_) => None,
            Party::Session(session) | Party::Worker(session) => workbench.session(session),
        };
        let space = match (party, session.map(|it| it.role)) {
            (Party::Bot(space), _) | (_, Some(Role::Home(space))) => Some(space),
            _ => None,
        };
        let bot = space.and_then(|space| workbench.bot(space.bot));
        bot.map(|bot| self.bot(bot))
            .or_else(|| Some(self.session(session?, workbench)))
            .unwrap_or_else(|| self.someone_who_is_gone().into())
    }

    /// The bots that take part in a chain.
    pub fn bots_in(self, chain: ChainId, workbench: &Workbench) -> String {
        let bots = workbench.bots_in(chain).into_iter();
        joined(bots.filter_map(|bot| Some(self.bot(workbench.bot(bot)?))))
    }

    /// What an agent needs the user for in the browser.
    pub fn wish(self, wish: &Wish) -> String {
        match wish {
            Wish::Permit(Permit::Host { host }) => self.page_of_host(host),
            Wish::Permit(Permit::Upload { files, to }) => self.upload(&self.files(files), to),
            Wish::Page { reason, .. } => match reason {
                Some(reason) => reason.clone(),
                None => self.page_wanted_back().into(),
            },
        }
    }

    /// What to know before a wish is granted.
    pub fn about_wish(self, wish: &Wish) -> String {
        match wish {
            Wish::Permit(Permit::Host { .. }) => self.page_of_host_about().into(),
            Wish::Permit(Permit::Upload { files, .. }) => {
                let paths: Vec<_> = files.iter().map(|file| file.to_string_lossy()).collect();
                paths.join("\n")
            }
            Wish::Page { .. } => self.page_in_your_hands().into(),
        }
    }

    /// What somebody is doing, in a word, for where a sign alone would not be heard or
    /// understood.
    pub fn presence(self, presence: Presence) -> &'static str {
        match presence {
            Presence::Working => self.working(),
            Presence::Idle => self.idle(),
            Presence::Waiting => self.waiting(),
            Presence::NeedsYou => self.needs_you_now(),
            Presence::Failed => self.failed(),
            Presence::Paused => self.paused(),
            Presence::Unknown => self.state_unknown(),
        }
    }

    /// What an agent is doing, as far as it has said so.
    pub fn doing(self, state: &SessionState, now: Timestamp) -> String {
        if let Some(until) = state.waits_until(now) {
            let left = self.left(until.duration_since(now));
            return self.can_go_on_in(&left);
        }
        match state {
            SessionState::Unknown => self.the_agent_gives_no_signal(),
            SessionState::Working => self.working(),
            SessionState::Asking(Dialog::Approval) => self.waits_for_your_approval(),
            SessionState::Asking(Dialog::Question) => self.waits_for_your_answer(),
            SessionState::Idle(None) => self.ready(),
            SessionState::Idle(Some(Outcome::Completed)) => self.finished_its_turn(),
            SessionState::Idle(Some(Outcome::Interrupted))
            | SessionState::Stopped { interrupted: true } => self.interrupted(),
            SessionState::Idle(Some(Outcome::Failed { reason, .. })) => {
                return self.failed_because(reason);
            }
            SessionState::Stopped { interrupted: false } => self.stopped(),
            SessionState::Starting => self.starting(),
            SessionState::Unresponsive => self.does_not_respond(),
            SessionState::CannotStart(obstacle) => return self.obstacle(obstacle),
        }
        .into()
    }

    /// Why the agent of a session does not start.
    pub fn obstacle(self, obstacle: &Obstacle) -> String {
        match obstacle {
            Obstacle::NoProject => self.project_is_no_longer_here().into(),
            Obstacle::NotTrusted => self.project_is_not_trusted().into(),
            Obstacle::UnknownAgent(agent) => self.does_not_know_the_agent(&agent.to_string()),
            Obstacle::Blocked => self.you_have_blocked_this_agent().into(),
            Obstacle::NoSuchMode => self.agent_does_not_have_this_mode().into(),
            Obstacle::NotInstalled(program) => self.is_not_installed(program),
            Obstacle::Broken { program, reason } => self.program_does_not_run(program, reason),
            Obstacle::TooOld {
                program,
                found,
                needed,
            } => self.is_too_old(found, needed, program),
            Obstacle::NoSecret(variable) => self.value_is_no_longer_there(variable),
            Obstacle::NoKeyring(reason) => self.keyring_cannot_be_used(reason),
            Obstacle::NoWorktree(reason) => self.no_worktree_could_be_made(reason),
            Obstacle::ConversationLost => self.agent_no_longer_has_the_conversation().into(),
            Obstacle::Refused(reason) => self.agent_refused(reason),
            Obstacle::Crashed(crash) => self.agent_ended_while_starting(&last_lines(&crash.words)),
            Obstacle::TimedOut => self.agent_did_not_get_ready().into(),
            Obstacle::Failed(reason) => self.system_refused(reason),
        }
    }

    /// Why an automation does not do what it is for.
    pub fn failure(self, failure: &Failure) -> String {
        match failure {
            Failure::NoProject => self.obstacle(&Obstacle::NoProject),
            Failure::NotTrusted => self.obstacle(&Obstacle::NotTrusted),
            Failure::NotStarted(obstacle) => self.obstacle(obstacle),
            Failure::NotInstalled(program) => {
                self.obstacle(&Obstacle::NotInstalled(program.clone()))
            }
            Failure::Turn(reason) => self.failed_because(reason),
            Failure::Precheck(reason) => self.precheck_cannot_be_run(reason),
            Failure::PrecheckTimedOut => self.precheck_took_too_long().into(),
            Failure::SignedOut => self.nobody_is_signed_in_to_gh().into(),
            Failure::GitHub(reason) => self.github_cannot_be_asked(reason),
            Failure::TooOften(times) => self.woke_the_bot_too_often(*times),
            Failure::NoTokensLeft => self.bot_has_no_tokens_left().into(),
        }
    }

    /// Why mia did not do what the user wanted.
    pub fn refused(self, refused: &Refused) -> String {
        let word = match refused {
            Refused::Gone => self.it_no_longer_exists(),
            Refused::Empty => self.there_is_nothing_in_it(),
            Refused::PictureGone => self.a_picture_is_gone(),
            Refused::Picture(problem) => return self.no_picture(problem),
            Refused::NameTaken => self.the_name_is_taken(),
            Refused::NameInUse => self.others_use_the_name(),
            Refused::Changed => self.someone_else_has_changed_it(),
            Refused::BotPaused => self.the_bot_is_paused(),
            Refused::NeverDue => self.this_time_never_comes(),
            Refused::AtWork => self.the_agent_is_at_work(),
            Refused::NoSuchPermission => self.agent_lacks_this_permission_mode(),
            Refused::NotAFolder => self.this_is_not_a_folder(),
            Refused::NameNotText => self.folder_name_is_not_text(),
            Refused::Delivered => self.agent_has_already_read_it(),
            Refused::Item(ItemError::Closed) => self.the_item_is_already_closed(),
            Refused::Item(ItemError::NothingToDecide) => self.nothing_is_left_to_decide(),
            Refused::Item(ItemError::WorkersRunning(_)) => self.workers_are_still_on_it(),
            Refused::InMission => self.belongs_to_a_mission(),
            Refused::NotEncrypted => self.secrets_need_an_encrypted_line(),
            Refused::NotJudged => self.others_have_to_judge_it_first(),
            Refused::Quitting => self.mia_is_about_to_end(),
            Refused::OutOfReach => self.service_out_of_reach(),
            Refused::Unknown => self.service_ended_meanwhile(),
            Refused::Agent(obstacle) => return self.obstacle(obstacle),
            Refused::Keyring(error) => return error.0.clone(),
            Refused::Landing(hurdle) => return self.hurdle(hurdle),
            Refused::Script(error) => return self.script_error(error),
            Refused::WrongSetting(reason)
            | Refused::NotSaved(reason)
            | Refused::NotWritten(reason)
            | Refused::Unreadable(reason) => return reason.clone(),
        };
        word.into()
    }

    /// Why a file cannot be made into a picture.
    pub fn no_picture(self, problem: &NoPicture) -> String {
        match problem {
            NoPicture::Unreadable(reason) => self.picture_unreadable(reason),
            NoPicture::NoImage => self.picture_unknown().into(),
            NoPicture::TooLarge => self.picture_too_large().into(),
        }
    }

    /// Why pairing with or connecting to another computer failed.
    pub fn connect_error(self, error: &ConnectError) -> String {
        match error {
            ConnectError::InvalidCode => self.connect_error_invalid_code().into(),
            ConnectError::CodeRejected => self.connect_error_code_rejected().into(),
            ConnectError::UntrustedCertificate => self.connect_error_untrusted_certificate().into(),
            ConnectError::TurnedAway => self.connect_error_turned_away().into(),
            ConnectError::TooManyAttempts => self.connect_error_too_many_attempts().into(),
            ConnectError::VersionMismatch {
                service_version,
                window_version,
            } => self.connect_error_version_mismatch(service_version, window_version),
            ConnectError::UnencryptedAddress => self.connect_error_unencrypted_address().into(),
            ConnectError::Keyring(reason) => self.keyring_cannot_be_used(reason),
            ConnectError::Unreachable(reason) => reason.clone(),
        }
    }

    /// How often it has failed, and when mia tries again.
    pub fn tried(self, setback: &Setback, now: Timestamp, zone: &TimeZone) -> String {
        let again = self.moment(setback.retry_at.max(now), now, zone);
        self.failed_and_tries_again(&again, setback.times)
    }

    /// How large changes are.
    pub fn extent(self, extent: &Extent) -> String {
        let Extent {
            files,
            added,
            removed,
            ..
        } = extent;
        joined([
            self.count_of_files(*files),
            self.lines_added_and_removed(*added, *removed),
        ])
    }

    /// What an agent wants to know from the user. `who` stands for it.
    pub fn question(self, inquiry: &Inquiry, who: &str) -> String {
        match &inquiry.subject {
            Subject::Tool { call, .. } => self.may(who, call.kind),
            Subject::Decisions(decisions) => {
                let first = decisions.first().map(|it| it.question.clone());
                first.unwrap_or_default()
            }
            Subject::Elsewhere { .. } => self.asks_elsewhere(who),
        }
    }

    fn may(self, who: &str, kind: ToolKind) -> String {
        match kind {
            ToolKind::Read => self.may_read(who),
            ToolKind::Edit => self.may_change_file(who),
            ToolKind::Search => self.may_search(who),
            ToolKind::Run => self.may_run(who),
            ToolKind::Fetch => self.may_open_address(who),
            ToolKind::Mia | ToolKind::Other => self.may_use_this_tool(who),
        }
    }

    /// Whether the user has an agent, in a word or by its version. Nothing is known while mia looks
    /// for it.
    pub fn installation(self, found: Option<&Result<Installation, Obstacle>>) -> String {
        match found {
            None => self.looking_for_it().into(),
            Some(Ok(installation)) => match installation.version {
                Some(version) => version.to_string(),
                None => self.agent_is_installed().into(),
            },
            Some(Err(obstacle)) => self.short_obstacle(obstacle).into(),
        }
    }

    /// Why an agent cannot be used, in a word.
    pub fn short_obstacle(self, obstacle: &Obstacle) -> &'static str {
        match obstacle {
            Obstacle::Blocked => self.is_blocked(),
            Obstacle::NotInstalled(_) => self.not_installed(),
            Obstacle::TooOld { .. } => self.agent_is_too_old(),
            _ => self.agent_does_not_run(),
        }
    }

    /// Why an agent cannot be used, and what would help.
    pub fn why_not_used(self, agent: &Profile, obstacle: &Obstacle) -> String {
        match obstacle {
            Obstacle::Blocked => self.what_blocked_means(&agent.name),
            Obstacle::NotInstalled(_) if agent.guide.is_some() => self.install_it(&agent.name),
            Obstacle::NotInstalled(program) => self.no_such_program(program),
            obstacle => self.obstacle(obstacle),
        }
    }

    /// What a command is for.
    pub fn built_in(self, built_in: BuiltIn) -> &'static str {
        match built_in {
            BuiltIn::Compact => self.to_compact_the_conversation(),
            BuiltIn::Review => self.to_review_the_changes(),
            BuiltIn::Init => self.to_describe_the_project(),
            BuiltIn::Goal => self.to_pursue_a_goal(),
            BuiltIn::Model => self.to_choose_the_model(),
            BuiltIn::NewSession => self.to_begin_a_session(),
            BuiltIn::Changes => self.to_see_the_changes(),
        }
    }

    /// What mia asks once the job of a worker is over.
    pub fn what_becomes(self, worker: &Session) -> &'static str {
        match worker.verdict {
            Some(Verdict::Succeeded) => self.work_is_done(),
            _ => self.work_ended_early(),
        }
    }

    /// Why changes did not get where the user wants them.
    pub fn hurdle(self, hurdle: &Hurdle) -> String {
        match hurdle {
            Hurdle::Changed => self.changes_are_others_by_now().into(),
            Hurdle::Gone => self.changes_are_gone().into(),
            Hurdle::NotTrusted => self.obstacle(&Obstacle::NotTrusted),
            Hurdle::Conflicts(files) => self.both_sides_have_changed(&self.files(files)),
            Hurdle::InTheWay { folder, files } => {
                self.your_changes_are_not_committed(&self.files(files), &name(folder))
            }
            Hurdle::NoTarget => self.no_branch_to_merge_into().into(),
            Hurdle::NoRemote => self.no_remote_to_push_to().into(),
            Hurdle::NotInstalled(program) => {
                self.obstacle(&Obstacle::NotInstalled(program.clone()))
            }
            Hurdle::SignedOut => self.failure(&Failure::SignedOut),
            Hurdle::NoAuthor => self.git_has_no_author().into(),
            Hurdle::DiskFull => self.disk_is_full().into(),
            Hurdle::Locked(file) => self.repository_is_locked(&file.to_string_lossy()),
            Hurdle::NoRepository => self.there_is_no_repository().into(),
            Hurdle::Failed(reason) => reason.clone(),
        }
    }

    /// The first of these files, and how many more there are.
    pub fn files(self, files: &[PathBuf]) -> String {
        const NAMED: usize = 3;
        let named: Vec<_> = files.iter().take(NAMED).map(|file| name(file)).collect();
        match files.len().saturating_sub(NAMED) {
            0 => self.list(&named),
            more => self.files_and_more(more, &self.row(&named)),
        }
    }

    pub fn mode(self, mode: Mode) -> &'static str {
        match mode {
            Mode::Chat => self.chat(),
            Mode::Terminal => self.terminal(),
        }
    }

    pub fn what_it_allows(self, permission: PermissionMode) -> &'static str {
        match permission {
            PermissionMode::Ask => self.before_it_changes_a_file(),
            PermissionMode::AcceptEdits => self.asks_only_before_commands(),
            PermissionMode::FullAccess => self.never_asks_and_can_do(),
        }
    }

    /// Why there is nothing to choose a model from.
    pub fn no_models(self, refused: &Refused) -> String {
        let reason = self.refused(refused);
        self.no_word_of_models(&reason)
    }

    pub fn permission(self, permission: PermissionMode) -> &'static str {
        match permission {
            PermissionMode::Ask => self.asks_first(),
            PermissionMode::AcceptEdits => self.edits_files_freely(),
            PermissionMode::FullAccess => self.full_access(),
        }
    }
}

/// Puts what there is on one line.
pub fn joined(parts: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let mut line = String::new();
    for part in parts {
        if !line.is_empty() {
            // The space of a small text is too narrow to part two names.
            line.push_str("  ·  ");
        }
        line.push_str(part.as_ref());
    }
    line
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The end of what a program said, which can have been a whole screen.
fn last_lines(words: &str) -> String {
    let lines = words.lines().map(str::trim_end);
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mia_domain::{Hurdle, ScriptError, ScriptFault, ScriptPosition};

    use super::last_lines;
    use crate::Language;

    #[test]
    fn of_many_files_in_the_way_only_the_first_are_named() {
        let files = ["src/a.rs", "b.rs", "c.rs", "d.rs", "e.rs"].map(PathBuf::from);
        for (language, count, words) in [
            (Language::EN, 1, "both sides have changed a.rs"),
            (
                Language::EN,
                5,
                "both sides have changed a.rs, b.rs, c.rs and 2 more",
            ),
            (Language::ZH_HANS, 2, "双方都修改了 a.rs 和 b.rs，存在冲突"),
            (
                Language::ZH_HANS,
                5,
                "双方都修改了 a.rs、b.rs、c.rs 和另外 2 个文件，存在冲突",
            ),
        ] {
            let conflicts = Hurdle::Conflicts(files[..count].to_vec());
            assert_eq!(language.hurdle(&conflicts), words);
        }
    }

    #[test]
    fn of_a_whole_screen_only_the_end_is_told() {
        assert_eq!(last_lines("1\n2  \n\n3\n4\n5\n\n\n"), "2\n3\n4\n5");
        assert_eq!(last_lines("\n"), "");
    }

    #[test]
    fn a_mistake_in_a_script_is_told_with_its_place() {
        let position = ScriptPosition { line: 2, column: 5 };
        let error = ScriptError {
            position: Some(position),
            fault: ScriptFault::NoSuchDuty("cook".into()),
        };
        for (language, words) in [
            (Language::EN, "There is no duty “cook”\nLine 2, column 5"),
            (Language::ZH_HANS, "不存在职责“cook”\n第 2 行，第 5 列"),
            (Language::ZH_HANT, "不存在職責「cook」\n第 2 行，第 5 欄"),
            (Language::JA, "「cook」という役割はありません\n2行目、5列目"),
        ] {
            assert_eq!(language.script_error(&error), words);
        }
    }

    #[test]
    fn builtin_templates_localize_positions_and_jobs_across_all_four_locales_with_english_identities()
     {
        use mia_domain::{BUILTIN_TEMPLATES, TemplateSettings};
        use std::collections::HashSet;

        let settings = TemplateSettings::default();
        for language in [
            Language::EN,
            Language::JA,
            Language::ZH_HANS,
            Language::ZH_HANT,
        ] {
            let effective = language.effective_templates(&settings);
            assert_eq!(effective.len(), BUILTIN_TEMPLATES.len());
            let positions: HashSet<_> = effective.iter().map(|t| t.position.as_str()).collect();
            let jobs: HashSet<_> = effective.iter().map(|t| t.job.as_str()).collect();
            assert_eq!(
                positions.len(),
                18,
                "duplicate position in {}",
                language.tag()
            );
            assert_eq!(jobs.len(), 18, "duplicate job in {}", language.tag());
            assert!(
                language.roles_ready_on_demand(18).contains("18"),
                "roles_ready_on_demand missing count in {}",
                language.tag()
            );
            let mut with_disabled = TemplateSettings::default();
            with_disabled.set_enabled("docs-keeper", false);
            let enabled = language.effective_enabled_templates(&with_disabled);
            assert_eq!(enabled.len(), 17);
            assert!(!enabled.iter().any(|t| t.id == "docs-keeper"));
            for (tpl, builtin) in effective.iter().zip(BUILTIN_TEMPLATES) {
                assert_eq!(tpl.identity, builtin.identity);
                assert!(tpl.identity.is_ascii());
                if language != Language::EN {
                    assert_ne!(
                        tpl.position,
                        builtin.position,
                        "{} fell back to English position for {}",
                        language.tag(),
                        tpl.id
                    );
                    assert_ne!(
                        tpl.job,
                        builtin.job,
                        "{} fell back to English job for {}",
                        language.tag(),
                        tpl.id
                    );
                }
            }
        }
        assert_eq!(
            Language::JA.builtin_position("tech-lead"),
            Some("テックリード")
        );
        assert_eq!(Language::JA.builtin_position("builder"), Some("エンジニア"));
        for matched in ["", "Tech lead", "技术领队", "技術領隊", "テックリード"] {
            assert!(
                Language::is_builtin_position("tech-lead", matched),
                "{matched}"
            );
        }
        assert!(!Language::is_builtin_position("tech-lead", "Chief"));
    }
}
