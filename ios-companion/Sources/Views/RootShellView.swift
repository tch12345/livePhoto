import SwiftUI
import UIKit

/// Top-level navigation destinations shared across iPhone TabView and iPad NavigationSplitView.
enum AppSection: String, CaseIterable, Identifiable, Hashable {
    case studio
    case transfer
    case recent

    var id: String { rawValue }

    var compactTabLabel: String {
        switch self {
        case .studio: return "工作台"
        case .transfer: return "跨端互传"
        case .recent: return "最近"
        }
    }

    var sidebarTitle: String {
        switch self {
        case .studio: return "工作台 Studio"
        case .transfer: return "跨端互传 Transfer"
        case .recent: return "最近 Recent"
        }
    }

    var navigationTitle: String {
        switch self {
        case .studio: return "LivePhoto Studio"
        case .transfer: return "跨端互传 · Transfer"
        case .recent: return "最近 · Recent"
        }
    }

    var symbolName: String {
        switch self {
        case .studio: return "livephoto"
        case .transfer: return "arrow.left.arrow.right.circle.fill"
        case .recent: return "clock.fill"
        }
    }
}

/// Adaptive root shell adapting natively to size classes (NOT device idiom):
/// - `.regular` (iPad full/split screen): `NavigationSplitView` sidebar + detail workspace
/// - `.compact` (iPhone & iPad Slide Over): native 3-tab `TabView` with filled SF Symbols
struct RootShellView: View {
    @ObservedObject var studioViewModel: StudioViewModel
    @ObservedObject var bridgeViewModel: BridgeViewModel
    @ObservedObject var recentStore: RecentStore

    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    @State private var selectedSection: AppSection = .studio
    @State private var sidebarSelection: AppSection? = .studio

    var body: some View {
        Group {
            if horizontalSizeClass == .regular {
                regularSplitShell
            } else {
                compactTabShell
            }
        }
        .onAppear {
            wireCrossTabCallbacks()
        }
        .onChange(of: sidebarSelection) { newSelection in
            if let section = newSelection, section != selectedSection {
                selectedSection = section
            }
        }
        .onChange(of: selectedSection) { newSection in
            if sidebarSelection != newSection {
                sidebarSelection = newSection
            }
        }
    }

    // MARK: - iPad Regular Width: NavigationSplitView

    private var regularSplitShell: some View {
        NavigationSplitView {
            List(AppSection.allCases, selection: $sidebarSelection) { section in
                NavigationLink(value: section) {
                    HStack(spacing: 10) {
                        Label(section.sidebarTitle, systemImage: section.symbolName)
                        Spacer(minLength: 4)
                        if section == .transfer && bridgeViewModel.activeSession != nil {
                            Circle()
                                .fill(Color.green)
                                .frame(width: 8, height: 8)
                                .accessibilityLabel("传输服务运行中 / Transfer active")
                        } else if section == .recent && !recentStore.items.isEmpty {
                            Text("\(recentStore.items.count)")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(Color(uiColor: .tertiarySystemFill))
                                .clipShape(Capsule())
                        }
                    }
                }
            }
            .listStyle(.sidebar)
            .navigationTitle("LivePhoto Studio")
        } detail: {
            NavigationStack {
                detailView(for: selectedSection)
            }
        }
    }

    // MARK: - iPhone & Slide Over Compact Width: 3-Tab TabView

    private var compactTabShell: some View {
        TabView(selection: $selectedSection) {
            NavigationStack {
                StudioView(
                    viewModel: studioViewModel,
                    recentStore: recentStore,
                    onSendToAndroid: handleSendLocalPairToAndroid
                )
            }
            .tabItem {
                Label(AppSection.studio.compactTabLabel, systemImage: AppSection.studio.symbolName)
            }
            .tag(AppSection.studio)

            NavigationStack {
                TransferView(viewModel: bridgeViewModel)
            }
            .tabItem {
                Label(AppSection.transfer.compactTabLabel, systemImage: AppSection.transfer.symbolName)
            }
            .tag(AppSection.transfer)

            NavigationStack {
                RecentView(
                    recentStore: recentStore,
                    onSendToAndroid: handleSendLocalPairToAndroid,
                    onOpenStudio: { selectedSection = .studio },
                    onOpenTransfer: { selectedSection = .transfer }
                )
            }
            .tabItem {
                Label(AppSection.recent.compactTabLabel, systemImage: AppSection.recent.symbolName)
            }
            .tag(AppSection.recent)
        }
    }

    @ViewBuilder
    private func detailView(for section: AppSection) -> some View {
        switch section {
        case .studio:
            StudioView(
                viewModel: studioViewModel,
                recentStore: recentStore,
                onSendToAndroid: handleSendLocalPairToAndroid
            )
        case .transfer:
            TransferView(viewModel: bridgeViewModel)
        case .recent:
            RecentView(
                recentStore: recentStore,
                onSendToAndroid: handleSendLocalPairToAndroid,
                onOpenStudio: { selectedSection = .studio },
                onOpenTransfer: { selectedSection = .transfer }
            )
        }
    }

    // MARK: - Cross-Tab Handoff

    private func wireCrossTabCallbacks() {
        bridgeViewModel.onDeepLinkRequested = {
            selectedSection = .transfer
        }
        bridgeViewModel.onImportedLivePhoto = { title, kind, previewData, durationSec in
            recentStore.recordImportedTransfer(
                title: title,
                kind: kind,
                previewJPEGData: previewData,
                durationSec: durationSec
            )
        }
    }

    private func handleSendLocalPairToAndroid(photoURL: URL, movURL: URL, title: String) {
        selectedSection = .transfer
        Task {
            await bridgeViewModel.serveLocalLivePhotoToAndroid(
                photoURL: photoURL,
                movURL: movURL,
                title: title
            )
        }
    }
}
