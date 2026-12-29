/* ==========================================================================
   LivePhoto Studio — Frontend Controller (Vanilla ES2022, Zero Build Step)
   Integrates with Tauri v2 IPC + graceful browser mock fallback.
   ========================================================================== */

(() => {
  'use strict';

  const { t } = I18n;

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
  const FULL_PANEL = Object.freeze({ zoom: 1, offsetX: 0, offsetY: 0 });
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
    lastResult: null,
    lastResultReady: false,
    lastResultScore: null,
    history: [],
    historyQuery: '',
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
    collageLayout: $('collage-layout'),
    btnCollageRows: $('btn-collage-rows'),
    btnCollageColumns: $('btn-collage-columns'),
    collageCards: [0, 1, 2].map((slot) => $(`collage-slot-${slot}`)),
    collageTags: [0, 1, 2].map((slot) => $(`collage-tag-${slot}`)),
    collageSelects: [0, 1, 2].map((slot) => $(`btn-collage-select-${slot}`)),
    collageFraming: $('collage-framing'),
    collageEditing: $('collage-editing'),
    rangePanelZoom: $('range-panel-zoom'),
    valPanelZoom: $('val-panel-zoom'),
    btnPanelReset: $('btn-panel-reset'),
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

  // =========================================================================
  // Navigation & Top Bar Contextual Disclosure
  // =========================================================================

  function switchView(viewName) {
    if (!VIEWS.includes(viewName)) return;
    state.view = viewName;

    dom.navItems.forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.view === viewName);
    });

    Object.entries(dom.views).forEach(([key, section]) => {
      const isTarget = key === viewName;
      section.hidden = !isTarget;
      section.classList.toggle('active', isTarget);
    });

    dom.viewTitle.textContent = t(`view.${viewName}`);
    updateTitleBarActions();
    renderBatch();

    if (viewName === 'library') {
      loadHistory();
    } else if (viewName === 'audit') {
      updateAuditToolbar();
    } else if (viewName === 'devices') {
      refreshDevices(false);
    }
  }

  function updateTitleBarActions() {
    const hasVideo = Boolean(state.metadata);

    dom.titleFilePill.hidden = !(state.view === 'studio' && hasVideo);
    if (hasVideo) {
      dom.titleFilePill.textContent = state.metadata.file_name;
      dom.titleFilePill.title = state.metadata.path;
    }

    dom.librarySearchWrap.hidden = state.view !== 'library';
    if (dom.titleActionClose) dom.titleActionClose.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionOpen.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionRefresh.hidden = state.view !== 'devices';
    renderUndo();
  }

  function closeCurrentVideo() {
    if (!state.metadata) return;
    closeFullscreenInspect();
    stopPreviewPlayback();
    state.metadata = null;
    state.readiness = null;
    state.motion = null;
    state.motionScanning = false;
    state.lastResult = null;
    state.lastResultReady = false;
    state.lastResultScore = null;
    state.autoAdjustSnapshot = null;
    state.autoAdjustChanges = [];
    state.activeFramingPreset = null;
    resetCollage();
    state.edit = { ...NO_EDIT };
    dom.previewImage.removeAttribute('src');
    dom.previewBackdrop.removeAttribute('src');
    dom.previewVideo.removeAttribute('src');
    if (dom.collageStage) {
      dom.collageStage.hidden = true;
      dom.collageStage.innerHTML = '';
    }
    dom.deliverySection.hidden = true;
    dom.studioWorkspace.hidden = true;
    dom.studioEmpty.hidden = false;
    updateTitleBarActions();
    showToast(t('toast.videoClosed'), 'info');
  }

  function setDockTab(tabName) {
    const next = ['timeline', 'framing', 'curve'].includes(tabName) ? tabName : 'timeline';
    state.dockTab = next;
    dom.dockTabs?.forEach((btn) => {
      const active = btn.dataset.dockTab === next;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    });
    dom.dockPanes?.forEach((pane) => {
      const active = pane.dataset.dockPane === next;
      pane.hidden = !active;
      pane.classList.toggle('active', active);
    });
    if (next === 'curve') {
      renderMotionXYPad();
    }
    renderBestMoment();
    updateRecommendedButtonVisibility();
  }

  function activeCollagePaths() {
    return state.collageSlots.filter(Boolean).map((s) => s.path);
  }

  function resetCollage() {
    state.collageSlots = [null, null];
    state.collagePanels = newPanels();
    state.activeCollageSlot = 0;
  }

  /** The videos on screen, in order: 0 is the main video, 1 and 2 are the added ones. */
  function filledCollageSlots() {
    return [0, 1, 2].filter((slot) => slot === 0 || state.collageSlots[slot - 1]);
  }

  /** Where a video is on the screen. With two videos the second one is at the bottom or on the right. */
  function collageSlotLabel(slot) {
    const filled = filledCollageSlots();
    const last = filled.length === 2 && slot === filled[1];
    const names = state.collageLayout === 'columns'
      ? ['collage.left', 'collage.center', 'collage.right']
      : ['collage.slot1', 'collage.slot2', 'collage.slot3'];
    return t(names[last ? 2 : slot]);
  }

  /** Size of a video at 100% in a panel, where 1 is the panel's width or height. */
  function panelFill(slot, panelWidth, panelHeight) {
    const video = slot === 0 ? state.metadata && shownVideo() : state.collageSlots[slot - 1];
    if (!video?.width || !video?.height) return { width: 1, height: 1 };
    const scale = Math.max(panelWidth / video.width, panelHeight / video.height);
    return { width: (video.width * scale) / panelWidth, height: (video.height * scale) / panelHeight };
  }

  /** Keeps the panel full. The renderers stop at the same place; 1 is the most that Rust accepts. */
  function insidePanel(framing, fill) {
    const roomX = Math.min(1, Math.max(0, fill.width * framing.zoom - 1) / 2);
    const roomY = Math.min(1, Math.max(0, fill.height * framing.zoom - 1) / 2);
    return {
      zoom: framing.zoom,
      offsetX: clamp(framing.offsetX, -roomX, roomX),
      offsetY: clamp(framing.offsetY, -roomY, roomY),
    };
  }

  /** Draws every collage video at its own size and position, the same as the export. */
  function layoutCollagePanels() {
    for (const stage of [dom.collageStage, dom.fsCollageStage]) {
      stage?.querySelectorAll('.collage-panel').forEach((panel) => {
        const slot = Number(panel.dataset.slot);
        panel.classList.toggle('active', slot === state.activeCollageSlot);
        if (!panel.clientWidth || !panel.clientHeight) return;
        const fill = panelFill(slot, panel.clientWidth, panel.clientHeight);
        const { zoom, offsetX, offsetY } = insidePanel(state.collagePanels[slot], fill);
        const [width, height] = [fill.width * zoom, fill.height * zoom];
        for (const picture of panel.children) {
          picture.style.width = `${width * 100}%`;
          picture.style.height = `${height * 100}%`;
          picture.style.left = `${(0.5 + offsetX - width / 2) * 100}%`;
          picture.style.top = `${(0.5 + offsetY - height / 2) * 100}%`;
        }
      });
    }
  }

  function setPanelFraming(slot, change) {
    if (!state.metadata || state.isConverting) return;
    const next = { ...state.collagePanels[slot], ...change };
    next.zoom = clamp(next.zoom, 1, MAX_ZOOM);
    if (Math.abs(next.zoom - 1) < 0.005) next.zoom = 1;
    // The room to move is that of the exported panel, whichever screen the preview shows.
    const count = filledCollageSlots().length;
    const [width, height] = state.collageLayout === 'columns' ? [PHONE_SHAPE / count, 1] : [PHONE_SHAPE, 1 / count];
    state.collagePanels[slot] = insidePanel(next, panelFill(slot, width, height));
    discardLastResult();
    layoutCollagePanels();
    renderCollageFraming();
  }

  function selectCollageSlot(slot) {
    if (!filledCollageSlots().includes(slot)) return;
    state.activeCollageSlot = slot;
    layoutCollagePanels();
    renderCollageFraming();
  }

  function setCollageLayout(layout) {
    if (state.isConverting || state.collageLayout === layout) return;
    state.collageLayout = layout;
    // Another panel shape leaves another amount of room.
    if (activeCollagePaths().length > 0) filledCollageSlots().forEach((slot) => setPanelFraming(slot, {}));
    renderCollageUI();
  }

  /** The selected video: its card, its name and its zoom. */
  function renderCollageFraming() {
    const hasCollage = activeCollagePaths().length > 0;
    const filled = filledCollageSlots();
    const active = state.activeCollageSlot;
    [0, 1, 2].forEach((slot) => {
      const selected = hasCollage && slot === active;
      dom.collageCards[slot]?.classList.toggle('active', selected);
      dom.collageSelects[slot]?.setAttribute('aria-pressed', String(selected));
      if (dom.collageSelects[slot]) dom.collageSelects[slot].disabled = !hasCollage || !filled.includes(slot);
      // With two videos the free card has no place on the screen yet.
      if (dom.collageTags[slot]) {
        dom.collageTags[slot].textContent = hasCollage && !filled.includes(slot) ? '' : collageSlotLabel(slot);
      }
    });
    if (!dom.collageFraming) return;
    dom.collageFraming.hidden = !hasCollage;
    const framing = state.collagePanels[active];
    dom.collageEditing.textContent = t('collage.editing', { name: collageSlotLabel(active) });
    dom.rangePanelZoom.value = String(Math.round(framing.zoom * 100));
    dom.valPanelZoom.textContent = `${Math.round(framing.zoom * 100)}%`;
    dom.btnPanelReset.disabled = framing.zoom === 1 && framing.offsetX === 0 && framing.offsetY === 0;
  }

  function renderCollageStage(container, mainThumbUrl) {
    if (!container) return;
    const slots = filledCollageSlots();
    if (!state.metadata || slots.length === 1) {
      container.hidden = true;
      container.innerHTML = '';
      delete container.dataset.videos;
      return;
    }
    const videos = JSON.stringify(slots.map((slot) => [slot, slot === 0 ? state.metadata.path : state.collageSlots[slot - 1].path]));
    container.hidden = false;
    container.classList.toggle('columns', state.collageLayout === 'columns');
    // Built again only for other videos, so a new cover picture does not interrupt playing or dragging.
    if (container.dataset.videos !== videos) {
      container.dataset.videos = videos;
      container.innerHTML = slots.map((slot) => `
        <div class="collage-panel" data-slot="${slot}">
          <img alt="" draggable="false" />
          <video muted playsinline loop preload="auto" hidden></video>
        </div>
      `).join('');
    }
    container.querySelectorAll('.collage-panel').forEach((panel) => {
      const slot = Number(panel.dataset.slot);
      const src = slot === 0 ? mainThumbUrl || dom.previewImage.src : state.collageSlots[slot - 1].thumbUrl;
      const image = panel.querySelector('img');
      if (src && image.src !== src) image.src = src;
    });
    layoutCollagePanels();
  }

  function renderCollageUI() {
    const extras = activeCollagePaths();
    const hasCollage = extras.length > 0;
    if (dom.dockCollageBadge) {
      dom.dockCollageBadge.hidden = !hasCollage;
      dom.dockCollageBadge.textContent = String(1 + extras.length);
    }
    if (dom.btnCollageClear) dom.btnCollageClear.hidden = !hasCollage;
    if (dom.dockFramingTop) dom.dockFramingTop.inert = hasCollage;
    dom.previewMediaWrap.classList.toggle('has-collage', hasCollage);
    for (const [button, layout] of [[dom.btnCollageRows, 'rows'], [dom.btnCollageColumns, 'columns']]) {
      button?.classList.toggle('active', state.collageLayout === layout);
      button?.setAttribute('aria-pressed', String(state.collageLayout === layout));
    }
    Quiet.autoOpen(dom.collageDeck, hasCollage);
    if (dom.collageName0) {
      dom.collageName0.textContent = state.metadata?.file_name || '—';
    }
    if (dom.collageThumb0) {
      const src = dom.previewImage.src;
      dom.collageThumb0.hidden = !src;
      if (src) dom.collageThumb0.src = src;
    }

    [0, 1].forEach((idx) => {
      const slot = state.collageSlots[idx];
      const slotEl = idx === 0 ? dom.collageSlot1 : dom.collageSlot2;
      const thumbEl = idx === 0 ? dom.collageThumb1 : dom.collageThumb2;
      const nameEl = idx === 0 ? dom.collageName1 : dom.collageName2;
      const pickBtn = idx === 0 ? dom.btnCollagePick1 : dom.btnCollagePick2;
      const removeBtn = idx === 0 ? dom.btnCollageRemove1 : dom.btnCollageRemove2;
      if (!slotEl) return;
      slotEl.classList.toggle('filled', Boolean(slot));
      if (thumbEl) {
        thumbEl.hidden = !slot?.thumbUrl;
        if (slot?.thumbUrl) thumbEl.src = slot.thumbUrl;
      }
      if (nameEl) {
        nameEl.textContent = slot ? slot.name : t(idx === 0 ? 'collage.addSlot2' : 'collage.addSlot3');
      }
      if (pickBtn) {
        pickBtn.textContent = t(slot ? 'collage.replace' : 'collage.pick');
      }
      if (removeBtn) {
        removeBtn.hidden = !slot;
      }
    });

    renderCollageFraming();
    renderCollageStage(dom.collageStage, dom.previewImage.src);
    if (state.fullscreenOpen) {
      renderCollageStage(dom.fsCollageStage, dom.previewImage.src);
    }
  }

  async function pickCollageVideo(slotIdx) {
    if (!state.metadata || state.isConverting) return;
    try {
      const selectedPath = await invokeCommand('pick_video_file', {
        title: t('empty.pickerTitle'),
        filterName: t('empty.pickerFilter'),
      });
      if (!selectedPath) return;
      // Checks that it is a video, gives its size, and lets the preview play it.
      const { metadata } = await invokeCommand('probe_video', { path: selectedPath, collage: true });
      const name = selectedPath.split(/[\\/]/).pop() || 'Video';
      let thumbUrl = '';
      try {
        const frame = await invokeCommand('extract_frame_preview', {
          path: selectedPath,
          timeSec: collageStillSec(metadata.duration_sec),
          maxWidth: 900,
        });
        thumbUrl = frame?.data_url || '';
      } catch (_) {}
      state.collageSlots[slotIdx] = { path: selectedPath, name, thumbUrl, width: metadata.width, height: metadata.height, duration: metadata.duration_sec };
      state.collagePanels[slotIdx + 1] = FULL_PANEL;
      state.activeCollageSlot = slotIdx + 1;
      state.activeFramingPreset = null;
      stopPreviewPlayback();
      discardLastResult();
      if (!state.lockscreenMode) setLockscreenMode(true);
      renderCollageUI();
      renderAdjust();
      debouncedEvaluateWallpaper();
      showToast(t('toast.collageAdded', { name }), 'success');
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  function removeCollageVideo(slotIdx) {
    if (!state.collageSlots[slotIdx]) return;
    state.collageSlots[slotIdx] = null;
    state.collagePanels[slotIdx + 1] = FULL_PANEL;
    state.activeCollageSlot = 0;
    stopPreviewPlayback();
    discardLastResult();
    renderCollageUI();
    renderAdjust();
    debouncedEvaluateWallpaper();
  }

  function clearCollage() {
    if (activeCollagePaths().length === 0) return;
    resetCollage();
    stopPreviewPlayback();
    discardLastResult();
    renderCollageUI();
    renderAdjust();
    debouncedEvaluateWallpaper();
    showToast(t('toast.collageCleared'), 'info');
  }

  // =========================================================================
  // Video Loading, Probing & Preview Extraction
  // =========================================================================

  async function openVideoDialog() {
    try {
      const selectedPath = await invokeCommand('pick_video_file', {
        title: t('empty.pickerTitle'),
        filterName: t('empty.pickerFilter'),
      });
      if (selectedPath) {
        await loadVideoPath(selectedPath);
      }
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  /** Suggests a clip of a longer video. The user can still change it afterwards. */
  async function findBestMoment() {
    const { path } = state.metadata;
    state.isFindingMoment = true;
    renderBestMoment();
    try {
      const found = await invokeCommand('find_best_moment', { path });
      if (state.metadata?.path !== path) return;
      if (!found) {
        showToast(t('timeline.bestMomentNone'), 'info');
        return;
      }
      setTimelineValues({ startSec: found.start_sec, durationSec: found.duration_sec, keyframeSec: round3(found.keyframe_sec) }, true);
      showToast(t('timeline.bestMomentFound', { start: found.start_sec.toFixed(1) }), 'success');
    } catch (err) {
      showToast(t('error.readVideo', { error: describeError(err) }), 'error');
    } finally {
      state.isFindingMoment = false;
      renderBestMoment();
    }
  }

  function renderBestMoment() {
    // A video hardly longer than the clip leaves nothing to choose.
    dom.btnBestMoment.hidden = state.dockTab !== 'timeline' || !(state.metadata?.duration_sec > 3.5);
    dom.btnBestMoment.disabled = state.isFindingMoment;
    dom.btnBestMoment.textContent = t(state.isFindingMoment ? 'timeline.bestMomentSearching' : 'timeline.bestMoment');
  }

  /** What a newly opened video starts with: the recommended clip, and whether it can be copied. */
  function startingClip({ metadata, readiness }) {
    const total = Math.max(0.5, Number(metadata.duration_sec) || 0.5);
    const start = clamp(Number(readiness?.recommended_start_sec) || 0, 0, Math.max(0, total - 0.5));
    const longest = Math.min(3.0, total - start);
    const duration = clamp(Number(readiness?.recommended_duration_sec) || Math.min(2.4, total), Math.min(0.5, total), Math.max(0.5, longest));
    const keyframe = clamp(Number(readiness?.recommended_keyframe_sec) || start + duration * 0.5, start, start + duration);
    return {
      start: round2(start),
      duration: round2(duration),
      keyframe: round2(keyframe),
      lossless: Boolean(metadata.is_passthrough_compatible)
        && !readiness.checks.some((check) => ['resize', 'autofix', 'lighter'].includes(check.id)),
    };
  }

  async function loadVideoPath(path) {
    if (!path) return;
    if (state.view !== 'studio') {
      switchView('studio');
    }

    try {
      dom.previewLoading.hidden = false;
      const response = await invokeCommand('probe_video', { path });
      const { metadata, readiness } = response;

      stopPreviewPlayback();
      state.metadata = metadata;
      state.readiness = readiness;
      state.motion = null;
      state.motionScanning = false;
      state.motionUnmeasured = false;
      state.keepOriginalChosen = false;
      state.mute = false;
      state.keepInfo = true;
      state.hasInfo = Boolean(response.has_date || response.has_place);
      state.lastResult = null;
      state.lastResultReady = false;
      state.lastResultScore = null;
      state.autoAdjustSnapshot = null;
      state.autoAdjustChanges = [];
      state.activeFramingPreset = null;
      state.waveform = [];
      state.timelineZoom = 1;
      state.comparingOriginal = false;
      state.rawPreviewUrl = null;
      state.turnedPreviewUrl = null;
      state.hoverCache.clear();
      if (dom.timelineHoverPip) dom.timelineHoverPip.hidden = true;
      resetCollage();
      // Too large or outside 24–60 fps: auto-adjusted unless the user asks to keep the original.
      const clip = startingClip(response);
      state.losslessPassthrough = clip.lossless;
      state.edit = { ...NO_EDIT, settle: Number(response.starting_settle) || 0 };

      state.startSec = clip.start;
      state.durationSec = clip.duration;
      state.keyframeSec = clip.keyframe;

      dom.studioEmpty.hidden = true;
      dom.studioWorkspace.hidden = false;
      dom.deliverySection.hidden = true;

      updateTitleBarActions();
      renderSourceSpecs();
      renderReadiness();
      renderAdjust();
      syncTimelineUI();
      debouncedAnalyzeMotion();
      if (isEdited()) debouncedEvaluateWallpaper();
      syncTimelineUI();
      undoSteps.reset(currentStep());
      renderUndo();
      loadFilmstrip();
      loadWaveform();
      await requestFramePreview(state.keyframeSec);

    } catch (err) {
      dom.previewLoading.hidden = true;
      showToast(t('error.readVideo', { error: describeError(err) }), 'error');
    }
  }

  /** Small frames of the whole video behind the timeline. They appear one by one and never hold anything up. */
  async function loadFilmstrip() {
    const { path, duration_sec: total } = state.metadata;
    const strip = ++state.filmstripId;
    const frames = Array.from({ length: FILMSTRIP_FRAMES }, () => {
      const image = new Image();
      image.alt = '';
      image.draggable = false;
      return image;
    });
    const inner = document.createElement('div');
    inner.className = 'filmstrip-inner';
    dom.filmstrip.replaceChildren();
    const isCurrent = () => state.metadata?.path === path && strip === state.filmstripId;
    for (const [index, image] of frames.entries()) {
      try {
        const timeSec = ((index + 0.5) / FILMSTRIP_FRAMES) * total;
        const { data_url: found } = await invokeCommand('extract_frame_preview', { path, timeSec, maxWidth: 160 });
        const url = await turnPicture(found);
        if (!isCurrent()) return;
        image.src = url;
        // Until its own frame is ready, a place shows the latest one, so the strip is never empty.
        for (const later of frames.slice(index + 1)) later.src = url;
        if (index === 0) {
          inner.replaceChildren(...frames);
          dom.filmstrip.replaceChildren(inner);
          syncTimelineUI();
        }
      } catch (err) {
        console.error(err); // the timeline works without pictures
        if (!isCurrent()) return;
      }
    }
  }

  /** Lightweight mono peak envelope rendered beneath the filmstrip. */
  async function loadWaveform() {
    const m = state.metadata;
    const req = ++state.waveformId;
    state.waveform = [];
    renderWaveform();
    if (!m?.has_audio) return;
    try {
      const peaks = await invokeCommand('get_audio_waveform', { path: m.path, buckets: 140 });
      if (state.metadata?.path !== m.path || req !== state.waveformId) return;
      state.waveform = Array.isArray(peaks) ? peaks : [];
      renderWaveform();
    } catch (err) {
      console.error(err); // the timeline works without a waveform
    }
  }

  function renderWaveform() {
    const canvas = dom.timelineWaveform;
    if (!canvas) return;
    const peaks = state.waveform;
    const show = Boolean(state.metadata?.has_audio && !state.mute && peaks.length > 0);
    canvas.hidden = !show;
    if (!show) return;

    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const width = Math.max(120, Math.round(canvas.clientWidth || dom.timelineTrack.clientWidth || 320));
    const height = 20;
    if (canvas.width !== width * dpr || canvas.height !== height * dpr) {
      canvas.width = width * dpr;
      canvas.height = height * dpr;
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const win = timelineWindow();
    const styles = getComputedStyle(document.documentElement);
    const accent = styles.getPropertyValue('--accent').trim() || '#0A84FF';
    const gold = styles.getPropertyValue('--gold').trim() || '#FFD60A';
    const muted = styles.getPropertyValue('--text-tertiary').trim() || 'rgba(142,142,147,0.45)';

    const startIdx = Math.floor((win.start / win.total) * peaks.length);
    const endIdx = Math.max(startIdx + 1, Math.ceil((win.end / win.total) * peaks.length));
    const visible = peaks.slice(startIdx, endIdx);
    const barStep = width / Math.max(1, visible.length);
    const barWidth = Math.max(1.2, barStep * 0.62);
    const clipEnd = state.startSec + state.durationSec;

    for (let i = 0; i < visible.length; i += 1) {
      const t = win.start + ((i + 0.5) / visible.length) * win.len;
      const amp = clamp(Number(visible[i]) || 0, 0, 1);
      const barH = Math.max(2, amp * (height - 4));
      const x = i * barStep + (barStep - barWidth) / 2;
      const y = (height - barH) / 2;
      ctx.fillStyle = t >= state.startSec && t <= clipEnd ? accent : muted;
      ctx.globalAlpha = t >= state.startSec && t <= clipEnd ? 0.82 : 0.35;
      ctx.fillRect(x, y, barWidth, barH);
    }
    const keyX = ((state.keyframeSec - win.start) / win.len) * width;
    if (keyX >= 0 && keyX <= width) {
      ctx.globalAlpha = 0.9;
      ctx.fillStyle = gold;
      ctx.fillRect(keyX - 0.75, 1, 1.5, height - 2);
    }
    ctx.globalAlpha = 1;
  }

  async function requestFramePreview(timeSec) {
    if (!state.metadata) return;
    const reqId = ++state.frameReqId;
    dom.previewLoading.hidden = false;

    try {
      const res = await invokeCommand('extract_frame_preview', {
        path: state.metadata.path,
        timeSec: shownMoment(timeSec),
        maxWidth: 1200,
      });
      const picture = await turnPicture(res.data_url);
      if (reqId !== state.frameReqId) return;

      state.rawPreviewUrl = res.data_url;
      state.turnedPreviewUrl = picture;
      refreshCollageStills(reqId);
      if (!state.comparingOriginal) {
        dom.previewImage.src = picture;
        dom.previewBackdrop.src = picture;
      }
      dom.stageTimecode.textContent = formatTimecode(playback() === 'forward' ? res.actual_time_sec ?? timeSec : timeSec);
      renderCollageUI();
      if (state.fullscreenOpen) syncFullscreenPreview();
    } catch (err) {
      if (reqId === state.frameReqId) {
        showToast(t('error.extractFrame', { error: describeError(err) }), 'error');
      }
    } finally {
      if (reqId === state.frameReqId) {
        dom.previewLoading.hidden = true;
      }
    }
  }

  /** The moment of an added video that the export shows with the main frame. It starts again when it is shorter. */
  function collageStillSec(duration) {
    return Math.max(0, state.keyframeSec - state.startSec) % Math.max(0.1, duration || Infinity);
  }

  /** The added videos stand still on the same frame as in the export. */
  async function refreshCollageStills(reqId) {
    await Promise.all(state.collageSlots.map(async (slot) => {
      if (!slot) return;
      const timeSec = collageStillSec(slot.duration);
      try {
        const frame = await invokeCommand('extract_frame_preview', { path: slot.path, timeSec, maxWidth: 900 });
        if (reqId === state.frameReqId) slot.thumbUrl = frame.data_url;
      } catch (err) {
        console.error(err); // the earlier picture stays
      }
    }));
    if (reqId === state.frameReqId && activeCollagePaths().length > 0) renderCollageUI();
  }

  /** The videos to play: the collage, or only the main one. */
  async function previewPlayers(toVideoEnd) {
    const panels = dom.collageStage.hidden ? [] : [...dom.collageStage.querySelectorAll('.collage-panel')];
    if (panels.length === 0) {
      const clip = toVideoEnd ? { path: state.metadata.path, start: state.startSec } : await clipToPlay();
      return [{ video: dom.previewVideo, ...clip }];
    }
    const main = toVideoEnd ? { path: state.metadata.path, start: state.startSec } : await clipToPlay();
    return panels.map((panel) => {
      const slot = Number(panel.dataset.slot);
      const clip = slot === 0 ? main : { path: state.collageSlots[slot - 1].path, start: 0 };
      return { video: panel.querySelector('video'), ...clip };
    });
  }

  function stopPreviewPlayback() {
    state.playId += 1;
    for (const video of [dom.previewVideo, ...dom.collageStage.querySelectorAll('video')]) {
      video.pause();
      video.hidden = true;
      video.classList.remove('fading-out');
    }
    dom.wakeShade.classList.remove('dark');
    dom.curveDot.hidden = true;
    dom.btnPlayPreview.classList.remove('playing');
    renderPickButton();
  }

  /** How long to play, counted from the start of the clip. */
  function previewLength(toVideoEnd) {
    if (toVideoEnd) return state.metadata.duration_sec - 0.05 - state.startSec;
    return state.previewMode === 'original' ? state.durationSec : state.keyframeSec - state.startSec;
  }

  const pause = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

  function videoEvent(video, name) {
    return new Promise((resolve, reject) => {
      const done = (event) => {
        video.removeEventListener(name, done);
        video.removeEventListener('error', done);
        if (event.type === 'error') reject(video.error || new Error('video'));
        else resolve();
      };
      video.addEventListener(name, done);
      video.addEventListener('error', done);
    });
  }

  /** Ready to show the picture at `timeSec`, or an error when the video cannot be read. */
  async function seekVideo(video, timeSec) {
    if (video.error) throw video.error;
    if (video.readyState === 0) await videoEvent(video, 'loadedmetadata');
    if (Math.abs(video.currentTime - timeSec) < 0.005 && video.readyState >= 2) return;
    const seeked = videoEvent(video, 'seeked');
    video.currentTime = timeSec;
    await seeked;
  }

  /**
   * Plays the selected clip with its motion curve. "Original" plays all of it, like a Live Photo. The Lock
   * Screen views wake from black, play up to the main frame and fade onto it, as a wallpaper does.
   * `toVideoEnd` keeps playing at normal speed, to choose a main frame.
   */
  async function playPreview({ toVideoEnd = false } = {}) {
    if (!state.metadata || !isTauri()) return;
    if (dom.btnPlayPreview.classList.contains('playing')) {
      stopPreviewPlayback();
      return;
    }
    stopPreviewPlayback(); // starts from a clean state
    const id = state.playId;
    const over = () => id !== state.playId;
    dom.btnPlayPreview.classList.add('playing');
    renderPickButton();
    try {
      do {
        await playOnce(over, toVideoEnd);
        if (!over() && state.loopPreview && !toVideoEnd) await pause(900);
      } while (!over() && state.loopPreview && !toVideoEnd);
      if (!over()) stopPreviewPlayback();
    } catch (err) {
      if (over()) return; // stopped while it was starting
      console.error(err);
      stopPreviewPlayback();
      showToast(t('error.playPreview'), 'error');
    }
  }

  async function playOnce(over, toVideoEnd) {
    const wakes = state.previewMode !== 'original' && !toVideoEnd;
    const players = await previewPlayers(toVideoEnd);
    if (over()) return;
    const baked = Boolean(players[0]?.baked);
    const outFps = Math.max(1, writtenFps() || 30);
    const wakeTarget = wakeTargetSec();
    const wakeCoverFrame = Math.max(LOCK_SCREEN_LEAD_FRAMES, Math.round(wakeTarget * WAKE_FPS) - 2);
    const bakedCover = wakeFitMode() === 'wake'
      ? (wakeCoverFrame / WAKE_FPS)
      : clamp((state.keyframeSec - state.startSec) / wakeTimeScale(), 0.05, wakeOutputDuration());
    const length = baked
      ? (wakes ? bakedCover : wakeOutputDuration())
      : previewLength(toVideoEnd);
    const lockWindow = wakes
      ? (baked
        ? Math.min(LOCK_SCREEN_LEAD_FRAMES / WAKE_FPS, Math.max(0.05, length))
        : Math.min(LOCK_SCREEN_LEAD_FRAMES / outFps, Math.max(0.05, length)))
      : length;
    const wakeStartOffset = wakes ? Math.max(0, length - lockWindow) : 0;
    const rate = (offset) => {
      if (toVideoEnd) return 1;
      if (baked && !wakes) return 1;
      if (!wakes) return settleRate(offset);
      // Simulates iPhone Lock Screen waking on ~14 frames before the cover over ~1.15s with gentle ease-out.
      // When `baked`, the 960px movie already has WakeFit + MotionCurve rendered, so playbackRate stays <= 1x (zero 4K choke).
      const u = clamp((offset - wakeStartOffset) / Math.max(0.05, lockWindow), 0, 1);
      const baseRate = lockWindow / 1.15;
      const iosEase = 1.3 - 0.85 * u;
      const curveFactor = !baked && state.edit.settle > 0.001 ? curveSpeed(state.edit.motionCurve, state.edit.settle, u) : 1;
      return clamp(baseRate * iosEase * curveFactor, 0.12, 4);
    };
    if (wakes) dom.wakeShade.classList.add('dark');
    await Promise.all(players.map(async ({ video, path, start }, idx) => {
      const src = window.__TAURI__.core.convertFileSrc(path);
      if (video.src !== src) video.src = src;
      const seekAt = idx === 0 ? start + wakeStartOffset : wakeStartOffset;
      await seekVideo(video, seekAt);
    }));
    if (over()) return;
    for (const { video } of players) {
      video.classList.remove('fading-out');
      video.hidden = false;
      video.playbackRate = rate(wakeStartOffset);
    }
    if (wakes) {
      dom.wakeShade.getBoundingClientRect(); // black is drawn before it fades
      dom.wakeShade.classList.remove('dark');
      await pause(160);
      if (over()) return;
    }
    await Promise.all(players.map(({ video }) => video.play()));

    const main = players[0].video;
    const played = () => main.currentTime - players[0].start;
    await new Promise((resolve) => {
      const watch = () => {
        if (over() || main.ended || played() >= length) {
          resolve();
          return;
        }
        const now = rate(played());
        for (const { video } of players) video.playbackRate = now;
        if (!toVideoEnd) showCurveDot(played());
        requestAnimationFrame(watch);
      };
      watch();
    });
    if (over()) return;
    for (const { video } of players) video.pause();
    if (!wakes) return;
    showCurveDot(state.keyframeSec - state.startSec);
    for (const { video } of players) video.classList.add('fading-out');
    await pause(220);
    if (over()) return;
    for (const { video } of players) video.hidden = true;
  }

  /** Shows a changed motion on the Lock Screen at once, from the start. */
  function replayMotion() {
    if (!state.metadata || state.isConverting) return;
    if (state.previewMode === 'original') setLockscreenMode(true);
    stopPreviewPlayback();
    playPreview();
  }

  function setLoopPreview(on) {
    state.loopPreview = on;
    dom.btnLoopPreview.setAttribute('aria-pressed', String(on));
    if (on && !dom.btnPlayPreview.classList.contains('playing')) playPreview();
  }

  const debouncedFramePreview = debounce((timeSec) => {
    requestFramePreview(timeSec);
  }, 110);

  /** Called after every change of the clip or the picture. */
  function debouncedEvaluateWallpaper() {
    evaluateSoon();
    keepStepSoon();
  }

  const evaluateSoon = debounce(async () => {
    if (!state.metadata) return;
    const reqId = ++state.evalReqId;
    try {
      const readiness = await invokeCommand('evaluate_wallpaper', {
        metadata: shownVideo(),
        startSec: state.startSec,
        durationSec: state.durationSec,
        keyframeSec: state.keyframeSec,
        edited: isEdited(),
        framed: isFramed(),
        keepOriginal: state.losslessPassthrough,
        wakeFit: wakeFitMode(),
        wakeTargetSec: wakeTargetSec(),
      });
      if (reqId !== state.evalReqId) return;
      state.readiness = readiness;
      renderReadiness();
      updateRecommendedButtonVisibility();
    } catch (err) {
      // Non-fatal during scrubbing
      console.warn('evaluate_wallpaper failed:', err);
    }
  }, 90);

  const debouncedAnalyzeMotion = debounce(async () => {
    if (!state.metadata) return;
    const reqId = ++state.motionReqId;
    const path = state.metadata.path;
    const startSec = state.startSec;
    const durationSec = state.durationSec;
    state.motionScanning = true;
    state.motionUnmeasured = false;
    renderReadiness();
    try {
      const analysis = await invokeCommand('analyze_clip_motion', {
        path,
        startSec,
        durationSec,
      });
      if (reqId !== state.motionReqId) return;
      state.motionScanning = false;
      state.motion = analysis && analysis.total_frames > 0 ? analysis : null;
      state.motionUnmeasured = !state.motion;
      // Repeated frames make the picture stutter. They are left out unless the user asked for the original.
      if (canSmooth() && state.losslessPassthrough && !state.keepOriginalChosen && !isEdited()) {
        state.losslessPassthrough = false;
        dom.togglePassthrough.checked = false;
        debouncedEvaluateWallpaper();
      }
      renderReadiness();
    } catch (err) {
      if (reqId !== state.motionReqId) return;
      state.motionScanning = false;
      state.motion = null;
      state.motionUnmeasured = true;
      console.warn('analyze_clip_motion failed:', err);
      renderReadiness();
    }
  }, 320);

  // =========================================================================
  // Render Studio Inspector & Timeline
  // =========================================================================

  function renderSourceSpecs() {
    const m = state.metadata;
    if (!m) return;

    dom.specResolution.textContent = `${m.width} × ${m.height}`;
    dom.specFps.textContent = `${Number(m.fps).toFixed(m.fps % 1 === 0 ? 0 : 2)} fps`;
    dom.specCodec.textContent = m.codec || 'HEVC';
    dom.specSize.textContent = formatBytes(m.file_size_bytes);

    dom.specLine.textContent = [dom.specResolution.textContent, dom.specFps.textContent, m.is_hdr ? 'HDR' : '']
      .filter(Boolean).join(' · ');
    renderOutputNote();
  }

  /** Leaving out repeated frames would turn this clip's motion warning into a better result. */
  function canSmooth(motion = state.motion) {
    return Boolean(motion?.smoothed) && motion.status !== 'pass' && motion.smoothed.status !== motion.status;
  }

  /** The motion after repeated frames are left out, or null when the export keeps them. */
  function smoothedMotion() {
    const encoded = !state.losslessPassthrough || isEdited();
    return encoded ? state.motion?.smoothed ?? null : null;
  }

  /** Frame rate of the video that will be exported. */
  function outputFps() {
    const planned = Number(state.readiness?.output_fps ?? state.metadata.fps);
    const smoothed = state.edit.settle > 0 ? null : smoothedMotion();
    return smoothed ? Number(smoothed.fps) : planned;
  }

  function wakeFitMode() {
    const mode = state.edit.wakeFit;
    return mode === 'clip' || mode === 'wake' ? mode : 'off';
  }

  function wakeTargetSec() {
    const raw = Number(state.edit.wakeTargetSec);
    return Number.isFinite(raw) ? clamp(raw, 1.5, 3.0) : WAKE_DEFAULT_TARGET_SEC;
  }

  function wakeTimeScale() {
    const mode = wakeFitMode();
    const target = wakeTargetSec();
    if (mode === 'wake') return Math.max(1, Math.max(0.1, state.keyframeSec - state.startSec) / WAKE_WINDOW_SEC);
    if (mode === 'clip' && state.durationSec > target + 0.01) {
      return state.durationSec / target;
    }
    return 1;
  }

  function wakeOutputDuration() {
    const mode = wakeFitMode();
    const target = wakeTargetSec();
    if (mode === 'wake') return target;
    if (mode === 'clip' && state.durationSec > target + 0.01) return target;
    return state.durationSec;
  }

  /** Frame rate of the finished file. Lock Fit writes 24 fps (widest 14-frame Lock Screen window = 0.58s). */
  function writtenFps() {
    if (wakeFitMode() !== 'off' && (wakeFitMode() === 'wake' || wakeTimeScale() > 1.005)) return WAKE_FPS;
    return state.edit.settle > 0 ? 60 : outputFps();
  }

  /** The only place that says whether the video is copied or encoded. */
  function renderOutputNote() {
    const m = state.metadata;
    if (!m) return;
    const copied = m.is_passthrough_compatible && state.losslessPassthrough && !isEdited();
    dom.outputNote.textContent = copied
      ? t('output.copy')
      : t(m.is_hdr ? 'output.encodeHdr' : 'output.encode', {
          size: `${state.readiness?.output_width ?? shownVideo().width}×${state.readiness?.output_height ?? shownVideo().height}`,
          fps: Math.round(writtenFps()),
        });
    dom.muteRow.hidden = !m.has_audio;
    dom.toggleMute.checked = state.mute;
    dom.keepInfoRow.hidden = !state.hasInfo;
    dom.toggleKeepInfo.checked = state.keepInfo;
  }

  function checkIconSvg(status) {
    if (status === 'pending') {
      return '<svg width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="M4 7h6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';
    }
    if (status === 'pass') {
      return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="8" fill="currentColor" opacity="0.16"/><path d="M6.5 10.2L8.9 12.6L13.7 7.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
    }
    if (status === 'warn') {
      return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><path d="M10 3.2L17.4 16H2.6L10 3.2Z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M10 8V11.5M10 13.8V14" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`;
    }
    return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="7.5" stroke="currentColor" stroke-width="1.6"/><path d="M7.5 7.5L12.5 12.5M12.5 7.5L7.5 12.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`;
  }

  /** Every state of the wallpaper check in one place: the verdict, then only what needs attention.
      Passed checks stay one click away, so all 8 iPhone conditions can always be read. */
  function renderReadiness() {
    if (!state.readiness || !state.metadata) return;
    const r = I18n.describeReadiness(state.readiness, state.metadata, state);
    const measured = state.motion && state.motion.total_frames > 0 ? state.motion : null;
    const judged = smoothedMotion() ?? measured;
    const motion = measured && { ...measured, status: judged.status };
    const score = Math.max(0, r.score - (measured ? judged.penalty : 0));
    const motionFailed = motion?.status === 'fail';
    // The shape ('aspect') belongs to the "Other screens" section and never counts as a problem.
    const hasWarn = r.checks.some((c) => c.id !== 'aspect' && c.status === 'warn') || motion?.status === 'warn';
    const verdict = (!r.ready || motionFailed) ? 'fail' : (score < 85 || hasWarn) ? 'risk' : 'pass';
    const title = verdict === 'fail' ? (r.warning || t('wallpaper.mayNotMove')) : t(`verdict.${verdict}`);
    const rows = lockScreenRows(r, motion);
    const problems = rows.filter((row) => row.status === 'warn' || row.status === 'fail');
    const passed = rows.filter((row) => !problems.includes(row));

    dom.verdict.className = `verdict ${verdict}`;
    dom.verdictIcon.innerHTML = checkIconSvg(verdict === 'risk' ? 'warn' : verdict);
    dom.verdictTitle.textContent = title;
    dom.verdictScore.textContent = t('inspector.score', { score });
    dom.verdictReason.hidden = r.ready;
    dom.verdictReason.textContent = r.ready ? '' : r.summary;
    dom.verdictProblems.hidden = problems.length === 0;
    dom.verdictProblems.innerHTML = problems.map((row) => checkRowHtml(row, true)).join('');
    dom.verdictPassedLabel.textContent = t('verdict.passed', { count: passed.filter((row) => row.status === 'pass').length });
    dom.verdictPassedList.innerHTML = passed.map((row) => checkRowHtml(row, false)).join('');
    dom.btnFixWallpaper.hidden = !wallpaperFix();

    renderScreenFit(r);
    renderAutofixSummary(r);
    renderOutputNote();
    if (state.fullscreenOpen) syncFullscreenHud(verdict, title, r);
    updateRecommendedButtonVisibility();
  }

  /** The 8 iPhone conditions, Android, and any other check that is not passed. */
  function lockScreenRows(r, motion) {
    const found = (...ids) => ids.map((id) => r.checks.find((c) => c.id === id)).find(Boolean);
    const width = r.output_width ?? shownVideo().width;
    const height = r.output_height ?? shownVideo().height;
    const fps = outputFps();
    const offsetSec = Math.max(0, state.keyframeSec - state.startSec);
    const row = (name, check, value) => ({
      label: t(`iosGate.${name}`), status: check?.status ?? 'pass', value, detail: check?.detail ?? '',
    });

    const motionRow = { label: t('iosGate.motion'), status: 'pending', value: t('iosGate.motionScanning'), detail: '' };
    if (motion) {
      motionRow.status = ['pass', 'warn', 'fail'].includes(motion.status) ? motion.status : 'warn';
      motionRow.value = motionRow.status === 'pass' ? t('iosGate.motionOk') : '';
      motionRow.detail = t(`check.motion.${motionRow.status}.detail`, {
        frames: motion.total_frames, frozen: motion.frozen_frames, jumps: motion.jump_spikes,
      });
    } else if (state.motionUnmeasured) {
      motionRow.status = 'warn';
      motionRow.value = t('iosGate.motionUnmeasured');
    }

    const inClip = state.keyframeSec >= state.startSec && state.keyframeSec <= state.startSec + state.durationSec;
    const rows = [
      row('duration', found('duration'), `${state.durationSec.toFixed(2)}s`),
      row('size', found('size'), `${width}×${height}`),
      row('bitrate', found('bitrate'), isCopied(r) ? `${Math.round(sourceMbps())} Mbit/s` : t('iosGate.bitrateSet')),
      row('fps', found('fps'), `${fps.toFixed(fps % 1 === 0 ? 0 : 1)} fps`),
      row('leadin', found('leadin', 'keyframe'), String(Math.max(0, Math.round(offsetSec * Math.max(1, fps))))),
      row('keyframe', found('keyframe'), `+${offsetSec.toFixed(2)}s`),
      motionRow,
      { label: t('iosGate.meta'), status: 'pending', value: t('iosGate.metaPending'), detail: '' },
      { label: t('iosGate.android'), status: state.durationSec >= 0.5 && inClip ? 'pass' : 'fail', value: '', detail: '' },
    ];
    const shown = ['duration', 'size', 'bitrate', 'fps', 'leadin', 'keyframe', 'aspect'];
    for (const check of r.checks) {
      if (check.status !== 'pass' && !shown.includes(check.id)) {
        rows.push({ label: check.label, status: check.status, value: '', detail: check.detail });
      }
    }
    return rows;
  }

  /** Any other clip is encoded, which sets its data rate. */
  function isCopied(r) {
    return r.checks.some((c) => c.id === 'codec' && c.status === 'pass') && !smoothedMotion();
  }

  function sourceMbps() {
    return (Number(state.metadata.file_size_bytes) * 8e-6) / Math.max(0.1, state.metadata.duration_sec);
  }

  function checkRowHtml(row, withDetail) {
    return `
      <li class="check-row ${row.status}">
        <span class="check-icon" aria-hidden="true">${checkIconSvg(row.status)}</span>
        <span class="check-name">${escapeHtml(row.label)}</span>
        <span class="check-value mono">${escapeHtml(row.value)}</span>
        ${withDetail && row.detail ? `<span class="check-detail">${escapeHtml(row.detail)}</span>` : ''}
      </li>
    `;
  }

  function renderScreenFit(r) {
    if (!state.metadata || !dom.screenFitCategories) return;
    const outW = r?.output_width ?? shownVideo().width;
    const outH = r?.output_height ?? shownVideo().height;
    const ratio = outW / Math.max(1, outH);

    // Broad device categories covering phones, landscape tablets, foldables/vertical tablets, and widescreen displays.
    const categories = [
      {
        id: 'iphone',
        title: t('screenFit.catPhone'),
        devices: t('screenFit.catPhoneDevices'),
        targetRatio: PHONE_SHAPE,
      },
      {
        id: 'ipad',
        title: t('screenFit.catTablet'),
        devices: t('screenFit.catTabletDevices'),
        targetRatio: 4 / 3,
      },
      {
        id: 'foldable',
        title: t('screenFit.catFoldable'),
        devices: t('screenFit.catFoldableDevices'),
        targetRatio: 3 / 4,
      },
      {
        id: 'original',
        title: t('screenFit.catWide'),
        devices: t('screenFit.catWideDevices'),
        targetRatio: 16 / 9,
      },
    ];

    dom.screenFitCategories.innerHTML = categories.map((cat) => {
      const mismatch = Math.max(ratio / cat.targetRatio, cat.targetRatio / ratio);
      const isNative = mismatch <= 1.38;
      const isClose = mismatch <= 1.85;
      const badgeText = isNative
        ? t('screenFit.fullFit')
        : isClose ? t('screenFit.minimalCrop') : t('screenFit.cropSides');
      const active = state.previewMode === cat.id;
      return `
        <button class="screen-fit-card ${active ? 'active' : ''}" type="button" data-preview-cat="${cat.id}">
          <div class="screen-fit-top">
            <span class="screen-fit-device">${escapeHtml(cat.title)}</span>
            <span class="screen-fit-value">${escapeHtml(badgeText)}</span>
          </div>
          <div class="screen-fit-detail">${escapeHtml(cat.devices)}</div>
        </button>
      `;
    }).join('');
  }

  /** Computes all adjustments needed to bring a clip to full Lock Screen wallpaper readiness. */
  function wallpaperFix() {
    const r = state.readiness;
    if (!r || !state.metadata) return null;
    const m = state.metadata;
    const hasIssue = (id) => r.checks.some((c) => c.id === id && c.status !== 'pass');
    const needsResize = hasIssue('size');
    const needsLighter = hasIssue('bitrate');
    const needsFps = hasIssue('fps');
    const needsCodec = hasIssue('codec');
    // Never force landscape videos into portrait during Auto-adjust — landscape is native on iPad
    // Lock Screen and plays on iPhone Lock Screen too. Users reframe for iPhone via Target Screen Fit.
    const needsDuration = hasIssue('duration') && m.duration_sec >= 1.5;
    const needsKeyframe = hasIssue('keyframe') || hasIssue('leadin');
    const needsCondense = hasIssue('condense') && wakeFitMode() !== 'off';

    const fix = {
      disablePassthrough: (needsResize || needsLighter || needsFps || needsCodec || (canSmooth() && !isEdited())) && state.losslessPassthrough,
      framePortrait: false,
      startSec: state.startSec,
      durationSec: state.durationSec,
      keyframeSec: state.keyframeSec,
      wakeFit: wakeFitMode(),
      wakeTargetSec: wakeTargetSec(),
    };
    if (needsCondense) {
      // Bring speed safely to <= 4x so iPhone Lock Screen optical flow accepts the clip.
      fix.wakeFit = 'clip';
      fix.wakeTargetSec = 3.0;
      const maxSafeDur = Math.min(m.duration_sec, 3.0 * 4.0);
      if (fix.durationSec > maxSafeDur) {
        fix.durationSec = round2(maxSafeDur);
        fix.startSec = round2(clamp(state.startSec, 0, Math.max(0, m.duration_sec - fix.durationSec)));
      }
    }
    if (needsDuration) {
      fix.durationSec = round2(clamp(r.recommended_duration_sec, 1.5, Math.min(3.0, m.duration_sec)));
      fix.startSec = round2(clamp(state.startSec, 0, Math.max(0, m.duration_sec - fix.durationSec)));
    }
    if (needsKeyframe || fix.keyframeSec < fix.startSec || fix.keyframeSec > fix.startSec + fix.durationSec) {
      fix.keyframeSec = round2(clamp(fix.startSec + fix.durationSec * 0.75, fix.startSec, fix.startSec + fix.durationSec));
    }
    const changesClip = ['startSec', 'durationSec', 'keyframeSec'].some((key) => Math.abs(fix[key] - state[key]) > 0.01);
    const changesWake = fix.wakeFit !== wakeFitMode() || Math.abs(fix.wakeTargetSec - wakeTargetSec()) > 0.01;
    return (fix.disablePassthrough || fix.framePortrait || changesClip || changesWake) ? fix : null;
  }

  function renderAutofixSummary(r) {
    if (!dom.autofixSummary || !state.metadata) return;
    const m = state.metadata;
    const lines = [];
    const seen = new Set();
    const pushLine = (key, params) => {
      const text = t(key, params);
      if (!seen.has(text)) {
        seen.add(text);
        lines.push(text);
      }
    };

    // Report active automatic backend adjustments (even before clicking the button)
    const outFps = outputFps();
    if (smoothedMotion()) pushLine('autofix.changeSmooth');
    if (Math.abs(outFps - m.fps) > 0.5) {
      pushLine('autofix.changeFps', { from: Number(m.fps).toFixed(1), to: outFps.toFixed(1) });
    }
    if (r.checks.some((c) => c.id === 'resize')) {
      pushLine('autofix.changeSize', { from: `${m.width}×${m.height}`, to: `${r.output_width}×${r.output_height}` });
    }
    if (r.checks.some((c) => c.id === 'lighter')) pushLine('autofix.changeLighter');
    for (const change of state.autoAdjustChanges) {
      pushLine(change.key, change.params);
    }

    dom.autofixSummary.hidden = lines.length === 0;
    dom.btnAutofixReset.hidden = !state.autoAdjustSnapshot;
    Quiet.autoOpen(dom.autofixSummary, Boolean(state.autoAdjustSnapshot));
    dom.autofixList.innerHTML = lines.map((line) => `<li>${escapeHtml(line)}</li>`).join('');
  }

  function applyWallpaperFix() {
    const fix = wallpaperFix();
    if (!fix || !state.metadata) return;
    const m = state.metadata;
    if (!state.autoAdjustSnapshot) {
      state.autoAdjustSnapshot = {
        startSec: state.startSec,
        durationSec: state.durationSec,
        keyframeSec: state.keyframeSec,
        losslessPassthrough: state.losslessPassthrough,
        lockscreenMode: state.lockscreenMode,
        edit: { ...state.edit },
      };
    }

    const changes = [...state.autoAdjustChanges];
    const addChange = (key, params) => {
      if (!changes.some((c) => c.key === key)) changes.push({ key, params });
    };

    if (Math.abs(fix.durationSec - state.durationSec) > 0.01) {
      addChange('autofix.changeDuration', { from: state.durationSec.toFixed(2), to: fix.durationSec.toFixed(2) });
    }
    if (Math.abs(fix.keyframeSec - state.keyframeSec) > 0.01) {
      addChange('autofix.changeKeyframe', { to: (fix.keyframeSec - fix.startSec).toFixed(2) });
    }
    if (fix.framePortrait) {
      addChange('autofix.changeAspect', { from: `${m.width}×${m.height}`, to: '884×1920' });
      state.edit = { zoom: fitZoom(), offsetX: 0, offsetY: 0, blurredBackground: true, settle: state.edit.settle, wakeFit: wakeFitMode(), wakeTargetSec: wakeTargetSec(), motionCurve: state.edit.motionCurve, playback: state.edit.playback, quarterTurns: state.edit.quarterTurns, mirrored: state.edit.mirrored };
      state.losslessPassthrough = false;
      dom.togglePassthrough.checked = false;
      setLockscreenMode(true);
      renderSourceSpecs();
    } else if (fix.disablePassthrough) {
      state.losslessPassthrough = false;
      dom.togglePassthrough.checked = false;
      renderSourceSpecs();
    }

    if (fix.wakeFit !== wakeFitMode() || Math.abs(fix.wakeTargetSec - wakeTargetSec()) > 0.01) {
      state.edit = { ...state.edit, wakeFit: fix.wakeFit, wakeTargetSec: fix.wakeTargetSec };
      renderAdjust();
    }

    state.autoAdjustChanges = changes;
    setTimelineValues(fix, true);
    showToast(t('toast.wallpaperFixed'), 'success');
  }

  // =========================================================================
  // Undo and Redo
  // =========================================================================
  const undoSteps = window.createUndo((a, b) => JSON.stringify(a) === JSON.stringify(b));

  function currentStep() {
    return {
      startSec: state.startSec,
      durationSec: state.durationSec,
      keyframeSec: state.keyframeSec,
      losslessPassthrough: state.losslessPassthrough,
      keepOriginalChosen: state.keepOriginalChosen,
      edit: { ...state.edit },
      // The still picture of a video changes with the main frame, so it is not part of a step.
      collageSlots: state.collageSlots.map((slot) => slot && { ...slot, thumbUrl: undefined }),
      collagePanels: state.collagePanels.map((panel) => ({ ...panel })),
      collageLayout: state.collageLayout,
      autoAdjustSnapshot: state.autoAdjustSnapshot,
      autoAdjustChanges: state.autoAdjustChanges,
    };
  }

  /** A drag is one step: it is kept after the finger or the mouse has rested. */
  const keepStepSoon = debounce(keepStep, 450);

  function keepStep() {
    if (!state.metadata) return;
    undoSteps.add(currentStep());
    renderUndo();
  }

  function goToStep(direction) {
    if (!state.metadata || state.isConverting) return;
    keepStep(); // a change that is still waiting
    const step = direction === 'undo' ? undoSteps.undo() : undoSteps.redo();
    if (!step) return;
    const turnedBefore = `${state.edit.quarterTurns} ${state.edit.mirrored}`;
    const shown = new Map(state.collageSlots.filter(Boolean).map((slot) => [slot.path, slot.thumbUrl]));
    Object.assign(state, {
      ...step,
      edit: { ...step.edit },
      collageSlots: step.collageSlots.map((slot) => slot && { ...slot, thumbUrl: shown.get(slot.path) || '' }),
      collagePanels: step.collagePanels.map((panel) => ({ ...panel })),
      activeFramingPreset: null,
      activeCollageSlot: 0,
    });
    dom.togglePassthrough.checked = state.losslessPassthrough;
    if (isEdited() && state.previewMode === 'original') setLockscreenMode(true);
    renderSourceSpecs();
    renderCollageUI();
    renderAdjust();
    setTimelineValues(step, true);
    debouncedAnalyzeMotion();
    if (turnedBefore !== `${state.edit.quarterTurns} ${state.edit.mirrored}`) loadFilmstrip();
    renderUndo();
  }

  function renderUndo() {
    const open = Boolean(state.metadata) && state.view === 'studio';
    dom.btnUndo.hidden = !open;
    dom.btnRedo.hidden = !open;
    dom.btnUndo.disabled = !undoSteps.canUndo;
    dom.btnRedo.disabled = !undoSteps.canRedo;
  }

  function resetWallpaperFix() {
    const snap = state.autoAdjustSnapshot;
    if (!snap) return;
    state.autoAdjustSnapshot = null;
    state.autoAdjustChanges = [];
    state.losslessPassthrough = snap.losslessPassthrough;
    state.keepOriginalChosen = snap.losslessPassthrough;
    state.edit = { ...snap.edit };
    setLockscreenMode(snap.lockscreenMode);
    renderSourceSpecs();
    setTimelineValues({
      startSec: snap.startSec,
      durationSec: snap.durationSec,
      keyframeSec: snap.keyframeSec,
    }, true);
    showToast(t('toast.autofixReset'), 'info');
  }

  function updateRecommendedButtonVisibility() {
    const r = state.readiness;
    if (!r || !state.metadata) {
      dom.btnApplyRecommended.hidden = true;
      return;
    }
    const diff =
      Math.abs(state.startSec - r.recommended_start_sec) > 0.08 ||
      Math.abs(state.durationSec - r.recommended_duration_sec) > 0.08 ||
      Math.abs(state.keyframeSec - r.recommended_keyframe_sec) > 0.08;
    dom.btnApplyRecommended.hidden = !diff || state.dockTab !== 'timeline';
  }

  function timelineWindow(fixed = null) {
    if (fixed) return fixed;
    const total = Math.max(0.5, Number(state.metadata?.duration_sec) || 0.5);
    const zoom = total > 4 ? state.timelineZoom : 1;
    const len = total / zoom;
    const center = state.startSec + state.durationSec / 2;
    const start = clamp(center - len / 2, 0, Math.max(0, total - len));
    return { start, end: start + len, len, total, zoom };
  }

  function syncTimelineUI() {
    renderBestMoment();
    const m = state.metadata;
    if (!m) return;

    const total = Math.max(0.5, Number(m.duration_sec) || 0.5);
    const maxClipDur = Math.min(wakeFitMode() !== 'off' ? WAKE_MAX_SOURCE_SEC : 3.5, total);
    const minClipDur = Math.min(0.8, total);

    state.durationSec = round2(clamp(state.durationSec, minClipDur, maxClipDur));
    state.startSec = round2(clamp(state.startSec, 0, Math.max(0, total - state.durationSec)));
    state.keyframeSec = round3(clamp(state.keyframeSec, state.startSec, state.startSec + state.durationSec));

    const win = timelineWindow();
    const startPct = clamp(((state.startSec - win.start) / win.len) * 100, 0, 100);
    const widthPct = clamp((state.durationSec / win.len) * 100, 1, 100 - startPct);
    const keyPct = clamp(((state.keyframeSec - win.start) / win.len) * 100, 0, 100);

    dom.timelineClip.style.left = `${startPct}%`;
    dom.timelineClip.style.width = `${widthPct}%`;
    dom.filmstrip.style.setProperty('--clip-start', `${startPct}%`);
    dom.filmstrip.style.setProperty('--clip-end', `${startPct + widthPct}%`);
    const inner = dom.filmstrip.querySelector('.filmstrip-inner');
    if (inner) {
      inner.style.width = `${win.zoom * 100}%`;
      inner.style.transform = `translateX(-${(win.start / win.total) * 100}%)`;
    }

    const effDur = wakeOutputDuration();
    const inSweetSpot = effDur >= 1.5 && effDur <= 3.0;
    dom.timelineClip.classList.toggle('sweet-spot', inSweetSpot);
    dom.valDurationSec.classList.toggle('warn', !inSweetSpot);

    dom.handleKeyframe.style.left = `${keyPct}%`;

    const outFps = Math.max(1, writtenFps() || 30);
    const leadSec = wakeFitMode() === 'wake'
      ? Math.max(0, state.keyframeSec - state.startSec)
      : Math.min((LOCK_SCREEN_LEAD_FRAMES / outFps) * wakeTimeScale(), state.keyframeSec - state.startSec);
    dom.clipLockBand.style.left = `${((state.keyframeSec - leadSec - state.startSec) / state.durationSec) * 100}%`;
    dom.clipLockBand.style.width = `${(leadSec / state.durationSec) * 100}%`;

    dom.valStartSec.textContent = `${state.startSec.toFixed(2)}s`;
    dom.valDurationSec.textContent = `${state.durationSec.toFixed(2)}s`;
    dom.valKeyframeSec.textContent = `${state.keyframeSec.toFixed(2)}s`;
    if (dom.valRulerStart) dom.valRulerStart.textContent = `${win.start.toFixed(1)}s`;
    dom.valTotalDuration.textContent = `${win.end.toFixed(1)}s`;
    if (dom.btnTimelineZoom) {
      dom.btnTimelineZoom.hidden = total <= 4;
      dom.btnTimelineZoom.textContent = `${win.zoom}×`;
      dom.btnTimelineZoom.classList.toggle('active', win.zoom > 1);
    }
    dom.stageTimecode.textContent = formatTimecode(state.keyframeSec);
    renderWaveform();

    dom.rangeStart.max = String(round2(Math.max(0, total - state.durationSec)));
    dom.rangeStart.value = String(state.startSec);

    dom.rangeDuration.min = String(round2(minClipDur));
    dom.rangeDuration.max = String(round2(maxClipDur));
    dom.rangeDuration.value = String(state.durationSec);

    // The main frame may be anywhere in the video. The clip follows it.
    dom.rangeKeyframe.min = '0';
    dom.rangeKeyframe.max = String(round2(total));
    dom.rangeKeyframe.value = String(state.keyframeSec);

    renderMotionXYPad();
    renderPickButton();
    updateRecommendedButtonVisibility();
  }

  /** The finished Live Photo no longer matches the settings, so stop offering to send it. */
  function discardLastResult() {
    if (!state.lastResult) return;
    state.lastResult = null;
    dom.deliverySection.hidden = true;
  }

  function setTimelineValues({ startSec, durationSec, keyframeSec }, refreshFrame = false) {
    const windowChanged = (startSec !== undefined && Math.abs(startSec - state.startSec) > 0.01)
      || (durationSec !== undefined && Math.abs(durationSec - state.durationSec) > 0.01);
    if (startSec !== undefined) state.startSec = startSec;
    if (durationSec !== undefined) state.durationSec = durationSec;
    if (keyframeSec !== undefined) state.keyframeSec = keyframeSec;
    stopPreviewPlayback();

    discardLastResult();
    syncTimelineUI();
    debouncedEvaluateWallpaper();
    if (windowChanged) {
      debouncedAnalyzeMotion();
    }
    if (refreshFrame) {
      debouncedFramePreview(state.keyframeSec);
    }
  }

  /** Makes the frame on screen at `sec` the main frame. The clip moves when the frame lies outside it. */
  function setMainFrame(sec) {
    if (!state.metadata) return;
    const fps = Math.max(1, Number(state.metadata.fps) || 30);
    const total = Math.max(0.5, Number(state.metadata.duration_sec) || 0.5);
    const index = Math.floor(clamp(sec, 0, Math.max(0, total - 1 / fps)) * fps + 0.05);
    // Rounded up, so the time lies inside the frame and not just before it.
    const keyframeSec = Math.ceil((index / fps) * 1000) / 1000;
    const values = { keyframeSec };
    if (keyframeSec < state.startSec || keyframeSec > state.startSec + state.durationSec) {
      values.startSec = round2(clamp(keyframeSec - state.durationSec * 0.75, 0, Math.max(0, total - state.durationSec)));
    }
    setTimelineValues(values, true);
  }

  function stepMainFrame(frames) {
    if (!state.metadata) return;
    setMainFrame(state.keyframeSec + frames / Math.max(1, Number(state.metadata.fps) || 30));
  }

  /** First click plays the video from the start of the clip, second click stops there. */
  function pickMainFrame() {
    if (!dom.btnPlayPreview.classList.contains('playing')) {
      playPreview({ toVideoEnd: true });
      return;
    }
    const collagePlaying = dom.previewVideo.hidden;
    const video = collagePlaying ? dom.collageStage?.querySelector('video') : dom.previewVideo;
    if (video) setMainFrame(video.currentTime);
  }

  function renderPickButton() {
    const playing = dom.btnPlayPreview.classList.contains('playing');
    dom.btnFramePick.textContent = t(playing ? 'timeline.pickStop' : 'timeline.pickPlay');
    dom.btnFramePick.classList.toggle('picking', playing);
    // The rest of the video only plays forward and unturned, so it would not look like the clip.
    dom.btnFramePick.disabled = playback() !== 'forward' || isTurned();
  }

  function setupTimelineInteractions() {
    dom.btnFramePrev.addEventListener('click', () => stepMainFrame(-1));
    dom.btnFrameNext.addEventListener('click', () => stepMainFrame(1));
    dom.btnFramePick.addEventListener('click', pickMainFrame);

    let dragMode = null; // 'clip' | 'start' | 'end' | 'keyframe'
    let dragOriginX = 0;
    let initStart = 0;
    let initDuration = 0;
    let dragWindow = null;

    function clientXToSec(clientX, fixedWin = null) {
      const rect = dom.timelineTrack.getBoundingClientRect();
      const ratio = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      const win = timelineWindow(fixedWin);
      return win.start + ratio * win.len;
    }

    const hideHoverPip = () => {
      state.hoverReqId += 1;
      if (dom.timelineHoverPip) dom.timelineHoverPip.hidden = true;
    };

    const requestHoverFrame = debounce(async (sec) => {
      if (!state.metadata || dragMode || dom.timelineHoverPip?.hidden) return;
      const bucket = Math.round(sec * 10) / 10;
      const cacheKey = `${state.metadata.path}|${state.edit.quarterTurns}|${state.edit.mirrored}|${bucket}`;
      if (state.hoverCache.has(cacheKey)) {
        dom.timelineHoverImg.src = state.hoverCache.get(cacheKey);
        return;
      }
      const req = ++state.hoverReqId;
      try {
        const res = await invokeCommand('extract_frame_preview', {
          path: state.metadata.path,
          timeSec: bucket,
          maxWidth: 200,
        });
        const pic = await turnPicture(res.data_url);
        if (req !== state.hoverReqId || !state.metadata || dragMode) return;
        if (state.hoverCache.size > 60) state.hoverCache.clear();
        state.hoverCache.set(cacheKey, pic);
        dom.timelineHoverImg.src = pic;
      } catch {
        // hover PiP is best-effort
      }
    }, 70);

    dom.timelineTrack.addEventListener('pointermove', (e) => {
      if (!state.metadata || dragMode || e.pointerType !== 'mouse' || !dom.timelineHoverPip) return;
      const sec = clientXToSec(e.clientX);
      dom.timelineHoverTime.textContent = formatTimecode(sec);
      dom.timelineHoverPip.hidden = false;
      requestHoverFrame(sec);
    });

    dom.timelineTrack.addEventListener('pointerleave', hideHoverPip);

    dom.btnTimelineZoom?.addEventListener('click', () => {
      state.timelineZoom = state.timelineZoom === 1 ? 2 : state.timelineZoom === 2 ? 4 : 1;
      syncTimelineUI();
    });

    dom.handleKeyframe.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      hideHoverPip();
      dragMode = 'keyframe';
      dragWindow = timelineWindow();
      dom.handleKeyframe.setPointerCapture(e.pointerId);
    });

    dom.handleStart.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      hideHoverPip();
      dragMode = 'start';
      initStart = state.startSec;
      initDuration = state.durationSec;
      dragWindow = timelineWindow();
      dom.handleStart.setPointerCapture(e.pointerId);
    });

    dom.handleEnd.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      hideHoverPip();
      dragMode = 'end';
      initStart = state.startSec;
      initDuration = state.durationSec;
      dragWindow = timelineWindow();
      dom.handleEnd.setPointerCapture(e.pointerId);
    });

    dom.timelineClip.addEventListener('pointerdown', (e) => {
      if (e.target === dom.handleStart || e.target === dom.handleEnd) return;
      e.stopPropagation();
      hideHoverPip();
      dragMode = 'clip';
      dragOriginX = e.clientX;
      initStart = state.startSec;
      initDuration = state.durationSec;
      dragWindow = timelineWindow();
      dom.timelineClip.setPointerCapture(e.pointerId);
    });

    dom.timelineTrack.addEventListener('pointerdown', (e) => {
      if (!state.metadata) return;
      if (e.target !== dom.timelineTrack) return;
      hideHoverPip();
      const sec = clientXToSec(e.clientX);
      setMainFrame(sec);
    });

    window.addEventListener('pointermove', (e) => {
      if (!dragMode || !state.metadata) return;
      const total = Math.max(0.5, state.metadata.duration_sec);
      const minDur = Math.min(0.8, total);
      const maxDur = Math.min(wakeFitMode() !== 'off' ? WAKE_MAX_SOURCE_SEC : 3.5, total);
      const win = timelineWindow(dragWindow);

      if (dragMode === 'keyframe') {
        setMainFrame(clientXToSec(e.clientX, win));
      } else if (dragMode === 'clip') {
        const rect = dom.timelineTrack.getBoundingClientRect();
        const deltaSec = ((e.clientX - dragOriginX) / Math.max(1, rect.width)) * win.len;
        const nextStart = clamp(initStart + deltaSec, 0, Math.max(0, total - initDuration));
        const keyOffset = state.keyframeSec - state.startSec;
        setTimelineValues({
          startSec: round2(nextStart),
          keyframeSec: round3(nextStart + keyOffset),
        }, true);
      } else if (dragMode === 'start') {
        const endSec = initStart + initDuration;
        const sec = clamp(clientXToSec(e.clientX, win), Math.max(0, endSec - maxDur), endSec - minDur);
        const nextDur = endSec - sec;
        const nextKey = clamp(state.keyframeSec, sec, endSec);
        setTimelineValues({
          startSec: round2(sec),
          durationSec: round2(nextDur),
          keyframeSec: round3(nextKey),
        }, true);
      } else if (dragMode === 'end') {
        const sec = clamp(clientXToSec(e.clientX, win), initStart + minDur, Math.min(total, initStart + maxDur));
        const nextDur = sec - initStart;
        const nextKey = clamp(state.keyframeSec, initStart, sec);
        setTimelineValues({
          durationSec: round2(nextDur),
          keyframeSec: round3(nextKey),
        }, true);
      }
    });

    window.addEventListener('pointerup', (e) => {
      // A plain click inside the clip chooses the main frame, a drag moves the clip.
      if (dragMode === 'clip' && Math.abs(e.clientX - dragOriginX) < 3) setMainFrame(clientXToSec(e.clientX, dragWindow));
      dragMode = null;
      dragWindow = null;
    });

    // Synced precision sliders
    dom.rangeStart.addEventListener('input', () => {
      const nextStart = Number(dom.rangeStart.value);
      const keyOffset = state.keyframeSec - state.startSec;
      setTimelineValues({
        startSec: round2(nextStart),
        keyframeSec: round3(nextStart + keyOffset),
      }, true);
    });

    dom.rangeDuration.addEventListener('input', () => {
      const prevDur = Math.max(0.1, state.durationSec);
      const nextDur = round2(Number(dom.rangeDuration.value));
      const relRatio = clamp((state.keyframeSec - state.startSec) / prevDur, 0.15, 0.85);
      const nextKey = round2(state.startSec + nextDur * relRatio);
      setTimelineValues({ durationSec: nextDur, keyframeSec: nextKey }, true);
    });

    dom.rangeKeyframe.addEventListener('input', () => {
      setMainFrame(Number(dom.rangeKeyframe.value));
    });

    dom.btnBestMoment.addEventListener('click', findBestMoment);
    dom.btnUndo.addEventListener('click', () => goToStep('undo'));
    dom.btnRedo.addEventListener('click', () => goToStep('redo'));
    dom.btnApplyRecommended.addEventListener('click', () => {
      if (!state.readiness) return;
      setTimelineValues({
        startSec: round2(state.readiness.recommended_start_sec),
        durationSec: round2(state.readiness.recommended_duration_sec),
        keyframeSec: round3(state.readiness.recommended_keyframe_sec),
      }, true);
      showToast(t('toast.recommendedApplied'), 'success');
    });
  }

  // =========================================================================
  // Lock Screen Preview Mode Toggle
  // =========================================================================

  function setPreviewMode(mode) {
    const next = ['original', 'iphone', 'ipad', 'foldable'].includes(mode) ? mode : 'original';
    state.previewMode = next;
    state.lockscreenMode = next === 'iphone';
    const isOrig = next === 'original';
    const isIphone = next === 'iphone';
    const isIpad = next === 'ipad';
    const isFoldable = next === 'foldable';

    dom.btnModeOriginal.classList.toggle('active', isOrig);
    dom.btnModeOriginal.setAttribute('aria-selected', String(isOrig));
    dom.btnModeLockscreen.classList.toggle('active', isIphone);
    dom.btnModeLockscreen.setAttribute('aria-selected', String(isIphone));
    dom.btnModeIpad?.classList.toggle('active', isIpad);
    dom.btnModeIpad?.setAttribute('aria-selected', String(isIpad));
    dom.btnModeFoldable?.classList.toggle('active', isFoldable);
    dom.btnModeFoldable?.setAttribute('aria-selected', String(isFoldable));

    dom.previewMediaWrap.classList.toggle('lockscreen-mode', isIphone);
    dom.previewMediaWrap.classList.toggle('ipad-lockscreen-mode', isIpad);
    dom.previewMediaWrap.classList.toggle('foldable-lockscreen-mode', isFoldable);
    dom.lockscreenOverlay.hidden = isOrig;
    if (dom.btnSafeArea) {
      dom.btnSafeArea.hidden = isOrig;
      dom.btnSafeArea.setAttribute('aria-pressed', String(state.safeAreaGuides));
    }
    if (dom.lockscreenSafeArea) {
      dom.lockscreenSafeArea.hidden = isOrig || !state.safeAreaGuides;
    }
    if (!isOrig) {
      updateLockScreenClock();
    }
    renderAdjust();
    renderScreenFit(state.readiness);
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function setLockscreenMode(enabled) {
    setPreviewMode(enabled ? 'iphone' : 'original');
  }

  function applyFramingPreset(presetName) {
    if (!state.metadata || state.isConverting) return;
    state.activeFramingPreset = presetName;
    const fit = fitZoom();
    switch (presetName) {
      case 'fullbleed':
        setEdit({ zoom: 1, offsetX: 0, offsetY: 0, blurredBackground: true });
        break;
      case 'vellum':
        setEdit({ zoom: fit, offsetX: 0, offsetY: 0, blurredBackground: true });
        break;
      case 'clocksafe':
        setEdit({ zoom: Math.max(minZoom(), fit * 0.96), offsetX: 0, offsetY: 0.09, blurredBackground: true });
        break;
      case 'cinema':
        setEdit({ zoom: fit, offsetX: 0, offsetY: 0, blurredBackground: false });
        break;
      case 'hero':
        setEdit({ zoom: 1.28, offsetX: 0, offsetY: 0.03, blurredBackground: true });
        break;
      default:
        break;
    }
    renderFramingPresets();
  }

  function renderFramingPresets() {
    if (!dom.framingPresetButtons) return;
    dom.framingPresetButtons.forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.framePreset === state.activeFramingPreset);
    });
  }

  function syncFullscreenHud(verdict, title, r) {
    if (!state.metadata) return;
    const m = state.metadata;
    dom.fsVerdictPill.className = `fs-verdict-pill ${verdict}`;
    dom.fsVerdictPill.textContent = title;
    dom.fsHudSpecs.textContent = [
      `${r.output_width || shownVideo().width}×${r.output_height || shownVideo().height}`,
      `${writtenFps().toFixed(0)} fps`,
      `${state.durationSec.toFixed(2)}s`,
    ].join(' · ');
    dom.fsHudSummary.hidden = r.ready;
    dom.fsHudSummary.textContent = r.ready ? '' : r.summary;
    dom.fsHud.hidden = !state.fullscreenHudVisible;
  }

  function syncFullscreenPreview() {
    if (!state.metadata || !dom.fsMediaWrap) return;
    const { zoom, offsetX, offsetY, blurredBackground } = state.edit;
    const size = fillSize();
    const width = size.width * zoom;
    const height = size.height * zoom;
    const covers = Math.abs(offsetX) <= (width - 1) / 2 + 0.001 && Math.abs(offsetY) <= (height - 1) / 2 + 0.001;

    dom.fsImage.src = dom.previewImage.src || '';
    dom.fsBackdrop.src = dom.previewBackdrop.src || '';
    dom.fsTimecode.textContent = dom.stageTimecode.textContent || formatTimecode(state.keyframeSec);

    const isOrig = state.previewMode === 'original';
    const isIphone = state.previewMode === 'iphone';
    const isIpad = state.previewMode === 'ipad';
    const isFoldable = state.previewMode === 'foldable';
    dom.fsMediaWrap.classList.toggle('lockscreen-mode', isIphone);
    dom.fsMediaWrap.classList.toggle('ipad-lockscreen-mode', isIpad);
    dom.fsMediaWrap.classList.toggle('foldable-lockscreen-mode', isFoldable);
    dom.fsLockscreenOverlay.hidden = isOrig;
    dom.btnFsOriginal.classList.toggle('active', isOrig);
    dom.btnFsOriginal.setAttribute('aria-selected', String(isOrig));
    dom.btnFsLockscreen.classList.toggle('active', isIphone);
    dom.btnFsLockscreen.setAttribute('aria-selected', String(isIphone));
    dom.btnFsIpad?.classList.toggle('active', isIpad);
    dom.btnFsIpad?.setAttribute('aria-selected', String(isIpad));
    dom.btnFsFoldable?.classList.toggle('active', isFoldable);
    dom.btnFsFoldable?.setAttribute('aria-selected', String(isFoldable));

    for (const el of [dom.fsImage, dom.fsVideo]) {
      el.style.cssText = isIphone
        ? `width:${width * 100}%;height:${height * 100}%;`
          + `left:${(0.5 + offsetX - width / 2) * 100}%;top:${(0.5 + offsetY - height / 2) * 100}%`
        : '';
    }
    dom.fsBackdrop.hidden = !isIphone || covers || !blurredBackground || activeCollagePaths().length > 0;
    renderCollageStage(dom.fsCollageStage, dom.previewImage.src);
    updateLockScreenClock();
    renderReadiness(); // also writes the verdict shown here
  }

  function stopFullscreenPlayback() {
    if (!dom.fsVideo) return;
    dom.fsVideo.pause();
    dom.fsVideo.hidden = true;
    dom.fsCollageStage?.querySelectorAll('video').forEach((v) => {
      v.pause();
      v.hidden = true;
    });
    dom.btnFsPlay?.classList.remove('playing');
  }

  async function playFullscreenPreview() {
    if (!state.metadata || !isTauri() || !dom.fsVideo) return;
    if (dom.btnFsPlay?.classList.contains('playing')) {
      stopFullscreenPlayback();
      return;
    }
    const extras = state.collageSlots.filter(Boolean);
    if (extras.length > 0 && dom.fsCollageStage && !dom.fsCollageStage.hidden) {
      const videos = Array.from(dom.fsCollageStage.querySelectorAll('video'));
      let main;
      try {
        main = await clipToPlay();
        const paths = [main.path, ...extras.map((s) => s.path)];
        await Promise.all(videos.map(async (v, idx) => {
          const src = window.__TAURI__.core.convertFileSrc(paths[idx]);
          if (v.src !== src) v.src = src;
          v.currentTime = idx === 0 ? main.start : 0;
          v.playbackRate = settleRate(0);
          await v.play();
          v.hidden = false;
        }));
        dom.btnFsPlay.classList.add('playing');
      } catch (err) {
        if (err.name === 'AbortError') return;
        stopFullscreenPlayback();
        showToast(t('error.playPreview'), 'error');
        return;
      }
      const primary = videos[0];
      const watchFsCollage = () => {
        if (!dom.btnFsPlay.classList.contains('playing') || !state.fullscreenOpen) return;
        if (!primary || primary.ended || primary.currentTime >= main.start + state.durationSec) {
          stopFullscreenPlayback();
          return;
        }
        const rate = settleRate(primary.currentTime - main.start);
        videos.forEach((v) => { v.playbackRate = rate; });
        requestAnimationFrame(watchFsCollage);
      };
      watchFsCollage();
      return;
    }
    const video = dom.fsVideo;
    let start = state.startSec;
    let baked = false;
    let fsEnd = state.durationSec;
    try {
      const clip = await clipToPlay();
      if (!state.fullscreenOpen) return;
      start = clip.start;
      baked = Boolean(clip.baked);
      fsEnd = baked ? wakeOutputDuration() : state.durationSec;
      const src = window.__TAURI__.core.convertFileSrc(clip.path);
      if (video.src !== src) video.src = src;
      await seekVideo(video, start);
      video.playbackRate = baked ? 1 : settleRate(0);
      await video.play();
      video.hidden = false;
      dom.btnFsPlay.classList.add('playing');
    } catch (err) {
      if (err.name === 'AbortError') return;
      stopFullscreenPlayback();
      showToast(t('error.playPreview'), 'error');
      return;
    }
    const watch = () => {
      if (video.hidden || !state.fullscreenOpen) return;
      if (video.ended || video.currentTime >= start + fsEnd) {
        stopFullscreenPlayback();
        return;
      }
      if (!baked) video.playbackRate = settleRate(video.currentTime - start);
      requestAnimationFrame(watch);
    };
    watch();
  }

  function openFullscreenInspect() {
    if (!state.metadata || !dom.fullscreenModal) return;
    stopPreviewPlayback();
    state.fullscreenOpen = true;
    dom.fullscreenModal.hidden = false;
    syncFullscreenPreview();
  }

  function closeFullscreenInspect() {
    if (!state.fullscreenOpen) return;
    stopFullscreenPlayback();
    state.fullscreenOpen = false;
    if (dom.fullscreenModal) dom.fullscreenModal.hidden = true;
  }

  // =========================================================================
  // Fit and Motion
  // =========================================================================

  function isEdited() {
    return state.edit.settle !== 0 || wakeFitMode() !== 'off' || playback() !== 'forward' || isTurned() || isFramed();
  }

  function isTurned() {
    return state.edit.quarterTurns !== 0 || state.edit.mirrored;
  }

  /** The open video as it is shown: a quarter turn swaps its sides. */
  function shownVideo() {
    const { width, height } = state.metadata;
    return state.edit.quarterTurns % 2 === 1 ? { ...state.metadata, width: height, height: width } : state.metadata;
  }

  /** Turns a still picture like `Turn` in WallpaperEdit.swift: clockwise first, then mirrored. */
  async function turnPicture(url) {
    if (!isTurned()) return url;
    const { quarterTurns, mirrored } = state.edit;
    const image = new Image();
    image.src = url;
    await image.decode();
    const { naturalWidth: width, naturalHeight: height } = image;
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = quarterTurns % 2 === 1 ? [height, width] : [width, height];
    const pen = canvas.getContext('2d');
    pen.translate(canvas.width / 2, canvas.height / 2);
    if (mirrored) pen.scale(-1, 1);
    pen.rotate((quarterTurns * Math.PI) / 2);
    pen.drawImage(image, -width / 2, -height / 2);
    return canvas.toDataURL('image/jpeg', 0.92);
  }

  /** Turns what is on screen, so a mirrored video has to turn the other way underneath. */
  async function turnVideo({ quarters = 0, mirror = false }) {
    if (!state.metadata || state.isConverting) return;
    const { quarterTurns, mirrored, offsetX, zoom } = state.edit;
    const wholeVideo = Math.abs(zoom - fitZoom()) < 0.01;
    state.edit = {
      ...state.edit,
      quarterTurns: (quarterTurns + (mirrored ? 4 - quarters : quarters)) % 4,
      mirrored: mirror ? !mirrored : mirrored,
    };
    // Another shape leaves another amount of room, and "Whole Video" stays the whole video.
    setEdit(quarters === 0 ? { offsetX: -offsetX } : { offsetX: 0, offsetY: 0, zoom: wholeVideo && zoom !== 1 ? fitZoom() : zoom });
    await showTurned();
  }

  /** The still, the timeline and the readiness follow a turned video. */
  async function showTurned() {
    renderPickButton();
    renderSourceSpecs();
    loadFilmstrip();
    await requestFramePreview(state.keyframeSec);
  }

  /** The videos of a collage always play forward. */
  function playback() {
    return activeCollagePaths().length > 0 ? 'forward' : state.edit.playback;
  }

  /** The moment of the video that is shown at a moment of the clip: `Playback::plan` in crates/livephoto-core. */
  function shownMoment(timeSec) {
    const time = timeSec - state.startSec;
    if (time < 0 || time > state.durationSec) return timeSec;
    // The last frame before the turned moment, because a frame is shown from its start.
    if (playback() === 'reverse') return Math.max(state.startSec, state.startSec + state.durationSec - time - 0.002);
    if (playback() === 'boomerang') return state.startSec + Math.min(time, state.durationSec - time);
    return timeSec;
  }

  function renderPlayback() {
    const collage = activeCollagePaths().length > 0;
    dom.playbackRow.classList.toggle('is-disabled', collage);
    dom.playbackButtons.forEach((button) => {
      const active = button.dataset.playback === playback();
      button.disabled = collage;
      button.classList.toggle('active', active);
      button.setAttribute('aria-pressed', String(active));
    });
  }

  /** A page plays a file as it is, so turned, reversed, or condensed clips play from a small cached 960px movie. */
  async function clipToPlay() {
    const { startSec, durationSec, keyframeSec, metadata: { path } } = state;
    const wakeFit = wakeFitMode();
    if (playback() === 'forward' && !isTurned() && wakeFit === 'off') return { path, start: startSec, baked: false };
    const { quarterTurns, mirrored, settle, motionCurve } = state.edit;
    const baked = wakeFit !== 'off';
    const target = wakeTargetSec();
    const key = [path, startSec, durationSec, baked ? keyframeSec : 0, playback(), quarterTurns, mirrored, wakeFit, baked ? target : 0, baked ? settle : 0, baked ? motionCurve : ''].join('|');
    if (state.playbackMovie?.key !== key) {
      dom.previewLoading.hidden = false;
      try {
        const movie = await invokeCommand('preview_playback', {
          path,
          startSec,
          durationSec,
          keyframeSec: baked ? keyframeSec : null,
          playback: playback(),
          quarterTurns,
          mirrored,
          wakeFit: baked ? wakeFit : null,
          wakeTargetSec: baked ? target : null,
          settle: baked ? settle : null,
          motionCurve: baked ? motionCurve : null,
        });
        state.playbackMovie = { key, path: movie };
      } finally {
        dom.previewLoading.hidden = true;
      }
    }
    return { path: state.playbackMovie.path, start: 0, baked };
  }

  /** The picture was changed, so it is exported phone-shaped. A motion curve alone keeps the shape of the video. */
  function isFramed() {
    const { zoom, offsetX, offsetY } = state.edit;
    return zoom !== 1 || offsetX !== 0 || offsetY !== 0 || activeCollagePaths().length > 0;
  }

  /** Size of the video on the phone screen at 100%, where 1 is the full screen width or height. */
  function fillSize() {
    const { width, height } = shownVideo();
    const shape = width / height / PHONE_SHAPE;
    return { width: Math.max(1, shape), height: Math.max(1, 1 / shape) };
  }

  function fitZoom() {
    const { width, height } = fillSize();
    return 1 / Math.max(width, height);
  }

  /** Smaller than the whole video is allowed too, with background all around it. */
  function minZoom() {
    return fitZoom() / 2;
  }

  // The slider is logarithmic, so each step changes the size by the same proportion.
  function zoomToSlider(zoom) {
    return (Math.log(zoom / minZoom()) / Math.log(MAX_ZOOM / minZoom())) * 100;
  }

  function sliderToZoom(value) {
    return minZoom() * (MAX_ZOOM / minZoom()) ** (value / 100);
  }

  function setEdit(change) {
    if (!state.metadata || state.isConverting) return;
    const next = { ...state.edit, ...change };
    next.zoom = clamp(next.zoom, minZoom(), MAX_ZOOM);
    if (Math.abs(next.zoom - 1) < 0.015) next.zoom = 1;
    const size = fillSize();
    const roomX = Math.abs(size.width * next.zoom - 1) / 2;
    const roomY = Math.abs(size.height * next.zoom - 1) / 2;
    next.offsetX = clamp(next.offsetX, -roomX, roomX);
    next.offsetY = clamp(next.offsetY, -roomY, roomY);
    state.edit = next;

    stopPreviewPlayback();
    discardLastResult();
    if (state.lockscreenMode) renderAdjust();
    else setLockscreenMode(true);
    debouncedEvaluateWallpaper();
  }

  // The same curves as `MotionCurve` in crates/livephoto-core/src/wallpaper.rs.
  const AFTER_COVER = Object.freeze({ ease_out: 'ease_in', ease_in: 'ease_out', ease_in_out: 'ease_in_out' });

  /** The share of the way shown after a share of the time. */
  function curveProgress(curve, k, x) {
    if (curve === 'ease_out') return (1 + k) * x - k * x * x;
    if (curve === 'ease_in') return (1 - k) * x + k * x * x;
    return x < 0.5 ? curveProgress('ease_in', k, 2 * x) / 2 : 0.5 + curveProgress('ease_out', k, 2 * x - 1) / 2;
  }

  /** The speed after a share of the way: the slope of `curveProgress`. */
  function curveSpeed(curve, k, way) {
    if (curve === 'ease_out') return Math.sqrt(Math.max(0, (1 + k) ** 2 - 4 * k * way));
    if (curve === 'ease_in') return Math.sqrt((1 - k) ** 2 + 4 * k * way);
    return way < 0.5 ? curveSpeed('ease_in', k, 2 * way) : curveSpeed('ease_out', k, 2 * way - 1);
  }

  /** The moment of the source shown at a moment of the clip. Matches `SettleCurve` in WallpaperEdit.swift. */
  function settleSourceTime(time) {
    const { settle, motionCurve } = state.edit;
    const cover = clamp(state.keyframeSec - state.startSec, 0, state.durationSec);
    if (time < cover) return cover * curveProgress(motionCurve, settle, time / cover);
    const rest = Math.max(0.001, state.durationSec - cover);
    return cover + rest * curveProgress(AFTER_COVER[motionCurve], settle, clamp((time - cover) / rest, 0, 1));
  }

  /** Playback speed when the source is at `sourceOffset` of the clip. */
  function settleRate(sourceOffset) {
    const { settle, motionCurve } = state.edit;
    const cover = state.keyframeSec - state.startSec;
    const rest = Math.max(0.001, state.durationSec - cover);
    const speed = sourceOffset < cover
      ? curveSpeed(motionCurve, settle, clamp(sourceOffset / cover, 0, 1))
      : curveSpeed(AFTER_COVER[motionCurve], settle, clamp((sourceOffset - cover) / rest, 0, 1));
    return clamp(speed * wakeTimeScale(), 0.1, 4); // WebKit plays nothing useful outside this
  }

  /** Puts the dot on the motion graph where the playing video is. */
  function showCurveDot(sourceOffset) {
    const duration = Math.max(0.1, state.durationSec);
    // The graph only goes up, so halving finds the time that belongs to this picture.
    let [low, high] = [0, duration];
    for (let i = 0; i < 20; i += 1) {
      const middle = (low + high) / 2;
      if (settleSourceTime(middle) < sourceOffset) low = middle;
      else high = middle;
    }
    dom.curveDot.hidden = false;
    dom.curveDot.style.left = `${(low / duration) * 100}%`;
    dom.curveDot.style.top = `${(1 - clamp(sourceOffset / duration, 0, 1)) * 100}%`;
  }

  function renderAdjust() {
    if (!state.metadata) return;
    const { zoom, offsetX, offsetY, blurredBackground, settle } = state.edit;
    const size = fillSize();
    const width = size.width * zoom;
    const height = size.height * zoom;
    const covers = Math.abs(offsetX) <= (width - 1) / 2 + 0.001 && Math.abs(offsetY) <= (height - 1) / 2 + 0.001;

    for (const element of [dom.previewImage, dom.previewVideo]) {
      element.style.cssText = state.lockscreenMode
        ? `width:${width * 100}%;height:${height * 100}%;`
          + `left:${(0.5 + offsetX - width / 2) * 100}%;top:${(0.5 + offsetY - height / 2) * 100}%`
        : '';
    }
    dom.previewBackdrop.hidden = !state.lockscreenMode || covers || !blurredBackground;

    const edited = isEdited();
    dom.rangeZoom.value = String(zoomToSlider(zoom));
    dom.valZoom.textContent = `${Math.round(zoom * 100)}%`;
    // Keep background selector mounted so dragging Size never reflows/jumps the bottom dock width!
    dom.adjustBackgroundRow.hidden = false;
    dom.adjustBackgroundRow.classList.toggle('is-disabled', covers);
    dom.btnBackgroundBlur.classList.toggle('active', blurredBackground);
    dom.btnBackgroundBlur.setAttribute('aria-pressed', String(blurredBackground));
    dom.btnBackgroundBlack.classList.toggle('active', !blurredBackground);
    dom.btnBackgroundBlack.setAttribute('aria-pressed', String(!blurredBackground));
    dom.rangeSettle.value = String(Math.round(settle * 100));
    dom.valSettle.textContent = settle ? `${Math.round(settle * 100)}%` : t('adjust.settleOff');
    renderFitWakeBadge();
    dom.btnAdjustReset.hidden = !edited;
    if (dom.btnCompareOriginal) {
      dom.btnCompareOriginal.hidden = !(isTurned() || isFramed());
      dom.btnCompareOriginal.classList.toggle('comparing', state.comparingOriginal);
    }
    renderOutputNote();

    // Changing the picture rules out copying the original stream.
    dom.togglePassthrough.disabled = edited;
    dom.togglePassthrough.checked = !edited && state.losslessPassthrough;
    renderFramingPresets();
    renderMotionXYPad();
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function renderFitWakeBadge() {
    const mode = wakeFitMode();
    const target = wakeTargetSec();
    dom.wakeFitButtons?.forEach((button) => {
      const active = button.dataset.wakeFit === mode;
      button.classList.toggle('active', active);
      button.setAttribute('aria-pressed', String(active));
    });
    if (dom.wakeTargetRow) dom.wakeTargetRow.hidden = mode === 'off';
    if (dom.rangeWakeTarget) dom.rangeWakeTarget.value = String(target.toFixed(1));
    if (dom.valWakeTarget) dom.valWakeTarget.textContent = `${target.toFixed(1)}s`;
    const scale = wakeTimeScale();
    if (dom.valFitWake) {
      const show = mode === 'wake' || (mode === 'clip' && scale > 1.005);
      dom.valFitWake.hidden = !show;
      if (show) {
        const from = mode === 'wake' ? Math.max(0.1, state.keyframeSec - state.startSec) : state.durationSec;
        const to = mode === 'wake' ? WAKE_WINDOW_SEC : target;
        dom.valFitWake.textContent = t('fitWake.badge', {
          from: from.toFixed(1),
          to: to.toFixed(1),
          speed: scale.toFixed(1),
        });
        dom.valFitWake.classList.toggle('warn', scale > 4);
      }
    }
  }

  function renderMotionXYPad() {
    renderFitWakeBadge();
    if (!dom.motionXyPad || !state.metadata) return;
    const dur = Math.max(0.1, state.durationSec);
    const offset = clamp(state.keyframeSec - state.startSec, 0, dur);
    const xRatio = clamp(offset / dur, 0, 1);
    const settle = clamp(state.edit.settle, 0, 0.8);
    const yRatio = settle / 0.8;
    const fps = Math.max(1, outputFps() || 30);
    const safeRatio = clamp(14 / (fps * dur), 0.12, 0.85);
    const inSafe = offset * fps >= 13.5;

    const leftPct = xRatio * 100;
    const topPct = (1 - yRatio) * 100;
    dom.xypadSafeZone.style.left = `${safeRatio * 100}%`;
    dom.xypadCrossX.style.left = `${leftPct}%`;
    dom.xypadCrossY.style.top = `${topPct}%`;
    dom.xypadPuck.style.left = `${leftPct}%`;
    dom.xypadPuck.style.top = `${topPct}%`;
    dom.xypadPuck.classList.toggle('warn', !inSafe);

    // Time to the right, position in the video upwards: the steeper, the faster.
    const points = Array.from({ length: 49 }, (_, i) => i / 48);
    dom.xypadCurvePath.setAttribute('d', points.map((x, i) => (
      `${i ? 'L' : 'M'} ${(x * 100).toFixed(2)} ${((1 - settleSourceTime(x * dur) / dur) * 100).toFixed(2)}`)).join(' '));
    renderPlayback();
    const curve = settle < 0.001 ? 'linear' : state.edit.motionCurve;
    dom.curveButtons.forEach((button) => {
      const active = button.dataset.curve === curve;
      button.classList.toggle('active', active);
      button.setAttribute('aria-pressed', String(active));
    });

    const xPctText = Math.round(xRatio * 100);
    dom.xypadReadout.textContent = t('xypad.readout', { x: xPctText });
    dom.xypadReadout.classList.toggle('warn', !inSafe);

    dom.btnXypadOriginal?.classList.toggle('active', settle < 0.05 && Math.abs(xRatio - 0.75) < 0.08);
    dom.btnXypadSmooth?.classList.toggle('active', curve === 'ease_out' && Math.abs(settle - 0.35) < 0.08 && Math.abs(xRatio - 0.75) < 0.08);
    dom.btnXypadCinema?.classList.toggle('active', curve === 'ease_out' && Math.abs(settle - 0.65) < 0.08 && Math.abs(xRatio - 0.80) < 0.08);
  }

  function setupMotionXYPad() {
    const pad = dom.motionXyPad;
    if (!pad) return;
    let dragging = false;

    const applyPoint = (clientX, clientY) => {
      if (!state.metadata || state.isConverting) return;
      const rect = pad.getBoundingClientRect();
      const nx = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      const ny = clamp(1 - (clientY - rect.top) / Math.max(1, rect.height), 0, 1);
      const nextKey = round2(state.startSec + nx * state.durationSec);
      const rawSettle = Math.round((ny * 0.8) * 20) / 20; // 5% steps
      const nextSettle = rawSettle < 0.04 ? 0 : clamp(rawSettle, 0, 0.8);
      if (Math.abs(nextSettle - state.edit.settle) > 0.001) {
        state.edit = { ...state.edit, settle: nextSettle };
        renderAdjust();
      }
      setTimelineValues({ keyframeSec: nextKey }, true);
    };

    pad.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      dragging = true;
      pad.setPointerCapture(e.pointerId);
      applyPoint(e.clientX, e.clientY);
    });
    pad.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      applyPoint(e.clientX, e.clientY);
    });
    pad.addEventListener('pointerup', () => {
      if (!dragging) return;
      dragging = false;
      replayMotion();
    });
    pad.addEventListener('pointercancel', () => { dragging = false; });
    dom.curveButtons.forEach((button) => button.addEventListener('click', () => {
      const curve = button.dataset.curve;
      if (curve === 'linear') setEdit({ settle: 0 });
      else setEdit({ motionCurve: curve, settle: state.edit.settle || 0.5 });
      replayMotion();
    }));

    dom.btnTurn.addEventListener('click', () => turnVideo({ quarters: 1 }));
    dom.btnMirror.addEventListener('click', () => turnVideo({ mirror: true }));

    dom.playbackButtons.forEach((button) => button.addEventListener('click', async () => {
      setEdit({ playback: button.dataset.playback });
      renderPickButton();
      await requestFramePreview(state.keyframeSec);
      replayMotion();
    }));

    const applyPreset = (coverRatio, settle) => {
      if (!state.metadata || state.isConverting) return;
      state.edit = { ...state.edit, settle, motionCurve: 'ease_out' };
      renderAdjust();
      const nextKey = round2(state.startSec + state.durationSec * coverRatio);
      setTimelineValues({ keyframeSec: nextKey }, true);
      replayMotion();
    };
    dom.btnXypadOriginal?.addEventListener('click', () => applyPreset(0.75, 0));
    dom.btnXypadSmooth?.addEventListener('click', () => applyPreset(0.75, 0.35));
    dom.btnXypadCinema?.addEventListener('click', () => applyPreset(0.80, 0.65));
  }

  function setupAdjustInteractions() {
    dom.rangeZoom.addEventListener('input', () => setEdit({ zoom: sliderToZoom(Number(dom.rangeZoom.value)) }));
    dom.rangeSettle.addEventListener('input', () => setEdit({ settle: Number(dom.rangeSettle.value) / 100 }));
    // After letting go, or after a key press.
    dom.rangeSettle.addEventListener('change', replayMotion);
    dom.wakeFitButtons?.forEach((button) => button.addEventListener('click', () => {
      const mode = button.dataset.wakeFit || 'off';
      setEdit({ wakeFit: mode });
      syncTimelineUI();
      replayMotion();
    }));
    dom.rangeWakeTarget?.addEventListener('input', () => {
      setEdit({ wakeTargetSec: round2(Number(dom.rangeWakeTarget.value)) });
      syncTimelineUI();
    });
    dom.rangeWakeTarget?.addEventListener('change', replayMotion);
    dom.btnAdjustFill.addEventListener('click', () => setEdit({ zoom: 1, offsetX: 0, offsetY: 0 }));
    dom.btnAdjustFit.addEventListener('click', () => setEdit({ zoom: fitZoom(), offsetX: 0, offsetY: 0 }));
    dom.btnAdjustReset.addEventListener('click', () => {
      state.activeFramingPreset = null;
      resetCollage();
      renderCollageUI();
      state.autoAdjustChanges = state.autoAdjustChanges.filter((c) => c.key !== 'autofix.changeAspect');
      const redraw = isTurned() || playback() !== 'forward';
      setEdit({ ...NO_EDIT });
      if (redraw) showTurned();
    });
    dom.btnBackgroundBlur.addEventListener('click', () => setEdit({ blurredBackground: true }));
    dom.btnBackgroundBlack.addEventListener('click', () => setEdit({ blurredBackground: false }));

    const wrap = dom.previewMediaWrap;
    let drag = null;
    const hasCollage = () => Boolean(state.metadata) && activeCollagePaths().length > 0;
    const panelZoom = () => state.collagePanels[state.activeCollageSlot].zoom;
    const collagePanelAt = (x, y) => [...dom.collageStage.querySelectorAll('.collage-panel')].find((panel) => {
      const box = panel.getBoundingClientRect();
      return x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
    });
    wrap.addEventListener('pointerdown', (e) => {
      if (hasCollage()) {
        const panel = e.button === 0 ? collagePanelAt(e.clientX, e.clientY) : null;
        if (!panel) return;
        e.preventDefault();
        const slot = Number(panel.dataset.slot);
        selectCollageSlot(slot);
        const { offsetX, offsetY } = state.collagePanels[slot];
        drag = { x: e.clientX, y: e.clientY, offsetX, offsetY, slot, width: panel.clientWidth, height: panel.clientHeight };
        wrap.setPointerCapture(e.pointerId);
        wrap.classList.add('dragging');
        return;
      }
      if (!state.lockscreenMode || !state.metadata || e.button !== 0) return;
      e.preventDefault();
      drag = { x: e.clientX, y: e.clientY, offsetX: state.edit.offsetX, offsetY: state.edit.offsetY };
      wrap.setPointerCapture(e.pointerId);
      wrap.classList.add('dragging');
    });
    wrap.addEventListener('pointermove', (e) => {
      if (!drag) return;
      if (drag.slot !== undefined) {
        setPanelFraming(drag.slot, {
          offsetX: drag.offsetX + (e.clientX - drag.x) / drag.width,
          offsetY: drag.offsetY + (e.clientY - drag.y) / drag.height,
        });
        return;
      }
      setEdit({
        offsetX: drag.offsetX + (e.clientX - drag.x) / wrap.clientWidth,
        offsetY: drag.offsetY + (e.clientY - drag.y) / wrap.clientHeight,
      });
    });
    const endDrag = () => {
      drag = null;
      wrap.classList.remove('dragging');
    };
    wrap.addEventListener('pointerup', endDrag);
    wrap.addEventListener('pointercancel', endDrag);

    wrap.addEventListener('wheel', (e) => {
      if (hasCollage()) {
        e.preventDefault();
        setPanelFraming(state.activeCollageSlot, { zoom: panelZoom() * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)) });
        return;
      }
      if (!state.lockscreenMode || !state.metadata) return;
      e.preventDefault();
      setEdit({ zoom: state.edit.zoom * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)) });
    }, { passive: false });
    // WebKit reports a trackpad pinch as gesture events.
    let pinchStart = 1;
    // The panels change shape with the window and the chosen screen.
    const panelSizes = new ResizeObserver(layoutCollagePanels);
    for (const stage of [dom.collageStage, dom.fsCollageStage]) if (stage) panelSizes.observe(stage);

    wrap.addEventListener('gesturestart', (e) => {
      e.preventDefault();
      pinchStart = hasCollage() ? panelZoom() : state.edit.zoom;
    });
    wrap.addEventListener('gesturechange', (e) => {
      e.preventDefault();
      if (hasCollage()) setPanelFraming(state.activeCollageSlot, { zoom: pinchStart * e.scale });
      else if (state.lockscreenMode) setEdit({ zoom: pinchStart * e.scale });
    });
  }

  // =========================================================================
  // Conversion & Delivery Actions
  // =========================================================================

  function renderConvertLabel() {
    dom.btnConvertLabel.textContent = t(state.isConverting ? 'convert.running' : 'convert.button');
  }

  function renderResult() {
    const result = state.lastResult;
    if (!result) return;
    dom.resultMeta.textContent = t('convert.result', {
      mode: t(result.copied_exactly ? 'convert.modeIdentical'
        : result.mode === 'passthrough' ? 'convert.modePassthrough' : 'convert.modeReencode'),
      frames: result.dropped_frames,
      duration: result.duration_sec.toFixed(2),
    });
    dom.resultWarning.hidden = state.lastResultReady;
  }

  async function convertCurrentVideo() {
    if (!state.metadata || state.isConverting) return;

    state.isConverting = true;
    dom.btnConvert.disabled = true;
    renderConvertLabel();

    try {
      const request = {
        video_path: state.metadata.path,
        start_sec: state.startSec,
        duration_sec: state.durationSec,
        keyframe_sec: state.keyframeSec,
        lossless_passthrough: state.losslessPassthrough,
        output_dir: null,
        mute: state.mute,
        keep_info: state.hasInfo && state.keepInfo,
        edit: isEdited() ? {
          zoom: state.edit.zoom,
          offset_x: state.edit.offsetX,
          offset_y: state.edit.offsetY,
          blurred_background: state.edit.blurredBackground,
          settle: state.edit.settle,
          wake_fit: wakeFitMode(),
          wake_target_sec: wakeTargetSec(),
          motion_curve: state.edit.motionCurve,
          playback: playback(),
          quarter_turns: state.edit.quarterTurns,
          mirrored: state.edit.mirrored,
          collage_videos: activeCollagePaths(),
          collage_layout: state.collageLayout,
          collage_panels: filledCollageSlots().map((slot) => {
            const { zoom, offsetX, offsetY } = state.collagePanels[slot];
            return { zoom, offset_x: offsetX, offset_y: offsetY };
          }),
        } : null,
      };

      const { result, history_record: record } = await invokeCommand('convert_video', { request });
      state.lastResult = result;
      // Judged from the finished file, not from the settings.
      state.lastResultReady = record.wallpaper_ready;
      state.lastResultScore = Number.isFinite(record.wallpaper_score) ? record.wallpaper_score : null;

      renderResult();
      dom.deliverySection.hidden = false;
      dom.deliverySection.scrollIntoView({ behavior: 'smooth', block: 'start' });

      if (record.wallpaper_ready) showToast(t('toast.converted'), 'success');
      else showToast(t('convert.notForWallpaper'), 'warn');
      loadHistory();
    } catch (err) {
      showToast(t('error.convert', { error: describeError(err) }), 'error');
    } finally {
      state.isConverting = false;
      dom.btnConvert.disabled = false;
      renderConvertLabel();
    }
  }

  /** Whether the photo was added. */
  async function runImportToPhotos(imagePath, videoPath, assetId, { quiet = false } = {}) {
    try {
      const outcome = await invokeCommand('import_to_photos', {
        imagePath,
        videoPath,
        assetId,
      });
      if (!quiet) showToast(t('outcome.photos_icloud'), outcome.success ? 'success' : 'warn');
      loadHistory();
      return outcome.success;
    } catch (err) {
      if (err && typeof err === 'object' && err.code === 'photos_denied') {
        state.permissionBypassed = false;
        state.permissionStatus = { photos: 'denied', photos_ready: false, requires_gate: true };
        renderPermissionGate();
      }
      showToast(t('error.import', { error: describeError(err) }), 'error');
      return false;
    }
  }

  async function runAirDrop(imagePath, videoPath, pvtPath) {
    try {
      const outcome = await invokeCommand('airdrop_live_photo', {
        imagePath,
        videoPath,
        pvtPath,
      });
      showToast(t('outcome.airdrop'), outcome.success ? 'success' : 'warn');
    } catch (err) {
      showToast(t('error.airdrop', { error: describeError(err) }), 'error');
    }
  }

  const isWindows = () => state.platform?.os === 'windows';
  const hasIcloudDir = () => Boolean(isWindows() && state.platform?.icloud_photos_dir);

  async function loadPlatformInfo() {
    try {
      const info = await invokeCommand('get_platform_info');
      if (info && typeof info === 'object') {
        state.platform = {
          os: info.os === 'windows' ? 'windows' : 'macos',
          has_adb: Boolean(info.has_adb),
          icloud_photos_dir: info.icloud_photos_dir || null,
        };
      }
    } catch (err) {
      console.warn('get_platform_info failed:', err);
    }
    renderPlatformUI();
    renderHistory();
    renderSettings();
  }

  function renderPlatformUI() {
    const win = isWindows();
    document.body.classList.toggle('platform-windows', win);

    document.querySelectorAll('[data-kbd-mac][data-kbd-win]').forEach((el) => {
      el.textContent = win ? el.dataset.kbdWin : el.dataset.kbdMac;
    });

    document.querySelectorAll('[data-macos-only]').forEach((el) => {
      el.hidden = win;
    });

    document.querySelectorAll('[data-windows-only]').forEach((el) => {
      el.hidden = !win;
    });

    if (dom.btnCopyIcloud) {
      dom.btnCopyIcloud.hidden = !hasIcloudDir();
    }
    if (dom.btnSendPhone) {
      dom.btnSendPhone.classList.toggle('delivery-primary', win);
    }
    if (dom.btnImportPhotos) {
      dom.btnImportPhotos.classList.toggle('delivery-primary', !win);
    }
    if (dom.revealFinderTitle) {
      dom.revealFinderTitle.textContent = t(win ? 'delivery.explorer' : 'delivery.finder');
    }
    if (dom.labelOpenImageCapture) {
      dom.labelOpenImageCapture.textContent = t(win ? 'devices.openExplorerDevices' : 'devices.openImageCapture');
    }
    if (dom.channelsTitle) {
      dom.channelsTitle.textContent = t(win ? 'channels.titleWindows' : 'channels.title');
    }
  }

  async function runCopyToIcloudPhotos(imagePath, videoPath) {
    try {
      const res = await invokeCommand('copy_to_icloud_photos', { imagePath, videoPath });
      showToast(t('toast.copiedIcloud', { dir: res?.dest_dir || state.platform.icloud_photos_dir || '' }), 'success');
    } catch (err) {
      showToast(t('error.copyIcloud', { error: describeError(err) }), 'error');
    }
  }

  async function runRevealInFinder(path) {
    try {
      const outcome = await invokeCommand('reveal_in_finder', { path });
      showToast(t(isWindows() ? 'outcome.explorer' : 'outcome.finder'), outcome.success ? 'info' : 'warn');
    } catch (err) {
      showToast(t(isWindows() ? 'error.explorer' : 'error.finder', { error: describeError(err) }), 'error');
    }
  }

  function renderTransferStatus() {
    if (!dom.transferStatus) return;
    dom.transferStatus.classList.toggle('done', state.uploadFilesCount > 0 || state.transferDownloads > 0);
    if (state.transferMode === 'upload') {
      dom.transferStatus.textContent = state.uploadFilesCount > 0
        ? t('upload.received', { count: state.uploadFilesCount })
        : t('upload.waiting');
      return;
    }
    dom.transferStatus.textContent = state.transferDownloads > 0
      ? t('transfer.downloaded', { count: state.transferDownloads })
      : t('transfer.waiting');
  }

  function renderTransferModal() {
    const isUpload = state.transferMode === 'upload';
    const isAndroid = state.transferMode === 'android';
    if (dom.transferTitle) {
      dom.transferTitle.textContent = t(isUpload ? 'upload.title' : isAndroid ? 'transfer.androidTitle' : 'transfer.title');
    }
    if (dom.transferSubtitle) {
      dom.transferSubtitle.textContent = t(isUpload ? 'upload.subtitle' : isAndroid ? 'transfer.androidSubtitle' : 'transfer.subtitle');
    }
    if (dom.transferTips) {
      dom.transferTips.textContent = t(isUpload ? 'upload.tips' : isAndroid ? 'transfer.androidTips' : 'transfer.tips');
    }
    if (dom.transferAndroidActions) {
      dom.transferAndroidActions.hidden = !isAndroid;
    }
    renderTransferStatus();
  }

  async function stopActiveTransferServer() {
    if (state.transferPollTimer) {
      clearInterval(state.transferPollTimer);
      state.transferPollTimer = null;
    }
    const prevMode = state.transferMode;
    state.transferMode = null;
    state.transferAndroidPath = null;
    state.transferInfo = null;
    state.transferHandledUpload = false;
    try {
      if (prevMode === 'upload') {
        await invokeCommand('stop_phone_upload');
      } else if (prevMode === 'send' || prevMode === 'android') {
        await invokeCommand('stop_phone_transfer');
      }
    } catch (_) {}
  }

  async function openAndroidFileTransfer(motionJpgPath, title) {
    try {
      await stopActiveTransferServer();
      const info = await invokeCommand('start_android_file_transfer', {
        motionJpgPath,
        title: title || null,
      });
      state.transferMode = 'android';
      state.transferAndroidPath = motionJpgPath;
      state.transferInfo = info;
      state.transferDownloads = 0;
      dom.transferUrl.textContent = info.url;
      dom.transferQr.innerHTML = globalThis.QrCode ? globalThis.QrCode.toSvg(info.url) : '';
      renderTransferModal();
      dom.transferModal.hidden = false;
      state.transferPollTimer = setInterval(async () => {
        if (dom.transferModal.hidden || state.transferMode !== 'android') return;
        try {
          const status = await invokeCommand('get_phone_transfer_status');
          if (status) {
            state.transferDownloads = Number(status.downloads) || 0;
            renderTransferStatus();
          }
        } catch (_) {}
      }, 1500);
    } catch (err) {
      showToast(t('error.transfer', { error: describeError(err) }), 'error');
    }
  }

  async function openPhoneTransfer(imagePath, videoPath, pvtPath, title, keyframeOffsetSec) {
    try {
      await stopActiveTransferServer();
      const info = await invokeCommand('start_phone_transfer', {
        imagePath,
        videoPath,
        pvtPath,
        title: title || null,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      state.transferMode = 'send';
      state.transferInfo = info;
      state.transferDownloads = 0;
      dom.transferUrl.textContent = info.url;
      dom.transferQr.innerHTML = globalThis.QrCode ? globalThis.QrCode.toSvg(info.url) : '';
      renderTransferModal();
      dom.transferModal.hidden = false;
      state.transferPollTimer = setInterval(async () => {
        if (dom.transferModal.hidden || state.transferMode !== 'send') return;
        try {
          const status = await invokeCommand('get_phone_transfer_status');
          if (status) {
            state.transferDownloads = Number(status.downloads) || 0;
            renderTransferStatus();
          }
        } catch (_) {}
      }, 1500);
    } catch (err) {
      showToast(t('error.transfer', { error: describeError(err) }), 'error');
    }
  }

  async function openPhoneUpload() {
    try {
      await stopActiveTransferServer();
      const info = await invokeCommand('start_phone_upload');
      state.transferMode = 'upload';
      state.transferInfo = info;
      state.uploadFilesCount = 0;
      state.lastWarnedStaticCount = 0;
      state.transferHandledUpload = false;
      dom.transferUrl.textContent = info.url;
      dom.transferQr.innerHTML = globalThis.QrCode ? globalThis.QrCode.toSvg(info.url) : '';
      renderTransferModal();
      dom.transferModal.hidden = false;
      state.transferPollTimer = setInterval(async () => {
        if (dom.transferModal.hidden || state.transferMode !== 'upload' || state.transferHandledUpload) return;
        try {
          const status = await invokeCommand('get_phone_upload_status');
          if (!status || !Array.isArray(status.files) || status.files.length === 0) return;
          state.uploadFilesCount = status.files.length;
          renderTransferStatus();
          const video = status.files.find((f) => f.kind === 'video');
          const image = status.files.find((f) => f.kind === 'image');
          if (!status.done && !(video && image)) return;
          if (!video && image && image.path) {
            if (image.is_android_motion_photo) {
              // Single Android Motion Photo (MVIMG_*.jpg) -> convert to iPhone Live Photo
              state.transferHandledUpload = true;
              try {
                const converted = await invokeCommand('convert_android_motion_photo_to_ios', { inputPath: image.path });
                if (converted?.history_record) {
                  state.history = [converted.history_record, ...state.history.filter((x) => x.id !== converted.history_record.id)];
                  renderHistory();
                }
                showToast(t('upload.toastAndroidMotionConverted'), 'success');
                const res = converted.result;
                await openPhoneTransfer(res.image_path, res.video_path, res.pvt_path, image.name, res.keyframe_offset_sec);
                return;
              } catch (err) {
                showToast(t('error.androidToIos', { error: describeError(err) }), 'error');
                await closePhoneTransfer();
                return;
              }
            }
            // Plain static photo (e.g. iPad/iPhone Safari stripped the Live Photo .mov):
            // explain clearly instead of throwing an Android Motion Photo error, and keep listening.
            if (state.lastWarnedStaticCount !== status.files.length) {
              state.lastWarnedStaticCount = status.files.length;
              showToast(t('upload.staticPhotoHint', { name: image.name || '' }), 'warn');
            }
            return;
          }
          if (!video || !video.path) return;
          state.transferHandledUpload = true;
          await closePhoneTransfer();
          switchView('studio');
          await loadVideoPath(video.path);
          if (image && image.path) {
            showToast(t('upload.toastPairReceived', { name: video.name || image.name || '' }), 'success');
          } else {
            showToast(t('upload.toastVideoReceived', { name: video.name || '' }), 'success');
          }
        } catch (_) {}
      }, 1200);
    } catch (err) {
      showToast(t('error.upload', { error: describeError(err) }), 'error');
    }
  }

  async function closePhoneTransfer() {
    dom.transferModal.hidden = true;
    await stopActiveTransferServer();
  }

  async function runPushToAndroid(imagePath, videoPath, keyframeOffsetSec) {
    try {
      const res = await invokeCommand('push_to_android', {
        imagePath,
        videoPath,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      showToast(t('toast.androidPushed', { path: res.device_path }), 'success');
    } catch (err) {
      showToast(t('error.pushAndroid', { error: describeError(err) }), 'error');
    }
  }

  async function runExportAndroidMotionPhoto(imagePath, videoPath, keyframeOffsetSec) {
    try {
      const res = await invokeCommand('export_android_motion_photo', {
        imagePath,
        videoPath,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      showToast(t('toast.androidExported', { path: res.output_path }), 'success');
      await runRevealInFinder(res.output_path);
    } catch (err) {
      showToast(t('error.exportAndroid', { error: describeError(err) }), 'error');
    }
  }

  async function runSendViaBluetooth(imagePath, videoPath, keyframeOffsetSec) {
    try {
      const outcome = await invokeCommand('send_via_bluetooth', {
        imagePath,
        videoPath,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      showToast(t('outcome.bluetooth_android'), outcome.success ? 'success' : 'warn');
    } catch (err) {
      showToast(t('error.bluetooth', { error: describeError(err) }), 'error');
    }
  }

  // =========================================================================
  // Standalone Apple Official Live Photo Settling Audit View
  // =========================================================================

  function latestAuditablePath() {
    if (state.lastResult) {
      return state.lastResult.pvt_path || state.lastResult.video_path || state.lastResult.image_path;
    }
    const rec = state.history.find((r) => !r.files_missing && (r.pvt_path || r.video_path));
    return rec ? (rec.pvt_path || rec.video_path) : null;
  }

  /** The video to make a checked Live Photo again from: its source, or its own movie when that is gone. */
  function auditFixPath() {
    const movie = state.auditReport?.mov_path;
    if (!movie) return null;
    const name = (path) => (path || '').split(/[\\/]/).slice(-2).join('/');
    const rec = state.history.find((r) => r.video_path === movie || (r.pvt_path && movie.startsWith(r.pvt_path)))
      ?? state.history.find((r) => name(r.video_path) === name(movie));
    return rec && !rec.source_missing ? rec.source_path : movie;
  }

  function updateAuditToolbar() {
    const hasLatest = Boolean(latestAuditablePath());
    dom.btnAuditLatest.hidden = !hasLatest;
    dom.btnAuditEmptyLatest.hidden = !hasLatest;
  }

  async function pickAndAuditLivePhoto() {
    try {
      const selected = await invokeCommand('pick_live_photo_file', {
        title: t('audit.pickerTitle'),
        filterName: t('audit.pickerFilter'),
      });
      if (selected) {
        await runOfficialAudit(selected);
      }
    } catch (err) {
      showToast(t('error.audit', { error: describeError(err) }), 'error');
    }
  }

  /** Runs one export of the checked Live Photo. The buttons wait, because each one reads the whole movie. */
  async function runTool(work) {
    if (state.toolRunning || !state.auditReport) return;
    state.toolRunning = true;
    renderAuditTools();
    try {
      await work(state.auditReport.mov_path);
    } catch (err) {
      showToast(t('error.tools', { error: describeError(err) }), 'error');
    } finally {
      state.toolRunning = false;
      renderAuditTools();
    }
  }

  function exportFromLivePhoto(kind) {
    return runTool(async (inputPath) => {
      const { folder, count } = await invokeCommand('export_from_live_photo', { inputPath, kind });
      showToast(t(`tools.done.${kind}`, { count }), 'success');
      await invokeCommand('reveal_in_finder', { path: folder });
    });
  }

  function replaceCover() {
    return runTool(async (inputPath) => {
      const picturePath = await invokeCommand('pick_cover_picture', { title: t('tools.coverPicker'), filterName: t('tools.pictures') });
      if (!picturePath) return;
      const record = await invokeCommand('replace_live_photo_cover', { inputPath, picturePath });
      await loadHistory();
      showToast(t('tools.done.cover'), 'success');
      await runOfficialAudit(record.pvt_path);
    });
  }

  function renderAuditTools() {
    dom.auditTools.querySelectorAll('button:not(.help-tip)').forEach((button) => {
      const needsPhoto = button.dataset.tool === 'files' || button === dom.btnNewCover;
      button.disabled = state.toolRunning || (needsPhoto && !state.auditReport?.still_path);
    });
  }

  async function runOfficialAudit(inputPath) {
    if (!inputPath) return;
    if (state.view !== 'audit') {
      switchView('audit');
    }
    state.auditLoading = true;
    if (dom.auditEmpty) dom.auditEmpty.hidden = true;
    if (dom.auditReport) dom.auditReport.hidden = true;
    if (dom.auditLoading) dom.auditLoading.hidden = false;

    try {
      const report = await invokeCommand('audit_live_photo', { inputPath });
      state.auditReport = report;
      renderAuditReport();
    } catch (err) {
      state.auditReport = null;
      if (dom.auditEmpty) dom.auditEmpty.hidden = false;
      showToast(t('error.audit', { error: describeError(err) }), 'error');
    } finally {
      state.auditLoading = false;
      if (dom.auditLoading) dom.auditLoading.hidden = true;
      updateAuditToolbar();
    }
  }

  function renderAuditReport() {
    updateAuditToolbar();
    const rep = state.auditReport;
    if (!rep) {
      if (dom.auditEmpty) dom.auditEmpty.hidden = false;
      if (dom.auditReport) dom.auditReport.hidden = true;
      return;
    }
    if (dom.auditEmpty) dom.auditEmpty.hidden = true;
    if (dom.auditReport) dom.auditReport.hidden = false;

    const pass = Boolean(rep.can_enable_settling);
    const flags = rep.flags || [];
    const problems = flags.filter((f) => f.status !== 'pass');
    const passed = flags.filter((f) => f.status === 'pass');
    const verdict = !pass ? 'fail' : problems.length ? 'warn' : 'pass';
    dom.auditVerdictCard.className = `audit-verdict-card ${verdict}`;
    dom.auditVerdictIcon.innerHTML = checkIconSvg(verdict);
    dom.auditVerdictTitle.textContent = t(pass ? 'audit.verdictPass' : 'audit.verdictFail');
    renderAuditTools();
    dom.auditFileName.textContent = (rep.mov_path || '').split(/[\\/]/).pop() || 'LivePhoto.mov';
    dom.auditScore.textContent = t('inspector.score', { score: rep.score });
    renderAuditPairCards(rep);

    const metrics = [
      { label: t('audit.metricVerdict'), value: `canEnableSettlingEffect: ${pass ? 'YES' : 'NO'}` },
      { label: t('audit.metricFiles'), value: [rep.mov_path, rep.still_path].filter(Boolean).join(' + ') },
      { label: t('audit.metricTimescale'), value: rep.mvhd_timescale ? `${rep.mvhd_timescale} ticks/s` : '—' },
      { label: t('audit.metricStillTime'), value: rep.still_time_sec != null ? `${Number(rep.still_time_sec).toFixed(6)}s` : '—' },
      { label: t('audit.metricDeltaNs'), value: rep.timing_delta_ns != null ? `${rep.timing_delta_ns} ns` : '—' },
      { label: t('audit.metricPreFrames'), value: rep.pre_cover_frames != null ? `${rep.pre_cover_frames} frames` : '—' },
      { label: t('audit.metricTotalFrames'), value: `${rep.total_frames} (${rep.hidden_preroll_frames} pre-roll)` },
      { label: t('audit.metricResolution'), value: `${rep.width}×${rep.height} · ${Number(rep.fps).toFixed(2)} fps · ${Number(rep.duration_sec).toFixed(2)}s` },
      { label: t('audit.metricMovUuid'), value: rep.mov_asset_id || 'missing' },
      { label: t('audit.metricStillUuid'), value: rep.still_asset_id || '—' },
    ];
    // Compared with its source when it was made. Only known for photos in Recents.
    const copied = state.history.find((r) => r.asset_id === rep.mov_asset_id)?.copied_exactly;
    if (copied != null) {
      metrics.push({ label: t('audit.metricCopy'), value: t(copied ? 'audit.copySame' : 'audit.copyDiffers') });
    }
    dom.auditMetricsGrid.innerHTML = metrics.map((m) => `
      <div class="audit-metric-cell">
        <span class="audit-metric-label">${escapeHtml(m.label)}</span>
        <span class="audit-metric-value mono">${escapeHtml(m.value)}</span>
      </div>
    `).join('');

    const flagHtml = (f) => {
      const st = f.status === 'fail' ? 'fail' : f.status === 'warn' ? 'warn' : 'pass';
      const name = `flag.${f.id}`;
      return `
        <div class="audit-flag-row ${st}">
          <span class="check-icon" aria-hidden="true">${checkIconSvg(st)}</span>
          <div class="audit-flag-name">${escapeHtml(I18n.has(name) ? t(name) : f.flag_name)}
            <span class="sr-only">${escapeHtml(t(`audit.status.${st}`))}</span></div>
          <div class="audit-flag-measured">${escapeHtml(f.measured)}</div>
          <div class="audit-flag-source mono">${escapeHtml(f.flag_name)} = ${f.value} · ${escapeHtml(t(f.is_apple ? 'audit.sourceApple' : 'audit.sourceApp'))}</div>
          <div class="audit-flag-expected">${escapeHtml(f.expected)}</div>
        </div>
      `;
    };
    dom.btnAuditFix.hidden = problems.length === 0;
    dom.auditProblems.hidden = problems.length === 0;
    dom.auditProblems.innerHTML = problems.map(flagHtml).join('');
    dom.auditPassed.hidden = passed.length === 0;
    dom.auditPassedLabel.textContent = t('verdict.passed', { count: passed.length });
    dom.auditPassedList.innerHTML = passed.map(flagHtml).join('');

    dom.auditDumpPre.textContent = rep.apple_status_dump || '';
  }

  function renderAuditPairCards(rep) {
    if (!dom.auditPairCards) return;
    const stillName = rep.still_path ? rep.still_path.split(/[\\/]/).pop() : t('audit.unpaired');
    const movName = (rep.mov_path || '').split(/[\\/]/).pop() || 'LivePhoto.mov';
    const uuidMatched = Boolean(rep.mov_asset_id && rep.still_asset_id && rep.mov_asset_id === rep.still_asset_id);
    const stillMeta = rep.still_asset_id
      ? `${rep.still_asset_id.slice(0, 8)}…${uuidMatched ? ' · UUID ✓' : ''}`
      : t('audit.unpaired');
    const movMeta = `${rep.width}×${rep.height} · ${Number(rep.fps).toFixed(1)} fps · ${Number(rep.duration_sec).toFixed(2)}s`;

    dom.auditPairCards.hidden = false;
    dom.auditPairCards.innerHTML = `
      <div class="audit-pair-card">
        <div class="audit-pair-thumb" id="audit-still-thumb"></div>
        <div class="audit-pair-body">
          <span class="audit-pair-kind">${escapeHtml(t('audit.stillCard'))}</span>
          <span class="audit-pair-name" title="${escapeHtml(rep.still_path || '')}">${escapeHtml(stillName)}</span>
          <span class="audit-pair-meta mono">${escapeHtml(stillMeta)}</span>
        </div>
      </div>
      <div class="audit-pair-card">
        <div class="audit-pair-thumb" id="audit-mov-thumb"></div>
        <div class="audit-pair-body">
          <span class="audit-pair-kind">${escapeHtml(t('audit.videoCard'))}</span>
          <span class="audit-pair-name" title="${escapeHtml(rep.mov_path || '')}">${escapeHtml(movName)}</span>
          <span class="audit-pair-meta mono">${escapeHtml(movMeta)}</span>
        </div>
      </div>
    `;

    const reqId = ++state.auditThumbReqId;
    if (rep.still_path) {
      invokeCommand('get_history_thumbnail', { imagePath: rep.still_path })
        .then((url) => {
          if (reqId !== state.auditThumbReqId || !url) return;
          const el = $('audit-still-thumb');
          if (el) el.style.backgroundImage = `url('${url}')`;
        })
        .catch(() => {});
    }
    if (rep.mov_path) {
      invokeCommand('extract_frame_preview', {
        path: rep.mov_path,
        timeSec: Number(rep.still_time_sec) || 0.2,
        maxWidth: 160,
      })
        .then((res) => {
          if (reqId !== state.auditThumbReqId || !res?.data_url) return;
          const el = $('audit-mov-thumb');
          if (el) el.style.backgroundImage = `url('${res.data_url}')`;
        })
        .catch(() => {});
    }
  }

  async function convertIosLivePhotoToAndroidDialog() {
    try {
      const selected = await invokeCommand('pick_live_photo_file', {
        title: t('android.pickerTitle'),
        filterName: t('android.pickerFilter'),
      });
      if (!selected) return;
      const res = await invokeCommand('convert_live_photo_to_android', { inputPath: selected });
      showToast(t('toast.androidExported', { path: res.output_path }), 'success');
      const fileName = res.output_path.split(/[\\/]/).pop() || 'Android Motion Photo';
      await openAndroidFileTransfer(res.output_path, fileName);
    } catch (err) {
      showToast(t('error.exportAndroid', { error: describeError(err) }), 'error');
    }
  }

  async function convertAndroidMotionPhotoToIosDialog() {
    try {
      const selected = await invokeCommand('pick_android_motion_photo', {
        title: t('android.toIosPickerTitle'),
        filterName: t('android.toIosPickerFilter'),
      });
      if (!selected) return;
      const converted = await invokeCommand('convert_android_motion_photo_to_ios', { inputPath: selected });
      if (converted?.history_record) {
        state.history = [converted.history_record, ...state.history.filter((x) => x.id !== converted.history_record.id)];
        renderHistory();
      }
      const res = converted.result;
      const fileName = selected.split(/[\\/]/).pop() || 'LivePhoto';
      showToast(t('toast.androidToIosDone', { name: fileName }), 'success');
      await openPhoneTransfer(res.image_path, res.video_path, res.pvt_path, fileName, res.keyframe_offset_sec);
    } catch (err) {
      showToast(t('error.androidToIos', { error: describeError(err) }), 'error');
    }
  }

  // =========================================================================
  // Library View (History)
  // =========================================================================

  async function loadHistory() {
    try {
      const records = await invokeCommand('get_history');
      state.history = Array.isArray(records) ? records : [];
      renderHistory();
      loadThumbnails();
    } catch (err) {
      showToast(t('error.loadHistory', { error: describeError(err) }), 'error');
    }
  }

  /** Reads the missing covers one at a time, so a long list never blocks the rest of the app. */
  async function loadThumbnails() {
    if (state.isLoadingThumbnails) return;
    state.isLoadingThumbnails = true;
    const next = () => state.history.find((rec) => !rec.files_missing && !state.thumbnails.has(rec.id));
    for (let rec = next(); rec; rec = next()) {
      let url = null;
      try {
        url = await invokeCommand('get_history_thumbnail', { id: rec.id });
      } catch (err) {
        console.warn('get_history_thumbnail failed:', err);
      }
      state.thumbnails.set(rec.id, url);
      const holder = dom.libraryList.querySelector(`[data-thumb="${CSS.escape(rec.id)}"]`);
      if (url && holder) holder.innerHTML = thumbnailHtml(rec);
    }
    state.isLoadingThumbnails = false;
  }

  function thumbnailHtml(rec) {
    const url = rec.files_missing ? null : state.thumbnails.get(rec.id);
    if (url) return `<img src="${escapeHtml(url)}" alt="" draggable="false" />`;
    return `<svg width="22" height="22" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="4" y="3" width="16" height="18" rx="3" stroke="currentColor" stroke-width="1.5" />
      <circle cx="9.5" cy="9" r="1.6" fill="currentColor" />
      <path d="M5 17.5L10 13L13 15.6L15.5 13.4L19 16.8" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
    </svg>`;
  }

  function renderHistory() {
    const total = state.history.length;
    dom.navHistoryCount.hidden = total === 0;
    dom.navHistoryCount.textContent = String(total);

    const q = state.historyQuery.trim().toLowerCase();
    const filtered = q
      ? state.history.filter((r) =>
          (r.source_name || '').toLowerCase().includes(q) ||
          (r.asset_id || '').toLowerCase().includes(q)
        )
      : state.history;

    dom.libraryEmpty.hidden = filtered.length > 0;
    dom.libraryList.hidden = filtered.length === 0;

    if (filtered.length === 0) {
      dom.libraryList.innerHTML = '';
      return;
    }

    const win = isWindows();
    const showIcloud = hasIcloudDir();
    dom.libraryList.innerHTML = filtered.map((rec) => {
      const id = escapeHtml(rec.id);
      const button = (action, label, { cls = 'menu-item', off = rec.files_missing, title = '' } = {}) =>
        `<button class="${cls}" data-action="${action}" data-id="${id}" type="button" ${off ? 'disabled' : ''} ${title ? `title="${escapeHtml(title)}"` : ''}>${escapeHtml(label)}</button>`;

      const primary = win ? button('phone', t('library.sendPhone'), { cls: 'btn-secondary' })
        : button('photos', t('library.import'), { cls: 'btn-secondary' });
      const edit = button('edit', t('library.openInStudio'), {
        cls: 'btn-ghost', off: rec.source_missing, title: rec.source_missing ? t('library.sourceMissing') : '',
      });
      const more = [
        !win && button('airdrop', 'AirDrop'),
        !win && button('phone', t('library.sendPhone')),
        win && showIcloud && button('icloud', t('library.icloud')),
        button('android', t('library.pushAndroid')),
        button('export-android', t('library.exportAndroid')),
        button('audit', t('library.audit')),
        button('finder', t(win ? 'library.explorer' : 'library.finder')),
        button('delete', t('library.delete'), { cls: 'menu-item danger', off: false }),
      ].filter(Boolean);
      const facts = [
        t(rec.mode === 'passthrough' ? 'badge.passthrough' : 'badge.reencoded'),
        `${Number(rec.fps).toFixed(0)} fps`,
        rec.imported_to_photos ? t('badge.imported') : '',
        Number.isFinite(rec.wallpaper_score) ? t('inspector.score', { score: rec.wallpaper_score }) : '',
      ].filter(Boolean).join(' · ');
      // Only what needs attention gets a badge.
      const badge = rec.files_missing ? ['badge-red', 'badge.filesMissing']
        : rec.new_cover ? ['badge-orange', 'badge.newCover']
        : !rec.wallpaper_ready ? ['badge-orange', 'badge.notForWallpaper'] : null;

      return `
        <article class="history-card" data-id="${id}">
          <div class="history-card-top">
            <div class="history-thumb" data-thumb="${id}">${thumbnailHtml(rec)}</div>
            <div class="history-title-wrap">
              <div class="history-name" title="${escapeHtml(rec.source_name)}">${escapeHtml(rec.source_name)}</div>
              <div class="history-meta">${rec.width}×${rec.height} · ${Number(rec.duration_sec).toFixed(2)}s</div>
              <div class="history-meta">${escapeHtml(rec.created_at)}</div>
              ${badge ? `<span class="badge ${badge[0]}">${escapeHtml(t(badge[1]))}</span>` : ''}
            </div>
          </div>
          <div class="history-actions">
            ${primary}
            ${edit}
            <details class="menu menu-end">
              <summary class="btn-ghost">${escapeHtml(t('common.more'))}</summary>
              <div class="menu-list">
                <div class="menu-note">${escapeHtml(facts)}</div>
                ${more.join('\n                ')}
              </div>
            </details>
          </div>
        </article>
      `;
    }).join('');
  }

  async function handleHistoryAction(e) {
    const btn = e.target.closest('button[data-action]');
    if (!btn) return;
    const id = btn.dataset.id;
    const action = btn.dataset.action;
    const rec = state.history.find((item) => item.id === id);
    if (!rec) return;

    if (action === 'edit') {
      await loadVideoPath(rec.source_path);
    } else if (action === 'phone') {
      await openPhoneTransfer(rec.image_path, rec.video_path, rec.pvt_path, rec.source_name, -1);
    } else if (action === 'icloud') {
      await runCopyToIcloudPhotos(rec.image_path, rec.video_path);
    } else if (action === 'android') {
      await runPushToAndroid(rec.image_path, rec.video_path, -1);
    } else if (action === 'export-android') {
      await runExportAndroidMotionPhoto(rec.image_path, rec.video_path, -1);
    } else if (action === 'audit') {
      await runOfficialAudit(rec.pvt_path || rec.video_path || rec.image_path);
    } else if (action === 'photos') {
      await runImportToPhotos(rec.image_path, rec.video_path, rec.asset_id);
    } else if (action === 'airdrop') {
      await runAirDrop(rec.image_path, rec.video_path, rec.pvt_path);
    } else if (action === 'finder') {
      await runRevealInFinder(rec.pvt_path || rec.image_path);
    } else if (action === 'delete') {
      try {
        const updated = await invokeCommand('delete_history_record', { id });
        state.history = Array.isArray(updated) ? updated : state.history.filter((x) => x.id !== id);
        renderHistory();
        showToast(t('toast.recordDeleted'), 'info');
      } catch (err) {
        showToast(t('error.deleteRecord', { error: describeError(err) }), 'error');
      }
    }
  }

  // =========================================================================
  // Devices View (USB iPhone Detection)
  // =========================================================================

  async function refreshDevices(showFeedback = true) {
    try {
      const devices = await invokeCommand('list_connected_iphones');
      const next = Array.isArray(devices) ? devices : [];
      const changed = JSON.stringify(next) !== JSON.stringify(state.devices);
      state.devices = next;
      if (changed || showFeedback) renderDevices();
      if (showFeedback) {
        showToast(
          state.devices.length > 0
            ? t('toast.devicesFound', { count: state.devices.length })
            : t('toast.devicesNone'),
          state.devices.length > 0 ? 'success' : 'info'
        );
      }
    } catch (err) {
      if (showFeedback) {
        showToast(t('error.detectDevices', { error: describeError(err) }), 'error');
      }
    }
  }

  function renderDevices() {
    const count = state.devices.length;
    const connected = count > 0;

    dom.navDeviceDot.classList.toggle('connected', connected);
    dom.navDeviceDot.title = !connected ? t('devices.none')
      : count === 1 ? t('devices.connectedName', { name: state.devices[0].name }) : t('devices.connectedCount', { count });
    dom.navDeviceDot.setAttribute('aria-label', dom.navDeviceDot.title);

    if (!connected) {
      dom.deviceList.innerHTML = `
        <div class="quiet-empty">${escapeHtml(t('devices.emptyHint'))}</div>
      `;
      return;
    }

    dom.deviceList.innerHTML = state.devices.map((dev) => {
      const modelLabel = dev.marketing_name || dev.model;
      const versionPart = dev.ios_version ? ` · iOS ${dev.ios_version}` : '';
      const serialPart = dev.serial ? ` · ••••${dev.serial.slice(-4)}` : '';
      return `
      <div class="device-card">
        <div class="device-icon-box" aria-hidden="true">
          <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
            <rect x="5.5" y="2" width="9" height="16" rx="2.2" stroke="currentColor" stroke-width="1.5" />
            <path d="M8.5 4.2H11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            <circle cx="10" cy="15.3" r="0.8" fill="currentColor" />
          </svg>
        </div>
        <div class="device-info">
          <div class="device-name">${escapeHtml(dev.name)}</div>
          <div class="device-detail mono">${escapeHtml(modelLabel)}${escapeHtml(versionPart)}${escapeHtml(serialPart)}</div>
        </div>
        <span class="badge badge-neutral">${escapeHtml(dev.connection || 'USB')}</span>
      </div>
    `;
    }).join('');
  }

  async function loadIphoneVideos() {
    if (state.isLoadingIphoneVideos) return;
    state.isLoadingIphoneVideos = true;
    renderIphoneVideos();
    try {
      const videos = await invokeCommand('list_iphone_videos');
      state.iphoneVideos = Array.isArray(videos) ? videos : [];
      renderIphoneVideos();
      showToast(t('toast.videosLoaded', { count: state.iphoneVideos.length }), state.iphoneVideos.length > 0 ? 'success' : 'info');
    } catch (err) {
      showToast(t('error.listIphoneVideos', { error: describeError(err) }), 'error');
    } finally {
      state.isLoadingIphoneVideos = false;
      renderIphoneVideos();
    }
  }

  async function importIphoneVideo(itemName) {
    if (state.pullingVideoId) return;
    state.pullingVideoId = itemName;
    renderIphoneVideos();
    try {
      const res = await invokeCommand('pull_iphone_video', { itemName });
      if (res?.local_path) {
        showToast(t('toast.videoPulled', { name: itemName }), 'success');
        switchView('studio');
        await loadVideoPath(res.local_path);
      }
    } catch (err) {
      showToast(t('error.pullIphoneVideo', { error: describeError(err) }), 'error');
    } finally {
      state.pullingVideoId = null;
      renderIphoneVideos();
    }
  }

  function renderIphoneVideos() {
    if (!dom.iphoneVideoList) return;
    dom.btnLoadIphoneVideos.disabled = state.isLoadingIphoneVideos;
    dom.btnLoadIphoneVideosLabel.textContent = state.isLoadingIphoneVideos
      ? t('devices.loadingVideos')
      : t('devices.loadVideos');

    if (state.iphoneVideos.length === 0) {
      dom.iphoneVideoList.innerHTML = `
        <div class="quiet-empty">${escapeHtml(t('devices.videosEmptyHint'))}</div>
      `;
      return;
    }

    dom.iphoneVideoList.innerHTML = state.iphoneVideos.map((vid) => {
      const isPulling = state.pullingVideoId === vid.name;
      const dur = vid.duration_sec > 0 ? `${vid.duration_sec.toFixed(1)}s` : '—';
      const size = formatBytes(vid.size_bytes || 0);
      const dateStr = vid.created_at ? vid.created_at.slice(0, 16).replace('T', ' ') : '';
      return `
        <div class="iphone-video-row">
          <div class="iphone-video-info">
            <div class="iphone-video-name">${escapeHtml(vid.name)}</div>
            <div class="iphone-video-meta mono">${escapeHtml(dur)} · ${escapeHtml(size)}${dateStr ? ` · ${escapeHtml(dateStr)}` : ''}</div>
          </div>
          <button
            class="btn-secondary"
            type="button"
            data-pull-video="${escapeHtml(vid.name)}"
            ${state.pullingVideoId ? 'disabled' : ''}
          >
            ${isPulling ? t('devices.importingVideo') : t('devices.importToStudio')}
          </button>
        </div>
      `;
    }).join('');
  }

  // =========================================================================
  // Native Tauri v2 Drag-and-Drop + HTML5 Drag Feedback
  // =========================================================================

  /** One dropped video opens in the Studio. Several, or a folder, go to the list. */
  async function openDropped(paths) {
    if (!Array.isArray(paths) || paths.length === 0) return;
    const isVideo = (path) => VIDEO_EXTENSIONS.has(String(path).split('.').pop()?.toLowerCase());
    if (paths.length === 1 && isVideo(paths[0]) && state.view !== 'batch') loadVideoPath(paths[0]);
    else await addToBatch(paths);
  }

  // =========================================================================
  // Several Videos at Once
  // =========================================================================

  const batch = window.createBatchQueue({
    invoke: invokeCommand,
    startingClip,
    repairHelps: canSmooth,
    describeError,
    onChange: renderBatch,
    onConverted: () => loadHistory(),
  });

  async function addToBatch(paths) {
    try {
      const { videos, live_photos: livePhotos } = await invokeCommand('list_videos', { paths });
      if (livePhotos > 0) showToast(t('batch.livePhotosSkipped', { count: livePhotos }), 'info');
      if (videos.length === 0) {
        if (livePhotos === 0) showToast(t('batch.noVideos'), 'warn');
        return;
      }
      switchView('batch');
      await batch.add(videos);
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  async function chooseBatchVideos() {
    try {
      const paths = await invokeCommand('pick_video_files', { title: t('batch.pickerTitle'), filterName: t('empty.pickerFilter') });
      if (paths.length > 0) await addToBatch(paths);
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  async function chooseBatchFolder() {
    try {
      const folder = await invokeCommand('pick_video_folder', { title: t('batch.folderPickerTitle') });
      if (folder) await addToBatch([folder]);
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  function batchItemText(item) {
    if (item.state === 'failed') return item.error;
    if (item.state !== 'done') return t(item.state === 'working' ? 'batch.working' : 'batch.waiting');
    return t(item.record.wallpaper_ready ? 'batch.done' : 'badge.notForWallpaper');
  }

  function renderBatch() {
    const { items } = batch;
    dom.navBatch.hidden = items.length === 0 && state.view !== 'batch';
    dom.navBatchCount.hidden = items.length === 0;
    dom.navBatchCount.textContent = String(items.length);
    dom.batchList.innerHTML = items.map((item) => {
      const warn = item.state === 'done' && !item.record.wallpaper_ready;
      const dotClass = warn ? 'warn' : item.state;
      const button = (action, label) =>
        `<button class="btn-ghost btn-sm" type="button" data-batch="${action}" data-id="${item.id}">${escapeHtml(t(label))}</button>`;
      return `
        <div class="batch-row ${item.state} ${warn ? 'warn' : ''}">
          <div class="batch-thumb" ${item.thumbUrl ? `style="background-image:url('${escapeHtml(item.thumbUrl)}')"` : ''}></div>
          <div class="batch-copy">
            <div class="batch-name" title="${escapeHtml(item.path)}">${escapeHtml(item.name)}</div>
            <div class="batch-state"><span class="batch-dot ${dotClass}" aria-hidden="true"></span><span>${escapeHtml(batchItemText(item))}</span></div>
          </div>
          ${item.state === 'failed' ? button('retry', 'batch.retry') : ''}
          ${item.state === 'working' ? '' : button('edit', 'library.openInStudio') + button('remove', 'batch.remove')}
        </div>`;
    }).join('');

    const waiting = batch.count('waiting');
    const doneCount = batch.count('done');
    const failedCount = batch.count('failed');
    const unsaved = items.filter((item) => item.state === 'done' && !item.imported).length;
    dom.batchSummary.textContent = t('batch.summary', { done: doneCount, total: items.length });
    if (dom.batchProgress && dom.batchProgressFill) {
      const finished = doneCount + failedCount;
      const showBar = items.length > 0 && (batch.running || finished > 0);
      dom.batchProgress.hidden = !showBar;
      if (showBar) {
        const pct = Math.round((finished / Math.max(1, items.length)) * 100);
        dom.batchProgressFill.style.width = `${pct}%`;
      }
    }
    dom.batchOptions.classList.toggle('is-disabled', batch.running);
    dom.batchMute.disabled = batch.running;
    dom.batchKeepInfo.disabled = batch.running;
    dom.btnBatchClear.disabled = batch.running || items.length === 0;
    dom.btnBatchPhotos.hidden = isWindows() || batch.running || unsaved === 0;
    dom.btnBatchRun.textContent = batch.running ? t(batch.stopping ? 'batch.stopping' : 'batch.stop') : t('batch.convertAll', { count: waiting });
    dom.btnBatchRun.hidden = !batch.running && waiting === 0;
    dom.btnBatchRun.disabled = batch.stopping;
  }

  async function importBatchToPhotos() {
    dom.btnBatchPhotos.disabled = true;
    let added = 0;
    for (const item of batch.items.filter((one) => one.state === 'done' && !one.imported)) {
      const { image_path: imagePath, video_path: videoPath, asset_id: assetId } = item.record;
      // Stops at the first problem, such as missing permission: the others would fail the same way.
      if (!await runImportToPhotos(imagePath, videoPath, assetId, { quiet: true })) break;
      item.imported = true;
      added += 1;
    }
    dom.btnBatchPhotos.disabled = false;
    if (added > 0) showToast(t('batch.addedToPhotos', { count: added }), 'success');
    renderBatch();
  }

  /** `quiet` is for the check at the start: only a newer version is worth a message. */
  async function checkForUpdate({ quiet }) {
    dom.btnCheckUpdate.disabled = true;
    try {
      const { newer, current } = await invokeCommand('check_for_update');
      state.newerVersion = newer;
      if (newer) showToast(t('updates.found', { version: newer }), 'info');
      else if (!quiet) showToast(t('updates.newest', { version: current }), 'success');
    } catch (err) {
      if (!quiet) showToast(describeError(err), 'error');
    } finally {
      dom.btnCheckUpdate.disabled = false;
      renderSettings();
    }
  }

  async function checkAtStart() {
    if (!isTauri()) return;
    try {
      const { check_updates: wanted } = await invokeCommand('get_settings');
      if (wanted) await checkForUpdate({ quiet: true });
    } catch (err) {
      console.error(err); // Settings shows what is wrong when it is opened
    }
  }

  /** Files from Finder or Explorer. Some may have arrived before the page was ready. */
  async function openFromSystem() {
    const paths = await invokeCommand('take_opened_files');
    if (paths.length > 0) openDropped(paths);
  }

  async function setupDragAndDrop() {
    if (isTauri()) {
      await window.__TAURI__.event.listen('opened-files', openFromSystem);
      await openFromSystem();
    }
    // Tauri v2 native window drag-drop events
    if (window.__TAURI__?.event?.listen) {
      try {
        await window.__TAURI__.event.listen('tauri://drag-enter', () => {
          dom.dragOverlay.hidden = false;
        });
        await window.__TAURI__.event.listen('tauri://drag-leave', () => {
          dom.dragOverlay.hidden = true;
        });
        await window.__TAURI__.event.listen('tauri://drag-drop', (event) => {
          dom.dragOverlay.hidden = true;
          const paths = event?.payload?.paths || event?.payload;
          openDropped(paths);
        });
      } catch (err) {
        console.warn('Tauri drag-drop listener setup failed:', err);
      }
    }

    // Standard browser drag-over fallback (also prevents WebKit from navigating to dropped file)
    let dragDepth = 0;
    window.addEventListener('dragenter', (e) => {
      e.preventDefault();
      dragDepth += 1;
      dom.dragOverlay.hidden = false;
    });
    window.addEventListener('dragover', (e) => {
      e.preventDefault();
    });
    window.addEventListener('dragleave', (e) => {
      e.preventDefault();
      dragDepth = Math.max(0, dragDepth - 1);
      if (dragDepth === 0) {
        dom.dragOverlay.hidden = true;
      }
    });
    window.addEventListener('drop', (e) => {
      e.preventDefault();
      dragDepth = 0;
      dom.dragOverlay.hidden = true;
      if (!isTauri()) {
        openDropped([...e.dataTransfer?.files ?? []].map((file) => `/Users/demo/Movies/${file.name}`));
      }
    });
  }

  // =========================================================================
  // Keyboard Shortcuts (⌘O, ⌘E, ⌘I, ⌘⇧A, ⌘R, ⌘/, Esc)
  // =========================================================================

  function toggleShortcutsModal(forceOpen) {
    const shouldOpen = forceOpen !== undefined ? forceOpen : dom.shortcutsModal.hidden;
    dom.shortcutsModal.hidden = !shouldOpen;
  }

  // =========================================================================
  // Settings
  // =========================================================================

  async function toggleSettings(open = dom.settingsModal.hidden) {
    dom.settingsModal.hidden = !open;
    if (!open) {
      dom.btnSettings.focus();
      return;
    }
    toggleShortcutsModal(false);
    dom.btnCloseSettings.focus();
    await refreshSettings();
  }

  async function refreshSettings() {
    try {
      state.settings = await invokeCommand('get_settings');
      state.cache = await invokeCommand('get_cache_summary');
    } catch (err) {
      showToast(t('error.loadSettings', { error: describeError(err) }), 'error');
    }
    renderSettings();
  }

  function renderSettings() {
    const { settings, cache } = state;
    const size = (bytes) => (cache ? (bytes ? formatBytes(bytes) : '0 B') : '—');
    dom.btnOpenExport.textContent = t(isWindows() ? 'settings.openExplorer' : 'settings.openFinder');
    dom.settingsExportPath.textContent = settings ? settings.export_dir || settings.default_export_dir : '—';
    dom.btnOpenExport.disabled = !settings;
    dom.btnResetExport.hidden = !settings?.export_dir;
    dom.folderNameSelect.value = settings?.folder_name ?? 'name_first';
    dom.toggleUpdates.checked = Boolean(settings?.check_updates);
    dom.btnCheckUpdate.textContent = state.newerVersion ? t('updates.open', { version: state.newerVersion }) : t('updates.check');
    dom.settingsCacheTotal.textContent = size(cache?.total_bytes);
    dom.settingsCacheImports.textContent = size(cache?.imports_bytes);
    dom.settingsCacheStaging.textContent = size(cache?.staging_bytes);
    dom.btnClearCache.disabled = state.isClearingCache || !cache?.file_count;
  }

  async function chooseExportFolder() {
    try {
      const dir = await invokeCommand('pick_export_dir', { title: t('settings.pickerTitle') });
      if (!dir) return;
      await refreshSettings();
      showToast(t('toast.exportFolderChanged'), 'success');
    } catch (err) {
      showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
    }
  }

  async function resetExportFolder() {
    try {
      state.settings = await invokeCommand('reset_export_dir');
      renderSettings();
      showToast(t('toast.exportFolderReset'), 'success');
    } catch (err) {
      showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
    }
  }

  async function clearCache() {
    const before = state.cache?.total_bytes ?? 0;
    state.isClearingCache = true;
    renderSettings();
    try {
      state.cache = await invokeCommand('clear_cache');
      const freed = formatBytes(Math.max(1, before - state.cache.total_bytes));
      showToast(t(state.cache.file_count ? 'toast.cacheClearedPartly' : 'toast.cacheCleared', { size: freed }), 'success');
      loadHistory(); // entries made from an iPhone copy can no longer be edited
    } catch (err) {
      showToast(t('error.clearCache', { error: describeError(err) }), 'error');
    } finally {
      state.isClearingCache = false;
      renderSettings();
    }
  }

  function setupKeyboardShortcuts() {
    window.addEventListener('keydown', (e) => {
      if (state.fullscreenOpen) {
        if (e.key === 'Escape' || e.key.toLowerCase() === 'f') {
          e.preventDefault();
          closeFullscreenInspect();
        } else if (e.key === ' ') {
          e.preventDefault();
          playFullscreenPreview();
        }
        return;
      }
      if (e.key === 'Escape' && !dom.shortcutsModal.hidden) {
        e.preventDefault();
        toggleShortcutsModal(false);
        return;
      }
      if (!dom.settingsModal.hidden) {
        if (e.key === 'Escape' || ((e.metaKey || e.ctrlKey) && e.key === ',')) {
          e.preventDefault();
          toggleSettings(false);
        }
        return; // the page behind must not react
      }
      if (!dom.transferModal.hidden) {
        if (e.key === 'Escape') {
          e.preventDefault();
          closePhoneTransfer();
        }
        return;
      }

      if (e.key === ' ' && state.view === 'studio' && !e.target.closest('button, input, select, [role=button]')) {
        e.preventDefault();
        playPreview();
        return;
      }

      if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !e.metaKey && !e.ctrlKey && !e.altKey
        && state.view === 'studio' && state.metadata && !e.target.closest('input, textarea, select, [role=radio], [role=tab]')) {
        e.preventDefault();
        stepMainFrame((e.key === 'ArrowLeft' ? -1 : 1) * (e.shiftKey ? 10 : 1));
        return;
      }

      if (!e.metaKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === 'f' && state.view === 'studio' && state.metadata && !e.target.closest('input, textarea, select')) {
        e.preventDefault();
        openFullscreenInspect();
        return;
      }

      const mod = e.metaKey || e.ctrlKey;
      if (!mod) return;

      const key = e.key.toLowerCase();

      if (key === 'z' && state.view === 'studio' && state.metadata && !e.target.closest('input[type=text], textarea')) {
        e.preventDefault();
        goToStep(e.shiftKey ? 'redo' : 'undo');
      } else if (key === 'w' && !e.shiftKey && state.view === 'studio' && state.metadata) {
        e.preventDefault();
        closeCurrentVideo();
      } else if (key === 'o' && !e.shiftKey) {
        e.preventDefault();
        openVideoDialog();
      } else if (key === 'e' && !e.shiftKey) {
        e.preventDefault();
        if (state.metadata) {
          convertCurrentVideo();
        } else {
          showToast(t('toast.needVideo', { shortcut: isWindows() ? 'Ctrl+O' : '⌘O' }), 'info');
        }
      } else if (key === 'i' && !e.shiftKey && !isWindows()) {
        e.preventDefault();
        if (state.lastResult) {
          runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
        } else {
          showToast(t('toast.needLivePhotoImport'), 'info');
        }
      } else if (key === 'a' && e.shiftKey && !isWindows()) {
        e.preventDefault();
        if (state.lastResult) {
          runAirDrop(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.pvt_path);
        } else {
          showToast(t('toast.needLivePhotoAirdrop'), 'info');
        }
      } else if (key === 'r' && !e.shiftKey) {
        e.preventDefault();
        refreshDevices(true);
      } else if (e.key === '/') {
        e.preventDefault();
        toggleShortcutsModal();
      } else if (e.key === ',') {
        e.preventDefault();
        toggleSettings(true);
      }
    });
  }

  // =========================================================================
  // Event Binding & Boot
  // =========================================================================

  function bindEvents() {
    dom.navItems.forEach((btn) => {
      btn.addEventListener('click', () => switchView(btn.dataset.view));
    });

    dom.titleActionClose?.addEventListener('click', closeCurrentVideo);
    dom.titleActionOpen.addEventListener('click', openVideoDialog);
    dom.titleActionRefresh.addEventListener('click', () => refreshDevices(true));

    dom.btnEmptyOpen.addEventListener('click', (e) => {
      e.stopPropagation();
      openVideoDialog();
    });
    dom.btnEmptyBatch.addEventListener('click', (e) => {
      e.stopPropagation();
      chooseBatchVideos();
    });
    dom.btnEmptyFolder.addEventListener('click', (e) => {
      e.stopPropagation();
      chooseBatchFolder();
    });
    dom.batchKeepInfo.checked = true;
    dom.btnBatchAdd.addEventListener('click', chooseBatchVideos);
    dom.btnBatchClear.addEventListener('click', () => batch.clear());
    dom.btnBatchPhotos.addEventListener('click', importBatchToPhotos);
    dom.btnBatchRun.addEventListener('click', () => {
      if (batch.running) batch.stop();
      else batch.run({ mute: dom.batchMute.checked, keepInfo: dom.batchKeepInfo.checked });
    });
    dom.batchList.addEventListener('click', (e) => {
      const button = e.target.closest('[data-batch]');
      if (!button) return;
      const id = Number(button.dataset.id);
      if (button.dataset.batch === 'retry') batch.retry(id);
      else if (button.dataset.batch === 'remove') batch.remove(id);
      else loadVideoPath(batch.items.find((item) => item.id === id).path);
    });
    dom.toggleUpdates.addEventListener('change', async () => {
      try {
        await invokeCommand('set_check_updates', { enabled: dom.toggleUpdates.checked });
        state.settings = { ...state.settings, check_updates: dom.toggleUpdates.checked };
      } catch (err) {
        renderSettings();
        showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
      }
    });
    dom.btnCheckUpdate.addEventListener('click', () => {
      if (state.newerVersion) invokeCommand('open_download_page').catch((err) => showToast(describeError(err), 'error'));
      else checkForUpdate({ quiet: false });
    });
    dom.folderNameSelect.addEventListener('change', async () => {
      try {
        state.settings = await invokeCommand('set_folder_name', { naming: dom.folderNameSelect.value });
      } catch (err) {
        showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
      }
      renderSettings();
    });

    dom.btnEmptyUploadPhone.addEventListener('click', (e) => {
      e.stopPropagation();
      openPhoneUpload();
    });
    dom.btnEmptyIosToAndroid.addEventListener('click', (e) => {
      e.stopPropagation();
      convertIosLivePhotoToAndroidDialog();
    });
    dom.btnEmptyAndroidToIos.addEventListener('click', (e) => {
      e.stopPropagation();
      convertAndroidMotionPhotoToIosDialog();
    });
    // The menu inside the drop zone opens itself, not a video.
    dom.studioDropzone.addEventListener('click', (e) => {
      if (!e.target.closest('.menu')) openVideoDialog();
    });
    dom.studioDropzone.addEventListener('keydown', (e) => {
      if (e.target !== dom.studioDropzone) return;
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        openVideoDialog();
      }
    });

    dom.btnPlayPreview.addEventListener('click', () => playPreview());
    dom.btnLoopPreview.addEventListener('click', () => setLoopPreview(!state.loopPreview));
    dom.btnModeOriginal.addEventListener('click', () => setPreviewMode('original'));
    dom.btnModeLockscreen.addEventListener('click', () => setPreviewMode('iphone'));
    dom.btnModeIpad?.addEventListener('click', () => setPreviewMode('ipad'));
    dom.btnModeFoldable?.addEventListener('click', () => setPreviewMode('foldable'));
    dom.btnFullscreenInspect?.addEventListener('click', openFullscreenInspect);
    dom.screenFitCategories?.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-preview-cat]');
      if (!btn) return;
      setPreviewMode(btn.dataset.previewCat);
    });
    dom.btnFitForIphone?.addEventListener('click', () => {
      setPreviewMode('iphone');
      setDockTab('framing');
    });

    dom.dockTabs?.forEach((btn) => {
      btn.addEventListener('click', () => setDockTab(btn.dataset.dockTab));
    });
    dom.btnCollagePick1?.addEventListener('click', () => pickCollageVideo(0));
    dom.btnCollagePick2?.addEventListener('click', () => pickCollageVideo(1));
    dom.btnCollageRemove1?.addEventListener('click', () => removeCollageVideo(0));
    dom.btnCollageRemove2?.addEventListener('click', () => removeCollageVideo(1));
    dom.btnCollageClear?.addEventListener('click', clearCollage);
    // The switch is in the heading, which would close the section.
    dom.collageLayout?.addEventListener('click', (e) => e.preventDefault());
    dom.btnCollageRows?.addEventListener('click', () => setCollageLayout('rows'));
    dom.btnCollageColumns?.addEventListener('click', () => setCollageLayout('columns'));
    dom.collageCards.forEach((card, slot) => card?.addEventListener('click', (e) => {
      const button = e.target.closest('button');
      if (activeCollagePaths().length > 0 && (!button || button === dom.collageSelects[slot])) selectCollageSlot(slot);
    }));
    dom.rangePanelZoom?.addEventListener('input', () => {
      setPanelFraming(state.activeCollageSlot, { zoom: Number(dom.rangePanelZoom.value) / 100 });
    });
    dom.btnPanelReset?.addEventListener('click', () => setPanelFraming(state.activeCollageSlot, FULL_PANEL));
    dom.framingPresetButtons?.forEach((btn) => {
      btn.addEventListener('click', () => applyFramingPreset(btn.dataset.framePreset));
    });

    dom.btnFsPlay?.addEventListener('click', playFullscreenPreview);
    dom.btnFsOriginal?.addEventListener('click', () => setPreviewMode('original'));
    dom.btnFsLockscreen?.addEventListener('click', () => setPreviewMode('iphone'));
    dom.btnFsIpad?.addEventListener('click', () => setPreviewMode('ipad'));
    dom.btnFsFoldable?.addEventListener('click', () => setPreviewMode('foldable'));
    dom.btnFsToggleHud?.addEventListener('click', () => {
      state.fullscreenHudVisible = !state.fullscreenHudVisible;
      if (dom.fsHud) dom.fsHud.hidden = !state.fullscreenHudVisible;
    });
    dom.btnFsClose?.addEventListener('click', closeFullscreenInspect);

    dom.btnAuditPick?.addEventListener('click', pickAndAuditLivePhoto);
    dom.auditTools.querySelectorAll('[data-tool]').forEach((button) => {
      button.addEventListener('click', () => exportFromLivePhoto(button.dataset.tool));
    });
    dom.btnNewCover.addEventListener('click', replaceCover);
    dom.btnAuditEmptyPick?.addEventListener('click', pickAndAuditLivePhoto);
    [dom.btnAuditLatest, dom.btnAuditEmptyLatest].forEach((btn) => btn.addEventListener('click', () => {
      const target = latestAuditablePath();
      if (target) runOfficialAudit(target);
    }));
    dom.btnAuditFix.addEventListener('click', () => loadVideoPath(auditFixPath()));
    dom.btnAuditCopy?.addEventListener('click', async () => {
      if (!state.auditReport?.apple_status_dump) return;
      try {
        await navigator.clipboard.writeText(state.auditReport.apple_status_dump);
        showToast(t('audit.copiedDump'), 'success');
      } catch (_) {}
    });

    dom.togglePassthrough.addEventListener('change', () => {
      state.losslessPassthrough = dom.togglePassthrough.checked;
      state.keepOriginalChosen = state.losslessPassthrough;
      if (state.losslessPassthrough) {
        state.autoAdjustChanges = [];
        state.autoAdjustSnapshot = null;
      }
      discardLastResult();
      renderSourceSpecs();
      debouncedEvaluateWallpaper();
    });

    dom.toggleMute.addEventListener('change', () => {
      state.mute = dom.toggleMute.checked;
      discardLastResult();
      renderWaveform();
    });

    dom.btnSafeArea?.addEventListener('click', () => {
      state.safeAreaGuides = !state.safeAreaGuides;
      dom.btnSafeArea.setAttribute('aria-pressed', String(state.safeAreaGuides));
      if (dom.lockscreenSafeArea) {
        dom.lockscreenSafeArea.hidden = state.previewMode === 'original' || !state.safeAreaGuides;
      }
    });

    const setCompareOriginal = (active) => {
      if (state.comparingOriginal === active || !state.metadata) return;
      state.comparingOriginal = active;
      dom.btnCompareOriginal?.classList.toggle('comparing', active);
      if (active) {
        stopPreviewPlayback();
        if (state.rawPreviewUrl) dom.previewImage.src = state.rawPreviewUrl;
        dom.previewImage.style.cssText = '';
        dom.previewImage.hidden = false;
        dom.previewBackdrop.hidden = true;
        dom.collageStage.hidden = true;
      } else {
        if (state.turnedPreviewUrl) {
          dom.previewImage.src = state.turnedPreviewUrl;
          dom.previewBackdrop.src = state.turnedPreviewUrl;
        }
        renderAdjust();
        renderCollageUI();
      }
    };
    dom.btnCompareOriginal?.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      dom.btnCompareOriginal.setPointerCapture?.(e.pointerId);
      setCompareOriginal(true);
    });
    for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
      dom.btnCompareOriginal?.addEventListener(ev, () => setCompareOriginal(false));
    }
    window.addEventListener('resize', () => renderWaveform());
    dom.toggleKeepInfo.addEventListener('change', () => {
      state.keepInfo = dom.toggleKeepInfo.checked;
      discardLastResult();
    });

    dom.btnFixWallpaper.addEventListener('click', applyWallpaperFix);
    dom.btnAutofixReset.addEventListener('click', resetWallpaperFix);
    dom.btnConvert.addEventListener('click', convertCurrentVideo);

    dom.btnSendPhone.addEventListener('click', () => {
      if (!state.lastResult) return;
      openPhoneTransfer(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.pvt_path,
        state.metadata?.file_name,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnAuditResult?.addEventListener('click', () => {
      if (!state.lastResult) return;
      runOfficialAudit(state.lastResult.pvt_path || state.lastResult.video_path || state.lastResult.image_path);
    });

    dom.btnSendBluetooth?.addEventListener('click', () => {
      if (!state.lastResult) return;
      runSendViaBluetooth(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnCopyIcloud.addEventListener('click', () => {
      if (!state.lastResult) return;
      runCopyToIcloudPhotos(state.lastResult.image_path, state.lastResult.video_path);
    });

    dom.btnPushAndroid.addEventListener('click', () => {
      if (!state.lastResult) return;
      runPushToAndroid(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnExportAndroid.addEventListener('click', () => {
      if (!state.lastResult) return;
      runExportAndroidMotionPhoto(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnCloseTransfer.addEventListener('click', closePhoneTransfer);
    dom.transferModal.addEventListener('click', (e) => {
      if (e.target === dom.transferModal) closePhoneTransfer();
    });
    dom.btnCopyTransferUrl.addEventListener('click', async () => {
      if (!state.transferInfo?.url) return;
      try {
        await navigator.clipboard.writeText(state.transferInfo.url);
        showToast(t('transfer.copied'), 'success');
      } catch (_) {}
    });
    dom.btnTransferPushAndroid.addEventListener('click', async () => {
      if (!state.transferAndroidPath) return;
      try {
        const res = await invokeCommand('push_android_file', { motionJpgPath: state.transferAndroidPath });
        showToast(t('toast.androidPushed', { path: res.device_path }), 'success');
      } catch (err) {
        showToast(t('error.pushAndroid', { error: describeError(err) }), 'error');
      }
    });
    dom.btnTransferReveal.addEventListener('click', () => {
      if (state.transferAndroidPath) runRevealInFinder(state.transferAndroidPath);
    });

    dom.btnImportPhotos.addEventListener('click', () => {
      if (!state.lastResult) return;
      runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
    });

    dom.btnAirdrop.addEventListener('click', () => {
      if (!state.lastResult) return;
      runAirDrop(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.pvt_path);
    });

    dom.btnRevealFinder.addEventListener('click', () => {
      if (!state.lastResult) return;
      runRevealInFinder(state.lastResult.pvt_path || state.lastResult.image_path);
    });

    dom.librarySearchInput.addEventListener('input', () => {
      state.historyQuery = dom.librarySearchInput.value;
      renderHistory();
    });

    dom.libraryList.addEventListener('click', handleHistoryAction);
    dom.btnLibraryGotoStudio.addEventListener('click', () => switchView('studio'));

    dom.btnDevicesUploadPhone.addEventListener('click', openPhoneUpload);

    dom.btnOpenPhotosApp.addEventListener('click', async () => {
      try {
        await invokeCommand('open_photos_app');
        showToast(t('toast.openingPhotos'), 'info');
      } catch (err) {
        showToast(t('error.openPhotos', { error: describeError(err) }), 'error');
      }
    });

    dom.btnOpenImageCapture.addEventListener('click', async () => {
      try {
        await invokeCommand('open_image_capture_app');
        showToast(t('toast.openingImageCapture'), 'info');
      } catch (err) {
        showToast(t('error.openImageCapture', { error: describeError(err) }), 'error');
      }
    });

    dom.btnLoadIphoneVideos.addEventListener('click', loadIphoneVideos);

    dom.iphoneVideoList.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-pull-video]');
      if (!btn) return;
      importIphoneVideo(btn.dataset.pullVideo);
    });

    dom.btnSettings.addEventListener('click', () => toggleSettings(true));
    dom.btnCloseSettings.addEventListener('click', () => toggleSettings(false));
    dom.settingsModal.addEventListener('click', (e) => {
      if (e.target === dom.settingsModal) toggleSettings(false);
    });
    dom.btnChooseExport.addEventListener('click', chooseExportFolder);
    dom.btnResetExport.addEventListener('click', resetExportFolder);
    dom.btnClearCache.addEventListener('click', clearCache);
    dom.btnOpenExport.addEventListener('click', () => {
      if (state.settings) runRevealInFinder(state.settings.export_dir || state.settings.default_export_dir);
    });

    dom.btnShortcutsPopover.addEventListener('click', () => toggleShortcutsModal(true));
    dom.btnCloseShortcuts.addEventListener('click', () => toggleShortcutsModal(false));
    dom.shortcutsModal.addEventListener('click', (e) => {
      if (e.target === dom.shortcutsModal) toggleShortcutsModal(false);
    });

    dom.btnPermAllow.addEventListener('click', async () => {
      try {
        state.permissionStatus = await invokeCommand('request_photos_permission');
        renderPermissionGate();
        if (state.permissionStatus?.photos_ready) {
          showToast(t('toast.permissionGranted'), 'success');
        }
      } catch (_) {}
    });

    dom.btnPermSettings.addEventListener('click', async () => {
      try {
        await invokeCommand('open_privacy_settings');
        showToast(t('toast.openingSettings'), 'info');
      } catch (_) {}
    });

    dom.btnPermRecheck.addEventListener('click', () => refreshPermissions(true));

    dom.btnPermSkip.addEventListener('click', () => {
      state.permissionBypassed = true;
      renderPermissionGate();
    });

    window.addEventListener('focus', () => {
      if (state.permissionStatus?.requires_gate && !state.permissionBypassed) {
        refreshPermissions(false);
      }
    });
  }

  function setupLanguageMenu() {
    dom.languageSelect.replaceChildren(
      ...I18n.languages().map(({ code, name }) => new Option(name, code)),
    );
    dom.languageSelect.value = I18n.language;
    dom.languageSelect.addEventListener('change', () => I18n.setLanguage(dom.languageSelect.value));
    I18n.onChange(renderAll);
  }

  /** Redraws everything this file writes itself; I18n.apply() handles the static page text. */
  function renderPermissionGate() {
    if (!dom.permissionGate) return;
    const perm = state.permissionStatus;
    const show = Boolean(perm && perm.requires_gate && !state.permissionBypassed);
    dom.permissionGate.hidden = !show;
    if (!show) return;

    const isAsk = perm.photos === 'not_determined';
    dom.permissionDesc.textContent = isAsk ? t('perm.descAsk') : t('perm.descDenied');
    dom.btnPermAllow.hidden = !isAsk;
    dom.btnPermSettings.hidden = isAsk;
    dom.btnPermRecheck.hidden = isAsk;
  }

  async function refreshPermissions(showFeedback = false) {
    try {
      const perm = await invokeCommand('check_permissions');
      const wasGated = Boolean(state.permissionStatus?.requires_gate && !state.permissionBypassed);
      state.permissionStatus = perm;
      renderPermissionGate();
      if (perm?.photos_ready && (wasGated || showFeedback)) {
        showToast(t('toast.permissionGranted'), 'success');
      } else if (showFeedback && perm?.requires_gate) {
        showToast(t('toast.permissionStillDenied'), 'warn');
      }
    } catch (_) {
      // Do not trap the user if permission probing fails unexpectedly
    }
  }

  function renderAll() {
    dom.languageSelect.value = I18n.language;
    dom.viewTitle.textContent = t(`view.${state.view}`);
    renderPlatformUI();
    updateLockScreenClock();
    renderSourceSpecs();
    renderReadiness();
    renderAdjust();
    syncTimelineUI();
    renderConvertLabel();
    renderResult();
    renderBatch();
    renderHistory();
    renderDevices();
    renderIphoneVideos();
    renderPermissionGate();
    renderSettings();
    renderTransferModal();
    renderAuditReport();
    renderCollageUI();
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function init() {
    I18n.init();
    setupLanguageMenu();
    bindEvents();
    setupTimelineInteractions();
    setupAdjustInteractions();
    setupMotionXYPad();
    setupDragAndDrop().catch(console.error);
    checkAtStart();
    setupKeyboardShortcuts();
    renderPlatformUI();
    updateLockScreenClock();
    setInterval(updateLockScreenClock, 30_000);

    updateTitleBarActions();
    loadPlatformInfo();
    loadHistory();
    renderDevices();
    renderIphoneVideos();
    refreshDevices(false);
    refreshPermissions(false);
    // Notices a phone being plugged in or unplugged without a manual refresh.
    setInterval(() => {
      if (!document.hidden) refreshDevices(false);
    }, DEVICE_POLL_MS);
  }

  document.addEventListener('DOMContentLoaded', init);
})();
