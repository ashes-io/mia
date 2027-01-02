//! Pairing remote computers from anywhere in the GUI and switching live between environments.

use std::sync::Arc;

use gpui_kit::{AppContext as _, Role, TestAppContext};
use mia_domain::{DataError, EnvironmentTarget, RemoteLine, Trouble, Workbench};
use mia_ui::{Away, Language};
use uuid::Uuid;

use crate::{
    sample::{self, Backstage},
    user::User,
};

fn remote(seed: u128, name: &str, address: &str) -> RemoteLine {
    RemoteLine {
        device_id: Uuid::from_u128(seed).into(),
        service_name: name.into(),
        address: address.into(),
    }
}

#[gpui_kit::test]
async fn already_used_local_install_binds_remote_from_header_switcher_and_switches_environments(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    let studio = remote(101, "studio.example", "198.51.100.10:7443");
    let prod = remote(102, "prod.example", "198.51.100.20:7443");
    user.backstage
        .pairing_codes
        .borrow_mut()
        .insert("mia1-studio".into(), studio.clone());
    user.backstage
        .pairing_codes
        .borrow_mut()
        .insert("mia1-prod".into(), prod.clone());

    // Header switcher is visible even on an already-used local install.
    assert!(user.sees("This computer"));
    user.click("This computer");
    user.choose("Connect to another computer");

    // Invalid code stays in dialog and shows inline alert.
    user.fill("Pairing code", "mia1-invalid");
    user.click("Connect");
    assert_eq!(
        user.names(Role::Alert),
        ["The pairing code was rejected, expired, or used already."]
    );

    // Valid code pairs, closes dialog, and activates studio.example.
    user.fill("Pairing code", "mia1-studio");
    user.click("Connect");
    assert_eq!(user.backstage.remote_line.borrow().as_ref(), Some(&studio));
    assert_eq!(
        *user.backstage.switched_to.borrow(),
        [EnvironmentTarget::Remote(studio.device_id)]
    );

    // Open Settings -> Other devices and manage multiple environments.
    user.click("Settings");
    user.click("Other devices");
    assert!(user.everything().contains("Environments"));
    assert!(user.everything().contains("studio.example"));
    assert!(user.everything().contains("198.51.100.10:7443"));

    // Pair a second remote while already connected to studio.example.
    user.click("Connect to another computer");
    user.fill("Pairing code", "mia1-prod");
    user.click("Connect");
    assert_eq!(user.backstage.remote_line.borrow().as_ref(), Some(&prod));
    assert_eq!(user.backstage.saved_remotes.borrow().len(), 2);

    // Leave settings and switch back to This computer from the header switcher.
    user.click("Leave the settings");
    user.show(Ok(sample::workbench(Language::EN)));
    user.click("prod.example");
    user.choose("This computer");
    assert!(user.backstage.remote_line.borrow().is_none());
    assert_eq!(
        user.backstage.switched_to.borrow().last().copied(),
        Some(EnvironmentTarget::Local)
    );
    assert_eq!(
        user.backstage.saved_remotes.borrow().len(),
        2,
        "switching to local must keep saved remotes"
    );

    // Command palette lists inactive environments and connect action.
    user.press("ctrl-k");
    user.type_in("Switch to studio.example");
    user.press("enter");
    assert_eq!(
        user.backstage.switched_to.borrow().last().copied(),
        Some(EnvironmentTarget::Remote(studio.device_id))
    );
}

#[gpui_kit::test]
async fn settings_renames_and_removes_saved_environments_with_confirmation(
    cx: &mut TestAppContext,
) {
    let studio = remote(201, "studio.example", "198.51.100.10:7443");
    let prod = remote(202, "prod.example", "198.51.100.20:7443");
    let backstage = Backstage::default();
    backstage
        .saved_remotes
        .borrow_mut()
        .extend([studio.clone(), prod.clone()]);
    let mut user = User::with(Ok(Arc::new(sample::workbench(Language::EN))), backstage, cx).await;

    user.click("Settings");
    user.click("Other devices");
    assert!(user.everything().contains("studio.example"));
    assert!(user.everything().contains("prod.example"));

    // Rename studio.example via its row menu.
    user.click("studio.example, More");
    user.choose("Rename");
    user.fill("Environment name", "home-studio");
    user.click("Save");
    assert_eq!(
        *user.backstage.renamed_envs.borrow(),
        [(studio.device_id, "home-studio".into())]
    );
    user.show(Ok(sample::workbench(Language::EN)));
    assert!(user.everything().contains("home-studio"));

    // Remove prod.example via its row menu (asks once before forgetting).
    user.click("prod.example, More");
    user.choose("Remove");
    assert!(user.everything().contains("Remove prod.example?"));
    user.click("Remove");
    assert_eq!(*user.backstage.forgotten_envs.borrow(), [prod.device_id]);
    assert_eq!(user.backstage.saved_remotes.borrow().len(), 1);
}

