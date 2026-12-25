//! Plays a program, one block at a time.

use crate::outputs::Outputs;
use crate::program::{Block, Program, ProgramError, Step};

/// The shortest time any block takes, in milliseconds. It lets a child see each block light up, keeps commands
/// slow enough for Bluetooth, and means a program that never waits can't hang the app.
pub(crate) const BEAT: u64 = 100;

pub(crate) struct Runner {
    steps: Vec<Step>,
    ends: Vec<usize>,
    at: usize,
    inside: Vec<Inside>,
    resume_at: u64,
    dice: u64,
    playing: Option<u32>,
    finished: bool,
}

/// A container being played.
enum Inside {
    Repeat {
        id: u32,
        first: usize,
        /// Passes left, counting this one. None is forever.
        left: Option<u16>,
        pass_began: u64,
    },
    /// Leaves for `after` once the picked block, which stops before `until`, is done.
    Random { until: usize, after: usize },
}

impl Runner {
    pub fn new(program: &Program, now: u64, seed: u64) -> Result<Self, ProgramError> {
        Ok(Self {
            ends: program.ends()?,
            steps: program.steps.clone(),
            at: 0,
            inside: Vec::new(),
            resume_at: now,
            dice: seed,
            playing: None,
            finished: false,
        })
    }

    /// The step being played, by id.
    pub fn playing(&self) -> Option<u32> {
        self.playing
    }

    /// When to call `tick` again. None once the program is over.
    pub fn wake_at(&self) -> Option<u64> {
        (!self.finished).then_some(self.resume_at)
    }

    /// Plays up to the next block that takes time, if it's time to.
    pub fn tick(&mut self, now: u64, outputs: &mut Outputs) {
        if self.finished || now < self.resume_at {
            return;
        }
        // Each turn either returns or gets closer to the end of the program or of a pass, and a pass that took
        // no time returns too. So this ends.
        loop {
            while let Some(&Inside::Random { until, after }) = self.inside.last()
                && self.at == until
            {
                self.inside.pop();
                self.at = after;
            }
            let (Some(&step), Some(&end)) = (self.steps.get(self.at), self.ends.get(self.at))
            else {
                self.playing = None;
                self.finished = true;
                return;
            };
            let here = self.at;
            self.at += 1;
            let takes = match step.block {
                Block::On { output } => {
                    outputs.set(output, true);
                    BEAT
                }
                Block::Off {
                    output: Some(output),
                } => {
                    outputs.set(output, false);
                    BEAT
                }
                Block::Off { output: None } => {
                    outputs.all_off();
                    BEAT
                }
                Block::Level { pair, level } => {
                    outputs.set_level(pair, level);
                    BEAT
                }
                Block::Wait { tenths } => u64::from(tenths) * 100,
                Block::Repeat { times } => {
                    self.inside.push(Inside::Repeat {
                        id: step.id,
                        first: self.at,
                        left: times,
                        pass_began: now,
                    });
                    continue;
                }
                Block::Random => {
                    let after = end + 1;
                    match self.pick(here + 1, end) {
                        Some(picked) => {
                            let until = self.ends.get(picked).map_or(after, |last| last + 1);
                            self.inside.push(Inside::Random { until, after });
                            self.at = picked;
                        }
                        None => self.at = after,
                    }
                    continue;
                }
                Block::End => {
                    let Some(Inside::Repeat {
                        id,
                        first,
                        left,
                        pass_began,
                    }) = self.inside.last_mut()
                    else {
                        continue;
                    };
                    let took_no_time = *pass_began == now;
                    let id = *id;
                    *left = left.map(|n| n.saturating_sub(1));
                    if *left == Some(0) {
                        self.inside.pop();
                    } else {
                        self.at = *first;
                        *pass_began = if took_no_time { now + BEAT } else { now };
                    }
                    if took_no_time {
                        return self.pause(id, now, BEAT);
                    }
                    continue;
                }
            };
            return self.pause(step.id, now, takes);
        }
    }

    fn pause(&mut self, id: u32, now: u64, takes: u64) {
        self.playing = Some(id);
        // From now, not from when it was due: after the iPad has been asleep, nothing is played in a rush.
        self.resume_at = now + takes;
    }

    /// Picks one of the blocks that start between `from` and `end`, not counting those inside them.
    fn pick(&mut self, from: usize, end: usize) -> Option<usize> {
        let mut choices = Vec::new();
        let mut at = from;
        while at < end {
            choices.push(at);
            at = self.ends.get(at)? + 1;
        }
        let roll = self.roll() % (choices.len() as u64).max(1);
        choices.get(usize::try_from(roll).ok()?).copied()
    }

    /// SplitMix64.
    fn roll(&mut self) -> u64 {
        self.dice = self.dice.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.dice;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}
