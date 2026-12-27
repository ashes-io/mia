//! A duty that the user adds to those that mia knows.

use gpui_kit::{component::input::Textarea, prelude::*, *};
use mia_domain::{CustomDuty, Duty, DutyId, Manner, MissionSettings};
use uuid::Uuid;

use super::{
    ask_once, live_line,
    page::{Group, group, page},
    words::Problem,
};
use crate::{
    ActiveLanguage as _, FormLine, Language, LiveLines, LiveText, Tile, button, form, hint,
    main_button,
    mission::{change_missions, missions},
    team::change_teams,
    tiles,
    window::desk::{Desk, Spot},
};

/// Where the user adds a duty.
pub fn open_new(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let duty = CustomDuty {
        id: Uuid::now_v7().into(),
        name: String::new(),
        text: String::new(),
        manner: Manner::Changes,
    };
    let form = DutyForm::new(duty, desk, |_, _| {}, window, cx);
    let desk = desk.clone();
    cx.new(|_| NewDuty { desk, form }).into()
}

/// Where the user changes a duty of theirs. What they change there counts at once.
pub fn open(duty: CustomDuty, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let id = duty.id;
    let keep = {
        let desk = desk.clone();
        move |duty: &CustomDuty, cx: &mut App| {
            let replace = |missions: &mut MissionSettings| {
                if let Some(it) = missions.duties.iter_mut().find(|it| it.id == duty.id) {
                    it.clone_from(duty);
                }
            };
            change_missions(&desk, replace, cx);
        }
    };
    let form = DutyForm::new(duty, desk, keep, window, cx);
    let desk = desk.clone();
    cx.new(|cx| {
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        OwnDuty { desk, id, form }
    })
    .into()
}

struct NewDuty {
    desk: Entity<Desk>,
    form: Entity<DutyForm>,
}

impl NewDuty {
    /// Adds the duty if nothing is missing or wrong, and goes back to the teams.
    fn add(&self, cx: &mut App) {
        if !DutyForm::insist(&self.form, cx) {
            return;
        }
        let duty = self.form.read(cx).duty.clone();
        change_missions(&self.desk, |missions| missions.duties.push(duty), cx);
        back(&self.desk, cx);
    }
}

fn back(desk: &Entity<Desk>, cx: &mut App) {
    desk.update(cx, |desk, cx| desk.open_settings(Spot::Templates, cx));
}

impl Render for NewDuty {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let add = main_button("add", l.add()).on_click(cx.listener(|page, _, _, cx| page.add(cx)));
        page(l.add_a_duty(), l.about_own_duties())
            .back(Spot::Templates, l.bot_templates(), &self.desk, cx)
            .left([what(&self.form, l).below([div().flex().justify_end().child(add)])])
    }
}

fn what(form: &Entity<DutyForm>, l: Language) -> Group {
    group(l.what_the_duty_is(), form.clone())
}

struct OwnDuty {
    desk: Entity<Desk>,
    id: DutyId,
    form: Entity<DutyForm>,
}

impl OwnDuty {
    fn ask_to_remove(&self, name: &str, window: &mut Window, cx: &mut App) {
        let (desk, id, name) = (self.desk.clone(), self.id, name.to_owned());
        let remove = move |_: &mut Window, cx: &mut App| {
            back(&desk, cx);
            change_teams(&desk, |teams| teams.forget_duty(id), cx);
            change_missions(&desk, |it| it.duties.retain(|duty| duty.id != id), cx);
        };
        ask_once(
            move |l| {
                (
                    l.remove_from_mia(&name),
                    l.what_removing_a_duty_does(),
                    l.remove_this(&name),
                )
            },
            remove,
            window,
            cx,
        );
    }
}

impl Render for OwnDuty {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let name = self.form.read(cx).duty.name.clone();
        let remove = {
            let name = name.clone();
            button("remove", l.remove_named(&name)).on_click(
                cx.listener(move |page, _, window, cx| page.ask_to_remove(&name, window, cx)),
            )
        };
        page(name, l.about_own_duties())
            .back(Spot::Templates, l.bot_templates(), &self.desk, cx)
            .actions([remove])
            .left([what(&self.form, l)])
    }
}

type Keep = Box<dyn Fn(&CustomDuty, &mut App)>;

/// Everything about a duty that mia and whoever does it have to be told.
struct DutyForm {
    /// It is as sound as the user has made it up to now.
    duty: CustomDuty,
    name: Entity<LiveText<Problem>>,
    text: Entity<LiveLines<Problem>>,
    keep: Keep,
}

