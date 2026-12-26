//! What the app promises about a real controller, checked against a made-up one: whatever is on goes off on Stop, when
//! the phone is locked and when a lost controller is found again. If that can't be known, the app says so.

use std::collections::{BTreeSet, VecDeque};

use crate::outputs::{Level, Output, Pair};
use crate::program::{Block, Program, Step};
use crate::protocol::Protocol;
use crate::session::{Session, Update};

const OUTPUTS: [(Output, char); 5] = [
    (Output::D1, '5'),
    (Output::D2, '4'),
    (Output::D3, '8'),
    (Output::D4, '7'),
    (Output::A, '2'),
];
const STOP: [&str; 7] = ["30", "A0", "50", "40", "80", "70", "20"];
/// Milliseconds between two looks at the world.
const STEP: u64 = 5;

/// A phone with a radio, and a toy with outputs that stay as they are when the connection ends.
struct World {
    session: Session,
    update: Update,
    now: u64,
    dice: u64,
    connected: bool,
    /// What is on in the toy, by pin, levels included.
    toy: BTreeSet<char>,
    radio: VecDeque<String>,
    answers: VecDeque<(u64, String)>,
    /// Everything that left the app since it was connected.
    left: Vec<String>,
    /// How many commands the radio holds, and how many reach the toy at once, every so many milliseconds.
    room: usize,
    at_once: usize,
    every: u64,
    delay: u64,
    /// Of a hundred.
    lost_commands: u64,
    lost_answers: u64,
    /// Nothing goes either way until then.
    stuck_until: u64,
    /// Answers only wait until then.
    mute_until: u64,
    /// What someone asked to be on since the last Stop. Only Stop overtakes what is waiting to leave: an ordinary Off
    /// comes after the On before it.
    asked: BTreeSet<char>,
    /// What may be on when no program plays.
    wanted: BTreeSet<char>,
    hung_up_at: Option<u64>,
}

impl World {
    fn new(seed: u64) -> Self {
        let session = Session::new(Protocol::ScController, false);
        Self {
            update: session.tick(0),
            session,
            now: 0,
            dice: seed,
            connected: false,
            toy: BTreeSet::new(),
            radio: VecDeque::new(),
            answers: VecDeque::new(),
            left: Vec::new(),
            room: 30,
            at_once: 4,
            every: 15,
            delay: 20,
            lost_commands: 0,
            lost_answers: 0,
            stuck_until: 0,
            mute_until: 0,
            asked: BTreeSet::new(),
            wanted: BTreeSet::new(),
            hung_up_at: None,
        }
    }

    /// Connected, and the first commands are answered.
    fn ready(seed: u64) -> Self {
        let mut world = Self::new(seed);
        world.connect();
        world.wait(300);
        world.left.clear();
        world
    }

    fn below(&mut self, end: u64) -> u64 {
        self.dice = self.dice.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.dice;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % end
    }

