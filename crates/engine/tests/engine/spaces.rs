//! What a bot has in one project, and that nothing of it is seen or felt in another.

use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*};

/// Ada, who has come to two projects.
struct Two {
    bench: Bench,
    ada: BotId,
    decoder: Space,
    encoder: Space,
}

fn two_projects() -> Two {
    let bench = Bench::new();
    let ada = bench.bot("Ada");
    let [decoder, encoder] =
        ["decoder", "encoder"].map(|name| bench.joins(ada, bench.repository(name)));
    Two {
        bench,
        ada,
        decoder,
        encoder,
    }
}

impl Bench {
    fn notes(&self, space: Space, text: &str) {
        self.does(BotCommand::Write {
            space,
            file: BotFile::Memory,
            seen: None,
            text: text.into(),
        });
    }

    fn noted(&self, space: Space) -> Option<String> {
        self.engine
            .files(space)
            .wait()
            .unwrap()
            .get(&BotFile::Memory)
            .map(|written| written.text.trim_end_matches('\n').to_owned())
    }

    fn sessions_in(&self, space: Space) -> usize {
        self.now().contents_of(&[space]).sessions
    }
}

fn starts(home: &Actor, project: &str, task: &str) {
    let job = json!({"project": project, "task": task});
    home.calls("start_worker", job).unwrap();
}

fn reports(worker: Actor) {
    let report = json!({"succeeded": true, "text": "It is done."});
    worker.calls("report", report).unwrap();
    worker.ends(Outcome::Completed);
    worker.leaves();
}

#[test]
fn a_bot_works_in_two_projects_at_once_and_knows_in_each_only_what_belongs_there() {
    let Two {
        bench,
        ada,
        decoder,
        encoder,
    } = two_projects();
    bench.notes(space(ada), "- The user prefers short answers.");
    bench.notes(decoder, "- The parser is written by hand.");
    bench.notes(encoder, "- The tables come from a script.");
    let everywhere = bench.busy_in(space(ada)).setup;
    let [in_decoder, in_encoder] = [decoder, encoder].map(|space| bench.busy_in(space));

    for (setup, own, foreign) in [
        (&in_decoder.setup, "by hand", "from a script"),
        (&in_encoder.setup, "from a script", "by hand"),
    ] {
        let told = &setup.instructions;
        assert!(told.contains("You are Ada") && told.contains("Never push to main."));
        assert!(told.contains("prefers short answers"), "{told}");
        assert!(told.contains(own) && !told.contains(foreign), "{told}");
    }
    let told = everywhere.instructions;
    assert!(!told.contains("by hand") && !told.contains("from a script"));
    let folders = [&everywhere.folder, &in_decoder.setup.folder];
    assert_ne!(folders[0].path(), folders[1].path());
    assert_ne!(folders[1].path(), in_encoder.setup.folder.path());

    let workbench = bench.now();
    for space in [decoder, encoder] {
        let home = workbench.home(space).unwrap();
        assert_eq!(home.state, SessionState::Working);
        assert_eq!(home.project, space.project);
    }
}

#[test]
fn what_has_the_same_name_in_two_projects_is_not_confused() {
    let Two {
        bench,
        decoder,
        encoder,
        ..
    } = two_projects();
    let homes = [decoder, encoder].map(|space| bench.busy_in(space));
    let item = json!({"title": "Parser", "done_means": "It parses."});
    for (home, project) in homes.iter().zip(["decoder", "encoder"]) {
        home.calls("create_item", item.clone()).unwrap();
        starts(home, project, &format!("Fix the parser\nof the {project}"));
    }
    let mut workers = [bench.stage.enter(), bench.stage.enter()];
    if workers[0].begins().contains("of the encoder") {
        workers.reverse();
        workers[0].begins();
    } else {
        workers[1].begins();
    }
    let [of_decoder, of_encoder] = workers;

    let workbench = bench.now();
    let titles = workbench.sessions.iter().filter(|it| it.is_worker());
    let titles: Vec<_> = titles.map(|worker| &*worker.title).collect();
    assert_eq!(titles, ["Fix the parser"; 2]);
    let number = |space: Space| {
        let mut items = workbench.items.iter();
        items.find(|item| item.owner == space).unwrap().number
    };

    let [in_decoder, in_encoder] = &homes;
    let overview = in_decoder.calls("overview", json!({})).unwrap();
    assert!(overview.contains(&format!("#{} Parser", number(decoder))));
    assert!(!overview.contains(&format!("#{} ", number(encoder))));
    assert_eq!(overview.matches("Fix the parser").count(), 1, "{overview}");
    assert!(!overview.contains("encoder"), "{overview}");

    // What belongs to another project is as if it did not exist.
    let done = json!({"item": number(encoder), "state": "done"});
    let refused = in_decoder.calls("update_item", done).unwrap_err();
    let nothing = json!({"item": 99, "state": "done"});
    let unknown = in_decoder.calls("update_item", nothing).unwrap_err();
    assert_eq!(refused.replace(&number(encoder).to_string(), "99"), unknown);
    let job = json!({"project": "encoder", "task": "Look around"});
    let refused = in_decoder.calls("start_worker", job).unwrap_err();
    assert!(refused.contains("encoder") && refused.contains("decoder"));

    let stop = json!({"worker": "Fix the parser"});
    in_encoder.calls("stop_worker", stop).unwrap();
    of_encoder.leaves();
    a_while();
    assert!(of_decoder.is_left_alone());
    let report = json!({"succeeded": true, "text": "It parses."});
    of_decoder.calls("report", report).unwrap();
    in_encoder.ends(Outcome::Completed);
    in_decoder.ends(Outcome::Completed);
    assert!(in_decoder.begins().contains("It parses."));
    a_while();
    assert!(in_encoder.is_left_alone());
}

