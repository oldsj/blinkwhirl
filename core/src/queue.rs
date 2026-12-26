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
    /// Have left, in that order, which is also the order of their answers.
    sent: Vec<Sent>,
    /// Turn something off, and were dropped before they left. If they are sent again, they go first.
    overdue: Vec<Vec<u8>>,
    give_up_at: Option<u64>,
}

struct Sent {
    command: Vec<u8>,
    /// False if that doesn't matter any more: it wasn't answered in time, or an older answer counted for it as well. The
    /// answer may still come.
    is_awaited: bool,
}

impl Queue {
    pub fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            unsent: VecDeque::new(),
            sent: Vec::new(),
            overdue: Vec::new(),
            give_up_at: None,
        }
    }

    /// Everything has been answered or given up.
    pub fn is_empty(&self) -> bool {
        self.unsent.is_empty() && !self.sent.iter().any(|sent| sent.is_awaited)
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
        let mut first = self.overdue.clone();
        first.retain(|command| commands.contains(command));
        let rest = commands
            .into_iter()
            .filter(|command| !first.contains(command));
        let all: Vec<_> = first.iter().cloned().chain(rest).collect();
        self.unsent.extend(all);
    }

    /// The next command, for a radio that has room for it now.
    pub fn next(&mut self) -> Option<Vec<u8>> {
        let command = self.unsent.pop_front()?;
        self.sent.push(Sent {
            command: command.clone(),
            is_awaited: true,
        });
        Some(command)
    }

    /// Forgets the commands that haven't left yet. True if there were any.
    pub fn drop_unsent(&mut self) -> bool {
        if self.unsent.is_empty() {
            // Those that were dropped before are still overdue.
            return false;
        }
        let protocol = self.protocol;
        self.overdue = self.unsent.drain(..).collect();
        self.overdue.retain(|command| protocol.turns_off(command));
        true
    }

    /// True if this answers a command that was still waiting.
    pub fn answered(&mut self, answer: &[u8], now: u64) -> bool {
        // This is for the oldest command that it fits, and no older one will be answered any more.
        let fits = |sent: &Sent| self.protocol.is_answer(answer, &sent.command);
        let Some(oldest) = self.sent.iter().position(fits) else {
            return false;
        };
        let newer = self.sent.split_off(oldest + 1);
        let Some(answered) = self.sent.pop() else {
            return false;
        };
        self.sent.retain(|sent| sent.is_awaited);
        self.sent.extend(newer);
        if !answered.is_awaited {
            let command = &answered.command;
            // If it was switched the other way since, this says nothing about a newer command that happens to be the same.
            // Otherwise that one is done as well, and its own answer is still to come.
            let turned =
                |sent: &Sent| same_output(&sent.command, command) && sent.command != *command;
            if self.sent.iter().any(turned) {
                return false;
            }
            let mut awaited = self.sent.iter_mut().filter(|sent| sent.is_awaited);
            let Some(same) = awaited.find(|sent| sent.command == *command) else {
                return false;
            };
            same.is_awaited = false;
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
        for sent in &mut self.sent {
            sent.is_awaited = false;
        }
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

    #[test]
    fn an_answer_that_never_came_is_not_expected_for_ever() {
        let mut queue = Queue::new(Protocol::ScController);
        push(&mut queue, "20 21", 0);
        leave(&mut queue, 2);
        queue.give_up(1_000);
        push(&mut queue, "30 20", 1_000);
        leave(&mut queue, 2);
        // This one was sent after both, so what follows isn't for them.
        assert!(answered(&mut queue, "30"));
        assert!(answered(&mut queue, "20") && queue.is_empty());
    }
}
