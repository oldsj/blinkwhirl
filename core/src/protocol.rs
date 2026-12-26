//! Turning outputs into bytes. See docs/protocol.md for what is known about the real controller.

use crate::outputs::{Level, Output, Outputs};

/// Whose commands to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Protocol {
    /// The SC Controller, U33. It is told only what its own app was seen to tell it, never a guess: the same
    /// channel can also change its settings for good.
    ScController,
    /// The controller on the screen. These commands are made up and mean nothing to a real one.
    Pretend,
}

impl Protocol {
    /// The writes that bring the controller to a state. `told` is the state it was last told to be in, or None
    /// if that isn't known.
    pub(crate) fn encode(self, told: Option<&Outputs>, outputs: &Outputs) -> Vec<Vec<u8>> {
        match self {
            Self::ScController => encode_sc(told, outputs),
            Self::Pretend => vec![encode_pretend(outputs)],
        }
    }

    /// The writes that turn everything off, whatever the controller was doing.
    pub(crate) fn encode_stop(self, outputs: &Outputs) -> Vec<Vec<u8>> {
        match self {
            Self::ScController => [Pin::DriverD1D2, Pin::DriverD3D4]
                .into_iter()
                .chain(OUTPUTS.map(|(_, pin, _)| pin))
                .map(|pin| pin.set(false))
                .collect(),
            Self::Pretend => vec![encode_pretend(outputs)],
        }
    }

    /// Whether this command turns something off. Those can go in any order, and ahead of others. The pretend controller
    /// hears everything in one command, so there the order doesn't matter.
    pub(crate) fn turns_off(self, command: &[u8]) -> bool {
        let levels = [Pin::LevelD1D2 as u8, Pin::LevelD3D4 as u8];
        matches!(command.strip_prefix(ASK), Some(&[pin, b'0']) if !levels.contains(&pin))
    }

    /// Whether this is what the controller says once it has done the command: `OK+PIO5:1` to `AT+PIO51`. The pretend one
    /// repeats the command.
    pub(crate) fn is_answer(self, answer: &[u8], command: &[u8]) -> bool {
        match self {
            Self::ScController => matches!(
                (answer.strip_prefix(ANSWER), command.strip_prefix(ASK)),
                (Some(&[pin, b':', value]), Some(&[asked, wanted])) if pin == asked && value == wanted
            ),
            Self::Pretend => answer == command,
        }
    }

    /// What the controller is doing after this answer, if it was doing `outputs` before.
    pub(crate) fn outputs_after(self, outputs: Outputs, answer: &[u8]) -> Outputs {
        match self {
            Self::ScController => sc_outputs_after(outputs, answer),
            Self::Pretend => decode_pretend(answer).unwrap_or(outputs),
        }
    }
}

/// The pins of the controller's Bluetooth module, by the letter that names them in a command.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Pin {
    A = b'2',
    /// Set before D1 or D2 goes on. Probably wakes the chip that drives them.
    DriverD1D2 = b'3',
    D2 = b'4',
    D1 = b'5',
    LevelD1D2 = b'6',
    D4 = b'7',
    D3 = b'8',
    /// Set once after connecting. What it does isn't known.
    Ready = b'9',
    /// As `DriverD1D2`, for D3 and D4.
    DriverD3D4 = b'A',
    LevelD3D4 = b'B',
}

/// Each output with its pin and the driver it needs, in the order the controller's own app uses.
const OUTPUTS: [(Output, Pin, Option<Pin>); 5] = [
    (Output::D1, Pin::D1, Some(Pin::DriverD1D2)),
    (Output::D2, Pin::D2, Some(Pin::DriverD1D2)),
    (Output::D3, Pin::D3, Some(Pin::DriverD3D4)),
    (Output::D4, Pin::D4, Some(Pin::DriverD3D4)),
    (Output::A, Pin::A, None),
];

const ASK: &[u8] = b"AT+PIO";
const ANSWER: &[u8] = b"OK+PIO";

impl Pin {
    fn set(self, high: bool) -> Vec<u8> {
        [ASK, &[self as u8, b'0' + u8::from(high)]].concat()
    }
}

/// Offs go first, so that a motor never gets both directions at once on its way from one to the other.
fn encode_sc(told: Option<&Outputs>, outputs: &Outputs) -> Vec<Vec<u8>> {
    let mut commands = Vec::new();
    if told.is_none() {
        commands.push(Pin::Ready.set(true));
    }
    let changed = |output| told.is_none_or(|told| told.get(output) != outputs.get(output));
    let (on, off): (Vec<_>, Vec<_>) = OUTPUTS
        .into_iter()
        .filter(|&(output, ..)| changed(output))
        .partition(|&(output, ..)| outputs.get(output));
    commands.extend(off.into_iter().map(|(_, pin, _)| pin.set(false)));
    for (pin, was, level) in [
        (
            Pin::LevelD1D2,
            told.map(|t| t.level_d1d2),
            outputs.level_d1d2,
        ),
        (
            Pin::LevelD3D4,
            told.map(|t| t.level_d3d4),
            outputs.level_d3d4,
        ),
    ] {
        if was != Some(level) {
            commands.push(pin.set(level == Level::High));
        }
    }
    for (_, pin, driver) in on {
        commands.extend(driver.map(|driver| driver.set(true)));
        commands.push(pin.set(true));
    }
    commands
}