#[test]
fn a_message_stays_in_the_project_and_brings_the_receiver_there() {
    let Two {
        bench,
        ada,
        decoder,
        encoder,
    } = two_projects();
    let grace = bench.bot("Grace");
    let elsewhere = bench.busy_in(space(grace));
    let home = bench.busy_in(decoder);
    let question = json!({"to": "Grace", "kind": "question", "text": "Is the parser yours?"});
    home.calls("send_message", question).unwrap();
    home.ends(Outcome::Completed);

    let there = bench.stage.enter();
    assert!(there.begins().contains("Is the parser yours?"));
    let theirs = decoder.of(grace);
    let workbench = bench.now();
    let spaces: Vec<_> = workbench.spaces_of(grace).collect();
    assert_eq!(spaces, [space(grace), theirs]);
    let home_id = workbench.home(decoder).unwrap().id;
    let message = &workbench.messages[0];
    let parties = (message.from, message.to);
    assert_eq!(parties, (Party::Session(home_id), Party::Bot(theirs)));

    let answer = json!({"message": message.id.0, "text": "Yes, it is."});
    let elsewhere_unknown = elsewhere.calls("reply", answer.clone()).unwrap_err();
    assert!(elsewhere_unknown.contains("nobody has asked you"));
    there.calls("reply", answer).unwrap();
    assert!(home.begins().contains("Yes, it is."));
    a_while();
    assert!(elsewhere.is_left_alone() && bench.stage.is_empty());
    let workbench = bench.now();
    for space in [space(ada), encoder] {
        let home = workbench.home(space).unwrap().id;
        assert_eq!(bench.transcript(home), []);
    }
}

#[test]
fn projects_take_turns_when_there_is_more_to_do_than_there_are_places() {
    let Two {
        bench,
        decoder,
        encoder,
        ..
    } = two_projects();
    let (name, value) = (Limits::NAME.into(), json!({"sessions": 3}));
    bench.does(Command::Set { name, value });
    let [much, little] = [decoder, encoder].map(|space| bench.busy_in(space));
    for nth in 1..=20 {
        starts(&much, "decoder", &format!("Part {nth}"));
    }
    let first = bench.stage.enter();
    first.begins();
    starts(&little, "encoder", "The only one");
    a_while();
    assert!(bench.stage.is_empty());

    let begins_after = |worker: Actor| {
        reports(worker);
        let next = bench.stage.enter();
        let job = next.begins();
        (next, job)
    };
    let (second, job) = begins_after(first);
    assert!(job.contains("The only one"), "{job}");
    let (third, job) = begins_after(second);
    assert!(job.contains("Part 2"), "{job}");
    let (_, job) = begins_after(third);
    assert!(job.contains("Part 3"), "{job}");
}

