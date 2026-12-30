(() => {
  "use strict";

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  const ICON = {
    download: '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4 19h16"/></svg>',
    folder: '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
    check: '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>',
    cross: '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6l12 12M18 6 6 18"/></svg>',
  };

  const MiB = 1024 ** 2;
  const GiB = 1024 ** 3;

  const state = {
    file: null,
    format: "gz",
    mode: "size",
    unit: 1048576,
    maxSource: null,
    maxUpload: null,
    freeDisk: null,
    reserve: 256 * 1024 * 1024,
    busy: false,
    native: false,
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

  // ---------- 结果数字与动效资源 ----------

  const motionOK = () => {
    if (!window.BloatMotion || !window.customElements) return false;
    const Flow = customElements.get("number-flow");
    return !!(Flow && !(document.createElement("number-flow") instanceof HTMLUnknownElement));
  };

  // 只给真正能收缩的控件挂上反馈层；保留所有按钮的原始子节点和键盘顺序。
  function prepareMotion() {
    if (!motionOK() || !window.BloatMotion.animate) return;
    $$(".btn, .icon-btn").forEach((el) => {
      if (el.querySelector(":scope > .motion-ink") || !el.animate) return;
      const layer = document.createElement("span");
      layer.className = "motion-ink";
      layer.setAttribute("aria-hidden", "true");
      layer.dataset.motionInk = "";
      const spot = document.createElement("i");
      layer.appendChild(spot);
      el.prepend(layer);
    });
  }

  // 回执和压缩按钮的忙碌状态仍用原有 label；补上 aria-busy 与键盘焦点样式。
  const compressButton = $("#btn-compress");
  if (compressButton) {
    new MutationObserver(() => compressButton.setAttribute("aria-busy", String(compressButton.classList.contains("loading"))))
      .observe(compressButton, { attributes: true, attributeFilter: ["class"] });
    compressButton.setAttribute("aria-busy", "false");
  }

  function makeRatioDisplay(el, ratio) {
    if (!el) return;
    const count = el.querySelector("#ratio-count") || el.appendChild(document.createElement("span"));
    if (!motionOK() || !Number.isFinite(ratio)) {
      count.textContent = fmtRatio(ratio);
      return;
    }
    // update() 前先设置位数与区域，不让它闪出默认值或默认英文分组；保留 × 单位。
    el.setAttribute("role", "img");
    el.setAttribute("aria-label", `膨胀倍率 ${fmtRatio(ratio)} 倍`);
    const display = document.createElement("number-flow");
    display.style.fontSize = "inherit";
    display.style.fontWeight = "inherit";
    display.style.letterSpacing = "inherit";
    count.remove();
    let unit = el.querySelector(":scope > small");
    if (!unit) {
      unit = document.createElement("small");
      unit.textContent = "×";
    }
    unit.remove();
    display.setAttribute("aria-hidden", "true");
    display.setAttribute("aria-live", "off");
    display.locales = "en-US";
    display.format = { useGrouping: true, minimumFractionDigits: 0, maximumFractionDigits: ratio >= 100 ? 0 : ratio >= 10 ? 1 : 2 };
    display.transformTiming = { duration: 620, easing: "cubic-bezier(0.22,1,0.36,1)" };
    display.spinTiming = { duration: 560, easing: "cubic-bezier(0.22,1,0.36,1)" };
    display.opacityTiming = { duration: 160, easing: "cubic-bezier(0.40,0,.2,1)" };
    display.respectMotionPreference = true;
    display.trend = 1;
    el.appendChild(display);
    el.appendChild(unit);
    // 终点先可读，再由 NumberFlow 逐位滚入真实比率；重渲染时直接定位。
    display.update(ratio);
    if (!el.dataset.shown) {
      el.dataset.shown = "1";
      if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
      display.update(0);
      requestAnimationFrame(() => {
        if (display.isConnected) display.update(ratio);
      });
    }
    // 保证重渲染只读、布局已落盘。不支持动态位宽的 WebView 用格式化终值兜底。
    if (display.scrollWidth < 1) el.querySelector("span")?.replaceChildren(document.createTextNode(fmtRatio(ratio)));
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
    if (bytes >= GiB) return `${(bytes / GiB).toFixed(2)} GB`;
    if (bytes >= MiB) return `${Math.round(bytes / MiB)} MB`;
    return fmtBytes(bytes);
  }

  // 当前文件 + 磁盘剩余空间允许的最大目标体积（与后端一致：2×源文件 + 目标 + 256 MiB 预留）
  function targetLimit() {
    if (state.freeDisk === null || state.freeDisk === undefined) return Infinity;
    const src = state.file ? state.file.size : 0;
    return Math.max(0, state.freeDisk - state.reserve - src * 2);
  }

  function renderSizePresets() {
    const wrap = $("#presets-size");
    if (!wrap) return;
    const items = [
      { bytes: 1 * MiB, label: "1 MB" },
      { bytes: 8 * MiB, label: "8 MB" },
      { bytes: 64 * MiB, label: "64 MB" },
      { bytes: 256 * MiB, label: "256 MB" },
      { bytes: 512 * MiB, label: "512 MB" },
      { bytes: 1 * GiB, label: "1 GB" },
      { bytes: 2 * GiB, label: "2 GB" },
      { bytes: 4 * GiB, label: "4 GB" },
      { bytes: 8 * GiB, label: "8 GB" },
    ];
    const limit = targetLimit();
    if (Number.isFinite(limit) && limit >= 1 * MiB) {
      items.push({ bytes: Math.floor(limit), label: capLabel(limit), max: true });
    }
    wrap.innerHTML = items.map((it) => (
      `<button type="button" class="${it.max ? "max" : ""}" data-bytes="${it.bytes}">${it.label}${it.max ? " <em>磁盘极限</em>" : ""}</button>`
    )).join("");
  }

  function applySizePreset(bytes) {
    let value;
    let unit;
    if (bytes >= GiB) {
      value = Math.floor((bytes / GiB) * 100) / 100;
      unit = "GB";
    } else {
      value = Math.floor((bytes / MiB) * 1000) / 1000;
      unit = "MB";
    }
    $("#target-value").value = value;
    const unitBtn = $(`#unit-seg button[data-unit="${unit}"]`);
    if (unitBtn) unitBtn.click();
    updateEstimate();
  }

  function updateLimitUI(info = {}) {
    if (info.freeDisk !== undefined && info.freeDisk !== null) state.freeDisk = info.freeDisk;
    if (info.maxSource) state.maxSource = info.maxSource;
    if (info.maxUpload) state.maxUpload = info.maxUpload;
    if (info.reserve) state.reserve = info.reserve;
    const freeEl = $("#free-disk");
    if (freeEl) {
      freeEl.textContent = state.freeDisk !== null && state.freeDisk !== undefined ? fmtBytes(state.freeDisk) : "—";
    }
    renderSizePresets();
  }

  function updateEstimate() {
    const box = $("#estimate");
    const txt = $("#estimate-text");
    const btn = $("#btn-compress");
    const target = targetBytes();
    const limit = targetLimit();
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
    } else if (state.file && limit <= 0) {
      text = `磁盘可用空间不足（当前 ${state.freeDisk !== null ? fmtBytes(state.freeDisk) : "—"}），压缩需预留 2×源文件 + ${fmtBytes(state.reserve)}`;
      warn = true;
    } else if (target > limit) {
      text = `目标 ${fmtBytes(target)} 超过磁盘可用空间允许的上限 ${fmtBytes(limit)}（磁盘可用 ${fmtBytes(state.freeDisk)}，需预留 2×源文件 + ${fmtBytes(state.reserve)}）`;
      warn = true;
    } else if (!state.file) {
      text = `预计输出约 ${fmtBytes(target)} · 选择文件后计算膨胀倍率`;
    } else if (state.file.size === 0) {
      text = `预计输出约 ${fmtBytes(target)} · 膨胀 ∞×（源文件 0 B，倍率无上限）`;
    } else {
      const ratio = target / state.file.size;
      text = `预计输出约 ${fmtBytes(target)} · 膨胀约 ${fmtRatio(ratio)}×`;
      if (target < state.file.size) text += "（目标小于源文件，将按实际压缩结果输出）";
      if (Number.isFinite(limit) && limit - target < 64 * MiB) text += " · 已达磁盘可用极限";
    }

    txt.textContent = text;
    box.classList.toggle("warn", warn);
    btn.disabled = !(state.file && !state.busy && target > 0 && target <= limit);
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
    if (state.maxSource !== null && state.maxSource !== undefined && file.size > state.maxSource) {
      toast(`文件太大（${fmtBytes(file.size)}），当前磁盘空间最多支持约 ${fmtBytes(state.maxSource)}`, "error");
      return;
    }
    state.file = file;
    $("#file-name").textContent = file.name;
    $("#file-size").textContent = fmtBytes(file.size);
    $("#drop-compress").classList.add("hidden");
    $("#file-chip").classList.remove("hidden");
    renderSizePresets();
    updateEstimate();
  }

  function clearFile() {
    state.file = null;
    $("#file-chip").classList.add("hidden");
    $("#drop-compress").classList.remove("hidden");
    $("#file-compress").value = "";
    renderSizePresets();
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
    "正在压缩…",
    "正在写入数据成员…",
    "正在追加空成员…",
    "正在核对 CRC32…",
  ];

  async function startCompress() {
    if (state.busy || !state.file) return;
    const target = targetBytes();
    if (!(target > 0) || target > targetLimit()) {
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
    if (el) makeRatioDisplay(el, target);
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
    const verify = job.verified
      ? `<div class="verify ok">${ICON.check}<span>标准解码校验通过</span></div>`
      : `<div class="verify bad">${ICON.cross}<span>校验未通过</span></div>`;
    const ratioNote = infinite ? ' <span class="r-note">源文件为空，倍率无上限</span>' : "";

    card.innerHTML = `
      <div class="result-head">
        <div class="result-main">
          <div class="ratio-label">膨胀倍率</div>
          <div class="ratio-num${infinite ? ' is-infinite' : ''}" id="result-ratio" role="img" aria-label="膨胀倍率 ${infinite ? "∞" : fmtRatio(job.ratio)} 倍"><span id="ratio-count">${infinite ? "∞" : esc(fmtRatio(job.ratio))}</span><small>×</small></div>
          <div class="ratio-sub">${fmtBytes(job.sourceSize)} <span class="r-arrow">→</span> ${fmtBytes(job.outputSize)}${ratioNote}</div>
        </div>
        ${verify}
      </div>
      <div class="bars">
        <div class="bar-row">
          <span class="bar-name">源文件</span>
          <div class="bar-track"><div class="bar-fill src" data-w="${srcW}"></div></div>
          <span class="bar-val">${fmtBytes(job.sourceSize)}</span>
        </div>
        <div class="bar-row">
          <span class="bar-name">输出</span>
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
        <a class="btn primary sm" href="${job.downloadUrl}" download="${esc(job.outputName)}">${ICON.download}<span>下载压缩包</span></a>
        <button class="btn ghost sm" type="button" data-reveal="${job.id}">${ICON.folder}<span>在文件夹中显示</span></button>
      </div>
      <p class="saved-path" title="${esc(job.savedPath)}">已保存至 ${esc(job.savedRel)}</p>`;
    prepareMotion();
    card.classList.remove("hidden");
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        $$(".bar-fill", card).forEach((el) => { el.style.width = `${el.dataset.w}%`; });
      });
    });
    if (!infinite) animateCount($("#result-ratio"), job.ratio);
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
          <a class="btn primary sm" href="${job.downloadUrl}" download="${esc(job.outputName)}">${ICON.download}<span>下载还原文件</span></a>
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
    const total = jobs.length;
    const count = $("#history-count");
    if (count) count.textContent = `${total} 条`;
    if (!jobs.length) {
      list.innerHTML = '<div class="empty history-first">还没有记录，先压一个文件试试</div>';
      return;
    }
    const fragment = document.createDocumentFragment();
    const proxy = document.createElement("div");
    proxy.innerHTML = jobs.slice(0, 12).map((job) => {
      const actions = `
        <a class="icon-btn" href="${job.downloadUrl}" download="${esc(job.outputName)}" title="下载" aria-label="下载 ${esc(job.outputName)}">${ICON.download}</a>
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
    while (proxy.firstElementChild) fragment.appendChild(proxy.firstElementChild);
    list.replaceChildren(fragment);
    prepareMotion();
    const fresh = list.firstElementChild;
    const M = window.BloatMotion;
    if (fresh && M && M.animate && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      // 只给刚生成的那一行反馈位置，不做整列重排或依次飘入造成扫视延迟。
      try { M.animate(fresh, { y: [-5, 0], opacity: [0.55, 1] }, { duration: 0.20, ease: M.curves.glide }); } catch (_) { /* 静态列表仍可用 */ }
    }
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
    bye.innerHTML = '<div class="bye-card"><div class="bye-logo">BC</div><h2>BloatCodec 已退出</h2><p>本地服务已停止。若窗口未自动关闭，可直接关闭此窗口。</p></div>';
    document.body.appendChild(bye);
    setTimeout(() => { try { window.close(); } catch (_) {} }, 120);
  });

  $("#btn-clear-history").addEventListener("click", async () => {
    try {
      await fetch("/api/clear", { method: "POST" });
    } catch (_) { /* ignore */ }
    loadHistory();
  });

  // 原生窗口模式下，下载按钮由后端直接复制到系统“下载”文件夹（不依赖浏览器下载行为）
  document.addEventListener("click", async (e) => {
    const link = e.target.closest("a[href^='/api/download/']");
    if (!link || !state.native) return;
    e.preventDefault();
    const id = decodeURIComponent((link.getAttribute("href") || "").split("/").pop() || "");
    if (!id) return;
    try {
      const res = await fetch("/api/save", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok || !data.ok) throw new Error(data.error || "保存失败");
      toast(`已保存到下载文件夹：${data.name}`, "ok");
    } catch (err) {
      toast(err.message || "保存失败", "error");
    }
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

  prepareMotion();
  document.documentElement.dataset.motion = motionOK() && window.BloatMotion.animate ? "on" : "fallback";
  updateLimitUI();
  updateEstimate();
  loadHistory();

  fetch("/api/status")
    .then((res) => res.json())
    .then((info) => {
      if (info && info.ok) {
        state.native = !!info.nativeWindow;
        const isRust = info.engine === "rust";
        const engName = isRust ? "Rust 原生引擎" : "Python 引擎";
        const verEl = $("#app-version");
        if (verEl && info.version) verEl.textContent = `v${info.version}`;
        const engEl = $("#engine-label");
        if (engEl) engEl.textContent = engName;
        const footEl = $("#foot-engine");
        if (footEl) footEl.textContent = engName;
        const pill = $("#engine-status");
        if (pill) {
          pill.classList.remove("offline");
          pill.innerHTML = `<i></i>${isRust ? "Rust 引擎在线" : "Python 引擎在线"}`;
          if (info.version) pill.title = `BloatCodec ${info.version}${info.algorithm ? " · " + info.algorithm : ""}`;
        }
        updateLimitUI(info);
        updateEstimate();
      }
    })
    .catch(() => {
      const pill = $("#engine-status");
      pill.classList.add("offline");
      pill.innerHTML = "<i></i>引擎离线";
    });
})();
