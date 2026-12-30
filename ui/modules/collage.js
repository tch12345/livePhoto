/* ==========================================================================
   LivePhoto Studio — Navigation, titlebar disclosure, and multi-video collage layout & framing.
   ========================================================================== */
(() => {
  'use strict';

  const { t } = I18n;

  const LP = window.LP;
  const { VIEWS, PHONE_SHAPE, MAX_ZOOM, NO_EDIT, invokeCommand, FULL_PANEL, newPanels, state, dom, clamp, round3, describeError, showToast } = LP;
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
    LP.renderBatch();

    if (viewName === 'library') {
      LP.loadHistory();
    } else if (viewName === 'audit') {
      LP.updateAuditToolbar();
    } else if (viewName === 'devices') {
      LP.refreshDevices(false);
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
    if (dom.titleActionClose) dom.titleActionClose.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionOpen.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionRefresh.hidden = state.view !== 'devices';
    LP.renderUndo();
  }

  function closeCurrentVideo() {
    if (!state.metadata) return;
    LP.closeFullscreenInspect();
    LP.stopPreviewPlayback();
    state.metadata = null;
    state.readiness = null;
    state.motion = null;
    state.motionScanning = false;
    state.lastResult = null;
    state.lastResultReady = false;
    state.lastResultScore = null;
    state.autoAdjustSnapshot = null;
    state.autoAdjustChanges = [];
    state.activeFramingPreset = null;
    resetCollage();
    state.edit = { ...NO_EDIT };
    dom.previewImage.removeAttribute('src');
    dom.previewBackdrop.removeAttribute('src');
    dom.previewVideo.removeAttribute('src');
    if (dom.collageStage) {
      dom.collageStage.hidden = true;
      dom.collageStage.innerHTML = '';
    }
    dom.deliverySection.hidden = true;
    dom.studioWorkspace.hidden = true;
    dom.studioEmpty.hidden = false;
    updateTitleBarActions();
    showToast(t('toast.videoClosed'), 'info');
  }

  function setDockTab(tabName) {
    const next = ['timeline', 'framing', 'curve'].includes(tabName) ? tabName : 'timeline';
    state.dockTab = next;
    dom.dockTabs?.forEach((btn) => {
      const active = btn.dataset.dockTab === next;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    });
    dom.dockPanes?.forEach((pane) => {
      const active = pane.dataset.dockPane === next;
      pane.hidden = !active;
      pane.classList.toggle('active', active);
    });
    if (next === 'curve') {
      LP.renderMotionXYPad();
    }
    LP.renderBestMoment();
    LP.updateRecommendedButtonVisibility();
  }

  function activeCollagePaths() {
    return state.collageSlots.filter(Boolean).map((s) => s.path);
  }

  function resetCollage() {
    state.collageSlots = [null, null];
    state.collagePanels = newPanels();
    state.activeCollageSlot = 0;
  }

  /** The videos on screen, in order: 0 is the main video, 1 and 2 are the added ones. */
  function filledCollageSlots() {
    return [0, 1, 2].filter((slot) => slot === 0 || state.collageSlots[slot - 1]);
  }

  /** Where a video is on the screen. With two videos the second one is at the bottom or on the right. */
  function collageSlotLabel(slot) {
    const filled = filledCollageSlots();
    const last = filled.length === 2 && slot === filled[1];
    const names = state.collageLayout === 'columns'
      ? ['collage.left', 'collage.center', 'collage.right']
      : ['collage.slot1', 'collage.slot2', 'collage.slot3'];
    return t(names[last ? 2 : slot]);
  }

  /** How a video is turned. That of the main video is kept with the edit, because it has it without a collage too. */
  function panelTurn(slot) {
    return slot === 0 ? state.edit : state.collagePanels[slot];
  }

  /** Changes the turn of one video. `next` gives the new turn from the old one. */
  async function turnPanel(slot, next, startsAgain) {
    const { quarterTurns, mirrored } = next(panelTurn(slot));
    const { offsetX } = state.collagePanels[slot];
    // Another shape leaves another amount of room, and a mirrored picture keeps the part that is shown.
    const position = startsAgain ? { offsetX: 0, offsetY: 0 } : { offsetX: 0 - offsetX };
    if (slot === 0) state.edit = { ...state.edit, quarterTurns, mirrored };
    LP.stopPreviewPlayback();
    setPanelFraming(slot, slot === 0 ? position : { ...position, quarterTurns, mirrored });
    LP.debouncedEvaluateWallpaper();
    await (slot === 0 ? LP.showTurned() : showPanelStill(slot - 1));
  }

  /** Shows a picture of an added video turned as its panel is. Without `url` it is the picture it already has. */
  async function showPanelStill(slotIdx, url = state.collageSlots[slotIdx]?.stillUrl) {
    const slot = state.collageSlots[slotIdx];
    if (!slot || !url) return;
    slot.stillUrl = url;
    const panel = state.collagePanels[slotIdx + 1];
    const picture = await LP.turnPicture(url, panel);
    const { quarterTurns, mirrored } = state.collagePanels[slotIdx + 1];
    const isCurrent = state.collageSlots[slotIdx] === slot && slot.stillUrl === url
      && quarterTurns === panel.quarterTurns && mirrored === panel.mirrored;
    if (!isCurrent) return;
    slot.thumbUrl = picture;
    renderCollageUI();
  }

  /** Size, position, turn and rest frame of one panel as they were at first. */
  async function resetPanel(slot) {
    const { quarterTurns, mirrored } = panelTurn(slot);
    if (slot === 0) state.edit = { ...state.edit, quarterTurns: 0, mirrored: false };
    LP.stopPreviewPlayback();
    setPanelFraming(slot, FULL_PANEL);
    LP.debouncedEvaluateWallpaper();
    if (slot === 0 && (quarterTurns !== 0 || mirrored)) await LP.showTurned();
    else await LP.refreshPanelStill(slot);
  }

  /** Size of a video at 100% in a panel, where 1 is the panel's width or height. */
  function panelFill(slot, panelWidth, panelHeight) {
    const source = slot === 0 ? state.metadata : state.collageSlots[slot - 1];
    if (!source?.width || !source?.height) return { width: 1, height: 1 };
    const video = panelTurn(slot).quarterTurns % 2 === 1 ? { width: source.height, height: source.width } : source;
    const scale = Math.max(panelWidth / video.width, panelHeight / video.height);
    return { width: (video.width * scale) / panelWidth, height: (video.height * scale) / panelHeight };
  }

  /** Keeps the panel full. The renderers stop at the same place; 1 is the most that Rust accepts. */
  function insidePanel(framing, fill) {
    const roomX = Math.min(1, Math.max(0, fill.width * framing.zoom - 1) / 2);
    const roomY = Math.min(1, Math.max(0, fill.height * framing.zoom - 1) / 2);
    return {
      ...framing,
      offsetX: clamp(framing.offsetX, -roomX, roomX),
      offsetY: clamp(framing.offsetY, -roomY, roomY),
    };
  }

  function panelDuration(slot) {
    if (slot === 0) return Math.max(0.1, Number(state.metadata?.duration_sec) || 2);
    return Math.max(0.1, Number(state.collageSlots[slot - 1]?.duration) || 2);
  }

  function panelFps(slot) {
    if (slot === 0) return Math.max(1, Number(state.metadata?.fps) || 30);
    return Math.max(1, Number(state.collageSlots[slot - 1]?.fps) || 30);
  }

  /** Resting frame shown for a collage panel when the Live Photo stops on its main frame. */
  function panelCoverSec(slot) {
    const custom = state.collagePanels[slot]?.coverSec;
    const dur = panelDuration(slot);
    if (custom != null && Number.isFinite(custom)) return clamp(custom, 0, dur);
    return slot === 0 ? clamp(state.keyframeSec, 0, dur) : LP.collageStillSec(dur);
  }

  function setPanelCover(slot, sec) {
    if (!state.metadata || state.isConverting || !filledCollageSlots().includes(slot)) return;
    const dur = panelDuration(slot);
    const clamped = round3(clamp(Number(sec) || 0, 0, dur));
    LP.stopPreviewPlayback();
    setPanelFraming(slot, { coverSec: clamped });
    LP.debouncedPanelStill(slot);
    LP.debouncedEvaluateWallpaper();
  }

  function stepPanelCover(slot, frames) {
    if (!state.metadata || !filledCollageSlots().includes(slot)) return;
    setPanelCover(slot, panelCoverSec(slot) + frames / panelFps(slot));
  }

  /** Draws every collage video at its own size and position, the same as the export. */
  function layoutCollagePanels() {
    for (const stage of [dom.collageStage, dom.fsCollageStage]) {
      stage?.querySelectorAll('.collage-panel').forEach((panel) => {
        const slot = Number(panel.dataset.slot);
        panel.classList.toggle('active', slot === state.activeCollageSlot);
        if (!panel.clientWidth || !panel.clientHeight) return;
        const fill = panelFill(slot, panel.clientWidth, panel.clientHeight);
        const { zoom, offsetX, offsetY } = insidePanel(state.collagePanels[slot], fill);
        const [width, height] = [fill.width * zoom, fill.height * zoom];
        for (const picture of panel.children) {
          picture.style.width = `${width * 100}%`;
          picture.style.height = `${height * 100}%`;
          picture.style.left = `${(0.5 + offsetX - width / 2) * 100}%`;
          picture.style.top = `${(0.5 + offsetY - height / 2) * 100}%`;
        }
      });
    }
  }

  function setPanelFraming(slot, change) {
    if (!state.metadata || state.isConverting) return;
    const next = { ...state.collagePanels[slot], ...change };
    next.zoom = clamp(next.zoom, 1, MAX_ZOOM);
    if (Math.abs(next.zoom - 1) < 0.005) next.zoom = 1;
    // The room to move is that of the exported panel, whichever screen the preview shows.
    const count = filledCollageSlots().length;
    const [width, height] = state.collageLayout === 'columns' ? [PHONE_SHAPE / count, 1] : [PHONE_SHAPE, 1 / count];
    state.collagePanels[slot] = insidePanel(next, panelFill(slot, width, height));
    LP.discardLastResult();
    layoutCollagePanels();
    renderCollageFraming();
  }

  function selectCollageSlot(slot) {
    if (!filledCollageSlots().includes(slot)) return;
    state.activeCollageSlot = slot;
    layoutCollagePanels();
    renderCollageFraming();
  }

  function setCollageLayout(layout) {
    if (state.isConverting || state.collageLayout === layout) return;
    state.collageLayout = layout;
    // Another panel shape leaves another amount of room.
    if (activeCollagePaths().length > 0) filledCollageSlots().forEach((slot) => setPanelFraming(slot, {}));
    renderCollageUI();
  }

  /** The selected video: its card, its name, its resting frame and its zoom. */
  function renderCollageFraming() {
    const hasCollage = activeCollagePaths().length > 0;
    const filled = filledCollageSlots();
    const active = state.activeCollageSlot;
    [0, 1, 2].forEach((slot) => {
      const selected = hasCollage && slot === active;
      const inCollage = hasCollage && filled.includes(slot);
      const customCover = state.collagePanels[slot]?.coverSec;
      dom.collageCards[slot]?.classList.toggle('active', selected);
      dom.collageSelects[slot]?.setAttribute('aria-pressed', String(selected));
      if (dom.collageSelects[slot]) dom.collageSelects[slot].disabled = !inCollage;
      // With two videos the free card has no place on the screen yet.
      if (dom.collageTags[slot]) {
        const label = hasCollage && !filled.includes(slot) ? '' : collageSlotLabel(slot);
        dom.collageTags[slot].textContent = inCollage && customCover != null
          ? `${label} · ${customCover.toFixed(2)}s`
          : label;
      }
    });
    const framing = state.collagePanels[active];
    const dur = panelDuration(active);
    const cover = panelCoverSec(active);
    if (dom.collageFraming) {
      dom.collageFraming.hidden = !hasCollage;
      dom.collageEditing.textContent = t('collage.editing', { name: collageSlotLabel(active) });
      if (dom.rangePanelCover) {
        dom.rangePanelCover.max = String(dur);
        dom.rangePanelCover.value = String(cover);
      }
      if (dom.valPanelCover) dom.valPanelCover.textContent = `${cover.toFixed(2)}s`;
      dom.rangePanelZoom.value = String(Math.round(framing.zoom * 100));
      dom.valPanelZoom.textContent = `${Math.round(framing.zoom * 100)}%`;
      dom.btnPanelReset.disabled = framing.zoom === 1 && framing.offsetX === 0 && framing.offsetY === 0 && framing.coverSec == null
        && panelTurn(active).quarterTurns === 0 && !panelTurn(active).mirrored;
    }
    if (dom.timelineCollageBar) {
      dom.timelineCollageBar.hidden = !hasCollage;
      if (hasCollage) {
        [0, 1, 2].forEach((slot) => {
          const btn = dom.tlCollageSlots[slot];
          if (!btn) return;
          const visible = filled.includes(slot);
          btn.hidden = !visible;
          if (!visible) return;
          const selected = slot === active;
          btn.classList.toggle('active', selected);
          btn.setAttribute('aria-pressed', String(selected));
          btn.textContent = `${collageSlotLabel(slot)} · ${panelCoverSec(slot).toFixed(2)}s`;
        });
        if (dom.rangeTlCover) {
          dom.rangeTlCover.max = String(dur);
          dom.rangeTlCover.value = String(cover);
        }
        if (dom.valTlCover) dom.valTlCover.textContent = `${cover.toFixed(2)}s`;
      }
    }
  }

  function renderCollageStage(container, mainThumbUrl) {
    if (!container) return;
    const slots = filledCollageSlots();
    if (!state.metadata || slots.length === 1) {
      container.hidden = true;
      container.innerHTML = '';
      delete container.dataset.videos;
      return;
    }
    const videos = JSON.stringify(slots.map((slot) => [slot, slot === 0 ? state.metadata.path : state.collageSlots[slot - 1].path]));
    container.hidden = false;
    container.classList.toggle('columns', state.collageLayout === 'columns');
    // Built again only for other videos, so a new cover picture does not interrupt playing or dragging.
    if (container.dataset.videos !== videos) {
      container.dataset.videos = videos;
      container.innerHTML = slots.map((slot) => `
        <div class="collage-panel" data-slot="${slot}">
          <img alt="" draggable="false" />
          ${slot === 0 ? '<video muted playsinline preload="auto" hidden></video>' : ''}
        </div>
      `).join('') + '<video class="collage-movie" muted playsinline preload="auto" hidden></video>';
    }
    container.querySelectorAll('.collage-panel').forEach((panel) => {
      const slot = Number(panel.dataset.slot);
      const src = slot === 0 ? mainThumbUrl || dom.previewImage.src : state.collageSlots[slot - 1].thumbUrl;
      const image = panel.querySelector('img');
      if (src && image.src !== src) image.src = src;
    });
    layoutCollagePanels();
  }

  function renderCollageUI() {
    const extras = activeCollagePaths();
    const hasCollage = extras.length > 0;
    if (dom.dockCollageBadge) {
      dom.dockCollageBadge.hidden = !hasCollage;
      dom.dockCollageBadge.textContent = String(1 + extras.length);
    }
    if (dom.btnCollageClear) dom.btnCollageClear.hidden = !hasCollage;
    // The size, position and background of a single video do nothing in a collage. Its turn buttons work on the selected one.
    if (dom.dockFramingTop) dom.dockFramingTop.hidden = hasCollage;
    const place = hasCollage ? dom.collageFraming : dom.fitButtons;
    if (place && dom.turnButtons.parentElement !== place) place.insertBefore(dom.turnButtons, hasCollage ? dom.btnPanelReset : null);
    dom.previewMediaWrap.classList.toggle('has-collage', hasCollage);
    for (const [button, layout] of [[dom.btnCollageRows, 'rows'], [dom.btnCollageColumns, 'columns']]) {
      button?.classList.toggle('active', state.collageLayout === layout);
      button?.setAttribute('aria-pressed', String(state.collageLayout === layout));
    }
    Quiet.autoOpen(dom.collageDeck, hasCollage);
    if (dom.collageName0) {
      dom.collageName0.textContent = state.metadata?.file_name || '—';
    }
    if (dom.collageThumb0) {
      const src = dom.previewImage.src;
      dom.collageThumb0.hidden = !src;
      if (src) dom.collageThumb0.src = src;
    }

    [0, 1].forEach((idx) => {
      const slot = state.collageSlots[idx];
      const slotEl = idx === 0 ? dom.collageSlot1 : dom.collageSlot2;
      const thumbEl = idx === 0 ? dom.collageThumb1 : dom.collageThumb2;
      const nameEl = idx === 0 ? dom.collageName1 : dom.collageName2;
      const pickBtn = idx === 0 ? dom.btnCollagePick1 : dom.btnCollagePick2;
      const removeBtn = idx === 0 ? dom.btnCollageRemove1 : dom.btnCollageRemove2;
      if (!slotEl) return;
      slotEl.classList.toggle('filled', Boolean(slot));
      if (thumbEl) {
        thumbEl.hidden = !slot?.thumbUrl;
        if (slot?.thumbUrl) thumbEl.src = slot.thumbUrl;
      }
      if (nameEl) {
        nameEl.textContent = slot ? slot.name : t(idx === 0 ? 'collage.addSlot2' : 'collage.addSlot3');
      }
      if (pickBtn) {
        pickBtn.textContent = t(slot ? 'collage.replace' : 'collage.pick');
      }
      if (removeBtn) {
        removeBtn.hidden = !slot;
      }
    });

    renderCollageFraming();
    renderCollageStage(dom.collageStage, dom.previewImage.src);
    if (state.fullscreenOpen) {
      renderCollageStage(dom.fsCollageStage, dom.previewImage.src);
    }
  }

  async function pickCollageVideo(slotIdx) {
    if (!state.metadata || state.isConverting) return;
    try {
      const selectedPath = await invokeCommand('pick_video_file', {
        title: t('empty.pickerTitle'),
        filterName: t('empty.pickerFilter'),
      });
      if (!selectedPath) return;
      // Checks that it is a video, gives its size, and lets the preview play it.
      const { metadata } = await invokeCommand('probe_video', { path: selectedPath, collage: true });
      const name = selectedPath.split(/[\\/]/).pop() || 'Video';
      let thumbUrl = '';
      try {
        const frame = await invokeCommand('extract_frame_preview', {
          path: selectedPath,
          timeSec: LP.collageStillSec(metadata.duration_sec),
          maxWidth: 900,
        });
        thumbUrl = frame?.data_url || '';
      } catch (_) {}
      state.collageSlots[slotIdx] = { path: selectedPath, name, thumbUrl, stillUrl: thumbUrl, width: metadata.width, height: metadata.height, duration: metadata.duration_sec, fps: metadata.fps };
      state.collagePanels[slotIdx + 1] = FULL_PANEL;
      state.activeCollageSlot = slotIdx + 1;
      state.activeFramingPreset = null;
      LP.stopPreviewPlayback();
      LP.discardLastResult();
      if (!state.lockscreenMode) LP.setLockscreenMode(true);
      renderCollageUI();
      LP.renderAdjust();
      LP.debouncedEvaluateWallpaper();
      showToast(t('toast.collageAdded', { name }), 'success');
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  function removeCollageVideo(slotIdx) {
    if (!state.collageSlots[slotIdx]) return;
    state.collageSlots[slotIdx] = null;
    state.collagePanels[slotIdx + 1] = FULL_PANEL;
    state.activeCollageSlot = 0;
    LP.stopPreviewPlayback();
    LP.discardLastResult();
    renderCollageUI();
    LP.renderAdjust();
    LP.debouncedEvaluateWallpaper();
  }

  function clearCollage() {
    if (activeCollagePaths().length === 0) return;
    resetCollage();
    LP.stopPreviewPlayback();
    LP.discardLastResult();
    renderCollageUI();
    LP.renderAdjust();
    LP.debouncedEvaluateWallpaper();
    LP.requestFramePreview(state.keyframeSec);
    showToast(t('toast.collageCleared'), 'info');
  }

  Object.assign(LP, {
    switchView, updateTitleBarActions, closeCurrentVideo, setDockTab, activeCollagePaths,
    resetCollage, filledCollageSlots, collageSlotLabel, panelFill, insidePanel,
    panelDuration, panelFps, panelCoverSec, setPanelCover, stepPanelCover,
    layoutCollagePanels, setPanelFraming, turnPanel, showPanelStill, resetPanel, selectCollageSlot, setCollageLayout,
    renderCollageFraming, renderCollageStage, renderCollageUI, pickCollageVideo,
    removeCollageVideo, clearCollage,
  });
})();