#[test]
fn a_space_that_is_paused_rests_while_the_others_go_on() {
    let Two {
        bench,
        decoder,
        encoder,
        ada,
    } = two_projects();
    let [home, other] = [decoder, encoder].map(|space| bench.busy_in(space));
    starts(&home, "decoder", "Fix the parser");
    let worker = bench.stage.enter();
    worker.begins();
    worker.tell(Update::NativeId("conversation-1".into()));
    let pause = |paused| BotCommand::PauseIn {
        space: decoder,
        paused,
    };
    bench.does(pause(true));
    home.leaves();
    worker.leaves();
    let words = "Go on".into();
    let tell = BotCommand::Tell {
        space: decoder,
        words,
    };
    assert_eq!(bench.tries(tell), Err(Refused::BotPaused));
    assert!(other.is_left_alone());
    other.ends(Outcome::Completed);
    bench.tell_in(encoder, "And now?");
    assert_eq!(other.does(), "And now?");
    let workbench = bench.now();
    assert!(!workbench.bot(ada).unwrap().paused);
    assert_eq!(
        [decoder, encoder, space(ada)].map(|space| workbench.is_paused(space)),
        [true, false, false]
    );

    // Someone who edits the bot at the same time does not know of it.
    let mut edited = workbench.bot(ada).unwrap().clone();
    edited.paused_in.clear();
    bench.does(BotCommand::Edit(edited));
    assert!(bench.now().is_paused(decoder));

    bench.does(pause(false));
    let worker = bench.stage.enter();
    assert_eq!(worker.setup.resume.as_deref(), Some("conversation-1"));
    worker.begins();
    bench.tell_in(decoder, "Go on");
    assert_eq!(bench.stage.enter().begins(), "Go on");
}

#[test]
fn a_project_takes_along_what_bots_had_there_and_nothing_else() {
    let Two {
        bench,
        ada,
        decoder,
        encoder,
    } = two_projects();
    bench.notes(decoder, "- The parser is written by hand.");
    let homes = [decoder, encoder].map(|space| bench.busy_in(space));
    let item = json!({"title": "Parser", "done_means": "It parses."});
    for home in &homes {
        home.calls("create_item", item.clone()).unwrap();
    }
    let [worker, _other] =
        [(&homes[0], "decoder"), (&homes[1], "encoder")].map(|(home, project)| {
            starts(home, project, "Fix the parser");
            let worker = bench.stage.enter();
            worker.begins();
            worker
        });
    let contents = Contents {
        sessions: 2,
        open_items: 1,
        ..Contents::default()
    };
    assert_eq!(bench.now().contents_of(&[decoder]), contents);

    let project = decoder.project.unwrap();
    bench.does(ProjectCommand::Remove(project));
    let [home, _other] = homes;
    home.leaves();
    worker.leaves();
    let workbench = bench.sees(|workbench| workbench.project(project).is_none());
    assert_eq!(workbench.contents_of(&[decoder]), Contents::default());
    assert_eq!(workbench.contents_of(&[encoder]), contents);
    let closed = workbench.items.iter().find(|item| item.owner == decoder);
    assert_eq!(closed.unwrap().state(), &ItemState::Canceled);
    let spaces: Vec<_> = workbench.spaces_of(ada).collect();
    assert_eq!(spaces, [space(ada), encoder]);
    let tell = BotCommand::Tell {
        space: decoder,
        words: "Hello?".into(),
    };
    assert_eq!(bench.tries(tell), Err(Refused::Gone));
}

#[test]
fn a_bot_that_comes_back_to_a_project_begins_anew_with_its_old_notes() {
    let Two {
        bench,
        ada,
        decoder,
        ..
    } = two_projects();
    let notes = "- The parser is written by hand.";
    bench.notes(decoder, notes);
    let pause = |paused| BotCommand::PauseIn {
        space: decoder,
        paused,
    };
    bench.tell_in(decoder, "Hello");
    let home = bench.stage.enter();
    home.begins();
    let leave = BotCommand::Leave {
        bot: ada,
        project: decoder.project.unwrap(),
    };
    bench.does(pause(true));
    bench.does(leave.clone());
    home.leaves();
    assert!(!bench.now().has_space(decoder));
    assert_eq!(bench.sessions_in(decoder), 0);
    assert_eq!(bench.tries(leave), Err(Refused::Gone));
    assert_eq!(bench.tries(pause(true)), Err(Refused::Gone));

    bench.joins(ada, decoder.project.unwrap());
    assert!(!bench.now().is_paused(decoder));
    let home = bench.now().home(decoder).unwrap().id;
    assert_eq!(bench.transcript(home), []);
    assert_eq!(bench.noted(decoder).as_deref(), Some(notes));
}

#[test]
fn a_deleted_bot_leaves_nobody_at_work() {
    let Two {
        bench,
        ada,
        decoder,
        ..
    } = two_projects();
    let home = bench.busy_in(decoder);
    starts(&home, "decoder", "Fix the parser");
    let worker = bench.stage.enter();
    worker.begins();
    bench.does(BotCommand::Delete(ada));
    home.leaves();
    worker.leaves();
    let workbench = bench.sees(|workbench| workbench.bots.is_empty());
    assert!(workbench.sessions.is_empty(), "{:?}", workbench.sessions);
}

