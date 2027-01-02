//! What an agent has done with mia's own tools: a line for each kind, in which the names of items,
//! workers and whoever got a message lead there.

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{
    Act, AutomationId, ChainId, Fate, ItemId, ItemState, Kind, MessageId, MissionId, PageAct,
    Party, SessionId, WorkKind, Workbench,
};

use super::{Conversation, find::Part, steps::in_card};
use crate::{
    ActivePalette as _, Icon, KeyboardRing as _, Language, Sign, TextSize as _,
    closeup::Place,
    height, pill, pt, radius, sign,
    window::{desk::Desk, entries::picture},
    work_icon,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    Item(ItemId),
    Session(SessionId),
    Chain(ChainId),
    Automation(AutomationId),
    Mission(MissionId),
}

#[derive(Clone, Debug, PartialEq)]
struct Name {
    text: SharedString,
    /// `None` if there is nothing that could be opened.
    goal: Option<Goal>,
}

impl Name {
    fn plain(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            goal: None,
        }
    }
}

/// Stand for the names, to find out where the language puts them.
pub(super) const MARKS: [&str; 2] = ["\u{E000}", "\u{E001}"];

/// What was done, with places for the names of what it was about.
pub(super) struct Sentence {
    l: Language,
    say: fn(Language, &[&str]) -> String,
    /// For each place in it. There are never more than there are marks.
    names: Vec<Vec<Name>>,
}

enum Piece<'a> {
    Words(String),
    Names(&'a [Name]),
}

impl Sentence {
    /// The whole of it.
    pub fn text(&self) -> String {
        let list = |names: &Vec<Name>| {
            let names: Vec<_> = names.iter().map(|name| &*name.text).collect();
            self.l.row(&names)
        };
        let names: Vec<_> = self.names.iter().map(list).collect();
        let names: Vec<_> = names.iter().map(|names| &**names).collect();
        (self.say)(self.l, &names)
    }

    fn form(&self) -> String {
        (self.say)(self.l, &MARKS[..self.names.len()])
    }

    fn pieces(&self) -> Vec<Piece<'_>> {
        let form = self.form();
        let mut pieces = Vec::new();
        let mut rest = &form[..];
        let mark = |rest: &str| {
            let found = MARKS.iter().enumerate();
            let found = found.filter_map(|(nth, mark)| Some((rest.find(mark)?, nth)));
            found.min()
        };
        while let Some((at, nth)) = mark(rest) {
            pieces.push(Piece::Words(rest[..at].trim().into()));
            pieces.push(Piece::Names(&self.names[nth]));
            rest = &rest[at + MARKS[nth].len()..];
        }
        pieces.push(Piece::Words(rest.trim().into()));
        pieces.retain(|piece| !matches!(piece, Piece::Words(words) if words.is_empty()));
        pieces
    }

    /// Takes in the name of the next one if nothing else tells the two apart.
    fn join(&mut self, next: &Self) -> bool {
        if self.form() != next.form() {
            return false;
        }
        match (&mut self.names[..], &next.names[..]) {
            ([], []) => true,
            ([names], [others]) => {
                for name in others {
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
                true
            }
            _ => false,
        }
    }
}

/// What was done, one thing after the other, as far as one sentence can tell it.
pub(super) struct Acts {
    places: Vec<Place>,
    work: WorkKind,
    sentence: Sentence,
}

impl Acts {
    pub fn new(place: Place, act: &Act, l: Language, workbench: &Workbench) -> Self {
        Self {
            places: vec![place],
            work: act.into(),
            sentence: tell(act, l, workbench),
        }
    }

    pub fn count(&self) -> usize {
        self.places.len()
    }

    pub fn in_browser(&self) -> bool {
        self.work == WorkKind::Browsing
    }

    /// Takes in the next one if it can be told in the same sentence.
    pub fn join(&mut self, next: &Self) -> bool {
        let can = self.sentence.join(&next.sentence);
        if can {
            self.places.extend(&next.places);
        }
        can
    }
}

