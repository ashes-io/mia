//! Built-in and custom role templates: which specialist roles Mia spawns automatically for each
//! duty, their preferred agent and model, and custom templates of the user's own.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use gpui_kit::{
    base::{self, SelectableText},
    component::{
        Disableable as _, StyledExt as _,
        button::ButtonVariants as _,
        input::{InputEvent, InputState, Textarea},
        popover::{Popover, PopoverState},
    },
    prelude::*,
    *,
};
use mia_domain::{
    AgentChoice, BotTemplate, CustomDuty, Duty, MemoryCommand, MemoryFilter, MemoryId, MemoryKind,
    MemoryRecord, MemoryScope, MemoryTier, MissionSettings, Profile, Selection, TemplateSettings,
};
use uuid::Uuid;

use super::{
    ask_once, live_line,
    page::{Entry, Group, group, page},
    words::Problem,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, KeyboardRing as _, LiveLines,
    LiveText, STRONG, Surfaces as _, TextSize as _, agent_tile,
    bot::{change_templates, effective_templates, models_or_note, one_line, template_settings},
    button, chip, form, hint, icon_button, long_choice, main_button, model_control, pictured_chip,
    pt, radius,
    setup::words_of,
    small_button, spoken,
    team::duty_tag,
    text_field,
    window::{
        desk::{Desk, Spot},
        words::joined,
    },
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let desk = desk.clone();
    let agents = desk.read(cx).agents().clone();
    let _ = window;
    cx.new(|cx| {
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        TemplatesPage {
            desk,
            expanded: HashSet::new(),
            role_memories: HashMap::new(),
            role_inputs: HashMap::new(),
            role_tasks: HashMap::new(),
        }
    })
    .into()
}

pub fn open_new(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let draft = BotTemplate {
        id: format!("custom-{}", Uuid::now_v7()),
        position: String::new(),
        duty: Duty::Build,
        job: String::new(),
        identity: String::new(),
        agent: None,
        builtin: false,
    };
    let form = TemplateForm::new(draft, desk, |_, _| {}, window, cx);
    let desk = desk.clone();
    cx.new(|cx| {
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        NewTemplatePage { desk, form }
    })
    .into()
}

pub fn open_custom(
    template: BotTemplate,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let id = template.id.clone();
    let keep = {
        let desk = desk.clone();
        move |updated: &BotTemplate, cx: &mut App| {
            change_templates(
                &desk,
                |settings| settings.upsert_custom(updated.clone()),
                cx,
            );
        }
    };
    let form = TemplateForm::new(template, desk, keep, window, cx);
    let desk = desk.clone();
    cx.new(|cx| {
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        EditTemplatePage { desk, id, form }
    })
    .into()
}

struct TemplatesPage {
    desk: Entity<Desk>,
    expanded: HashSet<String>,
    role_memories: HashMap<String, Vec<MemoryRecord>>,
    role_inputs: HashMap<String, Entity<InputState>>,
    role_tasks: HashMap<String, Task<()>>,
}

impl TemplatesPage {
    fn toggle_identity(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.expanded.remove(id) {
            self.expanded.insert(id.to_owned());
            self.ensure_role_input(id, window, cx);
            self.load_role_memory(id, cx);
        }
        cx.notify();
    }

