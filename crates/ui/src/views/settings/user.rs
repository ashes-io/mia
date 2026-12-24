//! How the user appears in mia.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Command, Picture, PictureId};
use uuid::Uuid;

use super::{
    live_line,
    page::{group, page},
    words::Problem,
};
use crate::{
    ActiveLanguage as _, FormLine, Language, LiveText, NoPicture, TextSize as _, button, form, pt,
    read_picture, spoken, user_picture, window::desk::Desk,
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
        LiveText::new(known, cx.language().you(), use_name, window, cx)
    };
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        Page {
            desk: desk.clone(),
            name,
            reading: None,
            problem: None,
        }
    })
    .into()
}

struct Page {
    desk: Entity<Desk>,
    name: Entity<LiveText<Problem>>,
    /// The file that is being made into a picture.
    reading: Option<Task<()>>,
    problem: Option<NoPicture>,
}

impl Page {
    /// Lets the user pick a file, and takes its middle.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        self.reading = Some(cx.spawn_in(window, async move |page, cx| {
            let Ok(Ok(Some(mut paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let picture = cx
                .background_spawn(async move { read_picture(&path) })
                .await;
            let kept = page.update(cx, |page, cx| page.keep(picture, cx));
            let Ok(Some((id, kept))) = kept else { return };
            if kept.await {
                page.update(cx, |page, cx| page.set_picture(Some(id), cx))
                    .ok();
            }
        }));
    }

    /// Has mia keep a picture, unless there is none to keep.
    fn keep(
        &mut self,
        picture: Result<Picture, NoPicture>,
        cx: &mut Context<Self>,
    ) -> Option<(PictureId, Task<bool>)> {
        cx.notify();
        self.problem = picture.as_ref().err().cloned();
        let picture = picture.ok()?;
        let id = Uuid::now_v7().into();
        let command = Command::KeepPicture { id, picture };
        let kept = self.desk.update(cx, |desk, cx| desk.order(command, cx));
        Some((id, kept))
    }

    fn set_picture(&self, picture: Option<PictureId>, cx: &mut App) {
        (self.desk).update(cx, |desk, cx| {
            desk.change_user(|user| user.picture = picture, cx)
        });
    }

    /// Where everything is that mia keeps.
    fn folder(&self, cx: &App) -> FormLine {
        let l = cx.language();
        let folder = self.desk.read(cx).folder().to_owned();
        let path = spoken(folder.display().to_string()).code().min_w_0();
        let open = button("open-folder", l.open_the_folder())
            .on_click(move |_, _, cx| cx.open_with_system(&folder));
        let control = div()
            .v_flex()
            .items_end()
            .gap(pt(6.))
            .child(path)
            .child(open);
        FormLine::new(l.folder(), control).hint(l.what_the_folder_of_mia_holds())
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let user = self.desk.read(cx).user();
        let name = user.name.as_deref().unwrap_or(l.you());
        let file = user.picture.map(|id| self.desk.read(cx).picture(id));
        let choose = button("choose", l.choose_picture())
            .on_click(cx.listener(|page, _, window, cx| page.choose(window, cx)));
        let remove = file.is_some().then(|| {
            button("remove", l.remove_picture())
                .on_click(cx.listener(|page, _, _, cx| page.set_picture(None, cx)))
        });
        let picture = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(user_picture(name, file, pt(48.), cx))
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

impl Language {
    fn no_picture(self, problem: &NoPicture) -> SharedString {
        match problem {
            NoPicture::Unreadable(reason) => self.picture_unreadable(reason).into(),
            NoPicture::NoImage => self.picture_unknown().into(),
        }
    }
}
