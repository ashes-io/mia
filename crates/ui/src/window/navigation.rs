//! Where in the window the user is among places, settings, and Start project selection.
//! Nothing here draws.

use mia_domain::{AutomationId, BotId, ChainId, ProjectId, Workbench};

use super::{
    desk::{Page, Spot, Subject},
    pane::Content,
};

/// Authoritative in-process navigation and Start-project selection state for one window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceState {
    page: Option<Page>,
    settings: Spot,
    searching_settings: bool,
    subject: Option<Subject>,
    chain: Option<ChainId>,
    start_project: Option<ProjectId>,
    start_revision: u64,
}

impl PlaceState {
    pub fn new(page: Option<Page>, settings: Spot) -> Self {
        Self {
            page,
            settings,
            searching_settings: false,
            subject: None,
            chain: None,
            start_project: None,
            start_revision: 0,
        }
    }

    pub fn page(&self) -> Option<Page> {
        self.page
    }

    pub fn spot(&self) -> &Spot {
        &self.settings
    }

    pub fn go(&mut self, page: Page) {
        if page != Page::Settings {
            self.searching_settings = false;
        }
        if page == Page::Start {
            self.start_revision = self.start_revision.wrapping_add(1);
        }
        self.page = Some(page);
    }

    pub fn go_or_leave(&mut self, page: Page) -> bool {
        if self.page == Some(page) {
            self.show_panes();
            false
        } else {
            self.go(page);
            true
        }
    }

    pub fn show_panes(&mut self) {
        self.page = None;
        self.searching_settings = false;
    }

    pub fn open_settings(&mut self, spot: Spot) {
        self.settings = spot;
        self.searching_settings = false;
        self.page = Some(Page::Settings);
    }

    pub fn is_searching_settings(&self) -> bool {
        self.searching_settings
    }

    pub fn set_searching_settings(&mut self, searching: bool) -> bool {
        if self.searching_settings != searching {
            self.searching_settings = searching;
            true
        } else {
            false
        }
    }

    pub fn subject(&self, workbench: &Workbench) -> Option<Subject> {
        self.subject.filter(|subject| match subject {
            Subject::Automation(id) => workbench.automation(*id).is_some(),
            Subject::NewAutomation(_) => true,
        })
    }

    pub fn open_automation(&mut self, id: AutomationId) {
        self.subject = Some(Subject::Automation(id));
        self.go(Page::Automations);
    }

    pub fn begin_automation(&mut self, bot: Option<BotId>) {
        self.subject = Some(Subject::NewAutomation(bot));
        self.go(Page::Automations);
    }

    pub fn leave_automation(&mut self) {
        self.subject = None;
    }

    pub fn chain(&self) -> Option<ChainId> {
        self.chain
    }

    pub fn open_chain(&mut self, id: ChainId) {
        self.chain = Some(id);
        self.go(Page::Messages);
    }

    pub fn leave_chain(&mut self) {
        self.chain = None;
    }

    pub fn is_on_start(&self, shown: Option<Content>, is_alone: bool) -> bool {
        self.page == Some(Page::Start) || (self.page.is_none() && shown.is_none() && is_alone)
    }

    pub fn start_in(&mut self, project: ProjectId) {
        self.start_project = Some(project);
        self.go(Page::Start);
    }

    pub fn select_start_project(&mut self, project: Option<ProjectId>) -> bool {
        if self.start_project != project {
            self.start_project = project;
            true
        } else {
            false
        }
    }

    pub fn start_project(
        &self,
        workbench: &Workbench,
        shown: Option<Content>,
    ) -> Option<ProjectId> {
        let is_there = |id: &ProjectId| workbench.project(*id).is_some();
        self.start_project
            .filter(is_there)
            .or_else(|| project_of_content(shown, workbench).filter(is_there))
            .or_else(|| {
                workbench
                    .projects
                    .iter()
                    .find(|p| p.trusted)
                    .or_else(|| workbench.projects.first())
                    .map(|p| p.id)
            })
    }

    pub fn trusted_start_project(
        &self,
        workbench: &Workbench,
        shown: Option<Content>,
    ) -> Option<ProjectId> {
        self.start_project(workbench, shown)
            .filter(|&id| workbench.project(id).is_some_and(|p| p.trusted))
    }

    pub fn start_revision(&self) -> u64 {
        self.start_revision
    }

    pub fn on_workbench(&mut self, workbench: &Workbench) {
        if self
            .start_project
            .is_some_and(|id| workbench.project(id).is_none())
        {
            self.start_project = None;
        }
        if let Some(Page::Profile(bot)) = self.page
            && workbench.bot(bot).is_none()
        {
            self.page = None;
        }
        if let Some(Subject::Automation(id)) = self.subject
            && workbench.automation(id).is_none()
        {
            self.subject = None;
        }
    }
}

