//! What a bot's face tells, and when it moves.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    AppContext as _, Context, IntoElement, Render, Role, TestAppContext, Window, WindowHandle,
    component::Root,
    px,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::{Dialog, Face, Outcome, SessionState};
use mia_ui::{BotFace, Eyes, Language, choose_language};

struct Portrait {
    eyes: Rc<Cell<Eyes>>,
    drawn: Rc<Cell<usize>>,
}

impl Render for Portrait {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        BotFace::new("face", Face::for_new_bot(&[]), self.eyes.get(), px(38.))
    }
}

struct Sitting {
    window: WindowHandle<Root>,
    eyes: Rc<Cell<Eyes>>,
    drawn: Rc<Cell<usize>>,
}

impl Sitting {
    fn new(eyes: Eyes, cx: &mut TestAppContext) -> Self {
        cx.update(mia_ui::init);
        let eyes = Rc::new(Cell::new(eyes));
        let drawn = Rc::default();
        let portrait = Portrait {
            eyes: eyes.clone(),
            drawn: Rc::clone(&drawn),
        };
        let window = cx.add_window(|window, cx| {
            let portrait = cx.new(|_| portrait);
            Root::new(portrait, window, cx)
        });
        let sitting = Self {
            window,
            eyes,
            drawn,
        };
        sitting.draw(cx);
        sitting
    }

    fn draw(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.render_frame(cx))
            .expect("the window is open");
        cx.run_until_parked();
    }

    /// Whether the face moves by itself within the given time.
    fn moves_within(&self, seconds: u64, cx: &mut TestAppContext) -> bool {
        let before = self.drawn.get();
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
        self.drawn.get() > before
    }
}

#[test]
fn eyes_show_what_the_session_declared() {
    let failed = Outcome::Failed {
        reason: "429".into(),
    };
    for (state, eyes) in [
        (SessionState::Unknown, Eyes::Unknown),
        (SessionState::Working, Eyes::Working),
        (SessionState::Asking(Dialog::Approval), Eyes::NeedsYou),
        (SessionState::Asking(Dialog::Question), Eyes::NeedsYou),
        (SessionState::Idle(Some(failed)), Eyes::Failed),
        (SessionState::Idle(Some(Outcome::Completed)), Eyes::Idle),
        (SessionState::Idle(None), Eyes::Idle),
        (SessionState::Stopped { interrupted: true }, Eyes::Idle),
    ] {
        assert_eq!(Eyes::from(&state), eyes, "{state:?}");
    }
}

#[gpui_kit::test]
async fn a_face_says_its_state_in_words(cx: &mut TestAppContext) {
    let sitting = Sitting::new(Eyes::NeedsYou, cx);
    for (language, words) in [
        (Language::English, "Needs you"),
        (Language::Chinese, "等你决定"),
    ] {
        cx.update(|cx| choose_language(Some(language), cx));
        cx.update_window(sitting.window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find_by_label(words).role(), Some(Role::Image));
        })
        .expect("the window is open");
    }
}

#[gpui_kit::test]
async fn only_a_working_bot_blinks(cx: &mut TestAppContext) {
    for eyes in Eyes::ALL {
        let sitting = Sitting::new(eyes, cx);
        assert_eq!(
            sitting.moves_within(10, cx),
            eyes == Eyes::Working,
            "{eyes:?}"
        );
    }
}

#[gpui_kit::test]
async fn a_bot_glances_up_once_when_it_comes_to_need_the_user(cx: &mut TestAppContext) {
    let sitting = Sitting::new(Eyes::Idle, cx);
    sitting.eyes.set(Eyes::NeedsYou);
    sitting.draw(cx);
    assert!(sitting.moves_within(1, cx));
    assert!(!sitting.moves_within(30, cx));
}

#[gpui_kit::test]
async fn nothing_moves_when_reduced_motion_is_set(cx: &mut TestAppContext) {
    let sitting = Sitting::new(Eyes::Working, cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    sitting.draw(cx);
    assert!(!sitting.moves_within(30, cx));

    sitting.eyes.set(Eyes::NeedsYou);
    sitting.draw(cx);
    assert!(!sitting.moves_within(30, cx));
}
