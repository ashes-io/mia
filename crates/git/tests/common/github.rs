//! A server that the real `gh` takes for GitHub. It knows one repository, `ashes/decoder`.
//!
//! `gh` reaches the host `github.localhost` without encryption, and like every other program it
//! goes through the proxy that is set. So the server can have any port.

use std::{
    ffi::OsString,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

use serde_json::{Value, json};

use super::{User, write};

pub struct Server {
    address: String,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// As in GitHub's GraphQL interface.
    pull_requests: Vec<Value>,
    /// What was asked for in order to create them.
    created: Vec<Value>,
    /// The next answer to whoever wants to know what has happened.
    happened: Option<Answer>,
    /// What they wanted to know, in the variables of their query.
    wanted: Vec<Value>,
    broken: bool,
}

#[derive(Clone)]
pub struct Answer {
    pub status: &'static str,
    /// Each ends its line.
    pub headers: String,
    pub body: Value,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let state = Arc::<Mutex<State>>::default();
        thread::spawn({
            let state = state.clone();
            move || {
                for stream in listener.incoming() {
                    serve(&stream.unwrap(), &state);
                }
            }
        });
        Self { address, state }
    }

    /// The environment of a user who has signed in here.
    pub fn sign_in(&self, user: &User) -> Vec<(OsString, OsString)> {
        write(
            &user.folder,
            ".config/gh/hosts.yml",
            "github.localhost:\n    oauth_token: dummy\n    user: qing\n    git_protocol: https\n",
        );
        self.environment(user)
    }

    pub fn environment(&self, user: &User) -> Vec<(OsString, OsString)> {
        let mut environment = user.environment();
        environment.push((
            "http_proxy".into(),
            format!("http://{}", self.address).into(),
        ));
        environment
    }

    pub fn created(&self) -> Vec<Value> {
        self.state.lock().unwrap().created.clone()
    }

    /// Changes what GitHub knows about the only pull request.
    pub fn change(&self, fields: Value) {
        let mut state = self.state.lock().unwrap();
        let pull_request = state.pull_requests[0].as_object_mut().unwrap();
        pull_request.extend(fields.as_object().unwrap().clone());
    }

    /// What to answer from now on to whoever wants to know what has happened.
    pub fn answer_with(&self, answer: Answer) {
        self.state.lock().unwrap().happened = Some(answer);
    }

    pub fn wanted(&self) -> Vec<Value> {
        self.state.lock().unwrap().wanted.clone()
    }

    pub fn break_down(&self) {
        self.state.lock().unwrap().broken = true;
    }
}

/// A new pull request of which nobody has said anything yet.
pub fn pull_request() -> Value {
    json!({
        "id": "PR_12",
        "number": 12,
        "url": "http://github.localhost/ashes/decoder/pull/12",
        "baseRefName": "main",
        "state": "OPEN",
        "isDraft": false,
        "headRefOid": "0123456789012345678901234567890123456789",
        "reviewDecision": null,
        "reviewRequests": { "nodes": [] },
        "statusCheckRollup": checks(json!([])),
    })
}

/// The checks of the last commit, as GitHub nests them.
pub fn checks(checks: Value) -> Value {
    let contexts = json!({ "nodes": checks, "pageInfo": { "hasNextPage": false } });
    json!({ "nodes": [{ "commit": { "statusCheckRollup": { "contexts": contexts } } }] })
}

fn serve(stream: &TcpStream, state: &Mutex<State>) {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let Answer {
        status,
        headers,
        body,
    } = answer(&body, &mut state.lock().unwrap());
    let body = body.to_string();
    let length = body.len();
    let _ = write!(
        &*stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\
         {headers}Connection: close\r\n\r\n{body}"
    );
}

fn answer(request: &[u8], state: &mut State) -> Answer {
    let request: Value = serde_json::from_slice(request).unwrap_or_default();
    let query = request["query"].as_str().unwrap_or_default();
    let has = |name: &str| query.contains(name);
    if state.broken {
        return Answer {
            status: "502 Bad Gateway",
            headers: String::new(),
            body: json!({ "message": "Something went wrong" }),
        };
    }
    if has("query Events(") {
        state.wanted.push(request["variables"].clone());
        return state.happened.clone().expect("a test says what happened");
    }
    let data = if has("mutation PullRequestCreate(") {
        state.created.push(request["variables"]["input"].clone());
        let created = pull_request();
        state.pull_requests.push(created.clone());
        json!({ "createPullRequest": { "pullRequest": created } })
    } else if has("query PullRequestList(") || has("query PullRequestForBranch(") {
        let found = &state.pull_requests;
        json!({ "repository": { "pullRequests": {
            "totalCount": found.len(), "nodes": found, "pageInfo": { "hasNextPage": false },
        } } })
    } else if has("query PullRequestByNumber(") {
        json!({ "repository": { "pullRequest": state.pull_requests[0] } })
    } else if has("query RepositoryInfo(") {
        json!({ "repository": {
            "id": "R_1", "name": "decoder", "owner": { "login": "ashes" },
            "viewerPermission": "WRITE", "defaultBranchRef": { "name": "main" },
        } })
    } else {
        panic!("gh asks something new: {query}");
    };
    Answer {
        status: "200 OK",
        headers: String::new(),
        body: json!({ "data": data }),
    }
}
