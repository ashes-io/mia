//! What keeps mia from opening its window is said where the user sees it.

use std::{fs, process::Stdio};

use crate::{desktop::*, notices::Notices};

/// Starts mia, which cannot open its window, and returns what the desktop shows.
#[track_caller]
fn complaint(desktop: &Desktop) -> (String, String) {
    let notices = Notices::on(desktop);
    assert!(!desktop.start(&[]).ends().success());
    notices.sees_one()
}

#[test]
fn without_a_desktop_mia_says_that_it_needs_one() {
    let desktop = Desktop::new();
    let mut mia = desktop.command(program());
    let mia = mia.env_remove("DISPLAY").stderr(Stdio::piped());
    let output = mia.output().unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8(output.stderr).unwrap();
    let expected = "mia: There is no desktop here. Mia needs one with Wayland or X11.\n";
    assert_eq!(said, expected);
}

#[test]
fn a_desktop_that_cannot_be_reached_is_named() {
    let mut desktop = Desktop::new();
    desktop.set("DISPLAY", ":77");
    let (_, complaint) = complaint(&desktop);
    assert!(
        complaint.contains("The desktop cannot be reached"),
        "{complaint}"
    );
    assert!(complaint.contains(":77"), "{complaint}");
}

#[test]
fn without_a_driver_for_the_graphics_card_mia_names_the_package() {
    let mut desktop = Desktop::new();
    // Neither for Vulkan nor for OpenGL, which would do. Older systems do not know the newer name of
    // the first, `VK_DRIVER_FILES`.
    for drivers in ["VK_ICD_FILENAMES", "__EGL_VENDOR_LIBRARY_FILENAMES"] {
        desktop.set(drivers, "/nothing");
    }
    desktop.set("LANG", "zh_CN.UTF-8");
    let (title, complaint) = complaint(&desktop);
    assert_eq!(title, "无法打开 Mia 的窗口");
    assert!(complaint.contains("mesa-vulkan-drivers"), "{complaint}");
}

#[test]
fn the_report_of_a_crash_is_kept_until_the_next_one() {
    let desktop = Desktop::new();
    fs::create_dir_all(desktop.data()).unwrap();
    let report = desktop.data().join("crash.txt");
    fs::write(&report, "a report").unwrap();
    let (_mia, window) = desktop.open();
    desktop.close(&window);
    assert!(!report.exists());
    let kept = fs::read_to_string(desktop.data().join("last-crash.txt"));
    assert_eq!(kept.unwrap(), "a report");
}
