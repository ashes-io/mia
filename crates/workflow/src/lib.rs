//! Works out what the script of a workflow wants done next.
//!
//! A script is written in Starlark, a small dialect of Python, and leads a mission with these
//! building blocks:
//!
//! | | |
//! | --- | --- |
//! | `phase(name)` | Begins a named part. What is logged and who is started from here on belongs to it. Inside of `parallel` and `pipeline` it holds for the rest of the item. |
//! | `log(*values)` | Tells the user something on the way. |
//! | `agent(prompt, duty=…)` | Has an agent do something and gives its result: a text, or what `schema=…` asks for, a JSON Schema. With `name=…`, all calls of that name go to the same agent, which remembers the earlier ones. `entry=…` names an entry of the team. If the agent fails, so does the script, unless `on_failure=…` says what to go on with. |
//! | `parallel(items, function)` | Calls the function with every item at the same time and gives the results in the order of the items. |
//! | `pipeline(items, function)` | The same with one item after the other. |
//! | `print(*values)` | Adds a line to the output, which is there when the script ends. |
//! | `args` | A dictionary of what the script was started with. |
//!
//! It has no files, no network, no clock and no chance, so the same results always lead to the same
//! next step. That is why nobody has to keep a running script: [`run`] starts it from the top every
//! time, and gives it the results that are there by now.
//!
//! The interpreter is no fence against a script that is made to do harm. [`run_apart`] has another
//! program run it, and is what a program with anything to lose should use.

mod apart;
mod form;
mod script;

use std::{collections::HashMap, fmt};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use apart::{COMMAND, check_apart, run_apart, serve};
pub use form::check;
pub use script::run;

/// A script and all that decides how far it comes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Input {
    pub script: String,
    pub args: Map<String, Value>,
    pub answers: Answers,
    pub limits: Limits,
}

/// What the calls of a script have led to so far, by their places.
pub type Answers = HashMap<Place, Answer>;

/// How far a script comes with the results that there are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// The names of all phases that have begun, in the order in which the script comes to them.
    pub phases: Vec<String>,
    /// All that it has logged since the start.
    pub log: Vec<Line>,
    pub next: Next,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub phase: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Next {
    /// The script needs the results of these calls, and there is at least one. All of them can be
    /// worked on at the same time, except that an agent with a name does one thing after the other.
    /// A call is in here every time until its result is known.
    Wait(Vec<Call>),
    /// The script is through, and this is what it has printed.
    End(String),
}

/// One call of `agent`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub place: Place,
    pub position: Option<Position>,
    pub phase: Option<String>,
    pub job: Job,
}

/// What a script wants from an agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub prompt: String,
    pub duty: String,
    /// The JSON Schema of the result.
    pub schema: Map<String, Value>,
    /// Calls with the same name are for the same agent. They have the same duty and entry.
    pub name: Option<String>,
    /// Which entry of the team is to do it, in the words that stand there.
    pub entry: Option<String>,
}

/// How a call went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// What was asked, to notice when the script asks for something else at the same place.
    pub job: Job,
    /// The result, or why there is none.
    pub result: Result<Value, String>,
}

/// Which call of a script it is. This stays the same however often the script runs, and whichever
/// results are there first: `3` is the third call, and `3.2.1` the first one for its second item.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Place(pub String);

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where something is in the text of a script. Both numbers begin with 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// How much a script may do before it is stopped.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Limits {
    /// Rounds of loops and calls of functions.
    pub steps: u64,
    /// Calls of `agent`.
    pub agents: usize,
    /// How long it may keep a processor busy. Only a program of its own is held to that.
    pub seconds: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            steps: 1_000_000,
            agents: 1_000,
            seconds: 10,
        }
    }
}

/// Why a script cannot go on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{fault}")]
pub struct Error {
    pub position: Option<Position>,
    pub fault: Fault,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Fault {
    /// The script is wrong. The interpreter says how, in English.
    #[error("{0}")]
    Script(String),
    /// The script had nothing to go on with when the call at this place failed.
    #[error("the agent has failed: {why}")]
    Failed { place: Place, why: String },
    /// The script depends on something that is not the same every time, such as which item of
    /// `parallel` is through first.
    #[error("this call asked for something else when its result was given")]
    Changed,
    #[error("\"{0}\" has another duty or entry in an earlier call")]
    TwoWithOneName(String),
    #[error("the script asks for more than {0} agents")]
    TooManyAgents(usize),
    #[error("the script has taken more than {0} steps")]
    TooManySteps(u64),
    #[error("the script has taken more than {0} seconds")]
    TooLong(u64),
    /// The program that ran the script has ended or answered nonsense. Mostly the script has used
    /// up its memory or its stack. The system says how it ended, in English.
    #[error("the program that runs the script has failed: {0}")]
    Broken(String),
}
