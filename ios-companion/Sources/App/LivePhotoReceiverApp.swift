import Foundation
import SwiftUI

/// Entry point for the iOS/iPadOS 16+ LivePhoto Receiver companion app.
///
/// Supports four zero-dependency transfer modes:
/// 1. Direct iPhone Live Photo -> Android Motion Photo (no PC, no Android app)
/// 2. Direct Android Motion Photo -> iPhone Live Photo (no PC, no Android app)
/// 3. PC -> iPhone Live Photo (scan LivePhoto Studio QR or `livephotostudio://` deep link)
/// 4. iPhone -> PC unmodified Live Photo pair (scan PC Upload QR)
@main
struct LivePhotoReceiverApp: App {
    @StateObject private var viewModel = BridgeViewModel()

    var body: some Scene {
        WindowGroup {
            ContentView(viewModel: viewModel)
                .onOpenURL { url in
                    viewModel.handleIncomingURL(url)
                }
        }
    }
}
