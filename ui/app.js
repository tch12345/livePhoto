/* ==========================================================================
   LivePhoto Studio — Event binding, language menu, permissions, renderAll, and application boot.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { DEVICE_POLL_MS, invokeCommand, state, dom, describeError, showToast, updateLockScreenClock } = LP;
  // Event Binding & Boot
  // =========================================================================

  function bindEvents() {
    dom.navItems.forEach((btn) => {
      btn.addEventListener('click', () => LP.switchView(btn.dataset.view));
    });

    dom.titleActionClose?.addEventListener('click', LP.closeCurrentVideo);
    dom.titleActionOpen.addEventListener('click', LP.openVideoDialog);
    dom.titleActionRefresh.addEventListener('click', () => LP.refreshDevices(true));

    dom.btnEmptyOpen.addEventListener('click', (e) => {
      e.stopPropagation();
      LP.openVideoDialog();
    });
    dom.btnEmptyBatch.addEventListener('click', (e) => {
      e.stopPropagation();
      LP.chooseBatchVideos();
    });
    dom.btnEmptyFolder.addEventListener('click', (e) => {
      e.stopPropagation();
      LP.chooseBatchFolder();
    });
    dom.batchKeepInfo.checked = true;
    dom.btnBatchAdd.addEventListener('click', LP.chooseBatchVideos);
    dom.btnBatchClear.addEventListener('click', () => LP.batch.clear());
    dom.btnBatchPhotos.addEventListener('click', LP.importBatchToPhotos);
    dom.btnBatchSend.addEventListener('click', () => {
      LP.sendRecords(LP.batch.items.filter((item) => item.state === 'done').map((item) => item.record));
    });
    dom.btnBatchRun.addEventListener('click', () => {
      if (LP.batch.running) LP.batch.stop();
      else LP.batch.run({ mute: dom.batchMute.checked, keepInfo: dom.batchKeepInfo.checked });
    });
    dom.batchList.addEventListener('click', (e) => {
      const button = e.target.closest('[data-batch]');
      if (!button) return;
      const id = Number(button.dataset.id);
      if (button.dataset.batch === 'retry') LP.batch.retry(id);
      else if (button.dataset.batch === 'remove') LP.batch.remove(id);
      else LP.loadVideoPath(LP.batch.items.find((item) => item.id === id).path);
    });
    dom.toggleUpdates.addEventListener('change', async () => {
      try {
        await invokeCommand('set_check_updates', { enabled: dom.toggleUpdates.checked });
        state.settings = { ...state.settings, check_updates: dom.toggleUpdates.checked };
      } catch (err) {
        LP.renderSettings();
        showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
      }
    });
    dom.btnCheckUpdate.addEventListener('click', () => {
      if (state.newerVersion) invokeCommand('open_download_page').catch((err) => showToast(describeError(err), 'error'));
      else LP.checkForUpdate({ quiet: false });
    });
    dom.folderNameSelect.addEventListener('change', async () => {
      try {
        state.settings = await invokeCommand('set_folder_name', { naming: dom.folderNameSelect.value });
      } catch (err) {
        showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
      }
      LP.renderSettings();
    });

    dom.btnEmptyUploadPhone.addEventListener('click', (e) => {
      e.stopPropagation();
      LP.openPhoneUpload();
    });
    dom.btnEmptyIosToAndroid.addEventListener('click', (e) => {
      e.stopPropagation();
      LP.convertIosLivePhotoToAndroidDialog();
    });
    dom.btnEmptyAndroidToIos.addEventListener('click', (e) => {
      e.stopPropagation();
      LP.convertAndroidMotionPhotoToIosDialog();
    });
    // The menu inside the drop zone opens itself, not a video.
    dom.studioDropzone.addEventListener('click', (e) => {
      if (!e.target.closest('.menu')) LP.openVideoDialog();
    });
    dom.studioDropzone.addEventListener('keydown', (e) => {
      if (e.target !== dom.studioDropzone) return;
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        LP.openVideoDialog();
      }
    });

    dom.btnPlayPreview.addEventListener('click', () => LP.playPreview());
    dom.btnLoopPreview.addEventListener('click', () => LP.setLoopPreview(!state.loopPreview));
    dom.btnModeOriginal.addEventListener('click', () => LP.setPreviewMode('original'));
    dom.btnModeLockscreen.addEventListener('click', () => LP.setPreviewMode('iphone'));
    dom.btnModeIpad?.addEventListener('click', () => LP.setPreviewMode('ipad'));
    dom.btnModeFoldable?.addEventListener('click', () => LP.setPreviewMode('foldable'));
    dom.btnFullscreenInspect?.addEventListener('click', LP.openFullscreenInspect);
    dom.screenFitCategories?.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-preview-cat]');
      if (!btn) return;
      LP.setPreviewMode(btn.dataset.previewCat);
    });
    dom.btnFitForIphone?.addEventListener('click', () => {
      LP.setPreviewMode('iphone');
      LP.setDockTab('framing');
    });

    dom.dockTabs?.forEach((btn) => {
      btn.addEventListener('click', () => LP.setDockTab(btn.dataset.dockTab));
    });
    dom.btnCollagePick1?.addEventListener('click', () => LP.pickCollageVideo(0));
    dom.btnCollagePick2?.addEventListener('click', () => LP.pickCollageVideo(1));
    dom.btnCollageRemove1?.addEventListener('click', () => LP.removeCollageVideo(0));
    dom.btnCollageRemove2?.addEventListener('click', () => LP.removeCollageVideo(1));
    dom.btnCollageClear?.addEventListener('click', LP.clearCollage);
    // The switch is in the heading, which would close the section.
    dom.collageLayout?.addEventListener('click', (e) => e.preventDefault());
    dom.btnCollageRows?.addEventListener('click', () => LP.setCollageLayout('rows'));
    dom.btnCollageColumns?.addEventListener('click', () => LP.setCollageLayout('columns'));
    dom.collageCards.forEach((card, slot) => card?.addEventListener('click', (e) => {
      const button = e.target.closest('button');
      if (LP.activeCollagePaths().length > 0 && (!button || button === dom.collageSelects[slot])) LP.selectCollageSlot(slot);
    }));
    dom.rangePanelCover?.addEventListener('input', () => {
      LP.setPanelCover(state.activeCollageSlot, Number(dom.rangePanelCover.value));
    });
    dom.btnPanelCoverPrev?.addEventListener('click', () => LP.stepPanelCover(state.activeCollageSlot, -1));
    dom.btnPanelCoverNext?.addEventListener('click', () => LP.stepPanelCover(state.activeCollageSlot, 1));
    dom.tlCollageSlots?.forEach((btn, slot) => btn?.addEventListener('click', () => LP.selectCollageSlot(slot)));
    dom.rangeTlCover?.addEventListener('input', () => {
      LP.setPanelCover(state.activeCollageSlot, Number(dom.rangeTlCover.value));
    });
    dom.btnTlCoverPrev?.addEventListener('click', () => LP.stepPanelCover(state.activeCollageSlot, -1));
    dom.btnTlCoverNext?.addEventListener('click', () => LP.stepPanelCover(state.activeCollageSlot, 1));
    dom.rangePanelZoom?.addEventListener('input', () => {
      LP.setPanelFraming(state.activeCollageSlot, { zoom: Number(dom.rangePanelZoom.value) / 100 });
    });
    dom.btnPanelReset?.addEventListener('click', () => {
      LP.resetPanel(state.activeCollageSlot);
    });
    dom.framingPresetButtons?.forEach((btn) => {
      btn.addEventListener('click', () => LP.applyFramingPreset(btn.dataset.framePreset));
    });

    dom.btnFsPlay?.addEventListener('click', LP.playFullscreenPreview);
    dom.btnFsOriginal?.addEventListener('click', () => LP.setPreviewMode('original'));
    dom.btnFsLockscreen?.addEventListener('click', () => LP.setPreviewMode('iphone'));
    dom.btnFsIpad?.addEventListener('click', () => LP.setPreviewMode('ipad'));
    dom.btnFsFoldable?.addEventListener('click', () => LP.setPreviewMode('foldable'));
    dom.btnFsToggleHud?.addEventListener('click', () => {
      state.fullscreenHudVisible = !state.fullscreenHudVisible;
      if (dom.fsHud) dom.fsHud.hidden = !state.fullscreenHudVisible;
    });
    dom.btnFsClose?.addEventListener('click', LP.closeFullscreenInspect);

    dom.btnAuditPick?.addEventListener('click', LP.pickAndAuditLivePhoto);
    dom.auditTools.querySelectorAll('[data-tool]').forEach((button) => {
      button.addEventListener('click', () => LP.exportFromLivePhoto(button.dataset.tool));
    });
    dom.btnNewCover.addEventListener('click', LP.replaceCover);
    dom.btnAuditEmptyPick?.addEventListener('click', LP.pickAndAuditLivePhoto);
    [dom.btnAuditLatest, dom.btnAuditEmptyLatest].forEach((btn) => btn.addEventListener('click', () => {
      const target = LP.latestAuditablePath();
      if (target) LP.runOfficialAudit(target);
    }));
    dom.btnAuditFix.addEventListener('click', () => LP.loadVideoPath(LP.auditFixPath()));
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
      LP.discardLastResult();
      LP.renderSourceSpecs();
      LP.debouncedEvaluateWallpaper();
    });

    dom.toggleMute.addEventListener('change', () => {
      state.mute = dom.toggleMute.checked;
      LP.discardLastResult();
      LP.renderWaveform();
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
        LP.stopPreviewPlayback();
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
        LP.renderAdjust();
        LP.renderCollageUI();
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
    window.addEventListener('resize', () => LP.renderWaveform());
    dom.toggleKeepInfo.addEventListener('change', () => {
      state.keepInfo = dom.toggleKeepInfo.checked;
      LP.discardLastResult();
    });

    dom.btnFixWallpaper.addEventListener('click', LP.applyWallpaperFix);
    dom.btnAutofixReset.addEventListener('click', LP.resetWallpaperFix);
    dom.btnConvert.addEventListener('click', LP.convertCurrentVideo);

    dom.btnSendPhone.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.openPhoneTransfer(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.pvt_path,
        state.metadata?.file_name,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnAuditResult?.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runOfficialAudit(state.lastResult.pvt_path || state.lastResult.video_path || state.lastResult.image_path);
    });

    dom.btnSendBluetooth?.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runSendViaBluetooth(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnCopyIcloud.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runCopyToIcloudPhotos(state.lastResult.image_path, state.lastResult.video_path);
    });

    dom.btnPushAndroid.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runPushToAndroid(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnExportAndroid.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runExportAndroidMotionPhoto(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnCloseTransfer.addEventListener('click', LP.closePhoneTransfer);
    dom.transferModal.addEventListener('click', (e) => {
      if (e.target === dom.transferModal) LP.closePhoneTransfer();
    });
    LP.setupAnywhere();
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
      if (state.transferAndroidPath) LP.runRevealInFinder(state.transferAndroidPath);
    });

    dom.btnImportPhotos.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
    });

    dom.btnAirdrop.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runAirDrop(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.pvt_path);
    });

    dom.btnRevealFinder.addEventListener('click', () => {
      if (!state.lastResult) return;
      LP.runRevealInFinder(state.lastResult.pvt_path || state.lastResult.image_path);
    });

    dom.librarySearchInput.addEventListener('input', () => {
      state.historyQuery = dom.librarySearchInput.value;
      LP.renderHistory();
    });

    dom.libraryList.addEventListener('click', LP.handleHistoryAction);
    dom.libraryList.addEventListener('change', (e) => {
      if (e.target.dataset.pick) LP.pickHistory(e.target.dataset.pick, e.target.checked);
    });
    dom.btnLibraryPick.addEventListener('click', () => {
      state.historyPicked = state.historyPicked ? null : new Set();
      LP.renderHistory();
    });
    dom.btnLibrarySend.addEventListener('click', LP.sendPicked);
    dom.btnLibraryGotoStudio.addEventListener('click', () => LP.switchView('studio'));

    dom.btnDevicesUploadPhone.addEventListener('click', LP.openPhoneUpload);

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

    dom.btnLoadIphoneVideos.addEventListener('click', LP.loadIphoneVideos);

    dom.iphoneVideoList.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-pull-video]');
      if (!btn) return;
      LP.importIphoneVideo(btn.dataset.pullVideo);
    });

    dom.btnSettings.addEventListener('click', () => LP.toggleSettings(true));
    dom.btnCloseSettings.addEventListener('click', () => LP.toggleSettings(false));
    dom.settingsModal.addEventListener('click', (e) => {
      if (e.target === dom.settingsModal) LP.toggleSettings(false);
    });
    dom.btnChooseExport.addEventListener('click', LP.chooseExportFolder);
    dom.btnResetExport.addEventListener('click', LP.resetExportFolder);
    dom.btnClearCache.addEventListener('click', LP.clearCache);
    dom.btnOpenExport.addEventListener('click', () => {
      if (state.settings) LP.runRevealInFinder(state.settings.export_dir || state.settings.default_export_dir);
    });

    dom.btnShortcutsPopover.addEventListener('click', () => LP.toggleShortcutsModal(true));
    dom.btnCloseShortcuts.addEventListener('click', () => LP.toggleShortcutsModal(false));
    dom.shortcutsModal.addEventListener('click', (e) => {
      if (e.target === dom.shortcutsModal) LP.toggleShortcutsModal(false);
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
    LP.renderPlatformUI();
    updateLockScreenClock();
    LP.renderSourceSpecs();
    LP.renderReadiness();
    LP.renderAdjust();
    LP.syncTimelineUI();
    LP.renderConvertLabel();
    LP.renderResult();
    LP.renderBatch();
    LP.renderHistory();
    LP.renderDevices();
    LP.renderIphoneVideos();
    renderPermissionGate();
    LP.renderSettings();
    LP.renderTransferModal();
    LP.renderCall();
    LP.renderAuditReport();
    LP.renderCollageUI();
    if (state.fullscreenOpen) LP.syncFullscreenPreview();
  }

  function init() {
    I18n.init();
    setupLanguageMenu();
    bindEvents();
    LP.setupTimelineInteractions();
    LP.setupAdjustInteractions();
    LP.setupMotionXYPad();
    LP.setupDragAndDrop().catch(console.error);
    LP.checkAtStart();
    LP.setupKeyboardShortcuts();
    LP.renderPlatformUI();
    updateLockScreenClock();
    setInterval(updateLockScreenClock, 30_000);

    LP.updateTitleBarActions();
    LP.loadPlatformInfo();
    LP.loadHistory();
    LP.renderDevices();
    LP.renderIphoneVideos();
    LP.refreshDevices(false);
    refreshPermissions(false);
    // Notices a phone being plugged in or unplugged without a manual refresh.
    setInterval(() => {
      if (!document.hidden) LP.refreshDevices(false);
    }, DEVICE_POLL_MS);
  }

  Object.assign(LP, {
    bindEvents, setupLanguageMenu, renderPermissionGate, refreshPermissions, renderAll, init,
  });

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
