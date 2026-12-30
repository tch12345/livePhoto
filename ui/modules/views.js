/* ==========================================================================
   LivePhoto Studio — Library (history), Devices (USB iPhone), and Batch queue views.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { VIDEO_EXTENSIONS, invokeCommand, state, dom, escapeHtml, formatBytes, describeError, showToast } = LP;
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

    const picked = state.historyPicked;
    dom.libraryBar.hidden = total < 2 && !picked;
    dom.btnLibraryPick.textContent = t(picked ? 'library.pickEnd' : 'library.pick');
    dom.btnLibrarySend.hidden = !picked;
    dom.btnLibrarySend.disabled = !picked?.size;
    dom.btnLibrarySend.textContent = t('library.sendPicked', { count: picked?.size || 0 });

    dom.libraryEmpty.hidden = filtered.length > 0;
    dom.libraryList.hidden = filtered.length === 0;

    if (filtered.length === 0) {
      dom.libraryList.innerHTML = '';
      return;
    }

    const win = LP.isWindows();
    const showIcloud = LP.hasIcloudDir();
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
            ${picked && !rec.files_missing ? `<input class="history-pick" type="checkbox" data-pick="${id}" aria-label="${escapeHtml(rec.source_name)}" ${picked.has(rec.id) ? 'checked' : ''} />` : ''}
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

  /** Up to 50 go in one transfer (`MAX_ITEMS` in crates/livephoto-p2p). */
  const MAX_PICKED = 50;

  function pickHistory(id, isPicked) {
    if (!isPicked) state.historyPicked.delete(id);
    else if (state.historyPicked.size < MAX_PICKED) state.historyPicked.add(id);
    else showToast(t('library.pickLimit', { count: MAX_PICKED }), 'warn');
    renderHistory();
  }

  async function sendPicked() {
    const records = state.history.filter((one) => state.historyPicked.has(one.id));
    state.historyPicked = null;
    renderHistory();
    await LP.sendRecords(records);
  }

  async function handleHistoryAction(e) {
    const btn = e.target.closest('button[data-action]');
    if (!btn) return;
    const id = btn.dataset.id;
    const action = btn.dataset.action;
    const rec = state.history.find((item) => item.id === id);
    if (!rec) return;

    if (action === 'edit') {
      await LP.loadVideoPath(rec.source_path);
    } else if (action === 'phone') {
      await LP.openPhoneTransfer(rec.image_path, rec.video_path, rec.pvt_path, rec.source_name, -1);
    } else if (action === 'icloud') {
      await LP.runCopyToIcloudPhotos(rec.image_path, rec.video_path);
    } else if (action === 'android') {
      await LP.runPushToAndroid(rec.image_path, rec.video_path, -1);
    } else if (action === 'export-android') {
      await LP.runExportAndroidMotionPhoto(rec.image_path, rec.video_path, -1);
    } else if (action === 'audit') {
      await LP.runOfficialAudit(rec.pvt_path || rec.video_path || rec.image_path);
    } else if (action === 'photos') {
      await LP.runImportToPhotos(rec.image_path, rec.video_path, rec.asset_id);
    } else if (action === 'airdrop') {
      await LP.runAirDrop(rec.image_path, rec.video_path, rec.pvt_path);
    } else if (action === 'finder') {
      await LP.runRevealInFinder(rec.pvt_path || rec.image_path);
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
        LP.switchView('studio');
        await LP.loadVideoPath(res.local_path);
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
    if (paths.length === 1 && isVideo(paths[0]) && state.view !== 'batch') LP.loadVideoPath(paths[0]);
    else await addToBatch(paths);
  }

  // =========================================================================
  // Several Videos at Once
  // =========================================================================

  const batch = window.createBatchQueue({
    invoke: invokeCommand,
    startingClip: (...args) => LP.startingClip(...args),
    repairHelps: (...args) => LP.canSmooth(...args),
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
      LP.switchView('batch');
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
    dom.btnBatchSend.hidden = batch.running || doneCount === 0;
    dom.btnBatchPhotos.hidden = LP.isWindows() || batch.running || unsaved === 0;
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
      if (!await LP.runImportToPhotos(imagePath, videoPath, assetId, { quiet: true })) break;
      item.imported = true;
      added += 1;
    }
    dom.btnBatchPhotos.disabled = false;
    if (added > 0) showToast(t('batch.addedToPhotos', { count: added }), 'success');
    renderBatch();
  }

  /** `quiet` is for the check at the start: only a newer version is worth a message. */

  Object.assign(LP, {
    loadHistory, loadThumbnails, thumbnailHtml, renderHistory, handleHistoryAction, pickHistory, sendPicked,
    refreshDevices, renderDevices, loadIphoneVideos, importIphoneVideo, renderIphoneVideos,
    openDropped, batch, addToBatch, chooseBatchVideos, chooseBatchFolder, batchItemText,
    renderBatch, importBatchToPhotos,
  });
})();
