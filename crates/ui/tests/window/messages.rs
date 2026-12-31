//! What bots and workers say to each other, and what the user has to do with it.

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, CELIA, ENDLESS, IRIS, LOST, RELEASE, ago, exchanges, id, judged},
    user::User,
};

pub async fn at_the_page(cx: &mut TestAppContext) -> User<'_> {
    let mut user = User::of(exchanges(Language::EN), cx).await;
    user.resize(1400., 2000.);
    user.click("Messages");
    user
}

/// Opens the conversation whose row begins like this.
fn open(user: &mut User, begin: &str) {
    let row = rows(user).into_iter().find(|row| row.starts_with(begin));
    user.click(&row.expect("it is in the list"));
}

fn rows(user: &mut User) -> Vec<String> {
    user.see(|window| {
        let rows = window
            .within("conversations")
            .find_all_by_role(Role::Button);
        rows.iter()
            .filter_map(|row| row.label().map(str::to_owned))
            .collect()
    })
}

fn say(chain: u128, to: u128, text: &str) -> Command {
    let say = ChainCommand::Say {
        chain: id(chain),
        to: Party::Bot(sample::space(to)),
        words: text.into(),
    };
    say.into()
}

/// The message of this conversation that has come so far.
fn that_is(delivery: Delivery, chain: u128) -> MessageId {
    let workbench = exchanges(Language::EN);
    let mut messages = workbench.messages.iter();
    let found = messages.find(|it| it.chain == id(chain) && it.delivery == delivery);
    found.expect("there is one").id
}

#[gpui_kit::test]
async fn conversations_are_listed_with_what_keeps_them(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    assert_eq!(
        rows(&mut user),
        [
            "Get 0.9 ready to go out. The decoder fix has to be in it., \
             Iris  ·  Celia  ·  Docs  ·  1 not read yet, 5 min",
            "Agree on one name for the errors, Rowan  ·  Celia  ·  Waits for you, 25 min",
            "Are the API docs right?, Docs  ·  Celia  ·  Perhaps not received, 1 h",
            "Tidy up the old parser, Celia  ·  Stopped, 3 h",
            "Pull request 214 has a review that asks for changes. Read it and hand it to whoever \
             wrote the code., Rowan  ·  Celia  ·  Waits for an answer, 4 h",
        ]
    );
}

#[gpui_kit::test]
async fn a_conversation_tells_who_said_what_to_whom(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    for said in [
        "You to Iris: Get 0.9 ready to go out. The decoder fix has to be in it.",
        "Iris to Celia, asks",
        "Celia to Iris, replies",
        "Celia to Fix the stream decoder, hands out a job",
        "Fix the stream decoder to Celia, reports: done",
        "You to Iris: Please leave the pull requests of the bots out of the changelog.",
        "Iris to Docs, mentions",
        "Docs has not read it yet",
    ] {
        assert!(user.sees(said), "{said}");
    }
}

#[gpui_kit::test]
async fn the_user_says_something_to_whoever_still_listens(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    // The worker has reported and is gone.
    let listeners = user.see(|window| {
        let tabs = window.within("receivers").find_all_by_role(Role::Tab);
        tabs.iter()
            .filter_map(|tab| tab.label().map(str::to_owned))
            .collect::<Vec<_>>()
    });
    assert_eq!(listeners, ["Iris", "Celia", "Docs"]);

    let send = |user: &mut User| user.find("Send").disabled() != Some(true);
    assert!(!send(&mut user), "there is nothing to send");
    user.click("Tell Iris something…");
    user.type_in("Wait until Thursday");
    assert!(send(&mut user));
    user.press("enter");
    user.click_in("receivers", "Celia");
    user.click("Tell Celia something…");
    user.type_in("Thank you");
    user.press("enter");
    let expected = [
        say(RELEASE, IRIS, "Wait until Thursday"),
        say(RELEASE, CELIA, "Thank you"),
    ];
    assert_eq!(user.asked(), expected);
}

#[gpui_kit::test]
async fn a_bot_goes_by_its_name_whatever_its_session_is_about(cx: &mut TestAppContext) {
    let mut workbench = exchanges(Language::EN);
    let iris = sample::space(IRIS);
    let mut sessions = workbench.sessions.iter_mut();
    let home = sessions.find(|it| it.role == mia_domain::Role::Home(iris));
    let home = home.expect("Iris has a Home");
    home.title = "Ship the release".into();
    let line = Party::Session(home.id);
    let in_it = |party| {
        if party == Party::Bot(iris) {
            line
        } else {
            party
        }
    };
    let messages = workbench.messages.iter().cloned().map(|it| Message {
        from: in_it(it.from),
        to: in_it(it.to),
        ..it
    });
    workbench.messages = messages.collect::<Vec<_>>().into();
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 2000.);
    user.click("Messages");
    assert!(user.sees("Iris to Celia, asks"));
    assert!(user.sees("Tell Iris something…"));
}

