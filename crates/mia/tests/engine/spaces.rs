//! One bot in several projects.

use mia_domain::*;
use mock_api::Answer;
use serde_json::json;

use crate::bench::*;

#[test]
fn a_bot_works_in_two_projects_at_once_and_each_agent_knows_only_its_own() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let names = ["decoder", "encoder"];
    let spaces = names.map(|name| {
        let (project, _) = bench.project(name);
        bench.does(BotCommand::Join { bot, project });
        Space::in_project(bot, project)
    });
    let place = |name: &str| format!("one project of the user: {name}, in the folder");
    for name in names {
        let note = json!({
            "command": format!("echo 'The {name} is written by hand.' > MEMORY.md"),
            "description": "Note it down",
        });
        let model = &bench.mock.agent;
        // Neither gets on before both have begun.
        let begins = Answer::new().text("I see.").hold("both have begun");
        model.push_for(place(name), begins.call("Bash", note));
        model.push_for(place(name), Answer::new().text("It is noted."));
    }
    let word = |name: &str| format!("This is how the {name} works");
    for (space, name) in spaces.into_iter().zip(names) {
        bench.tell_in(space, &word(name));
    }
    bench.mock.agent.wait_for(2);
    let is_in = |it: &Workbench, space, state: &SessionState| {
        it.home(space).is_some_and(|home| home.state == *state)
    };
    let working = SessionState::Working;
    bench.sees(|it| spaces.iter().all(|space| is_in(it, *space, &working)));
    bench.mock.release("both have begun");

    let at_rest = SessionState::Idle(Some(Outcome::Completed));
    for (space, name) in spaces.into_iter().zip(names) {
        bench.sees(|it| is_in(it, space, &at_rest));
        let folder = bench.engine.space_folder(space).wait().unwrap();
        let note = folder.read(&BotFile::Memory).unwrap();
        assert_eq!(note, Some(format!("The {name} is written by hand.\n")));
    }
    let requests = bench.mock.agent.requests();
    for (name, other) in [(names[0], names[1]), (names[1], names[0])] {
        let own: Vec<_> = requests
            .iter()
            .filter(|it| it.mentions(&place(name)))
            .collect();
        assert_eq!(own.len(), 2);
        let is_told = |words: &str| own.iter().any(|request| request.mentions(words));
        assert!(is_told(&word(name)));
        assert!(
            !is_told(&word(other)) && !is_told(&place(other)),
            "{own:#?}"
        );
    }
}
