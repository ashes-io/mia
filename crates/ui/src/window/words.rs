//! What several parts of the window say in the same words.

use gpui_kit::SharedString;
use jiff::Timestamp;
use mia_domain::{
    Bot, ChainId, Dialog, Failure, Fate, ItemError, Landing, LandingState, Mode, NoReport,
    Obstacle, Outcome, Party, PermissionMode, Permit, Refused, Role, Session, SessionState,
    Verdict, Wish, Workbench,
};

use super::desk::{Page, Panel};
use crate::{Language, language::amid};

impl Language {
    /// What a session is called where it is listed. A Home goes by the name of its bot.
    pub fn session(self, session: &Session, workbench: &Workbench) -> SharedString {
        if let Role::Home(bot) = session.role
            && let Some(bot) = workbench.bot(bot)
        {
            return self.bot(bot);
        }
        if session.title.trim().is_empty() {
            self.pick("Untitled session", "未命名的会话").into()
        } else {
            session.title.clone().into()
        }
    }

    pub fn bot(self, bot: &Bot) -> SharedString {
        if bot.name.trim().is_empty() {
            self.pick("Unnamed bot", "未命名的 bot").into()
        } else {
            bot.name.clone().into()
        }
    }

    /// How things are in a session: what came of the job of a worker that rests after it and of
    /// its changes, and otherwise what the agent is doing.
    pub fn progress(self, session: &Session, now: Timestamp) -> SharedString {
        let rests = matches!(
            session.state,
            SessionState::Idle(_) | SessionState::Stopped { .. }
        );
        match session.verdict.filter(|_| rests) {
            Some(verdict) => {
                let landing = session.landing.as_ref();
                let landing = landing.and_then(|landing| self.landing(landing));
                let verdict = SharedString::from(self.verdict(verdict));
                joined([Some(verdict), landing].into_iter().flatten())
            }
            None => self.doing(&session.state, now),
        }
    }

    /// What became of changes, unless that is up to the bot or the worker for now.
    fn landing(self, landing: &Landing) -> Option<SharedString> {
        let words = match landing.state {
            LandingState::WithBot | LandingState::Decided(Fate::SentBack) => return None,
            LandingState::Undecided => self.pick("Changes wait for you", "改动等你决定"),
            LandingState::Decided(Fate::PutOff) => self.pick("Changes put off", "改动先放着"),
            LandingState::Decided(Fate::Proposed) => self.pick("In a pull request", "已提 PR"),
            LandingState::Decided(Fate::Merged) => self.pick("Merged", "已合并"),
            LandingState::Decided(Fate::Discarded) => self.pick("Discarded", "改动已丢弃"),
        };
        Some(words.into())
    }

