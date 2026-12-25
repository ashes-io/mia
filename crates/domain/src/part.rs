use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{Gate, Item, ItemId, MissionId, Scope, SessionId, Workbench, any_path};

/// What an item is in the plan of a mission.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub mission: MissionId,
    /// The items that have to be closed before anybody begins with this one.
    after: Vec<ItemId>,
    /// The files and folders that only this item changes, starting from the project's folder. An
    /// empty path is all of it.
    #[serde(with = "any_path::list")]
    owns: Vec<PathBuf>,
    /// What the work on it has to pass before mia joins it to the branch of the mission. Items
    /// that were stored before there were gates have none.
    #[serde(default)]
    pub gate: Gate,
    #[serde(default)]
    pub scope: Scope,
    /// The member whose work for it was last joined to the branch of the mission.
    #[serde(default)]
    pub built_by: Option<SessionId>,
    /// The files that were changed when its work was last joined.
    #[serde(default, with = "any_path::list")]
    pub changed: Vec<PathBuf>,
    /// Whether it was still open when the mission ended.
    #[serde(default)]
    pub left_open: bool,
}

/// Why an item cannot be what somebody wants it to be in a mission.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PartError {
    #[error("`{}` is not a path inside the project", .0.display())]
    Outside(PathBuf),
    #[error(
        "`{}` belongs to #{number}, which is open and comes neither before nor after this item",
        .path.display()
    )]
    Owned { path: PathBuf, number: u32 },
    #[error(
        "`{}` belongs to #{} and to #{}, so one of them has to come after the other",
        .path.display(), .numbers[0], .numbers[1]
    )]
    Shared { path: PathBuf, numbers: [u32; 2] },
    #[error("an item can only come after others of its mission")]
    NotInMission,
    #[error("the item would come after itself")]
    AfterItself,
    #[error("nobody with the duty `{0}` judges the work of others")]
    NoJudge(String),
}

impl Part {
    /// The paths may be written in any way, as long as they stay inside the project.
    pub fn new(
        mission: MissionId,
        after: Vec<ItemId>,
        owns: impl IntoIterator<Item = PathBuf>,
        gate: Gate,
    ) -> Result<Self, PartError> {
        let owns = owns
            .into_iter()
            .map(|path| inside(&path).ok_or(PartError::Outside(path)))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            mission,
            after,
            owns,
            gate,
            scope: Scope::default(),
            built_by: None,
            changed: Vec::new(),
            left_open: false,
        })
    }

    /// A milestone of a mission, or its goal. Nobody works on that itself, so it owns nothing.
    pub fn whole(mission: MissionId, scope: Scope, after: Vec<ItemId>, gate: Gate) -> Self {
        Self {
            mission,
            after,
            owns: Vec::new(),
            gate,
            scope,
            built_by: None,
            changed: Vec::new(),
            left_open: false,
        }
    }

    /// Records who built what was just joined to the branch of the mission, and which files it
    /// touched.
    pub fn note_joined(&mut self, worker: SessionId, changed: Vec<PathBuf>) {
        self.built_by = Some(worker);
        self.changed = changed;
        self.left_open = false;
    }

    pub fn after(&self) -> &[ItemId] {
        &self.after
    }

    pub fn owns(&self) -> &[PathBuf] {
        &self.owns
    }
}

/// The path without detours. `None` if it may lead out of the project.
fn inside(path: &Path) -> Option<PathBuf> {
    let parts = path.components().filter(|part| *part != Component::CurDir);
    parts
        .map(|part| matches!(part, Component::Normal(_)).then_some(part))
        .collect()
}

/// What the items of a mission are in it.
type Plan<'a> = HashMap<ItemId, &'a Part>;

/// All that comes before an item, directly or through others.
fn all_before(plan: &Plan, item: ItemId) -> HashSet<ItemId> {
    let mut all = HashSet::new();
    let mut open = vec![item];
    while let Some(next) = open.pop() {
        let before = plan.get(&next).into_iter().flat_map(|part| part.after());
        open.extend(before.filter(|id| all.insert(**id)));
    }
    all
}

