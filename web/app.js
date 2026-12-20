(() => {
  "use strict";

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  const ICON = {
    download: '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4 19h16"/></svg>',
    folder: '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
    check: '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>',
    cross: '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6l12 12M18 6 6 18"/></svg>',
    lock: '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/></svg>',
    unlock: '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 7.5-2"/></svg>',
  };

  const MiB = 1024 ** 2;
  const GiB = 1024 ** 3;

  const state = {
    file: null,
    format: "gz",
    mode: "size",
    unit: 1048576,
    maxTarget: 512 * 1024 * 1024,
    defaultMaxTarget: 512 * 1024 * 1024,
    hardMaxTarget: 8 * 1024 ** 3,
    maxSource: 512 * 1024 * 1024,
    maxUpload: 512 * 1024 * 1024,
    freeDisk: null,
    busy: false,
  };

  // ---------- 格式化 ----------

  const fmtBytes = (n) => {
    if (!Number.isFinite(n) || n < 0) return "—";
    if (n < 1024) return `${Math.round(n)} B`;
    const units = ["KiB", "MiB", "GiB", "TiB"];
    let v = n;
    let i = -1;
    do { v /= 1024; i += 1; } while (v >= 1024 && i < units.length - 1);
    return `${v >= 100 ? v.toFixed(1) : v.toFixed(2)} ${units[i]}`;
  };

  const fmtInt = (n) => Math.round(n).toLocaleString("en-US");

  const fmtRatio = (r) => {
    if (r === null || r === undefined) return "∞";
    if (!Number.isFinite(r)) return "—";
    if (r >= 1000) return fmtInt(r);
    if (r >= 100) return r.toFixed(0);
    if (r >= 10) return r.toFixed(1);
    return r.toFixed(2);
  };

  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

  // ---------- 轻提示 ----------

  function toast(message, type = "") {
    const wrap = $("#toasts");
    const el = document.createElement("div");
    el.className = `toast ${type}`.trim();
    el.textContent = message;
    wrap.appendChild(el);
    setTimeout(() => {
      el.classList.add("out");
      setTimeout(() => el.remove(), 260);
    }, 3600);
  }

  // ---------- 目标体积与预估 ----------

  function targetBytes() {
    if (state.mode === "size") {
      const v = parseFloat($("#target-value").value);
      return Number.isFinite(v) && v > 0 ? Math.round(v * state.unit) : 0;
    }
    const r = parseFloat($("#ratio-value").value);
    return Number.isFinite(r) && r > 0 && state.file ? Math.round(state.file.size * r) : 0;
  }

  function capLabel(bytes) {
    if (bytes % GiB === 0) return `${bytes / GiB} GB`;
    if (bytes % MiB === 0) return `${Math.round(bytes / MiB)} MB`;
    return fmtBytes(bytes);
  }

  function renderSizePresets() {
    const wrap = $("#presets-size");
    if (!wrap) return;
    const items = [
      { bytes: 1 * MiB, label: "1 MB" },
      { bytes: 8 * MiB, label: "8 MB" },
      { bytes: 64 * MiB, label: "64 MB" },
      { bytes: 256 * MiB, label: "256 MB" },
    ];
    for (const gb of [1, 2, 4, 8, 16]) {
      const bytes = gb * GiB;
      if (bytes < state.maxTarget) items.push({ bytes, label: `${gb} GB` });
    }
    items.push({ bytes: state.maxTarget, label: capLabel(state.maxTarget), max: true });
    wrap.innerHTML = items.map((it) => (
      `<button type="button" class="${it.max ? "max" : ""}" data-bytes="${it.bytes}">${it.label}${it.max ? " <em>极限</em>" : ""}</button>`
    )).join("");
  }

  function applySizePreset(bytes) {
    let value;
    let unit;
    if (bytes % GiB === 0) {
      value = bytes / GiB;
      unit = "GB";
    } else {
      value = +(bytes / MiB).toFixed(3);
      unit = "MB";
    }
    $("#target-value").value = value;
    const unitBtn = $(`#unit-seg button[data-unit="${unit}"]`);
    if (unitBtn) unitBtn.click();
    updateEstimate();
  }

  function syncUnlockChips() {
    const input = $("#unlock-custom-gb");
    const val = input ? parseFloat(input.value) : NaN;
    $$("#unlock-options button").forEach((b) => b.classList.toggle("active", Number(b.dataset.gb) === val));
  }

  function updateUnlockHint() {
    const hint = $("#unlock-hint");
    if (!hint) return;
    const freeText = state.freeDisk !== null && state.freeDisk !== undefined ? ` · 磁盘可用 ${fmtBytes(state.freeDisk)}` : "";
    hint.textContent = `当前上限 ${fmtBytes(state.maxTarget)} · 硬上限 ${fmtBytes(state.hardMaxTarget)}${freeText} · 解锁到 X 需要约 2×X 的可用空间`;
    const relock = $("#btn-relock");
    if (relock) relock.disabled = state.maxTarget === state.defaultMaxTarget;
    const input = $("#unlock-custom-gb");
    if (input) input.max = String(state.hardMaxTarget / GiB);
  }

  function renderUnlockOptions() {
    const wrap = $("#unlock-options");
    if (!wrap) return;
    const caps = [1, 2, 4, 8, 16].filter((g) => g * GiB <= state.hardMaxTarget);
    wrap.innerHTML = caps.map((g) => `<button type="button" data-gb="${g}">${g} GiB</button>`).join("");
    syncUnlockChips();
  }

  function updateLimitUI(maxTarget, meta = {}) {
    state.maxTarget = maxTarget;
    if (meta.hardMaxTarget) state.hardMaxTarget = meta.hardMaxTarget;
    if (meta.freeDisk !== undefined && meta.freeDisk !== null) state.freeDisk = meta.freeDisk;

    const ratioEl = $("#max-ratio");
    const sizeEl = $("#max-target-size");
    if (ratioEl) ratioEl.textContent = `${fmtInt(maxTarget)}×`;
    if (sizeEl) sizeEl.textContent = fmtBytes(maxTarget);

    const unlocked = maxTarget > state.defaultMaxTarget;
    const btn = $("#btn-unlock");
    if (btn) {
      btn.classList.toggle("unlocked", unlocked);
      btn.innerHTML = `${unlocked ? ICON.unlock : ICON.lock}<span>${unlocked ? "上限已解锁" : "解锁上限"}</span>`;
      const panel = $("#unlock-panel");
      btn.setAttribute("aria-expanded", String(!!panel && !panel.classList.contains("hidden")));
    }
    const note = $("#limit-note");
    if (note) note.classList.toggle("unlocked", unlocked);

    renderSizePresets();
    renderUnlockOptions();
    updateUnlockHint();
  }

  function toggleUnlockPanel(open) {
    const panel = $("#unlock-panel");
    const btn = $("#btn-unlock");
    if (!panel) return;
    const willOpen = open === undefined ? panel.classList.contains("hidden") : open;
    panel.classList.toggle("hidden", !willOpen);
    if (btn) btn.setAttribute("aria-expanded", String(willOpen));
    if (willOpen) {
      updateUnlockHint();
      syncUnlockChips();
    }
  }

  async function applyUnlock(gb) {
    if (!Number.isFinite(gb) || gb <= 0) {
      toast("请输入有效的上限值", "error");
      return;
    }
    const bytes = Math.round(gb * GiB);
    if (bytes < MiB) {
      toast("上限不能小于 1 MiB", "error");
      return;
    }
    if (bytes > state.hardMaxTarget) {
      toast(`最高只能解锁到 ${fmtBytes(state.hardMaxTarget)}`, "error");
      return;
    }
    const buttons = $$("#unlock-panel button");
    buttons.forEach((b) => { b.disabled = true; });
    try {
      const res = await fetch("/api/config", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ maxTarget: bytes }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok || !data.ok) throw new Error(data.error || `服务返回 ${res.status}`);
      state.maxUpload = data.maxUpload || state.maxUpload;
      updateLimitUI(data.maxTarget, { hardMaxTarget: data.hardMaxTarget, freeDisk: data.freeDisk });
      updateEstimate();
      toggleUnlockPanel(false);
      toast(bytes === state.defaultMaxTarget
        ? `已恢复默认上限 ${fmtBytes(bytes)}`
        : `已解锁上限至 ${fmtBytes(bytes)} · 1 字节文件最高 ${fmtInt(bytes)}×`, "ok");
    } catch (err) {
      toast(`解锁失败：${err.message || err}`, "error");
    } finally {
      $$("#unlock-panel button").forEach((b) => { b.disabled = false; });
      updateUnlockHint();
    }
  }

  function updateEstimate() {
    const box = $("#estimate");
    const txt = $("#estimate-text");
    const btn = $("#btn-compress");
    const target = targetBytes();
    let text = "";
    let warn = false;

    if (state.mode === "ratio" && !state.file) {
      const r = parseFloat($("#ratio-value").value);
      if (!(Number.isFinite(r) && r > 0)) {
        text = "请输入大于 0 的膨胀倍率";
        warn = true;
      } else {
        text = `选择文件后显示预计输出体积（目标倍率 ${fmtRatio(r)}×）`;
      }
    } else if (state.mode === "ratio" && state.file && state.file.size === 0) {
      text = "源文件为空（0 B）：倍率无上限，请切到「按体积」指定输出大小";
      warn = true;
    } else if (!(target > 0)) {
      text = state.mode === "size" ? "请输入大于 0 的目标体积" : "请输入大于 0 的膨胀倍率";
      warn = true;
    } else if (target > state.maxTarget) {
      text = `目标 ${fmtBytes(target)} 超过单次上限 ${fmtBytes(state.maxTarget)}`;
      warn = true;
    } else if (!state.file) {
      text = `预计输出约 ${fmtBytes(target)} · 选择文件后计算膨胀倍率`;
    } else if (state.file.size === 0) {
      text = `预计输出约 ${fmtBytes(target)} · 膨胀 ∞×（源文件 0 B，倍率无上限）`;
    } else {
      const ratio = target / state.file.size;
      text = `预计输出约 ${fmtBytes(target)} · 膨胀约 ${fmtRatio(ratio)}×`;
      if (target < state.file.size) text += "（目标小于源文件，将按实际压缩结果输出）";
      if (target === state.maxTarget) text += " · 已达当前上限";
    }

    txt.textContent = text;
    box.classList.toggle("warn", warn);
    btn.disabled = !(state.file && !state.busy && target > 0 && target <= state.maxTarget);
  }

  function setBusy(flag) {
    state.busy = flag;
    const btn = $("#btn-compress");
    btn.classList.toggle("loading", flag);
    if (!flag) $(".btn-label", btn).textContent = "开始膨胀压缩";
    updateEstimate();
  }

  // ---------- 选择文件 ----------

  function pickFile(file) {
    if (!file) return;
    if (file.size > state.maxSource) {
      toast(`文件太大（${fmtBytes(file.size)}），上限 ${fmtBytes(state.maxSource)}`, "error");
      return;
    }
    state.file = file;
    $("#file-name").textContent = file.name;
    $("#file-size").textContent = fmtBytes(file.size);
    $("#drop-compress").classList.add("hidden");
    $("#file-chip").classList.remove("hidden");
    updateEstimate();
  }

  function clearFile() {
    state.file = null;
    $("#file-chip").classList.add("hidden");
    $("#drop-compress").classList.remove("hidden");
    $("#file-compress").value = "";
    updateEstimate();
  }

  function wireDrop(zone, input, onFile) {
    zone.addEventListener("click", () => input.click());
    zone.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        input.click();
      }
    });
    input.addEventListener("change", () => {
      const f = input.files && input.files[0];
      if (f) onFile(f);
      input.value = "";
    });
    ["dragenter", "dragover"].forEach((ev) => zone.addEventListener(ev, (e) => {
      e.preventDefault();
      e.stopPropagation();
      zone.classList.add("drag");
    }));
    ["dragleave", "drop"].forEach((ev) => zone.addEventListener(ev, (e) => {
      e.preventDefault();
      e.stopPropagation();
      zone.classList.remove("drag");
    }));
    zone.addEventListener("drop", (e) => {
      const files = e.dataTransfer && e.dataTransfer.files;
      if (files && files.length) onFile(files[0]);
    });
  }

  // ---------- 压缩（膨胀） ----------

  const LOADING_LINES = [
    "正在给字节充气…",
    "正在把 1 写成 65535…",
    "正在申请 FEXTRA 扩展区…",
    "正在拼接空成员…",
    "正在核对 CRC32…",
  ];

  async function startCompress() {
    if (state.busy || !state.file) return;
    const target = targetBytes();
    if (!(target > 0) || target > state.maxTarget) {
      updateEstimate();
      return;
    }

    setBusy(true);
    const label = $("#btn-compress .btn-label");
    let idx = 0;
    label.textContent = LOADING_LINES[0];
    const ticker = setInterval(() => {
      idx = (idx + 1) % LOADING_LINES.length;
      label.textContent = LOADING_LINES[idx];
    }, 900);

    try {
      const params = new URLSearchParams({ name: state.file.name, format: state.format });
      if (state.mode === "size") params.set("size", String(target));
      else params.set("ratio", String(parseFloat($("#ratio-value").value)));

      const res = await fetch(`/api/compress?${params.toString()}`, { method: "POST", body: state.file });
      const payload = await res.json().catch(() => ({}));
      if (!res.ok || !payload.ok) throw new Error(payload.error || `服务返回 ${res.status}`);

      renderResult(payload.job);
      const j = payload.job;
      toast(`膨胀完成：${fmtBytes(j.sourceSize)} → ${fmtBytes(j.outputSize)}（${j.infinite ? "∞" : fmtRatio(j.ratio)}×）`, "ok");
      loadHistory();
    } catch (err) {
      toast(`压缩失败：${err.message || err}`, "error");
    } finally {
      clearInterval(ticker);
      setBusy(false);
    }
  }

  function animateCount(el, target) {
    if (!el) return;
    const reduce = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reduce || !Number.isFinite(target)) {
      el.textContent = fmtRatio(target);
      return;
    }
    const duration = 900;
    const t0 = performance.now();
    const ease = (t) => 1 - Math.pow(1 - t, 3);
    const step = (now) => {
      const p = Math.min(1, (now - t0) / duration);
      el.textContent = fmtRatio(target * ease(p));
      if (p < 1) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  function renderResult(job) {
    const card = $("#result-card");
    const maxSize = Math.max(job.sourceSize, job.outputSize, 1);
    const srcW = Math.max(0.8, (job.sourceSize / maxSize) * 100);
    const outW = Math.max(0.8, (job.outputSize / maxSize) * 100);
    const detailFull = job.format === "gz"
      ? `gzip · 1 个数据成员 + ${fmtInt(job.members)} 个空成员`
      : `zip · 前缀膨胀区 ${fmtBytes(job.padBytes)}`;
    const detail = job.format === "gz"
      ? `1 + ${fmtInt(job.members)} 个空成员`
      : `前缀区 ${fmtBytes(job.padBytes)}`;
    const hashShort = `${job.sha256.slice(0, 16)}…`;
    const infinite = !!job.infinite;
    const badge = job.verified
      ? `<div class="verified-badge">${ICON.check}<span>标准解码校验通过<em>SHA-256 一致</em></span></div>`
      : `<div class="verified-badge failed">${ICON.cross}<span>校验未通过<em>请检查输出文件</em></span></div>`;
    const ratioNote = infinite ? ' <span class="r-note">源文件为空，倍率无上限</span>' : "";

    card.innerHTML = `
      <div class="result-top">
        <div class="ratio-block">
          <div class="ratio-label">膨胀倍率</div>
          <div class="ratio-num"><span id="ratio-count">0</span><small>×</small></div>
          <div class="ratio-sub">${fmtBytes(job.sourceSize)} <span class="r-arrow">→</span> ${fmtBytes(job.outputSize)}${ratioNote}</div>
        </div>
        ${badge}
      </div>
      <div class="bars">
        <div class="bar-row">
          <span class="bar-name">源文件</span>
          <div class="bar-track"><div class="bar-fill src" data-w="${srcW}"></div></div>
          <span class="bar-val">${fmtBytes(job.sourceSize)}</span>
        </div>
        <div class="bar-row">
          <span class="bar-name">压缩后</span>
          <div class="bar-track"><div class="bar-fill out" data-w="${outW}"></div></div>
          <span class="bar-val">${fmtBytes(job.outputSize)}</span>
        </div>
      </div>
      <div class="stat-grid">
        <div class="stat"><span>输出文件</span><strong title="${esc(job.outputName)}">${esc(job.outputName)}</strong></div>
        <div class="stat"><span>成员构成</span><strong title="${esc(detailFull)}">${esc(detail)}</strong></div>
        <div class="stat"><span>耗时</span><strong>${job.elapsedMs} ms</strong></div>
        <div class="stat"><span>源文件 SHA-256</span><strong class="mono" title="${esc(job.sha256)}">${esc(hashShort)}</strong></div>
      </div>
      <div class="result-actions">
        <a class="btn primary" href="${job.downloadUrl}">${ICON.download}<span>下载压缩包</span></a>
        <button class="btn ghost-dark" type="button" data-reveal="${job.id}">${ICON.folder}<span>在文件夹中显示</span></button>
      </div>
      <p class="saved-path" title="${esc(job.savedPath)}">已保存至 ${esc(job.savedRel)}</p>`;

    card.classList.remove("hidden");
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        $$(".bar-fill", card).forEach((el) => { el.style.width = `${el.dataset.w}%`; });
      });
    });
    if (infinite) {
      const el = $("#ratio-count");
      if (el) el.textContent = "∞";
    } else {
      animateCount($("#ratio-count"), job.ratio);
    }
    card.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }

  // ---------- 解压验证 ----------

  async function handleDecompressFile(file) {
    if (!file) return;
    if (file.size > state.maxUpload) {
      toast(`文件太大（${fmtBytes(file.size)}），上限 ${fmtBytes(state.maxUpload)}`, "error");
      return;
    }
    const zone = $("#drop-decompress");
    const out = $("#decompress-result");
    zone.classList.add("working");
    try {
      const res = await fetch(`/api/decompress?name=${encodeURIComponent(file.name)}`, { method: "POST", body: file });
      const payload = await res.json().catch(() => ({}));
      if (!res.ok || !payload.ok) throw new Error(payload.error || `服务返回 ${res.status}`);

      const job = payload.job;
      const tag = job.format === "gzip"
        ? '<span class="fmt-tag gz">GZIP</span>'
        : '<span class="fmt-tag zip">ZIP</span>';
      out.innerHTML = `
        <div class="dec-head">${tag}<strong title="${esc(job.outputName)}">${esc(job.outputName)}</strong></div>
        <div class="dec-flow"><span>${fmtBytes(job.archiveSize)}</span><i>→</i><span>${fmtBytes(job.outputSize)}</span></div>
        ${job.preview ? `<pre class="preview">${esc(job.preview)}</pre>` : ""}
        <div class="dec-actions">
          <a class="btn primary sm" href="${job.downloadUrl}">${ICON.download}<span>下载还原文件</span></a>
          <button class="btn ghost sm" type="button" data-reveal="${job.id}">${ICON.folder}<span>在文件夹中显示</span></button>
        </div>`;
      out.classList.remove("hidden");
      toast(`已还原 ${job.outputName}（${fmtBytes(job.outputSize)}）`, "ok");
      loadHistory();
    } catch (err) {
      toast(`解压失败：${err.message || err}`, "error");
    } finally {
      zone.classList.remove("working");
    }
  }

  // ---------- 历史记录 ----------

  async function loadHistory() {
    try {
      const res = await fetch("/api/jobs");
      const data = await res.json();
      renderHistory(data.jobs || []);
    } catch (_) {
      /* 服务离线时保持现状 */
    }
  }

  function renderHistory(jobs) {
    const list = $("#history-list");
    if (!jobs.length) {
      list.innerHTML = '<div class="empty">还没有记录，先压一个文件试试</div>';
      return;
    }
    list.innerHTML = jobs.slice(0, 12).map((job) => {
      const actions = `
        <a class="icon-btn" href="${job.downloadUrl}" title="下载" aria-label="下载 ${esc(job.outputName)}">${ICON.download}</a>
        <button class="icon-btn" type="button" data-reveal="${job.id}" title="在文件夹中显示" aria-label="在文件夹中显示">${ICON.folder}</button>`;
      if (job.kind === "compress") {
        const tag = job.format === "gz"
          ? '<span class="fmt-tag gz">GZ</span>'
          : '<span class="fmt-tag zip">ZIP</span>';
        return `<div class="history-item">${tag}
          <div class="hi-main"><strong title="${esc(job.outputName)}">${esc(job.outputName)}</strong><span>${fmtBytes(job.outputSize)} · ${job.infinite ? "∞" : fmtRatio(job.ratio)}× · ${esc(job.time)}</span></div>
          ${actions}</div>`;
      }
      return `<div class="history-item"><span class="fmt-tag dec">解压</span>
        <div class="hi-main"><strong title="${esc(job.outputName)}">${esc(job.outputName)}</strong><span>还原 ${fmtBytes(job.outputSize)} · ${esc(job.time)}</span></div>
        ${actions}</div>`;
    }).join("");
  }

  // ---------- 事件绑定 ----------

  $$("#format-seg .seg-btn").forEach((btn) => btn.addEventListener("click", () => {
    state.format = btn.dataset.format;
    $$("#format-seg .seg-btn").forEach((b) => {
      const on = b === btn;
      b.classList.toggle("active", on);
      b.setAttribute("aria-checked", String(on));
    });
  }));

  $$("#mode-tabs button").forEach((btn) => btn.addEventListener("click", () => {
    state.mode = btn.dataset.mode;
    $$("#mode-tabs button").forEach((b) => {
      const on = b === btn;
      b.classList.toggle("active", on);
      b.setAttribute("aria-selected", String(on));
    });
    $("#panel-size").classList.toggle("hidden", state.mode !== "size");
    $("#panel-ratio").classList.toggle("hidden", state.mode !== "ratio");
    $("#presets-size").classList.toggle("hidden", state.mode !== "size");
    $("#presets-ratio").classList.toggle("hidden", state.mode !== "ratio");
    updateEstimate();
  }));

  $$("#unit-seg button").forEach((btn) => btn.addEventListener("click", () => {
    state.unit = Number(btn.dataset.mult);
    $$("#unit-seg button").forEach((b) => b.classList.toggle("active", b === btn));
    $("#unit-label").textContent = btn.dataset.unit;
    updateEstimate();
  }));

  $("#presets-size").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-bytes]");
    if (btn) applySizePreset(Number(btn.dataset.bytes));
  });

  $("#btn-unlock").addEventListener("click", () => toggleUnlockPanel());
  $("#btn-unlock-close").addEventListener("click", () => toggleUnlockPanel(false));
  $("#unlock-options").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-gb]");
    if (!btn) return;
    const gb = Number(btn.dataset.gb);
    $("#unlock-custom-gb").value = gb;
    syncUnlockChips();
    applyUnlock(gb);
  });
  $("#unlock-custom-gb").addEventListener("input", syncUnlockChips);
  $("#unlock-custom-gb").addEventListener("keydown", (e) => {
    if (e.key === "Enter") applyUnlock(parseFloat($("#unlock-custom-gb").value));
  });
  $("#btn-apply-unlock").addEventListener("click", () => applyUnlock(parseFloat($("#unlock-custom-gb").value)));
  $("#btn-relock").addEventListener("click", () => applyUnlock(state.defaultMaxTarget / GiB));

  $$("#presets-ratio button").forEach((btn) => btn.addEventListener("click", () => {
    $("#ratio-value").value = btn.dataset.ratio;
    updateEstimate();
  }));

  $("#target-value").addEventListener("input", updateEstimate);
  $("#ratio-value").addEventListener("input", updateEstimate);

  wireDrop($("#drop-compress"), $("#file-compress"), pickFile);
  wireDrop($("#drop-decompress"), $("#file-decompress"), handleDecompressFile);

  $("#btn-change-file").addEventListener("click", () => $("#file-compress").click());
  $("#btn-compress").addEventListener("click", startCompress);

  $("#btn-quit").addEventListener("click", async () => {
    if (!window.confirm("确定退出 BloatCodec 吗？退出后需要重新启动应用。")) return;
    try {
      await fetch("/api/shutdown", { method: "POST" });
    } catch (_) { /* 服务已停止 */ }
    const bye = document.createElement("div");
    bye.className = "bye-screen";
    bye.innerHTML = '<div class="bye-card"><div class="bye-logo">BC</div><h2>BloatCodec 已退出</h2><p>本地服务已停止，现在可以关闭这个页面了。</p></div>';
    document.body.appendChild(bye);
  });

  $("#btn-clear-history").addEventListener("click", async () => {
    try {
      await fetch("/api/clear", { method: "POST" });
    } catch (_) { /* ignore */ }
    loadHistory();
  });

  document.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-reveal]");
    if (!btn) return;
    e.preventDefault();
    try {
      const res = await fetch("/api/reveal", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: btn.dataset.reveal || "" }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok || !data.ok) throw new Error(data.error || "无法打开文件夹");
    } catch (err) {
      toast(err.message || "无法打开文件夹", "error");
    }
  });

  ["dragover", "drop"].forEach((ev) => window.addEventListener(ev, (e) => e.preventDefault()));

  // ---------- 初始化 ----------

  updateLimitUI(state.maxTarget);
  updateEstimate();
  loadHistory();

  fetch("/api/status")
    .then((res) => res.json())
    .then((info) => {
      if (info && info.ok) {
        state.maxUpload = info.maxUpload || state.maxUpload;
        if (info.maxSource) state.maxSource = info.maxSource;
        if (info.defaultMaxTarget) state.defaultMaxTarget = info.defaultMaxTarget;
        const pill = $("#engine-status");
        if (pill) {
          pill.classList.remove("offline");
          pill.innerHTML = `<i></i>${info.engine === "rust" ? "Rust 引擎在线" : "引擎在线"}`;
          if (info.version) pill.title = `BloatCodec ${info.version}${info.algorithm ? " · " + info.algorithm : ""}`;
        }
        updateLimitUI(info.maxTarget || state.maxTarget, {
          hardMaxTarget: info.hardMaxTarget,
          freeDisk: info.freeDisk,
        });
        updateEstimate();
      }
    })
    .catch(() => {
      const pill = $("#engine-status");
      pill.classList.add("offline");
      pill.innerHTML = "<i></i>引擎离线";
    });
})();
