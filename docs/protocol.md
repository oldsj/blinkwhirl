# What is known about the controller

The SC Controller (U33) is the Bluetooth module in the Snap Circuits® coding kits. We know of no description of its
commands. An altered copy of the kit's own app, on GitHub since 2022, holds them, and nothing here comes from it. The
ones below come from recording what the kit's own app sent to one controller on 2026-12-25, and what the controller
answered.

Each fact says where it comes from. Only what is marked **seen on a real one** may be used to send commands.

| Fact | From |
|---|---|
| It appears as "SCC" until someone renames it in Elenco's app | [Manual](https://www.elenco.com/wp-content/uploads/2020/10/Discover-Coding_Manual-2020_LR.pdf), p. 34, 39 |
| Its blue light flashes while it waits, and stays on while connected | Manual, p. 34 |
| Bluetooth Low Energy, probably: 2402 to 2480 MHz at 0.4 mW, FCC ID YVISCU33, granted 2020-06-23 | [FCC filing](https://fccid.io/YVISCU33); "Low Energy" is our reading |
| Outputs D1 to D4 have two levels: L (about 3 V) and H (about 5 V) | Manual, p. 12, 35 |
| D1 and D2 always share a level. So do D3 and D4 | Manual, p. 35 |
| D1 with D2, and D3 with D4, can each drive a motor both ways | Manual, p. 33 |
| A is on or off, about 4 V, and too weak for the motor | Manual, p. 33, 35 |
| It has no inputs | Manual, p. 13 |
| Starting the motor on weak batteries can reset it, which ends the connection | Manual, p. 7 |
| It advertises the service `FFE0` and, on the one we looked at, the name "SCCSCC" | **Seen on a real one**, 2026-12-25 |
| Its only service besides the standard `1800` and `1801` is `FFE0`. That has one characteristic, `FFE1`: read, write, write without response, notify, indicate | **Seen on a real one**, 2026-12-25 |
| It is an HM-10 Bluetooth module, or a close relative | Our reading, see below |
| Commands | **Seen on a real one**, see below |
| Programs are timed by the app, not by the controller: a D1 of 2 seconds was an on, and an off 2.0 seconds later | **Seen on a real one**, 2026-12-25 |
| Some circuits are the wrong way round. In project 17 the space war sound plays until D3 is on | Manual, p. 30 |
| Whether outputs go off by themselves when the connection ends | **Unknown** |

## Commands

Each is a text of 8 bytes, written to `FFE1` without response: `AT+PIO`, a pin, and `1` or `0`. The controller
answers each one with a notification on `FFE1`: `OK+PIO5:1` to `AT+PIO51`. Nothing has to be paired or unlocked.

| | On | Off |
|---|---|---|
| D1 | `AT+PIO31` `AT+PIO51` | `AT+PIO50` |
| D2 | `AT+PIO31` `AT+PIO41` | `AT+PIO40` |
| D3 | `AT+PIOA1` `AT+PIO81` | `AT+PIO80` |
| D4 | `AT+PIOA1` `AT+PIO71` | `AT+PIO70` |
| A | `AT+PIO21` | `AT+PIO20` |

| | |
|---|---|
| Level of D1 and D2 | `AT+PIO61` or `AT+PIO60` |
| Level of D3 and D4 | `AT+PIOB1` or `AT+PIOB0` |
| After connecting | `AT+PIO91`, then all five off |
| When the app closes | `AT+PIO30` `AT+PIOA0`, then all five off |

All of these were **seen on a real one**. What isn't known:

- **Which level is H.** We take `1`, and haven't checked it.
- What pins 3, A and 9 do. Pins 3 and A look like the switch of the chip that drives each pair.

When an answer doesn't come, Circuits sends what follows connecting once more. The kit's app wasn't seen to do that.

## The Bluetooth module inside

What the controller advertises is what the [HM-10 datasheet](https://people.ece.cornell.edu/land/courses/ece4760/PIC32/uart/HM10/DSD%20TECH%20HM-10%20datasheet.pdf)
describes: `FFE0` with `FFE1`, manufacturer data that starts with `HM` followed by the module's address, and service
data under `B000`. The blue light that flashes, then stays on, matches too. If that is right, the datasheet tells us
three things that matter here:

- The commands above switch the module's own pins, and only until it loses power.
- **`FFE1` also takes settings.** In the mode that accepts those commands, the module accepts any other `AT` command
  too, including ones that change its name, speed or mode for good. So a made-up message could break a controller, even
  on the right characteristic.
- One message holds at most 20 bytes.
- Other gadgets use the same module and advertise the same service, so the app also looks at the name. It doesn't find a
  controller that was given a name that doesn't start with `SCC`.

The manufacturer data holds the module's own address, so it never belongs in this repository.

## Rules for finding out

- Look at traffic between your own controller and your own phone. Don't take Elenco's app apart.
- Read anything. Write only bytes that Elenco's app was seen to send, to the characteristic it sent them to.
- Never write to a firmware-update characteristic, or to one whose purpose is unknown.
- Never send a message that isn't in the tables above, unless the kit's own app was seen to send exactly that.
- Recordings hold device identifiers and names. Keep them out of this repository, and write down only the commands.

## To find out first

1. Which level is H: watch the brightness of a light.
2. What the outputs do when the connection is lost: the iPad out of reach, switched off, or its Bluetooth turned off.

## The pretend controller

`Protocol::Pretend` in [`core/src/protocol.rs`](../core/src/protocol.rs) is made up, so that the app could be built
first: two bytes, `P` and one bit for each output and level. It says nothing about the real one.
