import Foundation
import SwiftUI

/// Entry point for LivePhoto Studio for iPhone & iPad (iOS/iPadOS 16+).
///
/// Combines:
/// 1. Standalone on-device Video -> Lock Screen Live Photo Studio (zero PC needed)
/// 2. 4-mode Cross-Platform Transfer Hub (Direct iPhone/iPad <-> Android & PC Two-Way Bridge)
/// 3. Persistent Recent Creations & Imports Library with instant Send-to-Android handoff
@main
struct LivePhotoReceiverApp: App {
    @StateObject private var studioViewModel = StudioViewModel()
    @StateObject private var bridgeViewModel = BridgeViewModel()
    @StateObject private var recentStore = RecentStore()

    var body: some Scene {
        WindowGroup {
            RootShellView(
                studioViewModel: studioViewModel,
                bridgeViewModel: bridgeViewModel,
                recentStore: recentStore
            )
            .onOpenURL { url in
                bridgeViewModel.handleIncomingURL(url)
            }
        }
    }
}
