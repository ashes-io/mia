use std::collections::HashMap;

use jiff::SignedDuration;
use mia_domain::*;
use mia_ui::Language;

use super::{CELIA, DOCS, IRIS, ROWAN, ago, id, space};

pub const MORNING: u128 = 201;
pub const REVIEWS: u128 = 202;
pub const PAGES: u128 = 203;
pub const NIGHTLY: u128 = 204;
pub const REMINDER: u128 = 205;

pub fn at(schedule: Schedule) -> Wake {
    let grace = schedule.usual_grace();
    Wake::At { schedule, grace }
}

pub fn cron(text: &str) -> Schedule {
    Schedule::Cron(text.parse().expect("this is a cron expression"))
}

pub fn automation(n: u128, bot: u128, name: &str, wake: Wake, instructions: &str) -> Automation {
    let plan = Plan {
        name: name.into(),
        wake,
        instructions: instructions.into(),
        run_in: RunIn::Home,
        precheck: None,
    };
    Automation::new(id(n), space(bot), plan, Planner::User, ago(1))
}

fn event(kind: EventKind, number: u64, title: &str) -> GitHubEvent {
    GitHubEvent {
        id: format!("{kind:?} {number}"),
        at: ago(190),
        kind,
        number,
        title: title.into(),
        url: format!("https://github.com/o/shop-web/pull/{number}"),
        labels: Vec::new(),
        by: Some("linus".into()),
        standing: None,
        by_user: false,
        detail: None,
        text: String::new(),
    }
}

/// One of every kind, and what came of them.
pub fn automations(l: Language) -> (Vec<Automation>, HashMap<AutomationId, Vec<Run>>) {
    let mut morning = automation(
        MORNING,
        ROWAN,
        l.pick("Morning look", "早上看一遍"),
        at(cron("30 8 * * 1-5")),
        l.pick(
            "Look at the open pull requests. Tell me which of them wait for me, the oldest first, \
             and what each needs in one line.",
            "看一下还开着的 pull request，告诉我哪些在等我，最早的排在最前，每个用一行说清楚要做什么。",
        ),
    );
    let reviews = automation(
        REVIEWS,
        CELIA,
        l.pick("Reviews", "审查意见"),
        Wake::On(Watch {
            project: id(1),
            events: [EventKind::PullRequestReviewed, EventKind::ChecksFinished].into(),
            label: None,
            number: None,
        }),
        l.pick(
            "Read what the reviewers want, and hand it to whoever wrote the code.",
            "看看审查者要什么，交给写这段代码的人。",
        ),
    );
    let mut pages = automation(
        PAGES,
        DOCS,
        l.pick("Go through the pages", "核对文档"),
        at(cron("0 9 * * 1")),
        l.pick(
            "Compare the documentation with what has been merged since last Monday.",
            "把文档和上周一以来合并的改动对一遍。",
        ),
    );
    pages.planned_by = Planner::Bot;
    pages.plan.run_in = RunIn::NewSession;
    let mut nightly = automation(
        NIGHTLY,
        IRIS,
        l.pick("Watch the release branch", "盯着发版分支"),
        at(Schedule::Every { minutes: 120 }),
        l.pick(
            "Say what has changed on the release branch, and whether it can still go out.",
            "说说发版分支上有什么变化，还能不能发。",
        ),
    );
    nightly.plan.precheck = Some(Precheck {
        command: "git fetch && ! git diff --quiet HEAD origin/release".into(),
        project: id(1),
    });
    for minutes in [25, 24, 22] {
        nightly.fail(Failure::PrecheckTimedOut, None, ago(minutes));
    }
    let mut reminder = automation(
        REMINDER,
        ROWAN,
        l.pick("Every fifth minute", "每五分钟一次"),
        at(cron("*/5 9-17 * * *")),
        l.pick("Look whether the queue is empty.", "看看队列是不是空了。"),
    );
    reminder.paused = true;

    let run = |automation: u128, minutes, result| Run {
        result,
        ..Run::new(id(automation), ago(minutes))
    };
    let ended = |session: u128, outcome| RunResult::Ended {
        session: id(session),
        outcome,
    };
    let home = 100 + ROWAN;
    const DAY: i64 = 24 * 60;
    let mut by_hand = run(MORNING, 190, ended(home, Outcome::Completed));
    by_hand.by_hand = true;
    by_hand.took = Some(SignedDuration::from_secs(48));
    let said = "Three pull requests wait for you.";
    by_hand.said = Some(l.pick(said, "有三个 pull request 在等你。").into());
    let failed = Outcome::Failed {
        reason: l.pick("the model is overloaded", "模型过载了").into(),
        retry_at: None,
    };
    let of_morning = vec![
        by_hand,
        run(MORNING, DAY, ended(home, Outcome::Completed)),
        run(MORNING, 2 * DAY, RunResult::Missed),
        run(MORNING, 3 * DAY, ended(home, failed)),
        run(MORNING, 6 * DAY, ended(home, Outcome::Completed)),
    ];
    morning.run = of_morning.first().cloned();
    let title = l.pick("Keep unfinished characters", "留住没收完的字符");
    let mut woken = run(REVIEWS, 190, ended(100 + CELIA, Outcome::Completed));
    woken.events = vec![
        event(EventKind::PullRequestReviewed, 214, title),
        event(EventKind::ChecksFinished, 214, title),
    ];
    let late = run(NIGHTLY, 22, RunResult::Failed(Failure::PrecheckTimedOut));
    let skipped = run(NIGHTLY, 140, RunResult::Skipped);
    let runs = HashMap::from([
        (id(MORNING), of_morning),
        (id(REVIEWS), vec![woken]),
        (id(NIGHTLY), vec![late, skipped]),
    ]);
    let all = vec![morning, reviews, pages, nightly, reminder];
    (all, runs)
}

/// A schedule that makes up for nothing.
pub fn strictly(schedule: Schedule) -> Wake {
    Wake::At {
        schedule,
        grace: SignedDuration::ZERO,
    }
}
