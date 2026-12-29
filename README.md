<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="LivePhoto Studio"></p>

# LivePhoto Studio

一套 **全 4 端完全独立、电脑可选（No PC Required）** 的跨平台实况照片 / 动态照片创作与无损互传套件，覆盖 **macOS、Windows、iPhone / iPad、Android 手机 / 平板**。

**各端调整功能一致**：构图（移动、缩放、背景）、最多 3 段视频的拼贴（上下或左右）、动态曲线与循环预览。安卓端尚未在真机上验证，Windows 端尚未实际运行验证。

无论你是把视频做成 **iPhone 锁屏动态壁纸可用的实况照片（Live Photo）**、做成 **三星 / Google Photos / 小米 / OPPO / vivo 原生播放的安卓动态照片（Motion Photo）**，还是直接在 **iPhone ↔ Android** 之间无损互传，每一端都可以独立完成，也可以通过局域网二维码随时互通。

> 安装包下载：前往 [GitHub Releases](https://github.com/tch12345/livePhoto/releases) 获取最新版本的 `.dmg`、`.exe` / `.msi`、`.ipa` 与 `.apk`。

---

## 4 个独立软件一览

| 平台 | 应用与安装包 | 技术栈 | 核心能力 |
|---|---|---|---|
| **macOS** | `LivePhoto Studio`（`LivePhoto-Studio-arm64.dmg`） | Rust + Tauri v2 + 原生 Swift / AVFoundation / PhotoKit | 0 丢帧无损透传、4K/24MP 封面、锁屏壁纸检测与一键适配、PhotoKit / AirDrop / Wi-Fi 双向扫码、iOS ↔ Android 互转 |
| **Windows** | `LivePhoto Studio`（`-setup.exe` / `.msi`） | Rust + Tauri v2 + **内置 FFmpeg 9.1**（开箱即用） | 完整工作台（同 macOS）、局域网双向扫码直传、ADB USB 直推安卓相册、iCloud for Windows 同步、iOS ↔ Android 互转 |
| **iPhone & iPad** | `LivePhoto Studio`（`LivePhoto-Receiver-ios.ipa`） | 原生 SwiftUI + AVFoundation + ImageIO + Network + PhotoKit（35 个 Clean/MVVM 模块） | **零电脑独立工作台**（相册/文件选视频 → 锁屏预览 → 一键锁屏适配 → 直存相册）+ **iPhone ↔ Android 零电脑双向直传** + **iPadOS 侧边栏/分屏/4 方向适配** + 最近记录 |
| **Android 手机 & 平板** | `LivePhoto Studio`（`LivePhoto-Bridge-android.apk`） | 原生 Kotlin + Jetpack Compose (Material 3) + CameraX + ZXing + MediaExtractor/MediaMuxer（**零 Google Play 依赖**） | **零电脑独立工作台**（零重编码裁切视频 → 三星 SEFT + Google XMP 动态照片直存相册）+ 系统相册「分享」入口 + 双向扫码/开热点共享 + **平板/折叠屏 `NavigationRail` 双栏适配** + 最近记录 |

---

## 核心特性

### 1. 苹果原生规格：无损直通 + 满血封面 + iOS 17+ 锁屏壁纸合规
- **无损透传封装（Passthrough Remux）**：对 H.264 / HEVC 原始码流不二次压缩（macOS / iOS 使用 `AVAssetReader` + `AVAssetWriter` `outputSettings: nil`，Windows 使用 FFmpeg `-c copy`），实现 **0 丢帧、100% 原始画质**。
- **原厂同款高像素静态封面 + 锁屏安全视频配对**：
  - 视频遵循 iPhone 锁屏动态分辨率上限（在 iPhone 17 Pro Max 上用苹果自己的分析器实测：竖长视频最高 `1920`，例如 9:16 `1080×1920`；3:4 `1656×2208`；横屏最长 `2208`），同时封面静图保留源画质（支持 4K / 12MP `3024×4032` / 24MP `4284×5712` / 48MP），与 iPhone 相机原生实况结构一致。
- **完整锁屏三项元数据**：
  - 静态封面写入 Apple MakerNote `MakerApple["17"]` 共享资产 UUID；
  - 动态 `.mov` 同步写入 `com.apple.quicktime.content.identifier`、`com.apple.quicktime.still-image-time`、`live-photo-still-image-transform` 以及逐帧 v3 `live-photo-info`（含 `dims` + `cfgv`）；
  - 桌面端同步生成 Finder / AirDrop 原生识别的 `.pvt` 实况包。
- **iOS 17+ 锁屏壁纸检测与一键自动适配**：
  - 实时校验时长（推荐 **1.5s – 3.0s**）、编码、帧率（**24–60 fps**）、分辨率、横竖屏画幅与封面帧对齐；
  - 一键自动修正低帧率/超高帧率（`<24→30fps`、`>60→60fps`）、超清尺寸与构图，并透明展示每一项调整明细；
  - 内置 **iPhone / iPad 锁屏时钟叠层实时预览**。

- **创作工作台**：胶片时间轴、撤销 / 重做、上下或左右拼贴（每段视频独立缩放）、锁屏实时预览与动态曲线、去除声音、保留原视频的日期与地点，以及多个视频批量转换。
- **命令行（桌面端）**：`LivePhoto Studio.app/Contents/MacOS/livephoto convert 视频.mov --out 文件夹`，每个结果输出一行 JSON；`livephoto help` 查看全部选项。

### 2. 安卓动态照片（Motion Photo）全厂商兼容封装
- 同时写入两套标准容器元数据，一次导出全安卓通吃：
  - **三星系统相册（One UI Gallery）原生 SEFT 尾标**：`MotionPhoto_Data`（ID `00 00 30 0A`）+ `MotionPhoto_Version="mpv3"`（ID `00 00 31 0A`）+ `SEFH`（v107）+ `SEFT`；
  - **Google Motion Photo 1.0 + 旧版兼容 XMP**：`GCamera:MotionPhoto="1"`、`Container:Directory`（`Primary` `Item:Padding="24"`、`MotionPhoto` `video/mp4`）与 `GCamera:MicroVideoOffset`。
- 导出纯净单流满血 JPEG（自动剥离 iPhone HEIC 附带的 MPF HDR Gain Map 第二段尾图，防止冲乱偏移）+ 纯净 ISO `.mp4`（`moov` 前置，绝不混入 QuickTime `ftypqt`）。
- 双向解析器支持 Google Pixel、三星（`MotionPhoto_Data` / `SEFT`）、小米、OPPO、vivo 及标准 `MVIMG_*.jpg`，可将安卓动态照片无损还原为 iPhone 原生实况照片。

### 3. 全场景跨端互通矩阵（零电脑 / 桌面端任意组合）

| 方向 | 推荐路径 | 是否需要电脑 |
|---|---|---|
| **iPhone / iPad 实况 → Android 动态照片** | iOS 端打开「跨端互传 → 发送实况到安卓」弹出二维码 → Android 端 App（或系统浏览器）扫码保存 `MVIMG_*.jpg` | 不需要（支持同 Wi-Fi 或个人热点） |
| **Android 动态照片 → iPhone / iPad 实况** | iOS 端打开「接收安卓动态照片」弹出二维码 → Android 相册点「分享 → LivePhoto Studio」扫码发送 → iPhone 机内自动补全苹果锁屏元数据写入相册 | 不需要 |
| **本地视频 → 实况 / 动态照片** | 在 iPhone / iPad / Android / Mac / Windows 任意一台设备上直接打开本机 App 的「创作工作台」完成裁切、预览与导出 | 不需要 |
| **Windows / macOS ↔ 手机** | 桌面端一键「扫码传到手机」或「手机扫码传到电脑」；桌面端还支持 iOS ↔ Android 双向文件转换、Windows ADB USB 直推安卓、macOS PhotoKit / AirDrop | 可选 |

### 4. 原生界面与跨设备适配
- **macOS & Windows 桌面端**：原生毛玻璃侧边栏、融合标题栏、深浅色自适应、中/英双语（见 [`docs/i18n.md`](docs/i18n.md)）、完整快捷键、原子历史记录（受损文件自动保留为 `*.damaged-*.json`，绝不静默覆盖）。
- **iPhone & iPad**：遵循 Apple HIG——iPhone 底部 3 标签 `TabView`（工作台 / 跨端互传 / 最近）；iPad 自动切换 `NavigationSplitView` 侧边栏 + 双栏工作台，支持横竖屏 4 方向、Split View 分屏、Slide Over 与 Stage Manager。
- **Android 手机 & 平板**：遵循 Material 3 自适应规范——手机底部 `NavigationBar`，平板/折叠屏/横屏（`≥ 600dp`）自动切换左侧 `NavigationRail` + 左右双栏工作台；支持 Android 12+ 动态取色与系统相册 `ACTION_SEND` 分享菜单。

---

## 工程架构

```text
livePhoto/
├── Cargo.toml                              # Rust Workspace 根配置
├── crates/
│   ├── livephoto-core/                     # 纯 Rust：领域模型、锁屏壁纸规则单一事实源、Android Motion Photo (SEFT+XMP) 编解码、原子存储
│   ├── macos-bridge/                       # Rust <-> Swift FFI（AVFoundation / ImageIO / PhotoKit / AirDrop）
│   ├── windows-bridge/                     # Windows FFmpeg 封装、Apple MakerNote EXIF 与 QuickTime 锁屏元数据注入
│   └── device-sync/                        # macOS / Windows USB iPhone 实时检测与多通道导入
├── src-tauri/                              # Tauri v2 桌面壳层（命令、局域网收发 HTTP 服务、ADB 推送、最小安全权限）
├── ui/                                     # 零构建依赖的桌面前端（HTML / CSS / ES2022 / 本地 SVG QR / i18n）
├── ios-companion/                          # iPhone & iPad 独立原生 App（35 个 Swift 模块，Clean/MVVM）
│   ├── Info.plist                          # iOS/iPadOS 16+ 权限、4 方向与分屏声明
│   └── Sources/
│       ├── App/                            # SwiftUI 入口与 URL Scheme 路由
│       ├── Models/                         # 领域模型与锁屏壁纸合规引擎（镜像 wallpaper.rs）
│       ├── Codec/                          # 纯 Swift Motion Photo (Samsung SEFT + Google XMP) 编解码
│       ├── Media/                          # VideoStudioEngine / LivePhotoAssembler / LivePhotoExporter / ImageEncoder / LockScreenMetadata
│       ├── Network/                        # NWListener 机内 HTTP 服务、Wi-Fi/热点网卡发现、PC 桥接客户端
│       ├── Storage/                        # 原子持久化最近记录
│       ├── ViewModels/                     # StudioViewModel & BridgeViewModel
│       └── Views/                          # RootShellView (iPhone TabView / iPad NavigationSplitView) / Studio / Transfer / Recent
├── android-companion/                      # Android 手机 & 平板独立原生 App（Gradle Kotlin DSL + Compose Material 3）
│   └── app/src/
│       ├── main/kotlin/com/livephotostudio/bridge/
│       │   ├── codec/                      # 纯 Kotlin MotionPhotoCodec (Samsung SEFT + Google XMP，零 android.* 依赖)
│       │   ├── domain/                     # 纯 Kotlin 领域模型、裁切算法与传输协议
│       │   ├── media/                      # MediaMetadataRetriever + MediaExtractor + MediaMuxer 零重编码裁切引擎
│       │   ├── data/                       # Scoped Storage MediaStore 与原子历史存储
│       │   ├── network/                    # ServerSocket 机内 HTTP 服务与客户端
│       │   ├── qr/                         # CameraX + ZXing 离线二维码编解码（零 GMS）
│       │   └── ui/                         # 自适应 Phone/Tablet Material 3 界面（Studio / Transfer / Recent）
│       └── test/                           # 纯 JVM JUnit 4 单元测试（编解码、协议、裁切算法、回环 HTTP 端到端）
├── packaging/
│   ├── build-dmg.sh                        # macOS Apple Silicon .dmg 打包
│   ├── build-windows.ps1                   # Windows x64 .exe / .msi 打包（自动校验并内置 FFmpeg 9.1）
│   ├── build-ios-ipa.sh                    # iPhone / iPad .ipa 编译打包
│   └── build-android-apk.sh                # Android 单元测试 + 签名 .apk 编译打包
├── tests/                                  # i18n 完整性与 QR 矩阵测试
└── docs/                                   # i18n、Windows FFmpeg 内置与跨端格式文档
```

---

## 构建与测试

### 1. macOS 桌面端（`.dmg`）
- 环境要求：macOS 13.0+（Apple Silicon）、Rust toolchain、Xcode Command Line Tools（无需外挂 `ffmpeg`）
```bash
swift .github/scripts/make-test-clip.swift /tmp/clip.mov
LP_BLACKBOX_VIDEO=/tmp/clip.mov cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
node --test tests/i18n.test.mjs tests/qr.test.mjs
bash packaging/build-dmg.sh --locked
```

### 2. Windows 桌面端（`.exe` / `.msi`，内置 FFmpeg）
- 环境要求：Windows 10/11 x64、Rust toolchain、Visual Studio Build Tools、Tauri CLI v2
- 打包脚本会自动下载经 SHA-256 校验的 FFmpeg 9.1（GPLv3）并打包进安装包，终端用户安装后开箱即用：
```powershell
cargo clippy --locked --workspace --exclude macos-bridge --all-targets -- -D warnings
cargo test --locked --workspace --exclude macos-bridge
node --test tests/i18n.test.mjs tests/qr.test.mjs
./packaging/build-windows.ps1
```

### 3. iPhone & iPad 原生 App（`.ipa`）
- 环境要求：macOS + Xcode Command Line Tools（iPhoneOS SDK，最低目标 iOS/iPadOS 16.0）
```bash
bash packaging/build-ios-ipa.sh
# 输出 dist/LivePhoto-Receiver-ios.ipa（可通过 Sideloadly / AltStore / SideStore / Xcode 安装）
```
详细说明见 [`ios-companion/README.md`](ios-companion/README.md)。

### 4. Android 手机 & 平板原生 App（`.apk`）
- 环境要求：JDK 17、Android SDK（API 35）、Gradle 8.13+
```bash
bash packaging/build-android-apk.sh
# 自动运行全部 JUnit 单元测试并输出已签名的 dist/LivePhoto-Bridge-android.apk
```
详细说明见 [`android-companion/README.md`](android-companion/README.md)。

---

## 许可与致谢
- 本项目主代码采用 MIT License。
- Windows 安装包内置的 FFmpeg 9.1 遵循 GPLv3，源码与许可说明见 [`docs/archive/windows-ffmpeg-bundling.md`](docs/archive/windows-ffmpeg-bundling.md)。
