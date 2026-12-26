# Circuits

An iPhone and iPad app for children to switch lights and motors on and off, and to program them with blocks.

It is being written to work with the Bluetooth controller in the Snap Circuits® coding kits. That controller's commands
aren't published, so they were recorded from a real one: [what is known](docs/protocol.md). **The app itself hasn't been
tried on a real controller yet.** It also has a pretend one on the screen.

- Five switches, a low/high level for the outputs that have one, and a Stop button that turns everything off.
- Programs made of blocks: on, off, level, wait, repeat and random.
- No accounts, no ads, no tracking. The app talks to the controller and to nothing else. Backups of your device may
  include the programs.

**Two things to know about Stop.** In some circuits off is not silent: in project 17 of the kit, a sound plays until
D3 is on. And while the connection is lost, the app can't turn anything off. Use the green slide switch in the circuit.

Snap Circuits® is a trademark of Elenco Electronics. Circuits is an independent project. It is not made, endorsed or
supported by Elenco, and contains none of Elenco's code, artwork, sounds or text.

## Build it

You need a Mac with Xcode 26 or later, [rustup](https://rustup.rs) and [XcodeGen](https://github.com/yonaskolb/XcodeGen).

```sh
make app     # builds the Rust core and the app, for the simulator
make check   # format, lint and tests of the Rust core
```

To open it in Xcode: `make project`, then `open ios/Circuits.xcodeproj`. Xcode doesn't build the Rust core, so run
`make project` again after changing it, and after `make app`, which builds the core for the simulator only.

To run it on your own iPhone or iPad, copy `ios/Config/Local.xcconfig.example` to `ios/Config/Local.xcconfig` and fill
in your team and a bundle ID of your own. Then see `scripts/device.sh`, or `scripts/other-mac.sh` if the device is
plugged into another Mac.

## License

Source available under the [Business Source License 1.1](LICENSE). You may use, change and share it, and install it for
your own household, family, school or organization. You may not offer it to others as a hosted or managed service.
You may not publish it, a changed version or a substantial part of it in an app store, free or paid.
Each version becomes available under the Apache License 2.0 four years after it is published.