#[gpui_kit::test]
async fn words_that_are_not_sent_wait_in_their_conversation(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    user.click("Tell Iris something…");
    user.type_in("Wait until ");
    open(&mut user, "Tidy up");
    assert!(user.sees("Tell Celia something…"));
    user.open("Overview");
    user.click("Messages");
    open(&mut user, "Get 0.9");
    user.click("Tell Iris something…");
    user.press("end");
    user.type_in("Thursday");
    user.press("enter");
    assert_eq!(user.asked(), [say(RELEASE, IRIS, "Wait until Thursday")]);
}

#[gpui_kit::test]
async fn a_message_that_nobody_has_read_can_be_taken_back(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    user.click("Take it back");
    let message = that_is(Delivery::Waiting, RELEASE);
    let expected = MessageCommand::TakeBack(vec![message]);
    assert_eq!(user.asked(), [expected.into()]);
}

#[gpui_kit::test]
async fn the_user_decides_about_a_message_that_may_be_lost(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    open(&mut user, "Are the API docs right?");
    assert!(user.sees("Nobody knows whether Celia got it"));
    user.click_in("talk", "Send again");
    let message = that_is(Delivery::Unconfirmed, LOST);
    let expected = MessageCommand::SendAgain(vec![message]);
    assert_eq!(user.asked(), [expected.into()]);
}

#[gpui_kit::test]
async fn a_limit_is_lifted_where_it_stopped_the_conversation(cx: &mut TestAppContext) {
    let mut user = User::of(exchanges(Language::EN), cx).await;
    user.resize(1400., 2000.);
    // What needs the user leads there.
    user.click("Rowan  ·  Celia");
    user.click_in("talk", "Continue");
    assert_eq!(user.asked(), [ChainCommand::Continue(id(ENDLESS)).into()]);
}

#[gpui_kit::test]
async fn a_name_after_at_in_words_to_a_bot_opens_whoever_is_meant(cx: &mut TestAppContext) {
    let mut workbench = exchanges(Language::EN);
    let chain = workbench
        .chains
        .edit(|chain| chain.id == id(RELEASE))
        .unwrap();
    chain.user_spoke(Word {
        to: Party::Bot(sample::space(IRIS)),
        words: "@Rowan".into(),
        at: ago(0),
    });
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 2000.);
    user.click("Messages");
    let bubble = user.see(|window| window.find("links").bounds().center());
    user.click_at(gpui_kit::MouseButton::Left, bubble);
    assert!(user.names(Role::Group).contains(&"Rowan (Reviewer)".into()));
}

#[gpui_kit::test]
async fn a_conversation_is_stopped_once_the_user_knows_what_that_means(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    user.click("Stop all of it…");
    assert!(user.asked().is_empty());
    user.click("Stop it");
    assert_eq!(user.asked(), [ChainCommand::Stop(id(RELEASE)).into()]);

    open(&mut user, "Tidy up");
    assert!(user.sees("You have stopped this. It goes on when you say something."));
    assert!(user.sees("Taken back"));
    assert!(!user.names(Role::Button).contains(&"Stop all of it…".into()));
}

#[gpui_kit::test]
async fn there_is_nothing_to_stop_in_a_conversation_that_is_over(cx: &mut TestAppContext) {
    let mut over = exchanges(Language::EN);
    over.messages = Default::default();
    for session in &mut over.sessions {
        session.cause = None;
    }
    let chain = over.chains.edit(|it| it.id == id(RELEASE)).unwrap();
    assert!(!chain.words.is_empty() && !chain.is_stopped());
    let mut user = User::of(over, cx).await;
    user.resize(1400., 2000.);
    user.click("Messages");
    assert!(user.sees("You to Iris: Get 0.9 ready to go out. The decoder fix has to be in it."));
    assert!(!user.names(Role::Button).contains(&"Stop all of it…".into()));
}

#[gpui_kit::test]
async fn a_new_message_appears_below_the_others(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    let mut later = exchanges(Language::EN);
    let last = later.messages.last().unwrap().id;
    let last = later.messages.edit(|it| it.id == last).unwrap();
    last.delivery = Delivery::Delivered;
    let question = Message {
        id: MessageId(999),
        kind: Kind::Question,
        from: Party::Bot(sample::space(sample::DOCS)),
        to: Party::Bot(sample::space(IRIS)),
        text: "In the morning?".into(),
        sent_at: ago(0),
        ..last.clone()
    };
    later.messages.push(question);
    user.show(Ok(later));
    assert!(user.sees("Docs to Iris, asks"));
    assert!(user.sees("Waits for an answer from Iris"));
    assert!(!user.sees("Docs has not read it yet"));
}

