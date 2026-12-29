//! Pi with its own interface. What it is doing it declares to the terminal; mia's extension in it
//! says the rest, and does what mia wants, through hooks of mia's.

use std::{
    mem,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{Cancel, Entry, InquiryId, Outcome, Response, Update, Usage};
use mia_terminal::Terminal;
use serde_json::{Value, json};

use super::{changes, lock, wire::Report};
use crate::{
    Author, Connection, Input, Settings,
    program::PATIENCE,
    reporter::Reporter,
    terminal::{Manners, Pane},
};

/// The hook that waits for orders.
const ORDERS: &str = "Orders";

/// Waits until Pi takes input. It declares that it is idle long before that, and refuses what is
/// sent too early. mia's extension creates the file `ready` when it is time. Pi may ask the user
/// something before that.
pub fn wait_for_start(terminal: &Terminal, ready: &Path, cancel: &Cancel) {
    let end = Instant::now() + PATIENCE;
    let is_over = || ready.exists() || terminal.exit().is_some() || cancel.is_canceled();
    while !is_over() && Instant::now() < end {
        thread::sleep(Duration::from_millis(20));
    }
}

pub struct OnTerminal {
    pane: Arc<Pane>,
    orders: Arc<Mutex<Orders>>,
    settings: Mutex<Settings>,
}

/// What mia's extension is to do.
#[derive(Default)]
struct Orders {
    waiting: Vec<Value>,
    /// The turn is to end. Escape does not do that while something else takes the key, such as a
    /// dialog.
    interrupts: bool,
    /// Open while the extension listens. It takes one answer.
    hook: Option<Responder<HookOutput>>,
    /// New settings are among the orders that it has not carried out yet.
    is_changing: bool,
    /// What the user has said since then. It is typed, and so would overtake the new settings.
    held: Vec<Input>,
}

impl Orders {
    /// Gives the extension all that waits, if it listens.
    fn pass_on(&mut self) -> bool {
        let interrupt = self.interrupts.then(|| json!({"type": "interrupt"}));
        let orders: Vec<_> = interrupt.iter().chain(&self.waiting).collect();
        if orders.is_empty() {
            return true;
        }
        let output = HookOutput {
            stdout: json!(orders).to_string(),
            ..HookOutput::default()
        };
        let is_given = self.hook.take().is_some_and(|it| it.send(output).is_ok());
        if is_given {
            self.waiting.clear();
            self.interrupts = false;
        }
        is_given
    }

    /// Gives the extension this order now or never.
    fn pass_on_now(&mut self, order: Value) -> bool {
        self.waiting.push(order);
        let is_given = self.pass_on();
        if !is_given {
            self.waiting.pop();
        }
        is_given
    }
}

impl OnTerminal {
    pub fn open(terminal: Arc<Terminal>, settings: Settings, reporter: Reporter) -> Self {
        let orders = Arc::<Mutex<Orders>>::default();
        let mail = {
            let orders = orders.clone();
            move |text: &str| lock(&orders).pass_on_now(json!({"type": "mail", "text": text}))
        };
        let manners = Manners {
            mail: Some(Box::new(mail)),
            ..Manners::default()
        };
        Self {
            pane: Pane::open(terminal, reporter, manners),
            orders,
            settings: Mutex::new(settings),
        }
    }

    fn report(&self, report: Report) {
        match report {
            Report::Session { id, .. } => self.pane.tell(Update::NativeId(id)),
            Report::Settled {
                id,
                aborted,
                failure,
                usage: tokens,
                context,
            } => {
                self.pane.tell(Update::NativeId(id));
                let outcome = match failure {
                    _ if aborted => Outcome::Interrupted,
                    Some(reason) => Outcome::Failed {
                        reason,
                        retry_at: None,
                    },
                    None => Outcome::Completed,
                };
                let mut usage = Usage::default();
                tokens.add_to(&mut usage);
                if let Some(context) = context {
                    self.pane.tell(Update::Context(context.into()));
                }
                let usage = Some(usage);
                self.pane
                    .tell(Update::Entry(Entry::Ended { outcome, usage }));
            }
            _ => {}
        }
    }
}

impl Connection for OnTerminal {
    fn send(&self, input: Input) {
        let mut orders = lock(&self.orders);
        if orders.is_changing && input.author == Author::User {
            return orders.held.push(input);
        }
        drop(orders);
        self.pane.send(input);
    }

    fn interrupt(&self) {
        lock(&self.orders).held.clear();
        if self.pane.interrupt() {
            let mut orders = lock(&self.orders);
            orders.interrupts = true;
            orders.pass_on();
        }
    }

    /// It is answered on the terminal.
    fn answer(&self, _: &InquiryId, _: Response) {}

    fn change(&self, settings: Settings) {
        self.pane
            .set_requested_model(settings.selection.model.as_deref());
        let mut current = lock(&self.settings);
        let mut orders = lock(&self.orders);
        let before = orders.waiting.len();
        orders.waiting.extend(changes(&current, &settings));
        orders.is_changing |= orders.waiting.len() > before;
        orders.pass_on();
        *current = settings;
    }

    fn hook(&self, input: HookInput, responder: Responder<HookOutput>) {
        if input.event == ORDERS {
            // The turn may be over by now, and the next one is not to be stopped.
            let interrupts = mem::take(&mut lock(&self.orders).interrupts);
            let interrupts = interrupts && self.pane.is_stopping();
            let mut orders = lock(&self.orders);
            orders.interrupts |= interrupts;
            orders.hook = Some(responder);
            orders.pass_on();
            let mut held = Vec::new();
            // It listens again once it has carried out all that it was given.
            if orders.hook.is_some() {
                orders.is_changing = false;
                held.append(&mut orders.held);
            }
            drop(orders);
            held.into_iter().for_each(|input| self.pane.send(input));
            self.pane.deliver();
        } else {
            if let Ok(report) = serde_json::from_str(&input.input) {
                self.report(report);
            }
            // Pi goes on only now, so what it declares next comes after this.
            let _ = responder.send(HookOutput::default());
        }
    }
}

impl Drop for OnTerminal {
    fn drop(&mut self) {
        self.pane.close();
    }
}

#[cfg(test)]
mod tests {
    use mia_terminal::{Command, Palette, Size};

    use super::*;

    #[test]
    fn nobody_waits_for_pi_once_it_is_canceled() {
        let hangs = Command::new("sleep").args(["600"]);
        let terminal = Terminal::spawn(&hangs, Size::default(), Palette::dark()).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let start = Instant::now();
        wait_for_start(&terminal, Path::new("/no/such/file"), &cancel);
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}
