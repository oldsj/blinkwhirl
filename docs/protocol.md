# What is known about the controller

The SC Controller (U33) is the Bluetooth module in the Snap Circuits® coding kits. Its commands aren't published:
a search of GitHub, the FCC filing, the manual and the web on 2026-12-25 found none.

Each fact below says where it comes from. Only what is marked **seen on a real one** may be used to send commands.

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
| Services, characteristics and commands | **Unknown** |
| Whether outputs go off by themselves when the connection ends | **Unknown** |

## Rules for finding out

- Look at traffic between your own controller and your own phone. Don't take Elenco's app apart.
- Read anything. Write only bytes that Elenco's app was seen to send, to the characteristic it sent them to.
- Never write to a firmware-update characteristic, or to one whose purpose is unknown. The controller's name is stored
  in it, so at least one characteristic changes a setting.
- Recordings hold device identifiers and names. Keep them out of this repository, and write down only the commands.

## To find out first

1. The services and characteristics, and which of them can be written, read or notify.
2. What Elenco's app sends for each switch, on and off, at L and at H, and for its own timed blocks.
3. Whether a command can carry a time. If so, the app could keep sending short ones, and a motor would stop by itself
   if the iPad went away.
4. What the outputs do when the app is closed, and when the iPad goes out of reach.

## The pretend controller

`Protocol::Pretend` in [`core/src/protocol.rs`](../core/src/protocol.rs) is made up, so that the app could be built
first: two bytes, `P` and one bit for each output and level. It says nothing about the real one.