impl Workbench {
    /// Whether an item can be this part of its mission as things are now. Two open items own the
    /// same path, or one inside the other, only if one of them comes after the other.
    pub fn check_part(&self, item: ItemId, part: &Part) -> Result<(), PartError> {
        let mut plan = self.plan(part.mission);
        plan.insert(item, part);
        if !part.after.iter().all(|before| plan.contains_key(before)) {
            return Err(PartError::NotInMission);
        }
        if all_before(&plan, item).contains(&item) {
            return Err(PartError::AfterItself);
        }
        if let Some((path, number)) = self.shared_path(&plan, item) {
            return Err(PartError::Owned { path, number });
        }
        // Others may have come one after the other only through this item.
        let mut others = self.parts_of(part.mission).filter(|it| !it.is_closed());
        let shared = others.find_map(|other| {
            let (path, number) = self.shared_path(&plan, other.id)?;
            let numbers = [other.number, number];
            Some(PartError::Shared { path, numbers })
        });
        shared.map_or(Ok(()), Err)
    }

    /// A path of an item in the plan that somebody could change at the same time, and the number
    /// of the open item to which it belongs as well.
    fn shared_path(&self, plan: &Plan, item: ItemId) -> Option<(PathBuf, u32)> {
        let part = plan.get(&item)?;
        let mut others = self.parts_of(part.mission);
        others.find_map(|other| {
            let theirs = plan.get(&other.id)?.owns();
            let is_shared = |own: &&PathBuf| {
                let mut theirs = theirs.iter();
                theirs.any(|path| own.starts_with(path) || path.starts_with(own))
            };
            let path = part.owns.iter().find(is_shared)?;
            let is_free = other.id == item
                || other.is_closed()
                || all_before(plan, item).contains(&other.id)
                || all_before(plan, other.id).contains(&item);
            (!is_free).then(|| (path.clone(), other.number))
        })
    }

