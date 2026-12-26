//! One connection to a controller: what it should be doing, what it has been told, and the program playing.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::outputs::{Level, Output, Outputs, Pair};
use crate::program::{Program, ProgramError};
use crate::protocol::Protocol;
use crate::queue::Queue;
use crate::runner::Runner;

/// Rounds of commands without an answer, in a row, before the connection counts as broken.
const MAX_FAILURES: u32 = 3;
/// How often Stop is sent before the app lets go of a controller that doesn't answer it.
const LAST_STOPS: u32 = 4;

/// What the app should show and do now. Every call on a session returns one, and after each of them there may be commands
/// to send: see `next_command`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Update {
    /// What the controller should be doing.
    pub outputs: Outputs,
    /// What it says it's doing.
    pub lamps: Outputs,
    pub is_playing: bool,
    /// The block being played, by id.
    pub playing: Option<u32>,
    /// When to call `tick`, on the clock the app passes in. None when there is nothing to wait for.
    pub wake_at: Option<u64>,
    /// Let go of the controller now. Its last Stop has been answered, or it doesn't answer at all. This is said once, and
    /// `disconnected` has to follow.
    pub hang_up: bool,
    /// The connection ended before the controller had said that everything was off, and it still hasn't.
    pub lost: bool,
    /// Something was turned on, and the controller hasn't said yet that everything is off again. The app saves this for
    /// the next `Session`.
    pub may_be_on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SessionError {
    #[error("not connected to a controller")]
    NotConnected,
    #[error("the program can't be played")]
    BadProgram,
}

impl From<ProgramError> for SessionError {
    fn from(_: ProgramError) -> Self {
        Self::BadProgram
    }
}

/// Times are milliseconds on any clock that only goes forward.
#[derive(uniffi::Object)]
pub struct Session(Mutex<State>);

struct State {
    protocol: Protocol,
    connected: bool,
    outputs: Outputs,
    lamps: Outputs,
    /// What the controller was last told. None if that isn't known.
    told: Option<Outputs>,
    queue: Queue,
    /// Stop dropped something in this round of commands.
    dropped: bool,
    failures: u32,
    /// The app is letting go of the controller. Only Stop is sent now, and nothing may be turned on.
    leaving: bool,
    /// The app has been told to let go. Nothing is sent any more.
    hung_up: bool,
    /// Something was turned on, and the controller hasn't said yet that everything is off again.
    may_be_on: bool,
    lost: bool,
    runner: Option<Runner>,
}

#[uniffi::export]
impl Session {
    /// `may_be_on`: what the last `Update` said before the app was closed.
    #[uniffi::constructor]
    pub fn new(protocol: Protocol, may_be_on: bool) -> Self {
        Self(Mutex::new(State {
            protocol,
            connected: false,
            outputs: Outputs::OFF,
            lamps: Outputs::OFF,
            told: None,
            queue: Queue::new(protocol),
            dropped: false,
            failures: 0,
            leaving: false,
            hung_up: false,
            may_be_on,
            lost: may_be_on,
            runner: None,
        }))
    }

    /// The next command to write to the controller, for a radio that has room for it now. Ask for more until there is
    /// none, after every call and when the radio has room again.
    pub fn next_command(&self) -> Option<Vec<u8>> {
        self.lock().queue.next()
    }

    /// The controller is ready for commands. The first ones turn everything off.
    pub fn connected(&self, now: u64) -> Update {
        let mut state = self.lock();
        state.reset();
        state.connected = true;
        state.update(now)
    }

    /// The connection is gone, whoever ended it, or never came about.
    pub fn disconnected(&self, now: u64) -> Update {
        let mut state = self.lock();
        state.lost |= state.may_be_on;
        state.reset();
        state.update(now)
    }

    /// The controller said something. That answer, and not the sending, is what counts.
    pub fn received(&self, answer: &[u8], now: u64) -> Update {
        let mut state = self.lock();
        if state.connected {
            state.lamps = state.protocol.outputs_after(state.lamps, answer);
            if state.queue.answered(answer, now) {
                state.settle(false, now);
            }
        }
        state.update(now)
    }

