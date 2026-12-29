/* ==========================================================================
   LivePhoto Studio — Standalone Apple Lock Screen Live Photo audit and cross-format conversion.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { invokeCommand, state, dom, escapeHtml, describeError, showToast } = LP;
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
      await LP.loadHistory();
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
      LP.switchView('audit');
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
    dom.auditVerdictIcon.innerHTML = LP.checkIconSvg(verdict);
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
          <span class="check-icon" aria-hidden="true">${LP.checkIconSvg(st)}</span>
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
      await LP.openAndroidFileTransfer(res.output_path, fileName);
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
        LP.renderHistory();
      }
      const res = converted.result;
      const fileName = selected.split(/[\\/]/).pop() || 'LivePhoto';
      showToast(t('toast.androidToIosDone', { name: fileName }), 'success');
      await LP.openPhoneTransfer(res.image_path, res.video_path, res.pvt_path, fileName, res.keyframe_offset_sec);
    } catch (err) {
      showToast(t('error.androidToIos', { error: describeError(err) }), 'error');
    }
  }

  // =========================================================================

  Object.assign(LP, {
    latestAuditablePath, auditFixPath, updateAuditToolbar, pickAndAuditLivePhoto, runTool,
    exportFromLivePhoto, replaceCover, renderAuditTools, runOfficialAudit, renderAuditReport,
    renderAuditPairCards, convertIosLivePhotoToAndroidDialog,
    convertAndroidMotionPhotoToIosDialog,
  });
})();
