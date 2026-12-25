import SwiftUI
import UIKit

/// Cross-platform 4-mode Transfer view hosting Direct iPhone/iPad <-> Android and PC Two-Way Bridge.
struct TransferView: View {
    @ObservedObject var viewModel: BridgeViewModel

    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                headerSection

                Picker(L10n.tr("transfer.mode"), selection: $viewModel.activeTab) {
                    Text(L10n.tr("transfer.tab.android")).tag(BridgeTab.directAndroid)
                    Text(L10n.tr("transfer.tab.pc")).tag(BridgeTab.pcBridge)
                }
                .pickerStyle(.segmented)

                if let session = viewModel.activeSession {
                    ActiveSessionView(
                        session: session,
                        previewImage: viewModel.previewImage,
                        status: viewModel.status,
                        isSuccess: viewModel.isSuccess,
                        isError: viewModel.isError,
                        copiedLinkToast: viewModel.copiedLinkToast,
                        onSelectEndpoint: { viewModel.selectEndpoint(index: $0) },
                        onCopyURL: { viewModel.copySessionURL() },
                        onStop: { viewModel.stopDirectServerWithNotice() }
                    )
                } else if viewModel.isBusy {
                    busyCard
                } else {
                    statusBanner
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
                    }
                }

                if viewModel.isSuccess {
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
            LivePhotoPicker(allowVideos: viewModel.pickerPurpose == .sendToPC) { assetId in
                viewModel.isPickingPhoto = false
                viewModel.handlePickedAsset(assetId)
            }
        }
    }

    // MARK: - Subviews

    private var headerSection: some View {
        HStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: [Color.blue, Color.indigo],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                    .frame(width: 48, height: 48)
                Image(systemName: "arrow.left.arrow.right.circle.fill")
                    .font(.system(size: 24, weight: .semibold))
                    .foregroundStyle(.white)
            }
            .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 2) {
                Text(L10n.tr("transfer.header.title"))
                    .font(.title3.bold())
                Text(L10n.tr("transfer.header.subtitle"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
    }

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
                        : (viewModel.isError ? Color.red : Color.blue)
                )
                .font(.title3)

                Text(viewModel.status)
                    .font(.footnote)
                    .foregroundStyle(
                        viewModel.isSuccess
                            ? Color.primary
                            : (viewModel.isError ? Color.red : Color.secondary)
                    )
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(14)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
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
