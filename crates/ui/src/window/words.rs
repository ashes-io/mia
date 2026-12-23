//! What several parts of the window say in the same words.

use gpui_kit::SharedString;
use mia_domain::{
    Bot, Dialog, Obstacle, Outcome, PermissionMode, Role, Session, SessionState, Workbench,
};

use super::desk::{Page, Panel};
use crate::Language;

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

    /// What an agent is doing, as far as it has said so.
    pub fn doing(self, state: &SessionState) -> SharedString {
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
            Obstacle::Crashed(crash) => (
                format!("The agent ended while it was starting: {}", crash.words),
                format!("agent 在启动时退出了：{}", crash.words),
            ),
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
