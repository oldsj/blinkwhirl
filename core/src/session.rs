//! One connection to a controller: what it should be doing, what it has been told, and the program playing.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::outputs::{Level, Output, Outputs, Pair};
use crate::program::{Program, ProgramError};
use crate::protocol::Protocol;
use crate::runner::Runner;

/// Writes that may fail in a row before the connection counts as broken.
const MAX_FAILURES: u32 = 3;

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
    /// Writes keep failing: drop the connection.
    pub broken: bool,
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
    runner: Option<Runner>,
}

#[uniffi::export]
impl Session {
    #[uniffi::constructor]
    pub fn new(protocol: Protocol) -> Self {
        Self(Mutex::new(State {
            protocol,
            connected: false,
            outputs: Outputs::OFF,
            told: None,
            unwritten: 0,
            failed: false,
            failures: 0,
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
        state.reset();
        state.update()
    }

    /// Turns everything off and ends the program. This doesn't wait for commands that are still on their way.
    pub fn stop(&self) -> Update {
        let mut state = self.lock();
        state.runner = None;
        state.outputs.all_off();
        let commands = state.protocol.encode_stop(&state.outputs);
        let send = state.sent(commands);
        // Stopping says nothing about the levels, so one that was still waiting to be sent still is.
        if let Some(told) = &mut state.told {
            told.all_off();
        }
        Update {
            send,
            ..state.update()
        }
    }

    /// A child pressed a switch. That ends the program: two hands on one switch would only confuse.
    pub fn set_output(&self, output: Output, on: bool) -> Update {
        let mut state = self.lock();
        if state.connected {
            state.runner = None;
            state.outputs.set(output, on);
        }
        state.update()
    }

    pub fn set_level(&self, pair: Pair, level: Level) -> Update {
        let mut state = self.lock();
        if state.connected {
            state.runner = None;
            state.outputs.set_level(pair, level);
        }
        state.update()
    }

    /// Plays a program from the start, with everything off. What it leaves on at its end stays on until Stop.
    pub fn play(&self, program: &Program, now: u64, seed: u64) -> Result<Update, SessionError> {
        let mut state = self.lock();
        if !state.connected {
            return Err(SessionError::NotConnected);
        }
        state.runner = Some(Runner::new(program, now, seed)?);
        state.outputs = Outputs::OFF;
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
        if state.unwritten == 0 {
            if state.failed {
                state.failed = false;
                state.failures += 1;
                state.told = None;
            } else {
                state.failures = 0;
            }
        }
        state.update()
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing here panics halfway through a change, so a poisoned lock still holds a whole state.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn reset(&mut self) {
        *self = Self {
            protocol: self.protocol,
            connected: false,
            outputs: Outputs::OFF,
            told: None,
            unwritten: 0,
            failed: false,
            failures: 0,
            runner: None,
        };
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
        let broken = self.failures >= MAX_FAILURES;
        // One thing at a time: while a command is on its way, changes pile up here and only the latest is
        // sent, so the controller never works through a queue of old ones.
        let send = if broken || self.unwritten > 0 || self.told == Some(self.outputs) {
            Vec::new()
        } else {
            let commands = self.protocol.encode(self.told.as_ref(), &self.outputs);
            self.told = Some(self.outputs);
            self.sent(commands)
        };
        Update {
            send,
            outputs: self.outputs,
            playing: self.runner.as_ref().and_then(Runner::playing),
            wake_at: self.runner.as_ref().and_then(Runner::wake_at),
            broken,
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
        let session = Session::new(Protocol::Pretend);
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
    fn stop_does_not_lose_a_level_that_was_waiting() {
        let session = Session::new(Protocol::ScController);
        let mut on_their_way = session.connected().send.len();
        assert!(session.set_level(Pair::D1D2, Level::Low).send.is_empty());
        on_their_way += session.stop().send.len();
        let sent: Vec<_> = (0..on_their_way)
            .flat_map(|_| session.written(true).send)
            .collect();
        assert_eq!(sent, [b"AT+PIO60"]);
    }

    #[test]
    fn a_failed_command_is_sent_again_and_stop_too() {
        let session = connected();
        session.set_output(Output::D1, true);
        assert!(received(&session.written(false)).unwrap().d1);
        session.stop();
        assert_eq!(received(&session.written(true)), None);
        assert_eq!(received(&session.written(false)), Some(Outputs::OFF));
        assert!(session.written(false).broken);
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
