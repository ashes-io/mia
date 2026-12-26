//! The controls as a user of a mouse, a keyboard or a screen reader meets them.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render,
    Role, Styled as _, TestAppContext, VisualTestContext, Window, WindowHandle,
    component::{Root, input::InputState},
    div, px,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    Answer, Choice, Decision, ModelSpec, OptionKind, OptionSpec, OptionValue, Portrait, Selection,
};
use mia_ui::*;

#[allow(
    dead_code,
    unused_imports,
    reason = "each test program uses a part of this"
)]
mod sample;

/// What the controls reported, in order.
type Reports = Rc<RefCell<Vec<String>>>;

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Page(Draw);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.0)(window, cx))
    }
}

/// Opens a window with one control, which gets a function to report to.
fn show<E: IntoElement>(
    cx: &mut TestAppContext,
    control: impl Fn(Rc<dyn Fn(String)>, &mut Window, &mut App) -> E + 'static,
) -> (WindowHandle<Root>, Reports) {
    cx.update(mia_ui::init);
    cx.update(|cx| choose_language(Some(Language::EN), cx));
    let reports = Reports::default();
    let report: Rc<dyn Fn(String)> = Rc::new({
        let reports = reports.clone();
        move |report| reports.borrow_mut().push(report)
    });
    let page = Page(Box::new(move |window, cx| {
        control(report.clone(), window, cx).into_any_element()
    }));
    let window = cx.add_window(|window, cx| {
        let page = cx.new(|_| page);
        Root::new(page, window, cx)
    });
    (window, reports)
}

fn act(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
    actions: impl FnOnce(&mut Window, &mut App),
) {
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        actions(window, cx);
    })
    .expect("the window is open");
    cx.run_until_parked();
}