    fn ensure_role_input(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.role_inputs.contains_key(id) {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx));
        hint(&input, |l| l.add_memory_note(), window, cx);
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let template_id = id.to_owned();
        cx.subscribe_in(&input, window, move |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add_role_memory(&template_id, window, cx);
            }
        })
        .detach();
        self.role_inputs.insert(id.to_owned(), input);
    }

    fn load_role_memory(&mut self, id: &str, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let template_id = id.to_owned();
        let task = host.list_memory(
            MemoryFilter {
                scopes: vec![MemoryScope::Role {
                    template_id: template_id.clone(),
                    project: None,
                }],
                tier: None,
                kind: None,
                topic: None,
                include_expired: false,
                limit: 100,
            },
            cx,
        );
        let key = template_id.clone();
        self.role_tasks.insert(
            key,
            cx.spawn(async move |this, cx| {
                let records = task.await.unwrap_or_default();
                this.update(cx, |this, cx| {
                    this.role_memories.insert(template_id, records);
                    cx.notify();
                })
                .ok();
            }),
        );
    }

    fn add_role_memory(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.role_inputs.get(id).cloned() else {
            return;
        };
        let content = input.read(cx).value().trim().to_owned();
        if content.is_empty() {
            return;
        }
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let template_id = id.to_owned();
        let ordered = self.desk.update(cx, |desk, cx| {
            desk.order(
                MemoryCommand::Upsert {
                    scope: MemoryScope::Role {
                        template_id: template_id.clone(),
                        project: None,
                    },
                    tier: MemoryTier::LongTerm,
                    kind: MemoryKind::Procedural,
                    topic: None,
                    slot_key: None,
                    content,
                    citations: Vec::new(),
                    ttl_days: None,
                    pinned: false,
                },
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.load_role_memory(&template_id, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn pin_role_memory(
        &mut self,
        template_id: String,
        id: MemoryId,
        pinned: bool,
        cx: &mut Context<Self>,
    ) {
        let ordered = self.desk.update(cx, |desk, cx| {
            desk.order(MemoryCommand::Pin { id, pinned }, cx)
        });
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.load_role_memory(&template_id, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn remove_role_memory(&mut self, template_id: String, id: MemoryId, cx: &mut Context<Self>) {
        let ordered = self
            .desk
            .update(cx, |desk, cx| desk.order(MemoryCommand::Remove { id }, cx));
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.load_role_memory(&template_id, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn role_memory_box(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let input = self.role_inputs.get(id)?;
        let l = cx.language();
        let p = cx.palette();
        let records = self.role_memories.get(id);
        let mut rows = div().v_flex().gap(pt(4.));
        if let Some(records) = records {
            for (nth, rec) in records.iter().enumerate() {
                let rec_id = rec.id;
                let pinned = rec.pinned;
                let tpl_pin = id.to_owned();
                let tpl_rm = id.to_owned();
                let pin_label = if pinned {
                    l.unpin_memory()
                } else {
                    l.pin_memory()
                };
                rows = rows.child(
                    div()
                        .h_flex()
                        .gap(pt(6.))
                        .py(pt(4.))
                        .when(nth > 0, |r| r.border_t_1().border_color(p.line))
                        .child(spoken(rec.content.clone()).flex_1().min_w_0().list())
                        .child(
                            small_button(
                                ElementId::Name(format!("tpl-pin-{id}-{nth}").into()),
                                pin_label,
                            )
                            .ghost()
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.pin_role_memory(tpl_pin.clone(), rec_id, !pinned, cx);
                                },
                            )),
                        )
                        .child(
                            icon_button(
                                ElementId::Name(format!("tpl-rm-{id}-{nth}").into()),
                                Icon::Remove,
                                l.delete_it(),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.remove_role_memory(tpl_rm.clone(), rec_id, cx);
                                },
                            )),
                        ),
                );
            }
        }
        let can_add = !input.read(cx).value().trim().is_empty();
        let tpl_add = id.to_owned();
        Some(
            div()
                .id(ElementId::Name(format!("role-memory-{id}").into()))
                .test_support()
                .v_flex()
                .gap(pt(6.))
                .mt(pt(8.))
                .px(pt(10.))
                .py(pt(8.))
                .well(cx)
                .child(
                    div()
                        .v_flex()
                        .gap(pt(2.))
                        .child(spoken(l.role_memory()).label().font_weight(STRONG))
                        .child(spoken(l.what_role_memory_is()).second().text_color(p.faint)),
                )
                .child(rows)
                .child(
                    div()
                        .h_flex()
                        .gap(pt(6.))
                        .child(div().flex_1().min_w_0().child(text_field(
                            input,
                            l.add_memory_note(),
                            cx,
                        )))
                        .child(
                            small_button(
                                ElementId::Name(format!("tpl-add-memory-{id}").into()),
                                l.add(),
                            )
                            .disabled(!can_add)
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.add_role_memory(&tpl_add, window, cx);
                                },
                            )),
                        ),
                )
                .into_any_element(),
        )
    }

    fn template_row(
        &self,
        template: &BotTemplate,
        settings: &TemplateSettings,
        own_duties: &[CustomDuty],
        is_last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let id = template.id.clone();
        let is_expanded = self.expanded.contains(&id);
        let has_override = settings.agent_for(&id).is_some();

        let desk_pick = self.desk.clone();
        let id_pick = id.clone();
        let picker = agent_choice_picker(
            format!("agent-{id}"),
            &self.desk,
            template.agent.as_ref(),
            move |chosen, _, cx| {
                change_templates(
                    &desk_pick,
                    |settings| settings.set_agent(&id_pick, chosen),
                    cx,
                );
            },
            window,
            cx,
        );

        let reset = has_override.then(|| {
            let desk = self.desk.clone();
            let id = id.clone();
            let reset_label = format!("{}: {}", l.reset_to_default(), template.position);
            small_button(
                ElementId::Name(format!("reset-{id}").into()),
                l.reset_to_default(),
            )
            .accessibility_label(reset_label)
            .on_click(move |_, _, cx| {
                change_templates(&desk, |settings| settings.reset_template(&id), cx);
            })
        });

        let preview_text = match is_expanded {
            true => l.hide_identity(),
            false => l.preview_identity(),
        };
        let preview_label = format!("{preview_text}: {}", template.position);
        let id_toggle = id.clone();
        let toggle = small_button(
            ElementId::Name(format!("preview-{id}").into()),
            preview_text,
        )
        .ghost()
        .accessibility_label(preview_label)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.toggle_identity(&id_toggle, window, cx);
        }));

        let edit_custom = (!template.builtin).then(|| {
            let desk = self.desk.clone();
            let id = id.clone();
            let label = format!("{}: {}", l.change_the_text(), template.position);
            small_button(
                ElementId::Name(format!("edit-{id}").into()),
                l.change_the_text(),
            )
            .accessibility_label(label)
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| {
                    desk.open_settings(Spot::Template(id.clone()), cx)
                });
            })
        });

        let identity_box = is_expanded.then(|| {
            let text = template.identity.trim().to_owned();
            div()
                .id(ElementId::Name(format!("identity-{id}").into()))
                .role(Role::Label)
                .aria_label(text.clone())
                .test_support()
                .max_h(pt(240.))
                .overflow_y_scroll()
                .mt(pt(6.))
                .px(pt(10.))
                .py(pt(8.))
                .well(cx)
                .code()
                .child(
                    SelectableText::new(
                        ElementId::Name(format!("identity-text-{id}").into()),
                        text,
                    )
                    .in_paint_order(),
                )
        });

        let role_memory_box = is_expanded.then(|| self.role_memory_box(&id, cx)).flatten();

        div()
            .id(ElementId::Name(format!("template-{id}").into()))
            .test_support()
            .v_flex()
            .gap(pt(4.))
            .px(pt(12.))
            .py(pt(10.))
            .when(!is_last, |row| row.border_b_1().border_color(p.line))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(pt(8.))
                    .child(
                        div()
                            .h_flex()
                            .min_w_0()
                            .gap(pt(8.))
                            .child(
                                div()
                                    .list()
                                    .font_weight(STRONG)
                                    .truncate()
                                    .child(template.position.clone()),
                            )
                            .child(duty_tag(&template.duty, own_duties, cx)),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .gap(pt(6.))
                            .child(picker)
                            .children(reset)
                            .children(edit_custom)
                            .child(toggle),
                    ),
            )
            .child(spoken(template.job.clone()).second().text_color(p.soft))
            .children(identity_box)
            .children(role_memory_box)
            .into_any_element()
    }

    fn duty_group(
        &self,
        duty: &Duty,
        templates: &[BotTemplate],
        settings: &TemplateSettings,
        own_duties: &[CustomDuty],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Group> {
        let matching: Vec<_> = templates
            .iter()
            .filter(|it| it.builtin && &it.duty == duty)
            .collect();
        if matching.is_empty() {
            return None;
        }
        let l = cx.language();
        let count = matching.len();
        let rows: Vec<_> = matching
            .into_iter()
            .enumerate()
            .map(|(nth, tpl)| {
                self.template_row(tpl, settings, own_duties, nth + 1 == count, window, cx)
            })
            .collect();
        let card = div().v_flex().card(cx).children(rows);
        Some(group(l.duty(duty, own_duties), card).about(l.about_duty(duty, own_duties)))
    }
}

