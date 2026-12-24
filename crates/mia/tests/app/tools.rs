//! `mia mcp` as whoever debugs mia uses it.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::RgbImage;
use serde_json::{Value, json};

use crate::desktop::*;

/// An MCP client with the tools of `mia mcp`.
pub struct Tools {
    server: Child,
    stdin: ChildStdin,
    answers: Receiver<Value>,
    /// How many requests there were.
    asked: u64,
}

impl Tools {
    pub fn on(desktop: &Desktop, arguments: &[&str]) -> Self {
        let mut server = desktop.command(program());
        let mut server = server
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let said = BufReader::new(server.stdout.take().unwrap());
        let (tell, answers) = mpsc::channel();
        thread::spawn(move || {
            for line in said.lines().map_while(Result::ok) {
                let _ = tell.send(serde_json::from_str(&line).unwrap());
            }
        });
        let mut tools = Self {
            stdin: server.stdin.take().unwrap(),
            server,
            answers,
            asked: 0,
        };
        let about = tools.ask("initialize", json!({"protocolVersion": "2025-11-25"}));
        assert!(about["instructions"].as_str().unwrap().contains("--debug"));
        tools
    }

    #[track_caller]
    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        self.send(method, params);
        self.answer()
    }

    pub fn send(&mut self, method: &str, params: Value) {
        self.asked += 1;
        let request =
            json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params});
        writeln!(self.stdin, "{request}").unwrap();
    }

    #[track_caller]
    pub fn answer(&mut self) -> Value {
        let mut answer = self.answers.recv_timeout(PATIENCE).expect("no answer");
        assert_eq!(answer["id"], self.asked, "{answer}");
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].take()
    }

    /// The only thing that a tool answers with, or why it refused.
    #[track_caller]
    pub fn result(answer: &Value) -> Result<Value, String> {
        let [content] = &answer["content"].as_array().unwrap()[..] else {
            panic!("{answer}");
        };
        match answer["isError"].as_bool().unwrap() {
            true => Err(content["text"].as_str().unwrap().into()),
            false => Ok(content.clone()),
        }
    }

    #[track_caller]
    pub fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let answer = self.ask("tools/call", json!({"name": tool, "arguments": arguments}));
        let content = Self::result(&answer)?;
        Ok(serde_json::from_str(content["text"].as_str().unwrap()).unwrap())
    }

    #[track_caller]
    pub fn does(&mut self, tool: &str, arguments: Value) -> Value {
        self.call(tool, arguments)
            .unwrap_or_else(|refusal| panic!("{tool}: {refusal}"))
    }

    #[track_caller]
    pub fn picture(&mut self, arguments: Value) -> RgbImage {
        let call = json!({"name": "browser_screenshot", "arguments": arguments});
        let content = Self::result(&self.ask("tools/call", call)).unwrap();
        assert_eq!(content["mimeType"], "image/png");
        let png = BASE64_STANDARD.decode(content["data"].as_str().unwrap());
        image::load_from_memory(&png.unwrap()).unwrap().into_rgb8()
    }

    #[track_caller]
    pub fn outline(&mut self) -> String {
        let snapshot = self.does("browser_snapshot", json!({"page": "mia"}));
        snapshot["untrusted_content"].as_str().unwrap().into()
    }

    /// The window is open and has come to rest.
    #[track_caller]
    pub fn wait_for_window(&mut self, desktop: &Desktop) {
        let arguments = json!({"page": "mia", "loaded": true});
        desktop.wait_until("the tools of mia", |_| {
            self.call("browser_wait", arguments.clone()).is_ok()
        });
    }

    #[track_caller]
    pub fn waits_for(&mut self, words: &str) {
        let arguments = json!({"page": "mia", "present": words, "seconds": 50});
        if let Err(refusal) = self.call("browser_wait", arguments) {
            panic!("no {words}: {refusal}\n{}", self.outline());
        }
    }

    /// The first thing in the window whose line has these words.
    #[track_caller]
    pub fn sees(&mut self, words: &str) -> Seen {
        let outline = self.outline();
        let line = outline.lines().find(|line| line.contains(words));
        Seen::read(line.unwrap_or_else(|| panic!("no {words} in\n{outline}")))
    }

    #[track_caller]
    pub fn fills(&mut self, words: &str, text: &str) {
        let element = self.sees(words).number;
        let field = json!({"page": "mia", "element": element, "text": text});
        self.does("browser_fill", field);
    }

    #[track_caller]
    pub fn clicks(&mut self, words: &str) {
        let element = self.sees(words).number;
        self.does("browser_click", json!({"page": "mia", "element": element}));
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// One line of an outline.
pub struct Seen {
    pub line: String,
    pub number: Option<u32>,
    /// Left, top, width and height.
    pub room: [u32; 4],
}

impl Seen {
    pub fn read(line: &str) -> Self {
        let number = line.rsplit_once(" [").and_then(|(_, number)| {
            let number = number.strip_suffix(']')?;
            number.parse().ok()
        });
        let room = line.split_once(" box=").unwrap().1;
        let room = room.split(' ').next().unwrap();
        let room = room.split(',').map(|edge| edge.parse().unwrap());
        Self {
            line: line.into(),
            number,
            room: room.collect::<Vec<_>>().try_into().unwrap(),
        }
    }
}
