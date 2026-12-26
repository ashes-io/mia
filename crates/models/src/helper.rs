use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use jiff::Timestamp;
use mia_domain::{AgentChoice, OptionValue, ProviderId};
use serde::{Deserialize, Serialize};

use crate::{CallError, Cancel, Keys, Prompt, Settings};

/// A small text job mia does for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Helper {
    /// Names a session. Its material is the session's first message.
    Title,
    /// Its material is the diff to commit, after some recent messages if the project has any.
    CommitMessage,
    /// Title and text of a pull request, laid out like a commit message. Its material is the
    /// branch's commit messages and diff.
    PullRequest,
    /// Says what came of an automation's run. Its material is the run's last reply.
    RunSummary,
}

impl Helper {
    pub const ALL: [Self; 4] = [
        Self::Title,
        Self::CommitMessage,
        Self::PullRequest,
        Self::RunSummary,
    ];
}

/// Who does a helper's job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Runner {
    /// No one: the first line of the material is the title or the summary, and other text is
    /// left to the user.
    Rule,
    /// One background run of an agent, or of the user's default agent if none is named.
    Agent(Option<AgentChoice>),
    /// One call to a model from [`Settings`].
    Model {
        provider: ProviderId,
        model: String,
        #[serde(default)]
        options: BTreeMap<String, OptionValue>,
    },
}

/// Who does which job, where the user has decided it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HelperSettings(BTreeMap<Helper, Runner>);

impl HelperSettings {
    /// The user's choice. Without one, an agent writes what the user asks for, and what mia does
    /// by itself follows the rule, so that nothing is spent unasked.
    pub fn runner(&self, helper: Helper) -> Runner {
        let chosen = self.0.get(&helper).cloned();
        chosen.unwrap_or(match helper {
            Helper::Title | Helper::RunSummary => Runner::Rule,
            Helper::CommitMessage | Helper::PullRequest => Runner::Agent(None),
        })
    }

    pub fn set(&mut self, helper: Helper, runner: Runner) {
        self.0.insert(helper, runner);
    }
}

/// Runs an agent once in the background: given the agent, or `None` for the default one, and the
/// prompt, it returns the reply or, in words for the user, why there is none.
pub type AgentRunner<'a> =
    dyn Fn(Option<&AgentChoice>, &str, &Cancel) -> Result<String, String> + 'a;

/// One thing to write.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    pub helper: Helper,
    /// What to write about, as [`Helper`] says.
    pub material: &'a str,
    /// The language to write in, by its own name, such as `简体中文`.
    pub language: &'a str,
}

/// What a helper wrote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    /// Empty when the rule leaves the text to the user.
    pub text: String,
    /// Set when the text comes from the rule although someone else should have written it.
    pub fallback: Option<Fallback>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fallback {
    pub error: HelperError,
    /// Until then the helper follows the rule. `None` if it was only cancelled.
    pub paused_until: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
pub enum HelperError {
    #[error(transparent)]
    Call(CallError),
    #[error("the agent failed: {0}")]
    Agent(String),
    #[error("the model chosen for this has been removed")]
    ModelRemoved,
    #[error("the reply was empty")]
    Empty,
}

/// Does the helpers' jobs, and remembers which of them failed.
#[derive(Default)]
pub struct Helpers {
    pauses: Mutex<BTreeMap<Helper, Pause>>,
}

struct Pause {
    failures: usize,
    until: Timestamp,
    error: HelperError,
}

/// How long a helper pauses after its first, second and any further failure in a row.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(2 * 60),
    Duration::from_secs(30 * 60),
];

/// The most material a helper is given, in bytes. More costs a lot and adds little.
const MATERIAL: usize = 100_000;

impl Helpers {
    /// Does a job, which can take as long as the agent or the model does. There is always a
    /// draft: if they fail, the rule steps in, and also takes the next jobs until the pause is
    /// over.
    pub fn run(
        &self,
        job: &Job,
        settings: &Settings,
        keys: &dyn Keys,
        agent: &AgentRunner,
        cancel: &Cancel,
        now: Timestamp,
    ) -> Draft {
        let runner = settings.helpers.runner(job.helper);
        let by_rule = |fallback| Draft {
            text: job.helper.rule(job.material),
            fallback,
        };
        if runner == Runner::Rule || job.material.trim().is_empty() {
            return by_rule(None);
        }
        if let Some(pause) = self
            .pauses()
            .get(&job.helper)
            .filter(|pause| pause.until > now)
        {
            return by_rule(Some(pause.fallback()));
        }
        match job.write(&runner, settings, keys, agent, cancel) {
            Ok(text) => {
                self.resume(job.helper);
                Draft {
                    text,
                    fallback: None,
                }
            }
            Err(error) if cancel.is_canceled() => by_rule(Some(Fallback {
                error,
                paused_until: None,
            })),
            Err(error) => by_rule(Some(self.pause(job.helper, error, now))),
        }
    }

