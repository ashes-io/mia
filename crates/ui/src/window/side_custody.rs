//! Custody of the Side panel: what panels are offered for the active pane, when the panel opens
//! or closes by itself (including halted Missions), and what the user has asked of it.
//! Nothing here draws.

use mia_domain::{
    Formation, ItemState, MissionState, Role as SessionRole, Session, SessionId, Workbench,
};

use super::{desk::Panel, pane::Content};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Matter {
    content: Content,
    panel: Panel,
    halted: bool,
}

/// Authoritative in-process state and auto-open policy for the Side panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideCustody {
    panel: Panel,
    pinned_open: bool,
    opened_itself: bool,
    matter: Option<Matter>,
    wide: bool,
}

impl SideCustody {
    pub fn new(panel: Panel, pinned_open: bool) -> Self {
        Self {
            panel,
            pinned_open,
            opened_itself: false,
            matter: None,
            wide: false,
        }
    }

    pub fn remembered_panel(&self) -> Panel {
        self.panel
    }

    pub fn is_pinned_open(&self) -> bool {
        self.pinned_open
    }

    pub fn changes_session(shown: Option<Content>, workbench: &Workbench) -> Option<&Session> {
        match shown? {
            Content::Mission { mission } => {
                let landing = workbench.mission(mission)?.landing?;
                workbench.session(landing)
            }
            Content::Room { project } => workbench.changes_session_in(project),
            Content::Session(id) | Content::Page(id, _) => workbench.session(id),
        }
    }

    pub fn offered_panels(shown: Option<Content>, workbench: &Workbench) -> &'static [Panel] {
        match shown {
            Some(Content::Room { project }) => match workbench.changes_session_in(project) {
                Some(_) => &[Panel::Changes, Panel::Files],
                None => &[Panel::Files],
            },
            Some(Content::Mission { mission }) => {
                let Some(mission) = workbench.mission(mission) else {
                    return &[];
                };
                let has_landing = mission
                    .landing
                    .and_then(|id| workbench.session(id))
                    .is_some();
                match (mission.terms.formation, has_landing) {
                    (Formation::Teamwork, false) => &[Panel::Brief],
                    (Formation::Teamwork, true) => &[Panel::Brief, Panel::Changes],
                    (Formation::Workflow, false) => &[Panel::Script],
                    (Formation::Workflow, true) => &[Panel::Script, Panel::Changes],
                    (_, false) => &[Panel::Items],
                    (_, true) => &[Panel::Items, Panel::Changes],
                }
            }
            Some(Content::Session(id) | Content::Page(id, _)) => {
                workbench.session(id).map_or(&[], Panel::of)
            }
            None => &[],
        }
    }

    pub fn shown(
        &self,
        active: Option<Content>,
        covers_side: bool,
        workbench: &Workbench,
    ) -> Option<Panel> {
        let open = self.pinned_open || (self.opened_itself && !covers_side);
        let offered = Self::offered_panels(active, workbench);
        let last = offered.iter().find(|panel| **panel == self.panel);
        last.or(offered.first()).copied().filter(|_| open)
    }

    pub fn open(&mut self, panel: Panel) {
        self.panel = panel;
        self.pinned_open = true;
        self.opened_itself = false;
    }

    pub fn toggle(&mut self, active: Option<Content>, covers_side: bool, workbench: &Workbench) {
        self.pinned_open = self.shown(active, covers_side, workbench).is_none();
        self.opened_itself = false;
        self.wide = false;
    }

    pub fn is_wide(
        &self,
        active: Option<Content>,
        covers_side: bool,
        workbench: &Workbench,
    ) -> bool {
        self.wide && self.shown(active, covers_side, workbench).is_some()
    }

    pub fn toggle_wide(&mut self) {
        self.wide = !self.wide;
    }

    pub fn set_wide(&mut self, wide: bool) -> bool {
        if self.wide != wide {
            self.wide = wide;
            true
        } else {
            false
        }
    }

    pub fn mind(
        &mut self,
        active: Option<Content>,
        is_alone: bool,
        workbench: &Workbench,
        has_browser_pages: impl Fn(SessionId) -> bool,
    ) {
        let next = active
            .filter(|_| is_alone)
            .and_then(|content| matter_for(content, workbench, has_browser_pages));
        if next == self.matter {
            return;
        }
        let prev = std::mem::replace(&mut self.matter, next);
        match (prev, next) {
            (_, None) => self.opened_itself = false,
            (Some(old), Some(now))
                if old.content == now.content
                    && old.panel == now.panel
                    && old.halted
                    && !now.halted => {}
            (_, Some(now)) => {
                if !self.pinned_open {
                    self.panel = now.panel;
                    self.opened_itself = true;
                }
            }
        }
    }
}