impl Render for TemplatesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let settings = template_settings(&self.desk, cx);
        let own_duties: Vec<CustomDuty> = self
            .desk
            .read(cx)
            .part::<MissionSettings>(MissionSettings::NAME)
            .duties;
        let all = effective_templates(&settings, l);
        let has_any_override = settings.has_overrides();

        let reset_all = {
            let desk = self.desk.clone();
            button("reset-all-templates", l.reset_all_to_default())
                .disabled(!has_any_override)
                .on_click(move |_, _, cx| {
                    change_templates(&desk, TemplateSettings::reset_defaults, cx);
                })
        };
        let add_duty = {
            let desk = self.desk.clone();
            button("add-duty", l.add_a_duty()).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::NewDuty, cx));
            })
        };
        let new_template = {
            let desk = self.desk.clone();
            main_button("new-template", l.new_template())
                .icon(Icon::Add.regular())
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.open_settings(Spot::NewTemplate, cx));
                })
        };

        let mut above = Vec::new();
        if !own_duties.is_empty() {
            let entries = own_duties.iter().map(|duty| {
                let desk = self.desk.clone();
                let id = duty.id;
                let edit = l.edit_the_duty(&duty.name);
                Entry::new(
                    ElementId::Uuid(id.into()),
                    edit,
                    duty.text.lines().next().unwrap_or_default().to_owned(),
                    move |_, _, cx| {
                        desk.update(cx, |desk, cx| desk.open_settings(Spot::Duty(id), cx));
                    },
                )
            });
            above.push(
                group(
                    l.what_the_duty_is(),
                    div().v_flex().card(cx).children(entries),
                )
                .into_any_element(),
            );
        }

        let custom: Vec<_> = all.iter().filter(|it| !it.builtin).collect();
        if !custom.is_empty() {
            let count = custom.len();
            let rows: Vec<_> = custom
                .into_iter()
                .enumerate()
                .map(|(nth, tpl)| {
                    self.template_row(tpl, &settings, &own_duties, nth + 1 == count, window, cx)
                })
                .collect();
            above.push(
                group(l.custom_templates(), div().v_flex().card(cx).children(rows))
                    .into_any_element(),
            );
        }

        let left_duties = [Duty::Lead, Duty::Explore, Duty::Build];
        let right_duties = [Duty::Review, Duty::Challenge, Duty::Audit];
        let left: Vec<_> = left_duties
            .iter()
            .filter_map(|duty| self.duty_group(duty, &all, &settings, &own_duties, window, cx))
            .collect();
        let right: Vec<_> = right_duties
            .iter()
            .filter_map(|duty| self.duty_group(duty, &all, &settings, &own_duties, window, cx))
            .collect();

        page(l.bot_templates(), l.about_bot_templates())
            .actions([
                reset_all.into_any_element(),
                add_duty.into_any_element(),
                new_template.into_any_element(),
            ])
            .above(above)
            .left(left)
            .right(right)
    }
}

