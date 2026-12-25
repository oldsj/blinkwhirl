import SwiftUI

@main
struct BlinkwhirlApp: App {
    @State private var controller = Controller()
    @State private var library = Library()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(controller)
                .environment(library)
        }
        .onChange(of: phase, initial: true) { _, phase in
            switch phase {
            case .active: controller.connect()
            // Nobody is watching the toy from here any more.
            case .background: controller.stop()
            default: break
            }
        }
    }
}
