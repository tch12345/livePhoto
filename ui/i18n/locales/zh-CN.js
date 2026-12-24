I18n.register('zh-CN', '简体中文', {
  // Navigation
  'nav.main': '主导航',
  'nav.language': '语言',
  'nav.workspace': '工作区',
  'app.tagline': '无损实况工作台',
  'view.studio': '实况工作台',
  'view.library': '历史记录',
  'view.devices': 'iPhone 同步',

  // Title bar
  'title.search': '搜索历史记录…',
  'title.devicePill': '查看 iPhone 连接与同步通道',
  'title.changeVideo': '更换视频',
  'title.refreshDevices': '刷新设备',

  // Empty studio
  'empty.dropzone': '拖入视频或点击选择视频',
  'empty.title': '拖入视频，生成无损实况照片',
  'empty.description': '采用 AVFoundation 直通封装，0 丢帧保留原始画质与 HDR 色彩，自动校准 iOS 17+ 锁屏实况壁纸时长与封面帧。',
  'empty.chooseVideo': '选择视频',
  'empty.pickerTitle': '选择视频文件',
  'empty.pickerFilter': '视频文件',
  'empty.formats': '支持格式',

  // Preview
  'preview.mode': '预览模式',
  'preview.original': '原始画幅',
  'preview.lockScreen': 'iPhone 锁屏预览',
  'preview.alt': '封面帧预览',
  'preview.loading': '提取高精度封面帧…',

  // Timeline
  'timeline.start': '起点',
  'timeline.liveDuration': '实况时长',
  'timeline.duration': '时长',
  'timeline.coverFrame': '封面帧',
  'timeline.idealLength': '锁屏黄金时长',
  'timeline.suggestedLength': '建议 1.5s–3.0s',
  'timeline.applyRecommended': '应用推荐区间',
  'timeline.dragClip': '拖动调整实况起点',
  'timeline.dragStart': '拖动调整起点',
  'timeline.dragEnd': '拖动调整时长 (1.5s–3.0s 最佳)',
  'timeline.dragCover': '拖动选择实况封面帧 (Still Photo)',
  'timeline.hint': '绿色区间为 iOS 锁屏壁纸 1.5s–3.0s 黄金时长 · 金色标尺为封面帧',

  // Inspector
  'inspector.label': '参数与合规检查器',
  'inspector.specs': '视频规格',
  'inspector.resolution': '分辨率',
  'inspector.frameRate': '帧率',
  'inspector.codec': '视频编码',
  'inspector.fileSize': '文件大小',
  'inspector.wallpaperCheck': 'iOS 锁屏实况壁纸合规检测',
  'inspector.analyzing': '正在分析视频参数…',
  'inspector.score': '{score} 分',
  'inspector.passthrough': '无损直通封装',
  'inspector.passthroughHint': '保持原始码流，0 丢帧、不二次压缩',

  // Badges
  'badge.passthrough': '0 丢帧直通',
  'badge.needsReencode': '需重编码',
  'badge.reencoded': '重编码',
  'badge.wallpaperReady': '锁屏壁纸就绪',
  'badge.imported': '已导入相册',
  'badge.filesMissing': '本地文件已缺失',

  // Convert
  'convert.button': '生成实况照片',
  'convert.running': '正在无损封装实况照片…',
  'convert.done': '实况照片已生成',
  'convert.modePassthrough': '无损直通',
  'convert.modeReencode': '高保真重编码',
  'convert.result': '{mode} · {frames} 丢帧 · {duration}s',

  // Delivery
  'delivery.photos': '导入系统相册',
  'delivery.photosHint': '通过 iCloud 照片自动同步到 iPhone',
  'delivery.airdrop': '隔空投送 AirDrop 到 iPhone',
  'delivery.airdropHint': '无线直传实况照片，免数据线',
  'delivery.finder': '在访达中显示',
  'delivery.finderHint': '查看 .pvt 实况包 / .heic / .mov',

  // History
  'library.emptyTitle': '暂无转换记录',
  'library.emptyHint': '在实况工作台生成的实况照片会自动归档在这里，方便随时导入相册或隔空投送。',
  'library.goToStudio': '前往实况工作台',
  'library.import': '导入相册',
  'library.finder': '访达',
  'library.delete': '删除',

  // Devices
  'devices.connectedTitle': '已连接的 iPhone / iPad',
  'devices.connectedHint': '实时检测通过 USB 数据线连接的 Apple 设备，无线同步无需连接数据线。',
  'devices.openPhotos': '打开照片 App',
  'devices.none': '未检测到 USB iPhone',
  'devices.notConnected': '未连接 USB iPhone',
  'devices.connectedName': '已连接 {name}',
  'devices.connectedCount': '已连接 {count} 台 iPhone',
  'devices.emptyTitle': '未检测到通过 USB 连接的 iPhone',
  'devices.emptyHint': '无需连接数据线也可通过「导入系统相册 + iCloud」或「隔空投送 AirDrop」无损同步到 iPhone。',
  'devices.checkAgain': '重新检测',

  // Sync channels
  'channels.title': '3 种无损同步到 iPhone 的方式',
  'channels.hint': 'iOS 17+ 锁屏实况壁纸要求保持完整的实况元数据与帧率，以下通道均支持 100% 原画质同步。',
  'channels.photosBadge': '推荐 · 自动同步',
  'channels.photosTitle': 'PhotoKit + iCloud 照片',
  'channels.photosText': '通过原生 PhotoKit 将配对的 HEIC 与 MOV 作为单张实况照片写入 macOS 照片库。只要登录同一 Apple ID 并开启 iCloud 照片，几秒内即无损同步至 iPhone。',
  'channels.airdropBadge': '无线直传',
  'channels.airdropTitle': '隔空投送 AirDrop',
  'channels.airdropText': '无需开启 iCloud，直接唤起 macOS 原生共享表单，将 .pvt 实况包投送到身边的 iPhone，接收后自动识别为可设为锁屏壁纸的实况照片。',
  'channels.exportBadge': '本地归档',
  'channels.exportTitle': '.pvt 实况包导出',
  'channels.exportText': '同时保留 Apple 标准 .pvt 实况包与配对 .heic / .mov 文件，可在访达中拖入照片 App、备份至外置硬盘或分享给其他 Mac。',

  // Drag overlay
  'drag.title': '松开以载入视频',
  'drag.hint': '将自动检测帧率、HDR 与 iOS 锁屏实况壁纸合规性',

  // Shortcuts
  'shortcuts.title': '快捷键',
  'shortcuts.view': '查看快捷键',
  'shortcuts.dialog': '快捷键一览',
  'shortcuts.close': '关闭',
  'shortcuts.openVideo': '打开视频文件',
  'shortcuts.importPhotos': '导入系统相册（同步 iPhone）',
  'shortcuts.refreshDevices': '刷新 USB iPhone 设备',
  'shortcuts.toggle': '显示 / 隐藏快捷键',

  // Messages
  'toast.loaded': '已载入 {name}',
  'toast.recommendedApplied': '已应用 iOS 锁屏推荐区间',
  'toast.converted': '实况照片已生成，可一键同步到 iPhone',
  'toast.imported': '已导入系统照片库',
  'toast.airdropOpened': '已打开隔空投送 AirDrop',
  'toast.recordDeleted': '已删除该条历史记录',
  'toast.devicesFound': '已检测到 {count} 台 Apple 设备',
  'toast.devicesNone': '未检测到 USB 连接的 iPhone（可直接使用 iCloud 或 AirDrop 无线同步）',
  'toast.needVideo': '请先选择或拖入视频文件 (⌘O)',
  'toast.needLivePhotoImport': '请先生成实况照片 (⌘E)，再导入系统相册',
  'toast.needLivePhotoAirdrop': '请先生成实况照片 (⌘E)，再隔空投送 AirDrop',
  'toast.openingPhotos': '正在打开 macOS 照片 App',

  // Errors
  'error.openVideo': '打开视频失败：{error}',
  'error.readVideo': '解析视频失败：{error}',
  'error.extractFrame': '提取封面帧失败：{error}',
  'error.convert': '生成实况照片失败：{error}',
  'error.import': '导入相册失败：{error}',
  'error.airdrop': '唤起 AirDrop 失败：{error}',
  'error.finder': '无法在访达中显示：{error}',
  'error.deleteRecord': '删除记录失败：{error}',
  'error.loadHistory': '读取历史记录失败：{error}',
  'error.detectDevices': '检测设备失败：{error}',
  'error.openPhotos': '无法打开照片 App：{error}',

  // Causes, keyed by the error code from Rust and Swift. Shown as {error} in the messages above
  'problem.file_missing': '找不到该文件，可能已被移动或删除',
  'problem.no_video': '文件中没有视频画面',
  'problem.read_failed': '视频无法完整读取，文件可能已损坏',
  'problem.write_failed': '无法写入实况照片（{detail}）',
  'problem.frame_failed': '无法读取该时间点的画面',
  'problem.photos_denied': '没有照片权限。请在「系统设置 > 隐私与安全性 > 照片」中允许 LivePhoto Studio',
  'problem.photos_failed': '照片 App 未能添加（{detail}）',
  'problem.airdrop_unavailable': '请确认 Mac 已开启 Wi-Fi 与蓝牙',
  'problem.storage_failed': '无法保存文件（{detail}）',
  'problem.history_damaged': '历史记录文件已损坏，原文件保留在 {detail}',
  'problem.usb_failed': '无法读取 USB 设备信息',
  'problem.internal': '发生意外错误',

  // Results reported by the Swift bridge, keyed by outcome.channel
  'outcome.photos_icloud': '已作为原生实况照片写入 macOS 照片图库，开启 iCloud 照片后将自动原画同步至 iPhone。',
  'outcome.airdrop': '已唤起隔空投送（AirDrop），请在弹窗中选择你的 iPhone 接收实况照片。',
  'outcome.finder': '已在访达中显示',

  // Wallpaper report from wallpaper.rs, keyed by check id and status
  'readiness.perfect': '完全符合 iPhone 锁屏实况壁纸规范 · 0 丢帧 100% 原画质',
  'readiness.ready': '符合锁屏壁纸基本规范，可导出为实况照片',
  'readiness.notReady': '建议先将片段时长调整至 1.5s–3.0s 之间以确保锁屏动态可用',
  'check.duration.pass.label': '时长区间',
  'check.duration.pass.detail': '{duration}s（处于 iOS 锁屏壁纸最佳区间 1.5s–3.0s）',
  'check.duration.warn.label': '时长区间',
  'check.duration.warn.detail': '{duration}s（建议调整至 1.5s–3.0s 以获得最高锁屏识别率）',
  'check.duration.fail.label': '时长区间',
  'check.duration.fail.detail': '{duration}s（超出推荐范围，iOS 锁屏可能拒绝开启动态效果）',
  'check.codec.pass.label': '无损透传编码',
  'check.codec.pass.detail': '{codec}（支持 0 丢帧原流透传，100% 原始画质）',
  'check.codec.warn.label': '编码转换',
  'check.codec.warn.detail': '{codec}（将自动高码率 HEVC 转码以确保 iPhone 识别）',
  'check.fps.pass.label': '帧率连续性',
  'check.fps.pass.detail': '{fps} fps（满足锁屏光流连续性要求）',
  'check.fps.warn.label': '帧率连续性',
  'check.fps.warn.detail': '{fps} fps（低于 24fps，锁屏动态可能不够顺滑）',
  'check.keyframe.pass.label': '封面关键帧对齐',
  'check.keyframe.pass.detail': '位于片段第 {offset}s（将精准抽取同帧 HEIC 并写入 still-image-time）',
  'check.keyframe.fail.label': '封面关键帧对齐',
  'check.keyframe.fail.detail': '封面时间点超出当前截取区间，请重新选择',
});
