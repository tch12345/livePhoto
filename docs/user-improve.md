# LivePhoto Studio — 全界面 UX 体验诊断与优化清单 (`user-improve`)

> **适用范围**：macOS / Windows 桌面端、iOS / iPadOS、Android 四端共享交互规范  
> **目标**：把当前“工程可用但交互割裂/反直觉”的 Demo 手感，打磨成接近 **Apple Photos + 剪映（CapCut）** 级别的直觉化原生体验。

---

## 一、核心痛点深挖：裁剪读条（Timeline / Trimmer）为什么“看上去合理又不合理”？

对应代码：[ClipTrim.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Models/ClipTrim.swift) · [ClipTrimmer.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/ClipTrimmer.swift) · [ClipTrimmer.kt](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/android-companion/app/src/main/kotlin/com/livephotostudio/bridge/ui/studio/ClipTrimmer.kt) · [timeline.js](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ui/modules/timeline.js)

### 1.1 为什么让你觉得“合理又不合理”？（4 个真实根因）

1. **松手瞬间自动重居中 + 自动缩放（空间感被破坏）**
   - 原设计意图（合理的地方）：在 `ClipTrim.closeUp(of: span)` 里始终把选区放大到占轨道约 45% 宽，让长视频里手柄不至于太细难抓。
   - 实际体感（不合理的地方）：你把蓝色选区拖到最右边，**一松手，整条选区“啪”地跳回正中间**；你把选区拉长了，**一松手，轨道比例自动缩小，蓝色块视觉上又变回原来一半宽**。大脑瞬间失去“我现在到底在整段视频哪儿、拉没拉长”的坐标锚点。
2. **四条不同坐标系的横条叠在一起互相打架**
   - 第 1 条（`strip`）：局部放大轨道，**一片纯灰没有画面缩略图**，黄线不能拖；
   - 第 2 条（`wholeVideo`）：全片胶片条，有画面但**不能拉长短**；
   - 第 3 条（`waveformStrip`）：全片音频波形，和第 2 条对齐，但和第 1 条**完全错位**；
   - 第 4 条：下面又单独放一条 **Cover Frame（封面帧）滑块**。
   - 结果：用户要同时盯 4 条进度条，还不知道拖哪一条才是自己要改的。
3. **按钮噪音过重（6 个 `±0.1s` 按钮占满视野）**
   - 轨道上方 2 个 `±0.1s`（移整段）、下方左侧 2 个 `±0.1s`（起点）、下方右侧 2 个 `±0.1s`（终点），一屏塞了 6 个长得一模一样的按钮。
4. **手机端缺少「黄色锁屏亮屏区」可视化**
   - 桌面端已经用黄色半透明标出了“封面帧前 14 帧亮屏窗口”，手机端裁剪条上没画，导致用户不知道亮屏瞬间到底播的是哪一段。

### 1.2 目标重设计（统一对齐 Apple Photos + 剪映交互）

- **合并为「单条可缩放胶片主轨道」**（取消上下双轨分裂）：
  - 胶片缩略图 + 底部半透明音频波形**直接铺在主裁剪条内部**，所见即所得。
  - **坐标系稳定，松手绝不跳回中间**：默认显示完整视频（≤30s 时）；超长视频或用户**双指捏合缩放**（桌面端支持触控板捏合 / 滚轮）后，允许水平滚动，但**松手后视图保持在用户停下的位置，不自动弹回**。
- **黄线（封面帧）直接用手指拖动**：
  - 按住黄色菱形/竖线直接左右滑选封面，手指上方弹出**防遮挡小预览气泡 + 精确时间码**。
  - 封面帧前那 **14 帧亮屏区**直接在胶片上叠加淡黄色高亮（开 `Lock Fit: Wake` 时高亮整段压缩区）。
- **竖向精细拖动（Apple 原生手感）**：
  - 拖动手柄或黄线时，手指**向上移离轨道**自动进入 1/4 慢速精细拖，不用松手就能精确对准单帧。
- **精简微调按钮**：
  - 砍掉 6 个 `±0.1s` 按钮，改为 **1 组「−1 帧 / +1 帧」微调**，自动作用于当前刚选中的手柄（起点 / 终点 / 封面），把空间让给更宽更好抓的胶片轨道。
- **桌面端实时跟手预览**：
  - 拖动过程中直接驱动 `<video>.currentTime` 实时刷帧（60fps 不卡顿），松手瞬间再抽高清静止封面。

---

## 二、触感震动（Haptics）重做 — 消除“电动剃须刀感”