    /// The items of a mission, without the one that stands for all of it.
    pub fn parts_of(&self, mission: MissionId) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |item| {
            let part = item.part.as_ref();
            part.is_some_and(|part| part.mission == mission && part.scope != Scope::Goal)
        })
    }

    fn plan(&self, mission: MissionId) -> Plan<'_> {
        let items = self.parts_of(mission);
        items
            .filter_map(|item| Some((item.id, item.part.as_ref()?)))
            .collect()
    }

    /// The items that have to be closed before anybody begins with this one, directly or through
    /// others. One that was canceled is in nobody's way, but what comes before it still is.
    pub fn still_before(&self, item: &Item) -> impl Iterator<Item = &Item> {
        let part = item.part.as_ref();
        let before = part.map(|part| all_before(&self.plan(part.mission), item.id));
        let before = before.unwrap_or_default();
        let items = self.items.iter();
        items.filter(move |item| before.contains(&item.id) && !item.is_closed())
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use uuid::Uuid;

    use super::*;
    use crate::Space;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn part(mission: u128, after: &[u128], owns: &[&str]) -> Part {
        let after = after.iter().map(|n| id(*n)).collect();
        Part::new(
            id(mission),
            after,
            owns.iter().map(PathBuf::from),
            Gate::new([]),
        )
        .unwrap()
    }

    /// An item with the number `n`.
    fn item(n: u32, part: Part) -> Item {
        let owner = Space::without_project(id(1));
        let (id, now) = (id(n.into()), Timestamp::UNIX_EPOCH);
        let mut item = Item::new(id, n, String::new(), String::new(), owner, now);
        item.part = Some(part);
        item
    }

    fn planned(items: Vec<Item>) -> Workbench {
        Workbench {
            items,
            ..Workbench::default()
        }
    }

    #[test]
    fn paths_stay_inside_the_project() {
        let owned = part(1, &[], &["./src//codec/", ".", "docs/a.md"]);
        assert_eq!(owned.owns(), ["src/codec", "", "docs/a.md"].map(Path::new));
        for path in ["/etc", "../other", "src/../../other", "src/.."] {
            let refused = Part::new(id(1), Vec::new(), [path.into()], Gate::new([]));
            assert_eq!(refused, Err(PartError::Outside(path.into())));
        }
    }

    #[test]
    fn two_open_items_of_a_mission_never_own_the_same_path_or_one_inside_the_other() {
        let mut workbench = planned(vec![item(1, part(1, &[], &["src/codec", "README.md"]))]);
        let check = |workbench: &Workbench, mission, path: &str| {
            workbench.check_part(id(2), &part(mission, &[], &["docs", path]))
        };
        for path in ["src/codec", "src", "src/codec/h264.rs", "."] {
            let owned = PartError::Owned {
                path: part(1, &[], &[path]).owns[0].clone(),
                number: 1,
            };
            assert_eq!(check(&workbench, 1, path), Err(owned), "{path}");
        }
        for path in ["src/codecs", "src/lib.rs", "tests/src/codec"] {
            assert_eq!(check(&workbench, 1, path), Ok(()), "{path}");
        }
        assert_eq!(check(&workbench, 2, "src/codec"), Ok(()));
        let own = part(1, &[], &["src"]);
        assert_eq!(workbench.check_part(id(1), &own), Ok(()));

        let now = Timestamp::UNIX_EPOCH;
        workbench.items[0].finish(0, now).unwrap();
        assert_eq!(check(&workbench, 1, "src/codec"), Ok(()));
    }

    #[test]
    fn items_that_come_one_after_the_other_may_own_the_same_path() {
        let mut workbench = planned(vec![
            item(1, part(1, &[], &["src"])),
            item(2, part(1, &[1], &[])),
            item(3, part(1, &[2], &["src/lib.rs"])),
        ]);
        let check = |workbench: &Workbench, item, after: &[u128], owns: &[&str]| {
            workbench.check_part(id(item), &part(1, after, owns))
        };
        let owned = |path: &str, number| {
            let path = path.into();
            Err(PartError::Owned { path, number })
        };
        assert_eq!(check(&workbench, 1, &[], &["src"]), Ok(()));
        assert_eq!(check(&workbench, 4, &[3], &["src"]), Ok(()));
        assert_eq!(check(&workbench, 4, &[1], &["src"]), owned("src", 3));
        assert_eq!(check(&workbench, 3, &[], &["src/a"]), owned("src/a", 1));

        // Without the second between them, the first and the third are open at the same time.
        let shared = PartError::Shared {
            path: "src".into(),
            numbers: [1, 3],
        };
        assert_eq!(check(&workbench, 2, &[], &[]), Err(shared));
        workbench.items[0].finish(0, Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!(check(&workbench, 2, &[], &[]), Ok(()));
    }

    #[test]
    fn an_item_comes_only_after_others_of_its_mission_and_never_after_itself() {
        let workbench = planned(vec![
            item(1, part(1, &[], &[])),
            item(2, part(1, &[1], &[])),
            item(3, part(1, &[1, 2], &[])),
            item(4, part(2, &[], &[])),
        ]);
        let check = |item, after: &[u128]| workbench.check_part(id(item), &part(1, after, &[]));
        assert_eq!(check(5, &[1, 2, 3]), Ok(()));
        assert_eq!(check(5, &[4]), Err(PartError::NotInMission));
        assert_eq!(check(5, &[9]), Err(PartError::NotInMission));
        assert_eq!(check(1, &[3]), Err(PartError::AfterItself));
        assert_eq!(check(1, &[1]), Err(PartError::AfterItself));
    }

    #[test]
    fn an_item_waits_until_all_before_it_are_done_or_canceled() {
        let now = Timestamp::UNIX_EPOCH;
        let mut workbench = planned(vec![
            item(1, part(1, &[], &[])),
            item(2, part(1, &[], &[])),
            item(3, part(1, &[1, 2], &[])),
        ]);
        let before = |workbench: &Workbench| -> Vec<_> {
            let before = workbench.still_before(&workbench.items[2]);
            before.map(|item| item.number).collect()
        };
        assert_eq!(before(&workbench), [1, 2]);
        workbench.items[0].finish(0, now).unwrap();
        assert_eq!(before(&workbench), [2]);
        workbench.items[1].cancel(0, now).unwrap();
        assert!(before(&workbench).is_empty());
    }

    #[test]
    fn an_item_still_waits_for_what_comes_before_a_canceled_one() {
        let mut workbench = planned(vec![
            item(1, part(1, &[], &["src"])),
            item(2, part(1, &[1], &[])),
            item(3, part(1, &[2], &["src"])),
        ]);
        workbench.items[1].cancel(0, Timestamp::UNIX_EPOCH).unwrap();
        let mut before = workbench.still_before(&workbench.items[2]);
        assert_eq!(before.next().map(|item| item.number), Some(1));
        assert_eq!(before.next(), None);
    }
}