fn matter_for(
    content: Content,
    workbench: &Workbench,
    has_browser_pages: impl Fn(SessionId) -> bool,
) -> Option<Matter> {
    match content {
        Content::Session(id) => {
            let session = workbench.session(id)?;
            let panel = if session_items_matter(workbench, session) {
                Panel::Items
            } else if session.is_undecided() {
                Panel::Changes
            } else if has_browser_pages(session.id) {
                Panel::Browser
            } else {
                return None;
            };
            Some(Matter {
                content,
                panel,
                halted: false,
            })
        }
        Content::Mission { mission } => {
            let mission = workbench.mission(mission)?;
            let halted = mission.standstill().is_some()
                || matches!(mission.state(), MissionState::Stopped(_));
            let undecided_landing = mission
                .landing
                .and_then(|landing| workbench.session(landing))
                .is_some_and(Session::is_undecided);
            let panel = if undecided_landing {
                Panel::Changes
            } else if halted {
                match mission.terms.formation {
                    Formation::Teamwork => Panel::Brief,
                    Formation::Workflow => Panel::Script,
                    Formation::Orchestrator | Formation::Swarm => Panel::Items,
                }
            } else {
                match mission.terms.formation {
                    Formation::Swarm => Panel::Items,
                    Formation::Teamwork if mission.terms.brief.is_some() => Panel::Brief,
                    Formation::Workflow if mission.terms.script.is_some() => Panel::Script,
                    _ => return None,
                }
            };
            Some(Matter {
                content,
                panel,
                halted,
            })
        }
        Content::Page(..) | Content::Room { .. } => None,
    }
}

