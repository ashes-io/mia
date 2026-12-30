use gpui_kit::{
    component::{
        StyledExt as _, WindowExt as _,
        dialog::DialogButtonProps,
        input::{InputEvent, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::tz::TimeZone;
use mia_domain::{Bot, BotCommand, BotId, Refused, Workbench};

use super::{automations, files::BotFiles, head, section};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Measures as _, Surfaces as _,
    TextSize as _,
    bot::{Setup, Who, one_line, setup_lines},
    button,
    conversation::rounded,
    form, form_name, hint, icon_button, main_button, pt, switch,
    window::desk::{Desk, Page},
};

/// Below this width the page stands in one column.
const WIDE: f32 = 960.;
/// Below this width tiles stand one below the other.
const NARROW: f32 = 620.;

/// Who a bot is.
pub fn page(bot: BotId, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Profile::new(bot, desk, window, cx)).into()
}

/// Everything about a bot that the user can change. A change is made at once, except to the text
/// of a file.
struct Profile {
    desk: Entity<Desk>,
    bot: BotId,
    /// The bot as the user has just left it, until mia has taken notice.
    wanted: Option<Bot>,
    name: Entity<TextareaState>,
    position: Entity<TextareaState>,
    job: Entity<TextareaState>,
    /// What is wrong with the name.
    problem: Option<Refused>,
    files: Entity<BotFiles>,
}

impl Profile {
    fn new(id: BotId, desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workbench = desk.read(cx).workbench().clone();
        let bot = workbench.bot(id);
        let name = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 3)
                .submit_on_enter(true)
                .default_value(bot.map(|bot| bot.name.clone()).unwrap_or_default())
        });
        let position = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 3)
                .submit_on_enter(true)
                .default_value(bot.map(|bot| bot.position.clone()).unwrap_or_default())
        });
        hint(&position, |l| l.example_of_a_position(), window, cx);
        let job = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 4)
                .submit_on_enter(true)
                .default_value(bot.map(|bot| bot.job.clone()).unwrap_or_default())
        });
        hint(&job, |l| l.what_for_in_a_sentence(), window, cx);
        cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            InputEvent::PressEnter { shift: false, .. } | InputEvent::Blur => {
                this.rename(window, cx);
            }
            _ => {}
        })
        .detach();
        cx.subscribe_in(&position, window, |this, position, event, window, cx| {
            if matches!(
                event,
                InputEvent::PressEnter { shift: false, .. } | InputEvent::Blur
            ) {
                let raw = position.read(cx).value();
                let collapsed = one_line(&raw);
                if raw != collapsed {
                    position.update(cx, |state, cx| {
                        state.set_value(collapsed.clone(), window, cx)
                    });
                }
                this.change(cx, |bot| bot.position = collapsed);
            }
        })
        .detach();
        cx.subscribe(&job, |this, job, event, cx| {
            if matches!(
                event,
                InputEvent::PressEnter { shift: false, .. } | InputEvent::Blur
            ) {
                let job = job.read(cx).value().trim().to_owned();
                this.change(cx, |bot| bot.job = job);
            }
        })
        .detach();
        cx.observe_in(desk, window, Self::follow).detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            bot: id,
            wanted: None,
            name,
            position,
            job,
            problem: None,
            files: cx.new(|cx| BotFiles::for_profile(id, desk, window, cx)),
        }
    }

    /// Takes in what mia knows now, and what the bot has written meanwhile.
    fn follow(&mut self, desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) {
        self.files.update(cx, BotFiles::look);
        let known = desk.read(cx).workbench().bot(self.bot).cloned();
        if let Some((wanted, known)) = self.wanted.as_mut().zip(known.as_ref()) {
            // Where it is paused is not changed with the rest.
            wanted.paused = known.paused;
            wanted.paused_in.clone_from(&known.paused_in);
        }
        if self.wanted == known {
            self.wanted = None;
        }
        let Some(bot) = known.filter(|_| self.wanted.is_none()) else {
            return cx.notify();
        };
        // What is being typed stays.
        if !self.name.focus_handle(cx).is_focused(window) && self.problem.is_none() {
            self.name.update(cx, |name, cx| {
                if name.value() != bot.name {
                    name.set_value(bot.name, window, cx);
                }
            });
        }
        if !self.position.focus_handle(cx).is_focused(window) {
            self.position.update(cx, |position, cx| {
                if position.value() != bot.position {
                    position.set_value(bot.position, window, cx);
                }
            });
        }
        if !self.job.focus_handle(cx).is_focused(window) {
            self.job.update(cx, |job, cx| {
                if job.value() != bot.job {
                    job.set_value(bot.job, window, cx);
                }
            });
        }
        cx.notify();
    }

    fn bot<'a>(&'a self, workbench: &'a Workbench) -> Option<&'a Bot> {
        self.wanted.as_ref().or_else(|| workbench.bot(self.bot))
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.name.read(cx).value();
        let name = one_line(&raw);
        if name.is_empty() {
            self.problem = Some(Refused::Empty);
            return cx.notify();
        }
        if raw != name {
            self.name
                .update(cx, |state, cx| state.set_value(name.clone(), window, cx));
        }
        self.change(cx, |bot| bot.name = name);
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Bot)) {
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(before) = self.bot(&workbench).cloned() else {
            return;
        };
        let mut bot = before.clone();
        change(&mut bot);
        if bot == before {
            return;
        }
        self.wanted = Some(bot.clone());
        let host = self.desk.read(cx).host().clone();
        let changed = host.send(BotCommand::Edit(bot).into(), cx);
        cx.spawn(async move |this, cx| {
            let Err(refused) = changed.await else { return };
            this.update(cx, |this, cx| {
                this.wanted = None;
                if refused == Refused::NameTaken {
                    this.problem = Some(refused);
                } else {
                    this.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Has the bot run in another way. A new agent begins a new conversation, so the user is
    /// asked first if there is one already.
    fn set_up(&mut self, setup: Setup, window: &mut Window, cx: &mut Context<Self>) {
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(bot) = self.bot(&workbench).cloned() else {
            return;
        };
        let mut homes = workbench
            .spaces_of(self.bot)
            .flat_map(|it| workbench.homes(it));
        let has_talked = homes.any(|home| home.native_id.is_some());
        if bot.agent.agent == setup.agent.agent || !has_talked {
            return self.change(cx, |bot| setup.apply(bot));
        }
        let agents = self.desk.read(cx).agents().clone();
        let name = |agent| {
            let profile = agents.read(cx).profile(agent);
            profile.map_or_else(|| agent.0.clone(), |profile| profile.name.clone())
        };
        let (old, new) = (name(&bot.agent.agent), name(&setup.agent.agent));
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let l = cx.language();
            let (this, setup) = (this.clone(), setup.clone());
            dialog
                .confirm()
                .title(l.change_agent_question(&new, &bot.name))
                .description(l.a_new_conversation_begins(&new, &bot.name))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.change_to(&new))
                        .cancel_text(l.keep_named(&old)),
                )
                .on_ok(move |_, _, cx| {
                    let setup = setup.clone();
                    this.update(cx, |this, cx| this.change(cx, |bot| setup.apply(bot)))
                        .ok();
                    true
                })
        });
    }

    /// Says what goes and what stays before the bot is deleted.
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (desk, id) = (self.desk.clone(), self.bot);
        let workbench = desk.read(cx).workbench().clone();
        let Some(bot) = workbench.bot(id).cloned() else {
            return;
        };
        let spaces: Vec<_> = workbench.spaces_of(id).collect();
        let contents = workbench.contents_of(&spaces);
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let l = cx.language();
            let name = l.bot(&bot);
            let goes = l.bot_goes_with(&l.contents(contents));
            let desk = desk.clone();
            dialog
                .confirm()
                .title(l.delete_named_question(&name))
                .description(goes)
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.delete_named(&name))
                        .cancel_text(l.keep_named(&name)),
                )
                .on_ok(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.send(BotCommand::Delete(id), cx));
                    true
                })
        });
    }

    /// Its portrait, its name and what it is for, and whether it is there at all.
    fn who(&self, bot: &Bot, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let (id, paused) = (bot.id, bot.paused);
        let pause = {
            let desk = self.desk.clone();
            let (icon, name) = match paused {
                true => (Icon::Play, l.let_it_go_on()),
                false => (Icon::Pause, l.pause()),
            };
            button("pause", name)
                .icon(icon.regular())
                .on_click(move |_, _, cx| {
                    let command = BotCommand::Pause {
                        bot: id,
                        paused: !paused,
                    };
                    desk.update(cx, |desk, cx| desk.send(command, cx));
                })
        };
        let delete = l.delete_something();
        let delete = icon_button("delete", Icon::Remove.regular(), delete)
            .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx)));
        let talk = {
            let desk = self.desk.clone();
            main_button("talk", l.talk_to_it())
                .icon(Icon::Chat.filled())
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.pick(id, false, cx)))
        };
        let new_session = {
            let desk = self.desk.clone();
            let bot_name = l.bot(bot);
            button("new-session", l.new_session())
                .icon(Icon::NewSession.regular())
                .accessibility_label(l.new_session_with(&bot_name))
                .on_click(move |event, _, cx| {
                    let beside = event.modifiers().secondary(cx);
                    desk.update(cx, |desk, cx| {
                        let space = desk
                            .workbench()
                            .spaces_of(id)
                            .find(|space| space.project.is_some())
                            .unwrap_or_else(|| mia_domain::Space::without_project(id));
                        desk.start_bot_session(space, beside, cx);
                    });
                })
        };
        let buttons = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .child(talk)
            .child(new_session)
            .child(pause)
            .child(delete);
        let this = cx.weak_entity();
        let bots = &self.desk.read(cx).workbench().bots;
        let others = bots.iter().filter(|other| other.id != id);
        let who = Who {
            desk: &self.desk,
            portrait: bot.portrait,
            others: others.map(|other| other.portrait).collect(),
            name: &self.name,
            problem: self.problem.as_ref(),
            position: &self.position,
            job: &self.job,
        };
        who.show(
            [
                buttons.into_any_element(),
                self.tally(id, cx).into_any_element(),
            ],
            wide,
            move |portrait, _, cx| {
                this.update(cx, |this, cx| {
                    this.change(cx, |bot| bot.portrait = portrait);
                })
                .ok();
            },
            cx,
        )
    }

    /// How much it has done, and what that has cost today.
    fn tally(&self, bot: BotId, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let state = self.desk.read(cx);
        let today = state.now().to_zoned_datetime(TimeZone::system()).date();
        let tally = state.workbench().tally(bot, today);
        let part = |number: SharedString, name: &'static str| {
            div()
                .id(name)
                .role(gpui_kit::Role::Label)
                .aria_label(format!("{name}: {number}"))
                .test_support()
                .flex_auto()
                .px(pt(12.))
                .py(pt(9.))
                .card(cx)
                .child(div().heading().child(number))
                .child(
                    div()
                        .second()
                        .whitespace_nowrap()
                        .text_color(p.faint)
                        .child(name),
                )
        };
        div()
            .flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(part(tally.done.to_string().into(), l.items_done()))
            .child(part(tally.in_progress.to_string().into(), l.in_progress()))
            .child(part(rounded(tally.tokens).into(), l.tokens_today()))
    }

    /// Whether it can use the browser.
    fn browser(&self, bot: &Bot, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let name = l.bot_uses_browser();
        let toggle = switch("browser", name, bot.browser).on_change(cx.listener(
            |this, on: &bool, _, cx| {
                let on = *on;
                this.change(cx, |bot| bot.browser = on);
            },
        ));
        FormLine::new(name, toggle).hint(l.bot_uses_browser_about())
    }

    /// What wakes the bot without the user.
    fn automations(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let (workbench, now) = {
            let state = self.desk.read(cx);
            (state.workbench().clone(), state.now())
        };
        let zone = TimeZone::system();
        let all = workbench.automations.iter();
        let own = all.filter(|automation| automation.space.bot == self.bot);
        let rows: Vec<_> = own
            .map(|it| automations::row(it, &workbench, now, &zone, &self.desk, cx))
            .collect();
        let (desk, bot) = (self.desk.clone(), self.bot);
        let new = button("new-automation", l.new_automation());
        let new = new.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.begin_automation(Some(bot), cx));
        });
        let about = match rows.is_empty() {
            true => l.only_you_and_bots_wake_it(),
            false => l.what_wakes_it(),
        };
        let list = (!rows.is_empty()).then(|| div().v_flex().p(pt(4.)).card(cx).children(rows));
        section(l.automations(), about, Some(new), cx).children(list)
    }
}

