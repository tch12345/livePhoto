/* ==========================================================================
   LivePhoto Studio — Timeline sync, zoom, scrubbing, hover PiP, preview modes, and fullscreen inspect.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { LOCK_SCREEN_LEAD_FRAMES, WAKE_MAX_SOURCE_SEC, isTauri, invokeCommand, state, dom, formatTimecode, clamp, round2, round3, debounce, showToast, updateLockScreenClock } = LP;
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
    LP.renderBestMoment();
    const m = state.metadata;
    if (!m) return;

    const total = Math.max(0.5, Number(m.duration_sec) || 0.5);
    const maxClipDur = Math.min(LP.wakeFitMode() !== 'off' ? WAKE_MAX_SOURCE_SEC : 3.5, total);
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

    const effDur = LP.wakeOutputDuration();
    const inSweetSpot = effDur >= 1.5 && effDur <= 3.0;
    dom.timelineClip.classList.toggle('sweet-spot', inSweetSpot);
    dom.valDurationSec.classList.toggle('warn', !inSweetSpot);

    dom.handleKeyframe.style.left = `${keyPct}%`;

    const outFps = Math.max(1, LP.writtenFps() || 30);
    const leadSec = LP.wakeFitMode() === 'wake'
      ? Math.max(0, state.keyframeSec - state.startSec)
      : Math.min((LOCK_SCREEN_LEAD_FRAMES / outFps) * LP.wakeTimeScale(), state.keyframeSec - state.startSec);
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
    LP.renderWaveform();

    dom.rangeStart.max = String(round2(Math.max(0, total - state.durationSec)));
    dom.rangeStart.value = String(state.startSec);

    dom.rangeDuration.min = String(round2(minClipDur));
    dom.rangeDuration.max = String(round2(maxClipDur));
    dom.rangeDuration.value = String(state.durationSec);

    // The main frame may be anywhere in the video. The clip follows it.
    dom.rangeKeyframe.min = '0';
    dom.rangeKeyframe.max = String(round2(total));
    dom.rangeKeyframe.value = String(state.keyframeSec);

    LP.renderMotionXYPad();
    LP.renderCollageFraming();
    renderPickButton();
    LP.updateRecommendedButtonVisibility();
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
    LP.stopPreviewPlayback();

    discardLastResult();
    syncTimelineUI();
    LP.debouncedEvaluateWallpaper();
    if (windowChanged) {
      LP.debouncedAnalyzeMotion();
    }
    if (refreshFrame) {
      LP.debouncedFramePreview(state.keyframeSec);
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
      LP.playPreview({ toVideoEnd: true });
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
    dom.btnFramePick.disabled = LP.playback() !== 'forward' || LP.isTurned();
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
        const pic = await LP.turnPicture(res.data_url);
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
      const maxDur = Math.min(LP.wakeFitMode() !== 'off' ? WAKE_MAX_SOURCE_SEC : 3.5, total);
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

    dom.btnBestMoment.addEventListener('click', LP.findBestMoment);
    dom.btnUndo.addEventListener('click', () => LP.goToStep('undo'));
    dom.btnRedo.addEventListener('click', () => LP.goToStep('redo'));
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
    LP.renderAdjust();
    LP.renderScreenFit(state.readiness);
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function setLockscreenMode(enabled) {
    setPreviewMode(enabled ? 'iphone' : 'original');
  }

  function applyFramingPreset(presetName) {
    if (!state.metadata || state.isConverting) return;
    state.activeFramingPreset = presetName;
    const fit = LP.fitZoom();
    switch (presetName) {
      case 'fullbleed':
        LP.setEdit({ zoom: 1, offsetX: 0, offsetY: 0, blurredBackground: true });
        break;
      case 'vellum':
        LP.setEdit({ zoom: fit, offsetX: 0, offsetY: 0, blurredBackground: true });
        break;
      case 'clocksafe':
        LP.setEdit({ zoom: Math.max(LP.minZoom(), fit * 0.96), offsetX: 0, offsetY: 0.09, blurredBackground: true });
        break;
      case 'cinema':
        LP.setEdit({ zoom: fit, offsetX: 0, offsetY: 0, blurredBackground: false });
        break;
      case 'hero':
        LP.setEdit({ zoom: 1.28, offsetX: 0, offsetY: 0.03, blurredBackground: true });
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
      `${r.output_width || LP.shownVideo().width}×${r.output_height || LP.shownVideo().height}`,
      `${LP.writtenFps().toFixed(0)} fps`,
      `${state.durationSec.toFixed(2)}s`,
    ].join(' · ');
    dom.fsHudSummary.hidden = r.ready;
    dom.fsHudSummary.textContent = r.ready ? '' : r.summary;
    dom.fsHud.hidden = !state.fullscreenHudVisible;
  }

  function syncFullscreenPreview() {
    if (!state.metadata || !dom.fsMediaWrap) return;
    const { zoom, offsetX, offsetY, blurredBackground } = state.edit;
    const size = LP.fillSize();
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
    dom.fsBackdrop.hidden = !isIphone || covers || !blurredBackground || LP.activeCollagePaths().length > 0;
    LP.renderCollageStage(dom.fsCollageStage, dom.previewImage.src);
    updateLockScreenClock();
    LP.renderReadiness(); // also writes the verdict shown here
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
      const panels = Array.from(dom.fsCollageStage.querySelectorAll('.collage-panel'));
      const videos = panels.map((panel) => panel.querySelector('video'));
      const slots = panels.map((panel) => Number(panel.dataset.slot));
      const clipCover = Math.max(0, state.keyframeSec - state.startSec);
      let main;
      let mainShifted = false;
      try {
        main = await LP.clipToPlay();
        await Promise.all(videos.map(async (v, idx) => {
          const slot = slots[idx];
          const path = slot === 0 ? main.path : state.collageSlots[slot - 1].path;
          const src = window.__TAURI__.core.convertFileSrc(path);
          if (v.src !== src) v.src = src;
          const custom = state.collagePanels[slot]?.coverSec;
          const dur = LP.panelDuration(slot);
          if (custom != null && (slot > 0 || !main.baked)) {
            if (slot === 0) mainShifted = true;
            await LP.seekVideo(v, LP.panelStartOffset(custom, clipCover, dur));
          } else {
            await LP.seekVideo(v, slot === 0 ? main.start : 0);
          }
          v.playbackRate = LP.settleRate(0);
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
      const mainDur = Math.max(0.05, primary?.duration || LP.panelDuration(0));
      let elapsed = 0;
      let lastTime = primary ? primary.currentTime : 0;
      const watchFsCollage = () => {
        if (!dom.btnFsPlay.classList.contains('playing') || !state.fullscreenOpen) return;
        let played = 0;
        if (primary) {
          if (mainShifted) {
            const cur = primary.currentTime;
            let delta = cur - lastTime;
            if (delta < -0.5) delta += mainDur;
            if (delta > 0 && delta < mainDur) elapsed += delta;
            lastTime = cur;
            played = elapsed;
          } else {
            played = primary.currentTime - main.start;
          }
        }
        if (!primary || (!mainShifted && primary.ended) || played >= state.durationSec) {
          stopFullscreenPlayback();
          return;
        }
        const rate = LP.settleRate(played);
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
      const clip = await LP.clipToPlay();
      if (!state.fullscreenOpen) return;
      start = clip.start;
      baked = Boolean(clip.baked);
      fsEnd = baked ? LP.wakeOutputDuration() : state.durationSec;
      const src = window.__TAURI__.core.convertFileSrc(clip.path);
      if (video.src !== src) video.src = src;
      await LP.seekVideo(video, start);
      video.playbackRate = baked ? 1 : LP.settleRate(0);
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
      if (!baked) video.playbackRate = LP.settleRate(video.currentTime - start);
      requestAnimationFrame(watch);
    };
    watch();
  }

  function openFullscreenInspect() {
    if (!state.metadata || !dom.fullscreenModal) return;
    LP.stopPreviewPlayback();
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

  Object.assign(LP, {
    timelineWindow, syncTimelineUI, discardLastResult, setTimelineValues, setMainFrame,
    stepMainFrame, pickMainFrame, renderPickButton, setupTimelineInteractions, setPreviewMode,
    setLockscreenMode, applyFramingPreset, renderFramingPresets, syncFullscreenHud,
    syncFullscreenPreview, stopFullscreenPlayback, playFullscreenPreview,
    openFullscreenInspect, closeFullscreenInspect,
  });
})();