fn project_of_content(content: Option<Content>, workbench: &Workbench) -> Option<ProjectId> {
    match content? {
        Content::Room { project } => Some(project),
        Content::Mission { mission } => workbench.mission(mission)?.space.project,
        Content::Session(id) | Content::Page(id, _) => {
            let session = workbench.session(id)?;
            session
                .project
                .or_else(|| session.space().and_then(|space| space.project))
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use mia_domain::{AgentChoice, AgentId, Project, Role, Selection, Session, Workbench};
    use uuid::Uuid;

    use super::*;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn project(n: u128, name: &str, trusted: bool) -> Project {
        Project {
            id: id(n),
            name: name.into(),
            path: format!("/work/{name}").into(),
            trusted,
            leftovers: Vec::new(),
            lasting_logins: false,
        }
    }

    fn agent() -> AgentChoice {
        AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        }
    }

    #[test]
    fn start_project_defaults_to_active_pane_or_first_trusted_and_updates_without_ping_pong() {
        let untrusted = project(1, "draft", false);
        let shop = project(2, "shop-web", true);
        let stream = project(3, "stream-kit", true);

        let mut session_in_stream =
            Session::new(id(50), Role::Direct, agent(), Timestamp::UNIX_EPOCH);
        session_in_stream.project = Some(stream.id);

        let mut wb = Workbench {
            projects: vec![untrusted.clone(), shop.clone(), stream.clone()],
            sessions: vec![session_in_stream.clone()],
            ..Workbench::default()
        };

        let mut place = PlaceState::new(None, Spot::default());
        assert!(place.is_on_start(None, true));
        assert!(!place.is_on_start(Some(Content::Session(session_in_stream.id)), true));

        // Unset with no active pane: picks the first trusted project (skipping untrusted).
        assert_eq!(place.start_project(&wb, None), Some(shop.id));
        assert_eq!(place.trusted_start_project(&wb, None), Some(shop.id));

        // Unset with an active pane in `stream-kit`: defaults to that pane's project.
        assert_eq!(
            place.start_project(&wb, Some(Content::Session(session_in_stream.id))),
            Some(stream.id)
        );
        assert_eq!(
            place.start_project(&wb, Some(Content::Room { project: stream.id })),
            Some(stream.id)
        );

        // Selecting a project in Start or via `start_in` becomes the authoritative choice and bumps revision.
        let rev0 = place.start_revision();
        place.start_in(stream.id);
        assert_eq!(place.page(), Some(Page::Start));
        assert!(place.is_on_start(Some(Content::Room { project: shop.id }), false));
        assert!(place.start_revision() > rev0);
        assert_eq!(place.start_project(&wb, None), Some(stream.id));

        // Choosing an untrusted project in Start's dropdown reports it in `start_project` (so the
        // Trust hurdle renders) while `trusted_start_project` withholds dispatch until trusted.
        assert!(place.select_start_project(Some(untrusted.id)));
        assert!(!place.select_start_project(Some(untrusted.id)));
        assert_eq!(place.start_project(&wb, None), Some(untrusted.id));
        assert_eq!(place.trusted_start_project(&wb, None), None);

        // Removing the selected project falls back cleanly on workbench update.
        wb.projects.retain(|p| p.id != untrusted.id);
        place.on_workbench(&wb);
        assert_eq!(place.start_project(&wb, None), Some(shop.id));

        // When only an untrusted project exists, `start_project` still selects it for the Trust hurdle.
        let only_untrusted = Workbench {
            projects: vec![untrusted.clone()],
            ..Workbench::default()
        };
        let fresh = PlaceState::new(None, Spot::default());
        assert_eq!(
            fresh.start_project(&only_untrusted, None),
            Some(untrusted.id)
        );
        assert_eq!(fresh.trusted_start_project(&only_untrusted, None), None);
    }

    #[test]
    fn places_settings_automations_chains_and_removed_profiles_follow_transitions() {
        let mut place = PlaceState::new(None, Spot::Look);
        place.open_settings(Spot::Templates);
        assert_eq!(place.page(), Some(Page::Settings));
        assert_eq!(place.spot(), &Spot::Templates);
        assert!(place.set_searching_settings(true));
        assert!(place.is_searching_settings());

        // Leaving settings clears `searching_settings`.
        place.go(Page::Overview);
        assert_eq!(place.page(), Some(Page::Overview));
        assert!(!place.is_searching_settings());

        // `go_or_leave` toggles back to panes when already on that page.
        place.go_or_leave(Page::Overview);
        assert_eq!(place.page(), None);

        // Automations and chains navigate and forget removed entities.
        place.open_automation(id(90));
        assert_eq!(place.page(), Some(Page::Automations));
        assert_eq!(place.subject(&Workbench::default()), None);
        place.begin_automation(Some(id(7)));
        assert_eq!(
            place.subject(&Workbench::default()),
            Some(Subject::NewAutomation(Some(id(7))))
        );
        place.leave_automation();
        assert_eq!(place.subject(&Workbench::default()), None);

        place.open_chain(id(88));
        assert_eq!(place.page(), Some(Page::Messages));
        assert_eq!(place.chain(), Some(id(88)));
        place.leave_chain();
        assert_eq!(place.chain(), None);

        place.go(Page::Profile(id(7)));
        place.on_workbench(&Workbench::default());
        assert_eq!(place.page(), None);
    }
}
