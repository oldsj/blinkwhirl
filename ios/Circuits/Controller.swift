import CircuitsCore
import Foundation
import Observation
import UIKit

/// Joins the session in the Rust core, which decides everything, to the link and the clock.
@MainActor
@Observable
final class Controller {
    enum Status { case disconnected, connecting, connected }
    enum Kind: String { case real, pretend }

    private(set) var kind: Kind
    private(set) var status = Status.disconnected
    private(set) var outputs = Outputs.off
    /// The block being played, by id.
    private(set) var playing: UInt32?
    private(set) var isPlaying = false
    private(set) var link: any Link
    /// The connection to the real one ended before it said that everything was off.
    var isLost: Bool { mayBeOn && (kind == .pretend || status != .connected) }
    private var mayBeOn = false

    /// The real one keeps its own, so that it still knows what it left on while the pretend one is in use.
    @ObservationIgnored private let real = Session(protocol: .scController)
    @ObservationIgnored private let pretend = Session(protocol: .pretend)
    private var session: Session { kind == .real ? real : pretend }
    /// Someone wants to be connected, so a lost connection is looked for again.
    @ObservationIgnored private var wanted = false
    /// Time from iPadOS to turn everything off after the app has gone to the background.
    @ObservationIgnored private var extraTime = UIBackgroundTaskIdentifier.invalid
    @ObservationIgnored private let clock = ContinuousClock()
    @ObservationIgnored private let start = ContinuousClock.now
    @ObservationIgnored private var alarm: Task<Void, Never>?

    init() {
        #if targetEnvironment(simulator)
            let usual = Kind.pretend
        #else
            let usual = Kind.real
        #endif
        let kind = UserDefaults.standard.string(forKey: "controller").flatMap(Kind.init) ?? usual
        self.kind = kind
        link = Self.link(to: kind)
        link.onEvent = { [weak self] event in self?.handle(event) }
    }

    private static func link(to kind: Kind) -> any Link {
        switch kind {
        case .real: ToyLink()
        case .pretend: PretendLink()
        }
    }

    func use(_ kind: Kind) {
        guard kind != next ?? self.kind else { return }
        UserDefaults.standard.set(kind.rawValue, forKey: "controller")
        next = kind
        wanted = true
        if status == .disconnected { change() } else { hangUp() }
    }

    /// The other kind, while this one is still being turned off.
    @ObservationIgnored private var next: Kind?

    private func change() {
        if let next {
            link.onEvent = { _ in }
            kind = next
            link = Self.link(to: next)
            link.onEvent = { [weak self] event in self?.handle(event) }
        }
        next = nil
        if wanted { connect() }
    }

    func connect() {
        wanted = true
        guard status == .disconnected else { return }
        status = .connecting
        link.connect()
    }

    func disconnect() {
        wanted = false
        hangUp()
    }

    private func hangUp() {
        stop(with: session.leave)
        link.disconnect()
    }

    /// Nobody is watching the toy from here any more: turn it all off and let go of it.
    func leave() {
        wanted = false
        guard status != .disconnected, extraTime == .invalid else { return }
        extraTime = UIApplication.shared.beginBackgroundTask { [weak self] in self?.endExtraTime() }
        disconnect()
    }

    private func endExtraTime() {
        UIApplication.shared.endBackgroundTask(extraTime)
        extraTime = .invalid
    }

    func stop() {
        stop(with: session.stop)
        // It can only be turned off once it's found again.
        if isLost, kind == .real { connect() }
    }

    /// Stop overtakes every command that hasn't left yet.
    private func stop(with stop: () -> Update) {
        let dropped = link.dropUnsent()
        apply(stop())
        for _ in 0..<dropped { apply(session.written(ok: false)) }
    }

    /// Someone has turned the lost one off by hand.
    func isOff() {
        _ = real.switchedOff()
        mayBeOn = false
    }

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
            if extraTime != .invalid { endExtraTime() }
            change()
        case .written(let ok):
            apply(session.written(ok: ok))
        }
    }

    private func apply(_ update: Update) {
        outputs = update.outputs
        playing = update.playing
        if kind == .real { mayBeOn = update.mayBeOn }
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