    fn one_of<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[usize::try_from(self.below(choices.len() as u64)).unwrap()]
    }

    fn is_on(&self) -> bool {
        OUTPUTS.iter().any(|(_, pin)| self.toy.contains(pin))
    }

    /// Does something in the app, and lets go of the toy if the session says so.
    fn tell(&mut self, act: impl Fn(&Session, u64) -> Update) {
        self.update = act(&self.session, self.now);
        self.fill_radio();
        if self.update.hang_up {
            self.hung_up_at = Some(self.now);
            // Stop is the last thing it says, unless the radio is stuck and takes nothing more.
            let last = self.left.iter().rev().take(7).map(String::as_str);
            let last: BTreeSet<&str> = last.collect();
            let is_stuck = !self.radio.is_empty();
            assert!(is_stuck || last == BTreeSet::from(STOP), "{last:?}");
            // It takes the phone a moment, and nothing may come of what happens until then.
            for act in [Session::tick, Session::stop, Session::leave] {
                let update = act(&self.session, self.now);
                assert!(!update.hang_up && update.wake_at.is_none());
                assert_eq!(self.session.next_command(), None);
            }
            self.end();
        } else if !self.update.is_playing {
            let on = OUTPUTS.iter().filter(|(o, _)| self.update.outputs.get(*o));
            let on: BTreeSet<char> = on.map(|(_, pin)| *pin).collect();
            // It can be less, because switches do nothing while the app lets go.
            assert!(
                on.is_subset(&self.wanted),
                "{on:?} on, {:?} wanted",
                self.wanted
            );
        }
    }

    /// Someone closes the app without a word, and opens it again.
    fn restart(&mut self) {
        self.session = Session::new(Protocol::ScController, self.update.may_be_on);
        self.end();
    }

    fn fill_radio(&mut self) {
        while self.connected && self.radio.len() < self.room {
            let Some(command) = self.session.next_command() else {
                return;
            };
            let command = String::from_utf8(command).unwrap().replace("AT+PIO", "");
            let (pin, value) = (command.as_bytes()[0] as char, command.ends_with('1'));
            let is_output = OUTPUTS.iter().any(|(_, output)| *output == pin);
            let is_asked = self.asked.contains(&pin);
            assert!(
                !is_output || !value || is_asked,
                "{command} without being asked"
            );
            self.left.push(command.clone());
            self.radio.push_back(command);
        }
    }

    fn connect(&mut self) {
        self.connected = true;
        self.hung_up_at = None;
        self.left.clear();
        self.tell(|s, now| s.connected(now));
    }

    /// The connection ends, whoever ended it. What hasn't reached the toy never will.
    fn end(&mut self) {
        self.connected = false;
        self.radio.clear();
        self.answers.clear();
        self.asked.clear();
        self.wanted.clear();
        self.update = self.session.disconnected(self.now);
        assert!(
            !self.is_on() || self.update.lost,
            "on, and it doesn't say so"
        );
        assert!(!self.update.outputs.any_on() && !self.update.is_playing);
    }

    fn wait(&mut self, time: u64) {
        let end = self.now + time;
        while self.now < end {
            self.now += STEP;
            if self.connected && self.now >= self.stuck_until {
                self.carry();
            }
            if self.update.wake_at.is_some_and(|at| at <= self.now) {
                self.tell(Session::tick);
                assert!(
                    self.update.wake_at.is_none_or(|at| at > self.now),
                    "no rest"
                );
            }
        }
    }

    fn carry(&mut self) {
        if self.now.is_multiple_of(self.every) {
            for _ in 0..self.at_once.min(self.radio.len()) {
                let command = self.radio.pop_front().unwrap();
                if self.below(100) < self.lost_commands {
                    continue;
                }
                let pin = command.as_bytes()[0] as char;
                if command.ends_with('1') {
                    self.toy.insert(pin);
                } else {
                    self.toy.remove(&pin);
                }
                if self.below(100) >= self.lost_answers {
                    self.answers.push_back((self.now + self.delay, command));
                }
            }
        }
        while self.connected
            && self.now >= self.mute_until
            && self.answers.front().is_some_and(|(at, _)| *at <= self.now)
        {
            let (_, command) = self.answers.pop_front().unwrap();
            let (pin, value) = command.split_at(1);
            let answer = format!("OK+PIO{pin}:{value}");
            self.tell(|s, now| s.received(answer.as_bytes(), now));
        }
        self.fill_radio();
    }

    fn set(&mut self, output: Output, on: bool) {
        let pin = OUTPUTS.iter().find(|(o, _)| *o == output).unwrap().1;
        if self.update.is_playing {
            self.wanted.clear();
        }
        if on && self.connected {
            self.asked.insert(pin);
            self.wanted.insert(pin);
        } else {
            self.wanted.remove(&pin);
        }
        self.tell(|s, now| s.set_output(output, on, now));
    }

    fn set_level(&mut self, pair: Pair, level: Level) {
        if self.update.is_playing {
            self.wanted.clear();
        }
        self.tell(|s, now| s.set_level(pair, level, now));
    }

    fn stop(&mut self) {
        self.asked.clear();
        self.wanted.clear();
        self.tell(Session::stop);
    }

    /// The phone is locked, or the app goes to the background.
    fn lock(&mut self) {
        self.asked.clear();
        self.wanted.clear();
        self.tell(Session::leave);
    }

    fn play(&mut self) {
        if !self.connected {
            return;
        }
        // An On from before can still be waiting to leave.
        self.asked.extend(['4', '2']);
        self.wanted.clear();
        let blocks = [
            Block::Repeat { times: None },
            Block::On { output: Output::D2 },
            Block::On { output: Output::A },
            Block::Off { output: None },
            Block::End,
        ];
        let steps = (1..).zip(blocks).map(|(id, block)| Step { id, block });
        let program = Program {
            name: String::new(),
            steps: steps.collect(),
        };
        self.tell(|s, now| s.play(&program, now, 1).unwrap_or_else(|_| s.tick(now)));
    }
}