    /// Ends the pause of a helper, because the user wants to try again or has changed the
    /// settings.
    pub fn resume(&self, helper: Helper) {
        self.pauses().remove(&helper);
    }

    fn pause(&self, helper: Helper, error: HelperError, now: Timestamp) -> Fallback {
        let mut pauses = self.pauses();
        let failures = match pauses.get(&helper) {
            // Another job failed while this one was running. Together they count once.
            Some(pause) if pause.until > now => return pause.fallback(),
            Some(pause) => pause.failures + 1,
            None => 1,
        };
        let asked = match &error {
            HelperError::Call(CallError::RateLimited { retry_after, .. }) => *retry_after,
            _ => None,
        };
        let usual = PAUSES[failures.min(PAUSES.len()) - 1];
        let length = asked.unwrap_or_default().max(usual);
        let pause = Pause {
            failures,
            until: now.checked_add(length).unwrap_or(Timestamp::MAX),
            error,
        };
        let fallback = pause.fallback();
        pauses.insert(helper, pause);
        fallback
    }

    fn pauses(&self) -> MutexGuard<'_, BTreeMap<Helper, Pause>> {
        self.pauses.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Pause {
    fn fallback(&self) -> Fallback {
        Fallback {
            error: self.error.clone(),
            paused_until: Some(self.until),
        }
    }
}

impl Helper {
    /// What mia writes without any help.
    fn rule(self, material: &str) -> String {
        match self {
            Self::Title | Self::RunSummary => first_line(material),
            Self::CommitMessage | Self::PullRequest => String::new(),
        }
    }

    fn prompt(self) -> &'static str {
        match self {
            Self::Title => include_str!("prompts/title.md"),
            Self::CommitMessage => include_str!("prompts/commit_message.md"),
            Self::PullRequest => include_str!("prompts/pull_request.md"),
            Self::RunSummary => include_str!("prompts/run_summary.md"),
        }
    }
}

impl Job<'_> {
    fn write(
        &self,
        runner: &Runner,
        settings: &Settings,
        keys: &dyn Keys,
        agent: &AgentRunner,
        cancel: &Cancel,
    ) -> Result<String, HelperError> {
        let instructions = self.helper.prompt().replace("{language}", self.language);
        let text = match runner {
            Runner::Rule => return Ok(self.helper.rule(self.material)),
            Runner::Agent(choice) => {
                let prompt = format!("{instructions}\n{}", self.material(MATERIAL));
                agent(choice.as_ref(), &prompt, cancel).map_err(HelperError::Agent)?
            }
            Runner::Model {
                provider,
                model,
                options,
            } => {
                let known = settings.model(*provider, model);
                let (provider, model) = known.ok_or(HelperError::ModelRemoved)?;
                // shortcut: two bytes for each token of a small model, though most text has
                // more. Count tokens if drafts for long diffs turn out poor.
                let window = model.context_window.unwrap_or(u64::MAX).saturating_mul(2);
                let limit = MATERIAL.min(window.try_into().unwrap_or(MATERIAL));
                let prompt = Prompt {
                    instructions: &instructions,
                    input: &self.material(limit),
                };
                let answer = provider.ask(model, options, &prompt, keys, cancel);
                answer.map_err(HelperError::Call)?.text
            }
        };
        let text = match self.helper {
            Helper::Title => first_line(&text),
            _ => text.trim().into(),
        };
        (!text.is_empty()).then_some(text).ok_or(HelperError::Empty)
    }

    /// The material, or as much of it as fits, in the tag that the prompts speak of.
    fn material(&self, limit: usize) -> String {
        let end = self.material.floor_char_boundary(limit);
        format!("<material>\n{}\n</material>", &self.material[..end])
    }
}

/// The first line that is not blank.
fn first_line(text: &str) -> String {
    let mut lines = text.lines().map(str::trim);
    lines
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_and_pull_request_prompts_follow_repository_history_language_before_ui_language() {
        for helper in [Helper::CommitMessage, Helper::PullRequest] {
            let prompt = helper.prompt();
            assert!(
                prompt.contains(
                    "Match the language and style of the recent commit messages when any are \
                     given; otherwise write in {language}."
                ),
                "{helper:?}: {prompt}"
            );
            assert!(!prompt.contains("\n- Write in {language}."), "{prompt}");
        }
        for helper in [Helper::Title, Helper::RunSummary] {
            assert!(helper.prompt().contains("{language}"));
        }
    }
}