对应代码：[ClipTrimmer.swift:323-342](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/ClipTrimmer.swift#L323-L342) · [ClipTrimmer.kt](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/android-companion/app/src/main/kotlin/com/livephotostudio/bridge/ui/studio/ClipTrimmer.kt)

- **现状问题**：`FrameTicks.frameChanged()` 在拖动时每隔 **0.06 秒（16 次/秒）** 无脑触发 `selectionChanged()`，手感像连发嗡嗡响，毫无语义。
- **原生苹果 HIG 触感规范**：
  1. **抓住手柄瞬间**：1 次极轻触感（`UIImpactFeedbackGenerator(style: .soft)`）。
  2. **正常平滑拖动**：**全程静音、零震动**。
  3. **仅在有语义的节点震 1 下 + 轻微磁吸**：
     - 撞到视频开头 `0.0s` / 结尾 / 最短或最长时长边界（撞墙感：`.rigid` 轻度）；
     - 跨入或跨出 **1.5s–3.0s 锁屏黄金时长**、或封面帧跨过 **14 帧安全线**（`selectionChanged()`）；
     - 吸附到 **Best Moment 推荐点**（`selectionChanged()`）。
  4. **离散按钮微调（−1 帧 / +1 帧）**：每次点击 1 次 `selectionChanged()`。
  5. **导出完成 / 失败**：保留 `UINotificationFeedbackGenerator`（`.success` / `.error`）。

---

## 三、Motion & Lock Fit（动态与锁屏浓缩）理解成本优化

对应代码：[StudioAdjustViews.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/StudioAdjustViews.swift) · [AdjustTools.kt](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/android-companion/app/src/main/kotlin/com/livephotostudio/bridge/ui/studio/AdjustTools.kt) · [ui/modules/motion.js](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ui/modules/motion.js)

- **现状痛点**：
  1. 新用户不知道 `Lock Fit`（`Off` / `All` / `Wake`）和顶部 `Full` / `Phone` 预览的关系，导出后在相册长按发现很快/像鬼畜，会误以为坏了（其实设成锁屏壁纸后刚好顺滑好看）。
  2. 2D 运动曲线（绿点拖 X/Y）缺少直观轴标注（X 轴=封面位置、Y 轴=缓动强度），第一次看不知道绿点能拖。
  3. iOS `StudioView.swift` 里同时存在两套 XY 面板（Timeline 折叠区里的 `LiveAnimationXYPad` + Motion 页里的曲线图），功能重叠让人困惑。
- **改进方案**：
  1. **开启 `Lock Fit`（`All` / `Wake`）时直接显示一行常驻提示**：
     - 中文：`相册长按偏快属正常，设成锁屏壁纸后会自动放慢插帧，动作更顺滑。`
     - English：`Plays fast when held in Photos; Lock Screen stretches it into smooth motion.`
  2. **合并重复 XY 面板**：移除 Timeline 折叠区里多余的 `LiveAnimationXYPad`，统一只保留 Motion 页那张可拖拽 2D 曲线图，并加上清晰的角落引导文字（`↑ 强度`、`封面位置 →`、`安全区`）。
  3. **模式选择加一句话副标题**：
     - `Off`（原速清晰，适合相册） / `All`（整段浓缩，最长 15s） / `Wake`（全塞进亮屏瞬间，动作最大）。

---

## 四、Framing 与 2–3 视频拼图（Collage）体验优化

对应代码：[StudioStage.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/StudioStage.swift) · [StudioAdjustViews.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/StudioAdjustViews.swift) · [ui/modules/collage.js](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ui/modules/collage.js)

- **现状痛点**：
  1. **四端拼图第 2、第 3 个视频均无法独立旋转和镜像（Flip）**：
     - **iOS / Android**：选中第 2/3 格时直接隐藏了旋转/镜像按钮，只剩「重置」和「移除」；
     - **macOS / Windows 桌面端**：点 `btn-turn` / `btn-mirror` 永远只改主视频（第 1 格），选第 2/3 格时点旋转/镜像完全不作用于当前格（且上方单视频缩放/Fill/Fit 控件与下方拼图控件重复）。
     - 根因统一：`quarter_turns` / `mirrored` 目前只挂在 `ClipEdit` 主视频上，没挂进每个分屏的 `PanelFraming`。
  2. 3 视频拼图时，舞台上同时手势拖拽/缩放容易误触到隔壁分屏，且选中框只在静止时显示。
  3. 拼图子视频加载或调整分屏封面帧时，没有 loading 指示，用户会以为卡死。
  4. 上下布局 vs 左右分栏切换后，文字提示不够直观。
- **改进方案**：
  1. **每个分屏支持独立旋转（90°）与独立镜像（Flip）**：在 Rust `PanelFraming`（`models.rs` + `livephoto-ffi/src/clip.rs`）新增 `quarter_turns` 和 `mirrored`（默认 `0` / `false`，向后兼容），四端预览与导出按分屏独立渲染；UI 上选中第 2/3 格时**常驻显示旋转、镜像按钮**，旁边保留「重置」和「移除」。
  2. **点击舞台分屏高亮 + 顶部显示当前编辑分屏胶囊**（如 `正在调整：上格 · 2.15s`），避免误改别的视频。
  3. **子视频抽帧/探测时显示轻量局部进度圈**，不阻塞主界面操作。
  4. **双击舞台分屏快速重置缩放/居中**（行业通用直觉手势）。

---

## 五、舞台预览（Stage）与锁屏审计（Inspector）界面优化

对应代码：[StudioView.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/StudioView.swift) · [StudioInspectorView.swift](file:///Users/cheehan34/Documents/Code/Dev/livePhoto/ios-companion/Sources/Views/StudioInspectorView.swift)

- **现状痛点**：
  1. 手机竖屏上，舞台 + 时间轴 + 工具项 + Inspector + 导出按钮全部纵向堆在同一个 `ScrollView` 里，页面过长，调完 Motion 要往下滚半天才能点「创建实况照片」。
  2. `Full` / `Phone` 切换名称不够直白（用户容易误以为 `Phone` 会改导出速度）。
- **改进方案**：
  1. **底部固定吸底动作栏（Sticky Bottom Bar）**：左侧是一行紧凑的绿/黄/红锁屏状态胶囊（如 `✅ 锁屏就绪 100 · 点击查看详情` 或 `⚠️ 一键修复`），右侧是固定主按钮 **「创建实况照片」**，任何时候不用滚动都能一键导出。
  2. **预览模式文案更直白**：明确区分「相册预览（整段）」与「锁屏预览（亮屏瞬间）」，并标注「仅预览效果，不改导出」。
  3. **导出成功后轻弹窗 / 底部 Sheet**：直接给出「已存相册 / 设为壁纸指引 / 分享 / 再做一个」，不再把成功卡片挤在页面最底部。

---

## 六、传输（Transfer）、历史（Recent）与批量（Batch）界面优化

- **Transfer（扫码互传）**：
  - 局域网扫码页把“手机与电脑连同一 Wi-Fi”和“本机 IP / 端口状态”做成清晰的绿灯连接状态条，连接断开时支持一键重连而不是报错退回。
- **Recent（历史与工具）**：
  - 每张历史记录直接显示清晰徽章（`锁屏 100` / `Android Motion` / `拼图`），点击直接弹出底部 Sheet 操作菜单（看详情 / 9 项 Apple 审计 / 换封面 / 拆单帧 / 转 GIF / 发送给安卓或 iPhone）。
- **Batch（批量处理）**：
  - 顶部加统一预设开关（如“全部一键适配锁屏”），失败单条支持原地重试且不中断队列。

---

## 七、Android 端 1:1 对齐 iPhone + 纯正 Material 3 体验

- 彻底替换手画仿 iOS 容器，全部采用原生 Material 3 组件（`Scaffold`、`TopAppBar`、`NavigationBar`/`NavigationRail`、`ElevatedCard`、`Slider`、`Switch`、`SingleChoiceSegmentedButtonRow`、`FilterChip`、`ModalBottomSheet`）。
- 上述 **第一至第六节的所有交互改进**（单轨胶片裁剪、可拖黄线、原生触感、Lock Fit 提示、吸底导出栏）**四端同步落地**，保证 Android 和 iPhone 用起来一样顺手、只是长得各自像亲生系统。

---

## 建议执行优先级

| 优先级 | 改进项 | 体感提升 |
|---|---|---|
| **P0** | 修复触感震动（砍掉 60ms 狂震，改为仅抓柄 + 边界/黄金区轻震） | 立刻消除“怪异/发麻”手感 |
| **P0** | 重做裁剪读条：单条胶片主轨道 + 取消松手自动跳回居中 + 黄线直接可拖 + 亮屏黄区高亮 | 彻底解决“合理又不合理”的困惑 |
| **P1** | 开启 Lock Fit 显示一行白话提示 + 合并多余 XY 面板 | 新用户零学习成本 |
| **P1** | 拼图第 2/3 个视频支持独立旋转 90° 与独立镜像（Flip） | 消除选第 2 格后按钮消失的割裂感 |
| **P1** | 手机端吸底导出栏（状态胶囊 + 一键修复 + 创建按钮常驻底部） | 省去反复上下滚屏 |
| **P2** | 竖向精细拖 + 双指捏合缩放 + 双击分屏重置 + 桌面端拖动 60fps 刷帧 | 专业级剪辑手感 |
| **P2** | Android 全量 M3 控件替换 + 1:1 布局对齐 | 彻底消除“不适配”观感 |
