/* Native-styled CelMusperOS 5.1.0 (GDAC) extension:
 * - Replaces only the CelMusper Transport play card with an independent toggle (leaving CelCast, Roon Bridge, HQPlayer NAA 100% stock)
 * - Appends Scream, OAAT (Tune Bridge), and Squeezelite cards in the exact native R30 5.1.0 service-card style
 * - Adds CelCast Streaming Volume Mode card on /musicapp-setting
 * - Adds Wired Ethernet MTU (eth0) card on /system-setting -> Network
 */
(function () {
  "use strict";

  const ACTION_URL = "/api/action?action=/celmusper/sbin/home/multiapp_ctl.sh";
  const MTU_ACTION_URL = "/api/action?action=/celmusper/sbin/home/wired_mtu_ctl.sh";
  const EXTRA_ACTION_URL = "/api/action?action=/celmusper/sbin/home/endpoint_extra_ctl.sh";
  const VOL_ACTION_URL = "/api/action?action=/celmusper/sbin/musicapps/celcast_volume_mode_set.sh";

  const CMT_WRAP_ID = "cm-cmt-card-wrap";
  const EXTRA_WRAP_ID = "cm-extra-cards-wrap";
  const MTU_PANEL_ID = "cm-mtu-panel";
  const VOL_PANEL_ID = "cm-celcast-vol-panel";
  const RB_PANEL_ID = "cm-roonbridge-panel";
  const POLL_MS = 5000;
  const MTU_PRESETS = [1500, 1492, 1400];

  const ICONS = {
    cmt: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/></svg>',
    scream: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>',
    oaat: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12h3l2-7 4 14 3-10 2 3h6"/></svg>',
    squeezelite: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>'
  };

  const EXTRA_SERVICES = [
    { key: "scream", name: "Scream", alt: true, inlineConfig: "scream" },
    { key: "oaat", name: "OAAT (Tune Bridge)", alt: false, inlineConfig: "oaat" },
    { key: "squeezelite", name: "Squeezelite", alt: true, inlineConfig: "squeezelite" }
  ];

  let state = null;
  let busy = false;
  let pollTimer = null;

  let openDrawer = null; // null | "scream" | "oaat" | "squeezelite"
  let extraCfg = null;
  let extraBusy = false;
  let extraMsg = "";
  let extraErr = false;

  function escAttr(s) {
    return String(s == null ? "" : s)
      .replace(/&/g, "&amp;")
      .replace(/"/g, "&quot;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  async function postJson(url, payload) {
    const resp = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    if (!resp.ok) throw new Error("HTTP " + resp.status);
    return resp.json();
  }

  async function loadExtraConfig() {
    extraBusy = true;
    extraErr = false;
    extraMsg = "Loading settings...";
    renderExtraCards();
    try {
      const data = await postJson(EXTRA_ACTION_URL, { op: "get_config" });
      if (data && data.success) {
        extraCfg = data;
        extraMsg = "";
      } else {
        extraErr = true;
        extraMsg = (data && data.message) || "Failed to load settings";
      }
    } catch (err) {
      extraErr = true;
      extraMsg = "Error: " + (err && err.message ? err.message : String(err));
    } finally {
      extraBusy = false;
      renderExtraCards();
    }
  }

  function buildDrawerHtml(kind) {
    if (!extraCfg) {
      return `<div class="cm-drawer"><div class="cm-drawer-msg">${escAttr(extraMsg || "Loading...")}</div></div>`;
    }
    if (kind === "scream") {
      const sc = extraCfg.scream || {};
      const devs = Array.isArray(extraCfg.alsa_devices) ? extraCfg.alsa_devices : [];
      const hasCur = devs.some((d) => d.id === sc.device);
      const devOpts = (hasCur ? devs : [{ id: sc.device || "plughw:0,0", label: sc.device || "plughw:0,0" }, ...devs])
        .map((d) => `<option value="${escAttr(d.id)}" ${d.id === sc.device ? "selected" : ""}>${escAttr(d.label)}</option>`)
        .join("");
      return `
        <div class="cm-drawer" data-drawer="scream">
          <div class="cm-drawer-grid">
            <label class="cm-field">
              <span>ALSA Output Device</span>
              <select class="cm-select" id="cm-sc-device" ${extraBusy ? "disabled" : ""}>${devOpts}</select>
            </label>
            <label class="cm-field">
              <span>Mode</span>
              <select class="cm-select" id="cm-sc-mode" ${extraBusy ? "disabled" : ""}>
                <option value="multicast" ${sc.mode !== "unicast" ? "selected" : ""}>Multicast (Default)</option>
                <option value="unicast" ${sc.mode === "unicast" ? "selected" : ""}>Unicast</option>
              </select>
            </label>
            <label class="cm-field">
              <span>Multicast Group</span>
              <input type="text" class="cm-input-wide" id="cm-sc-group" value="${escAttr(sc.group || "239.255.77.77")}" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field">
              <span>UDP Port (1024-65535)</span>
              <input type="number" class="cm-input-wide" id="cm-sc-port" min="1024" max="65535" value="${escAttr(sc.port || "4010")}" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field">
              <span>Target Latency (ms, 10-500)</span>
              <input type="number" class="cm-input-wide" id="cm-sc-latency" min="10" max="500" value="${escAttr(sc.latency || "50")}" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field">
              <span>Network Interface</span>
              <input type="text" class="cm-input-wide" id="cm-sc-iface" value="${escAttr(sc.iface || "eth0")}" placeholder="eth0" ${extraBusy ? "disabled" : ""}>
            </label>
          </div>
          <div class="cm-drawer-footer">
            <button type="button" class="cm-btn-primary" id="cm-sc-save" ${extraBusy ? "disabled" : ""}>Save &amp; Apply</button>
            <span class="cm-drawer-msg ${extraErr ? "error" : ""}">${escAttr(extraMsg)}</span>
          </div>
        </div>
      `;
    }
    if (kind === "oaat") {
      const oa = extraCfg.oaat || {};
      const devs = Array.isArray(extraCfg.oaat_devices) ? extraCfg.oaat_devices : [{ id: "", label: "Auto (Default Output)" }];
      const curDev = oa.audio_device || "";
      const hasCur = devs.some((d) => d.id === curDev);
      const devOpts = (hasCur ? devs : [...devs, { id: curDev, label: curDev }])
        .map((d) => `<option value="${escAttr(d.id)}" ${d.id === curDev ? "selected" : ""}>${escAttr(d.label)}</option>`)
        .join("");
      return `
        <div class="cm-drawer" data-drawer="oaat">
          <div class="cm-drawer-grid">
            <label class="cm-field">
              <span>Endpoint Name</span>
              <input type="text" class="cm-input-wide" id="cm-oa-name" value="${escAttr(oa.name || "")}" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field">
              <span>ALSA Audio Device</span>
              <select class="cm-select" id="cm-oa-device" ${extraBusy ? "disabled" : ""}>${devOpts}</select>
            </label>
            <label class="cm-field">
              <span>TCP Port (1024-65535)</span>
              <input type="number" class="cm-input-wide" id="cm-oa-port" min="1024" max="65535" value="${escAttr(oa.port || "9740")}" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field cm-field-check">
              <input type="checkbox" id="cm-oa-dsd" ${oa.dsd === "1" ? "checked" : ""} ${extraBusy ? "disabled" : ""}>
              <span>Enable Native DSD (--dsd)</span>
            </label>
          </div>
          <div class="cm-drawer-footer">
            <button type="button" class="cm-btn-primary" id="cm-oa-save" ${extraBusy ? "disabled" : ""}>Save &amp; Apply</button>
            <span class="cm-drawer-msg ${extraErr ? "error" : ""}">${escAttr(extraMsg)}</span>
          </div>
        </div>
      `;
    }
    if (kind === "squeezelite") {
      const sq = extraCfg.squeezelite || {};
      const devs = Array.isArray(extraCfg.hw_devices) ? extraCfg.hw_devices : [];
      const hasCur = devs.some((d) => d.id === sq.device);
      const devOpts = (hasCur ? devs : [{ id: sq.device || "hw:0,0", label: sq.device || "hw:0,0" }, ...devs])
        .map((d) => `<option value="${escAttr(d.id)}" ${d.id === sq.device ? "selected" : ""}>${escAttr(d.label)}</option>`)
        .join("");
      return `
        <div class="cm-drawer" data-drawer="squeezelite">
          <div class="cm-drawer-grid">
            <label class="cm-field">
              <span>Player Name</span>
              <input type="text" class="cm-input-wide" id="cm-sq-name" value="${escAttr(sq.name || "")}" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field">
              <span>ALSA Output Device</span>
              <select class="cm-select" id="cm-sq-device" ${extraBusy ? "disabled" : ""}>${devOpts}</select>
            </label>
            <label class="cm-field">
              <span>LMS Server IP (blank = auto-discover)</span>
              <input type="text" class="cm-input-wide" id="cm-sq-server" value="${escAttr(sq.server || "")}" placeholder="Auto-discover" ${extraBusy ? "disabled" : ""}>
            </label>
            <label class="cm-field">
              <span>DSD Output Mode</span>
              <select class="cm-select" id="cm-sq-dsd" ${extraBusy ? "disabled" : ""}>
                <option value="dop" ${sq.dsd === "dop" ? "selected" : ""}>DoP (Recommended)</option>
                <option value="u32be" ${sq.dsd === "u32be" ? "selected" : ""}>Native DSD (u32be)</option>
                <option value="u32le" ${sq.dsd === "u32le" ? "selected" : ""}>Native DSD (u32le)</option>
                <option value="off" ${sq.dsd === "off" ? "selected" : ""}>PCM Only (DSD Off)</option>
              </select>
            </label>
          </div>
          <div class="cm-drawer-footer">
            <button type="button" class="cm-btn-primary" id="cm-sq-save" ${extraBusy ? "disabled" : ""}>Save &amp; Apply</button>
            <span class="cm-drawer-msg ${extraErr ? "error" : ""}">${escAttr(extraMsg)}</span>
          </div>
        </div>
      `;
    }
    return "";
  }

  function renderCmtCard() {
    const wrap = document.getElementById(CMT_WRAP_ID);
    if (!wrap) return;
    const info = state && state.cmt ? state.cmt : { active: false };
    const active = !!info.active;
    const linkHtml = active
      ? `<button type="button" class="cm-r30-chevron" id="cm-cmt-open" title="Open CelMusper Transport page" aria-label="Open CelMusper Transport page">&#8250;</button>`
      : "";
    wrap.innerHTML = `
      <div class="cm-r30-card alt ${active ? "has-config" : ""}" data-card-svc="cmt">
        <div class="cm-r30-left" ${active ? 'data-cmt-open="1"' : ""}>
          <div class="cm-r30-icon">${ICONS.cmt}</div>
          <div class="cm-r30-text">
            <div class="cm-r30-name">CelMusper Transport</div>
            <div class="cm-r30-sub" data-sub-svc="cmt">${active ? "Running" : "Disabled"}</div>
          </div>
        </div>
        <div class="cm-r30-right">
          ${linkHtml}
          <button type="button" class="cm-r30-switch ${active ? "on" : ""}" data-svc="cmt" data-next="${active ? "0" : "1"}" aria-label="Toggle CelMusper Transport" ${busy ? "disabled" : ""}></button>
        </div>
      </div>
    `;
    const btn = wrap.querySelector(".cm-r30-switch");
    if (btn) {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        runOp({ op: "set", service: "cmt", enabled: btn.getAttribute("data-next") }, false);
      });
    }
    wrap.querySelectorAll('#cm-cmt-open, [data-cmt-open="1"]').forEach((el) => {
      el.addEventListener("click", () => {
        window.location.assign("/cmt");
      });
    });
  }

  function renderExtraCards() {
    const wrap = document.getElementById(EXTRA_WRAP_ID);
    if (!wrap) return;
    wrap.innerHTML = EXTRA_SERVICES.map((svc) => {
      const info = state && state[svc.key] ? state[svc.key] : { active: false };
      const active = !!info.active;
      const isOpen = openDrawer === svc.inlineConfig;
      const drawerHtml = isOpen ? buildDrawerHtml(svc.inlineConfig) : "";
      return `
        <div class="cm-r30-card-group">
          <div class="cm-r30-card ${svc.alt ? "alt" : ""} has-config" data-card-svc="${svc.key}">
            <div class="cm-r30-left" data-drawer-toggle="${svc.inlineConfig}">
              <div class="cm-r30-icon">${ICONS[svc.key]}</div>
              <div class="cm-r30-text">
                <div class="cm-r30-name">${svc.name}</div>
                <div class="cm-r30-sub" data-sub-svc="${svc.key}">${active ? "Running" : "Disabled"}</div>
              </div>
            </div>
            <div class="cm-r30-right">
              <button type="button" class="cm-r30-chevron ${isOpen ? "open" : ""}" data-drawer-toggle="${svc.inlineConfig}" title="Configure ${svc.name}" aria-label="Configure ${svc.name}">&#8250;</button>
              <button type="button" class="cm-r30-switch ${active ? "on" : ""}" data-svc="${svc.key}" data-next="${active ? "0" : "1"}" aria-label="Toggle ${svc.name}" ${busy ? "disabled" : ""}></button>
            </div>
          </div>
          ${drawerHtml}
        </div>
      `;
    }).join("");

    wrap.querySelectorAll(".cm-r30-switch").forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        runOp({ op: "set", service: btn.getAttribute("data-svc"), enabled: btn.getAttribute("data-next") }, false);
      });
    });

    wrap.querySelectorAll("[data-drawer-toggle]").forEach((el) => {
      el.addEventListener("click", () => {
        const kind = el.getAttribute("data-drawer-toggle");
        if (openDrawer === kind) {
          openDrawer = null;
          extraMsg = "";
          renderExtraCards();
        } else {
          openDrawer = kind;
          extraMsg = "";
          extraErr = false;
          if (!extraCfg) loadExtraConfig();
          else renderExtraCards();
        }
      });
    });

    const bindSave = (btnId, getPayload) => {
      const btn = wrap.querySelector(btnId);
      if (!btn) return;
      btn.addEventListener("click", async () => {
        extraBusy = true;
        extraErr = false;
        extraMsg = "Saving...";
        renderExtraCards();
        try {
          const data = await postJson(EXTRA_ACTION_URL, getPayload());
          if (data) extraCfg = data;
          extraErr = !(data && data.success);
          extraMsg = (data && data.message) || "Saved";
        } catch (err) {
          extraErr = true;
          extraMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          extraBusy = false;
          renderExtraCards();
        }
      });
    };

    bindSave("#cm-sc-save", () => ({
      op: "save_scream",
      device: (wrap.querySelector("#cm-sc-device") || {}).value || "plughw:0,0",
      mode: (wrap.querySelector("#cm-sc-mode") || {}).value || "multicast",
      group: (wrap.querySelector("#cm-sc-group") || {}).value || "239.255.77.77",
      port: (wrap.querySelector("#cm-sc-port") || {}).value || "4010",
      latency: (wrap.querySelector("#cm-sc-latency") || {}).value || "50",
      iface: (wrap.querySelector("#cm-sc-iface") || {}).value || "eth0"
    }));

    bindSave("#cm-oa-save", () => {
      const dsdEl = wrap.querySelector("#cm-oa-dsd");
      return {
        op: "save_oaat",
        name: (wrap.querySelector("#cm-oa-name") || {}).value || "",
        audio_device: (wrap.querySelector("#cm-oa-device") || {}).value || "",
        port: (wrap.querySelector("#cm-oa-port") || {}).value || "9740",
        dsd: dsdEl && dsdEl.checked ? "1" : "0"
      };
    });

    bindSave("#cm-sq-save", () => ({
      op: "save_squeezelite",
      name: (wrap.querySelector("#cm-sq-name") || {}).value || "",
      device: (wrap.querySelector("#cm-sq-device") || {}).value || "hw:0,0",
      server: (wrap.querySelector("#cm-sq-server") || {}).value || "",
      dsd: (wrap.querySelector("#cm-sq-dsd") || {}).value || "dop"
    }));
  }

  function enhanceStockCards() {
    const cardGrids = Array.from(document.querySelectorAll(".tab-content .card-grid"));
    if (!cardGrids.length) return;
    const bridgeGrid = cardGrids[0];
    const stockCards = Array.from(bridgeGrid.children).filter(
      (ch) => ch.id !== CMT_WRAP_ID && ch.id !== EXTRA_WRAP_ID && !ch.classList.contains("cm-stock-hidden")
    );

    const addSettingsLink = (card, targetUrl, label) => {
      if (card.getAttribute("data-cm-linked") === "1") return;
      card.setAttribute("data-cm-linked", "1");
      const swBox = card.querySelector(".service-switch");
      if (swBox && !swBox.querySelector(".cm-stock-chevron")) {
        const chev = document.createElement("button");
        chev.type = "button";
        chev.className = "cm-r30-chevron cm-stock-chevron";
        chev.innerHTML = "&#8250;";
        chev.title = "Open " + label + " settings";
        chev.setAttribute("aria-label", "Open " + label + " settings");
        swBox.style.display = "flex";
        swBox.style.alignItems = "center";
        swBox.style.gap = "8px";
        swBox.insertBefore(chev, swBox.firstChild);
      }
      // Capture clicks on the card's parent BEFORE the event ever reaches Vue's
      // .service-card @click toggle handler (even when clicking directly on .service-card padding).
      card.style.cursor = "pointer";
      const captureHost = card.parentElement || card;
      captureHost.addEventListener(
        "click",
        (ev) => {
          if (!card.contains(ev.target)) return;
          if (ev.target.closest(".service-switch") && !ev.target.closest(".cm-stock-chevron")) return;
          ev.preventDefault();
          ev.stopPropagation();
          ev.stopImmediatePropagation();
          window.location.assign(targetUrl);
        },
        true
      );
    };

    stockCards.forEach((card) => {
      const txt = card.textContent || "";
      if (/CelCast/i.test(txt)) {
        addSettingsLink(card, "/musicapp-setting?tab=celcast", "CelCast");
      } else if (/Roon Bridge/i.test(txt)) {
        addSettingsLink(card, "/musicapp-setting?tab=roon_bridge", "Roon Bridge");
        const ver = state && state.roon_bridge && state.roon_bridge.version ? state.roon_bridge.version : "";
        if (ver) {
          let badge = card.querySelector(".cm-rb-ver-badge");
          if (!badge) {
            const titleEl = Array.from(card.querySelectorAll("h3, h4, .service-name, .card-title, div, span")).find(
              (el) => el.children.length === 0 && /^Roon Bridge$/i.test((el.textContent || "").trim())
            );
            if (titleEl) {
              badge = document.createElement("span");
              badge.className = "cm-badge cm-rb-ver-badge";
              badge.style.marginLeft = "8px";
              titleEl.parentElement.style.display = "flex";
              titleEl.parentElement.style.alignItems = "center";
              titleEl.parentElement.style.flexWrap = "wrap";
              titleEl.parentElement.style.gap = "6px";
              titleEl.insertAdjacentElement("afterend", badge);
            }
          }
          if (badge && badge.textContent !== ver) {
            badge.textContent = ver;
          }
        }
      }
    });
  }

  function syncStatesInPlace() {
    if (!state) return;
    ["cmt", "scream", "oaat", "squeezelite"].forEach((key) => {
      const active = !!(state[key] && state[key].active);
      const sub = document.querySelector(`[data-sub-svc="${key}"]`);
      if (sub) sub.textContent = active ? "Running" : "Disabled";
      const btn = document.querySelector(`.cm-r30-switch[data-svc="${key}"]`);
      if (btn) {
        btn.classList.toggle("on", active);
        btn.setAttribute("data-next", active ? "0" : "1");
        btn.disabled = busy;
      }
    });
    enhanceStockCards();
  }

  async function runOp(payload, silent) {
    if (busy) return;
    busy = true;
    syncStatesInPlace();
    try {
      const data = await postJson(ACTION_URL, payload);
      if (data && data.services) state = data.services;
    } catch (_) {
      // ignore transient poll errors
    } finally {
      busy = false;
      if (silent && openDrawer) {
        renderCmtCard();
        syncStatesInPlace();
      } else {
        renderCmtCard();
        renderExtraCards();
        enhanceStockCards();
      }
    }
  }

  function startPolling() {
    if (pollTimer) return;
    pollTimer = setInterval(() => {
      if (document.getElementById(EXTRA_WRAP_ID) && !busy && !document.hidden) {
        runOp({ op: "status" }, true);
      }
    }, POLL_MS);
  }

  function stopPolling() {
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  // ---- CelCast Streaming Volume Mode card (/musicapp-setting -> CelCast tab) ----
  let volMode = "fixed";
  let volBusy = false;
  let volMsg = "";
  let volErr = false;

  function renderVolPanel() {
    const panel = document.getElementById(VOL_PANEL_ID);
    if (!panel) return;
    panel.innerHTML = `
      <div class="cm-setting-header">
        <div class="cm-setting-title">Streaming Volume Mode <span class="cm-badge">${volMode === "fixed" ? "Fixed (Bit-Perfect + DSD)" : "Software"}</span></div>
      </div>
      <div class="cm-setting-sub">
        <strong>Fixed</strong> bypasses digital volume attenuation for bit-perfect PCM and enables native DSD over UPnP/RAAT. <strong>Software</strong> enables app volume control (PCM only).
      </div>
      <div class="cm-mtu-row">
        <select class="cm-select" id="cm-vol-select" ${volBusy ? "disabled" : ""}>
          <option value="fixed" ${volMode === "fixed" ? "selected" : ""}>Fixed Output — Bit-Perfect &amp; Native DSD (Recommended)</option>
          <option value="software" ${volMode === "software" ? "selected" : ""}>Software Volume — App Volume Control (PCM Only)</option>
        </select>
        <button type="button" class="cm-btn-primary" id="cm-vol-apply" ${volBusy ? "disabled" : ""}>Apply</button>
      </div>
      <div class="cm-status-msg ${volErr ? "error" : ""}">${escAttr(volMsg)}</div>
    `;
    const sel = panel.querySelector("#cm-vol-select");
    if (sel) sel.addEventListener("change", () => { volMode = sel.value; });
    const applyBtn = panel.querySelector("#cm-vol-apply");
    if (applyBtn) {
      applyBtn.addEventListener("click", async () => {
        volBusy = true;
        volErr = false;
        volMsg = `Setting volume mode to ${volMode}...`;
        renderVolPanel();
        try {
          const data = await postJson(VOL_ACTION_URL, { mode: volMode });
          volErr = !(data && data.success);
          volMsg = (data && data.message) || "Updated";
        } catch (err) {
          volErr = true;
          volMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          volBusy = false;
          renderVolPanel();
        }
      });
    }
  }

  async function initVolPanel() {
    renderVolPanel();
    try {
      const data = await postJson(EXTRA_ACTION_URL, { op: "get_config" });
      if (data && data.celcast_volume_mode) volMode = data.celcast_volume_mode;
      renderVolPanel();
    } catch (_) {
      volErr = true;
      volMsg = "Failed to load volume mode";
      renderVolPanel();
    }
  }

  // ---- Roon Bridge Runtime & Wire Mode card (/musicapp-setting -> Roon Bridge tab) ----
  let rbState = null;
  let rbMode = "memfix";
  let rbBlockTelemetry = false;
  let rbBusy = false;
  let rbMsg = "";
  let rbErr = false;

  function rbLiveBadgeHtml() {
    if (!rbState) return "";
    if (!rbState.running) return `<span class="cm-badge">Stopped</span>`;
    let modeTxt = "Live: Stock";
    if (rbState.memfix_loaded && rbState.raw_pcm_active) {
      modeTxt = "Live: MemFix + Raw PCM";
    } else if (rbState.memfix_loaded) {
      modeTxt = "Live: MemFix (FLAC)";
    }
    const telBadge = rbState.telemetry_blocked_live
      ? ` <span class="cm-badge">Privacy: ON</span>`
      : "";
    return `<span class="cm-badge">${modeTxt}</span>${telBadge}`;
  }

  function renderRbPanel() {
    const panel = document.getElementById(RB_PANEL_ID);
    if (!panel) return;
    const savedMode = rbState && rbState.mode ? rbState.mode : rbMode;
    const savedTel = rbState ? rbState.block_telemetry === "1" : rbBlockTelemetry;
    const savedLabel =
      savedMode === "memfix_raw_pcm"
        ? "MemFix + Raw PCM"
        : savedMode === "stock"
          ? "Stock (No Preload)"
          : "MemFix (FLAC)";
    const applyLabel = rbState && rbState.running ? "Apply &amp; Restart" : "Save";
    panel.innerHTML = `
      <div class="cm-setting-header">
        <div class="cm-setting-title">Roon Bridge Runtime, Wire Mode &amp; Privacy ${rbLiveBadgeHtml()} <span class="cm-badge">Saved: ${savedLabel}${savedTel ? " + Privacy" : ""}</span></div>
      </div>
      <div class="cm-setting-sub">
        <strong>Memory Fix</strong> preloads <code>libraat_memfix.so</code> to prevent RAATServer's Lua buffer leak on 256&nbsp;MB boards.
        <strong>Raw PCM</strong> additionally disables FLAC wire codec advertisement so Roon Server streams uncompressed PCM directly.
        <strong>Stock</strong> omits the preload library completely.
      </div>
      <div class="cm-mtu-row">
        <select class="cm-select" id="cm-rb-select" ${rbBusy ? "disabled" : ""}>
          <option value="memfix" ${rbMode === "memfix" ? "selected" : ""}>Memory Fix + Standard RAAT (FLAC Allowed) — Default</option>
          <option value="memfix_raw_pcm" ${rbMode === "memfix_raw_pcm" ? "selected" : ""}>Memory Fix + Raw PCM (Disable Wire FLAC)</option>
          <option value="stock" ${rbMode === "stock" ? "selected" : ""}>Stock Library (No Preload)</option>
        </select>
        <button type="button" class="cm-btn-primary" id="cm-rb-apply" ${rbBusy ? "disabled" : ""}>${applyLabel}</button>
      </div>
      <label class="cm-rb-privacy-check">
        <input type="checkbox" id="cm-rb-block-tel" ${rbBlockTelemetry ? "checked" : ""} ${rbBusy ? "disabled" : ""}>
        <span>
          <strong>Block Roon Telemetry &amp; Remote Push</strong> (<code>-nopush=1</code>, disable DeviceMap) —
          stops outbound RoonPush remote support backchannel and hardware/ALSA inventory uploads on this DAC bridge. Survives Roon Bridge auto-updates; playback and Roon discovery stay unaffected. Trade-off: disables Roon Support remote log pulls.
        </span>
      </label>
      <div class="cm-status-msg ${rbErr ? "error" : ""}">${escAttr(rbMsg)}</div>
    `;
    const sel = panel.querySelector("#cm-rb-select");
    if (sel) sel.addEventListener("change", () => { rbMode = sel.value; });
    const telChk = panel.querySelector("#cm-rb-block-tel");
    if (telChk) telChk.addEventListener("change", () => { rbBlockTelemetry = !!telChk.checked; });
    const applyBtn = panel.querySelector("#cm-rb-apply");
    if (applyBtn) {
      applyBtn.addEventListener("click", async () => {
        rbBusy = true;
        rbErr = false;
        rbMsg = rbState && rbState.running ? "Saving and restarting Roon Bridge..." : "Saving settings...";
        renderRbPanel();
        try {
          const data = await postJson(EXTRA_ACTION_URL, {
            op: "save_roon_bridge",
            mode: rbMode,
            block_telemetry: rbBlockTelemetry ? "1" : "0"
          });
          if (data && data.roon_bridge) {
            rbState = data.roon_bridge;
            if (data.roon_bridge.mode) rbMode = data.roon_bridge.mode;
            rbBlockTelemetry = data.roon_bridge.block_telemetry === "1";
          }
          rbErr = !(data && data.success);
          rbMsg = (data && data.message) || "Updated";
        } catch (err) {
          rbErr = true;
          rbMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          rbBusy = false;
          renderRbPanel();
        }
      });
    }
  }

  async function initRbPanel() {
    renderRbPanel();
    try {
      const data = await postJson(EXTRA_ACTION_URL, { op: "get_config" });
      if (data && data.roon_bridge) {
        rbState = data.roon_bridge;
        if (data.roon_bridge.mode) rbMode = data.roon_bridge.mode;
        rbBlockTelemetry = data.roon_bridge.block_telemetry === "1";
      }
      renderRbPanel();
    } catch (_) {
      rbErr = true;
      rbMsg = "Failed to load Roon Bridge settings";
      renderRbPanel();
    }
  }

  // ---- Wired Ethernet MTU card (/system-setting -> Network tab) ----
  let mtuState = null;
  let mtuBusy = false;
  let mtuMsg = "";
  let mtuErr = false;
  let mtuSelected = "1500";
  let mtuCustomVal = "";

  function renderMtuPanel() {
    const panel = document.getElementById(MTU_PANEL_ID);
    if (!panel) return;
    const minMtu = mtuState ? mtuState.min_mtu : 1280;
    const maxMtu = mtuState ? mtuState.max_mtu : 1500;
    const iface = mtuState ? mtuState.iface : "eth0";
    const liveBadge = mtuState ? `<span class="cm-badge">Live: ${mtuState.live_mtu}</span>` : "";
    const savedNum = mtuState ? Number(mtuState.configured_mtu) : 1500;
    const savedBadge = mtuState
      ? `<span class="cm-badge">${savedNum > maxMtu ? `Saved: ${savedNum} (clamped to ${maxMtu} on boot)` : `Saved: ${savedNum}`}</span>`
      : "";
    const isCustom = mtuSelected === "custom";

    panel.innerHTML = `
      <div class="cm-setting-header">
        <div class="cm-setting-title">Wired Ethernet MTU (${iface}) ${liveBadge} ${savedBadge}</div>
      </div>
      <div class="cm-setting-sub">
        Capped at ${maxMtu} (valid range: ${minMtu}–${maxMtu}): Allwinner <code>sunxi_gmac</code> RX DMA silently drops 2 bytes on incoming frames &gt; 2042 B when jumbo frames are enabled.
      </div>
      <div class="cm-mtu-row">
        <select class="cm-select" id="cm-mtu-select" ${mtuBusy ? "disabled" : ""}>
          <option value="1500" ${mtuSelected === "1500" ? "selected" : ""}>1500 — Standard Ethernet (Recommended, Max Safe)</option>
          <option value="1492" ${mtuSelected === "1492" ? "selected" : ""}>1492 — PPPoE</option>
          <option value="1400" ${mtuSelected === "1400" ? "selected" : ""}>1400 — VPN / Tunneled LAN</option>
          <option value="custom" ${isCustom ? "selected" : ""}>Custom...</option>
        </select>
        ${isCustom ? `<input type="number" class="cm-input" id="cm-mtu-custom" min="${minMtu}" max="${maxMtu}" value="${escAttr(mtuCustomVal)}" placeholder="${minMtu}-${maxMtu}" ${mtuBusy ? "disabled" : ""}>` : ""}
        <button type="button" class="cm-btn-primary" id="cm-mtu-apply" ${mtuBusy ? "disabled" : ""}>Apply MTU</button>
      </div>
      <div class="cm-status-msg ${mtuErr ? "error" : ""}">${escAttr(mtuMsg)}</div>
    `;

    const sel = panel.querySelector("#cm-mtu-select");
    if (sel) {
      sel.addEventListener("change", () => {
        mtuSelected = sel.value;
        if (mtuSelected === "custom" && !mtuCustomVal && mtuState) {
          mtuCustomVal = String(mtuState.configured_mtu);
        }
        renderMtuPanel();
      });
    }
    const inp = panel.querySelector("#cm-mtu-custom");
    if (inp) inp.addEventListener("input", () => { mtuCustomVal = inp.value; });
    const applyBtn = panel.querySelector("#cm-mtu-apply");
    if (applyBtn) {
      applyBtn.addEventListener("click", async () => {
        const rawVal = mtuSelected === "custom" ? mtuCustomVal : mtuSelected;
        const num = parseInt(rawVal, 10);
        if (!Number.isFinite(num) || num < minMtu || num > maxMtu) {
          mtuErr = true;
          mtuMsg = `Please enter a valid number between ${minMtu} and ${maxMtu}.`;
          renderMtuPanel();
          return;
        }
        mtuBusy = true;
        mtuErr = false;
        mtuMsg = `Applying MTU ${num}...`;
        renderMtuPanel();
        try {
          const data = await postJson(MTU_ACTION_URL, { op: "set", mtu: String(num) });
          mtuState = data;
          mtuErr = !data.success;
          mtuMsg = data.message || "Updated";
        } catch (err) {
          mtuErr = true;
          mtuMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          mtuBusy = false;
          renderMtuPanel();
        }
      });
    }
  }

  async function initMtuPanel() {
    renderMtuPanel();
    try {
      const data = await postJson(MTU_ACTION_URL, { op: "status" });
      mtuState = data;
      const cur = Number(data.configured_mtu);
      const maxMtu = Number(data.max_mtu) || 1500;
      if (cur > maxMtu) {
        mtuSelected = String(maxMtu);
        mtuCustomVal = "";
      } else if (MTU_PRESETS.includes(cur)) {
        mtuSelected = String(cur);
      } else {
        mtuSelected = "custom";
        mtuCustomVal = String(cur);
      }
      renderMtuPanel();
    } catch (_) {
      mtuErr = true;
      mtuMsg = "Failed to load MTU status";
      renderMtuPanel();
    }
  }

  function tryMount() {
    const path = window.location.pathname;
    const isHomePage = path === "/" || path === "/index.html";
    const isCmtPage = path === "/cmt" || path === "/cmt/";
    const isMusicAppSetting = path.startsWith("/musicapp-setting");
    const isSystemSetting = path.startsWith("/system-setting");

    // 0. /cmt page -> add a "Return" button (keeps CMT running, returns to home)
    const existingRet = document.getElementById("cm-cmt-return-btn");
    if (!isCmtPage) {
      if (existingRet) existingRet.remove();
    } else {
      const cmtMain = document.querySelector("main.cmt");
      if (cmtMain && !existingRet) {
        const retBtn = document.createElement("button");
        retBtn.type = "button";
        retBtn.id = "cm-cmt-return-btn";
        retBtn.className = "cm-cmt-return-btn";
        retBtn.textContent = "Return (Keep Running)";
        retBtn.addEventListener("click", () => {
          window.location.assign("/");
        });
        cmtMain.appendChild(retBtn);
      }
    }

    const tabBtns = Array.from(document.querySelectorAll(".tabs-wrapper .tab-button"));
    const cardGrids = Array.from(document.querySelectorAll(".tab-content .card-grid"));

    // 1. Home page -> Bridge tab (index 0):
    // Keep CelCast, Roon Bridge, HQPlayer NAA 100% stock!
    // Replace ONLY the stock CelMusper Transport card with our independent toggle,
    // and append Scream, OAAT, Squeezelite below HQPlayer NAA.
    const existingCmt = document.getElementById(CMT_WRAP_ID);
    const existingExtra = document.getElementById(EXTRA_WRAP_ID);
    if (!isHomePage) {
      if (existingCmt) existingCmt.remove();
      if (existingExtra) existingExtra.remove();
      stopPolling();
    } else if (cardGrids.length > 0) {
      const bridgeGrid = cardGrids[0];
      // Find stock CelMusper Transport card (first stock card matching Transport / CMT)
      const stockChildren = Array.from(bridgeGrid.children).filter(
        (ch) => ch.id !== CMT_WRAP_ID && ch.id !== EXTRA_WRAP_ID
      );
      const stockCmt = stockChildren.find((ch) =>
        /CelMusper Transport|CMT|独占接收|exclusive reception/i.test(ch.textContent || "")
      );
      if (stockCmt) {
        stockCmt.classList.add("cm-stock-hidden");
        if (!existingCmt || existingCmt.parentElement !== bridgeGrid) {
          if (existingCmt) existingCmt.remove();
          const cmtWrap = document.createElement("div");
          cmtWrap.id = CMT_WRAP_ID;
          bridgeGrid.insertBefore(cmtWrap, stockCmt);
          renderCmtCard();
        }
      }
      if (!existingExtra || existingExtra.parentElement !== bridgeGrid) {
        if (existingExtra) existingExtra.remove();
        const extraWrap = document.createElement("div");
        extraWrap.id = EXTRA_WRAP_ID;
        bridgeGrid.appendChild(extraWrap);
        renderExtraCards();
        enhanceStockCards();
        runOp({ op: "status" }, true);
        startPolling();
      } else {
        enhanceStockCards();
      }
    }

    // 2. Music App Settings -> auto-select tab from ?tab= + mount CelCast Volume & Roon Bridge cards
    const existingVol = document.getElementById(VOL_PANEL_ID);
    const existingRb = document.getElementById(RB_PANEL_ID);
    if (!isMusicAppSetting) {
      if (existingVol) existingVol.remove();
      if (existingRb) existingRb.remove();
    } else if (cardGrids.length > 0) {
      const params = new URLSearchParams(window.location.search);
      const wantTab = params.get("tab");
      if (wantTab && !document.body.getAttribute("data-cm-tab-applied-" + wantTab)) {
        const targetBtn = tabBtns.find((b) => {
          const t = (b.textContent || "").trim();
          if (wantTab === "roon_bridge") return /roon\s*bridge/i.test(t);
          if (wantTab === "celcast") return /celcast/i.test(t);
          return false;
        });
        if (targetBtn) {
          document.body.setAttribute("data-cm-tab-applied-" + wantTab, "1");
          targetBtn.click();
        }
      }
      let ccIdx = tabBtns.findIndex((b) => /celcast/i.test((b.textContent || "").trim()));
      if (ccIdx < 0) ccIdx = 0;
      const ccGrid = cardGrids[ccIdx];
      if (ccGrid && (!existingVol || existingVol.parentElement !== ccGrid)) {
        if (existingVol) existingVol.remove();
        const volPanel = document.createElement("div");
        volPanel.id = VOL_PANEL_ID;
        volPanel.className = "cm-r30-setting-card";
        ccGrid.insertBefore(volPanel, ccGrid.firstChild);
        initVolPanel();
      }
      const rbIdx = tabBtns.findIndex((b) => /roon\s*bridge/i.test((b.textContent || "").trim()));
      const rbGrid =
        rbIdx >= 0 && cardGrids[rbIdx]
          ? cardGrids[rbIdx]
          : rbIdx >= 0 && tabBtns[rbIdx].classList.contains("active") && cardGrids.length === 1
            ? cardGrids[0]
            : null;
      if (rbGrid && (!existingRb || existingRb.parentElement !== rbGrid)) {
        if (existingRb) existingRb.remove();
        const rbPanel = document.createElement("div");
        rbPanel.id = RB_PANEL_ID;
        rbPanel.className = "cm-r30-setting-card";
        rbGrid.insertBefore(rbPanel, rbGrid.firstChild);
        initRbPanel();
      }
    }

    // 3. System Settings -> Network tab
    const existingMtu = document.getElementById(MTU_PANEL_ID);
    if (!isSystemSetting) {
      if (existingMtu) existingMtu.remove();
    } else if (cardGrids.length > 0) {
      const netIdx = tabBtns.findIndex((b) =>
        /network|网络|網路|réseau|netzwerk/i.test((b.textContent || "").trim())
      );
      const netGrid = netIdx >= 0 && cardGrids[netIdx] ? cardGrids[netIdx] : null;
      if (netGrid && (!existingMtu || existingMtu.parentElement !== netGrid)) {
        if (existingMtu) existingMtu.remove();
        const mtuPanel = document.createElement("div");
        mtuPanel.id = MTU_PANEL_ID;
        mtuPanel.className = "cm-r30-setting-card";
        if (netGrid.children.length > 0) {
          netGrid.insertBefore(mtuPanel, netGrid.children[1] || null);
        } else {
          netGrid.appendChild(mtuPanel);
        }
        initMtuPanel();
      }
    }
  }

  const origPush = history.pushState;
  history.pushState = function () {
    const r = origPush.apply(this, arguments);
    setTimeout(tryMount, 50);
    return r;
  };
  const origReplace = history.replaceState;
  history.replaceState = function () {
    const r = origReplace.apply(this, arguments);
    setTimeout(tryMount, 50);
    return r;
  };

  const observer = new MutationObserver(() => tryMount());
  function init() {
    if (document.body) {
      observer.observe(document.body, { childList: true, subtree: true });
      tryMount();
    }
  }
  if (document.readyState === "loading") {
    window.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
  window.addEventListener("popstate", tryMount);
})();
