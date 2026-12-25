import SwiftUI
import UIKit

/// Root SwiftUI screen switching between Direct Android and PC Bridge workflows.
struct ContentView: View {
    @ObservedObject var viewModel: BridgeViewModel

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    headerSection

                    Picker("Mode", selection: $viewModel.activeTab) {
                        Text("直连安卓 / Android").tag(BridgeTab.directAndroid)
                        Text("电脑互传 / PC").tag(BridgeTab.pcBridge)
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
                            Label("打开系统相册 / Open Photos", systemImage: "photo.on.rectangle.angled")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.large)
                    }
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 14)
            }
            .background(Color(uiColor: .systemGroupedBackground))
            .navigationBarTitleDisplayMode(.inline)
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
                Image(systemName: "livephoto")
                    .font(.system(size: 24, weight: .semibold))
                    .foregroundStyle(.white)
            }

            VStack(alignment: .leading, spacing: 2) {
                Text("LivePhoto Bridge")
                    .font(.title3.bold())
                Text("iPhone ↔ 安卓免电脑直传 · PC 双向桥接")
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