fn sc_outputs_after(mut outputs: Outputs, answer: &[u8]) -> Outputs {
    if let Some(&[pin, b':', value]) = answer.strip_prefix(ANSWER) {
        let high = value == b'1';
        let level = if high { Level::High } else { Level::Low };
        if let Some((output, ..)) = OUTPUTS.into_iter().find(|&(_, p, _)| p as u8 == pin) {
            outputs.set(output, high);
        } else if pin == Pin::LevelD1D2 as u8 {
            outputs.level_d1d2 = level;
        } else if pin == Pin::LevelD3D4 as u8 {
            outputs.level_d3d4 = level;
        }
    }
    outputs
}

/// Whether something nearby is an SC Controller. Other gadgets use the same Bluetooth module, and commands
/// must not go to those.
#[uniffi::export]
pub fn is_sc_controller(name: &str, manufacturer_data: &[u8]) -> bool {
    name.starts_with("SCC") && manufacturer_data.starts_with(b"HM")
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
pub(crate) fn decode_pretend(command: &[u8]) -> Option<Outputs> {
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

    fn text(commands: Vec<Vec<u8>>) -> String {
        let commands: Vec<_> = commands
            .into_iter()
            .map(|c| String::from_utf8(c).unwrap())
            .collect();
        commands.join(" ").replace("AT+PIO", "")
    }

    /// Everything below was recorded from the controller's own app, except the two levels after connecting.
    #[test]
    fn the_sc_controller_hears_what_its_own_app_says() {
        let sc = Protocol::ScController;
        let off = Outputs::OFF;
        assert_eq!(sc.encode(None, &off)[0], b"AT+PIO91");
        assert_eq!(text(sc.encode(None, &off)), "91 50 40 80 70 20 61 B1");
        assert_eq!(text(sc.encode_stop(&off)), "30 A0 50 40 80 70 20");
        for (output, on, back) in [
            (Output::D1, "31 51", "50"),
            (Output::D2, "31 41", "40"),
            (Output::D3, "A1 81", "80"),
            (Output::D4, "A1 71", "70"),
            (Output::A, "21", "20"),
        ] {
            let mut lit = off;
            lit.set(output, true);
            assert_eq!(text(sc.encode(Some(&off), &lit)), on);
            assert_eq!(text(sc.encode(Some(&lit), &off)), back);
        }
        let low = Outputs {
            level_d1d2: Level::Low,
            level_d3d4: Level::Low,
            ..off
        };
        assert_eq!(text(sc.encode(Some(&off), &low)), "60 B0");
        assert!(
            !sc.turns_off(b"AT+PIO60") && !sc.turns_off(b"AT+PIO51") && sc.turns_off(b"AT+PIO50")
        );
        assert_eq!(text(sc.encode(Some(&low), &off)), "61 B1");
        assert_eq!(text(sc.encode(Some(&off), &off)), "");
    }

    #[test]
    fn a_motor_that_turns_around_is_switched_off_first() {
        let one = |output| {
            let mut outputs = Outputs::OFF;
            outputs.set(output, true);
            outputs
        };
        let turn = Protocol::ScController.encode(Some(&one(Output::D1)), &one(Output::D2));
        assert_eq!(text(turn), "50 31 41");
    }

    #[test]
    fn from_any_state_the_sc_controller_ends_up_in_the_other() {
        for (from, to) in (0..=0x7f).flat_map(|a| (0..=0x7f).map(move |b| (a, b))) {
            let from = decode_pretend(&[PRETEND, from]).unwrap();
            let to = decode_pretend(&[PRETEND, to]).unwrap();
            let after = |start, commands: Vec<Vec<u8>>| {
                commands.iter().fold(start, |outputs, command| {
                    let &[.., pin, value] = &command[..] else {
                        panic!()
                    };
                    let answer = [ANSWER, &[pin, b':', value]].concat();
                    assert!(Protocol::ScController.is_answer(&answer, command));
                    Protocol::ScController.outputs_after(outputs, &answer)
                })
            };
            let sc = Protocol::ScController;
            assert_eq!(after(from, sc.encode(Some(&from), &to)), to);
            assert_eq!(after(from, sc.encode(None, &to)), to);
            assert!(!after(from, sc.encode_stop(&to)).any_on());
            assert!(sc.encode_stop(&to).iter().all(|c| sc.turns_off(c)));
        }
    }

    #[test]
    fn only_the_right_answer_and_the_right_gadget_count() {
        let sc = Protocol::ScController;
        assert!(!sc.is_answer(b"OK+PIO5:0", b"AT+PIO51"));
        assert!(!sc.is_answer(b"OK+PIO4:1", b"AT+PIO51"));
        assert!(!sc.is_answer(b"", b"AT+PIO51"));
        assert!(is_sc_controller("SCCSCC", b"HM\x01\x02\x03\x04\x05\x06"));
        assert!(!is_sc_controller("HMSoft", b"HM\x01\x02\x03\x04\x05\x06"));
        assert!(!is_sc_controller("SCCSCC", b""));
    }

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
