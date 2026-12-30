use std::{fs, thread};

use mia_domain::{BotFile, BotId, MemoryEdit, ProjectId, Space};
use mia_store::{BotFileError, Change, SpaceFolder, Store};
use tempfile::TempDir;
use uuid::Uuid;

/// The folder of a bot without a project, and what keeps it on the disk.
fn folder() -> (TempDir, SpaceFolder) {
    let data = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(data.path()).unwrap();
    let folder = store.space_folder(space()).unwrap();
    (data, folder)
}

fn bot() -> BotId {
    Uuid::from_u128(1).into()
}

fn space() -> Space {
    Space::without_project(bot())
}

#[test]
fn identity_and_memory_are_markdown_files_where_the_user_expects_them() {
    let (_data, folder) = folder();
    for (file, path) in [
        (BotFile::Identity, "IDENTITY.md"),
        (BotFile::Memory, "MEMORY.md"),
        (BotFile::Topic("发布 v1.0".into()), "memory/发布 v1.0.md"),
    ] {
        assert_eq!(folder.read(&file).unwrap(), None);
        folder.write(&file, None, "# 审查者\n").unwrap();
        let path = folder.path().join(path);
        assert_eq!(fs::read_to_string(&path).unwrap(), "# 审查者\n");

        fs::write(&path, "edited by hand").unwrap();
        assert_eq!(folder.read(&file).unwrap().unwrap(), "edited by hand");
        fs::remove_file(&path).unwrap();
        assert_eq!(folder.read(&file).unwrap(), None);
    }
}

#[test]
fn a_bot_is_the_same_at_all_spaces_and_remembers_at_each_what_it_noted_there() {
    let data = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(data.path()).unwrap();
    let project = |n| Space {
        project: Some(Uuid::from_u128(n).into()),
        ..space()
    };
    let folder = |space| store.space_folder(space).unwrap();
    let topic = BotFile::Topic("releases".into());
    folder(project(7))
        .write(&BotFile::Identity, None, "I am Ada")
        .unwrap();
    folder(project(7))
        .write(&BotFile::Memory, None, "It is built with make")
        .unwrap();
    folder(project(7))
        .write(&topic, None, "On Fridays")
        .unwrap();
    folder(space())
        .write(&BotFile::Memory, None, "Be brief")
        .unwrap();

    let known = |space| {
        let files = [BotFile::Identity, BotFile::Memory, topic.clone()];
        files.map(|file| folder(space).read(&file).unwrap().unwrap_or_default())
    };
    assert_eq!(known(space()), ["I am Ada", "Be brief", ""]);
    assert_eq!(
        known(project(7)),
        ["I am Ada", "It is built with make", "On Fridays"]
    );
    assert_eq!(known(project(8)), ["I am Ada", "", ""]);

    // Whoever looks around in one of the folders comes across none of the others.
    let paths = [space(), project(7), project(8)].map(|space| folder(space).path().to_owned());
    for path in &paths {
        let others = paths.iter().filter(|other| *other != path);
        assert!(
            others.clone().all(|other| !other.starts_with(path)),
            "{paths:?}"
        );
    }
}

#[test]
fn a_change_made_by_someone_else_is_never_overwritten() {
    let (_data, folder) = folder();
    let identity = folder.path().join("IDENTITY.md");
    folder.write(&BotFile::Identity, None, "first").unwrap();
    folder
        .write(&BotFile::Identity, Some("first"), "second")
        .unwrap();

    fs::write(&identity, "by hand").unwrap();
    for seen in [None, Some("second")] {
        let refused = folder.write(&BotFile::Identity, seen, "third");
        assert!(matches!(refused, Err(BotFileError::Changed)), "{refused:?}");
    }
    assert_eq!(fs::read_to_string(&identity).unwrap(), "by hand");

    fs::remove_file(&identity).unwrap();
    let refused = folder.write(&BotFile::Identity, Some("by hand"), "third");
    assert!(matches!(refused, Err(BotFileError::Changed)), "{refused:?}");
    assert!(!identity.exists());
}

