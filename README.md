# LivePhoto Studio (macOS)

一款专为 macOS 打造的现代化桌面应用（打包为 `.dmg`），核心采用 **Rust** 编写。专注于将视频无损转换为 **iPhone 锁屏壁纸可用的实况照片（Live Photo）**，并支持连接 iPhone 将生成的实况照片导入手机相册。

---

## 核心特性

### 1. Video to Live Photo（0 丢帧 · 100% 原画质 · 锁屏壁纸可用）
- **无损透传封装（Passthrough Remux）**：对 iOS 原生支持的 H.264 / HEVC 视频流不进行二次压缩，直接拷贝原始视频与音频轨道，仅注入 Apple QuickTime 规范元数据，实现 **0 丢帧、100% 原始画质** 与毫秒级导出。
- **完整 Apple Live Photo 元数据**：
  - 静态封面图（HEIC / JPEG）：提取精准关键帧，保留原分辨率与色域（含 Display P3 / HDR），写入 Apple MakerNote（`kCGImagePropertyMakerAppleDictionary["17"]`）共享 UUID。
  - 动态视频轨（`.mov`）：注入 `com.apple.quicktime.content.identifier` 与精确对齐的 `com.apple.quicktime.still-image-time` 定时元数据轨道。
- **iOS 锁屏实况壁纸合规检测**：
  - 自动校验并引导最佳时长区间（推荐 **1.5s – 3.0s**）。
  - 校验封面图与关键帧内容、旋转矩阵（`preferredTransform` / EXIF Orientation）及色彩空间完全一致。
  - 校验帧时间戳（PTS/DTS）连续性，避免因跳帧或硬切被 iOS 锁屏判定为“无法使用动态效果”。

### 2. 连接 iPhone 并导入实况照片
- **实时设备识别**：通过 USB（`usbmuxd` / macOS 设备服务）自动检测已连接的 iPhone，显示设备名称、型号、iOS 版本与连接状态。
- **多种原生级导入通道**（针对 iOS 相册沙盒机制的真实可行方案）：
  1. **一键写入 macOS 系统相册（PhotoKit）+ iCloud 自动同步**：通过 macOS 原生 `PHPhotoLibrary` 以标准 `Live Photo` 资产写入系统相册，开启 iCloud 照片后秒级原画同步至 iPhone，**100% 保证锁屏壁纸可识别**。
  2. **隔空投送（AirDrop）直传 iPhone**：将生成的实况照片打包为标准 Live Photo 格式并通过 macOS 原生分享通道（`NSSharingService`）直接投送至 iPhone 相册，无需数据线。
  3. **USB / 局域网直连导入（无 iCloud 场景）**：通过 USB 端口转发（`usbmuxd`）或本地直连配合轻量级 iOS 接收端 / 快捷指令，将 `.heic` + `.mov` 组合成原生 Live Photo 写入 iPhone 相册。

> **技术说明（关于 USB 直接写入 iPhone 相册）**：
> Apple 在现代 iOS 中将相册数据库（`Photos.sqlite` / `assetsd`）严格沙盒化，直接通过 USB AFC 往 `/DCIM` 拷贝文件无法让系统将其识别为 Live Photo，更无法作为锁屏壁纸。因此本应用结合 USB 设备检测与上述三种符合 Apple 规范的原生通道，确保导入后在 iPhone 上 100% 被识别为实况壁纸。

### 3. 现代化 macOS 原生体验
- 遵循 macOS Human Interface Guidelines：毛玻璃侧边栏、原生标题栏融合、深色/浅色模式自适应、平滑过渡动画。
- 拖拽导入视频、逐帧预览时间轴、一键选定封面关键帧、实时锁屏壁纸兼容性指示器。
- 独立 `.app` 应用包与标准化 `.dmg` 安装镜像分发。

---

## 技术架构

| 层级 | 选型 | 职责 |
| :--- | :--- | :--- |
| **核心引擎** | **Rust** | 应用状态管理、视频元数据校验、UUID 与任务调度、设备连接管理（`usbmuxd`）、文件打包与导出 |
| **桌面 UI** | **Rust 桌面框架**（如 `GPUI` / `Iced` / `Tauri v2` — 开发前确认） | 现代化 macOS 界面渲染、拖拽交互、时间轴裁剪与关键帧选择、设备状态面板 |
| **macOS 系统桥接** | **Rust FFI ↔ Swift / Objective-C** | 调用系统原生 `AVFoundation`（无损透传封装）、`ImageIO`（HEIC + MakerNote 写入）、`PhotoKit`（写入相册）、`NSSharingService`（AirDrop） |
| **打包分发** | **Cargo + `.app` Bundle + `hdiutil`** | 生成通用或 Apple Silicon 原生 `.app`，并封装为带拖拽安装界面的 `.dmg` |

---

## 目录结构规划

```text
livePhoto/
├── README.md
├── Cargo.toml                  # Rust Workspace 配置
├── crates/
│   ├── core-engine/            # 核心业务逻辑：视频分析、壁纸合规检查、任务管线
│   ├── macos-bridge/           # Rust <-> Swift/ObjC FFI：AVFoundation / ImageIO / PhotoKit / AirDrop
│   ├── device-sync/            # iPhone USB 检测（usbmuxd）与导入通道管理
│   └── app-ui/                 # macOS 桌面端主界面
├── packaging/
│   ├── Info.plist              # macOS App 权限声明（相册访问等）
│   ├── AppIcon.icns            # 应用图标
│   └── build-dmg.sh            # 一键编译并打包 .app 与 .dmg 脚本
└── docs/
    └── live-photo-spec.md      # Apple Live Photo & 锁屏壁纸元数据规范
```

---

## 系统要求与构建环境

- **运行环境**：macOS 13.0 (Ventura) 或更高版本（推荐 macOS 14+ / Apple Silicon）
- **开发环境**：
  - Rust toolchain (`rustc` / `cargo`)
  - Xcode Command Line Tools (`swiftc`, `clang`, macOS SDK)
  - 无需依赖外部命令行工具（如 `ffmpeg`），核心音视频处理直接调用 macOS 原生 `AVFoundation`，保证包体积小且硬件加速无损。

---

## 开发路线图

- [ ] **Phase 1 — 核心引擎**：完成 `macos-bridge`（Swift/ObjC FFI），实现 0 丢帧无损透传封装 Video → Live Photo（`.heic` + `.mov`），并在真机验证 iOS 锁屏实况壁纸识别率。
- [ ] **Phase 2 — 现代 macOS UI**：搭建桌面端界面，实现拖拽导入、视频预览、1.5s–3.0s 片段截取、精准关键帧选择与壁纸合规状态提示。
- [ ] **Phase 3 — iPhone 连接与导入**：接入 USB iPhone 设备实时识别，集成一键写入 macOS 相册（PhotoKit）、AirDrop 直传与本地直连导入流程。
- [ ] **Phase 4 — 应用打包**：完善应用图标、权限签名配置，编写自动化脚本输出可直接分发的 `.dmg` 安装包。