struct NewTemplatePage {
    desk: Entity<Desk>,
    form: Entity<TemplateForm>,
}

impl NewTemplatePage {
    fn create(&self, cx: &mut App) {
        if !TemplateForm::insist(&self.form, cx) {
            return;
        }
        let template = self.form.read(cx).template.clone();
        change_templates(&self.desk, |settings| settings.upsert_custom(template), cx);
        self.desk
            .update(cx, |desk, cx| desk.open_settings(Spot::Templates, cx));
    }
}

impl Render for NewTemplatePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let create = main_button("create-template", l.create_template())
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        page(l.new_template(), l.about_bot_templates())
            .back(Spot::Templates, l.bot_templates(), &self.desk, cx)
            .left([group(l.custom_templates(), self.form.clone())
                .below([div().flex().justify_end().child(create)])])
    }
}

struct EditTemplatePage {
    desk: Entity<Desk>,
    id: String,
    form: Entity<TemplateForm>,
}

impl EditTemplatePage {
    fn ask_to_remove(&self, position: &str, window: &mut Window, cx: &mut App) {
        let (desk, id, position) = (self.desk.clone(), self.id.clone(), position.to_owned());
        let remove = move |_: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.open_settings(Spot::Templates, cx));
            change_templates(
                &desk,
                |settings| {
                    settings.remove_custom(&id);
                },
                cx,
            );
        };
        ask_once(
            move |l| {
                (
                    l.remove_from_mia(&position),
                    l.what_removing_a_template_does(),
                    l.remove_this(&position),
                )
            },
            remove,
            window,
            cx,
        );
    }
}

