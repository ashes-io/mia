//! Work that is tracked, and what the user has to decide about it.

use mia_bridge::{ItemChange, ItemUpdate, UserQuestion};
use mia_domain::{
    Act, Item, ItemCommand, ItemError, ItemId, ItemState, Party, Refused, Session, SessionId,
    Space, Words,
};

use crate::{
    core::{Core, new_id},
    tools::Told,
    workers::{awaits_decision, open_jobs},
};

impl Core {
    pub fn item_command(&mut self, command: ItemCommand) -> Result<(), Refused> {
        match command {
            ItemCommand::Create(item) => {
                self.home(item.owner)?;
                let title = item.title.trim();
                if title.is_empty() {
                    return Err(Refused::Empty);
                }
                self.add_item(item.id, item.owner, title.into(), item.done_means);
                Ok(())
            }
            ItemCommand::Begin(item) => self.begin_item(item),
            ItemCommand::Answer { item, words } => self.answer(item, words),
            ItemCommand::Finish(item) => {
                self.require_no_goal(item)?;
                self.pass(item).map(drop)
            }
            ItemCommand::Cancel(item) => {
                self.require_no_goal(item)?;
                self.cancel_item(item)
            }
            ItemCommand::Reopen(item) => {
                self.require_no_part(item)?;
                self.change_item(item, |item, _, now| {
                    item.reopen(now);
                    Ok(())
                })
            }
        }
    }