impl Render for Profile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(bot) = self.bot(&workbench).cloned() else {
            return div().into_any_element();
        };
        let room = cx.points(window.viewport_size().width);
        let wide = room >= WIDE;
        let narrow = room < NARROW;
        let lines = {
            let this = cx.weak_entity();
            setup_lines(
                &self.desk,
                &Setup::from(&bot),
                narrow,
                move |setup, window, cx| {
                    this.update(cx, |this, cx| this.set_up(setup, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        };
        let browser = self.browser(&bot, cx);
        let who = self.who(&bot, wide, cx);
        let (beside, above) = match wide {
            true => (Some(who), None),
            false => (None, Some(who)),
        };
        let content = div()
            .relative()
            .v_flex()
            .w_full()
            .gap(pt(12.))
            .px(pt(16.))
            .pb(pt(32.))
            .children(above)
            .child(form_name(l.how_it_works(), None, cx))
            .child(form(lines.into_iter().chain([browser]), cx))
            .child(self.automations(cx))
            .child(self.files.clone());
        let profile = div()
            .id("profile")
            .flex()
            .flex_1()
            .min_h_0()
            .children(beside)
            .child(
                div()
                    .id("details")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(content),
            );
        let name = l.page(Page::Profile(self.bot));
        div()
            .v_flex()
            .size_full()
            .child(head(name, l.changes_count_at_once(), &self.desk))
            .child(profile)
            .into_any_element()
    }
}
