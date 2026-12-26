import CircuitsCore
import Foundation
import Observation

enum LinkEvent {
    case connected
    case disconnected
    /// One command arrived, or failed to. There is one of these for every `send`, in order.
    case written(Bool)
}

/// Why a link can't even look for a controller. Only a person can change these.
enum LinkObstacle {
    case bluetoothOff, notAllowed, noBluetooth
}

/// The way to a controller. It carries commands and knows nothing about what they mean.
@MainActor
protocol Link: AnyObject {
    /// What the controller says it's doing, not what the app meant.
    var lamps: Outputs { get }
    var obstacle: LinkObstacle? { get }
    var onEvent: (LinkEvent) -> Void { get set }
    /// `again`: only to the one it was connected to last, if there was one.
    func connect(again: Bool)
    /// Everything sent before this still goes out first, because the last command is the one that turns it all off.
    func disconnect()
    func send(_ commands: [Data])
    /// Forgets the commands that haven't left yet, and says how many. There is no `written` for those.
    func dropUnsent() -> Int
}

/// A controller that only exists on the screen.
@MainActor
@Observable
final class PretendLink: Link {
    private(set) var lamps = Outputs.off
    let obstacle: LinkObstacle? = nil

    @ObservationIgnored var onEvent: (LinkEvent) -> Void = { _ in }
    @ObservationIgnored private var work: Task<Void, Never>?
    @ObservationIgnored private var unsent: [Data] = []

    func connect(again: Bool) {
        then(after: .milliseconds(900)) { $0.onEvent(.connected) }
    }

    func disconnect() {
        then(after: .zero) {
            $0.lamps = .off
            $0.onEvent(.disconnected)
        }
    }

    func send(_ commands: [Data]) {
        unsent += commands
        for _ in commands {
            then(after: .milliseconds(25)) {
                guard !$0.unsent.isEmpty else { return }
                guard let outputs = decodePretend(command: $0.unsent.removeFirst()) else {
                    return $0.onEvent(.written(false))
                }
                $0.lamps = outputs
                $0.onEvent(.written(true))
            }
        }
    }

    func dropUnsent() -> Int {
        defer { unsent = [] }
        return unsent.count
    }

    /// One thing after the other, as over the air.
    private func then(after delay: Duration, _ act: @escaping @MainActor (PretendLink) -> Void) {
        work = Task { [weak self, work] in
            await work?.value
            try? await Task.sleep(for: delay)
            if let self { act(self) }
        }
    }
}

extension Outputs {
    static let off = Outputs(d1: false, d2: false, d3: false, d4: false, a: false, levelD1d2: .high, levelD3d4: .high)

    subscript(output: Output) -> Bool {
        switch output {
        case .d1: d1
        case .d2: d2
        case .d3: d3
        case .d4: d4
        case .a: a
        }
    }

    subscript(pair: Pair) -> Level {
        switch pair {
        case .d1d2: levelD1d2
        case .d3d4: levelD3d4
        }
    }
}
