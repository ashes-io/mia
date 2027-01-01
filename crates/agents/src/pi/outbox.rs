use std::{collections::VecDeque, sync::Weak};

use mia_domain::{AgentCommand, InputId, Picture};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{Author, Input, program::Program};

/// What mia sends Pi, in an order that holds.
///
/// Pi works on commands side by side, so a later one can overtake one that takes longer: an
/// interrupt the prompt it is to drop, or a prompt the change of model that is to count for it.
/// So each command waits until Pi has answered the one before. Only an interrupt does not wait,
/// and is repeated once Pi has answered what it may have overtaken.
pub struct Outbox {
    /// Not held on to, because dropping it is what ends Pi.
    program: Weak<Program>,
    waiting: VecDeque<Command>,
    /// Sent, under the ids that Pi's answers repeat.
    unanswered: Vec<(String, Command)>,
    /// Given to Pi, which has not begun to read it.
    unread: Vec<Input>,
    /// Pi has not answered an interrupt yet.
    is_stopping: bool,
    /// Learns what the shell is to run now. Pi says nothing before that prints something.
    runs: Box<dyn Fn(&Input) + Send>,
}

enum Command {
    Read(Input),
    Order(Value),
    Stop,
}

impl Outbox {
    pub fn new(program: Weak<Program>, runs: impl Fn(&Input) + Send + 'static) -> Self {
        Self {
            runs: Box::new(runs),
            program,
            waiting: VecDeque::new(),
            unanswered: Vec::new(),
            unread: Vec::new(),
            is_stopping: false,
        }
    }

    pub fn give(&mut self, input: Input) {
        self.waiting.push_back(Command::Read(input));
        self.go_on();
    }

    /// Has mia's extension do something.
    pub fn order(&mut self, order: Value) {
        self.waiting.push_back(Command::Order(order));
        self.go_on();
    }

    /// Stops the turn, and drops whatever Pi has not begun to read.
    pub fn stop(&mut self) {
        self.waiting
            .retain(|command| matches!(command, Command::Order(_)));
        self.is_stopping = true;
        self.write_stop();
    }

    pub fn is_stopping(&self) -> bool {
        self.is_stopping
    }

    /// Ends what the shell runs for the user. False if there is nothing like that.
    pub fn end_command(&self) -> bool {
        let is_run = |command: &Command| matches!(command, Command::Read(it) if it.for_shell);
        let runs = self.unanswered.iter().any(|(_, command)| is_run(command));
        if runs {
            self.send(&json!({"type": "abort_bash"}));
        }
        runs
    }

    /// Pi has answered a command. If that was something to read, and no interrupt has dropped it,
    /// this returns what it was.
    pub fn answered(&mut self, id: &str) -> Option<Input> {
        let index = self.unanswered.iter().position(|(sent, _)| sent == id)?;
        let (_, command) = self.unanswered.remove(index);
        let input = match command {
            // This was no turn that could have gone on after the interrupt.
            Command::Read(input) if input.for_shell || to_compact(&input.text).is_some() => {
                Some(input)
            }
            Command::Read(_) if self.is_stopping => {
                self.write_stop();
                None
            }
            Command::Read(input) => Some(input),
            Command::Order(_) | Command::Stop => None,
        };
        self.go_on();
        input
    }

    /// Pi begins to read this or, without an id, what the user said first.
    pub fn begun(&mut self, id: Option<InputId>) -> Option<InputId> {
        let index = self.unread.iter().position(|input| match id {
            Some(id) => input.id == id,
            None => input.author == Author::User,
        })?;
        Some(self.unread.remove(index).id)
    }

    fn go_on(&mut self) {
        if !self.unanswered.is_empty() {
            return;
        }
        self.is_stopping = false;
        if let Some(command) = self.waiting.pop_front() {
            self.write(command);
        }
    }

    fn write_stop(&mut self) {
        self.unread.clear();
        // Otherwise what is queued stays, and is read with the next prompt.
        self.send(&json!({"type": "clear_queue"}));
        self.write(Command::Stop);
    }

    fn write(&mut self, command: Command) {
        let mut message = match &command {
            Command::Read(input) => {
                self.unread.push(input.clone());
                match input.author {
                    _ if input.for_shell => {
                        (self.runs)(input);
                        // The second mark keeps it from the model.
                        let hidden = input.text.strip_prefix('!');
                        json!({
                            "type": "bash",
                            "command": hidden.unwrap_or(&input.text),
                            "excludeFromContext": hidden.is_some(),
                        })
                    }
                    // During a turn it is read before the model is asked again.
                    Author::User if let Some(what) = to_compact(&input.text) => {
                        json!({"type": "compact", "customInstructions": what})
                    }
                    Author::User => {
                        let (text, pictures) = input.clone().read();
                        json!({
                            "type": "prompt",
                            "message": text,
                            "images": pictures.iter().map(picture).collect::<Vec<_>>(),
                            "streamingBehavior": "steer",
                        })
                    }
                    Author::Other => {
                        order(&json!({"type": "mail", "id": input.id, "text": input.text}))
                    }
                }
            }
            Command::Order(it) => order(it),
            Command::Stop => json!({"type": "abort"}),
        };
        let id = match &command {
            Command::Read(input) => input.id.to_string(),
            Command::Order(_) | Command::Stop => Uuid::new_v4().to_string(),
        };
        message["id"] = json!(id);
        self.send(&message);
        self.unanswered.push((id, command));
    }

