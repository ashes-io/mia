//! How the user appears in mia.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::PictureId;

use super::{
    live_line,
    page::{group, page},
    words::Problem,
};
use crate::{
    ActiveLanguage as _, FormLine, LiveText, NoPicture, TextSize as _, button, form, hint,
    photograph::choose_picture, pt, spoken, user_picture, window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let name = {
        let known = desk.read(cx).user().name.unwrap_or_default();
        let desk = desk.clone();
        let use_name = move |name: &str, cx: &mut App| {
            let name = (!name.is_empty()).then(|| name.to_owned());
            desk.update(cx, |desk, cx| desk.change_user(|user| user.name = name, cx));
            Ok(())
        };
        let name = LiveText::new(known, "", use_name, window, cx);
        let input = name.read(cx).input().clone();
        hint(&input, |l| l.you(), window, cx);
        name
    };
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        Page {
            desk: desk.clone(),
            name,
            choosing: None,
            problem: None,
        }
    })
    .into()
}

struct Page {
    desk: Entity<Desk>,
    name: Entity<LiveText<Problem>>,
    /// Goes on until a picture is chosen and kept.
    choosing: Option<Task<()>>,
    problem: Option<NoPicture>,
}

impl Page {
    fn choose(&mut self, cx: &mut Context<Self>) {
        let chosen = choose_picture(&self.desk, cx);
        self.choosing = Some(cx.spawn(async move |page, cx| {
            let Some(chosen) = chosen.await else { return };
            page.update(cx, |page, cx| {
                page.problem = chosen.as_ref().err().cloned();
                if let Ok((id, _)) = chosen {
                    page.set_picture(Some(id), cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn set_picture(&self, picture: Option<PictureId>, cx: &mut App) {
        (self.desk).update(cx, |desk, cx| {
            desk.change_user(|user| user.picture = picture, cx)
        });
    }

    /// Where everything is that mia keeps.
    fn folder(&self, cx: &App) -> FormLine {
        let l = cx.language();
        let is_here = self.desk.read(cx).host().is_here();
        let folder = self.desk.read(cx).folder().to_owned();
        let path = spoken(folder.display().to_string()).code().min_w_0();
        let open = is_here.then(|| {
            button("open-folder", l.open_the_folder())
                .on_click(move |_, _, cx| cx.open_with_system(&folder))
        });
        let control = div()
            .v_flex()
            .items_end()
            .gap(pt(6.))
            .child(path)
            .children(open);
        FormLine::new(l.folder(), control).hint(l.what_the_folder_of_mia_holds())
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let user = self.desk.read(cx).user();
        let name = user.name.as_deref().unwrap_or(l.you());
        let choose = button("choose", l.choose_picture())
            .on_click(cx.listener(|page, _, _, cx| page.choose(cx)));
        let remove = user.picture.is_some().then(|| {
            button("remove", l.remove_picture())
                .on_click(cx.listener(|page, _, _, cx| page.set_picture(None, cx)))
        });
        let picture = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(user_picture(name, user.picture, pt(48.), cx))
            .child(choose)
            .children(remove);
        let problem = self.problem.as_ref().map(|it| l.no_picture(it));
        let lines = [
            live_line(l.your_name(), &self.name, l, cx),
            FormLine::new(l.your_picture(), picture).problem(problem),
        ];
        page(l.name_and_picture(), l.you_only_here())
            .left([group(l.how_you_appear(), form(lines, cx))])
            .right([group(l.your_data(), form([self.folder(cx)], cx))])
    }
}
