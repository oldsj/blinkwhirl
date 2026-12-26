import CircuitsCore
import SwiftUI

/// The open program's name, the other programs, and undo.
struct ProgramBar: View {
    @Environment(Controller.self) private var controller
    @Environment(Library.self) private var library
    @State private var isRenaming = false
    @State private var isDeleting = false
    @State private var name = ""

    var body: some View {
        HStack(spacing: 8) {
            Menu {
                Section("My programs") {
                    ForEach(library.entries) { entry in
                        Button {
                            leave { library.open(entry.id) }
                        } label: {
                            if entry.id == library.openID {
                                Label(entry.program.name, systemImage: "checkmark")
                            } else {
                                Text(entry.program.name)
                            }
                        }
                    }
                    if library.unreadable > 0 {
                        Text("\(library.unreadable) \(library.unreadable == 1 ? "program" : "programs") this app can't read")
                    }
                }
                Section {
                    Button("New program", systemImage: "plus") { leave { library.new() } }
                    // These two questions cover the Stop button.
                    Button("Change the name", systemImage: "pencil") {
                        controller.stop()
                        name = library.program.name
                        isRenaming = true
                    }
                    Button("Delete this program", systemImage: "trash", role: .destructive) {
                        controller.stop()
                        isDeleting = true
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(library.program.name).lineLimit(1)
                    Image(systemName: "chevron.down").imageScale(.small)
                }
                .font(.rounded(.title2, .heavy))
                .foregroundStyle(Color.ink)
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .menuOrder(.fixed)
            if library.couldNotSave {
                Label("Couldn't save", systemImage: "exclamationmark.triangle.fill")
                    .font(.rounded(.subheadline))
                    .foregroundStyle(Color.stop)
            }
            Spacer()
            Button {
                leave { withAnimation(.snappy(duration: 0.25)) { library.undo() } }
            } label: {
                Label("Undo", systemImage: "arrow.uturn.backward")
                    .font(.rounded(.headline))
                    .foregroundStyle(Color.ink)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .opacity(library.canUndo ? 1 : 0.35)
            .disabled(!library.canUndo)
        }
        .padding(.horizontal, 20)
        .padding(.top, 10)
        .alert("Name of the program", isPresented: $isRenaming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Save") { library.rename(to: name) }
        }
        .confirmationDialog("Delete “\(library.program.name)”?", isPresented: $isDeleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { leave { library.deleteOpen() } }
        } message: {
            Text("You can't get it back.")
        }
    }

    /// The program that plays is the one on the screen.
    private func leave(_ change: () -> Void) {
        if controller.isPlaying { controller.stop() }
        change()
    }
}
