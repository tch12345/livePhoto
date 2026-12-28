/* Progressive disclosure for the whole UI: "?" help tips, "More" menus and sections that open
   by themselves when something needs attention. Plain script, loaded before app.js.

   Help tip:  <button class="help-tip" data-help="some.key">?</button>
   Menu:      <details class="menu"><summary>…</summary><div class="menu-list">…</div></details> */
(() => {
  'use strict';

  const GAP = 8;
  let tip = null;
  let owner = null;
  let pinned = false; // opened by a click or tap, so moving the pointer away keeps it

  function place() {
    const box = owner.getBoundingClientRect();
    const size = tip.getBoundingClientRect();
    const left = Math.min(Math.max(GAP, box.left + box.width / 2 - size.width / 2), innerWidth - size.width - GAP);
    const below = box.bottom + GAP;
    const top = below + size.height > innerHeight - GAP ? Math.max(GAP, box.top - size.height - GAP) : below;
    tip.style.left = `${left}px`;
    tip.style.top = `${top}px`;
  }

  function openTip(button, pin) {
    if (!tip) {
      tip = document.createElement('div');
      tip.id = 'help-popover';
      tip.className = 'help-popover';
      tip.setAttribute('role', 'tooltip');
      document.body.append(tip);
    }
    owner?.removeAttribute('aria-describedby');
    owner = button;
    pinned = pin;
    tip.textContent = I18n.t(button.dataset.help);
    tip.hidden = false;
    button.setAttribute('aria-describedby', tip.id);
    place();
  }

  function closeTip() {
    if (!owner) return false;
    owner.removeAttribute('aria-describedby');
    owner = null;
    pinned = false;
    tip.hidden = true;
    return true;
  }

  function closeMenus(except) {
    let closed = false;
    document.querySelectorAll('details.menu[open]').forEach((menu) => {
      if (menu === except) return;
      menu.open = false;
      closed = true;
    });
    return closed;
  }

  // Captured before the page's own handlers, so a tip inside a summary or the drop zone only explains.
  document.addEventListener('click', (e) => {
    const button = e.target.closest('.help-tip');
    if (button) {
      e.preventDefault();
      e.stopPropagation();
      if (owner === button && pinned) closeTip();
      else openTip(button, true);
      return;
    }
    closeTip();
    const menu = e.target.closest('details.menu');
    closeMenus(menu);
    if (menu && e.target.closest('.menu-item')) setTimeout(() => { menu.open = false; });
  }, true);

  document.addEventListener('pointerover', (e) => {
    if (e.pointerType !== 'mouse' || pinned) return;
    const button = e.target.closest('.help-tip');
    if (button) openTip(button, false);
    else closeTip();
  });

  document.addEventListener('focusin', (e) => {
    if (e.target.matches('.help-tip:focus-visible')) openTip(e.target, false);
    else if (!pinned) closeTip();
  });

  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    const closedTip = closeTip();
    if (closeMenus() || closedTip) {
      e.preventDefault();
      e.stopPropagation();
    }
  }, true);

  // A menu opens towards the side with more room, and scrolls if it is still too tall. `toggle` does not bubble, so listen while capturing.
  document.addEventListener('toggle', (e) => {
    if (!e.target.matches?.('details.menu[open]')) return;
    const list = e.target.querySelector('.menu-list');
    if (!list) return;
    e.target.classList.remove('up');
    list.style.removeProperty('--menu-room');
    const button = e.target.querySelector('summary').getBoundingClientRect();
    const pane = e.target.closest('.view')?.getBoundingClientRect() ?? { top: 0, bottom: innerHeight };
    const below = pane.bottom - button.bottom - 2 * GAP;
    const above = button.top - pane.top - 2 * GAP;
    const up = list.offsetHeight > below && above > below;
    e.target.classList.toggle('up', up);
    list.style.setProperty('--menu-room', `${Math.max(120, up ? above : below)}px`);
  }, true);

  window.addEventListener('resize', closeTip);
  document.addEventListener('scroll', closeTip, true);

  /** Opens or closes a section when `open` changes. Between changes, the user's own choice is kept. */
  function autoOpen(details, open) {
    if (!details || details.dataset.auto === String(open)) return;
    details.dataset.auto = String(open);
    details.open = open;
  }

  globalThis.Quiet = { autoOpen, closeTip };
})();
