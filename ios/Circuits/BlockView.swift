import CircuitsCore
import SwiftUI

/// One row of a program: the arms of what it sits inside, then the block.
struct BlockRow: View {
    static let arm: CGFloat = 16
    static let inset: CGFloat = 26

    let row: Row
    var isPlaying = false
    /// The Random or Repeat above it holds nothing yet.
    var isEmptyInside = false
    /// Nil where blocks can't be changed: in the palette and under a finger.
    var change: ((Block) -> Void)?

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            ForEach(Array(row.within.enumerated()), id: \.offset) { _, container in arm(container) }
            if let closes = row.closes {
                foot(of: closes)
            } else {
                BlockView(block: row.step.block, isPlaying: isPlaying, change: change)
                    .padding(.top, 3)
                    .padding(.bottom, row.step.block.isContainer ? 0 : 3)
            }
        }
        .fixedSize()
    }

    private func arm(_ container: Container) -> some View {
        container.color
            .frame(width: Self.arm)
            .frame(maxHeight: .infinity)
            .padding(.trailing, Self.inset - Self.arm)
    }

    private func foot(of container: Container) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if isEmptyInside {
                HStack(spacing: 0) {
                    arm(container)
                    Text("Drag blocks in here")
                        .font(.rounded(.subheadline, .medium))
                        .foregroundStyle(Color.quiet)
                        .padding(.horizontal, 14)
                        .frame(height: 44)
                        .background {
                            RoundedRectangle(cornerRadius: 12)
                                .strokeBorder(Color.quiet, style: StrokeStyle(lineWidth: 2, dash: [6, 5]))
                        }
                        .padding(.vertical, 5)
                }
                .fixedSize()
            }
            UnevenRoundedRectangle(
                topLeadingRadius: 0, bottomLeadingRadius: 14, bottomTrailingRadius: 12, topTrailingRadius: 12
            )
            .fill(container.color)
            .frame(width: 150, height: 24)
            .padding(.bottom, 3)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(container == .repeat ? "End of Repeat" : "End of Pick one")
    }
}

extension EnvironmentValues {
    /// Blocks take less room, for a narrow screen.
    @Entry var isTight = false
}

struct BlockView: View {
    let block: Block
    @Environment(\.isTight) private var isTight
    var isPlaying = false
    /// Only what kind of block it is, without its choices.
    var isBrief = false
    var change: ((Block) -> Void)?

    var body: some View {
        HStack(spacing: isTight ? 6 : isBrief ? 8 : 10) { content }
            .font(.rounded(isTight && isBrief ? .headline : .title3))
            .foregroundStyle(isOutline ? Color.ink : Color.onBlock)
            .padding(.horizontal, isTight ? 10 : isBrief ? 12 : 14)
            .frame(minHeight: isBrief ? 48 : isTight ? 54 : 60)
            .background(isOutline ? Color.plate : fill, in: shape)
            .overlay { if isOutline { shape.stroke(fill, lineWidth: 4) } }
            .overlay { if isPlaying { shape.stroke(Color.ink, lineWidth: 5) } }
            .scaleEffect(isPlaying ? 1.04 : 1, anchor: .leading)
            .animation(.snappy(duration: 0.1), value: isPlaying)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(isPlaying ? "\(spoken), playing" : spoken)
    }

    private var shape: UnevenRoundedRectangle {
        UnevenRoundedRectangle(
            topLeadingRadius: 16, bottomLeadingRadius: block.isContainer ? 0 : 16, bottomTrailingRadius: 16,
            topTrailingRadius: 16)
    }

    /// Off is drawn as an unlit On.
    private var isOutline: Bool { if case .off = block { true } else { false } }

    private var fill: Color {
        switch block {
        case .on(let output): output.color
        case .off(let output): output?.color ?? .quiet
        case .level, .wait: Color(0xC3CFDD)
        case .repeat, .end: Container.repeat.color
        case .random: Container.random.color
        }
    }

    private var spoken: String {
        switch block {
        case .on(let output): "Turn on \(output.name)"
        case .off(let output): "Turn off \(output?.name ?? "everything")"
        case .level(let pair, let level): "Set \(pair.name) to \(level == .high ? "high" : "low")"
        case .wait(let tenths): "Wait \(Self.seconds(tenths))"
        case .repeat(let times): times.map { "Repeat \($0) times" } ?? "Repeat forever"
        case .random: "Pick one at random"
        case .end: "End"
        }
    }

