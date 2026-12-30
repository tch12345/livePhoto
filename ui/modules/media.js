/* ==========================================================================
   LivePhoto Studio — Video loading, probing, filmstrip, waveform, frame preview, and playback.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { LOCK_SCREEN_LEAD_FRAMES, WAKE_FPS, NO_EDIT, isTauri, invokeCommand, FILMSTRIP_FRAMES, state, dom, formatTimecode, clamp, round2, round3, debounce, describeError, showToast } = LP;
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
      LP.setTimelineValues({ startSec: found.start_sec, durationSec: found.duration_sec, keyframeSec: round3(found.keyframe_sec) }, true);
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
      LP.switchView('studio');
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
      state.timelineStart = null;
      state.comparingOriginal = false;
      state.rawPreviewUrl = null;
      state.turnedPreviewUrl = null;
      state.hoverCache.clear();
      if (dom.timelineHoverPip) dom.timelineHoverPip.hidden = true;
      LP.resetCollage();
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

      LP.updateTitleBarActions();
      LP.renderSourceSpecs();
      LP.renderReadiness();
      LP.renderAdjust();
      LP.syncTimelineUI();
      debouncedAnalyzeMotion();
      if (LP.isEdited()) debouncedEvaluateWallpaper();
      LP.syncTimelineUI();
      LP.undoSteps.reset(LP.currentStep());
      LP.renderUndo();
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
        const url = await LP.turnPicture(found);
        if (!isCurrent()) return;
        image.src = url;
        // Until its own frame is ready, a place shows the latest one, so the strip is never empty.
        for (const later of frames.slice(index + 1)) later.src = url;
        if (index === 0) {
          inner.replaceChildren(...frames);
          dom.filmstrip.replaceChildren(inner);
          LP.syncTimelineUI();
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

    const win = LP.timelineWindow();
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
    const collageActive = LP.activeCollagePaths().length > 0;
    const panel0Cover = collageActive ? state.collagePanels[0]?.coverSec : null;
    const mainTime = panel0Cover != null ? panel0Cover : LP.shownMoment(timeSec);

    try {
      const res = await invokeCommand('extract_frame_preview', {
        path: state.metadata.path,
        timeSec: mainTime,
        maxWidth: 1200,
      });
      const picture = await LP.turnPicture(res.data_url);
      if (reqId !== state.frameReqId) return;

      state.rawPreviewUrl = res.data_url;
      state.turnedPreviewUrl = picture;
      refreshCollageStills(reqId);
      if (!state.comparingOriginal) {
        dom.previewImage.src = picture;
        dom.previewBackdrop.src = picture;
      }
      dom.stageTimecode.textContent = formatTimecode(LP.playback() === 'forward' ? (panel0Cover != null ? timeSec : res.actual_time_sec ?? timeSec) : timeSec);
      LP.renderCollageUI();
      if (state.fullscreenOpen) LP.syncFullscreenPreview();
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
    await Promise.all(state.collageSlots.map(async (slot, idx) => {
      if (!slot) return;
      const custom = state.collagePanels[idx + 1]?.coverSec;
      const timeSec = custom != null ? clamp(custom, 0, Math.max(0.1, slot.duration || 2)) : collageStillSec(slot.duration);
      try {
        const frame = await invokeCommand('extract_frame_preview', { path: slot.path, timeSec, maxWidth: 900 });
        if (reqId === state.frameReqId) slot.thumbUrl = frame.data_url;
      } catch (err) {
        console.error(err); // the earlier picture stays
      }
    }));
    if (reqId === state.frameReqId && LP.activeCollagePaths().length > 0) LP.renderCollageUI();
  }

  const panelStillReqs = [0, 0, 0];

  /** Updates only the chosen collage panel's preview image when scrubbing its resting frame. */
  async function refreshPanelStill(slot) {
    if (!state.metadata) return;
    const req = ++panelStillReqs[slot];
    const timeSec = LP.panelCoverSec(slot);
    if (slot === 0) {
      try {
        const res = await invokeCommand('extract_frame_preview', {
          path: state.metadata.path,
          timeSec,
          maxWidth: 1200,
        });
        const picture = await LP.turnPicture(res.data_url);
        if (req !== panelStillReqs[0] || !state.metadata) return;
        state.rawPreviewUrl = res.data_url;
        state.turnedPreviewUrl = picture;
        if (!state.comparingOriginal) {
          dom.previewImage.src = picture;
          dom.previewBackdrop.src = picture;
        }
        LP.renderCollageUI();
        if (state.fullscreenOpen) LP.syncFullscreenPreview();
      } catch (err) {
        console.error(err);
      }
      return;
    }
    const video = state.collageSlots[slot - 1];
    if (!video) return;
    try {
      const frame = await invokeCommand('extract_frame_preview', { path: video.path, timeSec, maxWidth: 900 });
      if (req !== panelStillReqs[slot] || state.collageSlots[slot - 1]?.path !== video.path) return;
      video.thumbUrl = frame.data_url;
      LP.renderCollageUI();
      if (state.fullscreenOpen) LP.syncFullscreenPreview();
    } catch (err) {
      console.error(err);
    }
  }

  const debouncedPanelStill = debounce((slot) => {
    refreshPanelStill(slot);
  }, 70);

  /** What to play and where: a collage is one movie over all panels, so its videos cannot drift apart. */
  async function previewPlayer(toVideoEnd) {
    const collage = !dom.collageStage.hidden;
    if (toVideoEnd) {
      const video = collage ? dom.collageStage.querySelector('.collage-panel video') : dom.previewVideo;
      return { video, path: state.metadata.path, start: state.startSec, baked: false };
    }
    return { video: collage ? dom.collageStage.querySelector('.collage-movie') : dom.previewVideo, ...await LP.clipToPlay() };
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
    state.playing = null;
    dom.btnPlayPreview.classList.remove('playing');
    LP.renderPickButton();
  }

  /**
   * While a handle is dragged the video itself stands on the moment under it. That is much quicker than reading a picture
   * for every place. It seeks once at a time and always goes on to the newest place.
   */
  const scrub = { isOn: false, wanted: null, isSeeking: false };

  const isScrubbing = () => scrub.isOn;

  function startScrub() {
    if (scrub.isOn || !state.metadata) return;
    stopPreviewPlayback();
    scrub.isOn = true;
  }

  async function scrubTo(sec) {
    // The page plays a file as it is, so a turned video or a collage still needs pictures.
    if (!isTauri() || !dom.collageStage.hidden || LP.isTurned() || state.comparingOriginal) {
      debouncedFramePreview(state.keyframeSec);
      return;
    }
    scrub.wanted = sec;
    if (scrub.isSeeking) return;
    scrub.isSeeking = true;
    const id = state.playId;
    const video = dom.previewVideo;
    try {
      const src = window.__TAURI__.core.convertFileSrc(state.metadata.path);
      if (video.src !== src) video.src = src;
      while (scrub.wanted !== null && id === state.playId) {
        const next = scrub.wanted;
        scrub.wanted = null;
        await seekVideo(video, next);
        if (id === state.playId) video.hidden = false;
      }
    } catch (err) {
      console.warn('scrubbing failed:', err);
      if (id === state.playId) {
        video.hidden = true;
        debouncedFramePreview(state.keyframeSec);
      }
    } finally {
      scrub.isSeeking = false;
    }
  }

  /** Reads the exact main frame, and takes the video away once it is there. */
  async function endScrub() {
    if (!scrub.isOn) return;
    scrub.isOn = false;
    scrub.wanted = null;
    const id = state.playId;
    await requestFramePreview(state.keyframeSec);
    if (id === state.playId && !scrub.isOn) dom.previewVideo.hidden = true;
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

  /** Changes the speed only when it can be seen: each change can cost a picture. */
  function setRate(video, rate) {
    if (Math.abs(video.playbackRate - rate) > 0.08 * rate) video.playbackRate = rate;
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
    LP.renderPickButton();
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
    const { video, path, start, baked } = await previewPlayer(toVideoEnd);
    if (over()) return;
    const outFps = Math.max(1, LP.writtenFps() || 30);
    const wakeTarget = LP.wakeTargetSec();
    const wakeCoverFrame = Math.max(LOCK_SCREEN_LEAD_FRAMES, Math.round(wakeTarget * WAKE_FPS) - 2);
    const bakedCover = LP.wakeFitMode() === 'wake'
      ? (wakeCoverFrame / WAKE_FPS)
      : clamp((state.keyframeSec - state.startSec) / LP.wakeTimeScale(), 0.05, LP.wakeOutputDuration());
    const length = baked
      ? (wakes ? bakedCover : LP.wakeOutputDuration())
      : previewLength(toVideoEnd);
    const lockWindow = wakes
      ? Math.min(LOCK_SCREEN_LEAD_FRAMES / (baked ? WAKE_FPS : outFps), Math.max(0.05, length))
      : length;
    const wakeStartOffset = wakes ? Math.max(0, length - lockWindow) : 0;
    const rate = (offset) => {
      if (toVideoEnd) return 1;
      if (baked && !wakes) return 1;
      if (!wakes) return LP.settleRate(offset);
      // Simulates iPhone Lock Screen waking on ~14 frames before the cover over ~1.15s with gentle ease-out.
      // When `baked`, the 960px movie already has WakeFit + MotionCurve rendered, so playbackRate stays <= 1x (zero 4K choke).
      const u = clamp((offset - wakeStartOffset) / Math.max(0.05, lockWindow), 0, 1);
      const baseRate = lockWindow / 1.15;
      const iosEase = 1.3 - 0.85 * u;
      const curveFactor = !baked && state.edit.settle > 0.001 ? LP.curveSpeed(state.edit.motionCurve, state.edit.settle, u) : 1;
      return clamp(baseRate * iosEase * curveFactor, 0.12, 4);
    };
    if (wakes) dom.wakeShade.classList.add('dark');
    const src = window.__TAURI__.core.convertFileSrc(path);
    if (video.src !== src) video.src = src;
    await seekVideo(video, start + wakeStartOffset);
    if (over()) return;
    video.classList.remove('fading-out');
    video.hidden = false;
    video.playbackRate = rate(wakeStartOffset);
    if (wakes) {
      dom.wakeShade.getBoundingClientRect(); // black is drawn before it fades
      dom.wakeShade.classList.remove('dark');
      await pause(160);
      if (over()) return;
    }
    await video.play();
    if (over()) return;
    state.playing = { video, start };

    await new Promise((resolve) => {
      const watch = () => {
        const played = video.currentTime - start;
        if (over() || video.ended || played >= length) {
          resolve();
          return;
        }
        setRate(video, rate(played));
        if (!toVideoEnd) LP.showCurveDot(played);
        requestAnimationFrame(watch);
      };
      watch();
    });
    if (over()) return;
    video.pause();
    if (!wakes) return;
    LP.showCurveDot(state.keyframeSec - state.startSec);
    video.classList.add('fading-out');
    await pause(220);
    if (over()) return;
    video.hidden = true;
  }

  /** Shows a changed motion on the Lock Screen at once, from the start. */
  function replayMotion() {
    if (!state.metadata || state.isConverting) return;
    if (state.previewMode === 'original') LP.setLockscreenMode(true);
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
    LP.keepStepSoon();
  }

  const evaluateSoon = debounce(async () => {
    if (!state.metadata) return;
    const reqId = ++state.evalReqId;
    try {
      const readiness = await invokeCommand('evaluate_wallpaper', {
        metadata: LP.shownVideo(),
        startSec: state.startSec,
        durationSec: state.durationSec,
        keyframeSec: state.keyframeSec,
        edited: LP.isEdited(),
        framed: LP.isFramed(),
        changesSpeed: state.edit.settle > 0.001,
        keepOriginal: state.losslessPassthrough,
        wakeFit: LP.wakeFitMode(),
        wakeTargetSec: LP.wakeTargetSec(),
      });
      if (reqId !== state.evalReqId) return;
      state.readiness = readiness;
      LP.renderReadiness();
      LP.updateRecommendedButtonVisibility();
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
    LP.renderReadiness();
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
      if (LP.canSmooth() && state.losslessPassthrough && !state.keepOriginalChosen && !LP.isEdited()) {
        state.losslessPassthrough = false;
        dom.togglePassthrough.checked = false;
        debouncedEvaluateWallpaper();
      }
      LP.renderReadiness();
    } catch (err) {
      if (reqId !== state.motionReqId) return;
      state.motionScanning = false;
      state.motion = null;
      state.motionUnmeasured = true;
      console.warn('analyze_clip_motion failed:', err);
      LP.renderReadiness();
    }
  }, 320);

  Object.assign(LP, {
    openVideoDialog, findBestMoment, renderBestMoment, startingClip, loadVideoPath,
    loadFilmstrip, loadWaveform, renderWaveform, requestFramePreview, collageStillSec,
    refreshCollageStills, refreshPanelStill, debouncedPanelStill, setRate,
    stopPreviewPlayback, isScrubbing, startScrub, scrubTo, endScrub, previewLength, pause,
    videoEvent, seekVideo, playPreview, playOnce, replayMotion, setLoopPreview,
    debouncedFramePreview, debouncedEvaluateWallpaper, evaluateSoon, debouncedAnalyzeMotion,
  });
})();
