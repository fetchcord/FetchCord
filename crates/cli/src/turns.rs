//! Taking turns with the presence when FetchCord runs on several computers.
//!
//! The service behind /specs passes the turn around: each linked computer
//! shows its cards once, then the next one does. Only "ready", "done" and
//! "out" are said; the cards go from each computer straight to its own
//! Discord. Without a link or a connection, or with a service that does not
//! know about turns, this computer simply shows its cards.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// How long to wait for the service to say who is next.
const ANSWER: Duration = Duration::from_secs(5);
/// How often a waiting computer says that it still is. That is also when
/// the service notices a computer that fell asleep during its turn.
const REMIND: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    /// The connection to the service is open.
    connected: bool,
    /// This computer is linked, and the first attempt to connect is under way.
    trying: bool,
    /// This computer has cards to show and takes part.
    ready: bool,
    /// It is to be the only one shown.
    only: bool,
    /// What the service said last; `None` until it has said anything.
    yours: Option<bool>,
    /// "done" was said, and the answer is still to come.
    asked: Option<Instant>,
    /// What the connection has yet to pass on.
    unsent: Option<&'static str>,
    reminded: Option<Instant>,
}

impl State {
    fn showing(&self) -> bool {
        !self.connected || self.yours != Some(false)
    }
}

#[derive(Default)]
pub struct Turns {
    state: Mutex<State>,
    changed: Condvar,
}

impl Turns {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /* ---------- the presence ---------- */

    /// This computer is linked, so a connection is about to be made.
    pub fn expect(&self) {
        self.state().trying = true;
    }

    /// Take part, with cards to show. The first time, this waits for the
    /// service to say whose turn it is, so no card flashes up before that.
    pub fn ready(&self, only: bool) {
        let mut state = self.state();
        if state.ready && state.only == only {
            return;
        }
        let joins = !state.ready;
        (state.ready, state.only, state.unsent) = (true, only, Some("ready"));
        if joins {
            let unknown = |state: &mut State| (state.connected || state.trying) && state.yours.is_none();
            let (mut state, _) =
                self.changed.wait_timeout_while(state, ANSWER, unknown).unwrap_or_else(PoisonError::into_inner);
            state.trying = false;
        }
    }

    /// Follow a setting that was changed while this computer takes part.
    pub fn follow(&self, only: bool) {
        let takes_part = self.state().ready;
        if takes_part {
            self.ready(only);
        }
    }

    /// Nothing to show for now: paused, no Discord, or not taking part.
    pub fn out(&self) {
        let mut state = self.state();
        if state.ready {
            (state.ready, state.yours, state.asked, state.unsent) = (false, None, None, Some("out"));
        }
    }

    /// Every card was shown once; let the next computer go on. Returns when
    /// the service has answered, which is at once if no other is waiting.
    pub fn done(&self) {
        let mut state = self.state();
        if !state.connected || !state.ready || state.yours != Some(true) {
            return;
        }
        (state.asked, state.unsent) = (Some(Instant::now()), Some("done"));
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, ANSWER, |state| state.connected && state.asked.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        state.asked = None;
    }

    /// Whether this computer shows its cards now.
    pub fn mine(&self) -> bool {
        self.state().showing()
    }

    /// Wait up to `time` for this computer's turn.
    pub fn wait(&self, time: Duration) {
        drop(self.changed.wait_timeout_while(self.state(), time, |state| !state.showing()));
    }

    /// Leave a card up for `time`, or until the turn is taken away.
    pub fn rest(&self, time: Duration) {
        drop(self.changed.wait_timeout_while(self.state(), time, |state| state.showing()));
    }

    /* ---------- the connection ---------- */

    /// The connection opened: the service knows nothing about us yet.
    pub fn connected(&self) {
        let mut state = self.state();
        *state = State { connected: true, ready: state.ready, only: state.only, ..State::default() };
        state.unsent = state.ready.then_some("ready");
    }

    /// The connection was lost, or could not be made.
    pub fn disconnected(&self) {
        let mut state = self.state();
        state.trying = false;
        (state.connected, state.yours, state.asked, state.unsent) = (false, None, None, None);
        self.changed.notify_all();
    }

    /// What to tell the service now, if anything.
    pub fn outgoing(&self, now: Instant) -> Option<String> {
        let mut state = self.state();
        let late = state.reminded.is_none_or(|last| now.duration_since(last) >= REMIND);
        let word = state.unsent.take().or_else(|| (state.ready && state.yours == Some(false) && late).then_some("ready"))?;
        state.reminded = Some(now);
        Some(json!({ "turn": { "state": word, "only": state.only } }).to_string())
    }

