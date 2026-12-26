import CircuitsCore
import SwiftUI

struct RootView: View {
    enum Screen: String, CaseIterable {
        case switches = "Switches"
        case blocks = "Blocks"
        var icon: String { self == .switches ? "switch.2" : "square.stack.3d.up.fill" }
    }

    @Environment(Controller.self) private var controller
    @Environment(Library.self) private var library
    @SceneStorage("screen") private var screen = Screen.switches

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                ForEach(Screen.allCases, id: \.self) { tab($0) }
            }
            .padding(6)
            .background(Color.plate, in: .capsule)
            .padding(.vertical, 8)

            Group {
                switch screen {
                case .switches: SwitchesView()
                case .blocks: BlocksView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            bottomBar
        }
        .foregroundStyle(Color.ink)
        .background { PegBoard() }
    }

    private var kind: Binding<Controller.Kind> {
        Binding { controller.kind } set: { controller.use($0) }
    }

    private func tab(_ tab: Screen) -> some View {
        Button {
            screen = tab
        } label: {
            Label(tab.rawValue, systemImage: tab.icon)
                .font(.rounded(.headline))
                .foregroundStyle(screen == tab ? Color.plate : Color.ink)
                .padding(.horizontal, 20)
                .frame(minHeight: 44)
                .background(screen == tab ? Color.ink : .clear, in: .capsule)
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(screen == tab ? .isSelected : [])
    }

    /// One row where it fits, and otherwise two. Stop is never squeezed.
    private var bottomBar: some View {
        VStack(spacing: 8) {
            if controller.isLost { lost }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    ToyPanel(isWide: true)
                    kindMenu
                    Spacer(minLength: 0)
                    buttons(width: nil)
                }
                VStack(spacing: 8) {
                    HStack(spacing: 8) {
                        ToyPanel(isWide: false)
                        kindMenu
                    }
                    HStack(spacing: 12) { buttons(width: .infinity) }
                }
            }
            .lineLimit(1)
        }
        .labelStyle(.titleAndIcon)
        .padding(12)
        .background { Color.plate.ignoresSafeArea() }
    }

    private var lost: some View {
        HStack(spacing: 12) {
            Label(
                "The toy may still be on. Turn it off with the green switch.",
                systemImage: "exclamationmark.triangle.fill"
            )
            .foregroundStyle(Color.stop)
            .fixedSize(horizontal: false, vertical: true)
            Button("It's off") { controller.isOff() }
                .foregroundStyle(Color.link)
                .frame(minHeight: 44)
        }
        .font(.rounded(.headline))
    }

    private var kindMenu: some View {
        Menu {
            Picker("Controller", selection: kind) {
                Text("Real controller").tag(Controller.Kind.real)
                Text("Pretend controller").tag(Controller.Kind.pretend)
            }
        } label: {
            Image(systemName: "ellipsis").font(.title2.bold()).frame(width: 44, height: 52).contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Choose a controller")
    }

    @ViewBuilder private func buttons(width: CGFloat?) -> some View {
        if screen == .blocks {
            Button {
                controller.play(library.program)
            } label: {
                Label("Play", systemImage: "play.fill").frame(maxWidth: width)
            }
            .buttonStyle(Chunky(fill: .ink, text: .plate))
            .disabled(controller.status != .connected || library.program.steps.isEmpty)
        }
        Button {
            controller.stop()
        } label: {
            Label("Stop", systemImage: "octagon.fill").frame(maxWidth: width)
        }
        .buttonStyle(Chunky(fill: .stop))
        .keyboardShortcut(.escape, modifiers: [])
        .accessibilityHint("Turns everything off")
    }
}

/// The controller, as it is right now. Tap it to connect or disconnect.
struct ToyPanel: View {
    let isWide: Bool
    @Environment(Controller.self) private var controller
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Button {
            controller.status == .disconnected ? controller.connect() : controller.disconnect()
        } label: {
            HStack(spacing: 14) {
                statusLight
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).font(.rounded(.headline))
                    Text(status).font(.rounded(.subheadline, .medium)).foregroundStyle(Color.quiet)
                }
                .minimumScaleFactor(0.7)
                if !isWide { Spacer(minLength: 0) }
                HStack(spacing: isWide ? 10 : 5) {
                    ForEach(Output.all, id: \.self) { output in
                        let lamps = controller.link.lamps
                        VStack(spacing: 4) {
                            Lamp(
                                color: output.color, on: lamps[output], level: lamps.level(of: output),
                                size: isWide ? 24 : 16)
                            if isWide {
                                Text(output.name).font(.rounded(.caption2)).foregroundStyle(Color.quiet)
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 14)
            .frame(minHeight: isWide ? 64 : 52)
            .background(Color.base, in: .rect(cornerRadius: 20))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityValue(controller.status == .connected ? "\(status), \(whatIsOn)" : status)
        .accessibilityHint(controller.status == .disconnected ? "Connects" : "Disconnects")
    }

    private var whatIsOn: String {
        let on = Output.all.filter { controller.link.lamps[$0] }.map(\.name)
        return on.isEmpty ? "everything off" : "\(on.formatted()) on"
    }

    private var name: String { controller.kind == .real ? "My controller" : "Pretend controller" }

    private var status: String {
        switch controller.link.obstacle {
        case .bluetoothOff: return "Turn on Bluetooth"
        case .notAllowed: return "Allow Bluetooth in Settings"
        case .noBluetooth: return "No Bluetooth here"
        case nil: break
        }
        return switch controller.status {
        case .disconnected: "Tap to connect"
        case .connecting: controller.kind == .real ? "Looking for it…" : "Connecting…"
        case .connected: "Connected"
        }
    }

    /// Flashes while it waits and stays on once connected, as on a real one.
    private var statusLight: some View {
        TimelineView(.periodic(from: .now, by: 0.45)) { time in
            let flash = Int(time.date.timeIntervalSinceReferenceDate / 0.45).isMultiple(of: 2)
            let on = controller.status == .connected || controller.status == .connecting && (flash || reduceMotion)
            Lamp(color: .link, on: on, size: 18)
        }
    }
}

extension Outputs {
    func level(of output: Output) -> Level {
        switch output {
        case .d1, .d2: levelD1d2
        case .d3, .d4: levelD3d4
        case .a: .high
        }
    }
}
