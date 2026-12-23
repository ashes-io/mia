//! The mock API for tests that are not written in Rust. Scripts go in and requests come out, as
//! lines of JSON; the crate's documentation shows how.

use std::{env, error::Error, io, process, thread};

use mock_api::{MockApi, Model, Received, Reply};
use serde::{Deserialize, Serialize};

/// A line of input.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    Agent(Reply),
    AgentAlways(Reply),
    Plain(Reply),
    PlainAlways(Reply),
    Release(String),
    Models(Vec<Model>),
}

/// A line of output.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Event<'a> {
    Url(String),
    #[serde(untagged)]
    Received(&'a Received),
}

fn main() -> Result<(), Box<dyn Error>> {
    let mock = MockApi::start_on(port()?)?;
    print(&Event::Url(mock.url()))?;
    thread::scope(|threads| {
        threads.spawn(|| {
            for (number, line) in (1..).zip(io::stdin().lines()) {
                if let Err(error) = line.map_err(Into::into).and_then(|line| obey(&mock, &line)) {
                    eprintln!("mock-api: line {number} of the input: {error}");
                    process::exit(2);
                }
            }
        });
        let mut printed = 0;
        loop {
            let received = mock.wait_for(printed + 1);
            for request in &received[printed..] {
                print(&Event::Received(request))?;
            }
            printed = received.len();
        }
    })
}

fn port() -> Result<u16, Box<dyn Error>> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    match &arguments[..] {
        [] => Ok(0),
        [flag, port] if flag == "--port" => Ok(port.parse()?),
        _ => Err("usage: mock-api [--port <number>]".into()),
    }
}

fn obey(mock: &MockApi, line: &str) -> Result<(), Box<dyn Error>> {
    match serde_json::from_str(line)? {
        Command::Agent(reply) => mock.agent.push(reply),
        Command::AgentAlways(reply) => mock.agent.always(reply),
        Command::Plain(reply) => mock.plain.push(reply),
        Command::PlainAlways(reply) => mock.plain.always(reply),
        Command::Release(name) => mock.release(name),
        Command::Models(models) => mock.offer(models),
    }
    Ok(())
}

fn print(event: &Event) -> Result<(), Box<dyn Error>> {
    println!("{}", serde_json::to_string(event)?);
    Ok(())
}