fn session_items_matter(workbench: &Workbench, session: &Session) -> bool {
    if matches!(session.role, SessionRole::Home(_)) {
        return true;
    }
    session
        .item()
        .and_then(|item| workbench.item(item))
        .is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_)))
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use mia_domain::{
        AgentChoice, AgentId, Bot, CommitId, Decision, Extent, Formation, Hurdle, Item, Landing,
        LandingState, Mission, MissionLimits, PermissionMode, Portrait, Project, Role, Selection,
        Session, Space, Terms, Verdict, Workbench, Worktree,
    };
    use uuid::Uuid;

    use super::*;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_700_000_000 + seconds).unwrap()
    }

    fn agent() -> AgentChoice {
        AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        }
    }

    fn worktree() -> Worktree {
        Worktree {
            repository: "/work/shop-web/.git".into(),
            path: "/data/worktrees/shop-web/coupons".into(),
            folder: "/data/worktrees/shop-web/coupons".into(),
            branch: "mia/coupons".into(),
            start: CommitId("0123abc".into()),
            target: Some("main".into()),
            left_out: 0,
        }
    }

    fn mission_with(
        n: u128,
        space: Space,
        goal: mia_domain::ItemId,
        formation: Formation,
    ) -> Mission {
        Mission::new(
            id(n),
            space,
            id(101),
            Terms {
                goal,
                formation,
                limits: MissionLimits::default(),
                duties: Vec::new(),
                team: None,
                brief: None,
                script: None,
                args: Default::default(),
            },
            worktree(),
            at(1),
        )
    }

    #[test]
    fn offered_panels_and_changes_session_match_room_mission_formations_and_botless_sessions() {
        let proj = Project {
            id: id(1),
            name: "shop-web".into(),
            path: "/work/shop-web".into(),
            trusted: true,
            leftovers: Vec::new(),
            lasting_logins: false,
        };
        let space = Space::in_project(id(10), proj.id);
        let direct = Session::new(id(100), Role::Direct, agent(), at(0));
        let home = Session::new(id(101), Role::Home(space), agent(), at(0));
        let mut landed = Session::new(
            id(102),
            Role::Worker {
                space,
                item: None,
                parent: None,
            },
            agent(),
            at(0),
        );
        landed.project = Some(proj.id);
        landed.worktree = Some(worktree());

        let mut direct_in_project = Session::new(id(103), Role::Direct, agent(), at(0));
        direct_in_project.project = Some(proj.id);

        let goal = Item::new(id(50), 1, "Goal".into(), String::new(), space, at(0));
        let teamwork = mission_with(60, space, goal.id, Formation::Teamwork);
        let mut workflow_landed = mission_with(61, space, goal.id, Formation::Workflow);
        workflow_landed.landing = Some(landed.id);

        let wb = Workbench {
            projects: vec![proj.clone()],
            sessions: vec![
                direct.clone(),
                home.clone(),
                landed.clone(),
                direct_in_project.clone(),
            ],
            items: vec![goal],
            missions: vec![teamwork.clone(), workflow_landed.clone()],
            ..Workbench::default()
        };

        assert_eq!(
            SideCustody::offered_panels(Some(Content::Session(direct.id)), &wb),
            &[Panel::Changes, Panel::Browser]
        );
        assert_eq!(
            SideCustody::offered_panels(Some(Content::Session(direct_in_project.id)), &wb),
            &[Panel::Changes, Panel::Files, Panel::Browser]
        );
        assert_eq!(
            SideCustody::offered_panels(Some(Content::Session(home.id)), &wb),
            &[Panel::Items, Panel::Changes, Panel::Files, Panel::Browser]
        );
        assert_eq!(
            SideCustody::offered_panels(
                Some(Content::Mission {
                    mission: teamwork.id
                }),
                &wb
            ),
            &[Panel::Brief]
        );
        assert_eq!(
            SideCustody::offered_panels(
                Some(Content::Mission {
                    mission: workflow_landed.id
                }),
                &wb
            ),
            &[Panel::Script, Panel::Changes]
        );
        assert_eq!(
            SideCustody::offered_panels(Some(Content::Room { project: proj.id }), &wb),
            &[Panel::Changes, Panel::Files]
        );
        let mut wb_no_changes = wb.clone();
        wb_no_changes.sessions.retain(|s| s.id != landed.id);
        assert_eq!(
            SideCustody::offered_panels(Some(Content::Room { project: proj.id }), &wb_no_changes),
            &[Panel::Files]
        );
        assert_eq!(
            SideCustody::changes_session(
                Some(Content::Mission {
                    mission: workflow_landed.id
                }),
                &wb
            )
            .map(|s| s.id),
            Some(landed.id)
        );
        assert_eq!(
            SideCustody::changes_session(Some(Content::Room { project: proj.id }), &wb)
                .map(|s| s.id),
            Some(landed.id)
        );
    }

    #[test]
    fn opens_itself_for_session_matters_and_respects_user_close_covering_and_pinned_open() {
        let space = Space::without_project(id(10));
        let mut item = Item::new(id(50), 1, "Merge".into(), String::new(), space, at(0));
        item.ask(
            Decision {
                question: "Merge now?".into(),
                ..Decision::default()
            },
            at(1),
        )
        .unwrap();

        let idle_worker = Session::new(
            id(1),
            Role::Worker {
                space,
                item: None,
                parent: None,
            },
            agent(),
            at(0),
        );
        let needs_you_worker = Session::new(
            id(2),
            Role::Worker {
                space,
                item: Some(item.id),
                parent: None,
            },
            agent(),
            at(0),
        );
        let mut undecided_direct = Session::new(id(3), Role::Direct, agent(), at(0));
        undecided_direct.verdict = Some(Verdict::Succeeded);
        undecided_direct.landing = Some(Landing {
            state: LandingState::Undecided,
            ..Landing::new(Extent::default(), at(2))
        });
        let browsing_direct = Session::new(id(4), Role::Direct, agent(), at(0));

        let wb = Workbench {
            bots: vec![Bot {
                id: id(10),
                name: "Celia".into(),
                position: String::new(),
                job: String::new(),
                portrait: Portrait::for_new_bot(None, &[]),
                agent: agent(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
                paused_in: Default::default(),
                browser: true,
                template: None,
            }],
            sessions: vec![
                idle_worker.clone(),
                needs_you_worker.clone(),
                undecided_direct.clone(),
                browsing_direct.clone(),
            ],
            items: vec![item],
            ..Workbench::default()
        };
        let has_pages = |sid| sid == browsing_direct.id;

        let mut side = SideCustody::new(Panel::Items, false);
        let c1 = Some(Content::Session(idle_worker.id));
        let c2 = Some(Content::Session(needs_you_worker.id));
        let c3 = Some(Content::Session(undecided_direct.id));
        let c4 = Some(Content::Session(browsing_direct.id));

        side.mind(c1, true, &wb, has_pages);
        assert_eq!(side.shown(c1, false, &wb), None);

        // Auto-opens Items for NeedsYou item, hides when covering, closes when switching back to idle.
        side.mind(c2, true, &wb, has_pages);
        assert_eq!(side.shown(c2, false, &wb), Some(Panel::Items));
        assert_eq!(side.shown(c2, true, &wb), None);

        // Closed by the user, does not reopen for the same matter.
        side.toggle(c2, false, &wb);
        side.mind(c2, true, &wb, has_pages);
        assert_eq!(side.shown(c2, false, &wb), None);

        // Undecided changes and live browser pages auto-open their respective panels when alone,
        // and never auto-open when multiple panes are open.
        side.mind(c3, false, &wb, has_pages);
        assert_eq!(side.shown(c3, false, &wb), None);
        side.mind(c3, true, &wb, has_pages);
        assert_eq!(side.shown(c3, false, &wb), Some(Panel::Changes));

        side.mind(c4, true, &wb, has_pages);
        assert_eq!(side.shown(c4, false, &wb), Some(Panel::Browser));

        side.mind(c1, true, &wb, has_pages);
        assert_eq!(side.shown(c1, false, &wb), None);

        // User-pinned panel stays open across panes and resets wide mode on toggle.
        side.open(Panel::Files);
        side.toggle_wide();
        assert!(side.is_wide(c1, false, &wb));
        assert_eq!(side.shown(c1, false, &wb), Some(Panel::Files));
        side.toggle(c1, false, &wb);
        assert!(!side.is_wide(c1, false, &wb));
        assert_eq!(side.shown(c1, false, &wb), None);
    }

    #[test]
    fn auto_opens_for_halted_missions_across_formations_without_reopening_when_dismissed_or_resumed()
     {
        let space = Space::without_project(id(10));
        let goal = Item::new(id(50), 1, "Goal".into(), String::new(), space, at(0));

        // 1. Orchestrator mission normally keeps Side panel closed, auto-opens on halt without
        // pinning `side_open`, and closes itself once the halt clears.
        let orchestrator = mission_with(70, space, goal.id, Formation::Orchestrator);
        let content_orch = Some(Content::Mission {
            mission: orchestrator.id,
        });
        let mut wb = Workbench {
            items: vec![goal.clone()],
            missions: vec![orchestrator.clone()],
            ..Workbench::default()
        };

        let mut side = SideCustody::new(Panel::Items, false);
        side.mind(content_orch, true, &wb, |_| false);
        assert_eq!(side.shown(content_orch, false, &wb), None);

        wb.missions[0].meet(Hurdle::DiskFull, at(5));
        side.mind(content_orch, true, &wb, |_| false);
        assert_eq!(side.shown(content_orch, false, &wb), Some(Panel::Items));
        assert!(
            !side.is_pinned_open(),
            "auto-opening for a halt must not permanently pin Memory::side_open"
        );

        // Resuming the Orchestrator mission clears the halt and closes the auto-opened panel.
        wb.missions[0] = orchestrator.clone();
        side.mind(content_orch, true, &wb, |_| false);
        assert_eq!(side.shown(content_orch, false, &wb), None);

        // 2. Swarm mission: if user closed the panel while running, halting re-opens it once;
        // if user closes it while halted, subsequent updates or resuming do not pop it back open.
        let swarm = mission_with(71, space, goal.id, Formation::Swarm);
        let content_swarm = Some(Content::Mission { mission: swarm.id });
        wb.missions = vec![swarm.clone()];

        side.mind(content_swarm, true, &wb, |_| false);
        assert_eq!(side.shown(content_swarm, false, &wb), Some(Panel::Items));
        side.toggle(content_swarm, false, &wb);
        assert_eq!(side.shown(content_swarm, false, &wb), None);

        // Transition from running -> halted re-opens Items!
        wb.missions[0].lack_judge(at(8));
        side.mind(content_swarm, true, &wb, |_| false);
        assert_eq!(side.shown(content_swarm, false, &wb), Some(Panel::Items));

        // User closes it while halted -> stays closed across another standstill AND on resume!
        side.toggle(content_swarm, false, &wb);
        wb.missions[0].meet(Hurdle::DiskFull, at(9));
        side.mind(content_swarm, true, &wb, |_| false);
        assert_eq!(side.shown(content_swarm, false, &wb), None);

        wb.missions[0] = swarm;
        side.mind(content_swarm, true, &wb, |_| false);
        assert_eq!(side.shown(content_swarm, false, &wb), None);

        // 3. Halted Teamwork (even before brief is approved) and halted Workflow open Brief / Script.
        let mut halted_teamwork = mission_with(72, space, goal.id, Formation::Teamwork);
        halted_teamwork.stop(at(10));
        let content_tw = Some(Content::Mission {
            mission: halted_teamwork.id,
        });
        wb.missions = vec![halted_teamwork];
        side.mind(content_tw, true, &wb, |_| false);
        assert_eq!(side.shown(content_tw, false, &wb), Some(Panel::Brief));
    }
}
