//! Pictures of the user: those that they give an agent, each a file among those of its session that
//! goes with them, and those of the user's own.

use std::{fs, path::PathBuf};

use mia_agents::{Author, Input};
use mia_domain::{Picture, PictureId, Prompt, Refused, Session, SessionId, Words};
use mia_store::find_picture;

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

    pub fn show_picture(
        &mut self,
        session: Option<SessionId>,
        id: PictureId,
        answer: Sender<Picture>,
    ) {
        let own = || self.ledger.pictures();
        let folder = session.map_or_else(own, |session| self.pictures(session));
        self.in_background(
            move || {
                let content = find_picture(&folder, id).and_then(|file| fs::read(file).ok());
                content.and_then(Picture::new).ok_or(Refused::PictureGone)
            },
            move |_, picture| drop(answer.try_send(picture)),
        );
    }

    /// Fails if a picture is gone that the user speaks of.
    pub fn check_pictures(&self, session: SessionId, words: &Words) -> Result<(), Refused> {
        let folder = self.pictures(session);
        let mut pictures = words.pictures.iter();
        let are_there = pictures.all(|id| find_picture(&folder, *id).is_some());
        are_there.then_some(()).ok_or(Refused::PictureGone)
    }

    /// What the user has said, in the way in which the agent of the session can be told.
    pub fn users_input(&self, session: &Session, prompt: Prompt) -> Input {
        let Prompt {
            id, words, post, ..
        } = prompt;
        let folder = self.pictures(session.id);
        let pictures = words.pictures.iter();
        let wish = words.wish;
        let wish = wish.and_then(|wish| self.describe_wish(session, wish));
        let post = post.map_or(String::new(), |post| {
            format!(
                "\n\n(mia: the user has said this on the board of the mission, with the number {}. \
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
        let profile = self.agent(&session.agent.agent).map(|(_, profile)| profile);
        let capabilities = profile
            .as_ref()
            .and_then(|it| it.capabilities(session.mode));
        match capabilities.is_some_and(|it| it.takes_pictures) {
            true => input,
            false => input.with_paths(),
        }
    }

    fn pictures(&self, session: SessionId) -> PathBuf {
        self.private.join(session.to_string()).join("pictures")
    }
}
