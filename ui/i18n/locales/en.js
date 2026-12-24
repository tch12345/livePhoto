I18n.register('en', 'English', {
  // Navigation
  'nav.main': 'Main navigation',
  'nav.language': 'Language',
  'nav.workspace': 'Workspace',
  'app.tagline': 'Lossless Live Photo studio',
  'view.studio': 'Studio',
  'view.library': 'History',
  'view.devices': 'iPhone Sync',

  // Title bar
  'title.search': 'Search history…',
  'title.devicePill': 'View iPhone connection and sync options',
  'title.changeVideo': 'Change Video',
  'title.refreshDevices': 'Refresh Devices',

  // Empty studio
  'empty.dropzone': 'Drop a video here or click to choose one',
  'empty.title': 'Drop in a video to make a lossless Live Photo',
  'empty.description': 'Uses AVFoundation passthrough to keep the original quality and HDR color with 0 dropped frames, and sets the length and cover frame for iOS 17+ Lock Screen wallpapers.',
  'empty.chooseVideo': 'Choose Video',
  'empty.pickerTitle': 'Choose a video',
  'empty.pickerFilter': 'Videos',
  'empty.formats': 'Supported formats',

  // Preview
  'preview.mode': 'Preview mode',
  'preview.original': 'Original',
  'preview.lockScreen': 'iPhone Lock Screen',
  'preview.alt': 'Cover frame preview',
  'preview.loading': 'Extracting cover frame…',

  // Timeline
  'timeline.start': 'Start',
  'timeline.liveDuration': 'Live Photo length',
  'timeline.duration': 'Length',
  'timeline.coverFrame': 'Cover frame',
  'timeline.idealLength': 'Ideal for Lock Screen',
  'timeline.suggestedLength': '1.5–3.0s suggested',
  'timeline.applyRecommended': 'Use Recommended Range',
  'timeline.dragClip': 'Drag to move the start',
  'timeline.dragStart': 'Drag to adjust the start',
  'timeline.dragEnd': 'Drag to adjust the length (1.5–3.0s is best)',
  'timeline.dragCover': 'Drag to choose the cover frame (still photo)',
  'timeline.hint': 'Green marks the ideal 1.5–3.0s for iOS Lock Screen wallpapers · Gold marks the cover frame',

  // Inspector
  'inspector.label': 'Details and compatibility',
  'inspector.specs': 'Video Details',
  'inspector.resolution': 'Resolution',
  'inspector.frameRate': 'Frame rate',
  'inspector.codec': 'Codec',
  'inspector.fileSize': 'File size',
  'inspector.wallpaperCheck': 'iOS Lock Screen Wallpaper Check',
  'inspector.analyzing': 'Analyzing video…',
  'inspector.score': '{score}/100',
  'inspector.passthrough': 'Lossless passthrough',
  'inspector.passthroughHint': 'Keeps the original stream: 0 dropped frames, no recompression',

  // Badges
  'badge.passthrough': '0-drop passthrough',
  'badge.needsReencode': 'Needs re-encoding',
  'badge.reencoded': 'Re-encoded',
  'badge.wallpaperReady': 'Wallpaper ready',
  'badge.imported': 'In Photos',
  'badge.filesMissing': 'Files missing',

  // Convert
  'convert.button': 'Create Live Photo',
  'convert.running': 'Creating Live Photo…',
  'convert.done': 'Live Photo created',
  'convert.modePassthrough': 'Lossless passthrough',
  'convert.modeReencode': 'High-quality re-encode',
  'convert.result': '{mode} · {frames} dropped frames · {duration}s',

  // Delivery
  'delivery.photos': 'Add to Photos',
  'delivery.photosHint': 'Syncs to your iPhone through iCloud Photos',
  'delivery.airdrop': 'AirDrop to iPhone',
  'delivery.airdropHint': 'Send the Live Photo wirelessly, no cable needed',
  'delivery.finder': 'Show in Finder',
  'delivery.finderHint': 'View the .pvt package, .heic and .mov',

  // History
  'library.emptyTitle': 'No Live Photos yet',
  'library.emptyHint': 'Live Photos you create in the Studio are kept here, ready to add to Photos or AirDrop.',
  'library.goToStudio': 'Go to Studio',
  'library.import': 'Add to Photos',
  'library.finder': 'Finder',
  'library.delete': 'Delete',

  // Devices
  'devices.connectedTitle': 'Connected iPhone / iPad',
  'devices.connectedHint': 'Shows Apple devices connected by USB. Wireless sync does not need a cable.',
  'devices.openPhotos': 'Open Photos',
  'devices.none': 'No USB iPhone detected',
  'devices.notConnected': 'No USB iPhone connected',
  'devices.connectedName': '{name} connected',
  'devices.connectedCount': { one: '{count} iPhone connected', other: '{count} iPhones connected' },
  'devices.emptyTitle': 'No iPhone connected by USB',
  'devices.emptyHint': 'You can still sync losslessly without a cable, using Add to Photos with iCloud, or AirDrop.',
  'devices.checkAgain': 'Check Again',

  // Sync channels
  'channels.title': '3 lossless ways to sync to iPhone',
  'channels.hint': 'iOS 17+ Lock Screen wallpapers need the full Live Photo metadata and frame rate. Each option below keeps 100% of the original quality.',
  'channels.photosBadge': 'Recommended · Automatic',
  'channels.photosTitle': 'PhotoKit + iCloud Photos',
  'channels.photosText': 'Adds the paired HEIC and MOV to your Mac\'s photo library as one Live Photo. With the same Apple ID and iCloud Photos turned on, it syncs losslessly to your iPhone within seconds.',
  'channels.airdropBadge': 'Wireless',
  'channels.airdropTitle': 'AirDrop',
  'channels.airdropText': 'No iCloud needed. Opens the macOS share sheet and sends the .pvt package to a nearby iPhone, where it arrives as a Live Photo you can set as a Lock Screen wallpaper.',
  'channels.exportBadge': 'Local copy',
  'channels.exportTitle': '.pvt package export',
  'channels.exportText': 'Keeps the Apple .pvt package along with the paired .heic / .mov files. Drag them into Photos from Finder, back them up to an external drive, or share them with another Mac.',

  // Drag overlay
  'drag.title': 'Release to load the video',
  'drag.hint': 'Frame rate, HDR and iOS Lock Screen compatibility are checked automatically',

  // Shortcuts
  'shortcuts.title': 'Shortcuts',
  'shortcuts.view': 'View shortcuts',
  'shortcuts.dialog': 'Keyboard shortcuts',
  'shortcuts.close': 'Close',
  'shortcuts.openVideo': 'Open a video',
  'shortcuts.importPhotos': 'Add to Photos (syncs to iPhone)',
  'shortcuts.refreshDevices': 'Refresh USB iPhone devices',
  'shortcuts.toggle': 'Show or hide shortcuts',

  // Messages
  'toast.loaded': 'Loaded {name}',
  'toast.recommendedApplied': 'Recommended Lock Screen range applied',
  'toast.converted': 'Live Photo created and ready to sync to your iPhone',
  'toast.imported': 'Added to Photos',
  'toast.airdropOpened': 'AirDrop opened',
  'toast.recordDeleted': 'History entry deleted',
  'toast.devicesFound': { one: 'Found {count} Apple device', other: 'Found {count} Apple devices' },
  'toast.devicesNone': 'No iPhone connected by USB (you can still sync with iCloud or AirDrop)',
  'toast.needVideo': 'Choose or drop in a video first (⌘O)',
  'toast.needLivePhotoImport': 'Create a Live Photo first (⌘E), then add it to Photos',
  'toast.needLivePhotoAirdrop': 'Create a Live Photo first (⌘E), then use AirDrop',
  'toast.openingPhotos': 'Opening Photos',

  // Errors
  'error.openVideo': 'Could not open the video: {error}',
  'error.readVideo': 'Could not read the video: {error}',
  'error.extractFrame': 'Could not extract the cover frame: {error}',
  'error.convert': 'Could not create the Live Photo: {error}',
  'error.import': 'Could not add to Photos: {error}',
  'error.airdrop': 'Could not open AirDrop: {error}',
  'error.finder': 'Could not show in Finder: {error}',
  'error.deleteRecord': 'Could not delete the entry: {error}',
  'error.loadHistory': 'Could not load the history: {error}',
  'error.detectDevices': 'Could not check for devices: {error}',
  'error.openPhotos': 'Could not open Photos: {error}',

  // Causes, keyed by the error code from Rust and Swift. Shown as {error} in the messages above
  'problem.file_missing': 'The file is missing. It may have been moved or deleted',
  'problem.no_video': 'The file has no video in it',
  'problem.read_failed': 'The video could not be read completely. It may be damaged',
  'problem.write_failed': 'The Live Photo could not be written ({detail})',
  'problem.frame_failed': 'The frame at this time could not be read',
  'problem.photos_denied': 'No access to Photos. Allow LivePhoto Studio in System Settings > Privacy & Security > Photos',
  'problem.photos_failed': 'Photos could not add it ({detail})',
  'problem.airdrop_unavailable': 'Check that Wi-Fi and Bluetooth are on',
  'problem.storage_failed': 'The files could not be saved ({detail})',
  'problem.history_damaged': 'The history file was damaged. The old file was kept at {detail}',
  'problem.usb_failed': 'USB devices could not be read',
  'problem.internal': 'Something unexpected went wrong',

  // Results reported by the Swift bridge, keyed by outcome.channel
  'outcome.photos_icloud': 'Added to your Mac\'s photo library as a Live Photo. With iCloud Photos on, it syncs to your iPhone at original quality.',
  'outcome.airdrop': 'AirDrop is open. Choose your iPhone in the window to send the Live Photo.',
  'outcome.finder': 'Shown in Finder',

  // Wallpaper report from wallpaper.rs, keyed by check id and status
  'readiness.perfect': 'Meets every iPhone Lock Screen wallpaper check · 0 dropped frames, 100% original quality',
  'readiness.ready': 'Meets the basic Lock Screen wallpaper checks and can be exported',
  'readiness.notReady': 'Adjust the clip to 1.5–3.0s first so motion works on the Lock Screen',
  'check.duration.pass.label': 'Length',
  'check.duration.pass.detail': '{duration}s (within the ideal 1.5–3.0s for iOS Lock Screen wallpapers)',
  'check.duration.warn.label': 'Length',
  'check.duration.warn.detail': '{duration}s (1.5–3.0s is more likely to work on the Lock Screen)',
  'check.duration.fail.label': 'Length',
  'check.duration.fail.detail': '{duration}s (outside the recommended range; iOS may refuse to play motion)',
  'check.codec.pass.label': 'Lossless passthrough',
  'check.codec.pass.detail': '{codec} (supports 0-drop passthrough at 100% original quality)',
  'check.codec.warn.label': 'Re-encoding',
  'check.codec.warn.detail': '{codec} (will be converted to high-bitrate HEVC so iPhone can read it)',
  'check.fps.pass.label': 'Frame rate',
  'check.fps.pass.detail': '{fps} fps (smooth enough for Lock Screen motion)',
  'check.fps.warn.label': 'Frame rate',
  'check.fps.warn.detail': '{fps} fps (below 24 fps; Lock Screen motion may not be smooth)',
  'check.keyframe.pass.label': 'Cover frame position',
  'check.keyframe.pass.detail': '{offset}s into the clip (this exact frame becomes the HEIC cover and still-image-time)',
  'check.keyframe.fail.label': 'Cover frame position',
  'check.keyframe.fail.detail': 'The cover frame is outside the selected clip. Choose another one.',
});