#[gpui_kit::test]
async fn unreachable_remote_and_trouble_screen_switch_to_local_without_forgetting_remote(
    cx: &mut TestAppContext,
) {
    let studio = remote(301, "studio.example", "198.51.100.10:7443");
    let backstage = Backstage::default();
    backstage.saved_remotes.borrow_mut().push(studio.clone());
    backstage.remote_line.replace(Some(studio.clone()));
    let mut user = User::with(Ok(Arc::new(Workbench::default())), backstage, cx).await;

    // While reconnecting, user can still switch back to local in one click without losing pairing.
    user.miss_service(Some(Away::Returning));
    assert!(user.sees("Work on this computer"));
    user.click("Work on this computer");
    assert_eq!(
        *user.backstage.switched_to.borrow(),
        [EnvironmentTarget::Local]
    );
    assert!(user.backstage.forgotten_envs.borrow().is_empty());
    assert_eq!(user.backstage.saved_remotes.borrow().len(), 1);

    // Fatal remote error also switches cleanly without forgetting.
    user.backstage.remote_line.replace(Some(studio.clone()));
    user.miss_service(Some(Away::Lost("version mismatch".into())));
    user.click("Work on this computer");
    assert_eq!(
        user.backstage.switched_to.borrow().last().copied(),
        Some(EnvironmentTarget::Local)
    );
    assert!(user.backstage.forgotten_envs.borrow().is_empty());

    // Even a remote Trouble screen offers switching back to this computer.
    user.backstage.remote_line.replace(Some(studio));
    user.show(Err(Trouble {
        cause: DataError::Unreachable("disk full".into()),
        folder: "/srv/mia".into(),
    }));
    assert!(user.sees("Work on this computer"));
    user.click("Work on this computer");
    assert_eq!(
        user.backstage.switched_to.borrow().last().copied(),
        Some(EnvironmentTarget::Local)
    );
}

#[gpui_kit::test]
async fn main_window_reconnect_flushes_old_memory_closes_dialogs_and_swaps_workbench(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    // Open a dialog before reconnecting to confirm reconnect dismisses it cleanly.
    user.click("This computer");
    user.choose("Connect to another computer");
    assert!(user.sees("Pairing code"));

    let studio = remote(401, "studio.example", "198.51.100.10:7443");
    let next_host = Backstage::default();
    next_host.saved_remotes.borrow_mut().push(studio.clone());
    next_host.remote_line.replace(Some(studio));
    let mut remote_wb = Workbench::default();
    remote_wb.projects.push(mia_domain::Project {
        id: sample::id(77),
        name: "remote-only-repo".into(),
        path: "/srv/remote-only-repo".into(),
        trusted: true,
        lasting_logins: false,
        leftovers: Vec::new(),
    });

    let window_entity = user.window.clone();
    let handle = user.handle;
    user.cx
        .update_window(handle, |_, window, cx| {
            window_entity.update(cx, |win, cx| {
                let _ = win.flush_memory(cx);
                win.reconnect(Ok(Arc::new(remote_wb)), next_host, window, cx);
            });
        })
        .unwrap();
    user.cx.run_until_parked();

    assert!(!user.sees("Pairing code"));
    assert!(user.everything().contains("studio.example"));
    assert!(user.everything().contains("remote-only-repo"));
}

