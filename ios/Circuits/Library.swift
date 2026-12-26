import CircuitsCore
import Foundation
import Observation

/// The programs on this device, each in its own file, saved at every change.
@MainActor
@Observable
final class Library {
    struct Entry: Identifiable {
        let id: UUID
        var program: Program
    }

    private(set) var entries: [Entry]
    private(set) var openID: UUID
    /// Programs with changes that aren't on the disk yet.
    private var unsaved: Set<UUID> = []
    var couldNotSave: Bool { !unsaved.isEmpty }
    /// How many files are programs that this version can't read.
    let unreadable: Int
    private var past: [Program] = []

    @ObservationIgnored private let folder: URL
    private static let openKey = "openProgram"

    init(folder: URL = .applicationSupportDirectory.appending(path: "Programs")) {
        self.folder = folder
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        var found: [Entry] = []
        var unreadable = 0
        for file in files where file.pathExtension == "json" {
            guard let id = UUID(uuidString: file.deletingPathExtension().lastPathComponent) else { continue }
            if let json = try? String(contentsOf: file, encoding: .utf8), let program = try? programFromJson(json: json) {
                found.append(Entry(id: id, program: program))
            } else {
                // It stays where it is, for a version that can read it.
                unreadable += 1
            }
        }
        self.unreadable = unreadable
        if found.isEmpty { found = [Entry(id: UUID(), program: .example)] }
        let last = UserDefaults.standard.string(forKey: Self.openKey).flatMap(UUID.init)
        openID = found.first { $0.id == last }?.id ?? found[0].id
        entries = found
        sort()
    }

    var program: Program { entries.first { $0.id == openID }?.program ?? .example }
    var canUndo: Bool { !past.isEmpty }

    /// Changes the open program. False if the core says no, for example because it would get too long.
    @discardableResult
    func edit(_ change: (Program) throws -> Program) -> Bool {
        let before = program
        guard let after = try? change(before) else { return false }
        if after != before {
            past = past.suffix(99) + [before]
            replace(with: after)
        }
        return true
    }

    func undo() {
        guard var before = past.popLast() else { return }
        before.name = program.name
        replace(with: before)
    }

    func rename(to name: String) {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        var program = program
        program.name = String(name.prefix(40))
        replace(with: program)
        sort()
    }

    func open(_ id: UUID) {
        openID = id
        past = []
        UserDefaults.standard.set(id.uuidString, forKey: Self.openKey)
    }

    func new() {
        let names = Set(entries.map(\.program.name))
        let name = (1...).lazy.map { "Program \($0)" }.first { !names.contains($0) } ?? "Program"
        let entry = Entry(id: UUID(), program: Program(name: name, steps: []))
        entries.append(entry)
        save(entry)
        sort()
        open(entry.id)
    }

    func deleteOpen() {
        try? FileManager.default.removeItem(at: file(openID))
        unsaved.remove(openID)
        entries.removeAll { $0.id == openID }
        if let next = entries.first { open(next.id) } else { new() }
    }

    private func replace(with program: Program) {
        guard let at = entries.firstIndex(where: { $0.id == openID }) else { return }
        entries[at].program = program
        save(entries[at])
    }

    private func save(_ entry: Entry) {
        unsaved.insert(entry.id)
        saveUnsaved()
    }

    /// Also tries again what couldn't be saved before.
    func saveUnsaved() {
        for entry in entries where unsaved.contains(entry.id) {
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try Data(programToJson(program: entry.program).utf8).write(to: file(entry.id), options: .atomic)
                unsaved.remove(entry.id)
            } catch {
                continue
            }
        }
    }

    private func file(_ id: UUID) -> URL { folder.appending(path: "\(id.uuidString).json") }

    private func sort() {
        entries.sort { $0.program.name.localizedStandardCompare($1.program.name) == .orderedAscending }
    }
}

extension Program {
    /// What a child finds the first time: something that already does something.
    static let example: Program = {
        let blocks: [(UInt32, Block)] = [
            (0, .repeat(times: 5)),
            (1, .on(output: .d1)),
            (2, .wait(tenths: 5)),
            (3, .off(output: nil)),
            (4, .random),
            (5, .on(output: .d2)),
            (6, .on(output: .d3)),
            (7, .on(output: .d4)),
            (9, .wait(tenths: 5)),
            (10, .off(output: nil)),
        ]
        let empty = Program(name: "Blinker", steps: [])
        return (try? blocks.reduce(empty) { try insert(program: $0, gap: $1.0, block: $1.1) }) ?? empty
    }()
}
