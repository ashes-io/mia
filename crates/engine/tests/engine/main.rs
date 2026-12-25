//! The engine as the window and the agents see it: commands go in, and what comes of them is
//! seen in the workbench, in the sessions and at the agents. The agents are played by the tests.

mod acts;
mod agent;
mod automations;
mod bench;
mod bots;
mod browser;
#[path = "../../../models/tests/common/desktop.rs"]
#[allow(dead_code, reason = "each test program uses a part of this")]
mod desktop;
mod drafts;
mod github;
mod items;
mod judging;
mod landing;
mod leading;
mod leftovers;
mod messages;
mod missions;
mod modes;
mod pages;
mod pictures;
mod projects;
mod proposals;
mod quitting;
mod recovery;
#[path = "../../../git/tests/common/script.rs"]
mod script;
mod secrets;
mod sessions;
#[path = "../../../browser/tests/common/site.rs"]
#[allow(dead_code, reason = "each test program uses a part of this")]
mod site;
mod spaces;
mod staff;
mod watching;
mod workers;
mod workflows;
