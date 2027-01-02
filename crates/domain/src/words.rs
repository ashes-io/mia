use serde::{Deserialize, Serialize};

use crate::{AgentCommand, PictureId, WishedMission};

/// What the user says to an agent in one go: a text, pictures, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
    /// They are the user's own until this is said, and every session that hears it gets them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<PictureId>,
    /// How to work on it, if the user has chosen that. A bot is told, and proposes such a mission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wish: Option<WishedMission>,
    /// The user has written it where an exclamation mark at the beginning makes it a command for
    /// the shell. An exclamation mark alone never does, whoever the words are from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub for_shell: bool,
}

impl Words {
    /// What the shell is to run, if that is what the user wants.
    pub fn for_shell(&self) -> Option<&str> {
        let line = self.text.strip_prefix('!').filter(|_| self.for_shell)?;
        Some(line.trim()).filter(|line| !line.is_empty())
    }

    /// Whether it is a command, for the shell or for the agent. None is run in the middle of a turn.
    pub fn is_command(&self) -> bool {
        self.for_shell().is_some() || AgentCommand::read(&self.text).is_some()
    }

    /// Several answers to one question.
    pub fn together(answers: Vec<Self>) -> Self {
        let texts = answers.iter().map(|it| &*it.text);
        let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
        Self {
            text: texts.join("\n"),
            pictures: answers
                .iter()
                .flat_map(|it| &it.pictures)
                .copied()
                .collect(),
            ..Self::default()
        }
    }

    /// Whether there is nothing in it for an agent.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures.is_empty()
    }
}

impl From<String> for Words {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<&str> for Words {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_user_has_written_for_it_is_run_by_the_shell() {
        let written = |text: &str| Words {
            for_shell: true,
            ..text.into()
        };
        assert_eq!(written("! ls -la\n").for_shell(), Some("ls -la"));
        assert_eq!(written("!!ls").for_shell(), Some("!ls"));
        for no_command in ["ls", " !ls", "!", "! \n"] {
            assert_eq!(written(no_command).for_shell(), None, "{no_command}");
        }
        assert_eq!(Words::from("!rm -r .").for_shell(), None);

        assert!(written("!ls").is_command());
        assert!(Words::from("/compact").is_command());
        assert!(!Words::from("!ls").is_command());
    }
}