impl Conversation {
    pub(super) fn acts(&mut self, acts: Acts, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette();
        let mut places = acts.places.iter().copied();
        let found = places.find(|place| self.is_found(*place, Part::Title));
        let bring = found.and_then(|place| self.bring(place, Part::Title));
        let name = |(nth, name): (usize, &Name)| {
            let text = name.text.clone();
            let Some(goal) = name.goal else {
                return div().min_w_0().truncate().child(text).into_any_element();
            };
            base::Button::new(("name", nth))
                .accessibility_label(text.clone())
                .min_w_0()
                .rounded(radius::CONTROL)
                .keyboard_ring(cx)
                .child(pill(goal.picture(self.desk.read(cx), cx), text, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.desk.update(cx, |desk, cx| goal.open(desk, cx));
                }))
                .into_any_element()
        };
        let piece = |(nth, piece)| {
            let piece = match piece {
                Piece::Words(words) => vec![div().flex_none().child(words).into_any_element()],
                Piece::Names(names) => names.iter().enumerate().map(name).collect(),
            };
            div().id(nth).h_flex().min_w_0().gap(pt(6.)).children(piece)
        };
        let pieces = acts.sentence.pieces().into_iter().enumerate();
        in_card(div())
            .id(("acts", acts.places[0].unsigned_abs()))
            .role(Role::Group)
            .aria_label(acts.sentence.text())
            .test_support()
            .relative()
            .children(bring)
            .h_flex()
            .min_h(height::CONTROL)
            .rounded(radius::CONTROL)
            .detail()
            .text_color(p.soft)
            .when(found.is_some(), |line| line.bg(p.quiet))
            .child(work_icon(acts.work, cx).flex_none())
            .children(pieces.map(piece))
            .into_any_element()
    }
}

impl Goal {
    fn picture(self, desk: &Desk, cx: &App) -> AnyElement {
        let icon = match self {
            Self::Item(item) => {
                let item = desk.workbench().item(item);
                let state = item.map_or(Sign::Unknown, |item| item.state().into());
                return sign(state, pt(13.), cx);
            }
            Self::Session(session) => match desk.workbench().session(session) {
                Some(session) => return picture(session, desk.workbench(), pt(16.), cx),
                None => Icon::Agent,
            },
            Self::Chain(_) => Icon::Messages,
            Self::Automation(_) => Icon::Automations,
            Self::Mission(_) => Icon::Team,
        };
        let icon = icon.regular().text_color(cx.palette().soft);
        icon.into_any_element()
    }

    fn open(self, desk: &mut Desk, cx: &mut Context<Desk>) {
        match self {
            Self::Item(item) => desk.open_item(item, cx),
            Self::Session(session) => desk.open(session, cx),
            Self::Chain(chain) => desk.open_chain(chain, cx),
            Self::Automation(automation) => desk.open_automation(automation, cx),
            Self::Mission(mission) => desk.open(mission, cx),
        }
    }
}

pub(super) fn tell(act: &Act, l: Language, workbench: &Workbench) -> Sentence {
    Teller { l, workbench }.act(act)
}

struct Teller<'a> {
    l: Language,
    workbench: &'a Workbench,
}

