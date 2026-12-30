/* Sending to and receiving from a device on any network: the "Anywhere" side of the transfer window. */
(function () {
  'use strict';

  const { t } = I18n;
  const LP = window.LP;
  const { dom, state, invokeCommand, showToast, describeError } = LP;
  const $ = (id) => document.getElementById(id);
  const STEP_MS = 500;

  let item = null; // what is sent; null to receive
  let openWifi = null; // opens the Wi-Fi side again for the same thing
  let way = 'wifi';
  let status = null; // the last event, see `Event` in crates/livephoto-p2p
  let problem = null;
  let answered = false;
  let timer = null;
  let run = 0;
  // One command after the other, or a late start could outlive its stop.
  let queue = Promise.resolve();

  const inOrder = (work) => {
    const result = queue.then(work);
    queue = result.catch(() => {});
    return result;
  };

  /** Called when the window opens for something. The Wi-Fi side is always the first. */
  function useWifi(what, again) {
    item = what;
    openWifi = again;
    way = 'wifi';
  }

  async function stopAnywhere() {
    run += 1;
    clearInterval(timer);
    timer = null;
    const wasUsed = way === 'anywhere';
    [status, problem, answered] = [null, null, false];
    if (wasUsed) await inOrder(() => invokeCommand('stop_p2p')).catch(() => {});
  }

  async function chooseWay(next) {
    if (next === way) return;
    if (next === 'wifi') {
      await openWifi();
      return;
    }
    await LP.stopActiveTransferServer();
    way = 'anywhere';
    $('p2p-input').value = '';
    LP.renderTransferModal();
    if (item) await start('start_p2p_send', item);
  }

  async function start(command, args) {
    await stopAnywhere();
    const mine = run;
    renderAnywhere();
    try {
      await inOrder(() => invokeCommand(command, args));
      if (mine !== run) return;
      timer = setInterval(() => look(mine), STEP_MS);
    } catch (err) {
      if (mine === run) problem = describeError(err);
    }
    renderAnywhere();
  }

  async function look(mine) {
    try {
      const next = await invokeCommand('get_p2p_status');
      if (mine !== run || !next) return;
      status = next;
      if (['completed', 'failed', 'cancelled'].includes(next.state)) {
        clearInterval(timer);
        timer = null;
        if (next.state === 'completed' && !item) await takeFiles();
      }
    } catch (err) {
      if (mine !== run) return;
      clearInterval(timer);
      problem = describeError(err);
    }
    renderAnywhere();
  }

  async function takeFiles() {
    problem = null;
    try {
      const got = await inOrder(() => invokeCommand('take_p2p_files'));
      const converted = got.kind === 'motion_photo'
        ? await invokeCommand('convert_android_motion_photo_to_ios', { inputPath: got.path })
        : null;
      await LP.closePhoneTransfer();
      const record = got.history_record || converted?.history_record;
      if (record) {
        state.history = [record, ...state.history.filter((one) => one.id !== record.id)];
        LP.renderHistory();
        LP.switchView('library');
      } else {
        LP.switchView('studio');
        await LP.loadVideoPath(got.path);
      }
      showToast(t('p2p.received', { name: got.name }), 'success');
    } catch (err) {
      problem = describeError(err);
      renderAnywhere();
    }
  }

  function line() {
    if (problem) return problem;
    switch (status?.state) {
      case 'waiting': return t('p2p.scan');
      case 'pairing_request': return answered ? t('p2p.preparing') : t('p2p.compare', { device: status.device_name });
      case 'waiting_for_sender': return t('p2p.waitAllow');
      case 'transferring': {
        const percent = Math.floor((100 * status.bytes_done) / Math.max(status.bytes_total, 1));
        return t(status.link === 'relay' ? 'p2p.throughRelay' : 'p2p.direct', { percent });
      }
      case 'completed': return t(item ? 'p2p.sent' : 'p2p.preparing');
      case 'failed': return t(`problem.p2p_${status.code}`);
      case 'cancelled': return t('problem.p2p_interrupted');
      default: return t(item || timer ? 'p2p.preparing' : 'p2p.enter');
    }
  }

  function renderAnywhere() {
    const isHere = way === 'anywhere';
    $('transfer-wifi').hidden = isHere;
    $('transfer-p2p').hidden = !isHere;
    for (const button of document.querySelectorAll('[data-transfer-way]')) {
      const isOn = button.dataset.transferWay === way;
      button.classList.toggle('active', isOn);
      button.setAttribute('aria-pressed', String(isOn));
    }
    if (!item && !state.transferMode) dom.transferTitle.textContent = t('upload.title');
    if (!isHere) return;

    const step = problem ? 'problem' : status?.state;
    const hasEnded = ['problem', 'failed', 'cancelled'].includes(step);
    $('p2p-line').textContent = line();
    const code = step === 'waiting' ? status.ticket : '';
    if ($('p2p-code').textContent !== code) {
      $('p2p-code').textContent = code;
      $('p2p-qr').innerHTML = code && globalThis.QrCode ? globalThis.QrCode.toSvg(code) : '';
    }
    $('p2p-qr').hidden = !code;
    $('p2p-code-row').hidden = !code;
    $('p2p-enter').hidden = Boolean(item) || (!hasEnded && Boolean(step || timer));
    $('p2p-digits').textContent = status?.digits || '';
    $('p2p-digits').hidden = problem || !status?.digits;
    $('p2p-answer').hidden = step !== 'pairing_request' || answered;
    $('p2p-progress').hidden = step !== 'transferring';
    if (step === 'transferring') $('p2p-progress').value = status.bytes_done / Math.max(status.bytes_total, 1);
    // What has arrived is kept, so saving it can be tried again.
    $('btn-p2p-again').hidden = !hasEnded || (!item && status?.state !== 'completed');
  }

  function answer(allow) {
    answered = true;
    renderAnywhere();
    invokeCommand('answer_p2p', { allow }).catch(() => {});
  }

  function setupAnywhere() {
    for (const button of document.querySelectorAll('[data-transfer-way]')) {
      button.addEventListener('click', () => chooseWay(button.dataset.transferWay));
    }
    $('p2p-enter').addEventListener('submit', (e) => {
      e.preventDefault();
      const code = $('p2p-input').value.trim();
      if (code) start('start_p2p_receive', { code });
    });
    $('btn-p2p-allow').addEventListener('click', () => answer(true));
    $('btn-p2p-decline').addEventListener('click', () => answer(false));
    $('btn-p2p-again').addEventListener('click', () => (item ? start('start_p2p_send', item) : takeFiles()));
    $('btn-p2p-copy').addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(status.ticket);
        showToast(t('p2p.copied'), 'success');
      } catch (_) {}
    });
  }

  Object.assign(LP, { useWifi, stopAnywhere, renderAnywhere, setupAnywhere });
})();
