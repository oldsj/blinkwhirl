//! One connection to a controller: what it should be doing, what it has been told, and the program playing.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::outputs::{Level, Output, Outputs, Pair};
use crate::program::{Program, ProgramError};
use crate::protocol::Protocol;
use crate::runner::Runner;

/// Writes that may fail in a row before the connection counts as broken.
const MAX_FAILURES: u32 = 3;
/// How often Stop is sent before the app lets go of a controller that doesn't answer it.
const LAST_STOPS: u32 = 4;

/// What the app should do now. Every call on a session returns one.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Update {
    /// Commands to write to the controller, in this order. Report each one with `written`.
    pub send: Vec<Vec<u8>>,
    pub outputs: Outputs,
    /// The block being played, by id.
    pub playing: Option<u32>,
    /// When to call `tick`, on the clock the app passes in. None when no program is playing.
    pub wake_at: Option<u64>,
    /// Writes keep failing: let go of the controller, once `send` and what follows it has been answered or has
    /// failed. That is Stop, a few more times. This is said once.
    pub broken: bool,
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
    /// What the controller was last told. None if that isn't known.
    told: Option<Outputs>,
    /// Commands sent and not yet reported as written.
    unwritten: usize,
    /// One of those has failed.
    failed: bool,
    failures: u32,
    /// The app is letting go of the controller. Only Stop is sent now, and nothing may be turned on.
    leaving: bool,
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
            told: None,
            unwritten: 0,
            failed: false,
            failures: 0,
            leaving: false,
            may_be_on,
            lost: may_be_on,
            runner: None,
        }))
    }

    /// The controller is ready for commands. The first ones turn everything off.
    pub fn connected(&self) -> Update {
        let mut state = self.lock();
        state.reset();
        state.connected = true;
        state.update()
    }

    /// The connection is gone, whoever ended it.
    pub fn disconnected(&self) -> Update {
        let mut state = self.lock();
        state.lost |= state.may_be_on;
        state.reset();
        state.update()
    }

    /// Turns everything off and ends the program. This doesn't wait for commands that are still on their way.
    /// The app drops those that haven't left yet and reports them as failed, after this.
    pub fn stop(&self) -> Update {
        let mut state = self.lock();
        let send = state.stop();
        Update {
            send,
            ..state.update()
        }
    }

    /// Stop, before the app lets go of the controller. After this, nothing goes on until it's connected again.
    pub fn leave(&self) -> Update {
        let mut state = self.lock();
        if !state.leaving {
            state.leaving = true;
            state.failures = 0;
        }
        drop(state);
        self.stop()
    }

    /// Someone turned the controller itself off, and says so.
    pub fn switched_off(&self) -> Update {
        let mut state = self.lock();
        state.lost = false;
        // What has been turned on since it was found again still counts.
        state.may_be_on &= state.connected;
        state.update()
    }

    /// A child pressed a switch. That ends the program, because two hands on one switch would only confuse, and turns off
    /// what it had on, because the block that would have done so isn't played any more.
    pub fn set_output(&self, output: Output, on: bool) -> Update {
        let mut state = self.lock();
        if state.is_ready() {
            state.end_program();
            state.outputs.set(output, on);
        }
        state.update()
    }

    /// Ends the program as `set_output` does.
    pub fn set_level(&self, pair: Pair, level: Level) -> Update {
        let mut state = self.lock();
        if state.is_ready() {
            state.end_program();
            state.outputs.set_level(pair, level);
        }
        state.update()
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
        state.tick(now);
        Ok(state.update())
    }

    pub fn tick(&self, now: u64) -> Update {
        let mut state = self.lock();
        state.tick(now);
        state.update()
    }

    /// A command reached the controller, or failed to.
    pub fn written(&self, ok: bool) -> Update {
        let mut state = self.lock();
        state.unwritten = state.unwritten.saturating_sub(1);
        state.failed |= !ok;
        if state.unwritten > 0 {
            return state.update();
        }
        if !state.failed {
            state.failures = 0;
            if state.leaving || state.told.is_some_and(|told| !told.any_on()) {
                state.may_be_on = false;
            }
            // It has said what it's doing now, so what it did before doesn't matter any more.
            state.lost &= state.may_be_on && state.told.is_none();
            return state.update();
        }
        state.failed = false;
        state.told = None;
        state.failures += 1;
        if state.leaving && state.failures < LAST_STOPS {
            let commands = state.protocol.encode_stop(&state.outputs);
            return Update {
                send: state.sent(commands),
                ..state.update()
            };
        }
        if state.leaving || state.failures < MAX_FAILURES {
            return state.update();
        }
        state.leaving = true;
        state.failures = 0;
        Update {
            send: state.stop(),
            broken: true,
            ..state.update()
        }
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
            told: None,
            unwritten: 0,
            failed: false,
            failures: 0,
            leaving: false,
            may_be_on: self.may_be_on,
            lost: self.lost,
            runner: None,
        };
    }

    fn stop(&mut self) -> Vec<Vec<u8>> {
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
        let commands = self.protocol.encode_stop(&self.outputs);
        self.sent(commands)
    }

    /// Everything on is the program's: it started with everything off, and a switch ends it.
    fn end_program(&mut self) {
        if self.runner.take().is_some() {
            self.outputs.all_off();
        }
    }

    fn tick(&mut self, now: u64) {
        if let Some(runner) = &mut self.runner {
            runner.tick(now, &mut self.outputs);
            if runner.wake_at().is_none() {
                self.runner = None;
            }
        }
    }

    fn sent(&mut self, commands: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        if !self.connected {
            return Vec::new();
        }
        self.unwritten += commands.len();
        commands
    }

    fn update(&mut self) -> Update {
        // One thing at a time: while a command is on its way, changes pile up here and only the latest is
        // sent, so the controller never works through a queue of old ones.
        let send = if self.leaving || self.unwritten > 0 || self.told == Some(self.outputs) {
            Vec::new()
        } else {
            let commands = self.protocol.encode(self.told.as_ref(), &self.outputs);
            self.told = Some(self.outputs);
            self.may_be_on |= self.connected && self.outputs.any_on();
            self.sent(commands)
        };
        Update {
            send,
            outputs: self.outputs,
            playing: self.runner.as_ref().and_then(Runner::playing),
            wake_at: self.runner.as_ref().and_then(Runner::wake_at),
            broken: false,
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

    fn connected() -> Session {
        let session = Session::new(Protocol::Pretend, false);
        assert_eq!(received(&session.connected()), Some(Outputs::OFF));
        session.written(true);
        session
    }

    /// The last thing the controller hears from an update.
    fn received(update: &Update) -> Option<Outputs> {
        update
            .send
            .last()
            .map(|command| decode_pretend(command).unwrap())
    }

    /// Plays to the end or to `until`, and lists when each block started.
    fn playlist(blocks: &[(u32, Block)], until: u64) -> Vec<(u64, u32)> {
        let session = connected();
        let mut update = session.play(&program(blocks), 0, 7).unwrap();
        let mut list = Vec::new();
        let mut now = 0;
        while let (Some(id), Some(wake)) = (update.playing, update.wake_at) {
            list.push((now, id));
            assert!(wake > now, "time must pass");
            now = wake;
            if now >= until {
                break;
            }
            update = session.tick(now);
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
        let session = connected();
        let blocks = [
            (0, on(Output::D1)),
            (1, on(Output::D2)),
            (2, on(Output::D3)),
        ];
        session.play(&program(&blocks), 0, 0).unwrap();
        let update = session.tick(60_000);
        assert_eq!(update.playing, Some(2));
        assert_eq!(update.wake_at, Some(60_100));
    }

    #[test]
    fn stop_turns_everything_off_at_once_and_it_stays_off() {
        let session = connected();
        let forever = program(&[(0, FOREVER), (1, on(Output::D1)), (2, on(Output::A))]);
        assert!(received(&session.play(&forever, 0, 0).unwrap()).unwrap().d1);
        // The first command is still on its way, so this one waits. Stop doesn't.
        assert_eq!(received(&session.tick(100)), None);
        let update = session.stop();
        assert_eq!(received(&update), Some(Outputs::OFF));
        assert_eq!((update.playing, update.wake_at), (None, None));
        for update in [
            session.written(true),
            session.written(true),
            session.tick(200),
            session.tick(10_000),
        ] {
            assert_eq!(received(&update), None);
            assert!(!update.outputs.any_on());
        }
        // Pressed again with everything off, it still says so to the controller.
        assert_eq!(received(&session.stop()), Some(Outputs::OFF));
    }

    #[test]
    fn stop_works_for_switches_and_keeps_the_level() {
        let session = connected();
        session.set_level(Pair::D1D2, Level::Low);
        session.written(true);
        assert!(received(&session.set_output(Output::D2, true)).unwrap().d2);
        let off = received(&session.stop()).unwrap();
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
            let session = connected();
            session.play(&forever, 0, 0).unwrap();
            session.written(true);
            let both = received(&session.tick(100)).unwrap();
            assert!(both.d1 && both.a);
            session.written(true);
            session
        };
        let low = Outputs {
            level_d1d2: Level::Low,
            ..Outputs::OFF
        };
        type Press = fn(&Session) -> Update;
        let presses: [(Press, Outputs); 3] = [
            (|s| s.set_output(Output::D2, true), only(Output::D2)),
            (|s| s.set_output(Output::D1, false), Outputs::OFF),
            (|s| s.set_level(Pair::D1D2, Level::Low), low),
        ];
        for (press, left) in presses {
            let session = playing();
            let update = press(&session);
            assert_eq!(received(&update), Some(left));
            assert_eq!((update.playing, update.wake_at), (None, None));
            session.written(true);
            assert_eq!(session.tick(10_000).outputs, left);
        }

        // Without a program, one switch leaves the others alone.
        let session = connected();
        session.set_output(Output::D1, true);
        let both = session.set_output(Output::A, true).outputs;
        assert!(both.d1 && both.a);
    }

    #[test]
    fn stop_does_not_lose_a_level_that_was_waiting() {
        let session = Session::new(Protocol::ScController, false);
        let mut on_their_way = session.connected().send.len();
        assert!(session.set_level(Pair::D1D2, Level::Low).send.is_empty());
        on_their_way += session.stop().send.len();
        let sent: Vec<_> = (0..on_their_way)
            .flat_map(|_| session.written(true).send)
            .collect();
        assert_eq!(sent, [b"AT+PIO60"]);
    }

    /// Reports so many commands, and lists what the answers bring, joined up and without `AT+PIO`.
    fn report(session: &Session, commands: usize, ok: bool) -> (String, Update) {
        let updates: Vec<_> = (0..commands).map(|_| session.written(ok)).collect();
        let send = updates.iter().flat_map(|update| update.send.clone());
        let text = send.map(|c| String::from_utf8(c).unwrap().replace("AT+PIO", ""));
        (
            text.collect::<Vec<_>>().join(" "),
            updates.last().unwrap().clone(),
        )
    }

    fn real() -> Session {
        let session = Session::new(Protocol::ScController, false);
        let first = session.connected().send.len();
        assert_eq!(report(&session, first, true).0, "");
        session
    }

    #[test]
    fn a_failed_command_is_sent_again_and_stop_too() {
        let session = connected();
        session.set_output(Output::D1, true);
        assert!(received(&session.written(false)).unwrap().d1);
        session.stop();
        assert_eq!(received(&session.written(true)), None);
        assert_eq!(received(&session.written(false)), Some(Outputs::OFF));
    }

    #[test]
    fn stop_gets_all_its_tries() {
        let session = real();
        session.set_output(Output::A, true);
        assert_eq!(report(&session, 1, false).0, "91 50 40 80 70 61 B1 21");
        report(&session, 8, false);
        // Two rounds have failed, and that doesn't count against Stop.
        assert_eq!(session.stop().send.len(), 7);
        for sent in [8 + 7, 8] {
            let (again, update) = report(&session, sent, false);
            assert_eq!(again, "91 50 40 80 70 20 61 B1");
            assert!(!update.broken);
        }
    }

    const STOP: &str = "30 A0 50 40 80 70 20";

    #[test]
    fn stop_is_the_last_thing_said_before_giving_up() {
        let session = real();
        session.set_output(Output::A, true);
        report(&session, 1, false);
        report(&session, 8, false);
        let (last, update) = report(&session, 8, false);
        assert_eq!((last.as_str(), update.broken), (STOP, true));
        assert!(!update.outputs.any_on());
        for _ in 1..LAST_STOPS {
            // Nothing goes on any more, and nothing else is said.
            assert!(session.set_output(Output::A, true).send.is_empty());
            let (again, update) = report(&session, 7, false);
            assert_eq!((again.as_str(), update.broken), (STOP, false));
        }
        assert_eq!(report(&session, 7, false).0, "");
        assert!(session.disconnected().lost);
    }

    #[test]
    fn pressing_stop_again_and_again_still_ends_in_giving_up() {
        let session = real();
        let mut sent = session.set_output(Output::A, true).send.len();
        let mut gave_up = false;
        for _ in 0..20 {
            sent += session.stop().send.len();
            let updates: Vec<_> = (0..sent).map(|_| session.written(false)).collect();
            sent = updates.iter().map(|update| update.send.len()).sum();
            gave_up |= updates.iter().any(|update| update.broken);
            if sent == 0 {
                break;
            }
        }
        assert!(gave_up && sent == 0);
    }

    #[test]
    fn letting_go_ends_with_a_stop_that_was_answered() {
        let session = real();
        session.set_output(Output::A, true);
        session.set_level(Pair::D1D2, Level::Low);
        assert_eq!(session.leave().send.len(), 7);
        assert_eq!(report(&session, 1 + 7, false).0, STOP);
        // The level waits for the next connection.
        assert_eq!(report(&session, 7, true).0, "");
        assert!(!session.disconnected().lost);
        assert_eq!(session.connected().outputs.level_d1d2, Level::Low);
    }

    #[test]
    fn a_level_stays_low_until_someone_or_a_block_changes_it() {
        let session = real();
        session.set_level(Pair::D1D2, Level::Low);
        session.written(true);
        let one = program(&[(0, on(Output::D1))]);
        let play = session.play(&one, 0, 0).unwrap();
        assert_eq!(play.send, [b"AT+PIO31", b"AT+PIO51"]);
        session.disconnected();
        let again = session.connected();
        assert_eq!(again.outputs.level_d1d2, Level::Low);
        assert!(again.send.contains(&b"AT+PIO60".to_vec()));
    }

    #[test]
    fn stop_overtakes_what_has_not_left_yet() {
        let session = real();
        session.set_output(Output::D1, true);
        session.set_level(Pair::D1D2, Level::Low);
        // `31` has been answered and `51` hasn't left: the app drops it, stops, and reports it as failed.
        assert_eq!(report(&session, 1, true).0, "");
        assert_eq!(session.stop().send.len(), 7);
        assert_eq!(report(&session, 1, false).0, "");
        let (rest, update) = report(&session, 7, true);
        assert_eq!(rest, "91 50 40 80 70 20 60 B1");
        assert!(!update.outputs.any_on());
    }

    #[test]
    fn a_lost_controller_counts_as_on_until_it_says_otherwise() {
        let session = real();
        let on = session.set_output(Output::A, true).send.len();
        assert!(!report(&session, on, true).1.lost);
        assert!(session.disconnected().lost);
        assert!(session.stop().lost);
        let off = session.connected();
        assert!(off.lost);
        assert!(report(&session, off.send.len() - 1, true).1.lost);
        assert!(!session.written(true).lost);

        // A Stop that was answered leaves no doubt.
        session.set_output(Output::A, true);
        session.written(true);
        let stop = session.leave().send.len();
        report(&session, stop, true);
        assert!(!session.disconnected().lost);

        // Or a person looks after it.
        session.connected();
        session.set_output(Output::A, true);
        report(&session, 8, true);
        assert!(session.disconnected().lost);
        assert!(!session.switched_off().lost);
        assert!(!session.disconnected().lost);

        // It's found again, but the first round fails, and someone turns D1 on meanwhile. What is on now is known then.
        let session = real();
        session.set_output(Output::A, true);
        assert!(session.disconnected().lost);
        let sent = session.connected().send.len();
        session.set_output(Output::D1, true);
        let again = report(&session, sent, false).1.send.len();
        let known = report(&session, again, true).1;
        assert!(known.outputs.d1 && known.may_be_on && !known.lost);
        // And that it's off can't be said of what is on now.
        session.switched_off();
        assert!(session.disconnected().lost);

        // Starting the app again doesn't make it forget.
        let session = Session::new(Protocol::ScController, true);
        let off = session.connected();
        assert!(off.lost);
        assert!(!report(&session, off.send.len(), true).1.lost);
    }

    #[test]
    fn nothing_goes_on_while_the_app_is_letting_go() {
        let session = real();
        assert_eq!(session.leave().send.len(), 7);
        session.set_output(Output::D1, true);
        let one = program(&[(0, on(Output::D1))]);
        assert!(session.play(&one, 0, 0).is_err());
        let (rest, update) = report(&session, 7, true);
        assert_eq!((rest.as_str(), update.outputs.any_on()), ("", false));
        session.disconnected();
        session.connected();
        assert!(session.set_output(Output::D1, true).outputs.d1);
    }

    #[test]
    fn only_the_latest_change_is_sent_after_a_slow_command() {
        let session = connected();
        session.set_output(Output::D1, true);
        assert_eq!(received(&session.set_output(Output::D1, false)), None);
        assert_eq!(received(&session.set_output(Output::D3, true)), None);
        let latest = received(&session.written(true)).unwrap();
        assert!(!latest.d1 && latest.d3);
    }

    #[test]
    fn losing_the_connection_ends_everything_and_coming_back_starts_with_off() {
        let session = connected();
        let forever = program(&[(0, FOREVER), (1, on(Output::D1))]);
        session.play(&forever, 0, 0).unwrap();
        let gone = session.disconnected();
        assert_eq!((gone.send.len(), gone.wake_at), (0, None));
        assert!(!gone.outputs.any_on());
        assert!(session.set_output(Output::D1, true).send.is_empty());
        assert!(session.stop().send.is_empty());
        assert_eq!(
            session.play(&forever, 0, 0),
            Err(SessionError::NotConnected)
        );
        assert_eq!(received(&session.connected()), Some(Outputs::OFF));
    }
}