impl DutyForm {
    /// `keep` gets the duty with every change that makes sense.
    fn new(
        duty: CustomDuty,
        desk: &Entity<Desk>,
        keep: impl Fn(&CustomDuty, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let this = cx.entity().downgrade();
            let change = move |change: &dyn Fn(&mut CustomDuty), cx: &mut App| {
                let changed = |form: &mut Self, cx: &mut Context<Self>| form.change(change, cx);
                this.update(cx, changed).ok();
            };
            let (desk, id, rename) = (desk.clone(), duty.id, change.clone());
            let use_name = move |name: &str, cx: &mut App| {
                if name.is_empty() {
                    return Err(Problem::Missing);
                }
                if is_taken(name, id, &missions(&desk, cx).duties, cx.language()) {
                    return Err(Problem::Taken);
                }
                rename(&|duty| duty.name = name.into(), cx);
                Ok(())
            };
            let use_text = move |text: &str, cx: &mut App| {
                if text.is_empty() {
                    return Err(Problem::Missing);
                }
                change(&|duty| duty.text = text.into(), cx);
                Ok(())
            };
            let name = LiveText::new(duty.name.clone(), "", use_name, window, cx);
            let text = LiveLines::with_lines(duty.text.clone(), "", 5..=16, use_text, window, cx);
            let input = text.read(cx).input().clone();
            hint(&input, |l| l.text_of_a_duty_example(), window, cx);
            cx.observe(&name, |_, _, cx| cx.notify()).detach();
            cx.observe(&text, |_, _, cx| cx.notify()).detach();
            Self {
                duty,
                name,
                text,
                keep: Box::new(keep),
            }
        })
    }

    fn change(&mut self, change: impl FnOnce(&mut CustomDuty), cx: &mut Context<Self>) {
        let old = self.duty.clone();
        change(&mut self.duty);
        if self.duty != old {
            (self.keep)(&self.duty, cx);
            cx.notify();
        }
    }

    /// Says at each field what is missing or wrong. False if there is anything.
    fn insist(this: &Entity<Self>, cx: &mut App) -> bool {
        let (name, text) = (this.read(cx).name.clone(), this.read(cx).text.clone());
        let is_named = name.update(cx, LiveText::insist);
        text.update(cx, LiveLines::insist) && is_named
    }
}

/// Whoever leads calls a duty by its name, so no two may have the same, whichever language the
/// names of mia's own ones are read in.
fn is_taken(name: &str, id: DutyId, own: &[CustomDuty], l: Language) -> bool {
    let is_it = |other: &str| other.to_lowercase() == name.to_lowercase();
    let is_known = |duty: &Duty| is_it(duty.name(&[])) || is_it(&l.duty(duty, &[]));
    own.iter().any(|duty| duty.id != id && is_it(&duty.name)) || Duty::OWN.iter().any(is_known)
}

impl Render for DutyForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        const MANNERS: [Manner; 3] = [Manner::Changes, Manner::Judges, Manner::Looks];
        let chosen = MANNERS.iter().position(|it| *it == self.duty.manner);
        let set = cx.listener(|form, manner: &Manner, _, cx| {
            form.change(|duty| duty.manner = *manner, cx);
        });
        let explained = MANNERS.map(|manner| {
            let (title, detail) = l.manner(manner);
            Tile {
                picture: None,
                title: title.into(),
                detail: detail.into(),
            }
        });
        let manner = tiles(
            "manner",
            l.what_it_does_to_the_project(),
            explained,
            chosen,
            1,
            move |nth, window, cx| set(&MANNERS[nth], window, cx),
            cx,
        );
        let text = self.text.read(cx);
        let problem = text.problem().map(|problem| l.complaint(problem));
        let lines = Textarea::new(text.input()).aria_label(l.text_of_a_duty());
        form(
            [
                live_line(l.name(), &self.name, l, cx),
                FormLine::new(l.text_of_a_duty(), lines)
                    .hint(l.what_the_text_of_a_duty_is_for())
                    .problem(problem),
                FormLine::new(l.what_it_does_to_the_project(), manner),
            ],
            cx,
        )
    }
}

impl Language {
    fn manner(self, manner: Manner) -> (&'static str, &'static str) {
        match manner {
            Manner::Changes => (self.it_changes_it(), self.what_changing_means()),
            Manner::Judges => (self.it_judges(), self.what_judging_means()),
            Manner::Looks => (self.it_only_looks(), self.what_looking_means()),
        }
    }
}
