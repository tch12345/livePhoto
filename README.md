<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="LivePhoto Studio"></p>

# LivePhoto Studio (macOS)

一款专为 macOS 打造、核心采用 **Rust + Tauri v2 + 原生 Swift/AVFoundation** 编写的现代化桌面应用（打包为独立 `.dmg` 安装包）。专注于将视频无损转换为 **iPhone 锁屏壁纸可用的实况照片（Live Photo）**，并支持连接 iPhone 将生成的实况照片原画导入手机相册。

---

## 核心特性

### 1. Video to Live Photo（0 丢帧 · 100% 原画质 · 锁屏壁纸合规）
- **无损透传封装（Passthrough Remux）**：对 iOS 原生支持的 H.264 / HEVC 视频流不进行二次压缩，通过 macOS 原生 `AVAssetReader` + `AVAssetWriter`（`outputSettings: nil`）直接透传原始视频与音频轨道，实现 **0 丢帧、100% 原始画质** 与毫秒级导出。
- **完整 Apple Live Photo 元数据**：
  - **静态封面图（`.heic`）**：使用零容差 `AVAssetImageGenerator` 精准抽取选定关键帧，保留原分辨率、方向矩阵与色域，写入 Apple MakerNote（`kCGImagePropertyMakerAppleDictionary["17"]`）共享 UUID。
  - **动态视频轨（`.mov`）**：注入 `com.apple.quicktime.content.identifier` 与精确对齐的 `com.apple.quicktime.still-image-time` 定时元数据轨道。
  - **`.pvt` 实况包**：自动同步生成 macOS Finder / AirDrop 原生识别的 `.pvt` 实况照片包。
- **iOS 17+ 锁屏实况壁纸合规检测**：
  - 实时检测片段时长（推荐 **1.5s – 3.0s**）、无损透传编码、帧率连续性（≥ 24fps）与封面关键帧对齐。
  - 内置 **iPhone 锁屏实况壁纸实时预览**（含动态岛与锁屏时间排版）。

### 2. 连接 iPhone 并导入实况照片
- **实时 USB 设备检测**：通过 macOS `system_profiler`（兼容新旧两种 USB 数据格式）自动识别已通过数据线连接的 iPhone / iPad，展示设备名称、连接状态与序列号。
- **三种符合 Apple 规范的原画导入通道**：
  1. **一键写入 macOS 照片图库（PhotoKit）+ iCloud 自动同步**：通过 `PHAssetCreationRequest` 以标准 `.photo` + `.pairedVideo` 写入系统相册，开启 iCloud 照片后秒级原画同步至 iPhone。
  2. **隔空投送（AirDrop）直传 iPhone**：调用 macOS 原生 `NSSharingService(named: .sendViaAirDrop)` 将实况照片直传至 iPhone 相册。
  3. **导出 `.pvt` / `.heic` + `.mov`**：碰撞安全目录命名，原子写入至 `~/Pictures/LivePhoto Studio/`，绝不修改用户原视频。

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

## 构建与打包 `.dmg`

### 环境要求
- macOS 13.0+（Apple Silicon）
- Rust toolchain (`rustc` / `cargo`) 与 Xcode Command Line Tools (`swiftc`, `iconutil`, `hdiutil`)
- 无需 Node.js，无需外挂 `ffmpeg`

### 常用命令
```bash
# 运行全部单元测试与 Clippy 严格检查
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 一键编译 Release 并打包 dist/LivePhoto-Studio-arm64.dmg
bash packaging/build-dmg.sh
```

打包完成后，安装包位于：`dist/LivePhoto-Studio-arm64.dmg`（拖入 `Applications` 即可使用）。
