/* ==========================================================================
   LivePhoto Studio — Source specs, Lock Screen readiness report, auto-fix, and undo/redo.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { PHONE_SHAPE, WAKE_FPS, WAKE_DEFAULT_TARGET_SEC, WAKE_WINDOW_SEC, state, dom, escapeHtml, formatBytes, clamp, round2, debounce, showToast } = LP;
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
    const encoded = !state.losslessPassthrough || LP.isEdited();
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
    const copied = m.is_passthrough_compatible && state.losslessPassthrough && !LP.isEdited();
    dom.outputNote.textContent = copied
      ? t('output.copy')
      : t(m.is_hdr ? 'output.encodeHdr' : 'output.encode', {
          size: `${state.readiness?.output_width ?? LP.shownVideo().width}×${state.readiness?.output_height ?? LP.shownVideo().height}`,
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
    if (state.fullscreenOpen) LP.syncFullscreenHud(verdict, title, r);
    updateRecommendedButtonVisibility();
  }

  /** The 8 iPhone conditions, Android, and any other check that is not passed. */
  function lockScreenRows(r, motion) {
    const found = (...ids) => ids.map((id) => r.checks.find((c) => c.id === id)).find(Boolean);
    const width = r.output_width ?? LP.shownVideo().width;
    const height = r.output_height ?? LP.shownVideo().height;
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
    const outW = r?.output_width ?? LP.shownVideo().width;
    const outH = r?.output_height ?? LP.shownVideo().height;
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
      disablePassthrough: (needsResize || needsLighter || needsFps || needsCodec || (canSmooth() && !LP.isEdited())) && state.losslessPassthrough,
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
      state.edit = { zoom: LP.fitZoom(), offsetX: 0, offsetY: 0, blurredBackground: true, settle: state.edit.settle, wakeFit: wakeFitMode(), wakeTargetSec: wakeTargetSec(), motionCurve: state.edit.motionCurve, playback: state.edit.playback, quarterTurns: state.edit.quarterTurns, mirrored: state.edit.mirrored };
      state.losslessPassthrough = false;
      dom.togglePassthrough.checked = false;
      LP.setLockscreenMode(true);
      renderSourceSpecs();
    } else if (fix.disablePassthrough) {
      state.losslessPassthrough = false;
      dom.togglePassthrough.checked = false;
      renderSourceSpecs();
    }

    if (fix.wakeFit !== wakeFitMode() || Math.abs(fix.wakeTargetSec - wakeTargetSec()) > 0.01) {
      state.edit = { ...state.edit, wakeFit: fix.wakeFit, wakeTargetSec: fix.wakeTargetSec };
      LP.renderAdjust();
    }

    state.autoAdjustChanges = changes;
    LP.setTimelineValues(fix, true);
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
      collageSlots: state.collageSlots.map((slot) => slot && { ...slot, thumbUrl: undefined, stillUrl: undefined }),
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
    if (LP.isEdited() && state.previewMode === 'original') LP.setLockscreenMode(true);
    renderSourceSpecs();
    LP.renderCollageUI();
    LP.renderAdjust();
    LP.setTimelineValues(step, true);
    LP.debouncedAnalyzeMotion();
    if (turnedBefore !== `${state.edit.quarterTurns} ${state.edit.mirrored}`) LP.loadFilmstrip();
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
    LP.setLockscreenMode(snap.lockscreenMode);
    renderSourceSpecs();
    LP.setTimelineValues({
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

  Object.assign(LP, {
    renderSourceSpecs, canSmooth, smoothedMotion, outputFps, wakeFitMode, wakeTargetSec,
    wakeTimeScale, wakeOutputDuration, writtenFps, renderOutputNote, checkIconSvg,
    renderReadiness, lockScreenRows, isCopied, sourceMbps, checkRowHtml, renderScreenFit,
    wallpaperFix, renderAutofixSummary, applyWallpaperFix, undoSteps, currentStep,
    keepStepSoon, keepStep, goToStep, renderUndo, resetWallpaperFix,
    updateRecommendedButtonVisibility,
  });
})();
