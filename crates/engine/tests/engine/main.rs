//! The engine as the window and the agents see it: commands go in, and what comes of them is
//! seen in the workbench, in the sessions and at the agents. The agents are played by the tests.

mod acts;
mod agent;
mod automations;
mod bench;
mod blocking;
mod board;
mod bots;
mod browser;
mod drafts;
mod github;
mod isolation;
mod items;
mod judging;
mod landing;
mod leading;
mod leftovers;
mod memory;
mod messages;
mod mission_landing;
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
mod templates;
mod watching;
mod workers;
mod workflows;
