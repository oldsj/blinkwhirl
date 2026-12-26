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
    /// What the controller says it's doing, not what the app meant.
    private(set) var lamps = Outputs.off
    /// The block being played, by id.
    private(set) var playing: UInt32?
    private(set) var isPlaying = false
    private(set) var link: any Link
    /// The connection to the real one ended before it said that everything was off, and it still hasn't.
    private(set) var isLost = UserDefaults.standard.bool(forKey: "mayBeOn")
    /// Something is on, or may be. This is saved, because the app can be closed at any moment.
    @ObservationIgnored private var mayBeOn = UserDefaults.standard.bool(forKey: "mayBeOn") {
        didSet { if mayBeOn != oldValue { UserDefaults.standard.set(mayBeOn, forKey: "mayBeOn") } }
    }

    /// The real one keeps these, so that they still know what was left on while the pretend one is in use.
    @ObservationIgnored private let toy = ToyLink()
    @ObservationIgnored private let real = Session(
        protocol: .scController, mayBeOn: UserDefaults.standard.bool(forKey: "mayBeOn"))
    @ObservationIgnored private let pretend = Session(protocol: .pretend, mayBeOn: false)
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
        link = kind == .real ? toy : PretendLink()
        link.onEvent = { [weak self] event in self?.handle(event) }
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
            link = next == .real ? toy : PretendLink()
            link.onEvent = { [weak self] event in self?.handle(event) }
        }
        next = nil
        if wanted { connect() }
    }

    func connect() {
        wanted = true
        guard status == .disconnected else { return }
        status = .connecting
        // Another one can't say whether the lost one is off.
        link.connect(again: isLost)
    }

    func disconnect() {
        wanted = false
        hangUp()
    }

    private func hangUp() { apply(session.leave(now: now)) }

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
        apply(session.stop(now: now))
        // It can only be turned off once it's found again.
        if isLost, kind == .real { connect() }
    }

    /// Someone has turned the lost one off by hand.
    func isOff() {
        let update = real.switchedOff(now: now)
        (isLost, mayBeOn) = (update.lost, update.mayBeOn)
        if kind == .real, status == .connecting { link.connect(again: false) }
    }

    func set(_ output: Output, on: Bool) { apply(session.setOutput(output: output, on: on, now: now)) }
    func set(_ pair: Pair, to level: Level) { apply(session.setLevel(pair: pair, level: level, now: now)) }

    func play(_ program: Program) {
        guard let update = try? session.play(program: program, now: now, seed: .random(in: 0 ... .max)) else { return }
        apply(update)
    }

    private func handle(_ event: LinkEvent) {
        switch event {
        case .connected:
            status = .connected
            apply(session.connected(now: now))
        case .disconnected:
            status = .disconnected
            apply(session.disconnected(now: now))
            if extraTime != .invalid { endExtraTime() }
            change()
        case .received(let answer):
            apply(session.received(answer: answer, now: now))
        case .hasRoom:
            send()
        }
    }

    private func apply(_ update: Update) {
        outputs = update.outputs
        lamps = update.lamps
        playing = update.playing
        if kind == .real { (isLost, mayBeOn) = (update.lost, update.mayBeOn) }
        if isPlaying != update.isPlaying {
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
        send()
        if update.hangUp { link.disconnect() }
    }

    private func send() {
        while link.hasRoom, let command = session.nextCommand() { link.write(command) }
    }

    private var now: UInt64 { UInt64((ContinuousClock.now - start) / .milliseconds(1)) }
}
