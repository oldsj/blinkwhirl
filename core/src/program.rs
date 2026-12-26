//! The program a child builds: a flat list of blocks, where Repeat and Random hold everything up to their End.
//!
//! Flat, because then each gap between two blocks is exactly one place to drop a block, and nothing here or in
//! the runner needs recursion.

use serde::{Deserialize, Serialize};

use crate::outputs::{Level, Output, Pair};

const MAX_STEPS: usize = 400;
const MAX_DEPTH: usize = 6;
const MAX_TENTHS: u16 = 600;
const MAX_TIMES: u16 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Block {
    On {
        output: Output,
    },
    /// One output, or all of them.
    Off {
        #[serde(deserialize_with = "Option::deserialize")]
        output: Option<Output>,
    },
    Level {
        pair: Pair,
        level: Level,
    },
    /// Tenths of a second.
    Wait {
        tenths: u16,
    },
    /// Plays what it holds this many times, or forever.
    Repeat {
        #[serde(deserialize_with = "Option::deserialize")]
        times: Option<u16>,
    },
    /// Plays one of the blocks it holds.
    Random,
    /// Closes a Repeat or a Random.
    End,
}

/// The blocks that hold other blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Container {
    Repeat,
    Random,
}

impl Block {
    fn container(self) -> Option<Container> {
        match self {
            Self::Repeat { .. } => Some(Container::Repeat),
            Self::Random => Some(Container::Random),
            _ => None,
        }
    }

    fn in_range(self) -> bool {
        match self {
            Self::Wait { tenths } => (1..=MAX_TENTHS).contains(&tenths),
            Self::Repeat { times: Some(times) } => (1..=MAX_TIMES).contains(&times),
            _ => true,
        }
    }
}

/// A block in a program. The id stays with it when it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Record)]
pub struct Step {
    pub id: u32,
    #[serde(flatten)]
    pub block: Block,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Program {
    pub name: String,
    pub steps: Vec<Step>,
}

/// A step as the screen draws it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Row {
    pub step: Step,
    /// What it sits inside, from the outside in. An End is not inside the container it closes.
    pub within: Vec<Container>,
    /// The container an End closes.
    pub closes: Option<Container>,
    /// Where the block ends: its own place in the list, or that of its End.
    pub last: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ProgramError {
    #[error("the program has too many blocks")]
    TooLong,
    #[error("too many blocks inside each other")]
    TooDeep,
    #[error("no such block or place")]
    NotFound,
    #[error("this isn't a program this version can read")]
    Damaged,
}

impl Program {
    /// For each step, where its block ends. An error if the program couldn't be played.
    pub(crate) fn ends(&self) -> Result<Vec<usize>, ProgramError> {
        if self.steps.len() > MAX_STEPS {
            return Err(ProgramError::TooLong);
        }
        let mut ids: Vec<u32> = self.steps.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != self.steps.len() || !self.steps.iter().all(|s| s.block.in_range()) {
            return Err(ProgramError::Damaged);
        }
        let mut ends: Vec<usize> = (0..self.steps.len()).collect();
        let mut open = Vec::new();
        for (at, step) in self.steps.iter().enumerate() {
            if step.block.container().is_some() {
                open.push(at);
                if open.len() > MAX_DEPTH {
                    return Err(ProgramError::TooDeep);
                }
            } else if step.block == Block::End {
                let opener = open.pop().ok_or(ProgramError::Damaged)?;
                *ends.get_mut(opener).ok_or(ProgramError::Damaged)? = at;
            }
        }
        if open.is_empty() {
            Ok(ends)
        } else {
            Err(ProgramError::Damaged)
        }
    }

    fn checked(self) -> Result<Self, ProgramError> {
        self.ends().map(|_| self)
    }

