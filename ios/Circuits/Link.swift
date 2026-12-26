import CircuitsCore
import Foundation
import Observation

enum LinkEvent {
    case connected
    case disconnected
    /// The controller said something.
    case received(Data)
    /// There was no room for another command, and now there is.
    case hasRoom
}

/// Why a link can't even look for a controller. Only a person can change these.
enum LinkObstacle {
    case bluetoothOff, notAllowed, noBluetooth
}

/// The way to a controller. It carries commands and answers, and knows nothing about what they mean.
@MainActor
protocol Link: AnyObject {
    var obstacle: LinkObstacle? { get }
    var onEvent: (LinkEvent) -> Void { get set }
    /// `again`: only to the one it was connected to last, if there was one.
    func connect(again: Bool)
    /// Lets go at once, and `disconnected` follows. The session says when that's all right.
    func disconnect()
    /// Whether a command can leave now.
    var hasRoom: Bool { get }
    func write(_ command: Data)
}

/// A controller that only exists on the screen. It repeats every command once it has done it.
@MainActor
final class PretendLink: Link {
    let obstacle: LinkObstacle? = nil
    let hasRoom = true

    var onEvent: (LinkEvent) -> Void = { _ in }
    private var work: Task<Void, Never>?

    func connect(again: Bool) {
        then(after: .milliseconds(900)) { $0.onEvent(.connected) }
    }

    func disconnect() {
        then(after: .zero) { $0.onEvent(.disconnected) }
    }

    func write(_ command: Data) {
        then(after: .milliseconds(25)) { $0.onEvent(.received(command)) }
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
