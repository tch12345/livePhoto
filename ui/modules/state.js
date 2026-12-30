/* ==========================================================================
   LivePhoto Studio — Core state, constants, DOM references, Tauri IPC bridge, and shared utilities.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = (window.LP = window.LP || {});
  const VIEWS = ['studio', 'batch', 'library', 'audit', 'devices'];

  const DEVICE_POLL_MS = 4000;

  // Same shape as `ClipEdit::CANVAS` in models.rs, so the preview shows what will be exported.
  const PHONE_SHAPE = 884 / 1920;
  const MAX_ZOOM = 3;
  // About how many frames before the main frame the Lock Screen plays. Apple does not document it.
  const LOCK_SCREEN_LEAD_FRAMES = 14;
  const WAKE_FPS = 24;
  const WAKE_DEFAULT_TARGET_SEC = 2.3;
  const WAKE_WINDOW_SEC = LOCK_SCREEN_LEAD_FRAMES / WAKE_FPS;
  const WAKE_MAX_SOURCE_SEC = 15.0;
  const NO_EDIT = Object.freeze({ zoom: 1, offsetX: 0, offsetY: 0, blurredBackground: true, settle: 0, wakeFit: 'off', wakeTargetSec: WAKE_DEFAULT_TARGET_SEC, motionCurve: 'ease_out', playback: 'forward', quarterTurns: 0, mirrored: false });

  const VIDEO_EXTENSIONS = new Set(['mov', 'mp4', 'm4v']);

  // =========================================================================
  // Tauri v2 IPC Bridge with Graceful Mock Fallback
  // =========================================================================

  const isTauri = () => Boolean(window.__TAURI__?.core?.invoke);

  async function invokeCommand(cmd, args = {}) {
    if (isTauri()) {
      return window.__TAURI__.core.invoke(cmd, args);
    }
    mockCommand ??= window.createMockBackend(state);
    return mockCommand(cmd, args);
  }

  let mockCommand = null;

  const FILMSTRIP_FRAMES = 12;
  const FULL_PANEL = Object.freeze({ zoom: 1, offsetX: 0, offsetY: 0, coverSec: null, quarterTurns: 0, mirrored: false });
  const newPanels = () => [FULL_PANEL, FULL_PANEL, FULL_PANEL];

  // =========================================================================
  // Application State
  // =========================================================================

  const state = {
    view: 'studio',
    platform: { os: 'macos', has_adb: false, icloud_photos_dir: null },
    metadata: null,
    readiness: null,
    motion: null,
    motionScanning: false,
    motionUnmeasured: false, // the scan ended without a result
    motionReqId: 0,
    /** The user chose "Keep original video" for this video, so nothing may switch it off. */
    keepOriginalChosen: false,
    startSec: 0,
    durationSec: 2.4,
    keyframeSec: 1.2,
    losslessPassthrough: true,
    mute: false,
    keepInfo: true, // date, place and camera of the video
    hasInfo: false,
    previewMode: 'original', // 'original' | 'iphone' | 'ipad'
    lockscreenMode: false,
    loopPreview: false,
    playId: 0, // counts up at every start and stop, so an older playback knows that it is over
    dockTab: 'timeline',
    activeFramingPreset: null,
    collageSlots: [null, null], // Video 2 & Video 3: { path, name, thumbUrl, width, height }
    collageLayout: 'rows', // 'rows' | 'columns'
    collagePanels: newPanels(), // framing of the main video, Video 2 and Video 3
    activeCollageSlot: 0,
    fullscreenOpen: false,
    fullscreenHudVisible: true,
    auditReport: null,
    auditLoading: false,
    auditThumbReqId: 0,
    toolRunning: false,
    filmstripId: 0,
    waveformId: 0,
    waveform: [],
    timelineZoom: 1,
    /** Where the zoomed track starts, null to begin around the clip. */
    timelineStart: null,
    safeAreaGuides: false,
    comparingOriginal: false,
    rawPreviewUrl: null,
    turnedPreviewUrl: null,
    hoverReqId: 0,
    hoverCache: new Map(),
    newerVersion: null,
    edit: { ...NO_EDIT },
    isConverting: false,
    isFindingMoment: false,
    playbackMovie: null,
    playing: null, // the video on the stage, and where the clip begins in it
    lastResult: null,
    lastResultReady: false,
    lastResultScore: null,
    history: [],
    historyQuery: '',
    /** Ids of the Live Photos chosen to be sent together; null when nothing is being chosen. */
    historyPicked: null,
    thumbnails: new Map(), // history ID -> data URL, or null when it could not be read
    settings: null,
    cache: null,
    isClearingCache: false,
    devices: [],
    frameReqId: 0,
    iphoneVideos: [],
    isLoadingIphoneVideos: false,
    pullingVideoId: null,
    permissionStatus: null,
    permissionBypassed: false,
    evalReqId: 0,
    autoAdjustSnapshot: null,
    autoAdjustChanges: [],
    transferMode: null,
    transferAndroidPath: null,
    transferInfo: null,
    transferDownloads: 0,
    uploadFilesCount: 0,
    transferHandledUpload: false,
    transferPollTimer: null,
  };

  // =========================================================================
  // DOM References
  // =========================================================================

  const $ = (id) => document.getElementById(id);

  const dom = {
    languageSelect: $('language-select'),
    navItems: document.querySelectorAll('.nav-item'),
    navHistoryCount: $('nav-history-count'),
    navDeviceDot: $('nav-device-dot'),

    viewTitle: $('view-title'),
    titleFilePill: $('title-file-pill'),
    librarySearchWrap: $('library-search-wrap'),
    librarySearchInput: $('library-search-input'),
    titleActionClose: $('title-action-close'),
    titleActionOpen: $('title-action-open'),
    titleActionRefresh: $('title-action-refresh'),

    views: {
      studio: $('view-studio'),
      batch: $('view-batch'),
      library: $('view-library'),
      audit: $('view-audit'),
      devices: $('view-devices'),
    },

    studioEmpty: $('studio-empty'),
    studioDropzone: $('studio-dropzone'),
    btnEmptyOpen: $('btn-empty-open'),
    btnEmptyUploadPhone: $('btn-empty-upload-phone'),
    btnEmptyBatch: $('btn-empty-batch'),
    btnEmptyFolder: $('btn-empty-folder'),
    navBatch: $('nav-batch'),
    navBatchCount: $('nav-batch-count'),
    batchList: $('batch-list'),
    batchSummary: $('batch-summary'),
    batchProgress: $('batch-progress'),
    batchProgressFill: $('batch-progress-fill'),
    batchOptions: $('batch-options'),
    batchMute: $('batch-mute'),
    batchKeepInfo: $('batch-keep-info'),
    btnBatchClear: $('btn-batch-clear'),
    btnBatchAdd: $('btn-batch-add'),
    btnBatchPhotos: $('btn-batch-photos'),
    btnBatchSend: $('btn-batch-send'),
    btnBatchRun: $('btn-batch-run'),
    folderNameSelect: $('folder-name-select'),
    toggleUpdates: $('toggle-updates'),
    btnCheckUpdate: $('btn-check-update'),
    btnEmptyIosToAndroid: $('btn-empty-ios-to-android'),
    btnEmptyAndroidToIos: $('btn-empty-android-to-ios'),
    studioWorkspace: $('studio-workspace'),

    stageTimecode: $('stage-timecode'),
    btnModeOriginal: $('btn-mode-original'),
    btnModeLockscreen: $('btn-mode-lockscreen'),
    btnModeIpad: $('btn-mode-ipad'),
    btnModeFoldable: $('btn-mode-foldable'),
    btnFullscreenInspect: $('btn-fullscreen-inspect'),
    previewMediaWrap: $('preview-media-wrap'),
    previewImage: $('preview-image'),
    previewBackdrop: $('preview-backdrop'),
    previewVideo: $('preview-video'),
    collageStage: $('collage-stage'),
    wakeShade: $('wake-shade'),
    btnLoopPreview: $('btn-loop-preview'),
    curveDot: $('curve-dot'),
    curveButtons: document.querySelectorAll('[data-curve]'),
    btnTurn: $('btn-turn'),
    btnMirror: $('btn-mirror'),
    playbackRow: $('playback-row'),
    playbackButtons: document.querySelectorAll('[data-playback]'),
    btnPlayPreview: $('btn-play-preview'),
    previewLoading: $('preview-loading'),
    lockscreenOverlay: $('lockscreen-overlay'),
    lockscreenSafeArea: $('lockscreen-safe-area'),
    btnSafeArea: $('btn-safe-area'),
    btnCompareOriginal: $('btn-compare-original'),
    timelineHoverPip: $('timeline-hover-pip'),
    timelineHoverImg: $('timeline-hover-img'),
    timelineHoverTime: $('timeline-hover-time'),
    lsDate: $('ls-date'),
    lsTime: $('ls-time'),

    valStartSec: $('val-start-sec'),
    valDurationSec: $('val-duration-sec'),
    valKeyframeSec: $('val-keyframe-sec'),
    valRulerStart: $('val-ruler-start'),
    valTotalDuration: $('val-total-duration'),
    btnTimelineZoom: $('btn-timeline-zoom'),
    btnApplyRecommended: $('btn-apply-recommended'),
    btnBestMoment: $('btn-best-moment'),
    btnUndo: $('btn-undo'),
    btnRedo: $('btn-redo'),

    timelineTrack: $('timeline-track'),
    timelineWaveform: $('timeline-waveform'),
    filmstrip: $('filmstrip'),
    timelineClip: $('timeline-clip'),
    handleStart: $('handle-start'),
    handleEnd: $('handle-end'),
    handleKeyframe: $('handle-keyframe'),
    rangeStart: $('range-start'),
    rangeDuration: $('range-duration'),
    rangeKeyframe: $('range-keyframe'),
    clipLockBand: $('clip-lock-band'),
    btnFramePrev: $('btn-frame-prev'),
    btnFrameNext: $('btn-frame-next'),
    btnFramePick: $('btn-frame-pick'),

    specResolution: $('spec-resolution'),
    specFps: $('spec-fps'),
    specCodec: $('spec-codec'),
    specSize: $('spec-size'),

    verdict: $('verdict'),
    verdictIcon: $('verdict-icon'),
    verdictTitle: $('verdict-title'),
    verdictScore: $('verdict-score'),
    verdictReason: $('verdict-reason'),
    verdictProblems: $('verdict-problems'),
    verdictPassedLabel: $('verdict-passed-label'),
    verdictPassedList: $('verdict-passed-list'),
    btnFixWallpaper: $('btn-fix-wallpaper'),
    outputNote: $('output-note'),
    specLine: $('spec-line'),
    collageDeck: $('collage-deck'),
    screenFitCategories: $('screen-fit-categories'),
    btnFitForIphone: $('btn-fit-for-iphone'),
    autofixSummary: $('autofix-summary'),
    autofixList: $('autofix-list'),
    btnAutofixReset: $('btn-autofix-reset'),

    btnAdjustReset: $('btn-adjust-reset'),
    dockTabs: document.querySelectorAll('[data-dock-tab]'),
    dockPanes: document.querySelectorAll('[data-dock-pane]'),
    dockCollageBadge: $('dock-collage-badge'),
    collageThumb0: $('collage-thumb-0'),
    collageName0: $('collage-name-0'),
    collageSlot1: $('collage-slot-1'),
    collageThumb1: $('collage-thumb-1'),
    collageName1: $('collage-name-1'),
    btnCollagePick1: $('btn-collage-pick-1'),
    btnCollageRemove1: $('btn-collage-remove-1'),
    collageSlot2: $('collage-slot-2'),
    collageThumb2: $('collage-thumb-2'),
    collageName2: $('collage-name-2'),
    btnCollagePick2: $('btn-collage-pick-2'),
    btnCollageRemove2: $('btn-collage-remove-2'),
    btnCollageClear: $('btn-collage-clear'),
    dockFramingTop: $('dock-framing-top'),
    fitButtons: $('fit-buttons'),
    turnButtons: $('turn-buttons'),
    collageLayout: $('collage-layout'),
    btnCollageRows: $('btn-collage-rows'),
    btnCollageColumns: $('btn-collage-columns'),
    collageCards: [0, 1, 2].map((slot) => $(`collage-slot-${slot}`)),
    collageTags: [0, 1, 2].map((slot) => $(`collage-tag-${slot}`)),
    collageSelects: [0, 1, 2].map((slot) => $(`btn-collage-select-${slot}`)),
    collageFraming: $('collage-framing'),
    collageEditing: $('collage-editing'),
    btnPanelCoverPrev: $('btn-panel-cover-prev'),
    rangePanelCover: $('range-panel-cover'),
    btnPanelCoverNext: $('btn-panel-cover-next'),
    valPanelCover: $('val-panel-cover'),
    rangePanelZoom: $('range-panel-zoom'),
    valPanelZoom: $('val-panel-zoom'),
    btnPanelReset: $('btn-panel-reset'),
    timelineCollageBar: $('timeline-collage-bar'),
    tlCollageSlots: [0, 1, 2].map((slot) => $(`btn-tl-slot-${slot}`)),
    btnTlCoverPrev: $('btn-tl-cover-prev'),
    rangeTlCover: $('range-tl-cover'),
    btnTlCoverNext: $('btn-tl-cover-next'),
    valTlCover: $('val-tl-cover'),
    framingPresetButtons: document.querySelectorAll('[data-frame-preset]'),
    btnAdjustFill: $('btn-adjust-fill'),
    btnAdjustFit: $('btn-adjust-fit'),
    rangeZoom: $('range-zoom'),
    valZoom: $('val-zoom'),
    adjustBackgroundRow: $('adjust-background-row'),
    btnBackgroundBlur: $('btn-background-blur'),
    btnBackgroundBlack: $('btn-background-black'),
    rangeSettle: $('range-settle'),
    valSettle: $('val-settle'),
    wakeFitButtons: document.querySelectorAll('[data-wake-fit]'),
    wakeTargetRow: $('wake-target-row'),
    wakeNote: $('wake-note'),
    rangeWakeTarget: $('range-wake-target'),
    valWakeTarget: $('val-wake-target'),
    valFitWake: $('val-fit-wake'),
    motionXyPad: $('motion-xy-pad'),
    xypadReadout: $('xypad-readout'),
    xypadSafeZone: $('xypad-safe-zone'),
    xypadCurvePath: $('xypad-curve-path'),
    xypadCrossX: $('xypad-cross-x'),
    xypadCrossY: $('xypad-cross-y'),
    xypadPuck: $('xypad-puck'),
    btnXypadOriginal: $('btn-xypad-original'),
    btnXypadSmooth: $('btn-xypad-smooth'),
    btnXypadCinema: $('btn-xypad-cinema'),

    togglePassthrough: $('toggle-passthrough'),
    muteRow: $('mute-row'),
    toggleMute: $('toggle-mute'),
    keepInfoRow: $('keep-info-row'),
    toggleKeepInfo: $('toggle-keep-info'),
    btnConvert: $('btn-convert'),
    btnConvertLabel: $('btn-convert-label'),

    deliverySection: $('delivery-section'),
    resultMeta: $('result-meta'),
    resultWarning: $('result-warning'),
    btnSendPhone: $('btn-send-phone'),
    btnAuditResult: $('btn-audit-result'),
    btnSendBluetooth: $('btn-send-bluetooth'),
    btnCopyIcloud: $('btn-copy-icloud'),
    btnPushAndroid: $('btn-push-android'),
    btnExportAndroid: $('btn-export-android'),
    btnImportPhotos: $('btn-import-photos'),
    btnAirdrop: $('btn-airdrop'),
    btnRevealFinder: $('btn-reveal-finder'),
    revealFinderTitle: $('reveal-finder-title'),

    libraryEmpty: $('library-empty'),
    libraryList: $('library-list'),
    libraryBar: $('library-bar'),
    btnLibraryPick: $('btn-library-pick'),
    btnLibrarySend: $('btn-library-send'),
    btnLibraryGotoStudio: $('btn-library-goto-studio'),

    btnAuditPick: $('btn-audit-pick'),
    btnAuditEmptyPick: $('btn-audit-empty-pick'),
    btnAuditLatest: $('btn-audit-latest'),
    btnAuditFix: $('btn-audit-fix'),
    btnAuditCopy: $('btn-audit-copy'),
    auditEmpty: $('audit-empty'),
    auditLoading: $('audit-loading'),
    auditReport: $('audit-report'),
    btnAuditEmptyLatest: $('btn-audit-empty-latest'),
    auditVerdictCard: $('audit-verdict-card'),
    auditVerdictIcon: $('audit-verdict-icon'),
    auditVerdictTitle: $('audit-verdict-title'),
    auditScore: $('audit-score'),
    auditPairCards: $('audit-pair-cards'),
    auditProblems: $('audit-problems'),
    auditTools: $('audit-tools'),
    btnNewCover: $('btn-new-cover'),
    auditPassed: $('audit-passed'),
    auditPassedLabel: $('audit-passed-label'),
    auditPassedList: $('audit-passed-list'),
    auditFileName: $('audit-file-name'),
    auditMetricsGrid: $('audit-metrics-grid'),
    auditDumpPre: $('audit-dump-pre'),

    fullscreenModal: $('fullscreen-modal'),
    btnFsPlay: $('btn-fs-play'),
    fsTimecode: $('fs-timecode'),
    fsVerdictPill: $('fs-verdict-pill'),
    btnFsOriginal: $('btn-fs-original'),
    btnFsLockscreen: $('btn-fs-lockscreen'),
    btnFsIpad: $('btn-fs-ipad'),
    btnFsFoldable: $('btn-fs-foldable'),
    btnFsToggleHud: $('btn-fs-toggle-hud'),
    btnFsClose: $('btn-fs-close'),
    fsMediaWrap: $('fs-media-wrap'),
    fsBackdrop: $('fs-backdrop'),
    fsImage: $('fs-image'),
    fsVideo: $('fs-video'),
    fsCollageStage: $('fs-collage-stage'),
    fsLockscreenOverlay: $('fs-lockscreen-overlay'),
    fsLsDate: $('fs-ls-date'),
    fsLsTime: $('fs-ls-time'),
    fsHud: $('fs-hud'),
    fsHudSpecs: $('fs-hud-specs'),
    fsHudSummary: $('fs-hud-summary'),

    deviceList: $('device-list'),
    btnDevicesUploadPhone: $('btn-devices-upload-phone'),
    btnOpenPhotosApp: $('btn-open-photos-app'),
    btnOpenImageCapture: $('btn-open-image-capture'),
    labelOpenImageCapture: $('label-open-image-capture'),
    channelsTitle: $('channels-title'),
    btnLoadIphoneVideos: $('btn-load-iphone-videos'),
    btnLoadIphoneVideosLabel: $('btn-load-iphone-videos-label'),
    iphoneVideoList: $('iphone-video-list'),

    permissionGate: $('permission-gate'),
    permissionDesc: $('permission-desc'),
    btnPermAllow: $('btn-perm-allow'),
    btnPermSettings: $('btn-perm-settings'),
    btnPermRecheck: $('btn-perm-recheck'),
    btnPermSkip: $('btn-perm-skip'),

    dragOverlay: $('drag-overlay'),
    btnShortcutsPopover: $('btn-shortcuts-popover'),
    shortcutsModal: $('shortcuts-modal'),
    btnSettings: $('btn-settings'),
    settingsModal: $('settings-modal'),
    btnCloseSettings: $('btn-close-settings'),
    settingsExportPath: $('settings-export-path'),
    btnChooseExport: $('btn-choose-export'),
    btnOpenExport: $('btn-open-export'),
    btnResetExport: $('btn-reset-export'),
    settingsCacheTotal: $('settings-cache-total'),
    settingsCacheImports: $('settings-cache-imports'),
    settingsCacheStaging: $('settings-cache-staging'),
    btnClearCache: $('btn-clear-cache'),
    transferModal: $('transfer-modal'),
    btnCloseTransfer: $('btn-close-transfer'),
    transferTitle: $('transfer-title'),
    transferSubtitle: $('transfer-subtitle'),
    transferQr: $('transfer-qr'),
    transferUrl: $('transfer-url'),
    btnCopyTransferUrl: $('btn-copy-transfer-url'),
    transferStatus: $('transfer-status'),
    transferAndroidActions: $('transfer-android-actions'),
    btnTransferPushAndroid: $('btn-transfer-push-android'),
    btnTransferReveal: $('btn-transfer-reveal'),
    transferTips: $('transfer-tips'),
    btnCloseShortcuts: $('btn-close-shortcuts'),
    toastContainer: $('toast-container'),
  };

  // =========================================================================
  // Utilities
  // =========================================================================

  function escapeHtml(str) {
    return String(str ?? '')
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;')
      .replaceAll("'", '&#39;');
  }

  function formatBytes(bytes) {
    if (!Number.isFinite(bytes) || bytes <= 0) return '—';
    const units = ['B', 'KB', 'MB', 'GB'];
    let val = bytes;
    let idx = 0;
    while (val >= 1024 && idx < units.length - 1) {
      val /= 1024;
      idx += 1;
    }
    return `${val.toFixed(idx >= 2 ? 1 : 0)} ${units[idx]}`;
  }

  function formatTimecode(sec) {
    const safe = Math.max(0, Number(sec) || 0);
    const mins = Math.floor(safe / 60);
    const rem = safe - mins * 60;
    const whole = Math.floor(rem);
    const hundredths = Math.floor((rem - whole) * 100);
    return `${String(mins).padStart(2, '0')}:${String(whole).padStart(2, '0')}.${String(hundredths).padStart(2, '0')}`;
  }

  function clamp(val, min, max) {
    return Math.min(Math.max(val, min), max);
  }

  function round2(val) {
    return Math.round(val * 100) / 100;
  }

  /** The main frame needs more than two decimals: a 60 fps frame lasts 0.017 s. */
  function round3(val) {
    return Math.round(val * 1000) / 1000;
  }

  function debounce(fn, delayMs) {
    let timer = null;
    return (...args) => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => fn(...args), delayMs);
    };
  }

  /** Turns { code, detail } from a Tauri command into a sentence in the current language. */
  function describeError(err) {
    console.error(err);
    const key = `problem.${err?.code}`;
    return I18n.has(key) ? t(key, { detail: err.detail }) : String(err?.message ?? err);
  }

  function showToast(message, type = 'info') {
    const el = document.createElement('div');
    el.className = `toast ${type}`;
    el.innerHTML = `<span class="toast-dot"></span><span>${escapeHtml(message)}</span>`;
    dom.toastContainer.appendChild(el);

    setTimeout(() => {
      el.classList.add('exiting');
      setTimeout(() => el.remove(), 220);
    }, 2800);
  }

  function updateLockScreenClock() {
    const now = new Date();
    const dateText = I18n.formatDate(now, { weekday: 'long', month: 'long', day: 'numeric' });
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    const timeText = `${hh}:${mm}`;
    dom.lsDate.textContent = dateText;
    dom.lsTime.textContent = timeText;
    if (dom.fsLsDate) dom.fsLsDate.textContent = dateText;
    if (dom.fsLsTime) dom.fsLsTime.textContent = timeText;
  }

  /** Start offset so a looping collage video lands on `coverSec` at `clipCover` while playing continuously. */
  Object.assign(LP, {
    VIEWS, DEVICE_POLL_MS, PHONE_SHAPE, MAX_ZOOM, LOCK_SCREEN_LEAD_FRAMES, WAKE_FPS,
    WAKE_DEFAULT_TARGET_SEC, WAKE_WINDOW_SEC, WAKE_MAX_SOURCE_SEC, NO_EDIT, VIDEO_EXTENSIONS,
    isTauri, invokeCommand, FILMSTRIP_FRAMES, FULL_PANEL, newPanels, state, dom, escapeHtml,
    formatBytes, formatTimecode, clamp, round2, round3, debounce, describeError, showToast,
    updateLockScreenClock,
  });
})();
