import CircuitsCore
import SwiftUI

extension Color {
    init(light: UInt32, dark: UInt32) {
        self.init(uiColor: UIColor { UIColor(rgb: $0.userInterfaceStyle == .dark ? dark : light) })
    }

    init(_ rgb: UInt32) { self.init(uiColor: UIColor(rgb: rgb)) }

    /// The base everything is laid out on, and the plates on top of it.
    static let base = Color(light: 0xD9E4EE, dark: 0x111925)
    static let peg = Color(light: 0xC4D3E1, dark: 0x1E2A3B)
    static let plate = Color(light: 0xFFFFFF, dark: 0x202D40)
    static let ink = Color(light: 0x16233A, dark: 0xEAF1FA)
    static let quiet = Color(light: 0x4F6078, dark: 0xA5B5CA)
    /// Text on a coloured block. The blocks are bright in dark mode too.
    static let onBlock = Color(0x16233A)
    /// Only for Stop. No output is red.
    static let stop = Color(0xD3213A)
    static let link = Color(0x2D7FF9)
    /// The controller's own blue.
    static let board = Color(light: 0x49B0E3, dark: 0x3A93C2)
}

private extension UIColor {
    convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat(rgb >> 16 & 0xFF) / 255, green: CGFloat(rgb >> 8 & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255, alpha: 1)
    }
}

extension Output {
    static let all: [Output] = [.d1, .d2, .d3, .d4, .a]

    var name: String {
        switch self {
        case .d1: "D1"
        case .d2: "D2"
        case .d3: "D3"
        case .d4: "D4"
        case .a: "A"
        }
    }

    /// The same colour for an output everywhere: its switch, its blocks and its lamp.
    var color: Color {
        switch self {
        case .d1: Color(0xFF9A52)
        case .d2: Color(0xFFD23F)
        case .d3: Color(0x52D08C)
        case .d4: Color(0x62B6FF)
        case .a: Color(0xC2A5FF)
        }
    }
}

extension Pair {
    var outputs: [Output] { self == .d1d2 ? [.d1, .d2] : [.d3, .d4] }
    var name: String { outputs.map(\.name).joined(separator: " + ") }
}

extension Container {
    var color: Color { self == .repeat ? Color(0xFF9DC4) : Color(0xA9B8FF) }
}

extension Font {
    static func rounded(_ style: Font.TextStyle, _ weight: Font.Weight = .bold) -> Font {
        .system(style, design: .rounded, weight: weight)
    }
}

/// A sheet with pegs in a grid, like the plastic base the real parts snap onto.
struct PegBoard: View {
    var body: some View {
        Canvas { context, size in
            let step: CGFloat = 44
            for x in stride(from: step / 2, to: size.width, by: step) {
                for y in stride(from: step / 2, to: size.height, by: step) {
                    let peg = CGRect(x: x - 4, y: y - 4, width: 8, height: 8)
                    context.fill(Path(ellipseIn: peg), with: .color(.peg))
                }
            }
        }
        .background(Color.base)
        .ignoresSafeArea()
        .accessibilityHidden(true)
    }
}

struct Lamp: View {
    let color: Color
    let on: Bool
    var level = Level.high
    var size: CGFloat = 22

    var body: some View {
        Circle()
            .fill(on ? color : Color.peg)
            .overlay { Circle().fill(.white.opacity(on ? (level == .high ? 0.65 : 0.15) : 0)).padding(size * 0.22) }
            .overlay { Circle().strokeBorder(on ? Color.onBlock.opacity(0.35) : Color.quiet.opacity(0.6), lineWidth: 2) }
            .frame(width: size, height: size)
            .shadow(color: color.opacity(on ? (level == .high ? 0.95 : 0.4) : 0), radius: size * 0.4)
    }
}

/// A big, chunky button that gives a little when pressed.
struct Chunky: ButtonStyle {
    let fill: Color
    var text = Color.white
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.rounded(.title2, .heavy))
            .foregroundStyle(text)
            .padding(.horizontal, 24)
            .frame(minHeight: 64)
            .background(fill, in: .rect(cornerRadius: 20))
            .opacity(isEnabled ? 1 : 0.4)
            .scaleEffect(configuration.isPressed ? 0.95 : 1)
            .animation(.snappy(duration: 0.15), value: configuration.isPressed)
    }
}
