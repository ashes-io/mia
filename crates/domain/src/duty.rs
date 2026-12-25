use serde::{Deserialize, Serialize};

use crate::DutyId;

/// What a member of a mission is there to do.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Duty {
    /// Divides the goal, hands out the parts and says when it is reached.
    Lead,
    /// Finds out what the others need to know.
    Explore,
    Build,
    /// Reads what was built, and says whether it is good.
    Review,
    /// Tries to break what was built.
    Challenge,
    /// Holds what was built against what was wanted.
    Audit,
    /// One that the user has added.
    Custom(DutyId),
}

/// What a member does to the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Manner {
    /// Changes it. This work is joined to the branch of the mission.
    Changes,
    /// Says whether the work of others is good.
    Judges,
    /// Changes nothing that anybody else gets to see.
    Looks,
}

/// A duty that the user has added to those that mia knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomDuty {
    pub id: DutyId,
    pub name: String,
    /// What a member with this duty is told about it.
    pub text: String,
    pub manner: Manner,
}

impl Duty {
    /// Those that mia knows.
    pub const OWN: [Self; 6] = [
        Self::Lead,
        Self::Explore,
        Self::Build,
        Self::Review,
        Self::Challenge,
        Self::Audit,
    ];

    /// What a member of a mission can be there for. `custom` are the duties that the user has
    /// added.
    pub fn of_members(custom: &[CustomDuty]) -> impl Iterator<Item = Self> {
        let own = Self::OWN.into_iter().filter(|duty| *duty != Self::Lead);
        own.chain(custom.iter().map(|duty| Self::Custom(duty.id)))
    }

    /// What agents call it.
    pub fn name<'a>(&self, custom: &'a [CustomDuty]) -> &'a str {
        match self {
            Self::Lead => "lead",
            Self::Explore => "explore",
            Self::Build => "build",
            Self::Review => "review",
            Self::Challenge => "challenge",
            Self::Audit => "audit",
            Self::Custom(id) => {
                let duty = custom.iter().find(|duty| duty.id == *id);
                duty.map_or("gone", |duty| &duty.name)
            }
        }
    }

    /// `custom` are the duties that the user has added. One that is not among them changes
    /// nothing, because nobody knows whether it should.
    pub fn manner(&self, custom: &[CustomDuty]) -> Manner {
        match self {
            Self::Build => Manner::Changes,
            Self::Review | Self::Challenge | Self::Audit => Manner::Judges,
            Self::Lead | Self::Explore => Manner::Looks,
            Self::Custom(id) => {
                let duty = custom.iter().find(|duty| duty.id == *id);
                duty.map_or(Manner::Looks, |duty| duty.manner)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn a_duty_of_the_users_own_does_what_they_have_said() {
        let translate = CustomDuty {
            id: Uuid::from_u128(1).into(),
            name: "翻译".into(),
            text: "Translate what is new.".into(),
            manner: Manner::Changes,
        };
        let duty = Duty::Custom(translate.id);
        assert_eq!(duty.manner(&[translate]), Manner::Changes);
        assert_eq!(duty.manner(&[]), Manner::Looks);
    }
}
