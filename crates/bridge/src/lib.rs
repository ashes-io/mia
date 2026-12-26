//! How running agents reach mia.
//!
//! mia listens on a private Unix socket. Each session has a token, and only that token says who
//! is calling. Agents hold the other end through two small programs that mia puts into their
//! configuration: [`mcp`], an MCP server with the tools of the session's role, and [`hook`],
//! which reports what an agent's hook says and can wait for mail.
//!
//! [`Bridge`] turns what arrives into [`Request`]s for the engine. Everything in a request except
//! its session was written by an agent: it is data, never a command to run or a path to open.

mod bridge;
mod debugging;
mod listener;
mod mcp;
mod pages;
mod program;
mod request;
mod tools;
mod wire;

pub use bridge::Bridge;
pub use debugging::{
    Button, DebugCall, DebugQuestion, Debugging, MiaCall, Spot, Surface, WindowCall,
};
pub use mia_domain::Until;
pub use pages::{PageCall, PageNumber, Wait};
pub use program::{debug, debug_with, hook, hook_with, mcp, mcp_with};
pub use request::{Ask, Gone, HookInput, HookOutput, Request, Responder, ToolResult};
pub use tools::{
    Call, Fault, FormationName, InMission, ItemChange, ItemUpdate, NewAutomation, NewFinding,
    NewJudgement, NewMember, NewMission, NewPart, NewPost, NewRequirement, NewWake, Offers,
    Reading, Report, SendKind, UserQuestion, may_be_mias, names,
};