impl Teller<'_> {
    fn say(&self, names: Vec<Name>, say: fn(Language, &[&str]) -> String) -> Sentence {
        let names = names.into_iter().map(|name| vec![name]).collect();
        Sentence {
            l: self.l,
            say,
            names,
        }
    }

    fn act(&self, act: &Act) -> Sentence {
        match act {
            Act::LookedAround => self.say(vec![], |l, _| l.did_look_around().into()),
            Act::Read(party) => self.say(vec![self.session(*party)], |l, at| l.did_read(at[0])),
            Act::Sent(id) => self.sent(*id),
            Act::Posted(id, _) => self.say(vec![self.mission(*id)], |l, at| l.did_post(at[0])),
            Act::ReadBoard(id) => {
                self.say(vec![self.mission(*id)], |l, at| l.did_read_board(at[0]))
            }
            Act::Created(item) => self.say(vec![self.item(*item)], |l, at| l.did_create(at[0])),
            Act::Moved(item, state) => self.moved(self.item(*item), state),
            Act::Stopped(worker) => {
                let worker = self.session(Party::Worker(*worker));
                self.say(vec![worker], |l, at| l.did_stop(at[0]))
            }
            Act::Settled(worker, fate) => {
                let worker = self.session(Party::Worker(*worker));
                match fate {
                    Fate::Merged => self.say(vec![worker], |l, at| l.did_merge(at[0])),
                    _ => self.say(vec![worker], |l, at| l.did_discard(at[0])),
                }
            }
            Act::Proposed(_, goal) => {
                self.say(vec![self.item(*goal)], |l, at| l.did_propose_mission(at[0]))
            }
            Act::Began(id) => self.say(vec![self.mission(*id)], |l, at| l.did_begin_mission(at[0])),
            Act::Ended(id) => self.say(vec![self.mission(*id)], |l, at| l.did_end_mission(at[0])),
            Act::Planned(id) => {
                let name = self.automation(*id);
                self.say(vec![name], |l, at| l.did_set_automation(at[0]))
            }
            Act::Unplanned(name) => {
                let name = Name::plain(name.clone());
                self.say(vec![name], |l, at| l.did_delete_automation(at[0]))
            }
            Act::Noted(file) => {
                let name = Name::plain(self.l.bot_file(file));
                self.say(vec![name], |l, at| l.did_note(at[0]))
            }
            Act::Page(act) => self.page(act),
        }
    }

    fn page(&self, act: &PageAct) -> Sentence {
        match act {
            PageAct::Opened(address) => {
                let address = Name::plain(address.clone());
                self.say(vec![address], |l, at| l.did_open_page(at[0]))
            }
            PageAct::Read => self.say(vec![], |l, _| l.did_read_page().into()),
            PageAct::Used => self.say(vec![], |l, _| l.did_use_page().into()),
            PageAct::RanScript => self.say(vec![], |l, _| l.did_run_script().into()),
            PageAct::Uploaded(files) => Sentence {
                l: self.l,
                say: |l, at| l.did_upload(at[0]),
                names: vec![files.iter().cloned().map(Name::plain).collect()],
            },
            PageAct::HandedOver => self.say(vec![], |l, _| l.did_give_page().into()),
            PageAct::Closed => self.say(vec![], |l, _| l.did_close_page().into()),
        }
    }

    fn sent(&self, id: MessageId) -> Sentence {
        let Some(message) = self.workbench.message(id) else {
            return self.say(vec![], |l, _| l.did_send().into());
        };
        let receiver = Name {
            text: self.l.party(message.to, self.workbench).into(),
            goal: Some(Goal::Chain(message.chain)),
        };
        match (message.kind, message.item) {
            (Kind::Job, _) => {
                let worker = self.session(message.to);
                self.say(vec![worker], |l, at| l.did_start(at[0]))
            }
            (Kind::Question, _) => self.say(vec![receiver], |l, at| l.did_ask(at[0])),
            (Kind::Reply { .. }, _) => self.say(vec![receiver], |l, at| l.did_answer(at[0])),
            (Kind::Handoff, Some(item)) => {
                let names = vec![self.item(item), receiver];
                self.say(names, |l, at| l.did_hand_over(at[0], at[1]))
            }
            (Kind::Report(_) | Kind::HandedIn, _) => {
                self.say(vec![receiver], |l, at| l.did_report(at[0]))
            }
            (Kind::Judgement { .. }, Some(item)) => {
                self.say(vec![self.item(item)], |l, at| l.did_judge(at[0]))
            }
            _ => self.say(vec![receiver], |l, at| l.did_tell(at[0])),
        }
    }

    fn moved(&self, item: Name, state: &ItemState) -> Sentence {
        match state {
            ItemState::Planned => self.say(vec![item], |l, at| l.did_plan(at[0])),
            ItemState::InProgress => self.say(vec![item], |l, at| l.did_go_on(at[0])),
            ItemState::Waiting { on } => {
                let names = vec![item, Name::plain(on.clone())];
                self.say(names, |l, at| l.did_wait(at[0], at[1]))
            }
            ItemState::NeedsYou(decision) => {
                let names = vec![item, Name::plain(decision.question.clone())];
                self.say(names, |l, at| l.did_ask_you(at[0], at[1]))
            }
            ItemState::Done => self.say(vec![item], |l, at| l.did_finish(at[0])),
            ItemState::Canceled => self.say(vec![item], |l, at| l.did_cancel(at[0])),
        }
    }

    fn item(&self, id: ItemId) -> Name {
        let Some(item) = self.workbench.item(id) else {
            return Name::plain(self.l.gone_item());
        };
        Name {
            text: format!("#{} {}", item.number, item.title).into(),
            goal: Some(Goal::Item(id)),
        }
    }

    fn mission(&self, id: MissionId) -> Name {
        let Some(mission) = self.workbench.mission(id) else {
            return Name::plain(self.l.gone_item());
        };
        Name {
            text: self.l.mission(mission, self.workbench),
            goal: Some(Goal::Mission(id)),
        }
    }

    fn session(&self, party: Party) -> Name {
        let session = match party {
            Party::Bot(space) => self.workbench.home(space),
            Party::Session(session) | Party::Worker(session) => self.workbench.session(session),
        };
        Name {
            text: self.l.party(party, self.workbench).into(),
            goal: session.map(|session| Goal::Session(session.id)),
        }
    }

    fn automation(&self, id: AutomationId) -> Name {
        let Some(automation) = self.workbench.automation(id) else {
            return Name::plain(self.l.gone_automation());
        };
        Name {
            text: automation.plan.name.clone().into(),
            goal: Some(Goal::Automation(id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::Workbench;
    use uuid::Uuid;

    use super::{Goal, Name, Piece, Sentence, Teller};
    use crate::Language;

    fn named(name: &'static str) -> Name {
        let id = Uuid::from_u128(name.len() as u128).into();
        Name {
            text: name.into(),
            goal: Some(Goal::Item(id)),
        }
    }

    fn sentence(l: Language, names: Vec<Name>, say: fn(Language, &[&str]) -> String) -> Sentence {
        let workbench = Workbench::default();
        let workbench = &workbench;
        Teller { l, workbench }.say(names, say)
    }

    #[test]
    fn what_differs_only_in_a_name_is_told_in_one_sentence() {
        let l = Language::EN;
        let started = |name| sentence(l, vec![named(name)], |l, at| l.did_start(at[0]));
        let mut line = started("The test");
        assert!(line.join(&started("The names")));
        // The same once more needs no other word.
        assert!(line.join(&started("The names")));
        assert_eq!(line.text(), "Started The test, The names");

        let stopped = sentence(l, vec![named("The test")], |l, at| l.did_stop(at[0]));
        assert!(!line.join(&stopped));
        let both = || vec![named("#1"), named("Ada")];
        let mut handed = sentence(l, both(), |l, at| l.did_hand_over(at[0], at[1]));
        let again = sentence(l, both(), |l, at| l.did_hand_over(at[0], at[1]));
        assert!(!handed.join(&again));
        assert_eq!(handed.text(), "Handed #1 over to Ada");
    }

    #[test]
    fn each_language_puts_the_names_where_they_belong() {
        let pieces = |l| {
            let names = vec![named("#1"), named("Ada")];
            let sentence = sentence(l, names, |l, at| l.did_hand_over(at[0], at[1]));
            let pieces = sentence.pieces().into_iter().map(|piece| match piece {
                Piece::Words(words) => words,
                Piece::Names(names) => format!("[{}]", names[0].text),
            });
            pieces.collect::<Vec<_>>()
        };
        assert_eq!(pieces(Language::EN), ["Handed", "[#1]", "over to", "[Ada]"]);
        assert_eq!(pieces(Language::ZH_HANS), ["将", "[#1]", "转交给", "[Ada]"]);
    }
}