/// Presses the control that goes by this name.
fn click(window: WindowHandle<Root>, cx: &mut TestAppContext, name: &str) {
    let mut place = None;
    act(window, cx, |window, _| {
        place = Some(window.find_by_label(name).bounds().center());
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_click(place.expect("it was found"), Modifiers::none());
}

fn celia() -> Option<Portrait> {
    Some(Portrait::for_new_bot(None, &[]))
}

#[gpui_kit::test]
async fn a_button_has_the_name_it_shows_and_works_with_mouse_and_keyboard(cx: &mut TestAppContext) {
    let (window, reports) = show(cx, |report, _, _| {
        button("merge", "Merge into main").on_click(move |_, _, _| report("merged".into()))
    });
    act(window, cx, |window, cx| {
        let button = window.find_by_label("Merge into main");
        assert_eq!(button.role(), Some(Role::Button));
        window.click("merge", cx);
        window.press("tab", cx);
        assert_eq!(window.find("merge").focused(), Some(true));
        window.press("enter", cx);
        window.press("space", cx);
    });
    assert_eq!(*reports.borrow(), ["merged"; 3]);
}

#[gpui_kit::test]
async fn an_icon_button_is_named_though_it_shows_no_text(cx: &mut TestAppContext) {
    let (window, _) = show(cx, |_, _, _| {
        icon_button("alerts", Icon::News, "Notifications")
    });
    act(window, cx, |window, _| {
        let button = window.find_by_label("Notifications");
        assert_eq!(button.role(), Some(Role::Button));
    });
}

#[gpui_kit::test]
async fn a_row_reads_out_all_it_shows_and_opens(cx: &mut TestAppContext) {
    let (window, reports) = show(cx, |report, _, _| {
        Row::new("review", "Review PR 214", move |_, _, _| {
            report("opened".into())
        })
        .detail("Reading src/stream.rs")
        .time("6 min")
        .selected(true)
    });
    act(window, cx, |window, cx| {
        let row = window.find("review");
        assert_eq!(
            row.label(),
            Some("Review PR 214, Reading src/stream.rs, 6 min")
        );
        assert_eq!(row.selected(), Some(true));
        assert_eq!(row.bounds().size.height, gpui_kit::px(44.));
        window.click("review", cx);
        window.press("tab", cx);
        window.press("enter", cx);
    });
    assert_eq!(*reports.borrow(), ["opened"; 2]);
}

#[gpui_kit::test]
async fn a_choice_reports_the_option_picked_by_mouse_or_arrow_keys(cx: &mut TestAppContext) {
    let (window, reports) = show(cx, |report, _, cx| {
        choice(
            "mode",
            ["Chat", "Terminal"],
            0,
            move |nth, _, _| report(nth.to_string()),
            cx,
        )
    });
    act(window, cx, |window, cx| {
        let tabs = window.find_all_by_role(Role::Tab);
        let names: Vec<_> = tabs.iter().map(|tab| tab.label().unwrap()).collect();
        assert_eq!(names, ["Chat", "Terminal"]);
        assert_eq!(tabs[0].selected(), Some(true));

        window.within("mode").click(1usize, cx);
        window.press("home", cx);
        window.press("space", cx);
        window.press("right", cx);
        window.press("enter", cx);
    });
    assert_eq!(*reports.borrow(), ["1", "0", "1"]);
}

fn answer(text: &str, detail: Option<&str>, recommended: bool) -> Answer {
    Answer {
        text: text.into(),
        detail: detail.map(Into::into),
        recommended,
    }
}

#[gpui_kit::test]
async fn a_choice_is_made_on_the_spot(cx: &mut TestAppContext) {
    let answers = vec![
        answer("Merge", None, true),
        answer("Not yet", Some("Keeps the branch"), false),
    ];
    let (window, reports) = show(cx, move |report, _, _| {
        DecisionCard::choice(
            "decision",
            "Merge into main now?",
            answers.clone(),
            move |nth, _, _| report(nth.to_string()),
        )
        .asker(celia(), "Celia", Some("The parser".into()))
    });
    act(window, cx, |window, _| {
        let card = window.find_all_by_label("Merge into main now?");
        assert!(card.iter().any(|it| it.role() == Some(Role::Group)));
        assert_eq!(window.find_by_label("Merge").role(), Some(Role::Button));
    });
    click(window, cx, "Not yet, Keeps the branch");
    act(window, cx, |window, cx| {
        window.press("tab", cx);
        window.press("enter", cx);
        window.press("tab", cx);
        window.press("enter", cx);
    });
    assert_eq!(*reports.borrow(), ["1", "0", "1"]);
}

#[gpui_kit::test]
async fn a_card_shows_who_asks_and_all_that_helps_to_decide(cx: &mut TestAppContext) {
    let (window, reports) = show(cx, |report, _, _| {
        let says = |what: &'static str| {
            let report = report.clone();
            move |_: &mut Window, _: &mut App| report(what.into())
        };
        let (open, publish, delete) = (says("open"), says("publish"), says("delete"));
        let answers = |text| vec![answer(text, None, false)];
        DecisionCard::choice(
            "decision",
            "Publish it now?",
            answers("Publish"),
            move |_, window, cx| publish(window, cx),
        )
        .asker(celia(), "Celia", Some("The parser".into()))
        .detail("Nothing is uploaded yet.")
        .command("npm publish --dry-run")
        .evidence(spoken("release/0.9"))
        .also(
            "Its branch is still there.",
            answers("Delete it"),
            move |_, window, cx| delete(window, cx),
        )
        .on_open(open)
    });
    act(window, cx, |window, _| {
        let from_top_to_bottom = [
            "Celia  ·  The parser",
            "Nothing is uploaded yet.",
            "npm publish --dry-run",
            "release/0.9",
            "Publish",
            "Its branch is still there.",
            "Delete it",
        ];
        let tops = from_top_to_bottom.map(|it| window.find_by_label(it).bounds().top());
        assert!(tops.is_sorted_by(|a, b| a < b), "{tops:?}");
        let question = window.find_all_by_label("Publish it now?");
        let between =
            |it: &ElementSnapshot| tops[0] < it.bounds().top() && it.bounds().top() < tops[1];
        assert!(question.iter().any(between));
    });
    for name in ["Celia  ·  The parser", "Publish", "Delete it"] {
        click(window, cx, name);
    }
    assert_eq!(*reports.borrow(), ["open", "publish", "delete"]);
}

#[gpui_kit::test]
async fn a_card_says_what_it_is_about_also_where_nothing_opens(cx: &mut TestAppContext) {
    type Head = fn(DecisionCard) -> DecisionCard;
    let heads: [(&str, Head); 3] = [
        ("Celia  ·  The parser", |card| {
            card.asker(celia(), "Celia", Some("The parser".into()))
        }),
        ("Clean up", |card| card.asker(None, "Clean up", None)),
        ("The parser", |card| card.about("The parser")),
    ];
    for (name, head) in heads {
        let (window, _) = show(cx, move |_, _, _| {
            head(DecisionCard::choice(
                "decision",
                "Go on?",
                Vec::new(),
                |_, _, _| {},
            ))
        });
        assert!(sees(window, cx, name), "{name}");
    }
}

/// Opens a window with questions, and reports each answer that is given.
fn ask(cx: &mut TestAppContext, decisions: Vec<Decision>) -> (WindowHandle<Root>, Reports) {
    let kept = Rc::new(RefCell::new(None));
    let host: Rc<dyn Host> = Rc::new(sample::Backstage::default());
    show(cx, move |report, window, cx| {
        let mut kept = kept.borrow_mut();
        let (reply, _) = kept.get_or_insert_with(|| {
            let reply = cx.new(|cx| Reply::new(decisions.clone(), &host, window, cx));
            let given = cx.subscribe(&reply, move |_, replied, _| {
                let Replied::Answers(answers) = replied else {
                    panic!("{replied:?}");
                };
                let texts = answers.iter().map(|answer| {
                    let texts: Vec<_> = answer.iter().map(|words| &*words.text).collect();
                    texts.join(" + ")
                });
                report(texts.collect::<Vec<_>>().join(" / "));
            });
            (reply, given)
        });
        DecisionCard::questions("decision", reply)
    })
}

#[gpui_kit::test]
async fn one_question_is_answered_with_one_press_or_in_the_users_own_words(
    cx: &mut TestAppContext,
) {
    let decision = Decision {
        question: "Merge into main now?".into(),
        answers: vec![answer("Merge", None, true), answer("Not yet", None, false)],
        several: false,
        changes_of: None,
    };
    let (window, reports) = ask(cx, vec![decision]);
    click(window, cx, "Not yet");
    click(window, cx, "In your own words");
    act(window, cx, |window, cx| window.press("enter", cx));
    act(window, cx, |window, cx| {
        window.input("  先等 CI 跑完 ", cx);
        window.press("enter", cx);
        window.press("enter", cx);
    });
    click(window, cx, "Answer");
    let own = "先等 CI 跑完";
    assert_eq!(*reports.borrow(), ["Not yet", own, own, own]);
}

#[gpui_kit::test]
async fn a_question_without_suggestions_waits_for_words(cx: &mut TestAppContext) {
    let decision = Decision {
        question: "What should the new option be called?".into(),
        ..Decision::default()
    };
    let (window, reports) = ask(cx, vec![decision]);
    click(window, cx, "In your own words");
    act(window, cx, |window, cx| {
        window.input("--strict", cx);
        window.press("enter", cx);
    });
    assert_eq!(*reports.borrow(), ["--strict"]);
}

#[gpui_kit::test]
async fn questions_that_belong_together_are_answered_together(cx: &mut TestAppContext) {
    let platform = Decision {
        question: "Which platforms?".into(),
        answers: vec![
            answer("Linux", None, false),
            answer("macOS", Some("Needs a certificate"), false),
            answer("Windows", None, false),
        ],
        several: true,
        changes_of: None,
    };
    let version = Decision {
        question: "Which version?".into(),
        answers: vec![answer("0.9", None, true), answer("1.0", None, false)],
        several: false,
        changes_of: None,
    };
    let (window, reports) = ask(cx, vec![platform, version]);
    act(window, cx, |window, _| {
        assert_eq!(window.find_by_label("Linux").role(), Some(Role::CheckBox));
        assert_eq!(window.find_by_label("0.9").role(), Some(Role::RadioButton));
    });
    for name in ["Linux", "Windows", "macOS", "Windows"] {
        click(window, cx, name);
    }
    // One question is still open.
    for name in ["Answer", "0.9", "1.0"] {
        click(window, cx, name);
    }
    assert_eq!(*reports.borrow(), [""; 0]);
    click(window, cx, "Answer");
    assert_eq!(*reports.borrow(), ["Linux + macOS / 1.0"]);
}

#[gpui_kit::test]
async fn only_a_question_that_has_just_come_up_slides_in(cx: &mut TestAppContext) {
    let now = Timestamp::now();
    let height_at_first = |since: Timestamp, cx: &mut TestAppContext| {
        let (window, _) = show(cx, move |_, _, _| {
            DecisionCard::choice("decision", "Merge?", Vec::new(), |_, _, _| {}).since(since, now)
        });
        let top = |window: &mut Window, _: &mut App| window.find("decision").bounds().top();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            top(window, cx)
        })
        .expect("the window is open")
    };
    assert!(height_at_first(now, cx) > px(0.));
    assert_eq!(
        height_at_first(now - SignedDuration::from_mins(1), cx),
        px(0.)
    );
}

