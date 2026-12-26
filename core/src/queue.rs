//! Commands on their way to one controller, and the answers that come back.
//!
//! A command counts as done when the controller has answered it, not when it has left.

use std::collections::VecDeque;

use crate::protocol::Protocol;

/// How long nothing may come back before the controller counts as silent, in milliseconds.
const PATIENCE: u64 = 1_000;

pub(crate) struct Queue {
    protocol: Protocol,
    /// Waiting for room in the radio.
    unsent: VecDeque<Vec<u8>>,
    unanswered: Vec<Vec<u8>>,
    /// Weren't answered in time. Their answers may still come.
    late: Vec<Vec<u8>>,
    /// Turn something off, and were dropped before they left. If they are sent again, they go first.
    overdue: Vec<Vec<u8>>,
    give_up_at: Option<u64>,
}

impl Queue {
    pub fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            unsent: VecDeque::new(),
            unanswered: Vec::new(),
            late: Vec::new(),
            overdue: Vec::new(),
            give_up_at: None,
        }
    }

    /// Everything has been answered or given up.
    pub fn is_empty(&self) -> bool {
        self.unsent.is_empty() && self.unanswered.is_empty()
    }

    /// When to call `give_up`, if nothing is answered before.
    pub fn give_up_at(&self) -> Option<u64> {
        self.give_up_at
    }

    pub fn push(&mut self, commands: Vec<Vec<u8>>, now: u64) {
        if commands.is_empty() {
            return;
        }
        // While others wait for an answer, or for room to leave, these don't start their second again.
        self.give_up_at.get_or_insert(now + PATIENCE);
        // With little room, every Stop gets further than the one before it instead of starting over. That takes the order
        // in which they were waiting.
        let mut all = self.overdue.clone();
        all.retain(|command| commands.contains(command));
        for command in commands {
            if !all.contains(&command) {
                all.push(command);
            }
        }
        self.unsent.extend(all);
    }

    /// The next command, for a radio that has room for it now.
    pub fn next(&mut self) -> Option<Vec<u8>> {
        let command = self.unsent.pop_front()?;
        self.unanswered.push(command.clone());
        Some(command)
    }

    /// Forgets the commands that haven't left yet. True if there were any.
    pub fn drop_unsent(&mut self) -> bool {
        let dropped = !self.unsent.is_empty();
        let protocol = self.protocol;
        self.overdue = self.unsent.drain(..).collect();
        self.overdue.retain(|command| protocol.turns_off(command));
        dropped
    }

    /// True if this answers a command that was still waiting.
    pub fn answered(&mut self, answer: &[u8], now: u64) -> bool {
        // Answers come in the order of the commands, so this is for the oldest one that it fits.
        let sent = [self.late.as_slice(), self.unanswered.as_slice()].concat();
        let fits = |command: &Vec<u8>| self.protocol.is_answer(answer, command);
        let Some(oldest) = sent.iter().position(fits) else {
            return false;
        };
        let (before, rest) = sent.split_at(oldest);
        let Some((command, newer)) = rest.split_first() else {
            return false;
        };
        let is_late = before.len() < self.late.len();
        // Anything older for the same output won't be answered any more.
        let late = std::mem::take(&mut self.late).into_iter().enumerate();
        self.late = late
            .filter(|(at, other)| *at > oldest || !same_output(other, command))
            .map(|(_, other)| other)
            .collect();
        // It was switched the other way since, so this says nothing about a newer command that happens to be the same.
        let turned = |other: &Vec<u8>| same_output(other, command) && other != command;
        if is_late && newer.iter().any(turned) {
            return false;
        }
        let Some(at) = self.unanswered.iter().position(|other| other == command) else {
            return false;
        };
        self.unanswered.remove(at);
        // The newer one is done as well then, but its own answer is still to come.
        if is_late {
            self.late.push(command.clone());
        }
        self.give_up_at = (!self.is_empty()).then_some(now + PATIENCE);
        true
    }

    /// Gives up on everything here if it has waited too long. True if it did.
    pub fn give_up(&mut self, now: u64) -> bool {
        if self.give_up_at.is_none_or(|at| now < at) {
            return false;
        }
        self.give_up_at = None;
        self.drop_unsent();
        self.late.append(&mut self.unanswered);
        true
    }
}

