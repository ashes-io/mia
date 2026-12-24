//! Work that is tracked, and what the user has to decide about it.

use mia_bridge::{ItemChange, ItemUpdate, UserQuestion};
use mia_domain::{Act, BotId, Item, ItemCommand, ItemError, ItemId, ItemState, Refused, SessionId};

use crate::{
    core::{Core, new_id},
    tools::Told,
    workers::{awaits_decision, open_jobs},
};

impl Core {
    pub fn item_command(&mut self, command: ItemCommand) -> Result<(), Refused> {
        match command {
            ItemCommand::Create(item) => {
                self.ledger
                    .workbench()
                    .bot(item.owner)
                    .ok_or(Refused::Gone)?;
                let title = item.title.trim();
                if title.is_empty() {
                    return Err(Refused::Empty);
                }
                self.add_item(item.id, item.owner, title.into(), item.done_means);
                Ok(())
            }
            ItemCommand::Begin(item) => self.begin_item(item),
            ItemCommand::Answer { item, text } => self.answer(item, &text),
            ItemCommand::Finish(item) => {
                self.change_item(item, |item, jobs, now| item.finish(jobs, now))
            }
            ItemCommand::Cancel(item) => {
                self.change_item(item, |item, jobs, now| item.cancel(jobs, now))
            }
            ItemCommand::Reopen(item) => self.change_item(item, |item, _, now| {
                item.reopen(now);
                Ok(())
            }),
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
        Ok(change(item, jobs, now)?)
    }

    /// The owner hears of the item as the user's own words.
    fn begin_item(&mut self, id: ItemId) -> Result<(), Refused> {
        let item = self.ledger.workbench().item(id).ok_or(Refused::Gone)?;
        if item.is_closed() {
            return Err(ItemError::Closed.into());
        }
        let mut words = format!("#{} {}", item.number, item.title);
        if !item.done_means.trim().is_empty() {
            words += &format!("\n\n- [ ] {}", item.done_means.trim());
        }
        let home = self.home(item.owner)?;
        self.say(home, words, false)?;
        self.change_item(id, |item, _, now| item.proceed(now))
    }

    /// The user has decided. Whoever asked hears it as the user's own words.
    fn answer(&mut self, id: ItemId, text: &str) -> Result<(), Refused> {
        if text.trim().is_empty() {
            return Err(Refused::Empty);
        }
        let now = self.now();
        let item = self.ledger.edit::<Item>(id).ok_or(Refused::Gone)?;
        let decision = item.decide(text.trim(), now)?;
        let (owner, number, asker) = (item.owner, item.number, item.asker);
        let asker = asker.filter(|asker| {
            let session = self.ledger.workbench().session(*asker);
            session.is_some_and(|it| it.has_open_job() || !it.is_worker())
        });
        for worker in self.workers_of_item(id) {
            self.leave_to_bot(worker);
        }
        let session = match asker {
            Some(session) => session,
            None => self.home(owner)?,
        };
        let question = decision.question.replace('\n', "\n> ");
        let words = format!("> {question}\n> (#{number})\n\n{text}");
        self.add_prompt(session, words, None)?;
        Ok(())
    }

    fn workers_of_item(&self, item: ItemId) -> Vec<SessionId> {
        let workers = self.ledger.workbench().workers(item);
        workers.map(|worker| worker.id).collect()
    }

    pub fn create_item(&mut self, bot: BotId, title: String, done_means: String) -> Told {
        let item = self.add_item(new_id(), bot, title, done_means);
        let told = format!("This is item #{}.", item.number);
        Ok((Act::Created(item.id), told))
    }

    fn add_item(&mut self, id: ItemId, owner: BotId, title: String, done_means: String) -> Item {
        let number = self.ledger.next_item_number();
        let item = Item::new(id, number, title, done_means, owner, self.now());
        self.ledger.add(item.clone());
        item
    }

    pub fn update_item(&mut self, bot: BotId, update: ItemUpdate) -> Told {
        let ItemUpdate { item, change } = update;
        let id = self.own_item(bot, item)?;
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
                "Nothing was changed: the changes of `{name}` are still in its worktree, and only the \
                 user says what becomes of them. mia asks them when you end your turn, and you \
                 get a message when they have decided. Leave #{item} open until then."
            ));
        }
        let outcome = self.change_item(id, |item, jobs, now| match change {
            ItemChange::Proceed => {
                item.reopen(now);
                item.proceed(now)
            }
            ItemChange::Wait { on } => item.wait(on, now),
            ItemChange::Finish => item.finish(jobs, now),
            ItemChange::Cancel => item.cancel(jobs, now),
        });
        match outcome {
            Ok(()) => Ok((self.moved(id)?, format!("#{item} is up to date."))),
            Err(Refused::Item(ItemError::WorkersRunning(_))) => Err(format!(
                "Nothing was changed: a worker on #{item} has not reported yet. Wait for its \
                 report, or stop it."
            )),
            Err(refused) => Err(format!("Nothing was changed: {refused}.")),
        }
    }

    /// Puts a question to the user, on the item that cannot go on without the answer.
    pub fn ask_user(&mut self, asker: SessionId, question: UserQuestion) -> Told {
        let UserQuestion {
            mut decision,
            item,
            changes_of,
        } = question;
        let session = self.known(asker).map_err(|error| error.to_string())?;
        let bot = session.bot().ok_or("only bots and workers have items")?;
        let worker = changes_of.map(|name| self.worker_with_changes(bot, &name));
        let worker = worker.transpose()?;
        decision.changes_of = worker.map(|(worker, _)| worker);
        let item = item.or(worker.and_then(|(_, item)| item));
        let id = match (item, session.item()) {
            // A worker sees no other items than its own.
            (Some(number), None) => self.open_item(bot, number)?,
            (_, Some(own)) => own,
            (None, None) => {
                let done = "The question is answered and dealt with.".into();
                self.add_item(new_id(), bot, decision.question.clone(), done)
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

    /// An item of a bot's own by the number that everyone sees.
    pub fn own_item(&self, bot: BotId, number: u32) -> Result<ItemId, String> {
        let mut items = self.ledger.workbench().items.iter();
        let item = items.find(|item| item.number == number && item.owner == bot);
        item.map(|item| item.id)
            .ok_or_else(|| format!("You have no item #{number}. `overview` lists yours."))
    }

    pub fn open_item(&self, bot: BotId, number: u32) -> Result<ItemId, String> {
        let id = self.own_item(bot, number)?;
        let item = self.ledger.workbench().item(id);
        if item.is_some_and(Item::is_closed) {
            return Err(format!(
                "Item #{number} is closed. To take it up again, set it to `in_progress` first."
            ));
        }
        Ok(id)
    }
}