#[test]
fn a_project_that_is_not_trusted_any_more_stops_the_work_but_not_the_talk() {
    let Two { bench, decoder, .. } = two_projects();
    let home = bench.busy_in(decoder);
    starts(&home, "decoder", "Fix the parser");
    let worker = bench.stage.enter();
    worker.begins();
    bench.does(ProjectCommand::Trust {
        project: decoder.project.unwrap(),
        trusted: false,
    });
    worker.leaves();
    home.ends(Outcome::Completed);
    assert!(home.begins().contains("no longer trusts the project"));
}

#[test]
fn a_home_that_is_deleted_begins_anew_and_the_space_stays() {
    let Two { bench, decoder, .. } = two_projects();
    let home = bench.busy_in(decoder);
    let item = json!({"title": "Parser", "done_means": "It parses."});
    home.calls("create_item", item).unwrap();
    let before = bench.now().home(decoder).unwrap().id;
    bench.does(SessionCommand::Delete(before));
    home.leaves();
    let workbench = bench.now();
    let after = workbench.home(decoder).unwrap().id;
    assert_ne!(after, before);
    assert_eq!(bench.transcript(after), []);
    assert_eq!(workbench.contents_of(&[decoder]).open_items, 1);
}

#[test]
fn a_bot_comes_only_to_projects_that_exist() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let nowhere = BotCommand::Join {
        bot,
        project: new_id(),
    };
    assert_eq!(bench.tries(nowhere), Err(Refused::Gone));
    let project = bench.project("decoder", true);
    let nobody = BotCommand::Join {
        bot: new_id(),
        project,
    };
    assert_eq!(bench.tries(nobody), Err(Refused::Gone));
    let space = bench.joins(bot, project);
    bench.joins(bot, project);
    assert_eq!(bench.sessions_in(space), 1);
}

#[test]
fn deleting_a_template_or_archived_home_does_not_respawn_a_replacement() {
    let bench = Bench::new();
    let project = bench.repository("decoder");

    // 1. Template-generated Home is deleted completely without respawning a zombie Home.
    bench.does(ProjectCommand::Say {
        project,
        words: "Inspect decoder".into(),
    });
    let lead = bench.stage.enter();
    lead.begins();
    let tpl_home = bench.now().sessions[0].id;
    let tpl_bot = bench.now().session(tpl_home).unwrap().bot().unwrap();
    assert_eq!(
        bench.now().session(tpl_home).unwrap().template.as_deref(),
        Some("tech-lead")
    );
    bench.does(SessionCommand::Delete(tpl_home));
    lead.leaves();
    let wb = bench.now();
    assert!(wb.session(tpl_home).is_none());
    assert!(
        wb.bot(tpl_bot).is_none(),
        "orphaned auto-generated project bot must be reclaimed when its last session is deleted"
    );
    assert!(
        wb.sessions.iter().all(|s| s.project != Some(project)),
        "expected no zombie Home after deleting template Home, found: {:?}",
        wb.sessions
    );

    // 2. Archived manual `BotCommand::Join` Home is also deleted completely without respawning,
    // while keeping the manual bot alive because its projectless Home still exists.
    let ada = bench.bot("Ada");
    let ada_space = bench.joins(ada, project);
    let manual_home = bench.now().home(ada_space).unwrap().id;
    assert!(bench.now().session(manual_home).unwrap().template.is_none());
    bench.does(SessionCommand::Archive {
        session: manual_home,
        archived: true,
    });
    bench.does(SessionCommand::Delete(manual_home));
    let wb = bench.now();
    assert!(wb.session(manual_home).is_none());
    assert!(wb.bot(ada).is_some());
    assert_eq!(wb.home(ada_space), None);
    assert_eq!(wb.contents_of(&[ada_space]).sessions, 0);

    // 3. Auto-generated bot with a worker stays alive when its Home is deleted first, and is
    // reclaimed once its last worker session is deleted too.
    bench.does(ProjectCommand::Say {
        project,
        words: "Check parser".into(),
    });
    let second_lead = bench.stage.enter();
    second_lead.begins();
    let second_home = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.in_project(project) && matches!(s.role, Role::Home(_)))
        .unwrap()
        .id;
    let second_bot = bench.now().session(second_home).unwrap().bot().unwrap();
    starts(&second_lead, "decoder", "Inspect parser tokens");
    let worker = bench.stage.enter();
    worker.begins();
    let worker_id = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.is_worker() && s.bot() == Some(second_bot))
        .unwrap()
        .id;

    bench.does(SessionCommand::Delete(second_home));
    second_lead.leaves();
    assert!(
        bench.now().bot(second_bot).is_some(),
        "bot must remain while its worker session still exists"
    );

    bench.does(SessionCommand::Delete(worker_id));
    worker.leaves();
    assert!(
        bench.now().bot(second_bot).is_none(),
        "bot must be reclaimed once its last remaining session is deleted"
    );
}

