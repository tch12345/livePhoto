<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="LivePhoto Studio"></p>

# LivePhoto Studio (macOS & Windows)

一款跨 **macOS（Apple Silicon）与 Windows（x64）** 的现代化桌面应用，采用 **Rust + Tauri v2 + 原生 Swift/AVFoundation（macOS）/ 内置 FFmpeg（Windows）** 打造。专注于将视频转换为 **iPhone 锁屏动态壁纸可用的实况照片（Live Photo）** 与 **Android 动态照片（Motion Photo）**，并支持局域网扫码直传、USB 推送与原画同步。

---

## 核心特性

### 1. Video to Live Photo（0 丢帧 · 100% 原画质 · 锁屏壁纸合规）
- **无损透传封装（Passthrough Remux）**：对 iOS 原生支持的 H.264 / HEVC 视频流不进行二次压缩，通过 macOS 原生 `AVAssetReader` + `AVAssetWriter`（`outputSettings: nil`）直接透传原始视频与音频轨道，实现 **0 丢帧、100% 原始画质** 与毫秒级导出。
- **完整 Apple Live Photo 元数据**：
  - **静态封面图（`.heic`）**：使用零容差 `AVAssetImageGenerator` 精准抽取选定关键帧，保留原分辨率、方向矩阵与色域，写入 Apple MakerNote（`kCGImagePropertyMakerAppleDictionary["17"]`）共享 UUID。
  - **动态视频轨（`.mov`）**：注入 `com.apple.quicktime.content.identifier` 与精确对齐的 `com.apple.quicktime.still-image-time` 定时元数据轨道。
  - **`.pvt` 实况包**：自动同步生成 macOS Finder / AirDrop 原生识别的 `.pvt` 实况照片包。
- **iOS 17+ 锁屏实况壁纸合规检测与一键自动适配**：
  - 实时检测片段时长（推荐 **1.5s – 3.0s**）、无损透传编码、帧率连续性（**24–60 fps**）、画面尺寸（`≤ 1920×1440`）与封面关键帧对齐。
  - **一键自动适配锁屏壁纸**：自动修正过低/过高帧率（`<24→30fps`、`>60→60fps`）、超清尺寸、时长、封面帧及横屏竖化构图，并透明列出所有变更明细。
  - 内置 **iPhone 锁屏实况壁纸实时预览**（含动态岛与锁屏时间排版）。
- **iOS 实况照片 → Android 动态照片（Motion Photo）**：
  - 支持直接导出单文件 `MVIMG_*.jpg`（标准 XMP v2 + 兼容旧版 MicroVideo v1），也可将已有的 iPhone `.pvt` 或 `.heic`/`.jpg` + `.mov` 配对实况照片一键转为安卓动态照片。

### 2. 直传手机（macOS & Windows 全支持）
- **实时 USB 设备检测**：macOS 通过 `system_profiler`，Windows 通过 PnP 精准检测已连接的 iPhone / iPad（自动去重合并复合接口）。
- **多种无损传手机通道**：
  1. **局域网 Wi-Fi 扫码直传（Windows & macOS 通用）**：内置临时局域网 HTTP 服务与本地 SVG 二维码；Android 扫码直接保存 `MVIMG_*.jpg` 动态照片进相册（免装 App）；iPhone 可配合 [`ios-companion/`](ios-companion/README.md)（PhotoKit）原样写入相册并保留全部 3 条锁屏元数据。
  2. **USB 直传安卓相册（ADB）**：直接将 `MVIMG_*.jpg` 推送至 `/sdcard/DCIM/Camera/` 并刷新媒体库。
  3. **macOS 原生通道**：一键写入系统照片图库（PhotoKit + iCloud 自动同步）或隔空投送 AirDrop。
  4. **本地导出**：碰撞安全目录命名，原子写入导出文件夹，绝不修改用户原视频。

### 3. 现代化 macOS 原生体验
- 严格遵循 `macos-design` 与 Apple Human Interface Guidelines：毛玻璃侧边栏、融合红绿灯标题栏（`titleBarStyle: Overlay`）、独立设计的深浅色模式、原生拖拽导入、完整快捷键支持（`⌘O` / `⌘E` / `⌘I` / `⌘⇧A` / `⌘R` / `⌘/`）。
- **中文 / English 双语界面**：左下角随时切换并记住选择；新增语言见 [`docs/i18n.md`](docs/i18n.md)。
- **实况预览**：导出前点按 LIVE 或空格键即可播放所选片段。
- **设置（`⌘,`）**：自选导出文件夹，查看并清理本地缓存。
- **历史记录**：显示封面缩略图，可一键在工作台重新打开原视频。
- 原子持久化历史记录（`~/Library/Application Support/com.livephotostudio.app/history.json`）与启动自动清理临时缓存。

---

## 工程架构

```text
livePhoto/
├── Cargo.toml                         # Rust Workspace 根配置
├── crates/
│   ├── livephoto-core/                # 纯 Rust 领域模型、iOS 17+ 锁屏壁纸合规引擎、原子持久化存储
│   ├── macos-bridge/                  # 安全 Rust <-> Swift FFI（AVFoundation / ImageIO / PhotoKit / AirDrop）
│   └── device-sync/                   # iPhone USB 实时检测与多通道导入编排
├── src-tauri/                         # 薄 Tauri v2 桌面壳层（窗口、最小权限、24 个 IPC 命令、应用图标）
├── ui/                                # 零构建依赖的原生质感 macOS 前端（HTML / CSS / ES2022）
├── packaging/
│   ├── Info.plist                     # macOS 13.0+ 应用包与相册权限声明
│   ├── generate-icon.swift            # 程序化生成 AppIcon.icns
│   └── build-dmg.sh                   # 一键编译、签名并封装 LivePhoto-Studio-arm64.dmg
└── .agents/skills/                    # 18 份项目工程、设计、Tauri、Rust 与数据管理 Skills
```

---

## 构建与打包

### macOS（`.dmg`）
- 环境要求：macOS 13.0+（Apple Silicon）、Rust toolchain、Xcode Command Line Tools（无需外挂 `ffmpeg`）
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash packaging/build-dmg.sh --locked
```

### Windows（`.exe` / `.msi`，已内置 FFmpeg）
- 环境要求：Windows 10/11 x64、Rust toolchain、`cargo install tauri-cli --version "^2" --locked`
- 打包脚本会自动下载经 SHA-256 校验的 FFmpeg 9.1（GPLv3）并打包进安装包，终端用户安装后开箱即用，无需手动安装 FFmpeg：
```powershell
./packaging/build-windows.ps1
```