impl Render for EditTemplatePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let position = self.form.read(cx).template.position.clone();
        let remove = {
            let position = position.clone();
            button("remove", l.remove_named(&position)).on_click(
                cx.listener(move |this, _, window, cx| this.ask_to_remove(&position, window, cx)),
            )
        };
        page(position, l.about_bot_templates())
            .back(Spot::Templates, l.bot_templates(), &self.desk, cx)
            .actions([remove])
            .left([group(l.custom_templates(), self.form.clone())])
    }
}

type KeepTemplate = Box<dyn Fn(&BotTemplate, &mut App)>;

struct TemplateForm {
    desk: Entity<Desk>,
    template: BotTemplate,
    position: Entity<LiveText<Problem>>,
    job: Entity<LiveText<Problem>>,
    identity: Entity<LiveLines<Problem>>,
    keep: KeepTemplate,
}

impl TemplateForm {
    fn new(
        template: BotTemplate,
        desk: &Entity<Desk>,
        keep: impl Fn(&BotTemplate, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let desk_clone = desk.clone();
        cx.new(|cx| {
            let this = cx.entity().downgrade();
            let change = move |edit: &dyn Fn(&mut BotTemplate), cx: &mut App| {
                let apply = |form: &mut Self, cx: &mut Context<Self>| form.change(edit, cx);
                this.update(cx, apply).ok();
            };
            let (desk_pos, id, change_pos) =
                (desk_clone.clone(), template.id.clone(), change.clone());
            let use_position = move |raw: &str, cx: &mut App| {
                let name = one_line(raw);
                if name.is_empty() {
                    return Err(Problem::Missing);
                }
                let settings = template_settings(&desk_pos, cx);
                let all = effective_templates(&settings, cx.language());
                let taken = all
                    .iter()
                    .any(|it| it.id != id && it.position.to_lowercase() == name.to_lowercase());
                if taken {
                    return Err(Problem::Taken);
                }
                change_pos(&|tpl| tpl.position = name.clone(), cx);
                Ok(())
            };
            let change_job = change.clone();
            let use_job = move |raw: &str, cx: &mut App| {
                let job = one_line(raw);
                if job.is_empty() {
                    return Err(Problem::Missing);
                }
                change_job(&|tpl| tpl.job = job.clone(), cx);
                Ok(())
            };
            let use_identity = move |text: &str, cx: &mut App| {
                if text.trim().is_empty() {
                    return Err(Problem::Missing);
                }
                change(&|tpl| tpl.identity = text.to_owned(), cx);
                Ok(())
            };
            let position = LiveText::new(template.position.clone(), "", use_position, window, cx);
            hint(
                &position.read(cx).input().clone(),
                |l| l.example_of_a_position(),
                window,
                cx,
            );
            let job = LiveText::new(template.job.clone(), "", use_job, window, cx);
            hint(
                &job.read(cx).input().clone(),
                |l| l.applicable_when_hint(),
                window,
                cx,
            );
            let identity = LiveLines::with_lines(
                template.identity.clone(),
                "",
                6..=20,
                use_identity,
                window,
                cx,
            );
            hint(
                &identity.read(cx).input().clone(),
                |l| l.what_an_identity_is(),
                window,
                cx,
            );
            cx.observe(&position, |_, _, cx| cx.notify()).detach();
            cx.observe(&job, |_, _, cx| cx.notify()).detach();
            cx.observe(&identity, |_, _, cx| cx.notify()).detach();
            Self {
                desk: desk_clone,
                template,
                position,
                job,
                identity,
                keep: Box::new(keep),
            }
        })
    }

    fn change(&mut self, edit: impl FnOnce(&mut BotTemplate), cx: &mut Context<Self>) {
        let before = self.template.clone();
        edit(&mut self.template);
        if self.template != before {
            (self.keep)(&self.template, cx);
            cx.notify();
        }
    }

    fn insist(this: &Entity<Self>, cx: &mut App) -> bool {
        let (pos, job, id) = (
            this.read(cx).position.clone(),
            this.read(cx).job.clone(),
            this.read(cx).identity.clone(),
        );
        let ok_pos = pos.update(cx, LiveText::insist);
        let ok_job = job.update(cx, LiveText::insist);
        let ok_id = id.update(cx, LiveLines::insist);
        ok_pos && ok_job && ok_id
    }
}

impl Render for TemplateForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let own_duties = self
            .desk
            .read(cx)
            .part::<MissionSettings>(MissionSettings::NAME)
            .duties;
        let duties: Vec<Duty> = Duty::OWN
            .into_iter()
            .chain(own_duties.iter().map(|d| Duty::Custom(d.id)))
            .collect();
        let names: Vec<SharedString> = duties
            .iter()
            .map(|duty| l.duty(duty, &own_duties))
            .collect();
        let chosen = duties.iter().position(|it| *it == self.template.duty);
        let shown = chosen
            .map(|nth| names[nth].clone())
            .unwrap_or_else(|| l.duty(&self.template.duty, &own_duties));
        let this = cx.weak_entity();
        let duty_control = long_choice(
            "template-duty",
            shown,
            names,
            chosen,
            move |nth, _, cx| {
                let next = duties[nth].clone();
                this.update(cx, |form, cx| {
                    form.change(|tpl| tpl.duty = next.clone(), cx)
                })
                .ok();
            },
            cx,
        );

