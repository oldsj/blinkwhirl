import CircuitsCore
import SwiftUI

/// The palette on one side, the program on the other, and blocks dragged between them.
struct BlocksView: View {
    /// A block under a finger: a new one from the palette, or one that is already in the program.
    private struct Drag {
        /// Tells one drag from the next, because an interrupted one doesn't say that it ended.
        let start: CGPoint
        var moving: UInt32?
        var rows: [Row]
        var finger: CGPoint
        /// From the block's corner to the finger.
        let grip: CGSize
        /// Where it would land. Nil when it isn't over the program.
        var gap: Int?
        var isOverPalette = false
    }

    @Environment(Controller.self) private var controller
    @Environment(Library.self) private var library
    @Environment(\.scenePhase) private var phase
    @State private var drag: Drag?
    @State private var frames: [UInt32: CGRect] = [:]
    @State private var canvas = CGRect.zero
    @State private var paletteFrame = CGRect.zero
    /// The block a tap has just added at the end, which may be out of sight.
    @State private var added: UInt32?

    private nonisolated static var space: NamedCoordinateSpace { .named("blocks") }
    private static let palette: [Block] = [
        .on(output: .d1), .off(output: .d1), .level(pair: .d1d2, level: .low), .wait(tenths: 5),
        .repeat(times: 3), .random,
    ]

    private var rows: [Row] { (try? CircuitsCore.rows(program: library.program)) ?? [] }

    var body: some View {
        GeometryReader { space in
            board(
                isWide: space.size.width >= 600, isBrief: space.size.width < 800 || space.size.height < 470,
                isShort: space.size.height < 370)
        }
    }

    /// Wide has the palette beside the program. Brief shows its blocks without their choices. Short, as on a phone
    /// on its side, has them two by two, because six don't fit above each other.
    private func board(isWide: Bool, isBrief: Bool, isShort: Bool) -> some View {
        let layout =
            isWide ? AnyLayout(HStackLayout(alignment: .top, spacing: 16)) : AnyLayout(VStackLayout(spacing: 10))
        return layout {
            if isWide { palette(isWide: isWide, isBrief: isBrief, isShort: isShort) }
            VStack(spacing: 0) {
                ProgramBar()
                program
            }
            .background(Color.plate.opacity(0.75), in: .rect(cornerRadius: 28))
            if !isWide { palette(isWide: isWide, isBrief: isBrief, isShort: isShort) }
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 12)
        .coordinateSpace(Self.space)
        .overlay(alignment: .topLeading) { floating }
        .onChange(of: phase) { drag = nil }
        .onChange(of: library.openID) { drag = nil }
        .environment(\.isTight, !isWide)
    }

    // MARK: The palette

