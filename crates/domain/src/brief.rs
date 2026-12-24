use serde::{Deserialize, Serialize};

/// What the user agrees to before a long mission begins, besides the goal itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    pub requirements: Vec<Requirement>,
    /// What must not be done or touched.
    pub off_limits: Vec<String>,
}

/// Something that has to be true at the end of a mission.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub text: String,
    /// How anybody can tell that it is met, such as a command and what has to come out.
    pub check: String,
}

impl Brief {
    /// Whether it asks for something, and says for all of that how anybody can tell.
    pub fn is_complete(&self) -> bool {
        let is_said = |text: &String| !text.trim().is_empty();
        let mut requirements = self.requirements.iter();
        !self.requirements.is_empty()
            && requirements.all(|it| is_said(&it.text) && is_said(&it.check))
    }
}
