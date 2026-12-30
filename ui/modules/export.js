/* ==========================================================================
   LivePhoto Studio — Live Photo export and delivery (Photos, AirDrop, iCloud, Android, QR transfer).
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { invokeCommand, state, dom, describeError, showToast } = LP;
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
        edit: LP.isEdited() ? LP.clipEdit() : null,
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
      LP.loadHistory();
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
      LP.loadHistory();
      return outcome.success;
    } catch (err) {
      if (err && typeof err === 'object' && err.code === 'photos_denied') {
        state.permissionBypassed = false;
        state.permissionStatus = { photos: 'denied', photos_ready: false, requires_gate: true };
        LP.renderPermissionGate();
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
    LP.renderHistory();
    LP.renderSettings();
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
    LP.renderAnywhere();
  }

  async function stopActiveTransferServer() {
    await LP.stopAnywhere();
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

  /** Without a Wi-Fi network the window still opens: the other way does not need one. */
  function showWithoutWifi() {
    dom.transferUrl.textContent = '—';
    dom.transferQr.innerHTML = '';
    renderTransferModal();
    dom.transferModal.hidden = false;
  }

  async function openAndroidFileTransfer(motionJpgPath, title) {
    try {
      await stopActiveTransferServer();
      LP.useWifi({ title, motion_jpg_path: motionJpgPath }, () => openAndroidFileTransfer(motionJpgPath, title));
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
      showWithoutWifi();
      showToast(t('error.transfer', { error: describeError(err) }), 'error');
    }
  }

  async function openPhoneTransfer(imagePath, videoPath, pvtPath, title, keyframeOffsetSec) {
    try {
      await stopActiveTransferServer();
      LP.useWifi(
        {
          title, image_path: imagePath, video_path: videoPath,
          keyframe_offset_sec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
        },
        () => openPhoneTransfer(imagePath, videoPath, pvtPath, title, keyframeOffsetSec),
      );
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
      showWithoutWifi();
      showToast(t('error.transfer', { error: describeError(err) }), 'error');
    }
  }

  async function openPhoneUpload() {
    try {
      await stopActiveTransferServer();
      LP.useWifi(null, openPhoneUpload);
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
                  LP.renderHistory();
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
          LP.switchView('studio');
          await LP.loadVideoPath(video.path);
          if (image && image.path) {
            showToast(t('upload.toastPairReceived', { name: video.name || image.name || '' }), 'success');
          } else {
            showToast(t('upload.toastVideoReceived', { name: video.name || '' }), 'success');
          }
        } catch (_) {}
      }, 1200);
    } catch (err) {
      showWithoutWifi();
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

  Object.assign(LP, {
    renderConvertLabel, renderResult, convertCurrentVideo, runImportToPhotos, runAirDrop,
    isWindows, hasIcloudDir, loadPlatformInfo, renderPlatformUI, runCopyToIcloudPhotos,
    runRevealInFinder, renderTransferStatus, renderTransferModal, stopActiveTransferServer,
    openAndroidFileTransfer, openPhoneTransfer, openPhoneUpload, closePhoneTransfer,
    runPushToAndroid, runExportAndroidMotionPhoto, runSendViaBluetooth,
  });
})();
