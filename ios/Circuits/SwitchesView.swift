import CircuitsCore
import SwiftUI

/// Five big switches, grouped the way the controller works: each pair shares one level, and A has none.
struct SwitchesView: View {
    @Environment(Controller.self) private var controller

    var body: some View {
        GeometryReader { space in
            switches(isWide: space.size.width >= 600)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func switches(isWide: Bool) -> some View {
        let layout =
            isWide ? AnyLayout(HStackLayout(alignment: .top, spacing: 16)) : AnyLayout(VStackLayout(spacing: 12))
        return layout {
            HStack(spacing: isWide ? 16 : 12) {
                group(.d1d2)
                group(.d3d4)
            }
            plate {
                OutputSwitch(output: .a, isFlat: !isWide)
                if isWide {
                    Text("On or off only")
                        .font(.rounded(.subheadline, .medium))
                        .foregroundStyle(Color.quiet)
                        .frame(minHeight: 56)
                }
            }
            .frame(maxWidth: isWide ? 170 : .infinity)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 16)
        .frame(maxWidth: 1100, maxHeight: isWide ? 460 : 620)
        .disabled(controller.status != .connected)
        .opacity(controller.status == .connected ? 1 : 0.5)
        .animation(.easeOut(duration: 0.2), value: controller.status)
    }

    private func group(_ pair: Pair) -> some View {
        plate {
            HStack(spacing: 10) {
                ForEach(pair.outputs, id: \.self) { OutputSwitch(output: $0) }
            }
            LevelSwitch(level: controller.outputs[pair], name: pair.name) { controller.set(pair, to: $0) }
        }
    }

    private func plate(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(spacing: 14, content: content)
            .padding(14)
            .background(Color.plate, in: .rect(cornerRadius: 32))
    }
}

private struct OutputSwitch: View {
    let output: Output
    /// As one line, where it's short of height.
    var isFlat = false
    @Environment(Controller.self) private var controller

    var body: some View {
        let on = controller.outputs[output]
        let layout = isFlat ? AnyLayout(HStackLayout(spacing: 16)) : AnyLayout(VStackLayout(spacing: 10))
        Button {
            controller.set(output, on: !on)
        } label: {
            layout {
                Lamp(color: on ? .white : output.color, on: on, level: controller.outputs.level(of: output), size: 44)
                Text(output.name).font(.rounded(.largeTitle, .black))
                Text(on ? "ON" : "OFF").font(.rounded(.headline))
            }
            .foregroundStyle(on ? Color.onBlock : Color.ink)
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            .frame(maxWidth: .infinity, minHeight: 64, maxHeight: isFlat ? 84 : .infinity)
            .background(on ? output.color : Color.base, in: .rect(cornerRadius: 22))
            .overlay { RoundedRectangle(cornerRadius: 22).strokeBorder(output.color, lineWidth: 5) }
            .contentShape(.rect)
        }
        .buttonStyle(Press())
        .sensoryFeedback(.impact, trigger: on)
        .accessibilityLabel(output.name)
        .accessibilityValue(on ? "On" : "Off")
        .accessibilityAddTraits(.isToggle)
    }

    private struct Press: ButtonStyle {
        func makeBody(configuration: Configuration) -> some View {
            configuration.label
                .scaleEffect(configuration.isPressed ? 0.97 : 1)
                .animation(.snappy(duration: 0.12), value: configuration.isPressed)
        }
    }
}

/// A slide switch with two places, because the controller has two levels and nothing in between.
struct LevelSwitch: View {
    let level: Level
    let name: String
    let set: (Level) -> Void
    @Namespace private var knob

    var body: some View {
        Button {
            set(level == .high ? .low : .high)
        } label: {
            HStack(spacing: 0) {
                place("L", .low)
                place("H", .high)
            }
            .padding(5)
            .background(Color.base, in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .animation(.snappy(duration: 0.2), value: level)
        .accessibilityLabel("Level of \(name)")
        .accessibilityValue(level == .high ? "High" : "Low")
    }

    private func place(_ letter: String, _ place: Level) -> some View {
        Text(letter)
            .font(.rounded(.title3, .heavy))
            .foregroundStyle(level == place ? Color.plate : Color.quiet)
            .frame(maxWidth: .infinity, minHeight: 46)
            .background {
                if level == place { Capsule().fill(Color.ink).matchedGeometryEffect(id: "knob", in: knob) }
            }
    }
}
