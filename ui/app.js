/* ==========================================================================
   LivePhoto Studio — Frontend Controller (Vanilla ES2022, Zero Build Step)
   Integrates with Tauri v2 IPC + graceful browser mock fallback.
   ========================================================================== */

(() => {
  'use strict';

  const { t } = I18n;

  const VIEWS = ['studio', 'library', 'devices'];

  const DEVICE_POLL_MS = 4000;

  const VIDEO_EXTENSIONS = new Set(['mov', 'mp4', 'm4v']);

  // =========================================================================
  // Tauri v2 IPC Bridge with Graceful Mock Fallback
  // =========================================================================

  const isTauri = () => Boolean(window.__TAURI__?.core?.invoke);

  const mockStore = {
    history: [
      {
        id: 'demo-rec-1',
        asset_id: 'A7F2C91B-4E10-4D28-9B1A-84D2F019C812',
        created_at: '2026-12-24 14:20',
        source_name: 'Tokyo_Shibuya_Rain_4K60_HDR.mov',
        source_path: '/Users/demo/Movies/Tokyo_Shibuya_Rain_4K60_HDR.mov',
        image_path: '/Users/demo/Library/Application Support/LivePhotoStudio/outputs/demo-1.heic',
        video_path: '/Users/demo/Library/Application Support/LivePhotoStudio/outputs/demo-1.mov',
        pvt_path: '/Users/demo/Library/Application Support/LivePhotoStudio/outputs/demo-1.pvt',
        mode: 'passthrough',
        duration_sec: 2.4,
        width: 2160,
        height: 3840,
        fps: 60,
        wallpaper_ready: true,
        imported_to_photos: true,
        files_missing: false,
      },
    ],
    devices: [
      {
        id: '00008140-001A45283C84001C',
        name: 'iPhone 16 Pro',
        model: 'iPhone',
        connection: 'USB',
        serial: '00008140-001A45283C84001C',
        vendor_id: '0x05ac',
        product_id: '0x12a8',
      },
    ],
  };

  function renderMockFrameDataUrl(timeSec) {
    const canvas = document.createElement('canvas');
    canvas.width = 540;
    canvas.height = 960;
    const ctx = canvas.getContext('2d');
    const shift = (timeSec % 6) / 6;

    const grad = ctx.createLinearGradient(0, 0, 540, 960);
    grad.addColorStop(0, `hsl(${215 + shift * 24}, 58%, 22%)`);
    grad.addColorStop(0.55, `hsl(${252 + shift * 20}, 48%, 34%)`);
    grad.addColorStop(1, `hsl(${28 + shift * 18}, 74%, 52%)`);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, 540, 960);

    // Soft atmospheric orb that shifts gently with timeSec so scrubbing is visibly responsive
    const orbX = 270 + Math.sin(timeSec * 1.4) * 75;
    const orbY = 470 + Math.cos(timeSec * 1.1) * 48;
    const radial = ctx.createRadialGradient(orbX, orbY, 16, orbX, orbY, 220);
    radial.addColorStop(0, 'rgba(255, 224, 150, 0.72)');
    radial.addColorStop(0.5, 'rgba(255, 140, 120, 0.28)');
    radial.addColorStop(1, 'rgba(255, 140, 120, 0)');
    ctx.fillStyle = radial;
    ctx.fillRect(0, 0, 540, 960);

    // Horizon silhouette
    ctx.fillStyle = 'rgba(12, 14, 22, 0.65)';
    ctx.beginPath();
    ctx.moveTo(0, 720);
    ctx.quadraticCurveTo(160, 645 - Math.sin(timeSec) * 10, 320, 700);
    ctx.quadraticCurveTo(440, 738, 540, 678);
    ctx.lineTo(540, 960);
    ctx.lineTo(0, 960);
    ctx.closePath();
    ctx.fill();

    ctx.fillStyle = 'rgba(255, 255, 255, 0.78)';
    ctx.font = '600 18px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillText(`Demo Preview · t = ${timeSec.toFixed(2)}s`, 28, 922);

    return canvas.toDataURL('image/jpeg', 0.88);
  }

  // Mirrors crates/livephoto-core/src/wallpaper.rs, for previewing the UI in a browser only.
  function mockEvaluateWallpaper(metadata, startSec, durationSec, keyframeSec) {
    const duration = durationSec >= 1.5 && durationSec <= 3 ? 'pass'
      : durationSec >= 1 && durationSec <= 3.5 ? 'warn' : 'fail';
    const offset = keyframeSec - startSec;
    const checks = [
      { id: 'duration', status: duration },
      { id: 'codec', status: metadata.is_passthrough_compatible ? 'pass' : 'warn' },
      { id: 'fps', status: metadata.fps >= 24 ? 'pass' : 'warn' },
      { id: 'keyframe', status: offset >= 0 && offset <= durationSec ? 'pass' : 'fail' },
      { id: 'aspect', status: metadata.height >= metadata.width ? 'pass' : 'warn' },
    ];
    const penalty = { duration: duration === 'warn' ? 15 : 40, codec: 10, fps: 25, keyframe: 35, aspect: 10 };
    const score = checks.reduce((sum, c) => (c.status === 'pass' ? sum : sum - penalty[c.id]), 100);
    const recommended = Math.min(2.5, Math.max(0.5, metadata.duration_sec));
    return {
      ready: score >= 70 && checks.every((c) => c.status !== 'fail'),
      score: Math.max(0, score),
      recommended_start_sec: 0,
      recommended_duration_sec: recommended,
      recommended_keyframe_sec: recommended * 0.75,
      checks,
    };
  }

  async function invokeCommand(cmd, args = {}) {
    if (isTauri()) {
      return window.__TAURI__.core.invoke(cmd, args);
    }

    // Graceful browser mock mode for UI preview outside Tauri
    await new Promise((r) => setTimeout(r, 120));
    switch (cmd) {
      case 'pick_video_file':
        return '/Users/demo/Movies/Kyoto_Evening_4K60_HDR.mov';
      case 'probe_video': {
        const path = args.path || '/Users/demo/Movies/Kyoto_Evening_4K60_HDR.mov';
        const fileName = path.split('/').pop() || 'Demo_Video.mov';
        const metadata = {
          path,
          file_name: fileName,
          file_size_bytes: 48_620_000,
          duration_sec: 8.5,
          width: 2160,
          height: 3840,
          fps: 60,
          codec: 'HEVC (hvc1)',
          is_passthrough_compatible: true,
          is_hdr: true,
          rotation_degrees: 0,
          has_audio: true,
        };
        const readiness = mockEvaluateWallpaper(metadata, 0, 2.4, 1.2);
        return { metadata, readiness };
      }
      case 'evaluate_wallpaper':
        return mockEvaluateWallpaper(args.metadata, args.startSec, args.durationSec, args.keyframeSec);
      case 'extract_frame_preview':
        return {
          data_url: renderMockFrameDataUrl(args.timeSec ?? 0),
          actual_time_sec: args.timeSec ?? 0,
        };
      case 'convert_video': {
        const req = args.request;
        const assetId = crypto.randomUUID ? crypto.randomUUID().toUpperCase() : 'DEMO-ASSET-0001';
        const result = {
          asset_id: assetId,
          image_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.heic`,
          video_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.mov`,
          pvt_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.pvt`,
          mode: req.lossless_passthrough ? 'passthrough' : 'reencode',
          duration_sec: req.duration_sec,
          keyframe_offset_sec: Math.max(0, req.keyframe_sec - req.start_sec),
          width: state.metadata?.width || 2160,
          height: state.metadata?.height || 3840,
          fps: state.metadata?.fps || 60,
          frame_count: Math.round(req.duration_sec * (state.metadata?.fps || 60)),
          dropped_frames: 0,
        };
        const record = {
          id: `rec-${Date.now()}`,
          asset_id: assetId,
          created_at: new Date().toISOString().slice(0, 16).replace('T', ' '),
          source_name: state.metadata?.file_name || 'Demo_Video.mov',
          source_path: req.video_path,
          image_path: result.image_path,
          video_path: result.video_path,
          pvt_path: result.pvt_path,
          mode: result.mode,
          duration_sec: result.duration_sec,
          width: result.width,
          height: result.height,
          fps: result.fps,
          wallpaper_ready: Boolean(state.readiness?.ready),
          imported_to_photos: false,
          files_missing: false,
        };
        mockStore.history.unshift(record);
        return { result, history_record: record };
      }
      case 'import_to_photos': {
        const found = mockStore.history.find((h) => h.asset_id === args.assetId);
        if (found) found.imported_to_photos = true;
        return {
          success: true,
          channel: 'photos_icloud',
        };
      }
      case 'airdrop_live_photo':
        return {
          success: true,
          channel: 'airdrop',
        };
      case 'reveal_in_finder':
        return {
          success: true,
          channel: 'finder',
        };
      case 'open_photos_app':
        return null;
      case 'list_connected_iphones':
        return [...mockStore.devices];
      case 'get_history':
        return [...mockStore.history];
      case 'delete_history_record':
        mockStore.history = mockStore.history.filter((r) => r.id !== args.id);
        return [...mockStore.history];
      default:
        throw new Error(`Unknown command: ${cmd}`);
    }
  }

  // =========================================================================
  // Application State
  // =========================================================================

  const state = {
    view: 'studio',
    metadata: null,
    readiness: null,
    startSec: 0,
    durationSec: 2.4,
    keyframeSec: 1.2,
    losslessPassthrough: true,
    lockscreenMode: false,
    isConverting: false,
    lastResult: null,
    history: [],
    historyQuery: '',
    devices: [],
    frameReqId: 0,
    evalReqId: 0,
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
    titleDevicePill: $('title-device-pill'),
    titleDeviceDot: $('title-device-dot'),
    titleDeviceText: $('title-device-text'),
    titleActionOpen: $('title-action-open'),
    titleActionRefresh: $('title-action-refresh'),

    views: {
      studio: $('view-studio'),
      library: $('view-library'),
      devices: $('view-devices'),
    },

    studioEmpty: $('studio-empty'),
    studioDropzone: $('studio-dropzone'),
    btnEmptyOpen: $('btn-empty-open'),
    studioWorkspace: $('studio-workspace'),

    stageTimecode: $('stage-timecode'),
    btnModeOriginal: $('btn-mode-original'),
    btnModeLockscreen: $('btn-mode-lockscreen'),
    previewMediaWrap: $('preview-media-wrap'),
    previewImage: $('preview-image'),
    previewVideo: $('preview-video'),
    btnPlayPreview: $('btn-play-preview'),
    previewLoading: $('preview-loading'),
    lockscreenOverlay: $('lockscreen-overlay'),
    lsDate: $('ls-date'),
    lsTime: $('ls-time'),

    valStartSec: $('val-start-sec'),
    valDurationSec: $('val-duration-sec'),
    valDurationTag: $('val-duration-tag'),
    valKeyframeSec: $('val-keyframe-sec'),
    valTotalDuration: $('val-total-duration'),
    btnApplyRecommended: $('btn-apply-recommended'),

    timelineTrack: $('timeline-track'),
    timelineClip: $('timeline-clip'),
    handleStart: $('handle-start'),
    handleEnd: $('handle-end'),
    handleKeyframe: $('handle-keyframe'),
    rangeStart: $('range-start'),
    rangeDuration: $('range-duration'),
    rangeKeyframe: $('range-keyframe'),

    specBadges: $('spec-badges'),
    specResolution: $('spec-resolution'),
    specFps: $('spec-fps'),
    specCodec: $('spec-codec'),
    specSize: $('spec-size'),

    readinessScore: $('readiness-score'),
    readinessSummary: $('readiness-summary'),
    readinessChecks: $('readiness-checks'),

    togglePassthrough: $('toggle-passthrough'),
    btnConvert: $('btn-convert'),
    btnConvertLabel: $('btn-convert-label'),

    deliverySection: $('delivery-section'),
    resultMeta: $('result-meta'),
    btnImportPhotos: $('btn-import-photos'),
    btnAirdrop: $('btn-airdrop'),
    btnRevealFinder: $('btn-reveal-finder'),

    libraryEmpty: $('library-empty'),
    libraryList: $('library-list'),
    btnLibraryGotoStudio: $('btn-library-goto-studio'),

    deviceList: $('device-list'),
    btnOpenPhotosApp: $('btn-open-photos-app'),

    dragOverlay: $('drag-overlay'),
    btnShortcutsPopover: $('btn-shortcuts-popover'),
    shortcutsModal: $('shortcuts-modal'),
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
    dom.lsDate.textContent = I18n.formatDate(now, { weekday: 'long', month: 'long', day: 'numeric' });
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    dom.lsTime.textContent = `${hh}:${mm}`;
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

    if (viewName === 'library') {
      loadHistory();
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
    dom.titleActionOpen.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionRefresh.hidden = state.view !== 'devices';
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
      state.lastResult = null;
      state.losslessPassthrough = Boolean(metadata.is_passthrough_compatible);
      dom.togglePassthrough.checked = state.losslessPassthrough;

      // Apply recommended clip window & keyframe from backend
      const total = Math.max(0.5, Number(metadata.duration_sec) || 0.5);
      const recStart = clamp(Number(readiness?.recommended_start_sec) || 0, 0, Math.max(0, total - 0.5));
      const maxDur = Math.min(3.0, total - recStart);
      const recDur = clamp(Number(readiness?.recommended_duration_sec) || Math.min(2.4, total), Math.min(0.5, total), Math.max(0.5, maxDur));
      const recKey = clamp(Number(readiness?.recommended_keyframe_sec) || recStart + recDur * 0.5, recStart, recStart + recDur);

      state.startSec = round2(recStart);
      state.durationSec = round2(recDur);
      state.keyframeSec = round2(recKey);

      dom.studioEmpty.hidden = true;
      dom.studioWorkspace.hidden = false;
      dom.deliverySection.hidden = true;

      updateTitleBarActions();
      renderSourceSpecs();
      renderReadiness();
      syncTimelineUI();
      await requestFramePreview(state.keyframeSec);

      showToast(t('toast.loaded', { name: metadata.file_name }), 'success');
    } catch (err) {
      dom.previewLoading.hidden = true;
      showToast(t('error.readVideo', { error: describeError(err) }), 'error');
    }
  }

  async function requestFramePreview(timeSec) {
    if (!state.metadata) return;
    const reqId = ++state.frameReqId;
    dom.previewLoading.hidden = false;

    try {
      const res = await invokeCommand('extract_frame_preview', {
        path: state.metadata.path,
        timeSec,
        maxWidth: 1200,
      });
      if (reqId !== state.frameReqId) return;

      dom.previewImage.src = res.data_url;
      dom.stageTimecode.textContent = formatTimecode(res.actual_time_sec ?? timeSec);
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

  function stopPreviewPlayback() {
    dom.previewVideo.pause();
    dom.previewVideo.hidden = true;
    dom.btnPlayPreview.classList.remove('playing');
  }

  /** Plays the selected clip once and settles on the cover frame, like a Live Photo. */
  async function playPreview() {
    if (!state.metadata || !isTauri()) return;
    const video = dom.previewVideo;
    if (!video.hidden) {
      stopPreviewPlayback();
      return;
    }
    const src = window.__TAURI__.core.convertFileSrc(state.metadata.path);
    const end = state.startSec + state.durationSec;
    try {
      if (video.src !== src) video.src = src;
      video.currentTime = state.startSec;
      await video.play();
      video.hidden = false;
      dom.btnPlayPreview.classList.add('playing');
    } catch (err) {
      if (err.name === 'AbortError') return; // stopped before it began
      console.error(err);
      stopPreviewPlayback();
      showToast(t('error.playPreview'), 'error');
      return;
    }
    const watch = () => {
      if (video.hidden) return;
      if (video.ended || video.currentTime >= end) stopPreviewPlayback();
      else requestAnimationFrame(watch);
    };
    watch();
  }

  const debouncedFramePreview = debounce((timeSec) => {
    requestFramePreview(timeSec);
  }, 110);

  const debouncedEvaluateWallpaper = debounce(async () => {
    if (!state.metadata) return;
    const reqId = ++state.evalReqId;
    try {
      const readiness = await invokeCommand('evaluate_wallpaper', {
        metadata: state.metadata,
        startSec: state.startSec,
        durationSec: state.durationSec,
        keyframeSec: state.keyframeSec,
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

    const badges = [];
    if (m.is_hdr) {
      badges.push('<span class="badge badge-gold">HDR</span>');
    }
    if (m.is_passthrough_compatible) {
      badges.push(`<span class="badge badge-green">${t('badge.passthrough')}</span>`);
    } else {
      badges.push(`<span class="badge badge-orange">${t('badge.needsReencode')}</span>`);
    }
    dom.specBadges.innerHTML = badges.join('');
  }

  function checkIconSvg(status) {
    if (status === 'pass') {
      return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="8" fill="currentColor" opacity="0.16"/><path d="M6.5 10.2L8.9 12.6L13.7 7.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
    }
    if (status === 'warn') {
      return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><path d="M10 3.2L17.4 16H2.6L10 3.2Z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M10 8V11.5M10 13.8V14" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`;
    }
    return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="7.5" stroke="currentColor" stroke-width="1.6"/><path d="M7.5 7.5L12.5 12.5M12.5 7.5L7.5 12.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`;
  }

  function renderReadiness() {
    if (!state.readiness || !state.metadata) return;
    const r = I18n.describeReadiness(state.readiness, state.metadata, state);

    dom.readinessScore.textContent = t('inspector.score', { score: r.score });
    dom.readinessScore.className = 'score-pill';
    if (!r.ready || r.score < 60) {
      dom.readinessScore.classList.add('fail');
    } else if (r.score < 85) {
      dom.readinessScore.classList.add('warn');
    }

    dom.readinessSummary.textContent = r.summary || '';

    const items = (r.checks || []).map((item) => {
      const status = item.status === 'pass' || item.status === 'warn' || item.status === 'fail'
        ? item.status
        : 'warn';
      return `
        <li class="check-item">
          <span class="check-icon ${status}" aria-hidden="true">${checkIconSvg(status)}</span>
          <div class="check-body">
            <span class="check-label">${escapeHtml(item.label)}</span>
            <span class="check-detail">${escapeHtml(item.detail)}</span>
          </div>
        </li>
      `;
    });
    dom.readinessChecks.innerHTML = items.join('');
    updateRecommendedButtonVisibility();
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
    dom.btnApplyRecommended.hidden = !diff;
  }

  function syncTimelineUI() {
    const m = state.metadata;
    if (!m) return;

    const total = Math.max(0.5, Number(m.duration_sec) || 0.5);
    const maxClipDur = Math.min(3.5, total);
    const minClipDur = Math.min(0.8, total);

    state.durationSec = round2(clamp(state.durationSec, minClipDur, maxClipDur));
    state.startSec = round2(clamp(state.startSec, 0, Math.max(0, total - state.durationSec)));
    state.keyframeSec = round2(clamp(state.keyframeSec, state.startSec, state.startSec + state.durationSec));

    const startPct = (state.startSec / total) * 100;
    const widthPct = (state.durationSec / total) * 100;
    const keyPct = (state.keyframeSec / total) * 100;

    dom.timelineClip.style.left = `${startPct}%`;
    dom.timelineClip.style.width = `${widthPct}%`;

    const inSweetSpot = state.durationSec >= 1.5 && state.durationSec <= 3.0;
    dom.timelineClip.classList.toggle('sweet-spot', inSweetSpot);
    dom.valDurationTag.textContent = t(inSweetSpot ? 'timeline.idealLength' : 'timeline.suggestedLength');
    dom.valDurationTag.classList.toggle('warn', !inSweetSpot);

    dom.handleKeyframe.style.left = `${keyPct}%`;

    dom.valStartSec.textContent = `${state.startSec.toFixed(2)}s`;
    dom.valDurationSec.textContent = `${state.durationSec.toFixed(2)}s`;
    dom.valKeyframeSec.textContent = `${state.keyframeSec.toFixed(2)}s`;
    dom.valTotalDuration.textContent = `${total.toFixed(1)}s`;
    dom.stageTimecode.textContent = formatTimecode(state.keyframeSec);

    dom.rangeStart.max = String(round2(Math.max(0, total - state.durationSec)));
    dom.rangeStart.value = String(state.startSec);

    dom.rangeDuration.min = String(round2(minClipDur));
    dom.rangeDuration.max = String(round2(maxClipDur));
    dom.rangeDuration.value = String(state.durationSec);

    dom.rangeKeyframe.min = String(state.startSec);
    dom.rangeKeyframe.max = String(round2(state.startSec + state.durationSec));
    dom.rangeKeyframe.value = String(state.keyframeSec);

    updateRecommendedButtonVisibility();
  }

  function setTimelineValues({ startSec, durationSec, keyframeSec }, refreshFrame = false) {
    if (startSec !== undefined) state.startSec = startSec;
    if (durationSec !== undefined) state.durationSec = durationSec;
    if (keyframeSec !== undefined) state.keyframeSec = keyframeSec;
    stopPreviewPlayback();

    // Reset previous conversion card if user adjusts trim after converting
    if (state.lastResult) {
      state.lastResult = null;
      dom.deliverySection.hidden = true;
    }

    syncTimelineUI();
    debouncedEvaluateWallpaper();
    if (refreshFrame) {
      debouncedFramePreview(state.keyframeSec);
    }
  }

  function setupTimelineInteractions() {
    let dragMode = null; // 'clip' | 'start' | 'end' | 'keyframe'
    let dragOriginX = 0;
    let initStart = 0;
    let initDuration = 0;

    function clientXToSec(clientX) {
      const rect = dom.timelineTrack.getBoundingClientRect();
      const ratio = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      const total = Math.max(0.5, state.metadata?.duration_sec || 0.5);
      return ratio * total;
    }

    dom.handleKeyframe.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      dragMode = 'keyframe';
      dom.handleKeyframe.setPointerCapture(e.pointerId);
    });

    dom.handleStart.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      dragMode = 'start';
      initStart = state.startSec;
      initDuration = state.durationSec;
      dom.handleStart.setPointerCapture(e.pointerId);
    });

    dom.handleEnd.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      dragMode = 'end';
      initStart = state.startSec;
      initDuration = state.durationSec;
      dom.handleEnd.setPointerCapture(e.pointerId);
    });

    dom.timelineClip.addEventListener('pointerdown', (e) => {
      if (e.target === dom.handleStart || e.target === dom.handleEnd) return;
      e.stopPropagation();
      dragMode = 'clip';
      dragOriginX = e.clientX;
      initStart = state.startSec;
      initDuration = state.durationSec;
      dom.timelineClip.setPointerCapture(e.pointerId);
    });

    dom.timelineTrack.addEventListener('pointerdown', (e) => {
      if (!state.metadata) return;
      if (e.target !== dom.timelineTrack) return;
      const sec = clientXToSec(e.clientX);
      const total = Math.max(0.5, state.metadata.duration_sec);
      // Move clip center or keyframe depending on whether click is inside clip
      if (sec >= state.startSec && sec <= state.startSec + state.durationSec) {
        setTimelineValues({ keyframeSec: round2(sec) }, true);
      } else {
        const nextStart = clamp(sec - state.durationSec * 0.5, 0, Math.max(0, total - state.durationSec));
        const keyOffset = state.keyframeSec - state.startSec;
        setTimelineValues({
          startSec: round2(nextStart),
          keyframeSec: round2(nextStart + keyOffset),
        }, true);
      }
    });

    window.addEventListener('pointermove', (e) => {
      if (!dragMode || !state.metadata) return;
      const total = Math.max(0.5, state.metadata.duration_sec);
      const minDur = Math.min(0.8, total);
      const maxDur = Math.min(3.5, total);

      if (dragMode === 'keyframe') {
        const sec = clamp(clientXToSec(e.clientX), state.startSec, state.startSec + state.durationSec);
        setTimelineValues({ keyframeSec: round2(sec) }, true);
      } else if (dragMode === 'clip') {
        const rect = dom.timelineTrack.getBoundingClientRect();
        const deltaSec = ((e.clientX - dragOriginX) / Math.max(1, rect.width)) * total;
        const nextStart = clamp(initStart + deltaSec, 0, Math.max(0, total - initDuration));
        const keyOffset = state.keyframeSec - state.startSec;
        setTimelineValues({
          startSec: round2(nextStart),
          keyframeSec: round2(nextStart + keyOffset),
        }, true);
      } else if (dragMode === 'start') {
        const endSec = initStart + initDuration;
        const sec = clamp(clientXToSec(e.clientX), Math.max(0, endSec - maxDur), endSec - minDur);
        const nextDur = endSec - sec;
        const nextKey = clamp(state.keyframeSec, sec, endSec);
        setTimelineValues({
          startSec: round2(sec),
          durationSec: round2(nextDur),
          keyframeSec: round2(nextKey),
        }, true);
      } else if (dragMode === 'end') {
        const sec = clamp(clientXToSec(e.clientX), initStart + minDur, Math.min(total, initStart + maxDur));
        const nextDur = sec - initStart;
        const nextKey = clamp(state.keyframeSec, initStart, sec);
        setTimelineValues({
          durationSec: round2(nextDur),
          keyframeSec: round2(nextKey),
        }, true);
      }
    });

    window.addEventListener('pointerup', () => {
      dragMode = null;
    });

    // Synced precision sliders
    dom.rangeStart.addEventListener('input', () => {
      const nextStart = Number(dom.rangeStart.value);
      const keyOffset = state.keyframeSec - state.startSec;
      setTimelineValues({
        startSec: round2(nextStart),
        keyframeSec: round2(nextStart + keyOffset),
      }, true);
    });

    dom.rangeDuration.addEventListener('input', () => {
      const nextDur = Number(dom.rangeDuration.value);
      setTimelineValues({ durationSec: round2(nextDur) }, false);
    });

    dom.rangeKeyframe.addEventListener('input', () => {
      const nextKey = Number(dom.rangeKeyframe.value);
      setTimelineValues({ keyframeSec: round2(nextKey) }, true);
    });

    dom.btnApplyRecommended.addEventListener('click', () => {
      if (!state.readiness) return;
      setTimelineValues({
        startSec: round2(state.readiness.recommended_start_sec),
        durationSec: round2(state.readiness.recommended_duration_sec),
        keyframeSec: round2(state.readiness.recommended_keyframe_sec),
      }, true);
      showToast(t('toast.recommendedApplied'), 'success');
    });
  }

  // =========================================================================
  // Lock Screen Preview Mode Toggle
  // =========================================================================

  function setLockscreenMode(enabled) {
    state.lockscreenMode = enabled;
    dom.btnModeOriginal.classList.toggle('active', !enabled);
    dom.btnModeOriginal.setAttribute('aria-selected', String(!enabled));
    dom.btnModeLockscreen.classList.toggle('active', enabled);
    dom.btnModeLockscreen.setAttribute('aria-selected', String(enabled));

    dom.previewMediaWrap.classList.toggle('lockscreen-mode', enabled);
    dom.lockscreenOverlay.hidden = !enabled;
    if (enabled) {
      updateLockScreenClock();
    }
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
      mode: t(result.mode === 'passthrough' ? 'convert.modePassthrough' : 'convert.modeReencode'),
      frames: result.dropped_frames,
      duration: result.duration_sec.toFixed(2),
    });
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
        lossless_passthrough: dom.togglePassthrough.checked,
        output_dir: null,
      };

      const { result } = await invokeCommand('convert_video', { request });
      state.lastResult = result;

      renderResult();
      dom.deliverySection.hidden = false;
      dom.deliverySection.scrollIntoView({ behavior: 'smooth', block: 'nearest' });

      showToast(t('toast.converted'), 'success');
      loadHistory();
    } catch (err) {
      showToast(t('error.convert', { error: describeError(err) }), 'error');
    } finally {
      state.isConverting = false;
      dom.btnConvert.disabled = false;
      renderConvertLabel();
    }
  }

  async function runImportToPhotos(imagePath, videoPath, assetId) {
    try {
      const outcome = await invokeCommand('import_to_photos', {
        imagePath,
        videoPath,
        assetId,
      });
      showToast(t('outcome.photos_icloud'), outcome.success ? 'success' : 'warn');
      loadHistory();
    } catch (err) {
      showToast(t('error.import', { error: describeError(err) }), 'error');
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

  async function runRevealInFinder(path) {
    try {
      const outcome = await invokeCommand('reveal_in_finder', { path });
      showToast(t('outcome.finder'), outcome.success ? 'info' : 'warn');
    } catch (err) {
      showToast(t('error.finder', { error: describeError(err) }), 'error');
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
    } catch (err) {
      showToast(t('error.loadHistory', { error: describeError(err) }), 'error');
    }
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

    dom.libraryList.innerHTML = filtered.map((rec) => {
      const isPassthrough = rec.mode === 'passthrough';
      const disabledAttr = rec.files_missing ? 'disabled' : '';
      return `
        <article class="history-card" data-id="${escapeHtml(rec.id)}">
          <div class="history-card-top">
            <div class="history-title-wrap">
              <div class="history-name" title="${escapeHtml(rec.source_name)}">${escapeHtml(rec.source_name)}</div>
              <div class="history-meta mono">
                ${rec.width}×${rec.height} · ${Number(rec.fps).toFixed(0)}fps · ${Number(rec.duration_sec).toFixed(2)}s · ${escapeHtml(rec.created_at)}
              </div>
            </div>
          </div>

          <div class="history-badges">
            ${isPassthrough ? `<span class="badge badge-green">${t('badge.passthrough')}</span>` : `<span class="badge badge-neutral">${t('badge.reencoded')}</span>`}
            ${rec.wallpaper_ready ? `<span class="badge badge-gold">${t('badge.wallpaperReady')}</span>` : ''}
            ${rec.imported_to_photos ? `<span class="badge badge-blue">${t('badge.imported')}</span>` : ''}
            ${rec.files_missing ? `<span class="badge badge-red">${t('badge.filesMissing')}</span>` : ''}
          </div>

          <div class="history-actions">
            <button class="btn-secondary" data-action="photos" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.import')}</button>
            <button class="btn-secondary" data-action="airdrop" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>AirDrop</button>
            <button class="btn-secondary" data-action="finder" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.finder')}</button>
            <button class="btn-ghost btn-danger-ghost" data-action="delete" data-id="${escapeHtml(rec.id)}" type="button">${t('library.delete')}</button>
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

    if (action === 'photos') {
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
    dom.navDeviceDot.title = connected ? t('devices.connectedName', { name: state.devices[0].name }) : t('devices.none');
    dom.titleDeviceDot.classList.toggle('connected', connected);
    dom.titleDeviceText.textContent = connected
      ? count === 1
        ? state.devices[0].name
        : t('devices.connectedCount', { count })
      : t('devices.notConnected');

    if (!connected) {
      dom.deviceList.innerHTML = `
        <div class="device-card device-card-empty">
          <div style="display:flex;align-items:center;gap:12px;">
            <div class="device-icon-box" aria-hidden="true">
              <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
                <rect x="5.5" y="2" width="9" height="16" rx="2.2" stroke="currentColor" stroke-width="1.5" />
                <path d="M8.5 4.2H11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
              </svg>
            </div>
            <div class="device-info">
              <div class="device-name">${t('devices.emptyTitle')}</div>
              <div class="device-detail">${t('devices.emptyHint')}</div>
            </div>
          </div>
          <button class="btn-secondary" id="btn-empty-refresh-devices" type="button">${t('devices.checkAgain')}</button>
        </div>
      `;
      const btn = $('btn-empty-refresh-devices');
      if (btn) btn.addEventListener('click', () => refreshDevices(true));
      return;
    }

    dom.deviceList.innerHTML = state.devices.map((dev) => `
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
          <div class="device-detail mono">${escapeHtml(dev.model)}${dev.serial ? ` · ••••${escapeHtml(dev.serial.slice(-4))}` : ''}</div>
        </div>
        <span class="badge badge-green">${escapeHtml(dev.connection || 'USB')}</span>
      </div>
    `).join('');
  }

  // =========================================================================
  // Native Tauri v2 Drag-and-Drop + HTML5 Drag Feedback
  // =========================================================================

  function extractFirstVideoPath(paths) {
    if (!Array.isArray(paths) || paths.length === 0) return null;
    for (const p of paths) {
      const ext = String(p).split('.').pop()?.toLowerCase() || '';
      if (VIDEO_EXTENSIONS.has(ext)) return p;
    }
    return paths[0];
  }

  async function setupDragAndDrop() {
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
          const videoPath = extractFirstVideoPath(paths);
          if (videoPath) {
            loadVideoPath(videoPath);
          }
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
        const file = e.dataTransfer?.files?.[0];
        if (file) {
          loadVideoPath(`/Users/demo/Movies/${file.name}`);
        }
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

  function setupKeyboardShortcuts() {
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && !dom.shortcutsModal.hidden) {
        e.preventDefault();
        toggleShortcutsModal(false);
        return;
      }

      if (e.key === ' ' && state.view === 'studio' && !e.target.closest('button, input, select, [role=button]')) {
        e.preventDefault();
        playPreview();
        return;
      }

      const mod = e.metaKey || e.ctrlKey;
      if (!mod) return;

      const key = e.key.toLowerCase();

      if (key === 'o' && !e.shiftKey) {
        e.preventDefault();
        openVideoDialog();
      } else if (key === 'e' && !e.shiftKey) {
        e.preventDefault();
        if (state.metadata) {
          convertCurrentVideo();
        } else {
          showToast(t('toast.needVideo'), 'info');
        }
      } else if (key === 'i' && !e.shiftKey) {
        e.preventDefault();
        if (state.lastResult) {
          runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
        } else {
          showToast(t('toast.needLivePhotoImport'), 'info');
        }
      } else if (key === 'a' && e.shiftKey) {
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

    dom.titleDevicePill.addEventListener('click', () => switchView('devices'));
    dom.titleActionOpen.addEventListener('click', openVideoDialog);
    dom.titleActionRefresh.addEventListener('click', () => refreshDevices(true));

    dom.btnEmptyOpen.addEventListener('click', (e) => {
      e.stopPropagation();
      openVideoDialog();
    });
    dom.studioDropzone.addEventListener('click', openVideoDialog);
    dom.studioDropzone.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        openVideoDialog();
      }
    });

    dom.btnPlayPreview.addEventListener('click', playPreview);
    dom.btnModeOriginal.addEventListener('click', () => setLockscreenMode(false));
    dom.btnModeLockscreen.addEventListener('click', () => setLockscreenMode(true));

    dom.togglePassthrough.addEventListener('change', () => {
      state.losslessPassthrough = dom.togglePassthrough.checked;
    });

    dom.btnConvert.addEventListener('click', convertCurrentVideo);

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

    dom.btnOpenPhotosApp.addEventListener('click', async () => {
      try {
        await invokeCommand('open_photos_app');
        showToast(t('toast.openingPhotos'), 'info');
      } catch (err) {
        showToast(t('error.openPhotos', { error: describeError(err) }), 'error');
      }
    });

    dom.btnShortcutsPopover.addEventListener('click', () => toggleShortcutsModal(true));
    dom.btnCloseShortcuts.addEventListener('click', () => toggleShortcutsModal(false));
    dom.shortcutsModal.addEventListener('click', (e) => {
      if (e.target === dom.shortcutsModal) toggleShortcutsModal(false);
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
  function renderAll() {
    dom.languageSelect.value = I18n.language;
    dom.viewTitle.textContent = t(`view.${state.view}`);
    updateLockScreenClock();
    renderSourceSpecs();
    renderReadiness();
    syncTimelineUI();
    renderConvertLabel();
    renderResult();
    renderHistory();
    renderDevices();
  }

  function init() {
    I18n.init();
    setupLanguageMenu();
    bindEvents();
    setupTimelineInteractions();
    setupDragAndDrop();
    setupKeyboardShortcuts();
    updateLockScreenClock();
    setInterval(updateLockScreenClock, 30_000);

    updateTitleBarActions();
    loadHistory();
    renderDevices();
    refreshDevices(false);
    // Notices a phone being plugged in or unplugged without a manual refresh.
    setInterval(() => {
      if (!document.hidden) refreshDevices(false);
    }, DEVICE_POLL_MS);
  }

  document.addEventListener('DOMContentLoaded', init);
})();
