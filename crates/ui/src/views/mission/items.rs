use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{Item, ItemState, Manner};

use super::{MissionView, Scene, group_label, members::opens};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, Surfaces as _,
    TextSize as _, mission::One, portrait, pt, radius, sign,
};

impl MissionView {
    /// The parts of the goal: those that somebody has begun with, those to come, and those that
    /// are done.
    pub(super) fn items(&self, scene: &Scene, cx: &App) -> Div {
        let l = cx.language();
        let mut groups = [
            (l.items_under_way(), Vec::new()),
            (l.items_to_come(), Vec::new()),
            (l.items_on_the_branch(), Vec::new()),
            (l.items_canceled(), Vec::new()),
        ];
        for item in scene.workbench.parts_of(self.mission) {
            let nth = match item.state() {
                ItemState::InProgress | ItemState::Waiting { .. } | ItemState::NeedsYou(_) => 0,
                ItemState::Planned => 1,
                ItemState::Done => 2,
                ItemState::Canceled => 3,
            };
            groups[nth].1.push(item);
        }
        if groups.iter().all(|(_, items)| items.is_empty()) {
            return div().child(group_label(l.goal_is_not_divided(), None, cx));
        }
        let groups = groups.into_iter().filter(|(_, items)| !items.is_empty());
        div()
            .v_flex()
            .gap(pt(10.))
            .children(groups.map(|(name, items)| {
                let rows = items.iter().map(|item| self.item(item, scene, cx));
                let count = Some(items.len().to_string().into());
                let card = div().v_flex().py(pt(3.)).card(cx).children(rows);
                div()
                    .v_flex()
                    .child(group_label(name, count, cx))
                    .child(card)
            }))
    }

    fn item(&self, item: &Item, scene: &Scene, cx: &App) -> impl IntoElement + use<> {
        let (l, p) = (cx.language(), cx.palette());
        let title = format!("#{} {}", item.number, item.title);
        let time = l.elapsed(Timestamp::now().duration_since(item.since()));
        let news = match item.state() {
            ItemState::Waiting { on } => Some(l.waiting_for(on)),
            ItemState::NeedsYou(decision) => Some(decision.question.clone()),
            ItemState::Planned | ItemState::InProgress => {
                let before = scene.numbers_before(item, l);
                before.map(|before| l.comes_after(&before))
            }
            ItemState::Done | ItemState::Canceled => None,
        };
        let one = scene.works_on(item);
        let who = one.map(|one| l.session(one.session, scene.workbench));
        let spoken = [
            Some(title.clone()),
            news.clone(),
            who.clone(),
            Some(time.clone()),
        ];
        let spoken: Vec<_> = spoken.into_iter().flatten().collect();
        let small = || div().label().text_color(p.faint);
        let words = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .child(div().truncate().list().child(title))
            .children(news.map(|news| small().truncate().child(news)));
        let who = one.zip(who).map(|(one, name)| {
            // Where there is little room the portrait has to do.
            let name = self
                .has_room
                .then(|| small().flex_1().min_w_0().truncate().child(name));
            div()
                .h_flex()
                .flex_none()
                .when(self.has_room, |it| it.w(pt(112.)))
                .gap(pt(6.))
                .child(portrait(one.portrait, pt(16.)))
                .children(name)
        });
        let open = {
            let (desk, id) = (self.desk.clone(), item.id);
            let worker = one.map(|one| opens(&self.desk, one.session.id, scene.mission));
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| match &worker {
                Some(open) => open(event, window, cx),
                None => desk.update(cx, |desk, cx| desk.open_item_beside(id, cx)),
            }
        };
        base::Button::new(ElementId::Uuid(item.id.into()))
            .accessibility_label(spoken.join(", "))
            .on_click(open)
            .keyboard_ring(cx)
            .w_full()
            .justify_start()
            .min_h(pt(32.))
            .py(pt(5.))
            .px(pt(12.))
            .gap(pt(10.))
            .rounded(radius::CONTROL)
            .text_color(p.ink)
            .hover(|row| row.bg(p.hover))
            .child(sign(item.state(), pt(14.), cx))
            .child(words)
            .children(who)
            .child(small().flex_none().w(pt(44.)).text_right().child(time))
    }
}

impl<'a> Scene<'a> {
    /// Who does the work on an item, or did it last. Whoever judges it does not count.
    fn works_on(&self, item: &Item) -> Option<&One<'a>> {
        let own = &self.mission.terms.duties;
        let mut workers = self.workbench.workers(item.id).rev();
        workers.find_map(|worker| {
            let one = self.everybody.find(worker.id)?;
            (one.duty.manner(own) != Manner::Judges).then_some(one)
        })
    }

    /// The numbers of the open items that an item comes right after. Where one between them was
    /// canceled, those of all that are still before it.
    pub(super) fn numbers_before(&self, item: &Item, l: Language) -> Option<String> {
        let after = item.part.as_ref()?.after();
        let before: Vec<_> = self.workbench.still_before(item).collect();
        let (right_before, others): (Vec<_>, Vec<_>) =
            before.into_iter().partition(|it| after.contains(&it.id));
        let shown = match right_before.is_empty() {
            true => others,
            false => right_before,
        };
        let numbers: Vec<_> = shown.iter().map(|it| format!("#{}", it.number)).collect();
        (!numbers.is_empty()).then(|| l.list(&numbers))
    }
}
