<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="LivePhoto Studio"></p>

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong>
</p>

# LivePhoto Studio

一套 **全 4 端完全独立、电脑可选（No PC Required）** 的跨平台实况照片 / 动态照片创作与无损互传套件，覆盖 **macOS、Windows、iPhone / iPad、Android 手机 / 平板**。

**各端核心能力一致**：构图（移动、缩放、模糊/纯黑背景）、最多 3 段视频的拼贴（上下或左右，每格独立调焦）、动态曲线、播放方向（正放 / 倒放 / 来回）、可选 **锁屏浓缩（Lock Fit）**、重复帧自动去重、音频波形条、时间轴缩放、锁屏安全区辅助线与批量转换。

> **实测状态说明**：核心无损封装、苹果锁屏三项元数据、按长宽比区分的分辨率上限、10 MB `frc-tmp` 码率上限与重复帧修复已在 macOS、Windows 电脑与真实 iPhone 17 Pro Max 上实测验证；最新的 `Lock Fit`（`整段` / `仅黄区` 24 fps 浓缩）已通过 Mac 端全套 10 项苹果锁屏审计测试，尚待真机 iPhone 锁屏实测；Android 端编辑与互传尚未在真机上验证。

> 安装包下载：前往 [GitHub Releases](https://github.com/tch12345/livePhoto/releases) 获取最新版本的 `.dmg`、`.exe` / `.msi`、`.ipa` 与 `.apk`。

## 视频演示与教学

<p align="center">
  <a href="docs/media/tutorial.mp4">
    <img src="docs/media/tutorial-poster.jpg" width="880" alt="点击观看 LivePhoto Studio 1080p 视频教学">
  </a>
</p>

<p align="center">
  <sub>点击上方封面直接观看 1080p 完整视频教学（<code>docs/media/tutorial.mp4</code>），或参考下方 4 个常见使用案例。</sub>
</p>

## 使用案例教学

1. **案例 1 · 原画质无损实况照片（相册收藏 / 分享）**
   - 把任意 `.mp4` / `.mov` 拖进 **Studio** → 在 **Timeline** 选定 `1.5–3.0s` 片段与金色 **主封面帧** → 保持 **锁屏浓缩 = `关闭`** → 点击 **Create Live Photo**（0 丢帧无损透传，保留原画质与原声）。
2. **案例 2 · 把 3–15 秒长视频做成大幅度 iPhone 锁屏动态壁纸**
   - 顶部切到 **Phone（锁屏预览）** → 打开 **Motion** 面板 → 选择 **锁屏浓缩 = `整段`**（将最长 15 秒浓缩至 `1.5–3.0s` 目标时长，锁定 `24 fps` 吃满苹果最大 `0.58s` 锁屏窗）或 **`仅黄区`**（把起点到封面连同曲线全部压进黄色唤醒窗）→ 点 **LIVE** 实时查看与真机一致的锁屏预览 → 如倍速超限提示黄/红灯，点 **Fix for Lock Screen** 一键调回安全倍速 → 导出后通过 **照片 / AirDrop / 扫码** 发到 iPhone 设为锁屏。
3. **案例 3 · 多视频锁屏拼贴壁纸**
   - 打开 **Framing** → 展开 **Collage** → 添加 1–2 段视频（支持上下或左右排列），每格独立缩放与平移构图 → 点击 **Create Live Photo** 一键生成。
4. **案例 4 · iPhone ↔ Android 零电脑无损互传**
   - 在 iPhone 端打开 **跨端互传 → 发送实况到安卓** 弹出局域网二维码 → 用 Android 端 App（或系统浏览器）扫码即得三星 SEFT + Google XMP 双标 `MVIMG_*.jpg`；反向也只需在安卓相册点「分享 → LivePhoto Studio」扫码传回 iPhone。

## 界面预览

| 工作台时间轴与 4K 锁屏体检 | iPhone 锁屏预览与黄色唤醒窗 |
|---|---|
| ![工作台时间轴](docs/media/studio-timeline.jpg) | ![iPhone 锁屏预览](docs/media/studio-lockscreen.jpg) |

| 2D 动态曲线、播放方向与锁屏浓缩 | 构图预设与多视频拼贴 |
|---|---|
| ![动态曲线与锁屏浓缩](docs/media/studio-motion.jpg) | ![构图与拼贴](docs/media/studio-collage.jpg) |

---

## 4 个独立软件一览

| 平台 | 应用与安装包 | 技术栈 | 核心能力 |
|---|---|---|---|
| **macOS** | `LivePhoto Studio`（`LivePhoto-Studio-arm64.dmg`） | Rust + Tauri v2 + 原生 Swift（`AVFoundation` / `ImageIO` / `PhotoKit`） | 0 丢帧无损透传、4K/24MP 封面、10 项苹果锁屏审计与一键适配、PhotoKit / AirDrop / Wi-Fi 双向扫码、iOS ↔ Android 互转 |
| **Windows** | `LivePhoto Studio`（`-setup.exe` / `.msi`） | Rust + Tauri v2 + **内置 FFmpeg 9.1**（开箱即用） | 完整工作台（同 macOS）、局域网双向扫码直传、ADB USB 直推安卓相册、iCloud for Windows 同步、iOS ↔ Android 互转 |
| **iPhone & iPad** | `LivePhoto Studio`（`LivePhoto-Receiver-ios.ipa`） | 原生 SwiftUI + `AVFoundation` + `ImageIO` + `Network` + `PhotoKit` | **零电脑独立工作台**（相册/文件选视频 → 锁屏预览 → 一键锁屏适配 → 直存相册）+ **iPhone ↔ Android 零电脑双向直传** + **iPadOS 侧边栏/分屏/4 方向适配** |
| **Android 手机 & 平板** | `LivePhoto Studio`（`LivePhoto-Bridge-android.apk`） | 原生 Kotlin + Jetpack Compose（**Material 3**）+ CameraX + ZXing + `MediaExtractor`/`MediaMuxer`/`MediaCodec`（**零 Google Play 依赖**） | **零电脑独立工作台**（三星 SEFT + Google XMP 动态照片直存相册）+ 系统相册「分享」入口 + 双向扫码共享 + **平板/折叠屏 `NavigationRail` 双栏适配** |

---

## 核心特性

### 1. 苹果原生规格：无损直通 + 满血封面 + iOS 17+ 锁屏壁纸合规
- **无损透传封装（Passthrough Remux）**：无画面/变速调整时对 H.264 / HEVC 原始码流不二次压缩（macOS / iOS 使用 `AVAssetReader` + `AVAssetWriter` `outputSettings: nil`，Windows 使用 FFmpeg `-c copy`），实现 **0 丢帧、100% 原始画质**。
- **基于真机实测的 iPhone 锁屏硬上限**（在 iPhone 17 Pro Max 上实测）：
  - **按长宽比区分分辨率上限**：比 `3:4` 更窄的竖屏（如 `9:16`）最高 **`1920`**（`1080×1920`）；`3:4`、正方形与横屏最高 **`2208`**（`1656×2208`、`2208×1242`）；同时定格的静态封面保留源图满血清晰度（4K / 12MP / 24MP / 48MP）。
  - **10 MB `frc-tmp` 码率保护**：重编码目标 `24 Mbit/s`、硬上限 `30 Mbit/s`（`DataRateLimits`），避免苹果后台生成的 `frc-tmp` 临时影片超过 `10,485,760` 字节导致“无法使用动态效果”。
  - **完整锁屏三项元数据**：静态封面写入 Apple MakerNote `MakerApple["17"]` 共享资产 UUID；动态 `.mov` 同步写入 `com.apple.quicktime.content.identifier`、精确有理数对齐的 `com.apple.quicktime.still-image-time`、`live-photo-still-image-transform` 与逐帧 v3 `live-photo-info`（含 `dims` + `cfgv`）；桌面端同步生成 `.pvt` 实况包。
- **可选「锁屏浓缩（Lock Fit：关闭 / 整段 / 仅黄区）」与诚实锁屏预览**：
  - **关闭（默认）**：保持普通实况照片原速、原声与 1.5–3.0 秒完整时长，不影响只想做清晰实况的用户。
  - **整段（All）**：把最长 **15 秒** 的选中片段浓缩到用户自选的 **1.5–3.0 秒** 目标时长（默认 **2.3 秒**，贴合苹果 `2.27 秒` `frc-tmp` 窗口），锁定 **24 fps**（整除 600 Hz 时基，吃满苹果 14 帧锁屏窗的最大跨度 `0.583 秒`）。
  - **仅黄区（Wake）**：把起点到封面的画面连同你选的 Ease In / Ease Out / Smooth S 曲线直接压进黄色 14 帧锁屏唤醒窗内。
  - **倍速安全守卫（`4×` / `8×`）与一键修复**：超过 `4×` 黄灯提醒、超过 `8×` 红灯拦截并提供一键 **「为锁屏修复 / Fix for Lock Screen」**，防止拉得过快导致 iPhone 拒动。
  - **诚实双预览**：**原画面（Original）** 播完整片段（模拟相册长按）；**手机（Phone / Lock Screen）** 通过后台渲染的 960px 缓存小片仅播真实黄色唤醒窗（0 花屏、0 卡顿、所见即所得）。
- **专业工作台与审计**：音频波形条、时间轴缩放（`1×/2×/4×`）、悬停帧画中画预览、长按对比原图、锁屏时钟/组件安全区辅助线、重复帧自动去重、2–3 视频拼贴、批量转换进度条、10 项苹果锁屏审计（静动成对缩略图卡）与桌面端命令行 `livephoto`。

### 2. 安卓动态照片（Motion Photo）全厂商兼容封装
- 同时写入两套标准容器元数据，一次导出全安卓通吃：
  - **三星系统相册（One UI Gallery）原生 SEFT 尾标**：`MotionPhoto_Data`（`00 00 30 0A`）+ `MotionPhoto_Version="mpv3"`（`00 00 31 0A`）+ `SEFH`（v107）+ `SEFT`；
  - **Google Motion Photo 1.0 + 旧版兼容 XMP**：`GCamera:MotionPhoto="1"`、`Container:Directory`（`Primary` `Item:Padding="24"`、`MotionPhoto` `video/mp4`）与 `GCamera:MicroVideoOffset`，并附带小米、OPPO、vivo 品牌标识。
- 自动剥离 iPhone HEIC 附带的 MPF HDR Gain Map 第二段尾图并输出纯净 ISO `.mp4`（`moov` 前置，绝不混入 `ftypqt`）。

### 3. 全场景跨端互通矩阵（零电脑 / 桌面端任意组合）

| 方向 | 推荐路径 | 是否需要电脑 |
|---|---|---|
| **iPhone / iPad 实况 → Android 动态照片** | iOS 端打开「跨端互传 → 发送实况到安卓」弹出二维码 → Android 端 App（或系统浏览器）扫码保存 `MVIMG_*.jpg` | 不需要（支持同 Wi-Fi 或个人热点） |
| **Android 动态照片 → iPhone / iPad 实况** | iOS 端打开「接收安卓动态照片」弹出二维码 → Android 相册点「分享 → LivePhoto Studio」扫码发送 → iPhone 机内自动补全苹果锁屏元数据写入相册 | 不需要 |
| **任意设备 → 任意设备（任意网络）** | 互传 → **任意网络** → 扫描或粘贴一次性代码 → 核对六位数字。已记住的设备下次按名称选择即可，对方打开的 App 会询问是否接受。一次最多 50 项。全程端到端加密；无法直连时经由中继转发，中继无法读取内容。新功能，尚未在两台真机之间测试（[详情](docs/p2p-transfer-plan.md)） | 不需要（两台设备都需联网） |
| **本地视频 → 实况 / 动态照片** | 在 iPhone / iPad / Android / Mac / Windows 任意一台设备上直接打开本机 App 的「创作工作台」完成裁切、预览与导出 | 不需要 |
| **Windows / macOS ↔ 手机** | 桌面端一键「扫码传到手机」或「手机扫码传到电脑」；桌面端还支持 iOS ↔ Android 双向文件转换、Windows ADB USB 直推安卓、macOS PhotoKit / AirDrop | 可选 |

---

## 工程架构

```text
livePhoto/
├── Cargo.toml                  # Rust Workspace 根配置
├── spec/                       # Rust、iOS、Android 三端共享测试规范
│   ├── wallpaper-rules.json    # 锁屏分辨率、帧率、码率与时长红线
│   ├── adjustments.json        # 构图、拼贴、动态曲线、播放方向与浓缩数学向量
│   ├── clip-repair.json        # 重复帧去重与小视频平滑放大用例
│   ├── best-moment.json        # 自动最佳片段推荐用例
│   └── android-brands.json     # 安卓各厂商动态照片字节标识
├── crates/
│   ├── livephoto-core/         # 纯 Rust：领域模型、锁屏规则单一事实源、Motion Photo 编解码、审计、原子存储
│   ├── macos-bridge/           # Rust <-> Swift FFI（AVFoundation / ImageIO / PhotoKit / AirDrop）
│   ├── windows-bridge/         # Windows FFmpeg 封装、Apple MakerNote EXIF 与 QuickTime 锁屏元数据注入
│   └── device-sync/            # macOS / Windows USB iPhone 实时检测与多通道导入
├── src-tauri/                  # Tauri v2 桌面壳层（命令、局域网收发 HTTP 服务、ADB 推送、CLI）
├── ui/                         # 零构建依赖的桌面前端（HTML / CSS / ES2022 / SVG QR / 中英双语 i18n）
├── ios-companion/              # iPhone & iPad 独立原生 SwiftUI App（Clean/MVVM）
├── android-companion/          # Android 手机 & 平板独立原生 Kotlin + Compose Material 3 App（零 GMS）
├── packaging/                  # macOS .dmg、Windows .exe/.msi、iOS .ipa、Android .apk 打包脚本
├── tests/                      # i18n 完整性与 QR 矩阵测试
└── docs/                       # i18n 文档、优化规划与已归档设计稿
```

---

## 构建与测试

### 1. macOS 桌面端（`.dmg`）
环境要求：macOS 13.0+（Apple Silicon）、Rust toolchain、Xcode Command Line Tools。
```bash
swift .github/scripts/make-test-clip.swift /tmp/clip.mov
LP_BLACKBOX_VIDEO=/tmp/clip.mov cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
node --test tests/*.test.mjs
bash ios-companion/Tests/run.sh
bash packaging/build-dmg.sh --locked
```

### 2. Windows 桌面端（`.exe` / `.msi`，内置 FFmpeg）
环境要求：Windows 10/11 x64、Rust toolchain、Visual Studio Build Tools、Tauri CLI v2。
```powershell
cargo clippy --locked --workspace --exclude macos-bridge --all-targets -- -D warnings
cargo test --locked --workspace --exclude macos-bridge
node --test tests/*.test.mjs
./packaging/build-windows.ps1
```

### 3. iPhone & iPad 原生 App（`.ipa`）
环境要求：macOS + Xcode Command Line Tools（iPhoneOS SDK，最低目标 iOS/iPadOS 16.0）。
```bash
bash packaging/build-ios-ipa.sh
```
详见 [`ios-companion/README.md`](ios-companion/README.md)。

### 4. Android 手机 & 平板原生 App（`.apk`）
环境要求：JDK 17、Android SDK（API 35）、Gradle 8.13+。
```bash
bash packaging/build-android-apk.sh
```
详见 [`android-companion/README.md`](android-companion/README.md)。

---

## 参考资料与致谢（References & Acknowledgments）

本项目在跨端实况格式研究、交互设计与 iOS 17+ 锁屏兼容规则调研过程中，参考并学习了以下开源项目、技术文档与平台规范，在此一并致谢与注明出处：

### 参考的开源项目
- **[sysyqy/livephoto](https://github.com/sysyqy/livephoto)** — 跨平台实况照片转换流程与功能对标参考。
- **[LengxiQwQ/live-photo-box](https://github.com/LengxiQwQ/live-photo-box)** — 工作台交互布局、媒体检测展示与实况工具箱体验灵感参考。

### iOS 17+ 锁屏实况壁纸机制参考文章
- **[intoLive — Why does my Live Wallpaper last only 1–2 seconds?](https://intolive.zendesk.com/hc/en-us/articles/50128236187289-Why-does-my-Live-Wallpaper-last-only-1-2-seconds)** — iOS 17+ 锁屏实况壁纸 1–2 秒系统播放时长策略说明。
- **[MakeLivePhoto — How to Fix "Motion Not Available" for Live Wallpapers on iPhone](https://makelivephoto.com/blog/motion-not-available-live-wallpaper-fix)** — iPhone 锁屏「无法使用动态效果」常见排查与时长兼容说明。
- **[iScreen — Dynamic vs Live vs Animated Wallpaper on iPhone](https://www.iscreenapp.com/blog/dynamic-vs-live-wallpaper-iphone)** — iPhone 动态壁纸、实况壁纸与动画壁纸播放差异说明。
- **[WidgetClub — \[iOS\] Live Wallpaper Does Not Work Properly FAQ](https://widget-club.com/help/ios17_live_wallpaper_faq)** — iOS 锁屏实况壁纸 0.7–2 秒播放窗口与常见故障 FAQ。

### 平台规范与开源组件
- **Apple 开发者文档** — `AVFoundation`、`ImageIO`、`PhotoKit` 及 QuickTime 文件格式（`com.apple.quicktime.*` Live Photo 元数据规范）。
- **Google Motion Photo 1.0 XMP 规范** 与 **三星 SEFT（`MotionPhoto_Data` / `SEFH` / `SEFT`）** 容器规范。
- **Tauri v2**、**Rust**、**Jetpack Compose Material 3**、**CameraX**、**ZXing** 及 **FFmpeg**（GPLv3，内置于 Windows 安装包）。

---

## 许可协议
- 本项目采用 **非商业开源共享协议（Non-Commercial Share-Alike）**，详见 [`LICENSE`](LICENSE)：
  - **免费个人/学习使用**（无需署名）；
  - **必须开源**：基于本项目的任何修改或二次分发必须同样公开源码并沿用相同条款；
  - **禁止商用**：未经作者书面授权，禁止用于任何商业用途、售卖或闭源盈利。
- Windows 安装包作为独立可执行文件内置的 FFmpeg 9.1 单独遵循 **GPLv3**，源码与合规说明见 [`docs/archive/windows-ffmpeg-bundling.md`](docs/archive/windows-ffmpeg-bundling.md)。
