import BlinkCore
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
            .padding(.vertical, 12)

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

    private var bottomBar: some View {
        HStack(spacing: 12) {
            ToyPanel()
            Spacer(minLength: 0)
            if screen == .blocks {
                Button {
                    controller.play(library.program)
                } label: {
                    Label("Play", systemImage: "play.fill")
                }
                .buttonStyle(Chunky(fill: .ink, text: .plate))
                .disabled(controller.status != .connected || library.program.steps.isEmpty)
            }
            Button {
                controller.stop()
            } label: {
                Label("Stop", systemImage: "octagon.fill")
            }
            .buttonStyle(Chunky(fill: .stop))
            .keyboardShortcut(.escape, modifiers: [])
            .accessibilityHint("Turns everything off")
        }
        .labelStyle(.titleAndIcon)
        .lineLimit(1)
        .padding(12)
        .background { Color.plate.ignoresSafeArea() }
    }
}

/// The controller, as it is right now. Tap it to connect or disconnect.
struct ToyPanel: View {
    @Environment(Controller.self) private var controller
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Button {
            controller.status == .disconnected ? controller.connect() : controller.disconnect()
        } label: {
            HStack(spacing: 14) {
                statusLight
                if width == .regular {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Pretend controller").font(.rounded(.headline))
                        Text(status).font(.rounded(.subheadline, .medium)).foregroundStyle(Color.quiet)
                    }
                    .fixedSize()
                }
                HStack(spacing: width == .regular ? 10 : 5) {
                    ForEach(Output.all, id: \.self) { output in
                        let lamps = controller.link.lamps
                        VStack(spacing: 4) {
                            Lamp(
                                color: output.color, on: lamps[output], level: lamps.level(of: output),
                                size: width == .regular ? 24 : 16)
                            if width == .regular {
                                Text(output.name).font(.rounded(.caption2)).foregroundStyle(Color.quiet)
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 64)
            .background(Color.base, in: .rect(cornerRadius: 20))
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Pretend controller")
        .accessibilityValue(status)
        .accessibilityHint(controller.status == .disconnected ? "Connects" : "Disconnects")
        .accessibilityAddTraits(.isButton)
    }

    private var status: String {
        switch controller.status {
        case .disconnected: "Tap to connect"
        case .connecting: "Connecting…"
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
