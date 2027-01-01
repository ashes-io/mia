//! The agents that mia can run, as the window hears of them.

use mia_domain::*;

#[derive(Clone)]
pub struct Cast {
    pub profile: Profile,
    pub found: Result<Installation, Obstacle>,
    pub models: Result<Vec<ModelSpec>, Refused>,
}

/// An agent that the user has added.
pub fn added(agent: &CustomAgent) -> Profile {
    let is_chat = agent.mode == Mode::Chat;
    let capabilities = |permissions| Capabilities {
        permissions,
        keeps_drafts: true,
        takes_settings: true,
        reports_usage: false,
        has_tools: true,
        takes_pictures: is_chat,
        marks_files: false,
        runs_commands: false,
    };
    let permissions = vec![PermissionMode::Ask, PermissionMode::FullAccess];
    Profile {
        id: agent.id.clone(),
        name: agent.name.clone(),
        tile: AgentTile {
            letter: 'O',
            color: TileColor::Graphite,
        },
        program: agent.program.clone(),
        needs: None,
        guide: None,
        chat: is_chat.then(|| capabilities(permissions)),
        terminal: (!is_chat).then(|| capabilities(Vec::new())),
    }
}

/// Two agents that the user has, and one that is missing.
pub fn cast() -> Vec<Cast> {
    let agent = |id: &str, name: &str, (letter, color), version, terminal: bool, models| {
        let tile = AgentTile { letter, color };
        let all = Capabilities {
            permissions: vec![
                PermissionMode::Ask,
                PermissionMode::AcceptEdits,
                PermissionMode::FullAccess,
            ],
            keeps_drafts: true,
            takes_settings: true,
            reports_usage: true,
            has_tools: true,
            takes_pictures: true,
            marks_files: id == "claude",
            runs_commands: true,
        };
        Cast {
            profile: Profile {
                id: AgentId(id.into()),
                name: name.into(),
                tile,
                program: id.into(),
                needs: Some(Version(0, 1, 0)),
                guide: Some(format!("https://example.com/{id}")),
                terminal: terminal.then(|| all.clone()),
                chat: Some(all),
            },
            found: Ok(Installation {
                program: format!("/usr/bin/{id}").into(),
                version: Some(version),
            }),
            models: Ok(models),
        }
    };
    let effort = |levels: &[&str]| OptionSpec {
        id: "effort".into(),
        label: "Effort".into(),
        kind: OptionKind::Choice(levels.iter().map(|level| choice(level)).collect()),
        default: None,
        sets_effort: true,
    };
    let fast = OptionSpec {
        id: "fast".into(),
        label: "Fast mode".into(),
        kind: OptionKind::Switch,
        default: None,
        sets_effort: false,
    };
    let levels = effort(&["low", "medium", "high", "max"]);
    let mut pi = agent(
        "pi",
        "Pi",
        ('π', TileColor::Violet),
        Version(1, 11, 0),
        false,
        Vec::new(),
    );
    pi.found = Err(Obstacle::NotInstalled("pi".into()));
    pi.models = Err(Obstacle::NotInstalled("pi".into()).into());
    vec![
        agent(
            "claude",
            "Claude Code",
            ('C', TileColor::Orange),
            Version(2, 1, 357),
            true,
            vec![
                model("opus", "Opus", vec![levels.clone(), fast]),
                model("sonnet", "Sonnet", vec![levels]),
                model("haiku", "Haiku", vec![]),
            ],
        ),
        agent(
            "codex",
            "Codex",
            ('X', TileColor::Graphite),
            Version(0, 180, 0),
            true,
            vec![model("gpt", "GPT", vec![effort(&["low", "high"])])],
        ),
        pi,
    ]
}

fn choice(level: &str) -> Choice {
    Choice {
        value: level.into(),
        label: level.into(),
    }
}

fn model(id: &str, name: &str, options: Vec<OptionSpec>) -> ModelSpec {
    ModelSpec {
        id: id.into(),
        name: name.into(),
        context_window: None,
        output_limit: None,
        options: Some(options),
    }
}