#[gpui_kit::test]
async fn connect_errors_and_remote_lost_warning_localize_across_languages(cx: &mut TestAppContext) {
    let studio = remote(501, "studio.example", "198.51.100.10:7443");
    let backstage = Backstage::default();
    backstage.saved_remotes.borrow_mut().push(studio.clone());
    backstage.remote_line.replace(Some(studio));
    let wb = sample::workbench(Language::EN);
    let mut user = User::with(Ok(Arc::new(wb)), backstage, cx).await;
    user.press("ctrl-,");
    user.click("简体中文");
    user.click("退出设置");

    // Connect modal shows localized Simplified Chinese errors instead of English strings.
    user.click("studio.example");
    user.choose("连接到另一台电脑");
    user.fill("配对码", "not-a-code");
    user.click("连接");
    assert_eq!(user.names(Role::Alert), ["配对码无效。"]);
    user.fill("配对码", "mia1-expired");
    user.click("连接");
    assert_eq!(
        user.names(Role::Alert),
        ["配对码已被拒绝、已过期或已使用。"]
    );
    user.click("取消");

    // Lost remote warning band localizes TurnedAway and VersionMismatch in Simplified Chinese.
    user.miss_service(Some(Away::RemoteLost(mia_domain::ConnectError::TurnedAway)));
    let turned_away = user.everything();
    assert!(
        turned_away.contains("此设备已被撤回，或另一台电脑已关闭远程连接。"),
        "{turned_away}"
    );
    assert!(!turned_away.contains("turned away"), "{turned_away}");

    user.miss_service(Some(Away::RemoteLost(
        mia_domain::ConnectError::VersionMismatch {
            service_version: "0.9.9".into(),
            window_version: "0.0.7".into(),
        },
    )));
    let mismatch = user.everything();
    assert!(
        mismatch.contains("另一台电脑运行的是 Mia 0.9.9，本机为 0.0.7。"),
        "{mismatch}"
    );
    assert!(!mismatch.contains("runs Mia"), "{mismatch}");

    // Switching language to Japanese immediately localizes the active Lost warning band too.
    user.press("ctrl-,");
    user.click("日本語");
    user.click("設定を閉じる");
    let ja = user.everything();
    assert!(ja.contains("接続先のコンピューターのMiaは"), "{ja}");
    assert!(!ja.contains("runs Mia"), "{ja}");
}

#[gpui_kit::test]
async fn fresh_empty_remote_leaves_settings_and_pages_via_back_and_escape(cx: &mut TestAppContext) {
    let studio = remote(601, "studio.example", "198.51.100.10:7443");
    let backstage = Backstage::default();
    backstage.saved_remotes.borrow_mut().push(studio.clone());
    backstage.remote_line.replace(Some(studio));
    let mut workbench = Workbench::default();
    workbench.projects.push(mia_domain::Project {
        id: sample::id(1),
        name: "fresh-repo".into(),
        path: "/srv/fresh-repo".into(),
        trusted: true,
        lasting_logins: false,
        leftovers: Vec::new(),
    });
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    assert!(user.sees("What is to be done"));

    // Leaving Settings by clicking Back returns to Start on an empty remote.
    user.press("ctrl-,");
    assert!(user.sees("Leave the settings"));
    user.click("Leave the settings");
    assert!(user.sees("What is to be done"));
    assert!(!user.sees("Leave the settings"));

    // Leaving Settings with Escape also returns to Start on an empty remote.
    user.press("ctrl-,");
    assert!(user.sees("Leave the settings"));
    user.press("escape");
    assert!(user.sees("What is to be done"));
    assert!(!user.sees("Leave the settings"));

    // With the side column folded on an empty remote, non-Start pages offer Back to the sessions
    // and accept Escape to return to Start.
    user.press("ctrl-b");
    user.open("Overview");
    assert!(user.sees("Back to the sessions"));
    user.click("Back to the sessions");
    assert!(user.sees("What is to be done"));

    user.open("Projects");
    assert!(user.sees("Back to the sessions"));
    user.press("escape");
    assert!(user.sees("What is to be done"));

    // On Start itself when there are no bots or sessions yet, Back to the sessions stays hidden
    // and Escape keeps Start open.
    user.press("ctrl-b");
    user.click_in("column", "fresh-repo");
    user.press("ctrl-b");
    assert!(!user.sees("Back to the sessions"));
    user.press("escape");
    assert!(user.sees("What is to be done"));
}