#[test]
fn removing_a_project_or_bot_cleans_up_archived_and_homeless_space_sessions_and_stops_direct_ones()
{
    let bench = Bench::new();
    let decoder = bench.repository("decoder");
    let encoder = bench.repository("encoder");

    // 1. Project `decoder`:
    //    - template coordinator spawns a worker + open item, worker is archived, template Home is
    //      deleted (so the space has no `Role::Home` left);
    //    - manual bot `Ada` joins and its Home is archived;
    //    - a `Role::Direct` session runs in `decoder`.
    bench.does(ProjectCommand::Say {
        project: decoder,
        words: "Audit decoder".into(),
    });
    let lead = bench.stage.enter();
    lead.begins();
    let lead_home = bench.now().sessions[0].id;
    let lead_space = bench.now().session(lead_home).unwrap().space().unwrap();
    lead.calls(
        "create_item",
        json!({"title": "Audit", "done_means": "Checked."}),
    )
    .unwrap();
    starts(&lead, "decoder", "Check decoder bounds");
    let worker_actor = bench.stage.enter();
    worker_actor.begins();
    let worker_id = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.is_worker() && s.project == Some(decoder))
        .unwrap()
        .id;

    bench.does(SessionCommand::Archive {
        session: worker_id,
        archived: true,
    });
    worker_actor.leaves();
    bench.does(SessionCommand::Delete(lead_home));
    lead.leaves();

    let ada = bench.bot("Ada");
    let ada_decoder = bench.joins(ada, decoder);
    let ada_home = bench.now().home(ada_decoder).unwrap().id;
    bench.does(SessionCommand::Archive {
        session: ada_home,
        archived: true,
    });

    let direct_new = bench.new_session(decoder);
    let direct_id = direct_new.id;
    bench.does(SessionCommand::Start(direct_new));
    let direct_actor = bench.stage.enter();
    bench.sees_state(direct_id, &SessionState::Idle(None));

    bench.does(ProjectCommand::Remove(decoder));
    direct_actor.leaves();

    let wb = bench.sees(|wb| {
        wb.project(decoder).is_none()
            && wb
                .session(direct_id)
                .is_some_and(|s| s.state == SessionState::Stopped { interrupted: false })
    });
    assert!(
        wb.session(worker_id).is_none(),
        "homeless archived worker in removed project must be deleted"
    );
    assert!(
        wb.session(ada_home).is_none(),
        "archived manual Home in removed project must be deleted"
    );
    let audit_item = wb.items.iter().find(|it| it.owner == lead_space).unwrap();
    assert_eq!(audit_item.state(), &ItemState::Canceled);

    // `Role::Direct` stays stopped and reports `Obstacle::NoProject` on resume.
    bench.does(SessionCommand::Resume(direct_id));
    bench.sees_state(direct_id, &SessionState::CannotStart(Obstacle::NoProject));

    // 2. `BotCommand::Delete` also cleans up archived sessions in a space whose template Home was deleted.
    bench.does(ProjectCommand::Say {
        project: encoder,
        words: "Build encoder".into(),
    });
    let enc_lead = bench.stage.enter();
    enc_lead.begins();
    let enc_home = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.project == Some(encoder) && matches!(s.role, Role::Home(_)))
        .unwrap()
        .id;
    let enc_bot = bench.now().session(enc_home).unwrap().bot().unwrap();
    starts(&enc_lead, "encoder", "Encode frames");
    let enc_worker = bench.stage.enter();
    enc_worker.begins();
    let enc_worker_id = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.is_worker() && s.project == Some(encoder))
        .unwrap()
        .id;
    bench.does(SessionCommand::Archive {
        session: enc_worker_id,
        archived: true,
    });
    enc_worker.leaves();
    bench.does(SessionCommand::Delete(enc_home));
    enc_lead.leaves();

    bench.does(BotCommand::Delete(enc_bot));
    let wb = bench.now();
    assert!(wb.bot(enc_bot).is_none());
    assert!(
        wb.session(enc_worker_id).is_none(),
        "homeless archived worker of deleted bot must be deleted"
    );
}
