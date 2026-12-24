use std::{
    collections::HashMap,
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, LazyLock, Mutex},
    thread,
    time::Duration,
};

/// A small web site: the files in `site`, what a test puts there, and the few places that need a
/// server.
pub struct Site {
    port: u16,
    added: Arc<Added>,
}

type Added = Mutex<HashMap<String, Vec<u8>>>;

struct Request {
    path: String,
    query: String,
    cookie: String,
    body: Vec<u8>,
}

impl Site {
    /// The site that all tests of a program visit.
    pub fn shared() -> &'static Self {
        static SITE: LazyLock<Site> = LazyLock::new(Site::open);
        &SITE
    }

    fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("it is bound").port();
        let added = Arc::<Added>::default();
        let site = Self {
            port,
            added: added.clone(),
        };
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let added = added.clone();
                // Browsers open connections that they may never use.
                thread::spawn(move || serve(stream, &added));
            }
        });
        site
    }

    pub fn put(&self, path: &str, content: impl Into<Vec<u8>>) {
        self.added
            .lock()
            .unwrap()
            .insert(path.into(), content.into());
    }

    pub fn page(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{path}", self.port)
    }

    /// The same site under a name that browsers take for another one.
    pub fn elsewhere(&self, path: &str) -> String {
        format!("http://localhost:{}/{path}", self.port)
    }
}

fn serve(stream: TcpStream, added: &Added) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let target = line.split(' ').nth(1)?.trim_start_matches('/').to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut request = Request {
        path: path.to_owned(),
        query: query.to_owned(),
        cookie: String::new(),
        body: Vec::new(),
    };
    let mut length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim_end().split_once(": ") else {
            break;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().ok()?,
            "cookie" => request.cookie = value.to_owned(),
            _ => {}
        }
    }
    request.body.resize(length, 0);
    reader.read_exact(&mut request.body).ok()?;

    let mut stream = stream;
    if request.path == "endless" {
        stream
            .write_all(b"HTTP/1.1 200 -\r\nContent-Length: 1000000\r\n\r\nsome bytes")
            .ok()?;
        // Until the visitor has had enough.
        reader.read_line(&mut line).ok()?;
        return None;
    }
    let content = added.lock().unwrap().get(&request.path).cloned();
    let (status, headers, body) = match content {
        Some(content) => (200, String::new(), content),
        None => answer(&request),
    };
    let head = format!(
        "HTTP/1.1 {status} -\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(&body).ok()
}

fn answer(request: &Request) -> (u16, String, Vec<u8>) {
    let html = "Content-Type: text/html; charset=utf-8\r\n".to_owned();
    match request.path.as_str() {
        // Shows the cookie that arrived, and sets another if asked to.
        "cookie" => {
            let arrived = format!("<title>cookie</title><p>{}</p>", request.cookie);
            let set = match request.query.as_str() {
                "" => html,
                cookie => format!("{html}Set-Cookie: {}\r\n", cookie.replace("%20", " ")),
            };
            (200, set, arrived.into())
        }
        "report" => {
            let headers =
                "Content-Disposition: attachment; filename*=UTF-8''%E6%8A%A5%E5%91%8A.csv\r\n";
            (200, headers.into(), "id,name\n1,甲\n".into())
        }
        // Answers slowly, so the page has to say when it is done.
        "save" => {
            thread::sleep(Duration::from_millis(400));
            (200, String::new(), request.body.clone())
        }
        "slow" => {
            thread::sleep(Duration::from_millis(600));
            (200, html, "<title>Slow</title>".into())
        }
        "upload" => (200, String::new(), request.body.clone()),
        "go" => (302, format!("Location: {}\r\n", request.query), Vec::new()),
        "locked" => {
            let headers = format!("{html}WWW-Authenticate: Basic realm=\"here\"\r\n");
            (401, headers, "<title>Locked</title>".into())
        }
        "broken" => (500, html, "<title>Broken</title>".into()),
        page => {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../browser/tests/site");
            match fs::read(Path::new(folder).join(page).with_extension("html")) {
                Ok(page) => (200, html, page),
                Err(_) => (404, html, "<title>Nothing here</title>".into()),
            }
        }
    }
}