#[gpui_kit::test]
async fn a_narrow_window_shows_the_list_or_one_conversation(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    user.resize(800., 900.);
    assert!(!user.sees("Stop all of it…"));
    open(&mut user, "Tidy up");
    assert!(user.sees("You to Celia: Tidy up the old parser"));
    user.click("All conversations");
    assert_eq!(rows(&mut user).len(), 5);
}

#[gpui_kit::test]
async fn a_conversation_is_found_by_what_it_is_about(cx: &mut TestAppContext) {
    let mut user = User::of(exchanges(Language::EN), cx).await;
    user.press("ctrl-k");
    user.type_in("old parser");
    user.press("enter");
    assert!(user.sees("You to Celia: Tidy up the old parser"));
}

#[gpui_kit::test]
async fn the_search_finds_what_was_said_and_leads_there(cx: &mut TestAppContext) {
    let mut user = User::of(exchanges(Language::EN), cx).await;
    user.press("ctrl-k");
    user.type_in("ready to go out");
    let found = user.names(Role::ListBoxOption);
    assert!(
        found[0].starts_with("You, Get 0.9 ready to go out."),
        "{found:?}"
    );
    user.press("enter");
    assert!(user.names(Role::Heading).contains(&"Messages".into()));
    assert!(user.names(Role::Region).contains(&"Conversation".into()));
}

#[gpui_kit::test]
async fn work_that_others_judge_is_followed_until_it_is_joined(cx: &mut TestAppContext) {
    let mut user = User::of(judged(Language::EN), cx).await;
    user.resize(1400., 2000.);
    user.click("Messages");
    for words in [
        "Fix the stream decoder to Celia, hands in its work",
        "review to Celia, finds something wrong",
        "Celia to Fix the stream decoder, sent back to work",
        "review to Celia, finds the work good",
        "Fix the stream decoder to Celia, work joined",
    ] {
        assert!(user.sees(words), "{words}");
    }
}

#[gpui_kit::test]
async fn a_mention_in_a_message_between_bots_leads_to_a_worker_that_starts_later(
    cx: &mut TestAppContext,
) {
    let mut workbench = exchanges(Language::EN);
    workbench.messages.push(Message {
        id: MessageId(9_001),
        chain: id(RELEASE),
        hop: 3,
        from: Party::Bot(sample::space(IRIS)),
        to: Party::Bot(sample::space(CELIA)),
        kind: Kind::Note,
        text: "@Verifier please check the changelog.".into(),
        item: None,
        sent_at: ago(0),
        delivery: Delivery::Delivered,
    });
    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1400., 2000.);
    user.click("Messages");
    assert!(user.sees("@Verifier please check the changelog."));

    workbench.sessions.push(sample::session(
        998,
        sample::worker(CELIA, 12),
        "Verifier",
        SessionState::Working,
        0,
    ));
    user.show(Ok(workbench));

    let bounds = user.find("@Verifier please check the changelog.").bounds();
    let at_mention = gpui_kit::point(bounds.origin.x + gpui_kit::px(14.), bounds.center().y);
    user.click_at(gpui_kit::MouseButton::Left, at_mention);
    assert!(user.names(Role::Group).contains(&"Verifier".into()));
}

#[gpui_kit::test]
async fn messages_support_quoting_mention_completion_and_opening_parties(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;

    // Quoting a message populates the reply field.
    let first_quote = user.see(|window| window.find_all("quote")[0].bounds().center());
    user.point_at(first_quote);
    user.click_at(gpui_kit::MouseButton::Left, first_quote);
    let value = user
        .find("Tell Iris something…")
        .value()
        .unwrap_or_default()
        .to_owned();
    assert!(
        value.starts_with("> "),
        "expected quoted reply, got {value:?}"
    );

    // @-mention completion works inside Messages.
    user.type_in("@Ce");
    assert!(
        user.names(Role::ListBoxOption)
            .iter()
            .any(|it| it.contains("Celia"))
    );
    user.press("enter");
    let value = user
        .find("Tell Iris something…")
        .value()
        .unwrap_or_default()
        .to_owned();
    assert!(value.ends_with("@Celia "), "got {value:?}");
    assert!(user.asked().is_empty());

    // Clicking a party header opens that bot's Home session.
    let party_button = user.see(|window| {
        window.within("talk").find_all_by_label("Celia (Engineer)")[0]
            .bounds()
            .center()
    });
    user.click_at(gpui_kit::MouseButton::Left, party_button);
    assert!(user.names(Role::Group).contains(&"Celia (Engineer)".into()));
}