    /// Since a part of a mission was closed, others may have begun with the same files.
    fn require_no_part(&self, item: ItemId) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        let part = workbench.item(item).and_then(|item| item.part.as_ref());
        let mission = part.and_then(|part| workbench.mission(part.mission));
        match mission.is_some_and(|mission| !mission.is_over()) {
            true => Err(Refused::InMission),
            false => Ok(()),
        }
    }

    /// The goal of a mission is reached or not when that ends.
    fn require_no_goal(&self, item: ItemId) -> Result<(), Refused> {
        let mut missions = self.ledger.workbench().missions.iter();
        match missions.any(|mission| mission.terms.goal == item && !mission.is_over()) {
            true => Err(Refused::InMission),
            false => Ok(()),
        }
    }

    /// Changes an item, knowing how many of its workers are still at their job.
    fn change_item(
        &mut self,
        id: ItemId,
        change: impl FnOnce(&mut Item, usize, jiff::Timestamp) -> Result<(), ItemError>,
    ) -> Result<(), Refused> {
        let now = self.now();
        let jobs = open_jobs(self.ledger.workbench(), id);
        let item = self.ledger.edit::<Item>(id).ok_or(Refused::Gone)?;
        change(item, jobs, now)?;
        if item.is_closed() {
            self.forget_proposals(|proposal| proposal.terms.goal == id);
        }
        Ok(())
    }

    /// The owner hears of the item as the user's own words.
    pub fn begin_item(&mut self, id: ItemId) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        let item = workbench.item(id).ok_or(Refused::Gone)?;
        let target = item
            .session
            .and_then(|sid| workbench.session(sid))
            .filter(|session| !session.archived)
            .map(|session| session.id);
        let target = match target {
            Some(session) => session,
            None => self.home(item.owner)?,
        };
        self.begin_item_in(id, target)
    }

    /// Kicks off an item in a specific host session, without colliding with sibling sessions in
    /// the same space.
    pub fn begin_item_in(&mut self, id: ItemId, target: SessionId) -> Result<(), Refused> {
        let item = self.ledger.workbench().item(id).ok_or(Refused::Gone)?;
        if item.is_closed() {
            return Err(ItemError::Closed.into());
        }
        let mut words = format!("#{} {}", item.number, item.title);
        if !item.done_means.trim().is_empty() {
            words += &format!("\n\n- [ ] {}", item.done_means.trim());
        }
        self.say(target, words.into(), false)?;
        self.change_item(id, |item, _, now| item.proceed(now))
    }

    /// The user has decided. Whoever asked hears it as the user's own words.
    fn answer(&mut self, id: ItemId, words: Words) -> Result<(), Refused> {
        if words.is_empty() {
            return Err(Refused::Empty);
        }
        let workbench = self.ledger.workbench();
        let item = workbench.item(id).ok_or(Refused::Gone)?;
        let (owner, number, asker, item_session) =
            (item.owner, item.number, item.asker, item.session);
        let active_asker = asker.filter(|asker| {
            workbench
                .session(*asker)
                .is_some_and(|it| !it.archived && (it.has_open_job() || !it.is_worker()))
        });
        let superior_of_asker = asker
            .and_then(|asker| workbench.session(asker))
            .and_then(|session| workbench.superior(session))
            .and_then(|party| workbench.session_for_party(party))
            .map(|session| session.id);
        let active_item_session = item_session
            .and_then(|sid| workbench.session(sid))
            .filter(|session| !session.archived)
            .map(|session| session.id);
        let session = match active_asker.or(superior_of_asker).or(active_item_session) {
            Some(session) => session,
            None => self.home(owner)?,
        };
        // Without its pictures nothing is decided.
        self.take_pictures(session, &words)?;
        let now = self.now();
        let item = self.ledger.edit::<Item>(id).ok_or(Refused::Gone)?;
        let decision = item.decide(words.text.trim(), now)?;
        for worker in self.workers_of_item(id) {
            self.leave_to_bot(worker);
        }
        let question = decision.question.replace('\n', "\n> ");
        let text = format!("> {question}\n> (#{number})\n\n{}", words.text);
        self.add_prompt(session, Words { text, ..words }, None)?;
        Ok(())
    }

    /// An item that was only planned goes on as soon as a worker begins with it.
    pub fn begin_with_item(&mut self, worker: SessionId) {
        let now = self.now();
        let worker = self.known(worker).ok();
        let item = worker
            .filter(|worker| worker.has_open_job())
            .and_then(Session::item);
        if let Some(item) = item.and_then(|item| self.ledger.edit::<Item>(item))
            && *item.state() == ItemState::Planned
        {
            let _ = item.proceed(now);
        }
    }

    fn workers_of_item(&self, item: ItemId) -> Vec<SessionId> {
        let workers = self.ledger.workbench().workers(item);
        workers.map(|worker| worker.id).collect()
    }

    pub fn create_item(
        &mut self,
        caller: SessionId,
        space: Space,
        title: String,
        done_means: String,
    ) -> Told {
        let item = self.add_item_for(new_id(), space, Some(caller), title, done_means);
        let told = format!("This is item #{}.", item.number);
        Ok((Act::Created(item.id), told))
    }

    pub fn add_item(
        &mut self,
        id: ItemId,
        owner: Space,
        title: String,
        done_means: String,
    ) -> Item {
        self.add_item_for(id, owner, None, title, done_means)
    }

    pub fn add_item_for(
        &mut self,
        id: ItemId,
        owner: Space,
        session: Option<SessionId>,
        title: String,
        done_means: String,
    ) -> Item {
        let number = self.ledger.next_item_number();
        let mut item = Item::new(id, number, title, done_means, owner, self.now());
        item.session = session;
        self.ledger.add(item.clone());
        item
    }

    pub fn update_item(&mut self, caller: SessionId, update: ItemUpdate) -> Told {
        let ItemUpdate { item, change } = update;
        let id = self.own_item_for(caller, item)?;
        let undecided = {
            let mut workers = self.ledger.workbench().workers(id);
            workers
                .find(|worker| awaits_decision(worker))
                .map(|it| it.title.clone())
        };
        if change == ItemChange::Finish
            && let Some(name) = undecided
        {
            return Err(format!(
                "Nothing was changed: the changes of `{name}` are still in its worktree. Merge \
                 them with `merge_worker`, discard them with `discard_worker`, or ask the user \
                 with `ask_user` and `changes_of` before closing #{item}."
            ));
        }
        let ends = matches!(change, ItemChange::Finish | ItemChange::Cancel);
        if ends && self.require_no_goal(id).is_err() {
            return Err(format!(
                "Nothing was changed: #{item} is the goal of the mission that you lead. End that \
                 with `end_mission`."
            ));
        }
        let outcome = match change {
            ItemChange::Proceed => self.change_item(id, |item, _, now| {
                item.reopen(now);
                item.proceed(now)
            }),
            ItemChange::Wait { on } => self.change_item(id, |item, _, now| item.wait(on, now)),
            ItemChange::Cancel => self.cancel_item(id),
            ItemChange::Finish => match self.pass(id) {
                Ok(Some(worker)) => {
                    let name = self.name_of(Party::Worker(worker));
                    let told = format!(
                        "Mia now joins the work of `{name}` to the branch of the mission. \
                         #{item} is done as soon as that is through. If something is in the way, \
                         `{name}` sees to it and reports again."
                    );
                    return Ok((Act::Moved(id, ItemState::Done), told));
                }
                passed => passed.map(drop),
            },
        };
        match outcome {
            Ok(()) => Ok((self.moved(id)?, format!("#{item} is up to date."))),
            Err(Refused::Item(ItemError::WorkersRunning(_))) => Err(format!(
                "Nothing was changed: a worker on #{item} has not reported yet. Wait for its \
                 report, or stop it."
            )),
            Err(Refused::NotJudged) => Err(format!(
                "Nothing was changed: others judge the work on #{item} before it is joined. Once \
                 they have found nothing wrong, it is done by itself."
            )),
            Err(refused) => Err(format!("Nothing was changed: {refused}.")),
        }
    }

    fn cancel_item(&mut self, id: ItemId) -> Result<(), Refused> {
        self.change_item(id, |item, jobs, now| item.cancel(jobs, now))?;
        self.withdraw_work(id);
        Ok(())
    }

    /// Puts a question to the user, on the item that cannot go on without the answer.
    pub fn ask_user(&mut self, asker: SessionId, question: UserQuestion) -> Told {
        let UserQuestion {
            mut decision,
            item,
            changes_of,
        } = question;
        let (space, session_item) = {
            let session = self.known(asker).map_err(|error| error.to_string())?;
            let space = session.space().ok_or("only bots and workers have items")?;
            (space, session.item())
        };
        let worker = changes_of.map(|name| self.worker_with_changes(asker, &name));
        let worker = worker.transpose()?;
        if let Some((worker_id, _)) = worker {
            self.escalated_landings.insert(worker_id);
        }
        decision.changes_of = worker.map(|(worker, _)| worker);
        let item = item.or(worker.and_then(|(_, item)| item));
        let id = match (item, session_item) {
            // A worker sees no other items than its own.
            (Some(number), None) => self.open_item_for(asker, number)?,
            (_, Some(own)) => own,
            (None, None) => {
                let done = "The question is answered and dealt with.".into();
                self.add_item_for(
                    new_id(),
                    space,
                    Some(asker),
                    decision.question.clone(),
                    done,
                )
                .id
            }
        };
        let now = self.now();
        let item = self.ledger.edit::<Item>(id).ok_or("the item is gone")?;
        let number = item.number;
        if let ItemState::NeedsYou(open) = item.state() {
            return Err(format!(
                "Nothing was asked, because #{number} already waits for the answer to \"{}\". \
                 Ask again when that is there.",
                open.question
            ));
        }
        item.ask(decision, now)
            .map_err(|error| format!("Nothing was asked: {error}."))?;
        item.asker = Some(asker);
        let told = format!(
            "The user sees the question, with item #{number}. The answer will come to you as a \
             message from them. Go on with what does not depend on it, or end your turn."
        );
        Ok((self.moved(id)?, told))
    }

    /// What an agent has just done to an item.
    fn moved(&self, id: ItemId) -> Result<Act, String> {
        let item = self.ledger.workbench().item(id).ok_or("the item is gone")?;
        Ok(Act::Moved(id, item.state().clone()))
    }

    /// An item belonging to `caller`'s line of work, by the number that everyone sees.
    pub fn own_item_for(&self, caller: SessionId, number: u32) -> Result<ItemId, String> {
        let workbench = self.ledger.workbench();
        let item = workbench
            .items
            .iter()
            .find(|item| item.number == number && workbench.item_belongs_to_session(item, caller));
        item.map(|item| item.id)
            .ok_or_else(|| format!("You have no item #{number}. `overview` lists yours."))
    }

    pub fn open_item_for(&self, caller: SessionId, number: u32) -> Result<ItemId, String> {
        let id = self.own_item_for(caller, number)?;
        let item = self.ledger.workbench().item(id);
        if item.is_some_and(Item::is_closed) {
            return Err(format!(
                "Item #{number} is closed. To take it up again, set it to `in_progress` first."
            ));
        }
        Ok(id)
    }
}
