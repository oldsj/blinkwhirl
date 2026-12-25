use serde::{Deserialize, Serialize};

/// The controller's five outputs, named as they are printed on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    D1,
    D2,
    D3,
    D4,
    A,
}

/// How strongly an output is driven: about 3 V or about 5 V, says the manual.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Low,
    High,
}

/// The outputs that share a level. A isn't in a pair, because it has no level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum Pair {
    D1D2,
    D3D4,
}

/// What every output should be doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Outputs {
    pub d1: bool,
    pub d2: bool,
    pub d3: bool,
    pub d4: bool,
    pub a: bool,
    pub level_d1d2: Level,
    pub level_d3d4: Level,
}

impl Outputs {
    pub const OFF: Self = Self {
        d1: false,
        d2: false,
        d3: false,
        d4: false,
        a: false,
        level_d1d2: Level::High,
        level_d3d4: Level::High,
    };

    pub fn get(&self, output: Output) -> bool {
        match output {
            Output::D1 => self.d1,
            Output::D2 => self.d2,
            Output::D3 => self.d3,
            Output::D4 => self.d4,
            Output::A => self.a,
        }
    }

    pub fn set(&mut self, output: Output, on: bool) {
        match output {
            Output::D1 => self.d1 = on,
            Output::D2 => self.d2 = on,
            Output::D3 => self.d3 = on,
            Output::D4 => self.d4 = on,
            Output::A => self.a = on,
        }
    }

    pub fn set_level(&mut self, pair: Pair, level: Level) {
        match pair {
            Pair::D1D2 => self.level_d1d2 = level,
            Pair::D3D4 => self.level_d3d4 = level,
        }
    }

    /// Turns every output off and leaves the levels alone.
    pub fn all_off(&mut self) {
        *self = Self {
            level_d1d2: self.level_d1d2,
            level_d3d4: self.level_d3d4,
            ..Self::OFF
        };
    }

    pub fn any_on(&self) -> bool {
        self.d1 || self.d2 || self.d3 || self.d4 || self.a
    }
}
