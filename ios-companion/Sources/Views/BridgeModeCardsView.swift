import SwiftUI
import UIKit

// MARK: - Direct Android Mode Cards

/// Action cards for computer-free iPhone <-> Android Live Photo transfers.
struct DirectAndroidCardsView: View {
    let onSendToAndroid: () -> Void
    let onReceiveFromAndroid: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            ActionCard(
                icon: "arrow.up.circle.fill",
                tint: .blue,
                badge: "免电脑 · 免安卓 App",
                title: "发实况照片给安卓",
                subtitle: "iPhone Live Photo → Android Motion Photo",
                detail: "本机无损封装 MVIMG 动态照片并生成二维码，安卓微信/浏览器扫码一键保存。",
                action: onSendToAndroid
            )

            ActionCard(
                icon: "arrow.down.circle.fill",
                tint: .green,
                badge: "免电脑 · 免安卓 App",
                title: "接收安卓动态照片",
                subtitle: "Android Motion Photo → iPhone Live Photo",
                detail: "开启本机二维码接收页，安卓选原图上传后自动封装为原生 iPhone 实况存入相册。",
                action: onReceiveFromAndroid
            )

            HStack(alignment: .top, spacing: 8) {
                Image(systemName: "wifi")
                    .foregroundStyle(.secondary)
                    .font(.caption)
                Text("同一 Wi-Fi 或直接打开 iPhone「个人热点」让安卓连接均可高速直传，全程离线不经云端。\nWorks on the same Wi-Fi or iPhone Personal Hotspot — 100% offline.")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 4)
        }
    }
}

// MARK: - PC Bridge Mode Cards

/// Action cards and manual URL input for two-way transfers with LivePhoto Studio on Windows/macOS.
struct PCBridgeCardsView: View {
    @Binding var manualURL: String
    let onScanReceive: () -> Void
    let onScanSend: () -> Void
    let onManualReceive: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            ActionCard(
                icon: "qrcode.viewfinder",
                tint: .blue,
                badge: "PC → iPhone",
                title: "扫码接收电脑实况",
                subtitle: "Receive Lock Screen Live Photo from PC",
                detail: "扫描电脑端 LivePhoto Studio 的发送二维码，原画写入系统相册（支持锁屏动态壁纸）。",
                action: onScanReceive
            )

            ActionCard(
                icon: "square.and.arrow.up.fill",
                tint: .orange,
                badge: "iPhone → PC",
                title: "发实况原画到电脑",
                subtitle: "Send Unmodified .HEIC + .MOV to PC",
                detail: "扫描电脑端「扫码上传」二维码，无线发送完整实况原件到电脑工作台。",
                action: onScanSend
            )

            VStack(alignment: .leading, spacing: 8) {
                Text("或粘贴电脑端传输链接 / Or paste PC link")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack {
                    TextField("http://192.168.x.x:port/...", text: $manualURL)
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button("接收", action: onManualReceive)
                        .buttonStyle(.borderedProminent)
                }
            }
            .padding(14)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
    }
}

// MARK: - Reusable Action Card

/// HIG-aligned grouped card button with leading badge icon, bilingual titles, and chevron disclosure.
struct ActionCard: View {
    let icon: String
    let tint: Color
    let badge: String
    let title: String
    let subtitle: String
    let detail: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Image(systemName: icon)
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 42, height: 42)
                        .background(tint)
                        .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))

                    VStack(alignment: .leading, spacing: 2) {
                        Text(badge)
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(tint)
                        Text(title)
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }

                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
            }
            .padding(15)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
        .buttonStyle(.plain)
    }
}
