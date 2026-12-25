use gpui_kit::{
    component::{StyledExt as _, input::Textarea},
    prelude::*,
    *,
};
use mia_domain::{Brief, Requirement};

use super::card::{section, write_button};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Language, LiveLines, LiveText,
    TextSize as _, icon_button, problem_note, pt, radius, rows, small_button, spoken,
    views::settings::Problem,
};

type Lines = Entity<LiveLines<Problem>>;

/// The brief of a mission, to read and to write in. Every change is news to whoever observes it.
pub struct BriefForm {
    requirements: Vec<Fields>,
    /// One on each line.
    off_limits: Lines,
    is_open: bool,
}

/// Those of a requirement.
struct Fields {
    text: Lines,
    check: Lines,
}

impl BriefForm {
    pub fn new(brief: &Brief, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let off_limits = brief.off_limits.join("\n");
        cx.new(|cx| Self {
            requirements: (brief.requirements.iter())
                .map(|requirement| Fields::new(requirement, window, cx))
                .collect(),
            off_limits: field(off_limits, |_| Ok(()), window, cx),
            is_open: false,
        })
    }

    /// The brief as it is written now, whether it is complete or not.
    pub fn brief(&self, cx: &App) -> Brief {
        let requirement = |fields: &Fields| Requirement {
            text: written(&fields.text, cx),
            check: written(&fields.check, cx),
        };
        let off_limits = written(&self.off_limits, cx);
        let off_limits = off_limits.lines().map(str::trim);
        Brief {
            requirements: self.requirements.iter().map(requirement).collect(),
            off_limits: (off_limits.filter(|line| !line.is_empty()))
                .map(Into::into)
                .collect(),
        }
    }

    /// Says at each field what is missing. False if there is anything.
    pub fn insist(&mut self, cx: &mut Context<Self>) -> bool {
        let mut is_complete = true;
        for Fields { text, check } in &self.requirements {
            is_complete &= text.update(cx, LiveText::insist);
            is_complete &= check.update(cx, LiveText::insist);
        }
        self.is_open |= !is_complete;
        cx.notify();
        is_complete
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fields = Fields::new(&Requirement::default(), window, cx);
        let text = fields.text.clone();
        text.update(cx, |text, cx| text.focus(window, cx));
        self.requirements.push(fields);
        cx.notify();
    }

    fn to_read(&self, l: Language, cx: &App) -> Div {
        let p = cx.palette();
        let Brief {
            requirements,
            off_limits,
        } = self.brief(cx);
        let line = |mark: AnyElement, words: Div| {
            div()
                .flex()
                .gap(pt(8.))
                .child(div().w(pt(14.)).flex_none().text_color(p.faint).child(mark))
                .child(words.flex_1().min_w_0())
        };
        let asked = requirements.into_iter().enumerate().map(|(nth, it)| {
            let check = spoken(l.how_it_is_checked(&it.check));
            let words = div()
                .v_flex()
                .gap(pt(1.))
                .child(spoken(it.text))
                .child(check.second().text_color(p.soft));
            line((nth + 1).to_string().into_any_element(), words)
        });
        let has_limits = !off_limits.is_empty();
        let forbidden = off_limits.into_iter().map(|what| {
            let mark = Icon::Close.regular().size(pt(12.));
            line(
                div().pt(pt(3.)).child(mark).into_any_element(),
                div().child(spoken(what)),
            )
        });
        let forbidden = has_limits.then(|| {
            div()
                .v_flex()
                .gap(pt(4.))
                .child(spoken(l.off_limits()).second().text_color(p.soft))
                .children(forbidden)
        });
        div()
            .v_flex()
            .gap(pt(10.))
            .rounded(radius::CONTROL)
            .bg(p.well)
            .px(pt(12.))
            .py(pt(10.))
            .children(asked)
            .children(forbidden)
    }

    fn to_write(&self, l: Language, cx: &mut Context<Self>) -> Div {
        let is_only_one = self.requirements.len() == 1;
        let asked = self.requirements.iter().enumerate().map(|(nth, fields)| {
            let name = l.requirement_number(nth + 1);
            let remove = (!is_only_one).then(|| {
                let name = l.remove_this(&name);
                icon_button(("remove", nth), Icon::Remove.regular(), name).on_click(cx.listener(
                    move |form, _, _, cx| {
                        form.requirements.remove(nth);
                        cx.notify();
                    },
                ))
            });
            let head = div()
                .h_flex()
                .child(div().flex_1().second().child(name.clone()))
                .children(remove);
            div()
                .id(ElementId::Name(name.clone().into()))
                .role(Role::Group)
                .aria_label(name)
                .test_support()
                .v_flex()
                .px(pt(12.))
                .py(pt(8.))
                .gap(pt(6.))
                .child(head)
                .child(line_of(l.what_must_be_true(), &fields.text, l, cx))
                .child(line_of(l.how_to_tell(), &fields.check, l, cx))
                .into_any_element()
        });
        let asked: Vec<_> = asked.collect();
        let add = small_button("add", l.add_a_requirement())
            .on_click(cx.listener(|form, _, window, cx| form.add(window, cx)));
        let off_limits = self.off_limits.read(cx);
        let off_limits = Textarea::new(off_limits.input()).aria_label(l.off_limits());
        let off_limits = FormLine::new(l.off_limits(), off_limits).hint(l.one_on_each_line());
        let lines = (asked.into_iter())
            .chain([div().px(pt(12.)).py(pt(8.)).child(add).into_any_element()])
            .chain([off_limits.into_any_element()]);
        rows(lines, cx)
    }
}

/// A field below its name, with what is wrong with it.
fn line_of(name: &'static str, lines: &Lines, l: Language, cx: &App) -> impl IntoElement + use<> {
    let lines = lines.read(cx);
    let problem = lines.problem().map(|problem| l.complaint(problem));
    div()
        .v_flex()
        .gap(pt(3.))
        .child(div().label().text_color(cx.palette().soft).child(name))
        .child(Textarea::new(lines.input()).aria_label(name))
        .children(problem.map(|problem| problem_note(problem, cx)))
}

fn field(
    text: String,
    check: impl Fn(&str) -> Result<(), Problem> + 'static,
    window: &mut Window,
    cx: &mut Context<BriefForm>,
) -> Lines {
    let lines = LiveLines::with_lines(text, "", 1..=8, move |text, _| check(text), window, cx);
    cx.observe(&lines, |_, _, cx| cx.notify()).detach();
    lines
}

fn written(lines: &Lines, cx: &App) -> String {
    lines.read(cx).input().read(cx).value().trim().to_owned()
}

impl Fields {
    fn new(requirement: &Requirement, window: &mut Window, cx: &mut Context<BriefForm>) -> Self {
        let is_there = |text: &str| match text {
            "" => Err(Problem::Missing),
            _ => Ok(()),
        };
        Self {
            text: field(requirement.text.clone(), is_there, window, cx),
            check: field(requirement.check.clone(), is_there, window, cx),
        }
    }
}

impl Render for BriefForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let write = write_button(self.is_open, l).on_click(cx.listener(|form, _, _, cx| {
            form.is_open = !form.is_open;
            cx.notify();
        }));
        let content = match self.is_open {
            true => self.to_write(l, cx),
            false => self.to_read(l, cx),
        };
        section(l.brief(), Some(write.into_any_element()), content)
    }
}
