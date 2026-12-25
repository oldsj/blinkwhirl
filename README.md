# Blinkwhirl

An iPad app for children to switch lights and motors on and off, and to program them with blocks.

It is being written to work with the Bluetooth controller in the Snap Circuits® coding kits. **It can't talk to the
real controller yet:** its Bluetooth commands aren't published, and they are still being worked out
([what is known so far](docs/protocol.md)). Until then the app drives a pretend controller on the screen.

- Five switches, a low/high level for the outputs that have one, and a Stop button that turns everything off.
- Programs made of blocks: on, off, level, wait, repeat and random.
- No accounts, no ads, no tracking. Nothing leaves the iPad.

Snap Circuits® is a trademark of Elenco Electronics. Blinkwhirl is an independent project. It is not made, endorsed or
supported by Elenco, and contains none of Elenco's code, artwork, sounds or text.

## Build it

You need a Mac with Xcode 26 or later, [rustup](https://rustup.rs) and [XcodeGen](https://github.com/yonaskolb/XcodeGen).

```sh
make app     # builds the Rust core and the app, for the simulator
make check   # format, lint and tests of the Rust core
```

To open it in Xcode: `make project`, then `open ios/Blinkwhirl.xcodeproj`. To run it on your own iPad, copy
`ios/Config/Local.xcconfig.example` to `ios/Config/Local.xcconfig` and fill in your team.

MIT license.
