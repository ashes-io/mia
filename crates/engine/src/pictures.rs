//! Pictures of the user: those that they give an agent, each a file among those of its session that
//! goes with them, and those of the user's own.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use mia_agents::{Author, Input};
use mia_domain::{Picture, PictureId, Prompt, Refused, Session, SessionId, Words};
use mia_store::find_picture;
use uuid::Uuid;

use crate::{core::Core, launch::Sender};

impl Core {
    pub fn keep_picture(
        &mut self,
        session: SessionId,
        id: PictureId,
        picture: Picture,
        answer: Sender<PathBuf>,
    ) {
        if let Err(refused) = self.known(session) {
            let _ = answer.try_send(Err(refused));
            return;
        }
        let folder = self.pictures(session);
        self.in_background(
            move || mia_store::keep_picture(&folder, id, &picture),
            move |_, kept| {
                let kept = kept.map_err(|error| Refused::NotWritten(error.to_string()));
                let _ = answer.try_send(kept);
            },
        );
    }

    pub fn keep_file(
        &mut self,
        session: Option<SessionId>,
        name: String,
        content: Vec<u8>,
        answer: Sender<PathBuf>,
    ) {
        if let Some(session) = session
            && let Err(refused) = self.known(session)
        {
            let _ = answer.try_send(Err(refused));
            return;
        }
        let base = match session {
            Some(session) => self.private.join(session.to_string()).join("files"),
            None => self.private.join("files"),
        };
        let folder = base.join(Uuid::now_v7().to_string());
        let clean = safe_file_name(&name);
        self.in_background(
            move || {
                fs::create_dir_all(&folder)?;
                let path = folder.join(clean);
                fs::write(&path, content)?;
                Ok(path)
            },
            move |_, kept: std::io::Result<PathBuf>| {
                let kept = kept.map_err(|error| Refused::NotWritten(error.to_string()));
                let _ = answer.try_send(kept);
            },
        );
    }

    pub fn show_picture(
        &mut self,
        session: Option<SessionId>,
        id: PictureId,
        answer: Sender<Picture>,
    ) {
        let folders = session.map(|session| self.pictures(session));
        // What the user is about to show in a session is still their own.
        let folders = folders.into_iter().chain([self.ledger.pictures()]);
        let folders: Vec<_> = folders.collect();
        self.in_background(
            move || {
                let file = folders.iter().find_map(|folder| find_picture(folder, id));
                let content = file.and_then(|file| fs::read(file).ok());
                content.and_then(Picture::new).ok_or(Refused::PictureGone)
            },
            move |_, picture| drop(answer.try_send(picture)),
        );
    }

    /// Gives a session the pictures that the user shows there. If one is gone it gets none.
    pub fn take_pictures(&self, session: SessionId, words: &Words) -> Result<(), Refused> {
        let (own, folder) = (self.ledger.pictures(), self.pictures(session));
        let pictures = words.pictures.iter();
        let missing = pictures.filter(|id| find_picture(&folder, **id).is_none());
        let found: Option<HashSet<_>> = missing.map(|id| find_picture(&own, *id)).collect();
        let found = found.ok_or(Refused::PictureGone)?;
        let shared = mia_store::share_pictures(found, &folder);
        shared.map_err(|error| Refused::NotWritten(error.to_string()))
    }

    /// What the user has said, in the way in which the agent of the session can be told.
    pub fn users_input(&self, session: &Session, prompt: Prompt) -> Input {
        let Prompt {
            id, words, post, ..
        } = prompt;
        let profile = self.agent(&session.agent.agent).map(|(_, profile)| profile);
        let capabilities = profile
            .as_ref()
            .and_then(|it| it.capabilities(session.mode));
        if let Some(line) = words.for_shell()
            && capabilities.is_some_and(|it| it.runs_commands)
        {
            return Input {
                for_shell: true,
                ..Input::new(id, line.into(), Author::User)
            };
        }
        let folder = self.pictures(session.id);
        let pictures = words.pictures.iter();
        let wish = words.wish;
        let wish = wish.and_then(|wish| self.describe_wish(session, wish));
        let post = post.map_or(String::new(), |post| {
            format!(
                "\n\n(Mia: the user has said this on the board of the mission, with the number {}. \
                 Answer there.)",
                post.0
            )
        });
        let text = words.text + &wish.unwrap_or_default() + &post;
        let input = Input {
            pictures: pictures
                .filter_map(|id| find_picture(&folder, *id))
                .collect(),
            ..Input::new(id, text, Author::User)
        };
        match capabilities.is_some_and(|it| it.takes_pictures) {
            true => input,
            false => input.with_paths(),
        }
    }

    fn pictures(&self, session: SessionId) -> PathBuf {
        self.private.join(session.to_string()).join("pictures")
    }
}

fn safe_file_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let clean: String = base
        .chars()
        .map(|c| if c == '/' || c.is_control() { '_' } else { c })
        .take(120)
        .collect();
    let trimmed = clean.trim_matches([' ', '.']);
    if trimmed.is_empty() {
        "file".into()
    } else {
        trimmed.to_owned()
    }
}