    /// A message from the service; true if it was about turns.
    pub fn heard(&self, message: &Value) -> bool {
        let Some(yours) = message["turn"]["yours"].as_bool() else { return false };
        let mut state = self.state();
        if state.ready {
            (state.yours, state.asked) = (Some(yours), None);
            self.changed.notify_all();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn said(turns: &Turns) -> Option<String> {
        turns.outgoing(Instant::now()).map(|text| {
            let message: Value = serde_json::from_str(&text).unwrap();
            message["turn"]["state"].as_str().unwrap().to_owned()
        })
    }

    fn told(turns: &Turns, yours: bool) {
        assert!(turns.heard(&json!({ "turn": { "yours": yours, "others": true } })));
    }

    #[test]
    fn without_the_service_the_cards_are_shown() {
        let turns = Turns::default();
        turns.ready(false);
        assert!(turns.mine());
        turns.done(); // returns at once
        turns.connected();
        assert_eq!(said(&turns).as_deref(), Some("ready"));
        assert!(turns.mine(), "a service that never answers stops nothing");
        told(&turns, false);
        assert!(!turns.mine());
        turns.disconnected();
        assert!(turns.mine(), "a lost connection stops nothing either");
    }

    #[test]
    fn a_finished_round_passes_the_turn_on() {
        let turns = Arc::new(Turns::default());
        turns.ready(false);
        turns.connected();
        assert_eq!(said(&turns).as_deref(), Some("ready"));
        told(&turns, true);
        let service = Arc::clone(&turns);
        let answer = std::thread::spawn(move || {
            for _ in 0..200 {
                if let Some(word) = said(&service) {
                    told(&service, false);
                    return word;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            String::new()
        });
        turns.done();
        assert_eq!(answer.join().unwrap(), "done");
        assert!(!turns.mine());
        told(&turns, true);
        assert!(turns.mine());
    }

    #[test]
    fn a_waiting_computer_reminds_and_a_paused_one_steps_out() {
        let turns = Turns::default();
        turns.ready(false);
        turns.connected();
        let start = Instant::now();
        assert!(turns.outgoing(start).is_some());
        told(&turns, false);
        assert!(turns.outgoing(start + Duration::from_secs(5)).is_none());
        assert!(turns.outgoing(start + REMIND).is_some());
        turns.out();
        assert_eq!(said(&turns).as_deref(), Some("out"));
        told(&turns, false); // crossed with our "out"
        assert!(turns.mine(), "not taking part is not waiting");
        assert!(said(&turns).is_none());
        assert!(!turns.heard(&json!({ "ask": {} })));
    }

    #[test]
    fn joining_waits_for_the_answer_and_settings_are_followed() {
        let turns = Arc::new(Turns::default());
        turns.connected();
        turns.follow(true);
        assert!(said(&turns).is_none(), "not taking part yet");
        let service = Arc::clone(&turns);
        std::thread::spawn(move || {
            while said(&service).is_none() {
                std::thread::sleep(Duration::from_millis(5));
            }
            told(&service, false);
        });
        turns.ready(false);
        assert!(!turns.mine(), "known before the first card is shown");
        turns.follow(true);
        assert!(turns.outgoing(Instant::now()).unwrap().contains("\"only\":true"));
    }

    #[test]
    fn a_linked_computer_waits_for_its_first_connection() {
        let turns = Arc::new(Turns::default());
        turns.expect();
        let service = Arc::clone(&turns);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            service.connected();
            assert_eq!(said(&service).as_deref(), Some("ready"));
            told(&service, false);
        });
        turns.ready(false);
        assert!(!turns.mine());

        let offline = Arc::new(Turns::default());
        offline.expect();
        let network = Arc::clone(&offline);
        let start = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            network.disconnected();
        });
        offline.ready(false);
        assert!(offline.mine() && start.elapsed() < ANSWER, "no connection: no need to wait any longer");
    }

    #[test]
    fn losing_the_turn_ends_a_card_early() {
        let turns = Arc::new(Turns::default());
        turns.ready(false);
        turns.connected();
        told(&turns, true);
        let service = Arc::clone(&turns);
        let start = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            told(&service, false);
        });
        turns.rest(Duration::from_secs(20));
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