    fn send(&self, message: &Value) {
        if let Some(program) = self.program.upgrade() {
            program.send(message);
        }
    }
}

/// What the user wants to have kept, if they have asked Pi to compact the conversation. Only its
/// own interface knows that command. Without a wish this is empty.
pub fn to_compact(text: &str) -> Option<&str> {
    let (name, what) = AgentCommand::read(text)?;
    (name == "compact").then_some(what.trim())
}

fn picture(picture: &Picture) -> Value {
    json!({
        "type": "image",
        "data": picture.to_base64(),
        "mimeType": picture.kind().media_type(),
    })
}

/// The command that passes an order on to mia's extension.
pub fn order(order: &Value) -> Value {
    json!({"type": "prompt", "message": format!("/mia {order}")})
}

#[cfg(test)]
mod tests {
    use std::{process::Command, sync::Arc};

    use super::*;
    use crate::{
        Leash,
        program::{Output, Said},
    };

    /// An outbox to a program that repeats what it is told.
    fn outbox() -> (Outbox, Arc<Program>, Output) {
        let (program, output) = Program::start(Command::new("cat"), &Leash::default()).unwrap();
        let program = Arc::new(program);
        let outbox = Outbox::new(Arc::downgrade(&program), |_| {});
        (outbox, program, output)
    }

    /// The type of the next command and its id.
    fn next(output: &Output) -> (String, String) {
        let Said::Line(line) = output.next() else {
            panic!("it ended");
        };
        let line: Value = serde_json::from_str(&line).unwrap();
        let text = |field: &str| line[field].as_str().unwrap_or_default().to_owned();
        (text("type"), text("id"))
    }

    fn input(number: u128, author: Author) -> Input {
        Input::new(Uuid::from_u128(number).into(), "Hello".into(), author)
    }

    #[test]
    fn a_command_waits_until_the_one_before_is_answered() {
        let (mut outbox, _program, output) = outbox();
        let [first, second] = [1, 2].map(|number| input(number, Author::User));
        outbox.give(first.clone());
        outbox.give(second);
        let (_, id) = next(&output);
        // Had the second been sent already, there would now be two things to begin with.
        assert_eq!(outbox.begun(None), Some(first.id));
        assert_eq!(outbox.begun(None), None);
        assert_eq!(outbox.answered(&id), Some(first));
        assert_eq!(next(&output).0, "prompt");
        assert!(outbox.begun(None).is_some());
    }

    #[test]
    fn mail_and_the_words_of_the_user_are_told_apart() {
        let (mut outbox, _program, output) = outbox();
        let (mail, words) = (input(1, Author::Other), input(2, Author::User));
        for input in [&mail, &words] {
            outbox.give(input.clone());
            outbox.answered(&next(&output).1);
        }
        assert_eq!(outbox.begun(None), Some(words.id));
        assert_eq!(outbox.begun(Some(mail.id)), Some(mail.id));
    }

    #[test]
    fn an_interrupt_is_repeated_for_what_it_may_have_overtaken() {
        let (mut outbox, _program, output) = outbox();
        outbox.give(input(1, Author::User));
        outbox.order(json!({"type": "permission"}));
        outbox.give(input(2, Author::User));
        let (_, prompt) = next(&output);
        outbox.stop();
        assert_eq!(next(&output).0, "clear_queue");
        let (kind, first) = next(&output);
        assert_eq!(kind, "abort");
        let later = input(3, Author::User);
        outbox.give(later.clone());

        // The prompt was dropped, and Pi took it in all the same.
        assert_eq!(outbox.answered(&prompt), None);
        assert_eq!(next(&output).0, "clear_queue");
        let (_, second) = next(&output);
        outbox.answered(&first);
        assert!(outbox.is_stopping());
        outbox.answered(&second);
        assert!(!outbox.is_stopping());

        // What is left is the change of settings, and what came after the interrupt.
        let (_, order) = next(&output);
        assert_eq!(outbox.begun(None), None);
        outbox.answered(&order);
        let (_, prompt) = next(&output);
        assert_eq!(outbox.answered(&prompt), Some(later));
    }
}