    private func palette(isWide: Bool, isBrief: Bool, isShort: Bool) -> some View {
        let layout =
            isWide && !isShort
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: isBrief ? 8 : 12))
            : AnyLayout(FlowLayout(spacing: 8, perLine: isWide ? 2 : .max))
        return layout {
            ForEach(Self.palette, id: \.self) { block in
                BlockView(block: block, isBrief: isBrief)
                    .fixedSize()
                    .contentShape(.rect)
                    .onTapGesture { add(block) }
                    .gesture(dragging(nil, [Row(step: Step(id: 0, block: block), within: [], closes: nil, last: 0)]))
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Add a block: \(block.title)")
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { add(block) }
            }
        }
        .padding(isBrief ? 10 : 14)
        .frame(maxWidth: isWide ? nil : .infinity, maxHeight: isWide ? .infinity : nil, alignment: .topLeading)
        .background(Color.plate, in: .rect(cornerRadius: 28))
        .onGeometryChange(for: CGRect.self) { $0.frame(in: Self.space) } action: { paletteFrame = $0 }
        .overlay {
            if drag?.moving != nil {
                RoundedRectangle(cornerRadius: 28)
                    .fill(Color.plate.opacity(0.92))
                    .overlay {
                        Label("Drop here to remove", systemImage: "trash.fill")
                            .font(.rounded(.headline))
                            .multilineTextAlignment(.center)
                            .foregroundStyle(drag?.isOverPalette == true ? Color.stop : Color.quiet)
                            .padding()
                    }
                    .allowsHitTesting(false)
            }
        }
    }

    // MARK: The program

    private var program: some View {
        ScrollViewReader { scroll in
            // Sideways too, for blocks deep inside others on a narrow screen.
            ScrollView([.vertical, .horizontal]) {
                let rows = rows
                let held = drag?.moving.flatMap { id in rows.first { $0.step.id == id } }
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(rows.enumerated()), id: \.element.step.id) { at, row in
                        rowView(row, at: at, in: rows, isHeld: held.map { isInside($0, at, rows) } ?? false)
                    }
                    if rows.isEmpty { emptyHint }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                .frame(minWidth: canvas.width, minHeight: canvas.height, alignment: .topLeading)
            }
            .scrollBounceBehavior(.basedOnSize, axes: [.vertical, .horizontal])
            .onGeometryChange(for: CGRect.self) { $0.frame(in: Self.space) } action: { canvas = $0 }
            .onChange(of: controller.playing) { _, playing in
                if let playing { withAnimation(.easeOut(duration: 0.15)) { scroll.scrollTo(playing) } }
            }
            .onChange(of: added) { _, added in
                guard let added else { return }
                self.added = nil
                Task {
                    // Once it has been laid out.
                    try? await Task.sleep(for: .milliseconds(50))
                    withAnimation { scroll.scrollTo(added, anchor: .bottomLeading) }
                }
            }
        }
    }

    private func rowView(_ row: Row, at: Int, in rows: [Row], isHeld: Bool) -> some View {
        let isFoot = row.closes != nil
        return BlockRow(
            row: row, isPlaying: controller.playing == row.step.id,
            isEmptyInside: isFoot && at > 0 && Int(rows[at - 1].last) == at,
            change: { edit(row, to: $0) }
        )
        .opacity(isHeld ? 0.25 : 1)
        .overlay(alignment: .topLeading) {
            if drag?.gap == at { marker(row, inside: isFoot) }
        }
        .overlay(alignment: .bottomLeading) {
            if at == rows.count - 1, drag?.gap == rows.count { marker(nil, inside: false) }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: Self.space) } action: { frames[row.step.id] = $0 }
        .modifier(Movable(isBlock: !isFoot, drag: dragging(row, held(row, rows))))
        .accessibilityActions { if !isFoot { actions(row, at, rows) } }
        .id(row.step.id)
    }

    private var emptyHint: some View {
        Text("Drag a block here, or tap one.")
            .font(.rounded(.title3))
            .foregroundStyle(drag?.gap == nil ? Color.quiet : Color.link)
            .frame(minWidth: max(0, canvas.width - 28), minHeight: 120)
    }

    /// Shows where a block will land. It sits as far in as the block would.
    private func marker(_ below: Row?, inside: Bool) -> some View {
        let depth = (below?.within.count ?? 0) + (inside ? 1 : 0)
        return Capsule()
            .fill(Color.link)
            .frame(width: 220, height: 8)
            .offset(x: CGFloat(depth) * BlockRow.inset, y: below == nil ? 4 : -4)
            .allowsHitTesting(false)
    }

    @ViewBuilder private func actions(_ row: Row, _ at: Int, _ rows: [Row]) -> some View {
        Button("Move up") { move(row.step.id, to: at - 1) }
        Button("Move down") { move(row.step.id, to: Int(row.last) + 2) }
        Button("Remove") { changeProgram { try remove(program: $0, id: row.step.id) } }
    }

    // MARK: Dragging

    @ViewBuilder private var floating: some View {
        if let drag {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(drag.rows, id: \.step.id) { BlockRow(row: $0) }
            }
            .shadow(color: .black.opacity(0.3), radius: 12, y: 8)
            .rotationEffect(.degrees(-1.5), anchor: .topLeading)
            .offset(x: drag.finger.x - drag.grip.width, y: drag.finger.y - drag.grip.height)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }

    /// A block and everything in it, drawn as if it stood alone.
    private func held(_ row: Row, _ rows: [Row]) -> [Row] {
        guard let start = rows.firstIndex(of: row) else { return [] }
        return rows[start...Int(row.last)].map { inner in
            var inner = inner
            inner.within.removeFirst(row.within.count)
            return inner
        }
    }

    private func isInside(_ held: Row, _ at: Int, _ rows: [Row]) -> Bool {
        guard let start = rows.firstIndex(of: held) else { return false }
        return (start...Int(held.last)).contains(at)
    }

    private func dragging(_ row: Row?, _ held: @autoclosure @escaping () -> [Row]) -> some Gesture {
        DragGesture(minimumDistance: 6, coordinateSpace: Self.space)
            .onChanged { touch in
                if drag?.start != touch.startLocation {
                    var grip = CGSize(width: 40, height: 30)
                    if let row, let frame = frames[row.step.id] {
                        let indent = CGFloat(row.within.count) * BlockRow.inset
                        grip.width = touch.startLocation.x - frame.minX - indent
                        grip.height = touch.startLocation.y - frame.minY
                    }
                    drag = Drag(
                        start: touch.startLocation, moving: row?.step.id, rows: held(), finger: touch.location,
                        grip: grip)
                }
                drag?.finger = touch.location
                drag?.gap = gap(at: touch.location)
                drag?.isOverPalette = paletteFrame.contains(touch.location)
            }
            .onEnded { _ in drop() }
    }

    /// The gap nearest to the middle of the block's top row.
    private func gap(at finger: CGPoint) -> Int? {
        guard let drag, canvas.contains(finger) else { return nil }
        let y = finger.y - drag.grip.height + 30
        let tops = rows.compactMap { frames[$0.step.id] }
        guard let last = tops.last else { return 0 }
        return (tops.map(\.minY) + [last.maxY]).enumerated().min { abs($0.element - y) < abs($1.element - y) }?.offset
    }

    private func drop() {
        guard let drag else { return }
        self.drag = nil
        switch (drag.moving, drag.gap) {
        case (let id?, let gap?): move(id, to: gap)
        case (let id?, nil):
            // Anywhere else, it goes back to where it was.
            if drag.isOverPalette { changeProgram { try remove(program: $0, id: id) } }
        case (nil, let gap?):
            guard let block = drag.rows.first?.step.block else { return }
            changeProgram { try insert(program: $0, gap: UInt32(gap), block: block) }
        case (nil, nil): break
        }
    }

    // MARK: Changing the program

    private func add(_ block: Block) {
        changeProgram { try insert(program: $0, gap: UInt32($0.steps.count), block: block) }
        added = library.program.steps.last?.id
    }

    private func edit(_ row: Row, to block: Block) {
        changeProgram { try change(program: $0, id: row.step.id, block: block) }
    }

    private func move(_ id: UInt32, to gap: Int) {
        guard gap >= 0 else { return }
        changeProgram { try moveTo(program: $0, id: id, gap: UInt32(gap)) }
    }

    /// What plays is the program as it was at Play, so a change ends it.
    private func changeProgram(_ change: (Program) throws -> Program) {
        if controller.isPlaying { controller.stop() }
        withAnimation(.snappy(duration: 0.25)) { _ = library.edit(change) }
    }
}

