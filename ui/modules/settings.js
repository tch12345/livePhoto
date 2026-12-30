/* ==========================================================================
   LivePhoto Studio — Update check, drag-and-drop, settings modal, and keyboard shortcuts.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { isTauri, invokeCommand, state, dom, formatBytes, describeError, showToast } = LP;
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
    if (paths.length > 0) LP.openDropped(paths);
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
          LP.openDropped(paths);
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
        LP.openDropped([...e.dataTransfer?.files ?? []].map((file) => `/Users/demo/Movies/${file.name}`));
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
    await LP.showDevices();
  }

  function renderSettings() {
    const { settings, cache } = state;
    const size = (bytes) => (cache ? (bytes ? formatBytes(bytes) : '0 B') : '—');
    dom.btnOpenExport.textContent = t(LP.isWindows() ? 'settings.openExplorer' : 'settings.openFinder');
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
      LP.loadHistory(); // entries made from an iPhone copy can no longer be edited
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
          LP.closeFullscreenInspect();
        } else if (e.key === ' ') {
          e.preventDefault();
          LP.playFullscreenPreview();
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
          LP.closePhoneTransfer();
        }
        return;
      }

      if (e.key === ' ' && state.view === 'studio' && !e.target.closest('button, input, select, [role=button]')) {
        e.preventDefault();
        LP.playPreview();
        return;
      }

      if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !e.metaKey && !e.ctrlKey && !e.altKey
        && state.view === 'studio' && state.metadata && !e.target.closest('input, textarea, select, [role=radio], [role=tab]')) {
        e.preventDefault();
        LP.stepMainFrame((e.key === 'ArrowLeft' ? -1 : 1) * (e.shiftKey ? 10 : 1));
        return;
      }

      if (!e.metaKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === 'f' && state.view === 'studio' && state.metadata && !e.target.closest('input, textarea, select')) {
        e.preventDefault();
        LP.openFullscreenInspect();
        return;
      }

      const mod = e.metaKey || e.ctrlKey;
      if (!mod) return;

      const key = e.key.toLowerCase();

      if (key === 'z' && state.view === 'studio' && state.metadata && !e.target.closest('input[type=text], textarea')) {
        e.preventDefault();
        LP.goToStep(e.shiftKey ? 'redo' : 'undo');
      } else if (key === 'w' && !e.shiftKey && state.view === 'studio' && state.metadata) {
        e.preventDefault();
        LP.closeCurrentVideo();
      } else if (key === 'o' && !e.shiftKey) {
        e.preventDefault();
        LP.openVideoDialog();
      } else if (key === 'e' && !e.shiftKey) {
        e.preventDefault();
        if (state.metadata) {
          LP.convertCurrentVideo();
        } else {
          showToast(t('toast.needVideo', { shortcut: LP.isWindows() ? 'Ctrl+O' : '⌘O' }), 'info');
        }
      } else if (key === 'i' && !e.shiftKey && !LP.isWindows()) {
        e.preventDefault();
        if (state.lastResult) {
          LP.runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
        } else {
          showToast(t('toast.needLivePhotoImport'), 'info');
        }
      } else if (key === 'a' && e.shiftKey && !LP.isWindows()) {
        e.preventDefault();
        if (state.lastResult) {
          LP.runAirDrop(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.pvt_path);
        } else {
          showToast(t('toast.needLivePhotoAirdrop'), 'info');
        }
      } else if (key === 'r' && !e.shiftKey) {
        e.preventDefault();
        LP.refreshDevices(true);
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

  Object.assign(LP, {
    checkForUpdate, checkAtStart, openFromSystem, setupDragAndDrop, toggleShortcutsModal,
    toggleSettings, refreshSettings, renderSettings, chooseExportFolder, resetExportFolder,
    clearCache, setupKeyboardShortcuts,
  });
})();
