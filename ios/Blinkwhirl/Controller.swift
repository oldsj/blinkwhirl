import BlinkCore
import Foundation
import Observation
import UIKit

/// Joins the session in the Rust core, which decides everything, to the link and the clock.
@MainActor
@Observable
final class Controller {
    enum Status { case disconnected, connecting, connected }

    private(set) var status = Status.disconnected
    private(set) var outputs = Outputs.off
    /// The block being played, by id.
    private(set) var playing: UInt32?
    private(set) var isPlaying = false
    let link = PretendLink()

    @ObservationIgnored private let session = Session(protocol: .pretend)
    @ObservationIgnored private let clock = ContinuousClock()
    @ObservationIgnored private let start = ContinuousClock.now
    @ObservationIgnored private var alarm: Task<Void, Never>?

    init() {
        link.onEvent = { [weak self] event in self?.handle(event) }
    }

    func connect() {
        guard status == .disconnected else { return }
        status = .connecting
        link.connect()
    }

    func disconnect() {
        stop()
        link.disconnect()
    }

    func stop() { apply(session.stop()) }
    func set(_ output: Output, on: Bool) { apply(session.setOutput(output: output, on: on)) }
    func set(_ pair: Pair, to level: Level) { apply(session.setLevel(pair: pair, level: level)) }

    func play(_ program: Program) {
        guard let update = try? session.play(program: program, now: now, seed: .random(in: 0 ... .max)) else { return }
        apply(update)
    }

    private func handle(_ event: LinkEvent) {
        switch event {
        case .connected:
            status = .connected
            apply(session.connected())
        case .disconnected:
            status = .disconnected
            apply(session.disconnected())
        case .written(let ok):
            apply(session.written(ok: ok))
        }
    }

    private func apply(_ update: Update) {
        outputs = update.outputs
        playing = update.playing
        if isPlaying != (update.wakeAt != nil) {
            isPlaying.toggle()
            UIApplication.shared.isIdleTimerDisabled = isPlaying
        }
        alarm?.cancel()
        alarm = update.wakeAt.map { wake in
            Task { [weak self, clock, start] in
                try? await clock.sleep(until: start + .milliseconds(wake), tolerance: .milliseconds(5))
                guard !Task.isCancelled, let self else { return }
                self.apply(self.session.tick(now: self.now))
            }
        }
        for command in update.send { link.send(command) }
        if update.broken { link.disconnect() }
    }

    private var now: UInt64 { UInt64((ContinuousClock.now - start) / .milliseconds(1)) }
}