    @ViewBuilder private var content: some View {
        switch block {
        case .on(let output):
            Lamp(color: .white, on: true)
            Text("On")
            picker(output.name) {
                ForEach(Output.all, id: \.self) { choice in
                    Button(choice.name) { change?(.on(output: choice)) }
                }
            }
        case .off(let output):
            Lamp(color: .white, on: false)
            Text("Off")
            picker(output?.name ?? "All") {
                Button("All") { change?(.off(output: nil)) }
                ForEach(Output.all, id: \.self) { choice in
                    Button(choice.name) { change?(.off(output: choice)) }
                }
            }
        case .level(let pair, let level):
            Image(systemName: "dial.medium")
            Text("Level")
            picker(pair.name) {
                ForEach([Pair.d1d2, .d3d4], id: \.self) { choice in
                    Button(choice.name) { change?(.level(pair: choice, level: level)) }
                }
            }
            key(level == .high ? "H" : "L", spoken: level == .high ? "High" : "Low") {
                change?(.level(pair: pair, level: level == .high ? .low : .high))
            }
        case .wait(let tenths):
            Image(systemName: "hourglass")
            Text("Wait")
            stepper(Self.seconds(tenths), tenths, in: Self.waits) { change?(.wait(tenths: $0)) }
        case .repeat(let times):
            Image(systemName: "repeat")
            Text("Repeat")
            if let times {
                stepper("\(times) ×", times, in: Self.times) { change?(.repeat(times: $0)) }
            } else {
                Text("forever")
            }
            if change != nil {
                key(times == nil ? "123" : "∞", spoken: times == nil ? "A number of times" : "Forever") {
                    change?(.repeat(times: times == nil ? 3 : nil))
                }
            }
        case .random:
            Image(systemName: "dice.fill")
            Text("Pick one")
        case .end:
            EmptyView()
        }
    }

    private static let waits: [UInt16] = [1, 2, 3, 5, 10, 15, 20, 30, 50, 100, 200, 300, 600]
    private static let times: [UInt16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20, 30, 50, 100]

    private static func seconds(_ tenths: UInt16) -> String {
        "\((Double(tenths) / 10).formatted(.number.precision(.fractionLength(0...1)))) s"
    }

    /// The chip that shows a choice. In the palette it's only a picture.
    @ViewBuilder private func picker(_ title: String, @ViewBuilder _ choices: () -> some View) -> some View {
        if change == nil {
            chip(title)
        } else {
            Menu(content: choices) { chip(title) }.menuOrder(.fixed)
        }
    }

    private func key(_ title: String, spoken: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { chip(title) }
            .buttonStyle(.plain)
            .allowsHitTesting(change != nil)
            .accessibilityLabel(spoken)
    }

    @ViewBuilder private func stepper(
        _ title: String, _ value: UInt16, in ladder: [UInt16], _ set: @escaping (UInt16) -> Void
    ) -> some View {
        if change != nil {
            let less = ladder.last { $0 < value }
            let more = ladder.first { $0 > value }
            key("−", spoken: "Less") { less.map(set) }.disabled(less == nil)
            Text(title).monospacedDigit().frame(minWidth: isTight ? 40 : 52)
            key("+", spoken: "More") { more.map(set) }.disabled(more == nil)
        } else {
            chip(title)
        }
    }

    @ViewBuilder private func chip(_ title: String) -> some View {
        if !isBrief { choice(title) }
    }

    private func choice(_ title: String) -> some View {
        Text(title)
            .foregroundStyle(Color.onBlock)
            .padding(.horizontal, isTight ? 8 : 12)
            .frame(minWidth: 44, minHeight: 44)
            .background(.white.opacity(0.6), in: .rect(cornerRadius: 12))
            .background(isOutline ? fill : .clear, in: .rect(cornerRadius: 12))
            .contentShape(.rect)
    }
}

extension Block {
    var isContainer: Bool {
        switch self {
        case .repeat, .random: true
        default: false
        }
    }
}