#[test]
fn stop_turns_everything_off_however_little_room_the_radio_has() {
    for room in 1..=8 {
        let mut world = World::ready(0);
        world.play();
        world.wait(1_000);
        world.set(Output::D3, true);
        (world.room, world.at_once) = (room, 1);
        world.stop();
        world.wait(1_000);
        assert!(!world.is_on() && !world.update.lamps.any_on() && !world.update.lost);
        world.wait(10_000);
        assert!(!world.is_on() && world.update.wake_at.is_none());
    }
}

#[test]
fn stop_again_and_again_gets_further_each_time() {
    let mut world = World::ready(0);
    world.set(Output::A, true);
    world.wait(200);
    // The radio takes two, and then nothing for a while.
    for _ in 0..4 {
        world.room = 2;
        world.stop();
        world.room = 0;
        world.wait(100);
    }
    assert!(!world.is_on());
}

#[test]
fn every_off_gets_its_turn_with_a_radio_that_hardly_moves() {
    for (output, _) in OUTPUTS {
        for every in [500, 1_000] {
            let mut world = World::ready(0);
            world.set(output, true);
            world.wait(200);
            // One command at a time, and no answers.
            (world.room, world.at_once, world.every) = (1, 1, every);
            world.mute_until = u64::MAX;
            world.stop();
            world.wait(10_000);
            assert!(world.hung_up_at.is_some() && !world.is_on());
        }
    }
}

#[test]
fn stop_in_a_hurry_does_not_end_a_healthy_connection() {
    for seed in 0..200 {
        let mut world = World::ready(seed);
        (world.room, world.at_once, world.every) = (world.one_of(&[1, 2, 4, 8]), 1, 30);
        world.set(Output::A, true);
        world.wait(200);
        for _ in 0..20 {
            world.stop();
            let pause = 60 + world.below(350);
            world.wait(pause);
        }
        assert!(world.hung_up_at.is_none() && !world.is_on());
        world.lock();
        world.wait(2_500);
        assert!(world.hung_up_at.is_some() && !world.update.lost);
    }
}

#[test]
fn locking_the_phone_turns_everything_off_before_letting_go() {
    let mut world = World::ready(0);
    world.play();
    world.wait(450);
    assert!(world.is_on());
    world.lock();
    world.wait(300);
    assert!(world.hung_up_at.is_some() && !world.is_on() && !world.update.lost);

    // A toy that says nothing gets four tries. Then the app lets go, and says that it may be on.
    let mut world = World::ready(0);
    world.set(Output::A, true);
    world.wait(200);
    (world.stuck_until, world.left) = (u64::MAX, vec![]);
    let start = world.now;
    world.lock();
    world.wait(6_000);
    assert_eq!(world.left.iter().filter(|c| *c == "20").count(), 4);
    assert!(world.hung_up_at.unwrap() - start <= 4_010);
    assert!(world.is_on() && world.update.lost && world.update.may_be_on);
}

#[test]
fn a_lost_toy_is_turned_off_as_soon_as_it_is_found() {
    let mut world = World::ready(0);
    world.play();
    world.wait(450);
    assert!(world.is_on());
    world.end();
    world.wait(5_000);
    // Neither the program nor a switch goes on without it.
    world.set(Output::D1, true);
    assert!(world.update.lost && !world.update.outputs.any_on());
    world.connect();
    assert!(world.update.lost);
    world.wait(300);
    assert!(!world.is_on() && !world.update.lost && !world.update.is_playing);
}

