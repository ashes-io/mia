//! The line below a session, which tells and changes how its agent works.

use gpui_kit::{Role, TestAppContext};
use mia_domain::*;

use crate::{
    conversation::{SESSION, idle, looking_at, looking_into},
    sample::{Backstage, Talk, id},
    user::User,
};

const MODEL: &str = "Model: Claude Code  ·  Opus  ·  high";

impl User<'_> {
    /// Opens the list that shows `current`, and picks something else from it.
    fn pick(&mut self, current: &str, other: &str) {
        let list = self.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            let lists = window.find_all_by_role(Role::ComboBox);
            let list = lists.iter().find(|it| it.value() == Some(current));
            let list = list.unwrap_or_else(|| panic!("nothing shows {current}"));
            list.bounds().center()
        });
        self.click_at(gpui_kit::MouseButton::Left, list);
        self.click(other);
    }
}

fn change(model: Option<&str>, options: &[(&str, &str)], permission: PermissionMode) -> Command {
    let options = options.iter().map(|(option, value)| {
        let value = OptionValue::Text((*value).into());
        ((*option).to_owned(), value)
    });
    SessionCommand::Change {
        session: id(SESSION),
        selection: Selection {
            model: model.map(str::to_owned),
            options: options.collect(),
        },
        permission,
    }
    .into()
}

fn filled(used: u64) -> Live {
    Live {
        context: Some(Context {
            model: "claude-opus-5-6".into(),
            used,
            window: Some(200_000),
        }),
        ..Live::default()
    }
}

#[gpui_kit::test]
async fn another_model_is_sent_once_the_user_has_chosen(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.click(MODEL);
    user.pick("Opus", "Haiku");
    assert_eq!(user.asked(), []);
    user.click(MODEL);
    assert_eq!(
        user.asked(),
        [change(Some("haiku"), &[], PermissionMode::Ask)]
    );
    // Nothing is sent for just looking.
    user.click(MODEL);
    user.click(MODEL);
    assert_eq!(user.asked().len(), 1);
}

#[gpui_kit::test]
async fn a_switch_is_shown_by_its_name_while_it_is_on(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    for (is_on, shown) in [
        (true, format!("{MODEL}  ·  Fast mode")),
        (false, MODEL.into()),
    ] {
        user.turn(|session| {
            let options = &mut session.agent.selection.options;
            options.insert("fast".into(), OptionValue::Switch(is_on));
        });
        assert!(user.sees(&shown), "{shown}");
    }
}

#[gpui_kit::test]
async fn an_agent_that_does_not_name_its_models_can_be_asked_again(cx: &mut TestAppContext) {
    let backstage = Backstage::default();
    let missing = Refused::Agent(Obstacle::NotInstalled("claude".into()));
    let models = std::mem::replace(&mut backstage.agents.borrow_mut()[0].models, Err(missing));
    let mut user = looking_into(backstage, idle(), cx).await;
    // What is not known by its name is shown as it was chosen.
    user.click("Model: Claude Code  ·  opus  ·  high");
    assert!(user.sees("The agent did not say which models it has: claude is not installed"));
    user.backstage.agents.borrow_mut()[0].models = models;
    user.click("Try again");
    assert!(user.sees("Model"));
    assert!(user.sees(MODEL));
}

#[gpui_kit::test]
async fn the_agent_gets_only_a_permission_it_knows(cx: &mut TestAppContext) {
    let backstage = Backstage::default();
    let known = vec![PermissionMode::Ask, PermissionMode::FullAccess];
    if let Some(terminal) = &mut backstage.agents.borrow_mut()[0].profile.terminal {
        terminal.permissions = known;
    }
    let mut user = looking_into(backstage, idle(), cx).await;
    user.turn(|session| session.mode = Mode::Terminal);
    user.click("Permission: Asks first");
    assert!(!user.sees("Edits files freely"));
    user.click("Full access");
    let free = change(
        Some("opus"),
        &[("effort", "high")],
        PermissionMode::FullAccess,
    );
    assert_eq!(user.asked(), [free]);
}

#[gpui_kit::test]
async fn a_full_context_is_told_in_words(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.tell(Vec::new(), filled(46_000));
    let name = "Context 23% full  ·  46k tokens / 200k tokens  ·  claude-opus-5-6";
    assert!(user.sees(name));
    let slim = user.find(name).bounds().size.width;
    user.tell(Vec::new(), filled(170_000));
    let name = "Context 85% full  ·  170k tokens / 200k tokens  ·  claude-opus-5-6";
    assert!(user.find(name).bounds().size.width > slim);
}

#[gpui_kit::test]
async fn the_model_that_the_agent_has_chosen_is_shown(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.turn(|session| session.agent.selection = Selection::default());
    assert!(user.sees("Model: Claude Code"));
    user.tell(Vec::new(), filled(46_000));
    assert!(user.sees("Model: Claude Code  ·  claude-opus-5-6"));
}
