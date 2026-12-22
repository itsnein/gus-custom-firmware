/* Custom Independent Music Services UI overlay for CelMusperOS 6.0.0-custom */
(function () {
  "use strict";

  const ACTION_URL = "/api/action?action=/celmusper/sbin/home/multiapp_ctl.sh";
  const MTU_ACTION_URL = "/api/action?action=/celmusper/sbin/home/wired_mtu_ctl.sh";
  const EXTRA_ACTION_URL = "/api/action?action=/celmusper/sbin/home/endpoint_extra_ctl.sh";
  const PANEL_ID = "cm-multiapp-panel";
  const MTU_PANEL_ID = "cm-mtu-panel";
  const ROON_DRIVERS_PANEL_ID = "cm-roon-drivers-panel";
  const POLL_MS = 5000;
  const MTU_PRESETS = [1500, 4096, 9000];

  const SERVICES = [
    {
      key: "celmusper",
      name: "CelMusper",
      desc: "CelAudio Music Player (local library & streaming player)",
      settingsPath: "/celmusperos/apps/celmusper"
    },
    {
      key: "celcast",
      name: "CelCast",
      desc: "AirPlay / QPlay / Qobuz Connect / UPnP renderer",
      settingsPath: "/celmusperos/apps/celcast"
    },
    {
      key: "roon_server",
      name: "Roon Server",
      desc: "Roon Core (independent — does not lock DAC unless local ALSA zone is enabled in Roon)",
      settingsPath: "/celmusperos/apps/roon"
    },
    {
      key: "roon_bridge",
      name: "Roon Bridge",
      desc: "Standalone Roon RAAT network endpoint (separate from Roon Server)"
    },
    {
      key: "hqplayer_naa",
      name: "HQPlayer NAA",
      desc: "HQPlayer Network Audio Adapter endpoint (can run simultaneously with Roon Server)"
    },
    {
      key: "cmt",
      name: "CelMusper Transport",
      desc: "CelMusper stream receiver (CMSP)"
    },
    {
      key: "upnp_server",
      name: "UPnP Server",
      desc: "MiniDLNA local media server (serves files over UPnP/DLNA; separate from CelCast)"
    },
    {
      key: "scream",
      name: "Scream",
      desc: "Virtual Network Sound Card ALSA receiver (Windows / Linux PCM over UDP)",
      inlineConfig: "scream"
    },
    {
      key: "oaat",
      name: "OAAT (Tune Bridge)",
      desc: "Open Audio Architecture Transport endpoint (PCM / DSD over LAN)",
      inlineConfig: "oaat"
    }
  ];

  let state = null;
  let busy = false;
  let statusMsg = "";
  let statusErr = false;
  let pollTimer = null;

  let openDrawer = null; // null | "scream" | "oaat"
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

  async function callExtraApi(payload) {
    const resp = await fetch(EXTRA_ACTION_URL, {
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
    renderPanel();
    try {
      const data = await callExtraApi({ op: "get_config" });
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
      renderPanel();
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
              <input type="text" class="cm-input-wide" id="cm-sc-iface" value="${escAttr(sc.iface || "eno1")}" placeholder="eno1" ${extraBusy ? "disabled" : ""}>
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
      const devs = Array.isArray(extraCfg.oaat_devices) ? extraCfg.oaat_devices : [{ id: "", label: "Auto (Default ALSA Output)" }];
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
              <input type="text" class="cm-input-wide" id="cm-oa-name" value="${escAttr(oa.name || "Gustard S26")}" ${extraBusy ? "disabled" : ""}>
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
    return "";
  }

  async function callApi(payload) {
    const resp = await fetch(ACTION_URL, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    if (!resp.ok) {
      throw new Error("HTTP " + resp.status);
    }
    return resp.json();
  }

  function renderPanel() {
    const panel = document.getElementById(PANEL_ID);
    if (!panel) return;

    const listHtml = SERVICES.map((svc) => {
      const info = state && state[svc.key] ? state[svc.key] : { active: false, enabled: false };
      const active = !!info.active;
      const modeTag =
        svc.key === "roon_server" && info.position
          ? ` <span class="cm-badge">${info.position === "1" ? "RAM" : "Disk"}</span>`
          : "";
      const hasSettings = !!(svc.settingsPath || svc.inlineConfig);
      const isDrawerOpen = svc.inlineConfig && openDrawer === svc.inlineConfig;
      const chevronHtml = svc.settingsPath
        ? `<button type="button" class="cm-chevron" data-settings="${svc.settingsPath}" title="Open ${svc.name} settings" aria-label="Open ${svc.name} settings">&#8250;</button>`
        : svc.inlineConfig
        ? `<button type="button" class="cm-chevron ${isDrawerOpen ? "open" : ""}" data-drawer-toggle="${svc.inlineConfig}" title="Configure ${svc.name}" aria-label="Configure ${svc.name}">&#8250;</button>`
        : "";
      const infoAttr = svc.settingsPath
        ? `data-settings="${svc.settingsPath}"`
        : svc.inlineConfig
        ? `data-drawer-toggle="${svc.inlineConfig}"`
        : "";
      const drawerHtml = isDrawerOpen ? buildDrawerHtml(svc.inlineConfig) : "";
      return `
        <div class="cm-card-wrap">
          <div class="cm-card ${active ? "is-active" : ""} ${hasSettings ? "has-settings" : ""}" data-card-svc="${svc.key}">
            <div class="cm-card-info" ${infoAttr}>
              <div class="cm-card-name">
                ${svc.name}
                <span class="cm-badge ${active ? "running" : ""}" data-badge-svc="${svc.key}">${active ? "Running" : "Stopped"}</span>${modeTag}
              </div>
              <div class="cm-card-desc">${svc.desc}</div>
            </div>
            <div class="cm-card-right">
              ${chevronHtml}
              <button
                type="button"
                class="cm-toggle ${active ? "checked" : ""}"
                data-svc="${svc.key}"
                data-next="${active ? "0" : "1"}"
                aria-label="Toggle ${svc.name}"
                ${busy ? "disabled" : ""}
              ></button>
            </div>
          </div>
          ${drawerHtml}
        </div>
      `;
    }).join("");

    panel.innerHTML = `
      <div class="cm-header">
        <div class="cm-title">Music Services</div>
        <div class="cm-actions">
          <button type="button" class="cm-btn" data-op="refresh" ${busy ? "disabled" : ""}>Refresh</button>
          <button type="button" class="cm-btn" data-op="all_off" ${busy ? "disabled" : ""}>Stop All</button>
        </div>
      </div>
      <div class="cm-subtitle">
        Each service toggles independently and persists across reboots (all off, all on, or Roon Server + HQPlayer NAA simultaneously).
      </div>
      <div class="cm-list">${listHtml}</div>
      <div class="cm-status-msg ${statusErr ? "error" : ""}">${statusMsg}</div>
    `;

    panel.querySelectorAll(".cm-toggle").forEach((btn) => {
      btn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        const service = btn.getAttribute("data-svc");
        const enabled = btn.getAttribute("data-next");
        await runOp({ op: "set", service, enabled }, (enabled === "1" ? "Starting " : "Stopping ") + service + "...", false);
      });
    });

    panel.querySelectorAll("[data-settings]").forEach((el) => {
      el.addEventListener("click", () => {
        const target = el.getAttribute("data-settings");
        if (target) {
          window.location.assign(target);
        }
      });
    });

    panel.querySelectorAll("[data-drawer-toggle]").forEach((el) => {
      el.addEventListener("click", () => {
        const kind = el.getAttribute("data-drawer-toggle");
        if (openDrawer === kind) {
          openDrawer = null;
          extraMsg = "";
          renderPanel();
        } else {
          openDrawer = kind;
          extraMsg = "";
          extraErr = false;
          if (!extraCfg) {
            loadExtraConfig();
          } else {
            renderPanel();
          }
        }
      });
    });

    const scSave = panel.querySelector("#cm-sc-save");
    if (scSave) {
      scSave.addEventListener("click", async () => {
        const payload = {
          op: "save_scream",
          device: (panel.querySelector("#cm-sc-device") || {}).value || "plughw:0,0",
          mode: (panel.querySelector("#cm-sc-mode") || {}).value || "multicast",
          group: (panel.querySelector("#cm-sc-group") || {}).value || "239.255.77.77",
          port: (panel.querySelector("#cm-sc-port") || {}).value || "4010",
          latency: (panel.querySelector("#cm-sc-latency") || {}).value || "50",
          iface: (panel.querySelector("#cm-sc-iface") || {}).value || ""
        };
        extraBusy = true;
        extraErr = false;
        extraMsg = "Saving...";
        renderPanel();
        try {
          const data = await callExtraApi(payload);
          if (data) extraCfg = data;
          extraErr = !(data && data.success);
          extraMsg = (data && data.message) || "Saved";
        } catch (err) {
          extraErr = true;
          extraMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          extraBusy = false;
          renderPanel();
        }
      });
    }

    const oaSave = panel.querySelector("#cm-oa-save");
    if (oaSave) {
      oaSave.addEventListener("click", async () => {
        const dsdEl = panel.querySelector("#cm-oa-dsd");
        const payload = {
          op: "save_oaat",
          name: (panel.querySelector("#cm-oa-name") || {}).value || "Gustard S26",
          audio_device: (panel.querySelector("#cm-oa-device") || {}).value || "",
          port: (panel.querySelector("#cm-oa-port") || {}).value || "9740",
          dsd: dsdEl && dsdEl.checked ? "1" : "0"
        };
        extraBusy = true;
        extraErr = false;
        extraMsg = "Saving...";
        renderPanel();
        try {
          const data = await callExtraApi(payload);
          if (data) extraCfg = data;
          extraErr = !(data && data.success);
          extraMsg = (data && data.message) || "Saved";
        } catch (err) {
          extraErr = true;
          extraMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          extraBusy = false;
          renderPanel();
        }
      });
    }

    const refreshBtn = panel.querySelector('[data-op="refresh"]');
    if (refreshBtn) {
      refreshBtn.addEventListener("click", () => runOp({ op: "status" }, "Refreshing status...", false));
    }

    const allOffBtn = panel.querySelector('[data-op="all_off"]');
    if (allOffBtn) {
      allOffBtn.addEventListener("click", () => runOp({ op: "all_off" }, "Stopping all services...", false));
    }
  }

  function syncBadgesInPlace() {
    const panel = document.getElementById(PANEL_ID);
    if (!panel || !state) return;
    SERVICES.forEach((svc) => {
      const info = state[svc.key] || { active: false };
      const active = !!info.active;
      const card = panel.querySelector(`[data-card-svc="${svc.key}"]`);
      if (card) card.classList.toggle("is-active", active);
      const badge = panel.querySelector(`[data-badge-svc="${svc.key}"]`);
      if (badge) {
        badge.classList.toggle("running", active);
        badge.textContent = active ? "Running" : "Stopped";
      }
      const btn = panel.querySelector(`.cm-toggle[data-svc="${svc.key}"]`);
      if (btn) {
        btn.classList.toggle("checked", active);
        btn.setAttribute("data-next", active ? "0" : "1");
      }
    });
  }

  async function runOp(payload, progressText, silent) {
    if (busy) return;
    busy = true;
    if (!silent) {
      statusErr = false;
      statusMsg = progressText || "Working...";
      renderPanel();
    }
    try {
      const data = await callApi(payload);
      if (data && data.services) {
        state = data.services;
      }
      if (!silent) {
        statusErr = !(data && data.success);
        statusMsg = data && data.message ? data.message : "Done";
      }
    } catch (err) {
      if (!silent) {
        statusErr = true;
        statusMsg = "Error: " + (err && err.message ? err.message : String(err));
      }
    } finally {
      busy = false;
      if (silent && openDrawer) {
        syncBadgesInPlace();
      } else {
        renderPanel();
      }
    }
  }

  function startPolling() {
    if (pollTimer) return;
    pollTimer = setInterval(() => {
      if (document.getElementById(PANEL_ID) && !busy && !document.hidden) {
        runOp({ op: "status" }, "", true);
      }
    }, POLL_MS);
  }

  function stopPolling() {
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function hideStockOwnerList(ownerList) {
    // Hide the stock .owner-list and its immediately preceding header div ("Active Music App"),
    // while leaving the Network section below it untouched.
    ownerList.classList.add("cm-stock-hidden");
    const prev = ownerList.previousElementSibling;
    if (prev && prev.id !== PANEL_ID) {
      prev.classList.add("cm-stock-hidden");
      return prev;
    }
    return ownerList;
  }

  function tryMount() {
    const path = window.location.pathname;
    const isCelmusperosPage = path === "/celmusperos" || path === "/celmusperos/";
    const isSettingsPage = path.startsWith("/player/celmusperos-settings") || path.startsWith("/system-setting");
    const isRoonAppPage = path === "/celmusperos/apps/roon" || path === "/celmusperos/apps/roon/";
    const isMusicAppTabsPage = path.startsWith("/musicapp-setting");

    const existing = document.getElementById(PANEL_ID);
    if (!isCelmusperosPage) {
      if (existing) existing.remove();
      stopPolling();
    } else {
      const ownerList = document.querySelector(".owner-list");
      if (ownerList && ownerList.parentElement) {
        const anchor = hideStockOwnerList(ownerList);
        if (!existing) {
          const panel = document.createElement("section");
          panel.id = PANEL_ID;
          ownerList.parentElement.insertBefore(panel, anchor);
          renderPanel();
          runOp({ op: "status" }, "", true);
          startPolling();
        }
      }
    }

    const existingMtu = document.getElementById(MTU_PANEL_ID);
    if (!isSettingsPage) {
      if (existingMtu) existingMtu.remove();
    } else {
      const tabBtns = Array.from(document.querySelectorAll(".tabs-wrapper .tab-button"));
      const cardGrids = Array.from(document.querySelectorAll(".tab-content .card-grid"));
      const netIdx = tabBtns.findIndex((b) =>
        /network|网络|網路|réseau|netzwerk/i.test((b.textContent || "").trim())
      );
      const netGrid = netIdx >= 0 && cardGrids[netIdx] ? cardGrids[netIdx] : null;
      if (netGrid && (!existingMtu || existingMtu.parentElement !== netGrid)) {
        if (existingMtu) existingMtu.remove();
        const mtuPanel = document.createElement("section");
        mtuPanel.id = MTU_PANEL_ID;
        // Place right after Network Interface Speed (first card in Network tab)
        if (netGrid.children.length > 0) {
          netGrid.insertBefore(mtuPanel, netGrid.children[1] || null);
        } else {
          netGrid.appendChild(mtuPanel);
        }
        initMtuPanel();
      }
    }

    const existingRoonDrv = document.getElementById(ROON_DRIVERS_PANEL_ID);
    if (!isRoonAppPage && !isMusicAppTabsPage) {
      if (existingRoonDrv) existingRoonDrv.remove();
    } else {
      let roonGrid = null;
      if (isRoonAppPage) {
        roonGrid = document.querySelector(".app-settings-page .tab-content .card-grid");
      } else if (isMusicAppTabsPage) {
        const tabBtns = Array.from(document.querySelectorAll(".tabs-wrapper .tab-button"));
        const cardGrids = Array.from(document.querySelectorAll(".tab-content .card-grid"));
        const roonIdx = tabBtns.findIndex((b) =>
          /^roon\s*server$/i.test((b.textContent || "").trim())
        );
        roonGrid = roonIdx >= 0 && cardGrids[roonIdx] ? cardGrids[roonIdx] : null;
      }
      if (roonGrid && (!existingRoonDrv || existingRoonDrv.parentElement !== roonGrid)) {
        if (existingRoonDrv) existingRoonDrv.remove();
        const drvPanel = document.createElement("section");
        drvPanel.id = ROON_DRIVERS_PANEL_ID;
        if (roonGrid.children.length > 0) {
          roonGrid.insertBefore(drvPanel, roonGrid.children[1] || null);
        } else {
          roonGrid.appendChild(drvPanel);
        }
        initRoonDriversPanel();
      }
    }
  }

  let mtuState = null;
  let mtuBusy = false;
  let mtuMsg = "";
  let mtuErr = false;
  let mtuSelected = "1500";
  let mtuCustomVal = "";

  async function callMtuApi(payload) {
    const resp = await fetch(MTU_ACTION_URL, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    if (!resp.ok) throw new Error("HTTP " + resp.status);
    return resp.json();
  }

  function renderMtuPanel() {
    const panel = document.getElementById(MTU_PANEL_ID);
    if (!panel) return;
    const minMtu = mtuState ? mtuState.min_mtu : 1280;
    const maxMtu = mtuState ? mtuState.max_mtu : 9000;
    const iface = mtuState ? mtuState.iface : "eno1";
    const liveBadge = mtuState ? `<span class="cm-badge">Live: ${mtuState.live_mtu}</span>` : "";
    const savedBadge = mtuState ? `<span class="cm-badge">Saved: ${mtuState.configured_mtu}</span>` : "";
    const isCustom = mtuSelected === "custom";

    panel.innerHTML = `
      <div class="cm-header">
        <div class="cm-title">Wired Ethernet MTU (${iface}) ${liveBadge} ${savedBadge}</div>
      </div>
      <div class="cm-subtitle">
        Use 1500 for standard ISP routers/mixed LANs, or 4096/9000 if your switch and peers support Jumbo Frames. Valid range: ${minMtu}–${maxMtu}.
      </div>
      <div class="cm-mtu-row">
        <select class="cm-select" id="cm-mtu-select" ${mtuBusy ? "disabled" : ""}>
          <option value="1500" ${mtuSelected === "1500" ? "selected" : ""}>1500 — Standard Ethernet (Recommended)</option>
          <option value="4096" ${mtuSelected === "4096" ? "selected" : ""}>4096 — CelMusperOS 6.0 Default (Jumbo 4K)</option>
          <option value="9000" ${mtuSelected === "9000" ? "selected" : ""}>9000 — Jumbo Frames (9K)</option>
          <option value="custom" ${isCustom ? "selected" : ""}>Custom...</option>
        </select>
        ${isCustom ? `<input type="number" class="cm-input" id="cm-mtu-custom" min="${minMtu}" max="${maxMtu}" value="${mtuCustomVal}" placeholder="${minMtu}-${maxMtu}" ${mtuBusy ? "disabled" : ""}>` : ""}
        <button type="button" class="cm-btn-primary" id="cm-mtu-apply" ${mtuBusy ? "disabled" : ""}>Apply MTU</button>
      </div>
      <div class="cm-status-msg ${mtuErr ? "error" : ""}">${mtuMsg}</div>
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
    if (inp) {
      inp.addEventListener("input", () => {
        mtuCustomVal = inp.value;
      });
    }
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
          const data = await callMtuApi({ op: "set", mtu: String(num) });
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
      const data = await callMtuApi({ op: "status" });
      mtuState = data;
      const cur = Number(data.configured_mtu);
      if (MTU_PRESETS.includes(cur)) {
        mtuSelected = String(cur);
      } else {
        mtuSelected = "custom";
        mtuCustomVal = String(cur);
      }
      renderMtuPanel();
    } catch (err) {
      mtuErr = true;
      mtuMsg = "Failed to load MTU status";
      renderMtuPanel();
    }
  }

  let roonDrvState = null;
  let roonDrvDraft = { oaat: true, cmsp: true, raatFlac: true };
  let roonDrvBusy = false;
  let roonDrvMsg = "";
  let roonDrvErr = false;

  function isRoonDrvDirty() {
    if (!roonDrvState) return false;
    const savedOaat = roonDrvState.oaat_enabled !== "0";
    const savedCmsp = roonDrvState.cmsp_enabled !== "0";
    const savedRaatFlac = roonDrvState.raat_flac_enabled !== "0";
    return (
      roonDrvDraft.oaat !== savedOaat ||
      roonDrvDraft.cmsp !== savedCmsp ||
      roonDrvDraft.raatFlac !== savedRaatFlac
    );
  }

  function buildDriverBadge(loaded, savedEnabled, roonRunning) {
    if (roonRunning) {
      return loaded
        ? `<span class="cm-badge running">Loaded in Roon</span>`
        : `<span class="cm-badge">Not Loaded</span>`;
    }
    return savedEnabled
      ? `<span class="cm-badge">Enabled on Start</span>`
      : `<span class="cm-badge">Disabled</span>`;
  }

  function buildRaatFlacBadge(disabledLive, savedEnabled, roonRunning) {
    if (roonRunning) {
      return disabledLive
        ? `<span class="cm-badge running">Raw PCM Active</span>`
        : `<span class="cm-badge">FLAC Active</span>`;
    }
    return savedEnabled
      ? `<span class="cm-badge">FLAC on Start</span>`
      : `<span class="cm-badge">Raw PCM on Start</span>`;
  }

  function renderRoonDriversPanel() {
    const panel = document.getElementById(ROON_DRIVERS_PANEL_ID);
    if (!panel) return;

    const roonRunning = !!(roonDrvState && roonDrvState.roon_running);
    const savedOaat = roonDrvState ? roonDrvState.oaat_enabled !== "0" : true;
    const savedCmsp = roonDrvState ? roonDrvState.cmsp_enabled !== "0" : true;
    const savedRaatFlac = roonDrvState ? roonDrvState.raat_flac_enabled !== "0" : true;
    const oaatLoaded = !!(roonDrvState && roonDrvState.oaat_loaded);
    const cmspLoaded = !!(roonDrvState && roonDrvState.cmsp_loaded);
    const raatFlacDisabledLive = !!(roonDrvState && roonDrvState.raat_flac_disabled_live);
    const dirty = isRoonDrvDirty();

    const roonBadge = roonDrvState
      ? `<span class="cm-badge ${roonRunning ? "running" : ""}">${roonRunning ? "Roon Running" : "Roon Stopped"}</span>`
      : "";
    const applyLabel = roonRunning ? "Save &amp; Restart Roon" : "Save Settings";
    const hintMsg =
      roonDrvMsg ||
      (dirty
        ? roonRunning
          ? "Unsaved changes — click Save & Restart Roon to apply."
          : "Unsaved changes — click Save Settings to persist."
        : "");

    panel.innerHTML = `
      <div class="cm-header">
        <div class="cm-title">Roon Server Transport &amp; Drivers ${roonBadge}</div>
        <div class="cm-actions">
          <button type="button" class="cm-btn" id="cm-rdrv-refresh" ${roonDrvBusy ? "disabled" : ""}>Refresh</button>
        </div>
      </div>
      <div class="cm-subtitle">
        Choose which virtual ALSA host drivers start with Roon Server and whether remote RAAT endpoints use FLAC wire compression or raw uncompressed PCM.
      </div>
      <div class="cm-list">
        <div class="cm-card ${roonDrvDraft.oaat ? "is-active" : ""}">
          <div class="cm-card-info">
            <div class="cm-card-name">
              OAAT Host Driver
              ${roonDrvState ? buildDriverBadge(oaatLoaded, savedOaat, roonRunning) : ""}
            </div>
            <div class="cm-card-desc">Stream bit-perfect PCM (up to 768 kHz) &amp; Native DSD from Roon to OAAT / Tune Bridge endpoints</div>
          </div>
          <div class="cm-card-right">
            <button
              type="button"
              role="switch"
              aria-checked="${roonDrvDraft.oaat ? "true" : "false"}"
              aria-label="Toggle OAAT Host Driver for Roon Server"
              class="cm-toggle ${roonDrvDraft.oaat ? "checked" : ""}"
              id="cm-rdrv-oaat"
              ${roonDrvBusy || !roonDrvState ? "disabled" : ""}
            ></button>
          </div>
        </div>
        <div class="cm-card ${roonDrvDraft.cmsp ? "is-active" : ""}">
          <div class="cm-card-info">
            <div class="cm-card-name">
              CMSP v2 Host Driver
              ${roonDrvState ? buildDriverBadge(cmspLoaded, savedCmsp, roonRunning) : ""}
            </div>
            <div class="cm-card-desc">Stream bit-perfect PCM &amp; Native DSD from Roon to CelMusper Transport (CMSP v2) endpoints</div>
          </div>
          <div class="cm-card-right">
            <button
              type="button"
              role="switch"
              aria-checked="${roonDrvDraft.cmsp ? "true" : "false"}"
              aria-label="Toggle CMSP v2 Host Driver for Roon Server"
              class="cm-toggle ${roonDrvDraft.cmsp ? "checked" : ""}"
              id="cm-rdrv-cmsp"
              ${roonDrvBusy || !roonDrvState ? "disabled" : ""}
            ></button>
          </div>
        </div>
        <div class="cm-card ${!roonDrvDraft.raatFlac ? "is-active" : ""}">
          <div class="cm-card-info">
            <div class="cm-card-name">
              RAAT Wire FLAC Compression
              ${roonDrvState ? buildRaatFlacBadge(raatFlacDisabledLive, savedRaatFlac, roonRunning) : ""}
            </div>
            <div class="cm-card-desc">ON (Roon default): compress remote RAAT PCM streams with FLAC. OFF: pass <code>-bit:roon.broker.raat_flac=false</code> so Roon Server sends raw uncompressed PCM to remote RAAT endpoints</div>
          </div>
          <div class="cm-card-right">
            <button
              type="button"
              role="switch"
              aria-checked="${roonDrvDraft.raatFlac ? "true" : "false"}"
              aria-label="Toggle RAAT Wire FLAC Compression for Roon Server"
              class="cm-toggle ${roonDrvDraft.raatFlac ? "checked" : ""}"
              id="cm-rdrv-raat-flac"
              ${roonDrvBusy || !roonDrvState ? "disabled" : ""}
            ></button>
          </div>
        </div>
      </div>
      <div class="cm-rdrv-footer">
        <button type="button" class="cm-btn-primary" id="cm-rdrv-save" ${roonDrvBusy || !roonDrvState ? "disabled" : ""}>${applyLabel}</button>
        <span class="cm-status-msg ${roonDrvErr ? "error" : ""}">${escAttr(hintMsg)}</span>
      </div>
    `;

    const oaatBtn = panel.querySelector("#cm-rdrv-oaat");
    if (oaatBtn) {
      oaatBtn.addEventListener("click", () => {
        roonDrvDraft.oaat = !roonDrvDraft.oaat;
        roonDrvErr = false;
        roonDrvMsg = "";
        renderRoonDriversPanel();
      });
    }

    const cmspBtn = panel.querySelector("#cm-rdrv-cmsp");
    if (cmspBtn) {
      cmspBtn.addEventListener("click", () => {
        roonDrvDraft.cmsp = !roonDrvDraft.cmsp;
        roonDrvErr = false;
        roonDrvMsg = "";
        renderRoonDriversPanel();
      });
    }

    const raatFlacBtn = panel.querySelector("#cm-rdrv-raat-flac");
    if (raatFlacBtn) {
      raatFlacBtn.addEventListener("click", () => {
        roonDrvDraft.raatFlac = !roonDrvDraft.raatFlac;
        roonDrvErr = false;
        roonDrvMsg = "";
        renderRoonDriversPanel();
      });
    }

    const refreshBtn = panel.querySelector("#cm-rdrv-refresh");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", () => initRoonDriversPanel());
    }

    const saveBtn = panel.querySelector("#cm-rdrv-save");
    if (saveBtn) {
      saveBtn.addEventListener("click", async () => {
        roonDrvBusy = true;
        roonDrvErr = false;
        roonDrvMsg = roonRunning
          ? "Saving and restarting Roon Server..."
          : "Saving settings...";
        renderRoonDriversPanel();
        try {
          const data = await callExtraApi({
            op: "save_roon_drivers",
            oaat_driver: roonDrvDraft.oaat ? "1" : "0",
            cmsp_driver: roonDrvDraft.cmsp ? "1" : "0",
            raat_flac: roonDrvDraft.raatFlac ? "1" : "0"
          });
          if (data && data.roon_drivers) {
            roonDrvState = data.roon_drivers;
            roonDrvDraft.oaat = roonDrvState.oaat_enabled !== "0";
            roonDrvDraft.cmsp = roonDrvState.cmsp_enabled !== "0";
            roonDrvDraft.raatFlac = roonDrvState.raat_flac_enabled !== "0";
          }
          roonDrvErr = !(data && data.success);
          roonDrvMsg = (data && data.message) || "Saved";
        } catch (err) {
          roonDrvErr = true;
          roonDrvMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          roonDrvBusy = false;
          renderRoonDriversPanel();
        }
      });
    }
  }

  async function initRoonDriversPanel() {
    roonDrvBusy = true;
    roonDrvErr = false;
    roonDrvMsg = "Loading settings...";
    renderRoonDriversPanel();
    try {
      const data = await callExtraApi({ op: "get_roon_drivers" });
      if (data && data.success && data.roon_drivers) {
        roonDrvState = data.roon_drivers;
        roonDrvDraft.oaat = roonDrvState.oaat_enabled !== "0";
        roonDrvDraft.cmsp = roonDrvState.cmsp_enabled !== "0";
        roonDrvDraft.raatFlac = roonDrvState.raat_flac_enabled !== "0";
        roonDrvMsg = "";
      } else {
        roonDrvErr = true;
        roonDrvMsg = (data && data.message) || "Failed to load settings";
      }
    } catch (err) {
      roonDrvErr = true;
      roonDrvMsg = "Error: " + (err && err.message ? err.message : String(err));
    } finally {
      roonDrvBusy = false;
      renderRoonDriversPanel();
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