#[test]
fn a_file_that_is_not_text_is_reported_and_kept() {
    let (_data, folder) = folder();
    // "Memory" in GBK.
    let bytes = b"\xbc\xc7\xd2\xe4";
    let memory = folder.path().join("MEMORY.md");
    fs::write(&memory, bytes).unwrap();
    let read = folder.read(&BotFile::Memory);
    assert!(matches!(read, Err(BotFileError::NotText)), "{read:?}");
    let write = folder.write(&BotFile::Memory, None, "new");
    assert!(matches!(write, Err(BotFileError::NotText)), "{write:?}");
    assert_eq!(fs::read(&memory).unwrap(), bytes);
}

#[test]
fn topics_are_the_markdown_files_that_are_there_now() {
    let (_data, folder) = folder();
    assert_eq!(folder.topics().unwrap(), [""; 0]);
    for topic in ["releases", "decoder"] {
        folder
            .write(&BotFile::Topic(topic.into()), None, "x")
            .unwrap();
    }
    let memory = folder.path().join("memory");
    fs::rename(memory.join("releases.md"), memory.join("shipping.md")).unwrap();
    // What editors and people leave lying around.
    for other in [".decoder.md.swp", ".#decoder.md", "decoder.md~", "todo.txt"] {
        fs::write(memory.join(other), "x").unwrap();
    }
    fs::create_dir(memory.join("folder.md")).unwrap();
    assert_eq!(folder.topics().unwrap(), ["decoder", "shipping"]);

    fs::remove_dir_all(&memory).unwrap();
    assert_eq!(folder.topics().unwrap(), [""; 0]);
    folder
        .write(&BotFile::Topic("new".into()), None, "x")
        .unwrap();
    assert_eq!(folder.topics().unwrap(), ["new"]);
}

#[test]
fn a_topic_cannot_reach_outside_the_memory() {
    let (_data, folder) = folder();
    for name in [
        "",
        ".",
        "..",
        "../IDENTITY",
        "/etc/passwd",
        "a/b",
        "a\\b",
        "a..b",
        "bad\0name",
        "bad\nname",
        ".hidden",
    ] {
        let read = folder.read(&BotFile::Topic(name.into()));
        assert!(matches!(read, Err(BotFileError::TopicName(_))), "{name}");
        let write = folder.write(&BotFile::Topic(name.into()), None, "x");
        assert!(matches!(write, Err(BotFileError::TopicName(_))), "{name}");
    }
}

#[test]
fn project_memory_is_shared_across_bots_in_the_same_project_and_rejected_when_projectless() {
    let data = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(data.path()).unwrap();
    let project_id: ProjectId = Uuid::from_u128(99).into();
    let bot_a = Space::in_project(Uuid::from_u128(1).into(), project_id);
    let bot_b = Space::in_project(Uuid::from_u128(2).into(), project_id);
    let projectless = Space::without_project(Uuid::from_u128(1).into());

    let folder_a = store.space_folder(bot_a).unwrap();
    let folder_b = store.space_folder(bot_b).unwrap();
    let project_folder = store.project_folder(project_id).unwrap();
    let no_project = store.space_folder(projectless).unwrap();

    assert!(matches!(
        no_project.read(&BotFile::ProjectMemory),
        Err(BotFileError::NoProject)
    ));
    assert!(matches!(
        no_project.write(&BotFile::ProjectTopic("arch".into()), None, "x"),
        Err(BotFileError::NoProject)
    ));

    folder_a
        .write(&BotFile::ProjectMemory, None, "- Build with cargo\n")
        .unwrap();
    folder_a
        .write(
            &BotFile::ProjectTopic("architecture".into()),
            None,
            "- Modular crates\n",
        )
        .unwrap();

    assert_eq!(
        folder_b.read(&BotFile::ProjectMemory).unwrap().as_deref(),
        Some("- Build with cargo\n")
    );
    assert_eq!(
        project_folder.read(None).unwrap().as_deref(),
        Some("- Build with cargo\n")
    );
    assert_eq!(
        project_folder
            .read(Some("architecture"))
            .unwrap()
            .as_deref(),
        Some("- Modular crates\n")
    );
    assert_eq!(folder_b.project_topics().unwrap(), ["architecture"]);
    let all = folder_b.files().unwrap();
    assert!(all.contains_key(&BotFile::ProjectMemory));
    assert!(all.contains_key(&BotFile::ProjectTopic("architecture".into())));
}

