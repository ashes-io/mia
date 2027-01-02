//! What makes one workbench out of another. A small change stays small, however much there is.

use std::{borrow::Cow, collections::BTreeMap};

use mia_domain::{
    Automation, Bot, Chain, Item, Message, Mission, Post, Project, Proposal, Session, SharedList,
    Workbench,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub struct Edits<'a> {
    projects: Edited<'a, Project>,
    bots: Edited<'a, Bot>,
    sessions: Edited<'a, Session>,
    items: Edited<'a, Item>,
    chains: Edited<'a, Chain>,
    messages: Edited<'a, Message>,
    posts: Edited<'a, Post>,
    automations: Edited<'a, Automation>,
    missions: Edited<'a, Mission>,
    proposals: Edited<'a, Proposal>,
    settings: Option<Cow<'a, BTreeMap<String, Value>>>,
}

/// What makes one list out of another.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Edited<'a, T: Clone> {
    /// The places of the entries that are gone.
    gone: Vec<usize>,
    /// Entries that are different or new, with their places once the others are gone. New ones
    /// have the places after the last.
    put: Vec<(usize, Cow<'a, T>)>,
}

#[cfg(feature = "service")]
impl<'a> Edits<'a> {
    pub fn between(old: &Workbench, new: &'a Workbench) -> Self {
        Self {
            projects: Edited::between(&old.projects, &new.projects, |it| it.id),
            bots: Edited::between(&old.bots, &new.bots, |it| it.id),
            sessions: Edited::between(&old.sessions, &new.sessions, |it| it.id),
            items: Edited::between(&old.items, &new.items, |it| it.id),
            chains: Edited::between(old.chains.iter(), new.chains.iter(), |it| it.id),
            messages: Edited::between(old.messages.iter(), new.messages.iter(), |it| it.id),
            posts: Edited::between(old.posts.iter(), new.posts.iter(), |it| it.id),
            automations: Edited::between(&old.automations, &new.automations, |it| it.id),
            missions: Edited::between(&old.missions, &new.missions, |it| it.id),
            proposals: Edited::between(&old.proposals, &new.proposals, |it| it.id),
            settings: (old.settings != new.settings).then_some(Cow::Borrowed(&new.settings)),
        }
    }
}

impl Edits<'_> {
    pub fn apply(self, workbench: &mut Workbench) {
        self.projects.apply(&mut workbench.projects);
        self.bots.apply(&mut workbench.bots);
        self.sessions.apply(&mut workbench.sessions);
        self.items.apply(&mut workbench.items);
        self.chains.apply(&mut workbench.chains);
        self.messages.apply(&mut workbench.messages);
        self.posts.apply(&mut workbench.posts);
        self.automations.apply(&mut workbench.automations);
        self.missions.apply(&mut workbench.missions);
        self.proposals.apply(&mut workbench.proposals);
        if let Some(settings) = self.settings {
            workbench.settings = settings.into_owned();
        }
    }
}

#[cfg(feature = "service")]
impl<'a, T: Clone + PartialEq> Edited<'a, T> {
    /// The entries that are in both have to be in the same order.
    fn between<'b, Id: PartialEq>(
        old: impl IntoIterator<Item = &'b T>,
        new: impl IntoIterator<Item = &'a T>,
        id: impl Fn(&T) -> Id,
    ) -> Self
    where
        T: 'b,
    {
        let mut new = new.into_iter().enumerate().peekable();
        let (mut gone, mut put) = (Vec::new(), Vec::new());
        for (place, was) in old.into_iter().enumerate() {
            // What is shared is the same, and there is no need to look at it.
            let is_there = |now: &T| std::ptr::eq(now, was) || id(now) == id(was);
            match new.next_if(|(_, now)| is_there(now)) {
                Some((_, now)) if std::ptr::eq(now, was) || now == was => {}
                Some((place, now)) => put.push((place, Cow::Borrowed(now))),
                None => gone.push(place),
            }
        }
        put.extend(new.map(|(place, entry)| (place, Cow::Borrowed(entry))));
        Self { gone, put }
    }
}

impl<T: Clone> Edited<'_, T> {
    fn apply(self, list: &mut impl List<T>) {
        if !self.gone.is_empty() {
            list.remove(&self.gone);
        }
        for (place, entry) in self.put {
            list.put(place, entry.into_owned());
        }
    }
}

trait List<T> {
    /// Takes out the entries at these places, which are in order.
    fn remove(&mut self, places: &[usize]);
    /// Replaces an entry, or adds one after the last.
    fn put(&mut self, place: usize, entry: T);
}

impl<T> List<T> for Vec<T> {
    fn remove(&mut self, places: &[usize]) {
        let mut place = 0..;
        self.retain(|_| {
            places
                .binary_search(&place.next().expect("it has no end"))
                .is_err()
        });
    }

    fn put(&mut self, place: usize, entry: T) {
        match self.get_mut(place) {
            Some(it) => *it = entry,
            None => self.push(entry),
        }
    }
}

impl<T> List<T> for SharedList<T> {
    fn remove(&mut self, places: &[usize]) {
        let mut place = 0..;
        self.retain(|_| {
            places
                .binary_search(&place.next().expect("it has no end"))
                .is_err()
        });
    }

    fn put(&mut self, place: usize, entry: T) {
        self.put(place, entry);
    }
}

#[cfg(all(test, feature = "service"))]
mod tests {
    use super::*;

    /// Sends the edits to and fro, and makes the new list with them.
    fn through(old: &[(u8, &str)], new: &[(u8, &str)]) -> (Vec<usize>, Vec<usize>) {
        let own = |list: &[(u8, &str)]| -> Vec<_> {
            list.iter()
                .map(|(id, it)| (*id, (*it).to_owned()))
                .collect()
        };
        let (mut list, new) = (own(old), own(new));
        let edited = Edited::between(&list, &new, |it| it.0);
        let sent = serde_json::to_string(&edited).unwrap();
        let edited: Edited<(u8, String)> = serde_json::from_str(&sent).unwrap();
        let gone = edited.gone.clone();
        let put = edited.put.iter().map(|(place, _)| *place).collect();
        let mut shared = SharedList::from(list.clone());
        Edited::between(&list, &new, |it| it.0).apply(&mut shared);
        edited.apply(&mut list);
        assert_eq!(list, new);
        assert!(shared.iter().eq(&new));
        (gone, put)
    }

    #[test]
    fn only_what_is_different_goes_over() {
        let old = [(1, "a"), (2, "b"), (3, "c")];
        assert_eq!(through(&old, &old), (vec![], vec![]));
        assert_eq!(through(&[], &old), (vec![], vec![0, 1, 2]));
        assert_eq!(through(&old, &[]), (vec![0, 1, 2], vec![]));
        let changed = [(1, "a"), (2, "B"), (3, "c"), (4, "d")];
        assert_eq!(through(&old, &changed), (vec![], vec![1, 3]));
        let without = [(2, "b"), (3, "C"), (5, "e")];
        assert_eq!(through(&old, &without), (vec![0], vec![1, 2]));
    }

    #[test]
    fn even_another_order_comes_out_right() {
        let old = [(1, "a"), (2, "b"), (3, "c")];
        through(&old, &[(3, "c"), (2, "b"), (1, "a")]);
        through(&old, &[(4, "d"), (1, "a"), (3, "c")]);
    }
}