    /// Where the block with this id starts and ends. An End isn't a block of its own.
    fn find(&self, id: u32) -> Result<(usize, usize), ProgramError> {
        let ends = self.ends()?;
        self.steps
            .iter()
            .zip(ends)
            .enumerate()
            .find(|(_, (step, _))| step.id == id && step.block != Block::End)
            .map(|(start, (_, end))| (start, end))
            .ok_or(ProgramError::NotFound)
    }
}

#[uniffi::export]
pub fn rows(program: &Program) -> Result<Vec<Row>, ProgramError> {
    let ends = program.ends()?;
    let mut within = Vec::new();
    let mut rows = Vec::with_capacity(ends.len());
    for (&step, last) in program.steps.iter().zip(ends) {
        let closes = if step.block == Block::End {
            within.pop()
        } else {
            None
        };
        rows.push(Row {
            step,
            within: within.clone(),
            closes,
            last: u32::try_from(last).map_err(|_| ProgramError::TooLong)?,
        });
        within.extend(step.block.container());
    }
    Ok(rows)
}

/// Puts a new block in a gap: 0 is before the first step. A container brings its End.
#[uniffi::export]
pub fn insert(mut program: Program, gap: u32, block: Block) -> Result<Program, ProgramError> {
    let gap = gap as usize;
    if gap > program.steps.len() || block == Block::End {
        return Err(ProgramError::NotFound);
    }
    let id = program.steps.iter().map(|s| s.id).max().unwrap_or(0);
    let id = id.checked_add(2).ok_or(ProgramError::Damaged)?;
    let end = block.container().map(|_| Step {
        id,
        block: Block::End,
    });
    let new = [Step { id: id - 1, block }].into_iter().chain(end);
    program.steps.splice(gap..gap, new);
    program.checked()
}

/// Moves a block, with everything in it, to a gap in the program as it is now.
#[uniffi::export]
pub fn move_to(mut program: Program, id: u32, gap: u32) -> Result<Program, ProgramError> {
    let gap = gap as usize;
    let (start, end) = program.find(id)?;
    if gap > program.steps.len() {
        return Err(ProgramError::NotFound);
    }
    if gap < start {
        program
            .steps
            .get_mut(gap..=end)
            .ok_or(ProgramError::NotFound)?
            .rotate_left(start - gap);
    } else if gap > end + 1 {
        program
            .steps
            .get_mut(start..gap)
            .ok_or(ProgramError::NotFound)?
            .rotate_left(end + 1 - start);
    }
    program.checked()
}

/// Takes a block out, with everything in it.
#[uniffi::export]
pub fn remove(mut program: Program, id: u32) -> Result<Program, ProgramError> {
    let (start, end) = program.find(id)?;
    program.steps.drain(start..=end);
    program.checked()
}

/// Changes a block's settings, such as which output it turns on.
#[uniffi::export]
pub fn change(mut program: Program, id: u32, block: Block) -> Result<Program, ProgramError> {
    let (start, _) = program.find(id)?;
    let step = program.steps.get_mut(start).ok_or(ProgramError::NotFound)?;
    if std::mem::discriminant(&step.block) != std::mem::discriminant(&block) {
        return Err(ProgramError::NotFound);
    }
    step.block = block;
    program.checked()
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    #[serde(flatten)]
    program: Program,
}

const VERSION: u32 = 1;

#[uniffi::export]
pub fn program_to_json(program: Program) -> Result<String, ProgramError> {
    let saved = Saved {
        version: VERSION,
        program: program.checked()?,
    };
    serde_json::to_string_pretty(&saved).map_err(|_| ProgramError::Damaged)
}

#[uniffi::export]
pub fn program_from_json(json: &str) -> Result<Program, ProgramError> {
    let saved: Saved = serde_json::from_str(json).map_err(|_| ProgramError::Damaged)?;
    if saved.version != VERSION {
        return Err(ProgramError::Damaged);
    }
    saved.program.checked()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Block = Block::On { output: Output::D1 };
    const TWICE: Block = Block::Repeat { times: Some(2) };

    fn build(blocks: &[(u32, Block)]) -> Program {
        let empty = Program {
            name: "Test".into(),
            steps: vec![],
        };
        blocks
            .iter()
            .fold(empty, |p, &(gap, block)| insert(p, gap, block).unwrap())
    }

    fn ids(program: &Program) -> Vec<u32> {
        program.steps.iter().map(|s| s.id).collect()
    }

    #[test]
    fn blocks_move_with_what_they_hold_and_never_into_themselves() {
        // 1 on, 2 repeat { 4 random { 6 on } 5 } 3
        let p = build(&[(0, ON), (1, TWICE), (2, Block::Random), (3, ON)]);
        assert_eq!(ids(&p), [1, 2, 4, 6, 5, 3]);
        assert_eq!(ids(&move_to(p.clone(), 2, 0).unwrap()), [2, 4, 6, 5, 3, 1]);
        assert_eq!(ids(&move_to(p.clone(), 1, 3).unwrap()), [2, 4, 1, 6, 5, 3]);
        assert_eq!(ids(&move_to(p.clone(), 4, 6).unwrap()), [1, 2, 3, 4, 6, 5]);
        for gap in 1..=6 {
            assert_eq!(move_to(p.clone(), 2, gap).unwrap(), p, "gap {gap}");
        }
        assert_eq!(ids(&remove(p.clone(), 4).unwrap()), [1, 2, 3]);
        assert_eq!(remove(p.clone(), 3), Err(ProgramError::NotFound));
        assert_eq!(move_to(p, 1, 7), Err(ProgramError::NotFound));
    }

    #[test]
    fn a_saved_program_comes_back_the_same_and_a_damaged_one_is_refused() {
        let p = build(&[
            (0, ON),
            (1, Block::Off { output: None }),
            (2, Block::Repeat { times: None }),
            (3, Block::Wait { tenths: 5 }),
            (4, Block::Random),
            (
                5,
                Block::Level {
                    pair: Pair::D3D4,
                    level: Level::Low,
                },
            ),
        ]);
        let json = program_to_json(p.clone()).unwrap();
        assert_eq!(program_from_json(&json).unwrap(), p);

        let saved = |version: u32, steps: &str| {
            program_from_json(&format!(
                r#"{{"version":{version},"name":"x","steps":[{steps}]}}"#
            ))
        };
        assert!(saved(1, r#"{"id":1,"do":"on","output":"d1"}"#).is_ok());
        for (version, steps) in [
            (2, r#"{"id":1,"do":"on","output":"d1"}"#),
            (1, r#"{"id":1,"do":"on","output":"d6"}"#),
            (1, r#"{"id":1,"do":"end"}"#),
            (1, r#"{"id":1,"do":"random"}"#),
            (1, r#"{"id":1,"do":"wait","tenths":0}"#),
            (1, r#"{"id":1,"do":"repeat","times":0},{"id":2,"do":"end"}"#),
            // Without a number it isn't the same as forever, and an Off without an output isn't Off All.
            (1, r#"{"id":1,"do":"repeat"},{"id":2,"do":"end"}"#),
            (1, r#"{"id":1,"do":"off"}"#),
            (
                1,
                r#"{"id":1,"do":"wait","tenths":1},{"id":1,"do":"wait","tenths":1}"#,
            ),
        ] {
            assert_eq!(saved(version, steps), Err(ProgramError::Damaged), "{steps}");
        }
    }

    #[test]
    fn programs_stay_small_enough_to_play() {
        let mut p = build(&[]);
        for depth in 0..MAX_DEPTH {
            p = insert(p, depth as u32, TWICE).unwrap();
        }
        let too_deep = insert(p, MAX_DEPTH as u32, TWICE);
        assert_eq!(too_deep, Err(ProgramError::TooDeep));
        let full = build(&vec![(0, ON); MAX_STEPS]);
        assert_eq!(insert(full, 0, ON), Err(ProgramError::TooLong));
    }
}
