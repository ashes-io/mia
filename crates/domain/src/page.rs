use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// Names a page in the browser. No number is used twice while mia runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PageId(pub u32);

/// What an agent waits for on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Until {
    /// The page has finished loading.
    Loaded,
    /// The page is at this address.
    Address(String),
    /// An element matches this CSS selector.
    Present(String),
    /// No element matches this CSS selector.
    Absent(String),
    /// This JavaScript expression is true.
    Script(String),
}

/// What a session needs the user for with its pages, and what the user has allowed it there.
///
/// The agent does not wait for the user. It hears what has come of it as soon as it is idle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequests {
    open: Vec<PageRequest>,
    news: Vec<PageNews>,
    permits: Vec<Permit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequest {
    pub wish: Wish,
    pub since: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    Permit(Permit),
    /// To get this page back, which the user has control of.
    Page {
        page: PageId,
        /// What the agent has given it to the user for. Nothing if the user took it.
        reason: Option<String>,
    },
}

/// Something that an agent may do in the browser only once the user has allowed it. That holds
/// for as long as the session lasts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Permit {
    /// Open pages of a host in a private network.
    #[error("open pages of {host}, which is in a private network")]
    Host { host: String },
    /// Give these files to a page of this host.
    #[error("upload {} to {to}", list(files))]
    Upload { files: Vec<PathBuf>, to: String },
}

/// What has come of a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageNews {
    Allowed(Permit),
    Refused(Permit),
    /// The agent has control of this page again.
    Back(PageId),
    /// This page was closed while the user had control of it.
    Gone(PageId),
}

impl PageRequests {
    /// What the user has not dealt with yet, the oldest first.
    pub fn open(&self) -> &[PageRequest] {
        &self.open
    }

    /// What the agent has not heard yet.
    pub fn news(&self) -> &[PageNews] {
        &self.news
    }

    pub fn permits(&self) -> &[Permit] {
        &self.permits
    }

    /// The agent needs something. It may say so more than once.
    pub fn ask(&mut self, wish: Wish, now: Timestamp) {
        let is_known = self
            .open
            .iter()
            .any(|request| match (&request.wish, &wish) {
                (Wish::Page { page, .. }, Wish::Page { page: other, .. }) => page == other,
                (known, wish) => known == wish,
            });
        if !is_known {
            self.open.push(PageRequest { wish, since: now });
        }
    }

    /// The user has decided. False if nobody has asked for this.
    pub fn decide(&mut self, permit: &Permit, allowed: bool) -> bool {
        let is_open = self.close(|wish| matches!(wish, Wish::Permit(asked) if asked == permit));
        if is_open && allowed {
            self.permits.push(permit.clone());
            self.news.push(PageNews::Allowed(permit.clone()));
        } else if is_open {
            self.news.push(PageNews::Refused(permit.clone()));
        }
        is_open
    }

    /// The user does not have control of this page any more, for one reason or the other.
    pub fn is_settled(&mut self, id: PageId, exists: bool) {
        if self.close(|wish| matches!(wish, Wish::Page { page, .. } if *page == id)) {
            self.news.push(match exists {
                true => PageNews::Back(id),
                false => PageNews::Gone(id),
            });
        }
    }

    fn close(&mut self, which: impl Fn(&Wish) -> bool) -> bool {
        let before = self.open.len();
        self.open.retain(|request| !which(&request.wish));
        self.open.len() < before
    }

    /// The agent has heard this.
    pub fn told(&mut self, news: &[PageNews]) {
        self.news.retain(|known| !news.contains(known));
    }

    /// The agent will not go on, or not with the browser.
    pub fn withdraw(&mut self) {
        self.open.clear();
        self.news.clear();
    }
}

fn list(files: &[PathBuf]) -> String {
    let names = files.iter().map(|file| file.display().to_string());
    names.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    fn host(host: &str) -> Permit {
        Permit::Host { host: host.into() }
    }

    #[test]
    fn what_the_user_allows_holds_and_what_they_refuse_can_be_asked_again() {
        let (nas, router) = (host("nas"), host("router"));
        let mut requests = PageRequests::default();
        requests.ask(Wish::Permit(nas.clone()), at(1));
        requests.ask(Wish::Permit(router.clone()), at(2));
        requests.ask(Wish::Permit(nas.clone()), at(3));
        let since: Vec<_> = requests.open().iter().map(|it| it.since).collect();
        assert_eq!(since, [at(1), at(2)]);

        assert!(requests.decide(&nas, true));
        assert!(requests.decide(&router, false));
        assert!(!requests.decide(&router, true), "nobody asks any more");
        assert_eq!(requests.permits(), std::slice::from_ref(&nas));
        let news = [PageNews::Allowed(nas), PageNews::Refused(router.clone())];
        assert_eq!(requests.news(), news);

        requests.told(&news[..1]);
        assert_eq!(requests.news(), &news[1..]);
        requests.ask(Wish::Permit(router), at(4));
        assert_eq!(requests.open().len(), 1);
    }

    #[test]
    fn an_agent_hears_of_a_page_once_and_only_if_it_waits_for_it() {
        let mut requests = PageRequests::default();
        requests.is_settled(PageId(3), true);
        assert_eq!(requests.news(), []);

        let login = Wish::Page {
            page: PageId(3),
            reason: Some("Sign in, please.".into()),
        };
        requests.ask(login.clone(), at(1));
        let again = Wish::Page {
            page: PageId(3),
            reason: None,
        };
        requests.ask(again, at(2));
        assert_eq!(requests.open()[0].wish, login);
        assert_eq!(requests.open().len(), 1);
        requests.is_settled(PageId(4), false);
        requests.is_settled(PageId(3), true);
        requests.is_settled(PageId(3), false);
        assert_eq!(requests.news(), [PageNews::Back(PageId(3))]);
        assert_eq!(requests.open(), []);
    }
}
