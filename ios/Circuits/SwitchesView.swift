import CircuitsCore
import SwiftUI

/// The controller as it lies on the board: every output is where its snap is. Drawn by us, without anyone's logo.
struct SwitchesView: View {
    @Environment(Controller.self) private var controller

    var body: some View {
        VStack(spacing: 12) {
            board
            HStack(spacing: 12) {
                level(.d1d2)
                level(.d3d4)
            }
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 12)
        .frame(maxWidth: 560, maxHeight: 640)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .disabled(controller.status != .connected)
        .opacity(controller.status == .connected ? 1 : 0.5)
        .animation(.easeOut(duration: 0.2), value: controller.status)
    }

    private var board: some View {
        VStack(spacing: 8) {
            HStack {
                PowerSnap(name: "+")
                Spacer()
                PowerSnap(name: "GND").environment(\.layoutDirection, .rightToLeft)
            }
            HStack(spacing: 8) {
                OutputSnap(output: .d1)
                Lamp(color: .link, on: controller.status == .connected, size: 26)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color.onBlock.opacity(0.25), in: .rect(cornerRadius: 18))
                    .accessibilityHidden(true)
                OutputSnap(output: .d3)
            }
            HStack(spacing: 8) {
                OutputSnap(output: .d2)
                OutputSnap(output: .a)
                OutputSnap(output: .d4)
            }
        }
        .padding(14)
        .background(Color.board, in: .rect(cornerRadius: 28))
        .overlay { RoundedRectangle(cornerRadius: 28).strokeBorder(Color.onBlock.opacity(0.35), lineWidth: 2) }
    }

    /// Each pair of outputs shares one level. A has none.
    private func level(_ pair: Pair) -> some View {
        VStack(spacing: 6) {
            Text(pair.name).font(.rounded(.subheadline)).foregroundStyle(Color.quiet)
            LevelSwitch(level: controller.outputs[pair], name: pair.name) { controller.set(pair, to: $0) }
        }
        .padding(10)
        .background(Color.plate, in: .rect(cornerRadius: 24))
    }
}

/// Where the batteries connect. Only drawn, to tell which way around the controller is.
private struct PowerSnap: View {
    let name: String

    var body: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(Color.plate)
                .overlay { Circle().strokeBorder(Color.onBlock.opacity(0.6), lineWidth: 3) }
                .overlay { Circle().fill(Color.onBlock.opacity(0.6)).padding(9) }
                .frame(width: 28, height: 28)
            Text(name).font(.rounded(.headline, .heavy)).foregroundStyle(Color.onBlock)
        }
        .padding(.horizontal, 8)
        .accessibilityHidden(true)
    }
}

private struct OutputSnap: View {
    let output: Output
    @Environment(Controller.self) private var controller

    var body: some View {
        let on = controller.outputs[output]
        Button {
            controller.set(output, on: !on)
        } label: {
            VStack(spacing: 0) {
                Text(output.name).font(.rounded(.largeTitle, .black))
                Text(on ? "ON" : "OFF").font(.rounded(.headline))
            }
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            .padding(16)
            .foregroundStyle(on ? Color.onBlock : Color.ink)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background { Circle().fill(on ? output.color : Color.plate) }
            .overlay { Circle().strokeBorder(output.color, lineWidth: 8) }
            .overlay { Circle().strokeBorder(Color.onBlock.opacity(0.6), lineWidth: 2) }
            .aspectRatio(1, contentMode: .fit)
            .shadow(color: .white.opacity(on ? 0.9 : 0), radius: 12)
            .contentShape(.circle)
            .frame(maxWidth: .infinity)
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
                .scaleEffect(configuration.isPressed ? 0.94 : 1)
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
        HStack(spacing: 0) {
            place("L", .low)
            place("H", .high)
        }
        .padding(5)
        .background(Color.base, in: .capsule)
        .animation(.snappy(duration: 0.2), value: level)
    }

    private func place(_ letter: String, _ place: Level) -> some View {
        Button {
            set(place)
        } label: {
            Text(letter)
                .font(.rounded(.title3, .heavy))
                .foregroundStyle(level == place ? Color.plate : Color.quiet)
                .frame(maxWidth: .infinity, minHeight: 46)
                .background {
                    if level == place { Capsule().fill(Color.ink).matchedGeometryEffect(id: "knob", in: knob) }
                }
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(name): \(place == .high ? "high" : "low") level")
        .accessibilityAddTraits(level == place ? .isSelected : [])
    }
}