#[test]
fn concurrent_atomic_edits_never_lose_updates_and_deduplicate_shared_entries() {
    let data = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(data.path()).unwrap();
    let project_id: ProjectId = Uuid::from_u128(77).into();
    let space_a = Space::in_project(Uuid::from_u128(1).into(), project_id);
    let space_b = Space::in_project(Uuid::from_u128(2).into(), project_id);

    let folder_a = store.space_folder(space_a).unwrap();
    let folder_b = store.space_folder(space_b).unwrap();
    let project = store.project_folder(project_id).unwrap();

    thread::scope(|scope| {
        for worker in 0..8_usize {
            let folder = if worker % 2 == 0 {
                folder_a.clone()
            } else {
                folder_b.clone()
            };
            scope.spawn(move || {
                for step in 0..10_usize {
                    let entry = format!("- worker-{worker}-fact-{step}\n- shared-invariant");
                    folder
                        .edit(&BotFile::ProjectMemory, MemoryEdit::Append, &entry, None)
                        .unwrap();
                }
            });
        }
    });

    let text = project.read(None).unwrap().unwrap();
    for worker in 0..8_usize {
        for step in 0..10_usize {
            let needle = format!("- worker-{worker}-fact-{step}");
            assert!(text.contains(&needle), "lost update `{needle}` in:\n{text}");
        }
    }
    assert_eq!(
        text.matches("- shared-invariant").count(),
        1,
        "duplicate line was not deduplicated:\n{text}"
    );
}

#[test]
fn a_reader_never_sees_half_a_file() {
    let (_data, folder) = folder();
    let texts = ["a".repeat(1 << 20), "b".repeat(1 << 20)];
    folder.write(&BotFile::Memory, None, &texts[0]).unwrap();
    thread::scope(|scope| {
        let writer = scope.spawn(|| {
            for n in 0..20 {
                let (old, new) = (&texts[n % 2], &texts[(n + 1) % 2]);
                folder.write(&BotFile::Memory, Some(old), new).unwrap();
            }
        });
        while !writer.is_finished() {
            let text = folder.read(&BotFile::Memory).unwrap().unwrap();
            assert!(texts.contains(&text), "{} bytes", text.len());
        }
    });
    let files = fs::read_dir(folder.path()).unwrap();
    assert_eq!(files.count(), 2, "only MEMORY.md and memory/ are left");
}

#[cfg(unix)]
#[test]
fn links_and_permissions_chosen_by_the_user_survive_a_write() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let (data, folder) = folder();
    let elsewhere = data.path().join("notes.md");
    fs::write(&elsewhere, "old").unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o644)).unwrap();
    let link = folder.path().join("IDENTITY.md");
    symlink(&elsewhere, &link).unwrap();

    folder
        .write(&BotFile::Identity, Some("old"), "new")
        .unwrap();
    assert!(link.is_symlink());
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "new");
    let mode = fs::metadata(&elsewhere).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
}

#[test]
fn a_deleted_bot_leaves_its_folder() {
    let data = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(data.path()).unwrap();
    let folder = store.space_folder(space()).unwrap();
    folder.write(&BotFile::Memory, None, "kept").unwrap();
    store.save(&[Change::DeleteBot(bot())]).unwrap();
    assert_eq!(folder.read(&BotFile::Memory).unwrap().unwrap(), "kept");
}

#[cfg(unix)]
#[test]
fn what_mia_keeps_is_for_the_user_alone() {
    use std::os::unix::fs::PermissionsExt as _;

    let data = tempfile::tempdir().unwrap();
    let data = data.path().join("mia");
    let (store, _) = Store::open(&data).unwrap();
    let folder = store.space_folder(space()).unwrap();
    for path in [&data, folder.path()] {
        let mode = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", path.display());
    }
}