    /// Turns everything off and ends the program. This overtakes every command that hasn't left yet, and doesn't wait for
    /// those that are still on their way.
    pub fn stop(&self, now: u64) -> Update {
        let mut state = self.lock();
        state.stop(now);
        state.update(now)
    }

    /// Stop, before the app lets go of the controller: `hang_up` says when. After this, nothing goes on until it's
    /// connected again.
    pub fn leave(&self, now: u64) -> Update {
        let mut state = self.lock();
        if !state.leaving {
            state.leaving = true;
            state.failures = 0;
        }
        state.stop(now);
        state.update(now)
    }

    /// Someone turned the controller itself off, and says so.
    pub fn switched_off(&self, now: u64) -> Update {
        let mut state = self.lock();
        state.lost = false;
        // What has been turned on since it was found again still counts.
        state.may_be_on &= state.connected;
        state.update(now)
    }

    /// A child pressed a switch. That ends the program, because two hands on one switch would only confuse, and turns off
    /// what it had on, because the block that would have done so isn't played any more.
    pub fn set_output(&self, output: Output, on: bool, now: u64) -> Update {
        let mut state = self.lock();
        if state.is_ready() {
            state.end_program();
            state.outputs.set(output, on);
        }
        state.update(now)
    }

    /// Ends the program as `set_output` does.
    pub fn set_level(&self, pair: Pair, level: Level, now: u64) -> Update {
        let mut state = self.lock();
        if state.is_ready() {
            state.end_program();
            state.outputs.set_level(pair, level);
        }
        state.update(now)
    }

    /// Plays a program from the start, with everything off and the levels as they are. What it leaves on at its end
    /// stays on until Stop.
    pub fn play(&self, program: &Program, now: u64, seed: u64) -> Result<Update, SessionError> {
        let mut state = self.lock();
        if !state.is_ready() {
            return Err(SessionError::NotConnected);
        }
        state.runner = Some(Runner::new(program, now, seed)?);
        state.outputs.all_off();
        state.play_on(now);
        Ok(state.update(now))
    }

