use jiff::civil::Time;
use mia_domain::{Plan, RunIn, Schedule, Wake, Weekly};

use crate::Language;

/// A bot to begin with. Everything about it can be changed.
pub struct Template {
    name: Bilingual,
    /// What it is for, in one sentence.
    job: Bilingual,
    identity: Bilingual,
    /// What it could do without being told.
    habit: Option<Habit>,
}

/// Something a bot does at nine o'clock on some days.
pub struct Habit {
    name: Bilingual,
    instructions: Bilingual,
    /// Monday comes first.
    days: [bool; 7],
}

type Bilingual = (&'static str, &'static str);

/// What developers need most often, the most useful one first.
pub const TEMPLATES: [Template; 5] = [
    Template {
        name: ("Builder", "开发"),
        job: (
            "Builds features and fixes bugs, up to a change that is ready to merge.",
            "实现功能、修 bug，一直做到改动可以合并。",
        ),
        identity: (
            include_str!("templates/builder.en.md"),
            include_str!("templates/builder.zh.md"),
        ),
        habit: None,
    },
    Template {
        name: ("Reviewer", "审查"),
        job: (
            "Reads every change before it goes in, and says what has to be different.",
            "在合并之前读每一处改动，说清楚哪里必须改。",
        ),
        identity: (
            include_str!("templates/reviewer.en.md"),
            include_str!("templates/reviewer.zh.md"),
        ),
        habit: Some(Habit {
            name: ("Open pull requests", "看待审的 PR"),
            instructions: (
                "Look at the pull requests that are open, in every project you know. Review \
                 those that have changed since you last looked, and tell me which of them wait \
                 for me.",
                "看一下你知道的每个项目里还开着的 pull request。上次看过之后又有改动的，审查一遍，再告诉我哪些在等我。",
            ),
            days: WORKDAYS,
        }),
    },
    Template {
        name: ("Docs keeper", "文档"),
        job: (
            "Keeps the documentation true, whatever changes in the code.",
            "不管代码怎么变，都让文档保持正确。",
        ),
        identity: (
            include_str!("templates/writer.en.md"),
            include_str!("templates/writer.zh.md"),
        ),
        habit: Some(Habit {
            name: ("Check the documentation", "核对文档"),
            instructions: (
                "Compare the documentation with everything that has been merged since your last \
                 visit. Put right what is clear, and ask me about the rest all at once.",
                "把文档和你上次看过之后合并的改动对一遍。清楚的直接改好，其余的一次问完。",
            ),
            days: [true, false, false, false, false, false, false],
        }),
    },
    Template {
        name: ("Release manager", "发版"),
        job: (
            "Prepares new versions and brings them out without surprises.",
            "准备新版本，稳稳当当地发出去。",
        ),
        identity: (
            include_str!("templates/releaser.en.md"),
            include_str!("templates/releaser.zh.md"),
        ),
        habit: None,
    },
    Template {
        name: ("Issue sorter", "整理 issue"),
        job: (
            "Goes through new issues, finds out what is behind them and says what matters.",
            "过一遍新来的 issue，查清楚原因，告诉你哪些要紧。",
        ),
        identity: (
            include_str!("templates/sorter.en.md"),
            include_str!("templates/sorter.zh.md"),
        ),
        habit: Some(Habit {
            name: ("New issues", "新来的 issue"),
            instructions: (
                "Go through the issues that are new or have new comments since you last looked, \
                 and tell me which of them need me.",
                "过一遍上次看过之后新来的、或者有新评论的 issue，告诉我哪些需要我处理。",
            ),
            days: WORKDAYS,
        }),
    },
];

const WORKDAYS: [bool; 7] = [true, true, true, true, true, false, false];

impl Template {
    pub fn name(&self, l: Language) -> &'static str {
        l.pick(self.name.0, self.name.1)
    }

    pub fn job(&self, l: Language) -> &'static str {
        l.pick(self.job.0, self.job.1)
    }

    /// Who the bot is and how it works, in Markdown.
    pub fn identity(&self, l: Language) -> &'static str {
        l.pick(self.identity.0, self.identity.1)
    }

    pub fn habit(&self) -> Option<&Habit> {
        self.habit.as_ref()
    }
}

impl Habit {
    /// The same as an automation. `None` if there is no day on which it is due.
    pub fn plan(&self, l: Language) -> Option<Plan> {
        let time = Time::constant(9, 0, 0, 0);
        let days = self.days;
        let schedule = Schedule::Cron(Weekly { time, days }.cron()?);
        let grace = schedule.usual_grace();
        Some(Plan {
            name: l.pick(self.name.0, self.name.1).into(),
            wake: Wake::At { schedule, grace },
            instructions: l.pick(self.instructions.0, self.instructions.1).into(),
            run_in: RunIn::Home,
            precheck: None,
        })
    }
}
