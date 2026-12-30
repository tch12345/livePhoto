import SwiftUI
import UIKit

/// Cross-platform 4-mode Transfer view hosting Direct iPhone/iPad <-> Android and PC Two-Way Bridge.
struct TransferView: View {
    @ObservedObject var viewModel: BridgeViewModel

    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                Picker(L10n.tr("transfer.mode"), selection: $viewModel.activeTab) {
                    Text(L10n.tr("transfer.tab.android")).tag(BridgeTab.directAndroid)
                    Text(L10n.tr("transfer.tab.pc")).tag(BridgeTab.pcBridge)
                    Text(L10n.tr("transfer.tab.anywhere")).tag(BridgeTab.anywhere)
                }
                .pickerStyle(.segmented)

                if viewModel.activeTab == .anywhere {
                    AnywhereView(
                        transfer: viewModel.anywhere,
                        onPick: { Task { await viewModel.pickForAnywhere() } },
                        onScan: { viewModel.startScan(for: .receiveAnywhere) }
                    )
                } else if let session = viewModel.activeSession {
                    ActiveSessionView(
                        session: session,
                        previewImage: viewModel.previewImage,
                        status: viewModel.status,
                        isSuccess: viewModel.isSuccess,
                        isError: viewModel.isError,
                        copiedLinkToast: viewModel.copiedLinkToast,
                        onSelectEndpoint: { viewModel.selectEndpoint(index: $0) },
                        onCopyURL: { viewModel.copySessionURL() },
                        onStop: { viewModel.stopDirectServerWithNotice() },
                        fitsLockScreen: session.kind == .receiveFromAndroid ? $viewModel.fitsLockScreen : nil
                    )
                } else if viewModel.isBusy {
                    busyCard
                } else {
                    // Before the first transfer there is no status to report.
                    if viewModel.status != L10n.tr("transfer.initialStatus") {
                        statusBanner
                    }
                    switch viewModel.activeTab {
                    case .directAndroid:
                        DirectAndroidCardsView(
                            onSendToAndroid: { Task { await viewModel.startSendToAndroidFlow() } },
                            onReceiveFromAndroid: { Task { await viewModel.startReceiveFromAndroidServer() } }
                        )
                    case .pcBridge:
                        PCBridgeCardsView(
                            manualURL: $viewModel.manualURL,
                            onScanReceive: { viewModel.startScan(for: .receiveFromPC) },
                            onScanSend: { viewModel.startScan(for: .sendToPC) },
                            onManualReceive: { Task { await viewModel.importFromScannedString(viewModel.manualURL) } }
                        )
                    case .anywhere:
                        EmptyView()
                    }
                }

                if viewModel.isSuccess, viewModel.activeTab != .anywhere {
                    Button {
                        viewModel.openPhotosApp()
                    } label: {
                        Label(L10n.tr("transfer.openPhotos"), systemImage: "photo.on.rectangle.angled")
                            .frame(maxWidth: .infinity)
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.large)
                }
            }
            .frame(maxWidth: 720)
            .padding(.horizontal, 18)
            .padding(.vertical, 14)
            .frame(maxWidth: .infinity)
        }
        .background(Color(uiColor: .systemGroupedBackground))
        .navigationTitle(L10n.tr("nav.transferTitle"))
        .navigationBarTitleDisplayMode(horizontalSizeClass == .regular ? .inline : .large)
        .sheet(isPresented: $viewModel.isScanning) {
            QRScannerSheet { scanned in
                viewModel.isScanning = false
                viewModel.handleScannedCode(scanned)
            }
        }
        .sheet(isPresented: $viewModel.isPickingPhoto) {
            LivePhotoPicker(
                allowVideos: viewModel.pickerPurpose != .sendToAndroidDirect,
                limit: viewModel.pickerPurpose == .sendAnywhere ? Int(p2pMaxItems()) : 1
            ) { assetIds in
                viewModel.isPickingPhoto = false
                viewModel.handlePickedAssets(assetIds)
            }
        }
    }

    // MARK: - Subviews

    private var statusBanner: some View {
        VStack(spacing: 12) {
            if let preview = viewModel.previewImage {
                Image(uiImage: preview)
                    .resizable()
                    .scaledToFit()
                    .frame(maxHeight: 200)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            }

            HStack(alignment: .top, spacing: 10) {
                Image(
                    systemName: viewModel.isSuccess
                        ? "checkmark.circle.fill"
                        : (viewModel.isError ? "exclamationmark.triangle.fill" : "info.circle.fill")
                )
                .foregroundStyle(
                    viewModel.isSuccess
                        ? Color.green
                        : (viewModel.isError ? Color.red : Color.secondary)
                )
                .font(.title3)

                Text(viewModel.status)
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .quietCard()
    }

    private var busyCard: some View {
        VStack(spacing: 14) {
            ProgressView()
                .controlSize(.large)
            Text(viewModel.status)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(24)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}
