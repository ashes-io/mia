//! An agent's own interface. The agent belongs to the service, and a window shows its terminal.

use mock_api::Answer;

use crate::{desktop::*, tools::Tools, work::Work};

#[test]
fn an_agent_hears_what_is_typed_in_its_terminal_whichever_window_shows_it() {
    let desktop = Desktop::new();
    let work = Work::on(&desktop).on_a_terminal(&desktop);
    let hears = |text: &str| {
        let requests = work.mock.agent.requests();
        requests.iter().any(|request| request.mentions(text))
    };
    let types = |text: &str| {
        let window = desktop.sees_window();
        desktop.bring_to_front(&window);
        // A terminal that has the keyboard leaves these keys to mia.
        desktop.keys(&["ctrl+shift+k"]);
        desktop.types("Speed up the parser");
        desktop.keys(&["Return"]);
        let mut tools = Tools::on(&desktop, &["mcp"]);
        desktop.wait_until("the terminal to have the keyboard", |_| {
            let outline = tools.outline();
            let mut lines = outline.lines().map(str::trim_start);
            lines.any(|it| it.starts_with("- terminal") && it.contains(" focused"))
        });
        desktop.types(text);
        desktop.keys(&["Return"]);
    };

    let _mia = desktop.start(&["--debug"]);
    work.begins();
    types("Do the tests pass");
    desktop.close(&desktop.sees_window());
    let _mia = desktop.start(&["--debug"]);
    types("How fast is it now");

    // What is typed while the agent works, it hears when it is done.
    work.mock.agent.always(Answer::new().text("They pass."));
    work.finish();
    for question in ["Do the tests pass", "How fast is it now"] {
        desktop.wait_until(question, |_| hears(question));
    }
}