#[gpui_kit::test]
async fn a_text_field_has_a_name_and_takes_text(cx: &mut TestAppContext) {
    cx.update(mia_ui::init);
    let state = Rc::new(RefCell::new(None));
    let (window, _) = show(cx, {
        let state = state.clone();
        move |_, window, cx| {
            let state = state
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| InputState::new(window, cx)))
                .clone();
            text_field(&state, "Name of the bot", cx).id("name")
        }
    });
    act(window, cx, |window, cx| {
        assert_eq!(window.find("name").label(), Some("Name of the bot"));
        window.press("tab", cx);
        assert_eq!(window.find("name").focused(), Some(true));
        window.input("阿青", cx);
        assert_eq!(window.find("name").value(), Some("阿青"));
    });
}

fn option(kind: OptionKind, default: Option<OptionValue>) -> OptionSpec {
    OptionSpec {
        id: "it".into(),
        label: "Effort".into(),
        kind,
        default,
        sets_effort: false,
    }
}

/// Opens a window with an option whose value the caller keeps, and reports each change of it.
fn set(cx: &mut TestAppContext, spec: OptionSpec) -> (WindowHandle<Root>, Reports) {
    let kept = Rc::new(RefCell::new(None));
    show(cx, move |report, window, cx| {
        let keep = kept.clone();
        let on_change = move |value: Option<OptionValue>, window: &mut Window, _: &mut App| {
            report(serde_json::to_string(&value).expect("it is a plain value"));
            keep.replace(value);
            window.refresh();
        };
        let value = kept.borrow().clone();
        option_control("option", &spec, value.as_ref(), on_change, window, cx)
    })
}