        let this_agent = cx.weak_entity();
        let agent_control = agent_choice_picker(
            "template-agent",
            &self.desk,
            self.template.agent.as_ref(),
            move |agent, _, cx| {
                this_agent
                    .update(cx, |form, cx| {
                        form.change(|tpl| tpl.agent = agent.clone(), cx);
                    })
                    .ok();
            },
            window,
            cx,
        );

        let identity_state = self.identity.read(cx);
        let identity_problem = identity_state.problem().map(|problem| l.complaint(problem));
        let identity_area = Textarea::new(identity_state.input()).aria_label(l.instructions());

        form(
            [
                live_line(l.position(), &self.position, l, cx),
                FormLine::new(l.template_duty(), duty_control),
                live_line(l.applicable_when(), &self.job, l, cx).hint(l.applicable_when_hint()),
                FormLine::new(l.preferred_agent(), agent_control),
                FormLine::new(l.instructions(), identity_area)
                    .hint(l.what_an_identity_is())
                    .problem(identity_problem),
            ],
            cx,
        )
    }
}

/// Picker for an optional `AgentChoice`: `"Default (auto-assigned)"` or a specific Agent, Model
/// and reasoning options.
fn agent_choice_picker(
    id: impl Into<ElementId>,
    desk: &Entity<Desk>,
    current: Option<&AgentChoice>,
    on_change: impl Fn(Option<AgentChoice>, &mut Window, &mut App) + 'static,
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let l = cx.language();
    let id = id.into();
    let profiles: Vec<Profile> = desk.read(cx).agents().read(cx).profiles().to_vec();
    let (tile, label): (Option<AnyElement>, SharedString) = match current {
        None => (None, l.default_auto_agent().into()),
        Some(choice) => {
            let profile = profiles.iter().find(|it| it.id == choice.agent);
            let name = profile.map_or(&choice.agent.0, |it| &it.name).to_owned();
            let tile = profile.map(|it| agent_tile(it.tile, pt(13.)).into_any_element());
            let agents = desk.read(cx).agents().clone();
            let models = agents
                .update(cx, |agents, cx| agents.models(&choice.agent, cx).cloned())
                .and_then(Result::ok)
                .unwrap_or_default();
            let chosen = words_of(&choice.selection, None, &models);
            let text = joined(std::iter::once(&name).chain(&chosen));
            (tile, text.into())
        }
    };

    let trigger = match tile {
        Some(tile) => pictured_chip(id.clone(), Some(tile), label.clone(), cx),
        None => chip(id.clone(), label.clone(), cx),
    }
    .accessibility_label(format!("{}: {label}", l.preferred_agent()))
    .child(Icon::Down.regular().size(pt(12.)).flex_none());

    let desk = desk.clone();
    let current = current.cloned();
    let on_change = Rc::new(on_change);
    Popover::new(ElementId::Name(format!("popover-{id:?}").into()))
        .anchor(Anchor::BottomRight)
        .trigger(trigger)
        .content(move |_: &mut PopoverState, window, cx| {
            let l = cx.language();
            let p = cx.palette();
            let popover = cx.entity();
            let profiles = desk.read(cx).agents().read(cx).profiles().to_vec();

            let is_auto = current.is_none();
            let on_auto = on_change.clone();
            let popover_auto = popover.clone();
            let auto_row = base::Button::new("auto-agent")
                .accessibility_label(l.default_auto_agent())
                .aria_selected(is_auto)
                .on_click(move |_, window, cx| {
                    on_auto(None, window, cx);
                    popover_auto.update(cx, |pop, cx| pop.dismiss(window, cx));
                })
                .keyboard_ring(cx)
                .h_flex()
                .w_full()
                .h(pt(28.))
                .px(pt(8.))
                .gap(pt(8.))
                .rounded(radius::CONTROL)
                .list()
                .when(is_auto, |row| row.bg(p.quiet).font_weight(STRONG))
                .hover(|row| row.bg(p.hover))
                .child(div().flex_1().text_left().child(l.default_auto_agent()));

            let agent_rows: Vec<_> = profiles
                .iter()
                .map(|profile| {
                    let is_selected = current
                        .as_ref()
                        .is_some_and(|choice| choice.agent == profile.id);
                    let agent_id = profile.id.clone();
                    let name = profile.name.clone();
                    let tile = agent_tile(profile.tile, pt(14.));
                    let on_pick = on_change.clone();
                    base::Button::new(ElementId::Name(format!("pick-{}", agent_id.0).into()))
                        .accessibility_label(name.clone())
                        .aria_selected(is_selected)
                        .on_click(move |_, window, cx| {
                            on_pick(
                                Some(AgentChoice {
                                    agent: agent_id.clone(),
                                    selection: Selection::default(),
                                }),
                                window,
                                cx,
                            );
                        })
                        .keyboard_ring(cx)
                        .h_flex()
                        .w_full()
                        .h(pt(28.))
                        .px(pt(8.))
                        .gap(pt(8.))
                        .rounded(radius::CONTROL)
                        .list()
                        .when(is_selected, |row| row.bg(p.quiet).font_weight(STRONG))
                        .hover(|row| row.bg(p.hover))
                        .child(tile)
                        .child(div().flex_1().text_left().truncate().child(name))
                })
                .collect();

            let model_section = current.as_ref().and_then(|choice| {
                let profile = profiles.iter().find(|it| it.id == choice.agent)?;
                let control = match models_or_note(&desk, profile, cx) {
                    Ok(models) => {
                        let agent_id = choice.agent.clone();
                        let on_sel = on_change.clone();
                        model_control(
                            "template-model",
                            &models,
                            &choice.selection,
                            move |selection, window, cx| {
                                on_sel(
                                    Some(AgentChoice {
                                        agent: agent_id.clone(),
                                        selection,
                                    }),
                                    window,
                                    cx,
                                );
                            },
                            window,
                            cx,
                        )
                        .into_any_element()
                    }
                    Err(note) => note,
                };
                Some(
                    div()
                        .pt(pt(8.))
                        .mt(pt(4.))
                        .border_t_1()
                        .border_color(p.line)
                        .child(control),
                )
            });

            div()
                .id("who")
                .v_flex()
                .w(pt(268.))
                .gap(pt(2.))
                .child(auto_row)
                .children(agent_rows)
                .children(model_section)
        })
        .into_any_element()
}