    fn verdict(self, verdict: Verdict) -> &'static str {
        match verdict {
            Verdict::Succeeded => self.pick("Done", "完成了"),
            Verdict::Failed => self.pick("Not done", "没有完成"),
            Verdict::Missing(why) => match why {
                NoReport::Withheld => self.pick("Ended without a report", "结束了，但没有交报告"),
                NoReport::NotStarted => self.pick("Could not start", "没能启动"),
                NoReport::ProgramEnded => self.pick("Its program ended", "程序中途退出了"),
                NoReport::StoppedByBot => self.pick("Stopped by its bot", "被 bot 停下了"),
                NoReport::StoppedByUser => self.pick("Stopped by you", "你把它停下了"),
                NoReport::NotTrusted => self.pick(
                    "Stopped, because the project is not trusted",
                    "项目不受信任，已停下",
                ),
                NoReport::MiaEnded => self.pick("Cut off when mia ended", "mia 退出时中断了"),
            },
        }
    }

    /// Whoever sends or gets a message.
    pub fn party(self, party: Party, workbench: &Workbench) -> SharedString {
        let name = match party {
            Party::Bot(bot) => workbench.bot(bot).map(|bot| self.bot(bot)),
            Party::Worker(worker) => {
                let worker = workbench.session(worker);
                worker.map(|worker| self.session(worker, workbench))
            }
        };
        name.unwrap_or_else(|| self.pick("Someone who is gone", "已经不在的成员").into())
    }

    /// The bots that take part in a chain.
    pub fn bots_in(self, chain: ChainId, workbench: &Workbench) -> SharedString {
        let bots = workbench.bots_in(chain).into_iter();
        joined(bots.map(|bot| self.party(Party::Bot(bot), workbench)))
    }

    /// What there is to decide about a chain that has reached a limit.
    pub fn at_limit(self) -> &'static str {
        self.pick(
            "This has gone on for long without you. Go on?",
            "它们已经自己来回很久了，要继续吗？",
        )
    }

    /// What there is to decide about messages that may or may not have reached someone.
    pub fn unconfirmed(self, receiver: &str, count: usize) -> SharedString {
        match (self, count) {
            (Self::English, 1) => format!("Did {receiver} get this message?"),
            (Self::English, _) => format!("Did {receiver} get these {count} messages?"),
            (Self::Chinese, 1) => format!("{}收到这条消息了吗？", amid(receiver).trim_start()),
            (Self::Chinese, _) => {
                format!("{}收到这 {count} 条消息了吗？", amid(receiver).trim_start())
            }
        }
        .into()
    }

    /// What to know before a message is sent again.
    pub fn risk_of_twice(self) -> &'static str {
        self.pick(
            "The agent ended before it confirmed. If it is sent again, something may be done twice.",
            "agent 还没确认就退出了。再发一次，同一件事可能会做两遍。",
        )
    }

    /// What has happened to workers, the first of which has this title.
    pub fn cut_off(self, title: &str, count: usize) -> SharedString {
        match (self, count) {
            (Self::English, 1) => format!("mia ended while a worker was on “{title}”"),
            (Self::English, _) => format!("mia ended while {count} workers were at work"),
            (Self::Chinese, 1) => format!("mia 退出时，“{title}”被打断了"),
            (Self::Chinese, _) => format!("mia 退出时，{count} 个 worker 被打断了"),
        }
        .into()
    }

    /// What an agent needs the user for in the browser.
    pub fn wish(self, wish: &Wish) -> SharedString {
        match wish {
            Wish::Permit(Permit::Host { host }) => self.page_of_host(host).into(),
            Wish::Permit(Permit::Upload { files, to }) => {
                self.upload(&self.files(files), to).into()
            }
            Wish::Page { reason, .. } => match reason {
                Some(reason) => reason.clone().into(),
                None => self.page_wanted_back().into(),
            },
        }
    }

    /// What to know before a wish is granted.
    pub fn about_wish(self, wish: &Wish) -> SharedString {
        match wish {
            Wish::Permit(Permit::Host { .. }) => self.page_of_host_about().into(),
            Wish::Permit(Permit::Upload { files, .. }) => {
                let paths: Vec<_> = files.iter().map(|file| file.to_string_lossy()).collect();
                paths.join("\n").into()
            }
            Wish::Page { .. } => self.page_in_your_hands().into(),
        }
    }

    /// What an agent is doing, as far as it has said so.
    pub fn doing(self, state: &SessionState, now: Timestamp) -> SharedString {
        if let Some(until) = state.waits_until(now) {
            let left = self.left(until.duration_since(now));
            return match self {
                Self::English => format!("Can go on in {left}"),
                Self::Chinese => format!("{left}后可以继续"),
            }
            .into();
        }
        match state {
            SessionState::Unknown => self.pick("The agent gives no signal", "agent 没有报告状态"),
            SessionState::Working => self.pick("Working", "进行中"),
            SessionState::Asking(Dialog::Approval) => {
                self.pick("Waits for your approval", "等你批准")
            }
            SessionState::Asking(Dialog::Question) => {
                self.pick("Waits for your answer", "等你回答")
            }
            SessionState::Idle(None) => self.pick("Ready", "待命"),
            SessionState::Idle(Some(Outcome::Completed)) => {
                self.pick("Finished its turn", "这一回合已完成")
            }
            SessionState::Idle(Some(Outcome::Interrupted))
            | SessionState::Stopped { interrupted: true } => self.pick("Interrupted", "已中断"),
            SessionState::Idle(Some(Outcome::Failed { reason, .. })) => {
                return match self {
                    Self::English => format!("Failed: {reason}"),
                    Self::Chinese => format!("失败：{reason}"),
                }
                .into();
            }
            SessionState::Stopped { interrupted: false } => self.pick("Stopped", "已停止"),
            SessionState::Starting => self.pick("Starting", "正在启动"),
            SessionState::CannotStart(obstacle) => return self.obstacle(obstacle),
        }
        .into()
    }

    /// Why the agent of a session does not start.
    pub fn obstacle(self, obstacle: &Obstacle) -> SharedString {
        let (english, chinese): (String, String) = match obstacle {
            Obstacle::NoProject => (
                "The project is no longer in mia".into(),
                "项目已经不在 mia 里".into(),
            ),
            Obstacle::NotTrusted => (
                "You have not trusted the project".into(),
                "你还没有信任这个项目".into(),
            ),
            Obstacle::UnknownAgent(agent) => (
                format!("mia does not know the agent {agent}"),
                format!("mia 不认识 {agent} 这个 agent"),
            ),
            Obstacle::NoSuchMode => (
                "The agent does not have this mode".into(),
                "这个 agent 没有这种模式".into(),
            ),
            Obstacle::NotInstalled(program) => (
                format!("{program} is not installed"),
                format!("没有安装 {program}"),
            ),
            Obstacle::Broken { program, reason } => (
                format!("{program} does not run: {reason}"),
                format!("{program} 运行不了：{reason}"),
            ),
            Obstacle::TooOld {
                program,
                found,
                needed,
            } => (
                format!("{program} {found} is too old, mia needs {needed}"),
                format!("{program} {found} 太旧，mia 需要 {needed}"),
            ),
            Obstacle::NoSecret(variable) => (
                format!("The value of {variable} is no longer in the keyring"),
                format!("密钥环里已经没有 {variable} 的值了"),
            ),
            Obstacle::NoKeyring(reason) => (
                format!("The keyring cannot be used: {reason}"),
                format!("密钥环无法使用：{reason}"),
            ),
            Obstacle::NoWorktree(reason) => (
                format!("No worktree could be made for it: {reason}"),
                format!("无法为它创建 worktree：{reason}"),
            ),
            Obstacle::ConversationLost => (
                "The agent no longer has the conversation".into(),
                "agent 已经没有这段对话了".into(),
            ),
            Obstacle::Refused(reason) => (
                format!("The agent refused: {reason}"),
                format!("agent 拒绝启动：{reason}"),
            ),
            Obstacle::Crashed(crash) => {
                let words = last_lines(&crash.words);
                (
                    format!("The agent ended while it was starting: {words}"),
                    format!("agent 在启动时退出了：{words}"),
                )
            }
            Obstacle::TimedOut => (
                "The agent did not get ready in time".into(),
                "agent 没有及时准备好".into(),
            ),
            Obstacle::Failed(reason) => (
                format!("The system refused: {reason}"),
                format!("系统不允许：{reason}"),
            ),
        };
        match self {
            Self::English => english,
            Self::Chinese => chinese,
        }
        .into()
    }

    /// Why an automation does not do what it is for.
    pub fn failure(self, failure: &Failure) -> SharedString {
        let (english, chinese): (String, String) = match failure {
            Failure::NoProject => return self.obstacle(&Obstacle::NoProject),
            Failure::NotTrusted => return self.obstacle(&Obstacle::NotTrusted),
            Failure::NotStarted(obstacle) => return self.obstacle(obstacle),
            Failure::NotInstalled(program) => {
                return self.obstacle(&Obstacle::NotInstalled(program.clone()));
            }
            Failure::Turn(reason) => (format!("Failed: {reason}"), format!("失败：{reason}")),
            Failure::Precheck(reason) => (
                format!("The precheck cannot be run: {reason}"),
                format!("前置检查运行不了：{reason}"),
            ),
            Failure::PrecheckTimedOut => (
                "The precheck took too long".into(),
                "前置检查花的时间太长".into(),
            ),
            Failure::SignedOut => (
                "Nobody is signed in to gh. Run gh auth login".into(),
                "gh 还没有登录，请运行 gh auth login".into(),
            ),
            Failure::GitHub(reason) => (
                format!("GitHub cannot be asked: {reason}"),
                format!("无法查询 GitHub：{reason}"),
            ),
            Failure::TooOften(times) => (
                format!("Woke the bot {times} times within a day, so it takes a break"),
                format!("一天内唤醒了 bot {times} 次，先停一停"),
            ),
            Failure::NoTokensLeft => (
                "The bot has used up its tokens for today".into(),
                "bot 用完了今天的 token".into(),
            ),
        };
        match self {
            Self::English => english,
            Self::Chinese => chinese,
        }
        .into()
    }

    /// Why mia did not do what the user wanted.
    pub fn refused(self, refused: &Refused) -> SharedString {
        let word = match refused {
            Refused::Gone => self.pick("it no longer exists", "它已经不存在了"),
            Refused::Empty => self.pick("there is nothing in it", "里面什么也没有"),
            Refused::NameTaken => self.pick("the name is taken", "这个名字已经有了"),
            Refused::Changed => self.pick(
                "someone else has changed it meanwhile",
                "这期间有人改过它了",
            ),
            Refused::BotPaused => self.pick("the bot is paused", "这个 bot 暂停了"),
            Refused::NeverDue => self.pick("this time never comes", "这个时间不会到来"),
            Refused::AtWork => self.pick(
                "the agent is at work, and has to end its turn first",
                "agent 正在工作，要等这一回合结束",
            ),
            Refused::NoSuchPermission => self.pick(
                "the agent does not have this permission mode",
                "这个 agent 没有这种权限模式",
            ),
            Refused::NotAFolder => self.pick("this is not a folder", "这不是文件夹"),
            Refused::NameNotText => self.pick(
                "the folder has a name that is not valid text",
                "文件夹的名字不是有效的文字",
            ),
            Refused::Delivered => self.pick("the agent has already read it", "agent 已经读过了"),
            Refused::Item(ItemError::Closed) => {
                self.pick("the item is already closed", "这个事项已经结束了")
            }
            Refused::Item(ItemError::NothingToDecide) => {
                self.pick("nothing has to be decided any more", "已经不用决定了")
            }
            Refused::Item(ItemError::WorkersRunning(_)) => {
                self.pick("workers are still on the item", "还有 worker 在做这个事项")
            }
            Refused::Quitting => self.pick("mia is about to end", "mia 正在退出"),
            Refused::OutOfReach => self.service_out_of_reach(),
            Refused::Unknown => self.service_ended_meanwhile(),
            Refused::Agent(obstacle) => return self.obstacle(obstacle),
            Refused::Landing(hurdle) => return self.hurdle(hurdle),
            Refused::WrongSetting(reason)
            | Refused::NotSaved(reason)
            | Refused::NotWritten(reason)
            | Refused::Unreadable(reason) => return reason.clone().into(),
        };
        word.into()
    }

    pub fn mode(self, mode: Mode) -> &'static str {
        match mode {
            Mode::Chat => self.pick("Chat", "聊天"),
            Mode::Terminal => self.pick("Terminal", "终端"),
        }
    }

    pub fn what_it_allows(self, permission: PermissionMode) -> &'static str {
        match permission {
            PermissionMode::Ask => self.pick(
                "Before it changes a file or runs a command",
                "改文件、运行命令之前都先问你",
            ),
            PermissionMode::AcceptEdits => {
                self.pick("Asks only before it runs a command", "运行命令之前才问你")
            }
            PermissionMode::FullAccess => self.pick(
                "Never asks, and can do all that you can",
                "什么都不问，你能做的它都能做",
            ),
        }
    }

    /// Why there is nothing to choose a model from.
    pub fn no_models(self, refused: &Refused) -> String {
        let reason = self.refused(refused);
        match self {
            Self::English => format!("The agent did not say which models it has: {reason}"),
            Self::Chinese => format!("agent 没有说有哪些模型：{reason}"),
        }
    }

    pub fn permission(self, permission: PermissionMode) -> &'static str {
        match permission {
            PermissionMode::Ask => self.pick("Asks first", "先问再做"),
            PermissionMode::AcceptEdits => self.pick("Edits files freely", "可以直接改文件"),
            PermissionMode::FullAccess => self.pick("Full access", "完全放行"),
        }
    }

    pub fn page(self, page: Page) -> &'static str {
        match page {
            Page::NewBot => self.pick("New bot", "新建 bot"),
            Page::Messages => self.pick("Messages", "消息"),
            Page::Automations => self.pick("Automations", "自动化"),
            Page::Projects => self.pick("Projects", "项目"),
            Page::Settings => self.pick("Settings", "设置"),
            Page::Profile(_) => self.pick("Profile", "档案"),
        }
    }

    pub fn inbox(self) -> &'static str {
        self.pick("Inbox", "收件箱")
    }

    pub fn panel(self, panel: Panel) -> &'static str {
        match panel {
            Panel::Changes => self.pick("Changes", "改动"),
            Panel::Browser => self.pick("Browser", "浏览器"),
            Panel::Items => self.pick("Items", "事项"),
            Panel::Profile => self.pick("Profile", "档案"),
        }
    }
}

/// Puts what there is on one line.
pub fn joined(parts: impl IntoIterator<Item = impl AsRef<str>>) -> SharedString {
    let mut line = String::new();
    for part in parts {
        if !line.is_empty() {
            // The space of a small text is too narrow to part two names.
            line.push_str("  ·  ");
        }
        line.push_str(part.as_ref());
    }
    line.into()
}

/// The end of what a program said, which can have been a whole screen.
fn last_lines(words: &str) -> String {
    let lines = words.lines().map(str::trim_end);
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::last_lines;

    #[test]
    fn of_a_whole_screen_only_the_end_is_told() {
        assert_eq!(last_lines("1\n2  \n\n3\n4\n5\n\n\n"), "2\n3\n4\n5");
        assert_eq!(last_lines("\n"), "");
    }
}
