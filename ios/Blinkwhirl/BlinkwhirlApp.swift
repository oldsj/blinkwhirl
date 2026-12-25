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
            case .background: controller.leave()
            default: break
            }
        }
    }
}
