use crate::Language;

/// A bot to begin with. Everything about it can be changed.
pub struct Template {
    name: Bilingual,
    /// What it is for, in one sentence.
    job: Bilingual,
    identity: Bilingual,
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
    },
];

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
}
