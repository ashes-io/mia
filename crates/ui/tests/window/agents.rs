//! What the window finds out about the agents.

use std::rc::Rc;

use gpui_kit::{AppContext as _, TestAppContext};
use mia_domain::{AgentId, AgentSettings, Obstacle, Version};
use mia_ui::Agents;

use crate::sample::Backstage;

#[gpui_kit::test]
fn an_agent_is_looked_for_once_until_the_user_wants_it_again(cx: &mut TestAppContext) {
    let backstage = Backstage::default();
    let agents = cx.new(|_| Agents::new(Rc::new(backstage.clone()), AgentSettings::default()));
    let claude = AgentId("claude".into());
    let installation = |cx: &mut TestAppContext| {
        agents.update(cx, |agents, cx| agents.installation(&claude, cx).cloned())
    };
    assert_eq!(installation(cx), None, "nobody has asked before");
    cx.run_until_parked();
    let there = installation(cx).unwrap().unwrap();
    assert_eq!(there.version, Some(Version(2, 1, 357)));

    let gone = Obstacle::NotInstalled("claude".into());
    backstage.agents.borrow_mut()[0].found = Err(gone.clone());
    cx.run_until_parked();
    assert_eq!(installation(cx), Some(Ok(there)));

    backstage.agents.borrow_mut()[0].profile.name = "Claude".into();
    agents.update(cx, Agents::look_again);
    let name = agents.read_with(cx, |agents, _| {
        agents.profile(&claude).unwrap().name.clone()
    });
    assert_eq!(name, "Claude");
    assert_eq!(installation(cx), None);
    cx.run_until_parked();
    assert_eq!(installation(cx), Some(Err(gone)));
}

#[gpui_kit::test]
fn the_models_of_an_agent_are_known_after_the_first_question(cx: &mut TestAppContext) {
    let agents = cx.new(|_| Agents::new(Rc::new(Backstage::default()), AgentSettings::default()));
    let names = |cx: &mut TestAppContext| {
        agents.update(cx, |agents, cx| {
            let models = agents.models(&AgentId("claude".into()), cx)?;
            let models = models.as_ref().expect("the agent offers models");
            Some(models.iter().map(|it| it.name.clone()).collect::<Vec<_>>())
        })
    };
    assert_eq!(names(cx), None);
    cx.run_until_parked();
    assert_eq!(names(cx).unwrap(), ["Opus", "Sonnet", "Haiku"]);
}
