/* Sending to and receiving from a device on any network: the "Anywhere" side of the transfer window. */
(function () {
  'use strict';

  const { t } = I18n;
  const LP = window.LP;
  const { dom, state, invokeCommand, showToast, describeError } = LP;
  const $ = (id) => document.getElementById(id);
  const STEP_MS = 500;

  let items = null; // what is sent, see `ToSend` in src-tauri/src/p2p.rs; null to receive
  let openWifi = null; // opens the Wi-Fi side again for the same thing
  let way = 'wifi';
  let devices = [];
  let last = null; // command and arguments, to try the same again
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
    items = what && [what];
    openWifi = again;
    way = 'wifi';
  }

  async function stopAnywhere() {
    run += 1;
    clearInterval(timer);
    [timer, last] = [null, null];
    const wasUsed = way === 'anywhere';
    [status, problem, answered] = [null, null, false];
    $('p2p-remember').checked = false;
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
    devices = await invokeCommand('list_p2p_devices').catch(() => []);
    LP.renderTransferModal();
    // Nothing to choose from: straight to the code.
    if (items && !devices.length) await send();
  }

  const send = (args) => start('start_p2p_send', { items, ...args });

  /** Several finished Live Photos in one transfer. There is no Wi-Fi side for that. */
  async function sendRecords(records) {
    await LP.stopActiveTransferServer();
    items = records.map((one) => ({
      title: one.source_name, image_path: one.image_path, video_path: one.video_path, keyframe_offset_sec: -1,
    }));
    [openWifi, way] = [null, 'wifi'];
    dom.transferModal.hidden = false;
    await chooseWay('anywhere');
  }

  /** One button for every remembered device, and one for any other. */
  function renderChoice(isOpen) {
    $('p2p-choose').hidden = !isOpen;
    const button = (text, args) => {
      const one = document.createElement('button');
      one.type = 'button';
      one.className = 'btn-secondary';
      one.textContent = text;
      one.addEventListener('click', () => send(args));
      return one;
    };
    const known = devices.map(({ id, name }) => button(t('p2p.sendTo', { device: name }), { deviceId: id }));
    $('p2p-choose').replaceChildren(...known, button(t('p2p.newDevice')));
  }

  async function start(command, args) {
    await stopAnywhere();
    last = [command, args];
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
        if (!items) await takeFiles();
      }
    } catch (err) {
      if (mine !== run) return;
      clearInterval(timer);
      problem = describeError(err);
    }
    renderAnywhere();
  }

  /** Saves everything that has arrived. Returns the Live Photos, the videos and the reason why something is missing. */
  async function saveArrivals() {
    const { saved, problem: reason } = await inOrder(() => invokeCommand('take_p2p_files'));
    const got = { names: [], records: [], videos: [], problem: reason && describeError(reason) };
    for (const { kind, name, path, history_record: ready } of saved) {
      try {
        const record = kind === 'motion_photo'
          ? (await invokeCommand('convert_android_motion_photo_to_ios', { inputPath: path })).history_record
          : ready;
        if (record) got.records.push(record);
        else got.videos.push(path);
        got.names.push(name);
      } catch (err) {
        got.problem = describeError(err);
      }
    }
    const ids = new Set(got.records.map((one) => one.id));
    state.history = [...got.records, ...state.history.filter((one) => !ids.has(one.id))];
    if (ids.size) LP.renderHistory();
    return got;
  }

  const receivedText = ({ names }) => (names.length === 1 ? t('p2p.received', { name: names[0] }) : t('p2p.receivedMany', { count: names.length }));

  async function takeFiles() {
    problem = null;
    try {
      const got = await saveArrivals();
      if (!got.names.length) {
        problem = got.problem;
        renderAnywhere();
        return;
      }
      const reason = got.problem || (status?.state === 'completed' ? null : line());
      await LP.closePhoneTransfer();
      if (got.records.length) LP.switchView('library');
      if (got.videos.length === 1 && !got.records.length) {
        LP.switchView('studio');
        await LP.loadVideoPath(got.videos[0]);
      } else if (got.videos.length) {
        await LP.addToBatch(got.videos);
      }
      showToast(receivedText(got), 'success');
      if (reason) showToast(reason, 'error');
    } catch (err) {
      problem = describeError(err);
      renderAnywhere();
    }
  }

  function progressText({ bytes_done: done, bytes_total: total, item, count, link }) {
    const percent = Math.floor((100 * done) / Math.max(total, 1));
    const text = t(link === 'relay' ? 'p2p.throughRelay' : 'p2p.direct', { percent });
    return count > 1 ? t('p2p.itemOf', { item, count, text }) : text;
  }

  function line() {
    if (problem) return problem;
    switch (status?.state) {
      case 'waiting': return t('p2p.scan');
      case 'waiting_for': return t('p2p.waitReceiver', { device: status.device_name });
      case 'waiting_for_accept': return t('p2p.waitAccept', { device: status.device_name });
      case 'pairing_request': return answered ? t('p2p.preparing') : t('p2p.compare', { device: status.device_name });
      case 'waiting_for_sender': return t('p2p.waitAllow');
      case 'transferring': return progressText(status);
      case 'completed': return t(items ? 'p2p.sent' : 'p2p.preparing');
      case 'failed': return t(`problem.p2p_${status.code}`);
      case 'cancelled': return t('problem.p2p_interrupted');
      default:
        if (last) return t('p2p.preparing');
        return t(items ? 'p2p.choose' : 'p2p.enter');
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
    $('transfer-ways').hidden = !openWifi;
    if (items?.length > 1) dom.transferTitle.textContent = t('p2p.sendMany', { count: items.length });
    if (!items && !state.transferMode) dom.transferTitle.textContent = t('upload.title');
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
    const isOpen = hasEnded || !last;
    $('p2p-enter').hidden = Boolean(items) || !isOpen;
    renderChoice(Boolean(items) && isOpen && devices.length > 0);
    $('p2p-digits').textContent = status?.digits || '';
    $('p2p-digits').hidden = problem || !status?.digits;
    $('p2p-answer').hidden = step !== 'pairing_request' || answered;
    $('p2p-remember-row').hidden = $('p2p-answer').hidden;
    $('p2p-progress').hidden = step !== 'transferring';
    if (step === 'transferring') $('p2p-progress').value = status.bytes_done / Math.max(status.bytes_total, 1);
    // What has arrived is kept, so saving it can be tried again.
    $('btn-p2p-again').hidden = !hasEnded || (!items && status?.state !== 'completed');
  }

  function answer(allow) {
    answered = true;
    renderAnywhere();
    invokeCommand('answer_p2p', { allow, remember: allow && $('p2p-remember').checked }).catch(() => {});
  }

  /** The remembered devices in Settings. */
  async function showDevices(change = () => invokeCommand('list_p2p_devices')) {
    let devices;
    try {
      devices = await change();
    } catch (err) {
      showToast(describeError(err), 'error');
      return;
    }
    $('p2p-devices').hidden = devices.length === 0;
    $('p2p-device-list').replaceChildren(...devices.map(({ id, name, accepts_all: acceptsAll }) => {
      const row = document.createElement('div');
      row.className = 'p2p-device';
      const label = document.createElement('span');
      label.textContent = name;
      const always = document.createElement('label');
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.checked = acceptsAll;
      box.addEventListener('change', () => showDevices(() => invokeCommand('set_p2p_accepts_all', { id, acceptsAll: box.checked })));
      always.append(box, t('p2p.acceptsAll'));
      const forget = document.createElement('button');
      forget.type = 'button';
      forget.className = 'btn-ghost';
      forget.textContent = t('p2p.forget');
      forget.setAttribute('aria-label', `${t('p2p.forget')}: ${name}`);
      forget.addEventListener('click', () => showDevices(() => invokeCommand('forget_p2p_device', { id })));
      row.append(label, always, forget);
      return row;
    }));
  }

  // A remembered device calls this computer. The window opens by itself, whatever the user is doing.
  let call = null; // the last event
  let isCallAnswered = false;

  async function onCall(event) {
    call = event;
    if (event.state === 'incoming') {
      isCallAnswered = false;
      $('inbox-always').checked = false;
    }
    // What arrives without a question must not get in the way.
    if (['incoming', 'waiting_for_sender'].includes(event.state)) $('inbox-modal').hidden = false;
    renderCall();
    if (!['completed', 'failed', 'cancelled'].includes(event.state)) return;
    const wasShown = !$('inbox-modal').hidden;
    $('inbox-modal').hidden = true;
    try {
      const got = await saveArrivals();
      if (got.names.length) showToast(receivedText(got), 'success');
      if (got.videos.length === 1 && !state.metadata) await LP.loadVideoPath(got.videos[0]);
      else if (got.videos.length) await LP.batch.add(got.videos);
      if (got.problem) showToast(got.problem, 'error');
    } catch (err) {
      showToast(describeError(err), 'error');
    }
    const isOwnNo = event.code === 'declined' && isCallAnswered;
    if (event.state === 'failed' && wasShown && !isOwnNo) showToast(t(`problem.p2p_${event.code}`), 'error');
  }

  function renderCall() {
    if (!call) return;
    const isQuestion = call.state === 'incoming' && !isCallAnswered;
    const isMoving = call.state === 'transferring';
    const { device_name: device, title, count } = call;
    $('inbox-line').textContent = isQuestion ? t(count > 1 ? 'p2p.incomingMany' : 'p2p.incoming', { device, name: title, count })
      : call.state === 'waiting_for_sender' ? t('p2p.waitAllow')
      : isMoving ? progressText(call) : t('p2p.preparing');
    $('inbox-digits').textContent = call.digits || '';
    $('inbox-digits').hidden = !call.digits;
    $('inbox-progress').hidden = !isMoving;
    if (isMoving) $('inbox-progress').value = call.bytes_done / Math.max(call.bytes_total, 1);
    $('inbox-always-row').hidden = !isQuestion;
    $('inbox-answer').hidden = !isQuestion;
    $('btn-inbox-stop').hidden = isQuestion;
  }

  function answerCall(allow) {
    isCallAnswered = true;
    renderCall();
    invokeCommand('answer_p2p_inbox', { allow, always: allow && $('inbox-always').checked }).catch(() => {});
  }

  function setupAnywhere() {
    // Everything else still works when nobody can call.
    window.__TAURI__?.event?.listen('p2p-inbox', ({ payload }) => onCall(payload))
      .then(() => invokeCommand('open_p2p_inbox')).catch((err) => console.warn('p2p inbox:', err));
    $('btn-inbox-accept').addEventListener('click', () => answerCall(true));
    $('btn-inbox-decline').addEventListener('click', () => answerCall(false));
    $('btn-inbox-stop').addEventListener('click', () => invokeCommand('stop_p2p_inbox').catch(() => {}));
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
    $('btn-p2p-again').addEventListener('click', () => (items ? start(...last) : takeFiles()));
    $('btn-p2p-copy').addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(status.ticket);
        showToast(t('p2p.copied'), 'success');
      } catch (_) {}
    });
  }

  Object.assign(LP, { useWifi, sendRecords, stopAnywhere, renderAnywhere, setupAnywhere, showDevices, onCall, renderCall });
})();