#[gpui_kit::test]
async fn an_option_with_choices_can_also_be_left_open(cx: &mut TestAppContext) {
    let choice = |value: &str, label: &str| Choice {
        value: value.into(),
        label: label.into(),
    };
    let kind = OptionKind::Choice(vec![choice("low", "Low"), choice("xhigh", "Very high")]);
    let default = OptionValue::Text("low".into());
    let (window, reports) = set(cx, option(kind, Some(default)));
    act(window, cx, |window, _| {
        let control = window.find_by_label("Effort");
        assert_eq!(control.role(), Some(Role::Group));
    });
    click(window, cx, "Default (Low)");
    click(window, cx, "Very high");
    click(window, cx, "Very high");
    click(window, cx, "Default (Low)");
    act(window, cx, |window, _| {
        window.find_by_label("Default (Low)");
    });
    assert_eq!(*reports.borrow(), [r#""xhigh""#, "null"]);
}

#[gpui_kit::test]
async fn a_switch_can_also_be_left_open(cx: &mut TestAppContext) {
    let (window, reports) = set(cx, option(OptionKind::Switch, None));
    for name in ["On", "Off", "Default"] {
        click(window, cx, name);
    }
    assert_eq!(*reports.borrow(), ["true", "false", "null"]);
}

#[gpui_kit::test]
async fn a_number_is_only_taken_if_the_option_allows_it(cx: &mut TestAppContext) {
    let kind = OptionKind::Number {
        min: 0.,
        max: 2.,
        step: 0.1,
    };
    let (window, reports) = set(cx, option(kind, Some(OptionValue::Number(1.))));
    let place = window;
    act(window, cx, |window, cx| {
        let field = window.find_all_by_role(Role::TextInput);
        assert_eq!(field[0].label(), Some("Effort"));
        window.press("tab", cx);
        window.input("3", cx);
    });
    let sees = |cx: &mut TestAppContext, words: &str| {
        let mut seen = false;
        act(place, cx, |window, _| {
            seen = !window.find_all_by_label(words).is_empty()
        });
        seen
    };
    assert!(sees(cx, "Has to be between 0 and 2"));
    act(window, cx, |window, cx| {
        window.press("backspace", cx);
        window.input("0.75", cx);
    });
    assert!(sees(cx, "Goes up from 0 in steps of 0.1"));
    act(window, cx, |window, cx| window.press("backspace", cx));
    assert!(!sees(cx, "Goes up from 0 in steps of 0.1"));
    act(window, cx, |window, cx| {
        for _ in 0..3 {
            window.press("backspace", cx);
        }
    });
    act(window, cx, |window, cx| window.input("many", cx));
    assert!(sees(cx, "Has to be a number"));
    assert_eq!(reports.borrow().last().map(String::as_str), Some("null"));
    assert!(reports.borrow().contains(&"0.7".to_owned()));
    assert!(!reports.borrow().contains(&"0.75".to_owned()));
    assert!(!reports.borrow().contains(&"3.0".to_owned()));
}

#[gpui_kit::test]
async fn an_option_shows_what_its_owner_makes_of_it(cx: &mut TestAppContext) {
    // The same option of two models.
    let kept = Rc::new(RefCell::new(["de", "fr"]));
    let owner = kept.clone();
    let (window, _) = show(cx, move |_, window, cx| {
        let spec = option(OptionKind::Text, None);
        let controls = owner.borrow().into_iter().enumerate().map(|(nth, value)| {
            let value = OptionValue::Text(value.into());
            option_control(nth, &spec, Some(&value), |_, _, _| {}, window, cx)
        });
        div().children(controls.collect::<Vec<_>>())
    });
    let shown = |cx: &mut TestAppContext| {
        let mut shown = Vec::new();
        act(window, cx, |window, _| {
            let fields = window.find_all_by_role(Role::TextInput);
            let values = fields.iter().filter_map(|field| field.value());
            shown = values.map(str::to_owned).collect();
        });
        shown
    };
    assert_eq!(shown(cx), ["de", "fr"]);
    kept.replace(["en", "fr"]);
    act(window, cx, |window, _| window.refresh());
    assert_eq!(shown(cx), ["en", "fr"]);
}

fn models() -> Vec<ModelSpec> {
    let effort = |values: &[&str]| {
        let choice = |value: &&str| Choice {
            value: value.to_string(),
            label: value.to_string(),
        };
        let default = OptionValue::Text(values[0].into());
        let choices = values.iter().map(choice).collect();
        option(OptionKind::Choice(choices), Some(default))
    };
    let fast = OptionSpec {
        id: "fast".into(),
        label: "Fast".into(),
        kind: OptionKind::Switch,
        default: None,
        sets_effort: false,
    };
    let model = |id: &str, name: &str, options| ModelSpec {
        id: id.into(),
        name: name.into(),
        context_window: None,
        output_limit: None,
        options,
    };
    vec![
        model(
            "m-large",
            "Large",
            Some(vec![effort(&["low", "max"]), fast.clone()]),
        ),
        model("m-small", "Small", Some(vec![effort(&["low"]), fast])),
        model("m-new", "New", None),
    ]
}

/// The control for a model, and all that was chosen with it.
fn choosing(
    cx: &mut TestAppContext,
    selection: Selection,
) -> (WindowHandle<Root>, Rc<RefCell<Vec<Selection>>>) {
    let chosen = Rc::new(RefCell::new(vec![selection]));
    let keep = chosen.clone();
    let (window, _) = show(cx, move |_, window, cx| {
        let selection = keep.borrow().last().cloned().unwrap_or_default();
        let keep = keep.clone();
        let on_change = move |selection, window: &mut Window, _: &mut App| {
            keep.borrow_mut().push(selection);
            window.refresh();
        };
        model_control("model", &models(), &selection, on_change, window, cx)
    });
    (window, chosen)
}

fn selection(model: Option<&str>, options: &[(&str, OptionValue)]) -> Selection {
    let options = options
        .iter()
        .map(|(id, value)| (id.to_string(), value.clone()));
    Selection {
        model: model.map(str::to_owned),
        options: options.collect(),
    }
}

fn sees(window: WindowHandle<Root>, cx: &mut TestAppContext, name: &str) -> bool {
    let mut seen = false;
    act(window, cx, |window, _| {
        seen = !window.find_all_by_label(name).is_empty();
    });
    seen
}

#[gpui_kit::test]
async fn a_model_keeps_the_options_that_it_takes(cx: &mut TestAppContext) {
    let effort = |value: &str| ("it", OptionValue::Text(value.into()));
    let fast = ("fast", OptionValue::Switch(true));
    let (window, chosen) = choosing(cx, selection(Some("m-large"), &[]));
    click(window, cx, "On");
    click(window, cx, "Default (low)");
    click(window, cx, "max");
    click(window, cx, "Model");
    click(window, cx, "Small");
    let expected = [
        selection(Some("m-large"), &[]),
        selection(Some("m-large"), std::slice::from_ref(&fast)),
        selection(Some("m-large"), &[effort("max"), fast.clone()]),
        selection(Some("m-small"), std::slice::from_ref(&fast)),
    ];
    assert_eq!(*chosen.borrow(), expected);
}

#[gpui_kit::test]
async fn without_a_model_only_what_all_of_them_take_can_be_chosen(cx: &mut TestAppContext) {
    let (window, chosen) = choosing(cx, selection(Some("m-gone"), &[]));
    // Another program may have chosen it.
    act(window, cx, |window, _| {
        assert_eq!(window.find_by_label("Model").value(), Some("m-gone"));
    });
    assert!(!sees(window, cx, "Fast"));
    click(window, cx, "Model");
    click(window, cx, "Default");
    assert_eq!(chosen.borrow().last(), Some(&Selection::default()));
    assert!(sees(window, cx, "Fast"));
    assert!(!sees(window, cx, "Effort"));

    click(window, cx, "Model");
    click(window, cx, "New");
    assert!(sees(
        window,
        cx,
        "Which options this model takes is not known"
    ));
}

#[gpui_kit::test]
async fn numbered_decisions_show_alt_badges_and_multi_question_cards_label_own_words(
    cx: &mut TestAppContext,
) {
    let answers = vec![
        answer("Allow this once", None, true),
        answer("Do not allow", None, false),
    ];
    let (window, _) = show(cx, move |_, _, _| {
        DecisionCard::choice(
            "decision",
            "May Celia run this?",
            answers.clone(),
            |_, _, _| {},
        )
        .numbered()
    });
    let expected_first = if cfg!(target_os = "macos") {
        "⌥1"
    } else {
        "Alt 1"
    };
    let expected_second = if cfg!(target_os = "macos") {
        "⌥2"
    } else {
        "Alt 2"
    };
    let dump = cx
        .update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            format!("{:#?}", window.elements())
        })
        .unwrap();
    assert!(
        dump.contains(expected_first),
        "expected {expected_first} in {dump}"
    );
    assert!(
        dump.contains(expected_second),
        "expected {expected_second} in {dump}"
    );

    // Multi-question Inquiry cards show a visible "In your own words…" button.
    let first = Decision {
        question: "Which platforms?".into(),
        answers: vec![answer("Linux", None, false), answer("macOS", None, false)],
        several: true,
        changes_of: None,
    };
    let second = Decision {
        question: "Which version?".into(),
        answers: vec![answer("0.9", None, true), answer("1.0", None, false)],
        several: false,
        changes_of: None,
    };
    let (window, reports) = ask(cx, vec![first, second]);
    let multi_dump = cx
        .update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            format!("{:#?}", window.elements())
        })
        .unwrap();
    assert!(
        multi_dump.contains("In your own words…"),
        "expected visible 'In your own words…' label in {multi_dump}"
    );
    click(window, cx, "Linux");
    act(window, cx, |window, _| {
        let second_write = window.find_all_by_label("In your own words…")[1]
            .bounds()
            .center();
        assert!(second_write.x > px(0.) && second_write.y > px(0.));
    });
    let second_write = cx
        .update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find_all_by_label("In your own words…")[1]
                .bounds()
                .center()
        })
        .unwrap();
    VisualTestContext::from_window(window.into(), cx)
        .simulate_click(second_write, Modifiers::none());
    act(window, cx, |window, cx| {
        window.input("1.0-rc1", cx);
    });
    click(window, cx, "Answer");
    assert_eq!(*reports.borrow(), ["Linux / 1.0-rc1"]);
}
