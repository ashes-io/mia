//! Windows and a service with a real engine, on both ends of a real socket. The agents are played
//! by the tests.
#![cfg(all(unix, feature = "service"))]

mod afar;
#[expect(dead_code, reason = "the tests of the engine need more of it")]
#[path = "../../../engine/tests/engine/agent.rs"]
mod agent;
#[expect(dead_code, reason = "the tests of the engine need more of it")]
#[path = "../../../engine/tests/engine/bench.rs"]
mod bench;
mod browser;
mod house;
mod losing;
mod meeting;
mod pages;
mod remote;
mod secrets;
mod terminals;
mod windows;
mod words;
