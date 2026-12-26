# AGENTS.md

An iPhone and iPad app for children to switch and program the outputs of a toy's Bluetooth controller. This
repository is public. [docs/protocol.md](docs/protocol.md) says what is known about the controller and how to find out
more.

## Layout

| | |
|---|---|
| `core/` | Rust: the program (`program.rs`), playing it (`runner.rs`), the connection and Stop (`session.rs`), what is on its way (`queue.rs`), commands (`protocol.rs`). `promises.rs` checks what the app promises against a made-up toy. No clock, threads or Bluetooth |
| `ios/Circuits/` | SwiftUI screens, the clock and the link to the controller. It decides nothing the core could decide |
| `ios/CircuitsCore/` | The Swift side of the core, written by `scripts/build-core.sh`. Never edit it |
| `bindgen/` | The tool that writes it |

`make check` checks the core. `make app` builds everything for the simulator. The Xcode project comes from
`ios/project.yml`.

## Rules

- **Stop always works.** It turns everything off at once, without waiting for commands still on their way, and nothing
  turns anything on after it. Going to the background and losing the connection end the program too.
- **Don't guess commands.** Send a real controller only what was seen working, and mark in `docs/protocol.md` how each
  fact is known. Never write to firmware-update or unknown characteristics.
- **Nothing about people or devices:** no names, ages, photos, places, device identifiers or Bluetooth recordings, in
  code, commits, issues or pull requests.
- **Nothing leaves the device:** no accounts, server, analytics, ads or AI.
- Say only that the app works with Snap Circuits® and isn't affiliated with Elenco. Copy none of its code, art, sounds
  or text.
- A saved program that can't be read is left where it is, never overwritten.
- Test what matters: the commands, the runner, Stop and saved programs. No tests of screens or wording.
