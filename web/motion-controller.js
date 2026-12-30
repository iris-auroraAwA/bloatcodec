/* BloatCodec 反馈层。
   Motion 负责短节拍与局部编排，NumberFlow 显示 app.js 提交的结果，
   bezier-easing 提供按下曲线。网络、文件和文案都由 app.js 管理。 */
(() => {
  'use strict';
  const M = window.BloatMotion;
  if (!M) return;
  const E = M.curves;
  if (document.documentElement.dataset.motion !== 'on') return;
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  const quiet = () => reduced.matches;
  const live = new Set();
  const track = (animation) => {
    if (!animation) return animation;
    live.add(animation);
    Promise.resolve(animation.finished).catch(() => {}).then(() => live.delete(animation));
    return animation;
  };
  const stop = (animation) => {
    if (!animation) return;
    try { animation.stop(); } catch (_) { /* 已结束 */ }
    live.delete(animation);
  };

  // 触屏按下只给 185ms 的轻微压缩；鼠标悬停和按下不加位移放大，工具类按钮保持稳定。
  document.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || quiet() || e.pointerType !== 'touch') return;
    const target = e.target.closest('.btn:not(:disabled), .seg-btn, .tabs button, .unit-seg button, .presets button, .icon-btn, .dropzone');
    if (!target || !target.animate) return;
    stop(target.__press);
    target.__press = track(target.animate([
      { transform: 'scale(0.976)', offset: 0 },
      { transform: 'scale(1.012)', offset: 0.46 },
      { transform: 'scale(1)', offset: 1 },
    ], { duration: 185, easing: 'cubic-bezier(0.3,1.22,0.58,1)' }));
  }, { passive: true });

  // 文件拖入时只强调落点，不做跟随或弹跳；移出/放下立即收尾。
  let dragDepth = 0;
  const settleDrop = (on) => {
    const zone = document.querySelector('#drop-compress:not(.hidden)');
    if (!zone || quiet()) return;
    stop(zone.__drop);
    zone.__drop = track(M.animate(zone, { scale: on ? [1, 0.995] : [0.995, 1.004, 1] }, {
      duration: on ? 0.13 : 0.21, ease: on ? E.glide : E.press,
    }));
  };
  document.addEventListener('dragenter', (e) => {
    if (e.dataTransfer && [...e.dataTransfer.types].includes('Files')) { dragDepth += 1; settleDrop(true); }
  });
  document.addEventListener('dragleave', () => { dragDepth = Math.max(0, dragDepth - 1); if (!dragDepth) settleDrop(false); });
  document.addEventListener('drop', () => { dragDepth = 0; settleDrop(false); });
  window.addEventListener('blur', () => { dragDepth = 0; });

  // 用真实事件位置给按钮一个 340ms 的局部确认；不改变 click、链接与键盘触发。
  let rippleAnim = null;
  let rippleDot = null;
  let rippleStamp = 0;
  const hideRipple = () => {
    stop(rippleAnim);
    rippleAnim = null;
    if (rippleDot) rippleDot.style.opacity = '0';
    rippleDot = null;
    rippleStamp += 1;
  };
  document.addEventListener('click', (e) => {
    if (e.button !== 0 || e.detail === 0 || quiet()) return;
    const target = e.target.closest('.btn:not(:disabled), .icon-btn, .format-seg .seg-btn, .tabs button, .unit-seg button, .presets button');
    if (!target) return;
    const layer = target.querySelector(':scope > .motion-ink');
    const dot = layer && layer.firstElementChild;
    if (!dot || !dot.animate) return;
    const box = layer.getBoundingClientRect();
    if (!box.width || !box.height) return;
    const x = Math.max(0, Math.min(box.width, e.clientX - box.left));
    const y = Math.max(0, Math.min(box.height, e.clientY - box.top));
    hideRipple();
    const stamp = ++rippleStamp;
    rippleDot = dot;
    dot.style.opacity = '1';
    rippleAnim = track(M.animate(dot, {
      x: x - 64, y: y - 64, scale: [0.45, 1, 1], opacity: [0.16, 0.25, 0],
    }, {
      duration: 0.34, ease: E.exit, delay: 0.025,
      onComplete: () => { if (stamp === rippleStamp) hideRipple(); },
    }));
  });

  // 数据已由 app.js 写进结果卡后，才让结论区归位；结果改变时重播一次。
  let lastHead = '';
  function resultReady(card) {
    if (!card || card.classList.contains('hidden') || quiet()) return;
    const head = card.querySelector('.result-head');
    if (!head || !head.animate) return;
    const key = cardKey(card);
    if (!key || key === lastHead) return;
    lastHead = key;
    stop(head.__settle);
    head.__settle = track(M.animate(head, { y: [3, 0] }, { duration: 0.24, ease: E.glide }));
  }
  const cardKey = (card) => [
    card.querySelector('.ratio-sub')?.textContent || '',
    card.querySelector('.saved-path')?.textContent || '',
    card.querySelector('.stat-grid')?.textContent || '',
    card.querySelector('.verify')?.className || '',
  ].join('|');
  const card = document.querySelector('#result-card');
  if (card) new MutationObserver(() => resultReady(card)).observe(card, { childList: true, attributes: true, attributeFilter: ['class'] });

  // 清楚的轮廓与很小的正向纵深，让历史卡内每个操作看起来可以独立点击。
  const fieldState = document.querySelector('.history-list');
  if (fieldState) {
    const changed = (ev) => {
      if (ev.key !== 'Enter' && ev.key !== ' ') return;
      const el = ev.target.closest('.icon-btn');
      if (!el || quiet()) return;
      stop(el.__press);
      el.__press = track(el.animate({ transform: ['scale(0.94)', 'scale(1)'] }, { duration: 0.18, easing: 'cubic-bezier(0.3,1.22,0.58,1)' }));
    };
    fieldState.addEventListener('keydown', changed, true);
  }

  // 只读的提示层：新提示接手当前状态播报，不叠加 live 区域产生重复朗读。
  const notes = document.querySelector('#toasts');
  if (notes) new MutationObserver((items) => {
    for (const item of items) for (const el of item.addedNodes) {
      if (el.nodeType !== 1 || !el.classList.contains('toast')) continue;
      for (const old of [...notes.children]) if (old !== el && old.classList.contains('toast')) old.removeAttribute('role');
      if (!el.hasAttribute('role')) el.setAttribute('role', el.classList.contains('error') ? 'alert' : 'status');
    }
  }).observe(notes, { childList: true });

  reduced.addEventListener('change', () => {
    if (!quiet()) return;
    for (const animation of [...live]) stop(animation);
    hideRipple();
    lastHead = '';
  });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) for (const animation of [...live]) animation.pause();
    else for (const animation of [...live]) animation.play();
  });
})();
