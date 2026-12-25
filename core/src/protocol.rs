//! Turning outputs into bytes. See docs/protocol.md for what is known about the real controller.

use crate::outputs::{Level, Outputs};

/// Whose commands to speak. The real controller joins this list once its commands have been seen working on
/// a real one, never on a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Protocol {
    /// The controller on the screen. These commands are made up and mean nothing to a real one.
    Pretend,
}

impl Protocol {
    /// The writes that put the controller in this state, whatever state it was in before.
    pub(crate) fn encode(self, outputs: &Outputs) -> Vec<Vec<u8>> {
        match self {
            Self::Pretend => vec![encode_pretend(outputs)],
        }
    }
}

const PRETEND: u8 = b'P';

fn encode_pretend(o: &Outputs) -> Vec<u8> {
    let bits = [
        o.d1,
        o.d2,
        o.d3,
        o.d4,
        o.a,
        o.level_d1d2 == Level::High,
        o.level_d3d4 == Level::High,
    ];
    let packed = bits
        .iter()
        .rev()
        .fold(0, |byte, &bit| byte << 1 | u8::from(bit));
    vec![PRETEND, packed]
}

/// What the pretend controller does with a command. Nothing, if it doesn't know it.
#[uniffi::export]
pub fn decode_pretend(command: &[u8]) -> Option<Outputs> {
    let &[PRETEND, packed @ 0..=0x7f] = command else {
        return None;
    };
    let bit = |n: u8| packed >> n & 1 == 1;
    let level = |n| if bit(n) { Level::High } else { Level::Low };
    Some(Outputs {
        d1: bit(0),
        d2: bit(1),
        d3: bit(2),
        d4: bit(3),
        a: bit(4),
        level_d1d2: level(5),
        level_d3d4: level(6),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_survives_the_trip_to_the_pretend_controller() {
        for packed in 0..=0x7f {
            let outputs = decode_pretend(&[PRETEND, packed]).unwrap();
            assert_eq!(encode_pretend(&outputs), [PRETEND, packed]);
        }
        assert_eq!(encode_pretend(&Outputs::OFF), [PRETEND, 0b110_0000]);
        assert_eq!(
            encode_pretend(&Outputs {
                d2: true,
                level_d3d4: Level::Low,
                ..Outputs::OFF
            }),
            [PRETEND, 0b010_0010]
        );
    }

    #[test]
    fn the_pretend_controller_ignores_what_it_does_not_know() {
        for command in [
            &[][..],
            &[PRETEND],
            &[PRETEND, 0x80],
            &[PRETEND, 0, 0],
            &[0, 0],
        ] {
            assert_eq!(decode_pretend(command), None);
        }
    }
}