    /// Time has passed.
    pub fn tick(&self, now: u64) -> Update {
        let mut state = self.lock();
        if state.queue.give_up(now) {
            state.settle(true, now);
        }
        state.play_on(now);
        state.update(now)
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing here panics halfway through a change, so a poisoned lock still holds a whole state.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn is_ready(&self) -> bool {
        self.connected && !self.leaving
    }

    /// Everything off, but the levels stay as someone set them.
    fn reset(&mut self) {
        self.outputs.all_off();
        *self = Self {
            protocol: self.protocol,
            connected: false,
            outputs: self.outputs,
            lamps: Outputs::OFF,
            told: None,
            queue: Queue::new(self.protocol),
            dropped: false,
            failures: 0,
            leaving: false,
            hung_up: false,
            may_be_on: self.may_be_on,
            lost: self.lost,
            runner: None,
        };
    }

    fn stop(&mut self, now: u64) {
        // What failed before must not use up the tries that this gets. Pressing it again and again doesn't add any, or
        // the app would never give up on a controller that doesn't answer.
        if self.runner.is_some() || self.outputs.any_on() {
            self.failures = 0;
        }
        self.runner = None;
        self.outputs.all_off();
        // Stopping says nothing about the levels, so one that was still waiting to be sent still is.
        if let Some(told) = &mut self.told {
            told.all_off();
        }
        self.dropped |= self.queue.drop_unsent();
        self.send(self.protocol.encode_stop(&self.outputs), now);
    }

    /// Once everything sent has been answered, or given up because of the silence: what is known now, and whether to try
    /// again.
    fn settle(&mut self, silent: bool, now: u64) {
        if !self.queue.is_empty() {
            return;
        }
        let dropped = std::mem::take(&mut self.dropped);
        if !silent {
            self.failures = 0;
            // What Stop dropped is sent again. When letting go, nothing but Stop matters, and all of that was answered.
            if dropped && !self.leaving {
                self.told = None;
                return;
            }
            if self.leaving || self.told.is_some_and(|told| !told.any_on()) {
                self.may_be_on = false;
            }
            // It has said what it's doing now, so what it did before doesn't matter any more.
            self.lost &= self.may_be_on && self.told.is_none();
            return;
        }
        self.told = None;
        self.failures += 1;
        if self.leaving {
            if self.failures < LAST_STOPS {
                self.send(self.protocol.encode_stop(&self.outputs), now);
            }
        } else if self.failures >= MAX_FAILURES {
            self.leaving = true;
            self.failures = 0;
            self.stop(now);
        }
    }

    /// Everything on is the program's: it started with everything off, and a switch ends it.
    fn end_program(&mut self) {
        if self.runner.take().is_some() {
            self.outputs.all_off();
        }
    }

    fn play_on(&mut self, now: u64) {
        if let Some(runner) = &mut self.runner {
            runner.tick(now, &mut self.outputs);
            if runner.wake_at().is_none() {
                self.runner = None;
            }
        }
    }

    fn send(&mut self, commands: Vec<Vec<u8>>, now: u64) {
        if self.connected && !self.hung_up {
            self.queue.push(commands, now);
        }
    }

    fn update(&mut self, now: u64) -> Update {
        // One thing at a time: while a command is on its way, changes pile up here and only the latest is
        // sent, so the controller never works through a queue of old ones.
        if !self.leaving && self.queue.is_empty() && self.told != Some(self.outputs) {
            let commands = self.protocol.encode(self.told.as_ref(), &self.outputs);
            self.told = Some(self.outputs);
            self.may_be_on |= self.connected && self.outputs.any_on();
            self.send(commands, now);
        }
        let hang_up = self.leaving && self.queue.is_empty() && !self.hung_up;
        self.hung_up |= hang_up;
        let runner = self.runner.as_ref();
        let wakes = [runner.and_then(Runner::wake_at), self.queue.give_up_at()];
        Update {
            outputs: self.outputs,
            lamps: self.lamps,
            is_playing: runner.is_some(),
            playing: runner.and_then(Runner::playing),
            wake_at: wakes.into_iter().flatten().min(),
            hang_up,
            lost: self.lost,
            may_be_on: self.may_be_on,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{Block, insert};
    use crate::protocol::decode_pretend;

    fn on(output: Output) -> Block {
        Block::On { output }
    }

    const FOREVER: Block = Block::Repeat { times: None };

    fn program(blocks: &[(u32, Block)]) -> Program {
        let empty = Program {
            name: String::new(),
            steps: vec![],
        };
        blocks
            .iter()
            .fold(empty, |p, &(gap, block)| insert(p, gap, block).unwrap())
    }

    /// A session on a phone with room for everything, and a controller that answers when the test says so.
    struct Phone {
        session: Session,
        protocol: Protocol,
        now: u64,
        /// The last thing the session said.
        update: Update,
        unanswered: Vec<Vec<u8>>,
    }

    impl Phone {
        fn new(protocol: Protocol, may_be_on: bool) -> Self {
            let session = Session::new(protocol, may_be_on);
            Self {
                update: session.tick(0),
                session,
                protocol,
                now: 0,
                unanswered: vec![],
            }
        }

        /// Connected, and everything is off.
        fn ready(protocol: Protocol) -> Self {
            let mut phone = Self::new(protocol, false);
            phone.tell(|s, now| s.connected(now));
            assert_eq!(phone.answers(), "");
            phone
        }

        /// Does something, and lists what leaves the phone after it.
        fn tell(&mut self, act: impl Fn(&Session, u64) -> Update) -> Vec<Vec<u8>> {
            self.update = act(&self.session, self.now);
            let left: Vec<_> = std::iter::from_fn(|| self.session.next_command()).collect();
            self.unanswered.extend(left.clone());
            left
        }

        /// The same, joined up and without `AT+PIO`.
        fn says(&mut self, act: impl Fn(&Session, u64) -> Update) -> String {
            text(self.tell(act))
        }

        /// The same for the pretend controller: the last thing it hears.
        fn hears(&mut self, act: impl Fn(&Session, u64) -> Update) -> Option<Outputs> {
            let left = self.tell(act);
            left.last().map(|command| decode_pretend(command).unwrap())
        }

        fn answer(&mut self) -> Vec<Vec<u8>> {
            let command = self.unanswered.remove(0);
            let answer = match self.protocol {
                Protocol::Pretend => command,
                Protocol::ScController => {
                    let text = String::from_utf8(command).unwrap().replace("AT", "OK");
                    let (output, value) = text.split_at(text.len() - 1);
                    format!("{output}:{value}").into_bytes()
                }
            };
            self.tell(|s, now| s.received(&answer, now))
        }

        /// Answers everything that has left, and lists what that brings.
        fn answers(&mut self) -> String {
            let waiting = self.unanswered.len();
            text((0..waiting).flat_map(|_| self.answer()).collect())
        }

        /// Answers nothing any more until the session gives up, and lists what that brings.
        fn silence(&mut self) -> String {
            self.unanswered.clear();
            self.now += 1_000;
            self.says(Session::tick)
        }
    }

    fn text(commands: Vec<Vec<u8>>) -> String {
        let texts = commands
            .into_iter()
            .map(|c| String::from_utf8(c).unwrap().replace("AT+PIO", ""));
        texts.collect::<Vec<_>>().join(" ")
    }

    fn pretend() -> Phone {
        Phone::ready(Protocol::Pretend)
    }

    fn real() -> Phone {
        Phone::ready(Protocol::ScController)
    }

    const START: &str = "91 50 40 80 70 20 61 B1";
    const STOP: &str = "30 A0 50 40 80 70 20";

    /// Plays to the end or to `until`, and lists when each block started.
    fn playlist(blocks: &[(u32, Block)], until: u64) -> Vec<(u64, u32)> {
        let mut phone = pretend();
        phone.tell(|s, now| s.play(&program(blocks), now, 7).unwrap());
        let mut list = Vec::new();
        while let (Some(id), Some(wake)) = (phone.update.playing, phone.update.wake_at) {
            list.push((phone.now, id));
            assert!(wake > phone.now, "time must pass");
            // The controller answers at once, so only the program is waited for.
            while !phone.unanswered.is_empty() {
                phone.answer();
            }
            phone.now = phone.update.wake_at.unwrap();
            if phone.now >= until {
                break;
            }
            phone.tell(Session::tick);
        }
        list
    }

    #[test]
    fn blocks_play_in_order_and_take_their_time() {
        // 1 on, 2 wait 0.5 s, 3 twice { 5 on } 4, 6 off
        let wait = Block::Wait { tenths: 5 };
        let twice = Block::Repeat { times: Some(2) };
        let off = Block::Off { output: None };
        let list = playlist(
            &[
                (0, on(Output::D1)),
                (1, wait),
                (2, twice),
                (3, on(Output::D2)),
                (5, off),
            ],
            10_000,
        );
        assert_eq!(list, [(0, 1), (100, 2), (600, 5), (700, 5), (800, 6)]);
    }

    #[test]
    fn random_plays_one_of_its_blocks_whole_and_over_time_all_of_them() {
        // 1 forever { 3 random { 5 on D1, 6 twice { 8 on D2 } 7 } 4 } 2
        let twice = Block::Repeat { times: Some(2) };
        let list = playlist(
            &[
                (0, FOREVER),
                (1, Block::Random),
                (2, on(Output::D1)),
                (3, twice),
                (4, on(Output::D2)),
            ],
            20_000,
        );
        let ids: Vec<u32> = list.iter().map(|(_, id)| *id).collect();
        assert!(ids.contains(&5) && ids.contains(&8));
        for run in ids.split(|&id| id == 5) {
            assert!(run.iter().all(|&id| id == 8) && run.len() % 2 == 0);
        }
    }

    #[test]
    fn a_program_that_never_waits_cannot_hang_the_app() {
        for blocks in [
            &[(0, FOREVER)][..],
            &[(0, FOREVER), (1, Block::Random)],
            &[(0, FOREVER), (1, FOREVER), (2, FOREVER)],
            &[(0, FOREVER), (1, Block::Repeat { times: Some(100) })],
            &[(0, FOREVER), (1, Block::Random), (2, FOREVER)],
        ] {
            let list = playlist(blocks, 5_000);
            assert!(list.len() <= 50, "{blocks:?}");
        }
        assert_eq!(playlist(&[(0, Block::Random)], 1_000), []);
    }

    #[test]
    fn a_late_tick_does_not_play_in_a_rush() {
        let mut phone = pretend();
        let blocks = [
            (0, on(Output::D1)),
            (1, on(Output::D2)),
            (2, on(Output::D3)),
        ];
        phone.tell(|s, now| s.play(&program(&blocks), now, 0).unwrap());
        phone.answers();
        phone.now = 60_000;
        phone.tell(Session::tick);
        assert_eq!(phone.update.playing, Some(2));
        assert_eq!(phone.update.wake_at, Some(60_100));
    }

    #[test]
    fn stop_turns_everything_off_at_once_and_it_stays_off() {
        let mut phone = pretend();
        let forever = program(&[(0, FOREVER), (1, on(Output::D1)), (2, on(Output::A))]);
        let play = phone.hears(|s, now| s.play(&forever, now, 0).unwrap());
        assert!(play.unwrap().d1);
        // The first command is still on its way, so this one waits. Stop doesn't.
        phone.now = 100;
        assert_eq!(phone.hears(Session::tick), None);
        assert_eq!(phone.hears(Session::stop), Some(Outputs::OFF));
        assert_eq!(
            (phone.update.is_playing, phone.update.playing),
            (false, None)
        );
        assert_eq!(phone.answers(), "");
        assert_eq!(phone.update.wake_at, None);
        for later in [200, 10_000] {
            phone.now = later;
            assert_eq!(phone.hears(Session::tick), None);
            assert!(!phone.update.outputs.any_on() && !phone.update.lamps.any_on());
        }
        // Pressed again with everything off, it still says so to the controller.
        assert_eq!(phone.hears(Session::stop), Some(Outputs::OFF));
    }

    #[test]
    fn stop_works_for_switches_and_keeps_the_level() {
        let mut phone = pretend();
        phone.tell(|s, now| s.set_level(Pair::D1D2, Level::Low, now));
        phone.answers();
        let on = phone.hears(|s, now| s.set_output(Output::D2, true, now));
        assert!(on.unwrap().d2);
        let off = phone.hears(Session::stop).unwrap();
        assert!(!off.any_on());
        assert_eq!(off.level_d1d2, Level::Low);
    }

    #[test]
    fn a_switch_ends_the_program_and_turns_off_what_it_had_on() {
        let only = |output| {
            let mut outputs = Outputs::OFF;
            outputs.set(output, true);
            outputs
        };
        let forever = program(&[(0, FOREVER), (1, on(Output::D1)), (2, on(Output::A))]);
        let playing = || {
            let mut phone = pretend();
            phone.tell(|s, now| s.play(&forever, now, 0).unwrap());
            phone.answers();
            phone.now = 100;
            let both = phone.hears(Session::tick).unwrap();
            assert!(both.d1 && both.a);
            phone.answers();
            phone
        };
        let low = Outputs {
            level_d1d2: Level::Low,
            ..Outputs::OFF
        };
        type Press = fn(&Session, u64) -> Update;
        let presses: [(Press, Outputs); 3] = [
            (
                |s, now| s.set_output(Output::D2, true, now),
                only(Output::D2),
            ),
            (|s, now| s.set_output(Output::D1, false, now), Outputs::OFF),
            (|s, now| s.set_level(Pair::D1D2, Level::Low, now), low),
        ];
        for (press, left) in presses {
            let mut phone = playing();
            assert_eq!(phone.hears(press), Some(left));
            assert_eq!(
                (phone.update.is_playing, phone.update.playing),
                (false, None)
            );
            phone.answers();
            phone.now = 10_000;
            phone.tell(Session::tick);
            assert_eq!((phone.update.outputs, phone.update.lamps), (left, left));
        }

        // Without a program, one switch leaves the others alone.
        let mut phone = pretend();
        phone.tell(|s, now| s.set_output(Output::D1, true, now));
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        assert!(phone.update.outputs.d1 && phone.update.outputs.a);
    }

    #[test]
    fn stop_does_not_lose_a_level_that_was_waiting() {
        let mut phone = Phone::new(Protocol::ScController, false);
        assert_eq!(phone.says(Session::connected), START);
        assert_eq!(
            phone.says(|s, now| s.set_level(Pair::D1D2, Level::Low, now)),
            ""
        );
        assert_eq!(phone.says(Session::stop), STOP);
        assert_eq!(phone.answers(), "60");
    }

    #[test]
    fn a_failed_command_is_sent_again_and_stop_too() {
        let mut phone = real();
        assert_eq!(
            phone.says(|s, now| s.set_output(Output::D1, true, now)),
            "31 51"
        );
        assert_eq!(phone.silence(), "91 40 80 70 20 61 B1 31 51");
        assert_eq!(phone.says(Session::stop), STOP);
        // What was on its way before it is answered, and Stop isn't.
        for _ in 0..9 {
            assert!(phone.answer().is_empty());
        }
        assert_eq!(phone.silence(), START);
        assert_eq!(phone.answers(), "");
        assert_eq!(phone.update.wake_at, None);
    }

    #[test]
    fn stop_gets_all_its_tries() {
        let mut phone = real();
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        assert_eq!(phone.silence(), "91 50 40 80 70 61 B1 21");
        phone.silence();
        // Two rounds have failed, and that doesn't count against Stop.
        assert_eq!(phone.says(Session::stop), STOP);
        for _ in 0..2 {
            assert_eq!(phone.silence(), START);
            assert!(!phone.update.hang_up);
        }
    }

    #[test]
    fn stop_is_the_last_thing_said_before_giving_up() {
        let mut phone = real();
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        phone.silence();
        phone.silence();
        assert_eq!(phone.silence(), STOP);
        assert!(!phone.update.outputs.any_on());
        for _ in 1..LAST_STOPS {
            // Nothing goes on any more, and nothing else is said.
            assert_eq!(phone.says(|s, now| s.set_output(Output::A, true, now)), "");
            assert!(!phone.update.hang_up);
            assert_eq!(phone.silence(), STOP);
        }
        assert_eq!(phone.silence(), "");
        assert!(phone.update.hang_up);
        // Said once, and nothing follows it.
        assert_eq!(phone.says(Session::stop), "");
        assert_eq!((phone.update.hang_up, phone.update.wake_at), (false, None));
        assert!(phone.session.disconnected(0).lost);
    }

    #[test]
    fn pressing_stop_again_and_again_still_ends_in_giving_up() {
        let mut phone = real();
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        for _ in 0..200 {
            phone.now += 90;
            phone.tell(Session::stop);
            if phone.update.wake_at.is_some_and(|at| at <= phone.now) {
                phone.tell(Session::tick);
            }
            if phone.update.hang_up {
                break;
            }
        }
        assert!(phone.update.hang_up && phone.now < 10_000);
    }

    #[test]
    fn letting_go_ends_with_a_stop_that_was_answered() {
        let mut phone = real();
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        phone.tell(|s, now| s.set_level(Pair::D1D2, Level::Low, now));
        assert_eq!(phone.says(Session::leave), STOP);
        assert_eq!(phone.silence(), STOP);
        assert!(!phone.update.hang_up);
        // The level waits for the next connection.
        assert_eq!(phone.answers(), "");
        assert!(phone.update.hang_up);
        phone.tell(Session::disconnected);
        assert!(!phone.update.lost);
        phone.tell(Session::connected);
        assert_eq!(phone.update.outputs.level_d1d2, Level::Low);

        // With nobody there, there is nothing to wait for.
        phone.tell(Session::disconnected);
        assert_eq!(phone.says(Session::leave), "");
        assert!(phone.update.hang_up);
    }

    #[test]
    fn letting_go_gets_all_its_tries_whatever_failed_before() {
        let mut phone = real();
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        phone.answers();
        phone.tell(|s, now| s.set_output(Output::A, false, now));
        phone.silence();
        phone.silence();
        assert_eq!(phone.says(Session::leave), STOP);
        for _ in 1..LAST_STOPS {
            assert_eq!(phone.silence(), STOP);
        }
        assert_eq!(phone.silence(), "");
        assert!(phone.update.hang_up);
    }

    #[test]
    fn a_level_stays_low_until_someone_or_a_block_changes_it() {
        let mut phone = real();
        phone.tell(|s, now| s.set_level(Pair::D1D2, Level::Low, now));
        phone.answers();
        let one = program(&[(0, on(Output::D1))]);
        assert_eq!(phone.says(|s, now| s.play(&one, now, 0).unwrap()), "31 51");
        phone.tell(Session::disconnected);
        assert_eq!(phone.says(Session::connected), "91 50 40 80 70 20 60 B1");
        assert_eq!(phone.update.outputs.level_d1d2, Level::Low);
    }

    #[test]
    fn stop_overtakes_what_has_not_left_yet() {
        let mut phone = real();
        let session = &phone.session;
        session.set_output(Output::D1, true, 0);
        session.set_level(Pair::D1D2, Level::Low, 0);
        // `31` leaves, and there is no room for `51`.
        assert_eq!(session.next_command().unwrap(), b"AT+PIO31");
        phone.unanswered.push(b"AT+PIO31".to_vec());
        assert_eq!(phone.says(Session::stop), STOP);
        // `51` never leaves, and because of that it all goes out once more.
        assert_eq!(phone.answers(), "91 50 40 80 70 20 60 B1");
        assert!(!phone.update.outputs.any_on() && !phone.update.lamps.any_on());
    }

    #[test]
    fn a_lost_controller_counts_as_on_until_it_says_otherwise() {
        fn a_on(s: &Session, now: u64) -> Update {
            s.set_output(Output::A, true, now)
        }
        let mut phone = real();
        phone.tell(a_on);
        phone.answers();
        assert!(!phone.update.lost && phone.update.may_be_on);
        phone.unanswered.clear();
        phone.tell(Session::disconnected);
        assert!(phone.update.lost);
        phone.tell(Session::stop);
        assert!(phone.update.lost);
        phone.tell(Session::connected);
        assert!(phone.update.lost);
        for _ in 0..7 {
            phone.answer();
            assert!(phone.update.lost);
        }
        phone.answer();
        assert!(!phone.update.lost);

        // A Stop that was answered leaves no doubt.
        phone.tell(a_on);
        phone.answers();
        phone.tell(Session::leave);
        phone.answers();
        phone.tell(Session::disconnected);
        assert!(!phone.update.lost);

        // Or a person looks after it.
        phone.tell(Session::connected);
        phone.tell(a_on);
        phone.answers();
        phone.unanswered.clear();
        phone.tell(Session::disconnected);
        assert!(phone.update.lost);
        phone.tell(Session::switched_off);
        assert!(!phone.update.lost);
        phone.tell(Session::disconnected);
        assert!(!phone.update.lost);

        // It's found again, but the first round fails, and someone turns D1 on meanwhile. What is on now is known then.
        let mut phone = real();
        phone.tell(a_on);
        phone.unanswered.clear();
        phone.tell(Session::disconnected);
        assert!(phone.update.lost);
        phone.tell(Session::connected);
        phone.tell(|s, now| s.set_output(Output::D1, true, now));
        assert_eq!(phone.silence(), "91 40 80 70 20 61 B1 31 51");
        phone.answers();
        let known = &phone.update;
        assert!(known.outputs.d1 && known.may_be_on && !known.lost);
        // And that it's off can't be said of what is on now.
        phone.tell(Session::switched_off);
        phone.tell(Session::disconnected);
        assert!(phone.update.lost);

        // Starting the app again doesn't make it forget.
        let mut phone = Phone::new(Protocol::ScController, true);
        phone.tell(Session::connected);
        assert!(phone.update.lost);
        phone.answers();
        assert!(!phone.update.lost);
    }

    #[test]
    fn a_late_answer_to_an_older_off_does_not_count_for_the_last_one() {
        let mut phone = real();
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        phone.answers();
        assert_eq!(
            phone.says(|s, now| s.set_output(Output::A, false, now)),
            "20"
        );
        phone.tell(|s, now| s.set_output(Output::A, true, now));
        // The answer to that Off takes over a second, so everything is sent again, and ends with On.
        phone.now += 1_000;
        assert_eq!(phone.says(Session::tick), "91 50 40 80 70 61 B1 21");
        assert_eq!(phone.says(Session::leave), STOP);
        // All of it is answered then, but for the last Off. That one is what counts.
        for _ in 1..phone.unanswered.len() {
            phone.answer();
            assert!(!phone.update.hang_up);
        }
        assert_eq!(text(phone.unanswered.clone()), "20");
        phone.tell(Session::disconnected);
        assert!(phone.update.lost);
    }

    #[test]
    fn nothing_goes_on_while_the_app_is_letting_go() {
        let mut phone = real();
        assert_eq!(phone.says(Session::leave), STOP);
        phone.tell(|s, now| s.set_output(Output::D1, true, now));
        let one = program(&[(0, on(Output::D1))]);
        assert!(phone.session.play(&one, 0, 0).is_err());
        assert_eq!(phone.answers(), "");
        assert!(!phone.update.outputs.any_on() && phone.update.hang_up);
        phone.tell(Session::disconnected);
        phone.tell(Session::connected);
        phone.tell(|s, now| s.set_output(Output::D1, true, now));
        assert!(phone.update.outputs.d1);
    }

    #[test]
    fn only_the_latest_change_is_sent_after_a_slow_command() {
        let mut phone = pretend();
        phone.tell(|s, now| s.set_output(Output::D1, true, now));
        assert_eq!(
            phone.hears(|s, now| s.set_output(Output::D1, false, now)),
            None
        );
        assert_eq!(
            phone.hears(|s, now| s.set_output(Output::D3, true, now)),
            None
        );
        let latest = decode_pretend(phone.answer().last().unwrap()).unwrap();
        assert!(!latest.d1 && latest.d3);
    }

    #[test]
    fn losing_the_connection_ends_everything_and_coming_back_starts_with_off() {
        let mut phone = pretend();
        let forever = program(&[(0, FOREVER), (1, on(Output::D1))]);
        phone.tell(|s, now| s.play(&forever, now, 0).unwrap());
        assert_eq!(phone.hears(Session::disconnected), None);
        assert_eq!(
            (phone.update.is_playing, phone.update.wake_at),
            (false, None)
        );
        assert!(!phone.update.outputs.any_on());
        assert_eq!(
            phone.hears(|s, now| s.set_output(Output::D1, true, now)),
            None
        );
        assert_eq!(phone.hears(Session::stop), None);
        assert_eq!(
            phone.session.play(&forever, 0, 0),
            Err(SessionError::NotConnected)
        );
        assert_eq!(phone.hears(Session::connected), Some(Outputs::OFF));
    }
}