/// Lets a block be dragged. The foot of a Repeat isn't a block, so it stays.
private struct Movable<Drag: Gesture>: ViewModifier {
    let isBlock: Bool
    let drag: Drag

    func body(content: Content) -> some View {
        if isBlock { content.contentShape(.rect).highPriorityGesture(drag) } else { content }
    }
}

extension Block {
    var title: String {
        switch self {
        case .on: "On"
        case .off: "Off"
        case .level: "Level"
        case .wait: "Wait"
        case .repeat: "Repeat"
        case .random: "Pick one at random"
        case .end: "End"
        }
    }
}

/// Places views in lines, like words.
struct FlowLayout: Layout {
    let spacing: CGFloat
    var perLine = Int.max

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        zip(place(subviews, in: proposal.width ?? .infinity), subviews).reduce(into: .zero) { size, item in
            let (place, view) = (item.0, item.1.sizeThatFits(.unspecified))
            size = CGSize(width: max(size.width, place.x + view.width), height: max(size.height, place.y + view.height))
        }
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (place, view) in zip(place(subviews, in: bounds.width), subviews) {
            view.place(at: CGPoint(x: bounds.minX + place.x, y: bounds.minY + place.y), proposal: .unspecified)
        }
    }

    private func place(_ subviews: Subviews, in width: CGFloat) -> [CGPoint] {
        var next = CGPoint.zero
        var line: CGFloat = 0
        var count = 0
        return subviews.map { view in
            let size = view.sizeThatFits(.unspecified)
            if next.x > 0, next.x + size.width > width || count == perLine {
                next = CGPoint(x: 0, y: next.y + line + spacing)
                line = 0
                count = 0
            }
            count += 1
            defer {
                next.x += size.width + spacing
                line = max(line, size.height)
            }
            return next
        }
    }
}