/// All but the last character says which output it is.
fn same_output(a: &[u8], b: &[u8]) -> bool {
    let output = |command: &[u8]| command.split_last().map(|(_, output)| output.to_vec());
    output(a) == output(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(text: &str) -> Vec<u8> {
        format!("AT+PIO{text}").into_bytes()
    }

    fn push(queue: &mut Queue, texts: &str, now: u64) {
        queue.push(texts.split(' ').map(command).collect(), now);
    }

    /// Lets so many commands leave, and lists them.
    fn leave(queue: &mut Queue, room: usize) -> String {
        let left: Vec<_> = (0..room)
            .map_while(|_| queue.next())
            .map(|c| String::from_utf8(c).unwrap().replace("AT+PIO", ""))
            .collect();
        left.join(" ")
    }

    /// `21` is answered by `OK+PIO2:1`.
    fn answered(queue: &mut Queue, text: &str) -> bool {
        let (pin, value) = text.split_at(1);
        queue.answered(format!("OK+PIO{pin}:{value}").as_bytes(), 0)
    }

    #[test]
    fn what_turns_off_and_was_dropped_goes_first_the_next_time() {
        let mut queue = Queue::new(Protocol::ScController);
        push(&mut queue, "50 40 60 80 21", 0);
        assert_eq!(leave(&mut queue, 1), "50");
        assert!(queue.drop_unsent() && !queue.is_empty());
        push(&mut queue, "50 40 80 20", 0);
        assert_eq!(leave(&mut queue, 9), "40 80 50 20");
    }

    #[test]
    fn with_room_for_two_at_a_time_every_stop_gets_further() {
        let mut queue = Queue::new(Protocol::ScController);
        let mut left = Vec::new();
        for _ in 0..4 {
            queue.drop_unsent();
            push(&mut queue, "30 A0 50 40 80 70 20", 0);
            left.push(leave(&mut queue, 2));
        }
        assert_eq!(left, ["30 A0", "50 40", "80 70", "20 30"]);
    }

    #[test]
    fn it_waits_for_the_oldest_and_newer_ones_do_not_restart_that() {
        let mut queue = Queue::new(Protocol::ScController);
        push(&mut queue, "50", 0);
        push(&mut queue, "40", 900);
        assert_eq!(queue.give_up_at(), Some(1_000));
        assert!(!queue.give_up(999));
        assert!(queue.give_up(1_000) && queue.is_empty());
        assert!(!queue.give_up(9_000));
    }

    #[test]
    fn a_late_answer_counts_only_if_nothing_else_happened_since() {
        // Off wasn't answered in time, and was sent again.
        let mut queue = Queue::new(Protocol::ScController);
        push(&mut queue, "20", 0);
        leave(&mut queue, 1);
        queue.give_up(1_000);
        push(&mut queue, "20", 1_000);
        leave(&mut queue, 1);
        assert!(answered(&mut queue, "20") && queue.is_empty());
        // The second answer is for nothing that still waits.
        assert!(!answered(&mut queue, "20"));

        // Off, late, then On, then Off again: the first answer isn't for the last Off.
        push(&mut queue, "20", 2_000);
        leave(&mut queue, 1);
        queue.give_up(3_000);
        push(&mut queue, "21 20", 3_000);
        leave(&mut queue, 2);
        assert!(!answered(&mut queue, "20"));
        assert!(answered(&mut queue, "21") && !queue.is_empty());
        assert!(answered(&mut queue, "20") && queue.is_empty());
    }
}