/// One child, half a minute, and a connection that has it all: little room, silence, slow answers, and things that get
/// lost. `World` checks the promises at every step.
fn play_around(seed: u64) {
    let mut world = World::new(seed);
    let is_healthy = seed.is_multiple_of(4);
    if !is_healthy {
        world.room = world.one_of(&[1, 2, 3, 5, 8, 30]);
        world.at_once = world.one_of(&[1, 2, 4]);
        world.every = world.one_of(&[10, 15, 30, 50]);
        world.delay = world.one_of(&[5, 20, 80, 1_050, 1_500, 2_600]);
        if seed.is_multiple_of(3) {
            (world.lost_commands, world.lost_answers) = (4, 6);
        }
    }
    let mut low = [false; 2];
    world.connect();
    while world.now < 30_000 {
        match world.below(20) {
            0..=5 => {
                let output = world.one_of(&OUTPUTS).0;
                world.set(output, true);
            }
            6..=7 => {
                let output = world.one_of(&OUTPUTS).0;
                world.set(output, false);
            }
            8 => {
                let (pair, at) = world.one_of(&[(Pair::D1D2, 0), (Pair::D3D4, 1)]);
                let to_low = world.below(2) == 0;
                let level = if to_low { Level::Low } else { Level::High };
                world.set_level(pair, level);
                // It says no while it lets go of the toy.
                let outputs = world.update.outputs;
                let levels = [outputs.level_d1d2, outputs.level_d3d4];
                if world.connected {
                    low[at] = levels[at] == Level::Low;
                }
            }
            9..=11 => {
                for _ in 0..world.one_of(&[1, 1, 2, 5]) {
                    world.stop();
                    let pause = world.one_of(&[5, 50, 200]);
                    world.wait(pause);
                }
            }
            12..=13 => world.play(),
            14 => {
                world.lock();
                let away = world.one_of(&[5, 50, 300, 1_500, 7_000]);
                world.wait(away);
            }
            15 if !is_healthy => {
                if world.below(2) == 0 {
                    // The levels aren't remembered then.
                    world.restart();
                    low = [false; 2];
                } else {
                    world.end();
                }
                world.wait(500);
            }
            16..=17 if !is_healthy => {
                world.stuck_until = world.now + world.one_of(&[200, 950, 1_050, 2_300, 5_000]);
            }
            18 if !is_healthy => {
                world.mute_until = world.now + world.one_of(&[200, 950, 1_050, 2_300]);
            }
            _ => {}
        }
        let pause = world.one_of(&[5, 5, 15, 60, 300, 1_100]);
        world.wait(pause);
        if !world.connected {
            world.connect();
        }
        assert!(!is_healthy || !world.update.lost, "a false alarm");
        let levels = [
            world.update.outputs.level_d1d2,
            world.update.outputs.level_d3d4,
        ];
        assert_eq!(levels.map(|level| level == Level::Low), low);
    }
    // Everything works again from here.
    world.stop();
    (world.room, world.at_once, world.every, world.delay) = (30, 4, 15, 20);
    (world.lost_commands, world.lost_answers) = (0, 0);
    (world.stuck_until, world.mute_until) = (0, 0);
    world.wait(6_000);
    if !world.connected {
        world.connect();
        world.wait(500);
    }
    assert!(!world.is_on() && !world.update.lost && world.update.wake_at.is_none());
    world.set(Output::A, true);
    world.wait(300);
    assert!(world.toy.contains(&'2'));
    assert_eq!(world.update.lamps, world.update.outputs);
    assert_eq!(['6', 'B'].map(|pin| !world.toy.contains(&pin)), low);
    world.lock();
    // If an older answer is still missing, Stop is sent once more to be sure.
    world.wait(2_500);
    assert!(world.hung_up_at.is_some() && !world.is_on() && !world.update.lost);
}

/// `SESSIONS=100000 cargo test --release sessions` tries more of them.
#[test]
fn random_sessions_keep_every_promise() {
    let sessions = std::env::var("SESSIONS").map_or(300, |n| n.parse().unwrap());
    for seed in 0..sessions {
        let result = std::panic::catch_unwind(|| play_around(seed));
        assert!(result.is_ok(), "session {seed}");
    }
}
