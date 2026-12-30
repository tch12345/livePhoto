/* ==========================================================================
   LivePhoto Studio — Framing, rotation, mirror, motion curve, Lock Fit, and motion XY pad.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { PHONE_SHAPE, MAX_ZOOM, WAKE_WINDOW_SEC, LOCK_SCREEN_LEAD_FRAMES, NO_EDIT, invokeCommand, state, dom, clamp, round2 } = LP;
  // =========================================================================
  // Fit and Motion
  // =========================================================================

  function isEdited() {
    return state.edit.settle !== 0 || LP.wakeFitMode() !== 'off' || playback() !== 'forward' || isTurned() || isFramed();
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
  async function turnPicture(url, { quarterTurns, mirrored } = state.edit) {
    if (quarterTurns === 0 && !mirrored) return url;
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
  function nextTurn({ quarterTurns, mirrored }, { quarters = 0, mirror = false }) {
    return { quarterTurns: (quarterTurns + (mirrored ? 4 - quarters : quarters)) % 4, mirrored: mirror ? !mirrored : mirrored };
  }

  /** Turns the video, or the selected one of a collage. */
  async function turnVideo({ quarters = 0, mirror = false }) {
    if (!state.metadata || state.isConverting) return;
    if (LP.activeCollagePaths().length > 0) {
      await LP.turnPanel(state.activeCollageSlot, (turn) => nextTurn(turn, { quarters, mirror }), quarters !== 0);
      return;
    }
    const { offsetX, zoom } = state.edit;
    const wholeVideo = Math.abs(zoom - fitZoom()) < 0.01;
    state.edit = { ...state.edit, ...nextTurn(state.edit, { quarters, mirror }) };
    // Another shape leaves another amount of room, and "Whole Video" stays the whole video.
    setEdit(quarters === 0 ? { offsetX: -offsetX } : { offsetX: 0, offsetY: 0, zoom: wholeVideo && zoom !== 1 ? fitZoom() : zoom });
    await showTurned();
  }

  /** The still, the timeline and the readiness follow a turned video. */
  async function showTurned() {
    LP.renderPickButton();
    LP.renderSourceSpecs();
    LP.loadFilmstrip();
    await LP.requestFramePreview(state.keyframeSec);
  }

  /** The videos of a collage always play forward. */
  function playback() {
    return LP.activeCollagePaths().length > 0 ? 'forward' : state.edit.playback;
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
    const collage = LP.activeCollagePaths().length > 0;
    dom.playbackRow.classList.toggle('is-disabled', collage);
    dom.playbackButtons.forEach((button) => {
      const active = button.dataset.playback === playback();
      button.disabled = collage;
      button.classList.toggle('active', active);
      button.setAttribute('aria-pressed', String(active));
    });
  }

  /** The chosen changes, as `ClipEdit` in crates/livephoto-core. */
  function clipEdit() {
    const { edit } = state;
    return {
      zoom: edit.zoom,
      offset_x: edit.offsetX,
      offset_y: edit.offsetY,
      blurred_background: edit.blurredBackground,
      settle: edit.settle,
      wake_fit: LP.wakeFitMode(),
      wake_target_sec: LP.wakeTargetSec(),
      motion_curve: edit.motionCurve,
      playback: playback(),
      quarter_turns: edit.quarterTurns,
      mirrored: edit.mirrored,
      collage_videos: LP.activeCollagePaths(),
      collage_layout: state.collageLayout,
      collage_panels: LP.filledCollageSlots().map((slot) => {
        const { zoom, offsetX, offsetY, coverSec, quarterTurns, mirrored } = state.collagePanels[slot];
        return { zoom, offset_x: offsetX, offset_y: offsetY, cover_sec: coverSec ?? null, quarter_turns: quarterTurns, mirrored };
      }),
    };
  }

  /**
   * The file the preview plays. A page plays a file as it is, so a clip that is turned, condensed or does not play
   * forward, and every collage, is played from a small cached movie. In a `baked` one the speed is in the movie too.
   */
  async function clipToPlay() {
    const { startSec, durationSec, keyframeSec, metadata: { path } } = state;
    const baked = LP.wakeFitMode() !== 'off';
    const collage = LP.activeCollagePaths().length > 0;
    if (!collage && !baked && playback() === 'forward' && !isTurned()) return { path, start: startSec, baked };
    // The page itself places a single video on the screen, and adds the speed when it is not in the movie.
    const edit = { ...clipEdit(), zoom: 1, offset_x: 0, offset_y: 0, ...(baked ? {} : { settle: 0 }) };
    const request = { path, startSec, durationSec, keyframeSec: collage || baked ? keyframeSec : startSec, edit };
    const key = JSON.stringify(request);
    if (state.playbackMovie?.key !== key) {
      dom.previewLoading.hidden = false;
      try {
        state.playbackMovie = { key, path: await invokeCommand('preview_playback', request) };
      } finally {
        dom.previewLoading.hidden = true;
      }
    }
    return { path: state.playbackMovie.path, start: 0, baked };
  }

  /** The picture was changed, so it is exported phone-shaped. A motion curve alone keeps the shape of the video. */
  function isFramed() {
    const { zoom, offsetX, offsetY } = state.edit;
    return zoom !== 1 || offsetX !== 0 || offsetY !== 0 || LP.activeCollagePaths().length > 0;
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

    LP.stopPreviewPlayback();
    LP.discardLastResult();
    const framingChanged = change.zoom !== undefined || change.offsetX !== undefined || change.offsetY !== undefined || change.blurredBackground !== undefined;
    if (state.lockscreenMode || !framingChanged) renderAdjust();
    else LP.setLockscreenMode(true);
    LP.debouncedEvaluateWallpaper();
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
    return clamp(speed * LP.wakeTimeScale(), 0.1, 4); // WebKit plays nothing useful outside this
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
    LP.renderOutputNote();

    // Changing the picture rules out copying the original stream.
    dom.togglePassthrough.disabled = edited;
    dom.togglePassthrough.checked = !edited && state.losslessPassthrough;
    LP.renderFramingPresets();
    renderMotionXYPad();
    if (state.fullscreenOpen) LP.syncFullscreenPreview();
  }

  function renderFitWakeBadge() {
    const mode = LP.wakeFitMode();
    const target = LP.wakeTargetSec();
    dom.wakeFitButtons?.forEach((button) => {
      const active = button.dataset.wakeFit === mode;
      button.classList.toggle('active', active);
      button.setAttribute('aria-pressed', String(active));
    });
    if (dom.wakeTargetRow) dom.wakeTargetRow.hidden = mode === 'off';
    if (dom.wakeNote) dom.wakeNote.hidden = mode === 'off';
    if (dom.rangeWakeTarget) dom.rangeWakeTarget.value = String(target.toFixed(1));
    if (dom.valWakeTarget) dom.valWakeTarget.textContent = `${target.toFixed(1)}s`;
    const scale = LP.wakeTimeScale();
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
    // The same as `lead_in_share` in trim.rs. "Wake" packs everything before the main frame, so all of it is safe.
    const safeRatio = LP.wakeFitMode() === 'wake'
      ? 0
      : Math.min(1, LOCK_SCREEN_LEAD_FRAMES / (Math.max(1, LP.writtenFps() || 30) * LP.wakeOutputDuration()));
    const inSafe = offset / dur >= safeRatio - 0.001;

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
      LP.setTimelineValues({ keyframeSec: nextKey }, true);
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
      LP.replayMotion();
    });
    pad.addEventListener('pointercancel', () => { dragging = false; });
    dom.curveButtons.forEach((button) => button.addEventListener('click', () => {
      const curve = button.dataset.curve;
      if (curve === 'linear') setEdit({ settle: 0 });
      else setEdit({ motionCurve: curve, settle: state.edit.settle || 0.5 });
      LP.replayMotion();
    }));

    dom.btnTurn.addEventListener('click', () => turnVideo({ quarters: 1 }));
    dom.btnMirror.addEventListener('click', () => turnVideo({ mirror: true }));

    dom.playbackButtons.forEach((button) => button.addEventListener('click', async () => {
      setEdit({ playback: button.dataset.playback });
      LP.renderPickButton();
      await LP.requestFramePreview(state.keyframeSec);
      LP.replayMotion();
    }));

    const applyPreset = (coverRatio, settle) => {
      if (!state.metadata || state.isConverting) return;
      state.edit = { ...state.edit, settle, motionCurve: 'ease_out' };
      renderAdjust();
      const nextKey = round2(state.startSec + state.durationSec * coverRatio);
      LP.setTimelineValues({ keyframeSec: nextKey }, true);
      LP.replayMotion();
    };
    dom.btnXypadOriginal?.addEventListener('click', () => applyPreset(0.75, 0));
    dom.btnXypadSmooth?.addEventListener('click', () => applyPreset(0.75, 0.35));
    dom.btnXypadCinema?.addEventListener('click', () => applyPreset(0.80, 0.65));
  }

  function setupAdjustInteractions() {
    dom.rangeZoom.addEventListener('input', () => setEdit({ zoom: sliderToZoom(Number(dom.rangeZoom.value)) }));
    dom.rangeSettle.addEventListener('input', () => setEdit({ settle: Number(dom.rangeSettle.value) / 100 }));
    // After letting go, or after a key press.
    dom.rangeSettle.addEventListener('change', LP.replayMotion);
    dom.wakeFitButtons?.forEach((button) => button.addEventListener('click', () => {
      const mode = button.dataset.wakeFit || 'off';
      setEdit({ wakeFit: mode });
      LP.syncTimelineUI();
      LP.replayMotion();
    }));
    dom.rangeWakeTarget?.addEventListener('input', () => {
      setEdit({ wakeTargetSec: round2(Number(dom.rangeWakeTarget.value)) });
      LP.syncTimelineUI();
    });
    dom.rangeWakeTarget?.addEventListener('change', LP.replayMotion);
    dom.btnAdjustFill.addEventListener('click', () => setEdit({ zoom: 1, offsetX: 0, offsetY: 0 }));
    dom.btnAdjustFit.addEventListener('click', () => setEdit({ zoom: fitZoom(), offsetX: 0, offsetY: 0 }));
    dom.btnAdjustReset.addEventListener('click', () => {
      state.activeFramingPreset = null;
      LP.resetCollage();
      LP.renderCollageUI();
      state.autoAdjustChanges = state.autoAdjustChanges.filter((c) => c.key !== 'autofix.changeAspect');
      const redraw = isTurned() || playback() !== 'forward';
      setEdit({ ...NO_EDIT });
      if (redraw) showTurned();
    });
    dom.btnBackgroundBlur.addEventListener('click', () => setEdit({ blurredBackground: true }));
    dom.btnBackgroundBlack.addEventListener('click', () => setEdit({ blurredBackground: false }));

    const wrap = dom.previewMediaWrap;
    let drag = null;
    const hasCollage = () => Boolean(state.metadata) && LP.activeCollagePaths().length > 0;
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
        LP.selectCollageSlot(slot);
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
        LP.setPanelFraming(drag.slot, {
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
        LP.setPanelFraming(state.activeCollageSlot, { zoom: panelZoom() * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)) });
        return;
      }
      if (!state.lockscreenMode || !state.metadata) return;
      e.preventDefault();
      setEdit({ zoom: state.edit.zoom * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)) });
    }, { passive: false });
    // WebKit reports a trackpad pinch as gesture events.
    let pinchStart = 1;
    // The panels change shape with the window and the chosen screen.
    const panelSizes = new ResizeObserver(LP.layoutCollagePanels);
    for (const stage of [dom.collageStage, dom.fsCollageStage]) if (stage) panelSizes.observe(stage);

    wrap.addEventListener('gesturestart', (e) => {
      e.preventDefault();
      pinchStart = hasCollage() ? panelZoom() : state.edit.zoom;
    });
    wrap.addEventListener('gesturechange', (e) => {
      e.preventDefault();
      if (hasCollage()) LP.setPanelFraming(state.activeCollageSlot, { zoom: pinchStart * e.scale });
      else if (state.lockscreenMode) setEdit({ zoom: pinchStart * e.scale });
    });
  }

  // =========================================================================

  Object.assign(LP, {
    isEdited, isTurned, shownVideo, turnPicture, turnVideo, showTurned, playback, shownMoment,
    renderPlayback, clipEdit, clipToPlay, isFramed, fillSize, fitZoom, minZoom, zoomToSlider,
    sliderToZoom, setEdit, AFTER_COVER, curveProgress, curveSpeed, settleSourceTime,
    settleRate, showCurveDot, renderAdjust, renderFitWakeBadge, renderMotionXYPad,
    setupMotionXYPad, setupAdjustInteractions,
  });
})();
