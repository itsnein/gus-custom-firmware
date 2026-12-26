/* Custom Independent Music Services UI overlay for CelMusperOS 6.0.0-custom */
(function () {
  "use strict";

  const ACTION_URL = "/api/action?action=/celmusper/sbin/home/multiapp_ctl.sh";
  const MTU_ACTION_URL = "/api/action?action=/celmusper/sbin/home/wired_mtu_ctl.sh";
  const EXTRA_ACTION_URL = "/api/action?action=/celmusper/sbin/home/endpoint_extra_ctl.sh";
  const TUNE_ACTION_URL = "/api/action?action=/celmusper/sbin/home/tuneserver_ctl.sh";
  const PANEL_ID = "cm-multiapp-panel";
  const MTU_PANEL_ID = "cm-mtu-panel";
  const ROON_DRIVERS_PANEL_ID = "cm-roon-drivers-panel";
  const TUNE_PAGE_ID = "cm-tune-page";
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
      key: "tune_server",
      name: "Tune Server",
      desc: "Native Tune music server (local library, Qobuz/TIDAL, OAAT/UPnP/AirPlay/Diretta — Web UI on :8888)",
      settingsPath: "/celmusperos/apps/tune"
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

  let tsCfg = null;
  let tsBusy = false;
  let tsMsg = "";
  let tsErr = false;
  let tsUpdateInfo = null;
  let tsLogs = null;
  let tsJobTimer = null;
  let tuneFallbackTimer = null;
  let tsFlavorSel = "";
  let tsOfflineSel = "";
  let tsIncludeArtwork = false;
  let tsBackupBeforeReset = true;

  function escAttr(s) {
    return String(s == null ? "" : s)
      .replace(/&/g, "&amp;")
      .replace(/"/g, "&quot;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  function formatKb(kb) {
    const n = Number(kb) || 0;
    if (n >= 1048576) return (n / 1048576).toFixed(2) + " GB";
    if (n >= 1024) return (n / 1024).toFixed(1) + " MB";
    return n + " KB";
  }

  function formatMb(mb) {
    const n = Number(mb) || 0;
    if (n >= 1024) return (n / 1024).toFixed(1) + " GB";
    return n + " MB";
  }

  async function callTuneApi(payload) {
    const resp = await fetch(TUNE_ACTION_URL, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    if (!resp.ok) throw new Error("HTTP " + resp.status);
    return resp.json();
  }

  function stopTsJobPoll() {
    if (tsJobTimer) {
      clearInterval(tsJobTimer);
      tsJobTimer = null;
    }
  }

  function clearTuneFallbackTimer() {
    if (tuneFallbackTimer) {
      clearTimeout(tuneFallbackTimer);
      tuneFallbackTimer = null;
    }
  }

  function renderTsJobBoxHtml(job) {
    if (!job || !job.state || job.state === "idle") return "";
    const pct = Math.max(0, Math.min(100, Number(job.percent) || 0));
    const cls = job.state === "done" ? "done" : job.state === "error" ? "error" : "";
    return `
      <div class="cm-progress-box ${cls}">
        <div class="cm-progress-head">
          <span>${escAttr(job.step || job.op || "Working")}</span>
          <span>${pct}%</span>
        </div>
        <div class="cm-progress-track">
          <div class="cm-progress-bar" style="width:${pct}%"></div>
        </div>
        <div class="cm-progress-msg">${escAttr(job.message || "")}</div>
      </div>
    `;
  }

  let tsJobInFlight = false;

  async function pollTsJobOnce() {
    if (tsJobInFlight) return;
    if (!document.getElementById(TUNE_PAGE_ID)) {
      stopTsJobPoll();
      return;
    }
    tsJobInFlight = true;
    try {
      const data = await callTuneApi({ op: "job_status" });
      if (data && data.job) {
        if (tsCfg) {
          tsCfg.job = data.job;
          tsCfg.job_active = !!data.job_active;
          tsCfg.installed = !!data.installed;
          tsCfg.running = !!data.running;
          tsCfg.installed_version = data.installed_version || "";
          tsCfg.installed_flavor = data.installed_flavor || "";
        }
        const box = document.getElementById("cm-ts-job-box");
        if (box) box.innerHTML = renderTsJobBoxHtml(data.job);
        if (!data.job_active && data.job.state !== "running") {
          stopTsJobPoll();
          tsErr = data.job.state === "error";
          tsMsg = data.job.message || "";
          await loadTuneConfig(true);
          renderTunePage();
        }
      }
    } catch (_) {
      // ignore transient poll hiccups
    } finally {
      tsJobInFlight = false;
    }
  }

  function startTsJobPoll() {
    if (tsJobTimer) return;
    setTimeout(pollTsJobOnce, 400);
    tsJobTimer = setInterval(pollTsJobOnce, 1500);
  }

  async function loadTuneConfig(quiet) {
    if (!quiet) {
      tsBusy = true;
      tsErr = false;
      tsMsg = "Loading Tune Server status...";
      renderTunePage();
    }
    try {
      const data = await callTuneApi({ op: "status" });
      if (data && data.success) {
        tsCfg = data;
        if (!tsFlavorSel) {
          tsFlavorSel = (data.config && data.config.flavor) || data.installed_flavor || "standard";
        }
        if (!quiet) tsMsg = "";
        if (data.job_active || (data.job && data.job.state === "running")) {
          startTsJobPoll();
        }
      } else if (!quiet) {
        tsErr = true;
        tsMsg = (data && data.message) || "Failed to load Tune Server status";
      }
    } catch (err) {
      if (!quiet) {
        tsErr = true;
        tsMsg = "Error: " + (err && err.message ? err.message : String(err));
      }
    } finally {
      if (!quiet) {
        tsBusy = false;
        renderTunePage();
      }
    }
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
          : svc.key === "tune_server"
          ? info.installed
            ? ` <span class="cm-badge">${info.position === "1" ? "RAM" : "Disk"}</span>` +
              (info.version ? ` <span class="cm-badge">v${escAttr(info.version)}</span>` : "") +
              (info.flavor === "diretta" ? ` <span class="cm-badge accent">Diretta</span>` : "")
            : ` <span class="cm-badge warn">Not Installed</span>`
          : "";
      const openUiHtml =
        svc.key === "tune_server" && active
          ? `<a class="cm-open-link" data-open-ui="tune_server" href="http://${escAttr(window.location.hostname)}:${escAttr(info.port || "8888")}" target="_blank" rel="noopener">Open UI :${escAttr(info.port || "8888")} &#8599;</a>`
          : "";
      const toggleDisabled = busy || (svc.key === "tune_server" && !info.installed);
      const toggleTitle =
        svc.key === "tune_server" && !info.installed
          ? "Install Tune Server first (click > to open Tune Server settings)"
          : `Toggle ${svc.name}`;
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
              ${openUiHtml}
              ${chevronHtml}
              <button
                type="button"
                class="cm-toggle ${active ? "checked" : ""}"
                data-svc="${svc.key}"
                data-next="${active ? "0" : "1"}"
                title="${escAttr(toggleTitle)}"
                aria-label="Toggle ${svc.name}"
                ${toggleDisabled ? "disabled" : ""}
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

    panel.querySelectorAll("[data-open-ui]").forEach((el) => {
      el.addEventListener("click", (ev) => ev.stopPropagation());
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

  function renderTunePage() {
    const page = document.getElementById(TUNE_PAGE_ID);
    if (!page) return;
    if (!tsCfg) {
      page.innerHTML = `
        <div class="cm-ts-card">
          <div class="cm-ts-hero">
            <div class="cm-ts-hero-left">
              <div class="cm-ts-hero-title">Tune Server</div>
              <div class="cm-ts-hero-sub">${escAttr(tsMsg || "Loading Tune Server status...")}</div>
            </div>
            <div class="cm-ts-hero-right">
              <a class="cm-btn" href="/celmusperos">&#8592; Music Services</a>
            </div>
          </div>
        </div>
      `;
      return;
    }

    const cfg = tsCfg.config || {};
    const db = tsCfg.db || {};
    const installed = !!tsCfg.installed;
    const running = !!tsCfg.running;
    const jobActive = !!tsCfg.job_active || (tsCfg.job && tsCfg.job.state === "running");
    const lock = tsBusy || jobActive;
    const flavorVal = tsFlavorSel || cfg.flavor || tsCfg.installed_flavor || "standard";
    const mounts = Array.isArray(tsCfg.storage_mounts) ? tsCfg.storage_mounts : [];
    const offlines = Array.isArray(tsCfg.offline_archives) ? tsCfg.offline_archives : [];
    const backups = Array.isArray(tsCfg.backups) ? tsCfg.backups : [];
    const port = cfg.port || "8888";

    const statusBadges = installed
      ? `<span class="cm-badge ${running ? "running" : ""}">${running ? "Running" : "Stopped"}</span>` +
        `<span class="cm-badge">${cfg.position === "1" ? "RAM" : "Disk"}</span>` +
        (tsCfg.installed_version ? `<span class="cm-badge">v${escAttr(tsCfg.installed_version)}</span>` : "") +
        (tsCfg.installed_flavor === "diretta" ? `<span class="cm-badge accent">Diretta</span>` : "")
      : `<span class="cm-badge warn">Not Installed</span>`;

    const instSummary = installed
      ? `Installed: <strong>v${escAttr(tsCfg.installed_version || "?")}</strong> (${tsCfg.installed_flavor === "diretta" ? "Diretta Edition" : "Standard"})` +
        (running ? ` &middot; Live: <strong>${tsCfg.exec_mode === "ram" ? "RAM (/tmp)" : "Disk (/musicapps)"}</strong> (PID ${escAttr(tsCfg.pid)}, ${escAttr(tsCfg.health)})` : " &middot; Stopped")
      : "Not installed yet &mdash; click <strong>Install Tune Server</strong> to download the official Linux x86_64 release directly to <code>/musicapps/TuneServer</code> (SHA-256 verified, no Docker).";

    const updBadge = tsUpdateInfo
      ? tsUpdateInfo.update_available
        ? `<span class="cm-badge warn">Update available: v${escAttr(tsUpdateInfo.latest_version)}</span>`
        : `<span class="cm-badge running">Up to date (v${escAttr(tsUpdateInfo.latest_version)})</span>`
      : "";

    const offlineSelectHtml =
      offlines.length > 0
        ? `<label class="cm-field">
            <span>Install Source</span>
            <select class="cm-select" id="cm-ts-offline" ${lock ? "disabled" : ""}>
              <option value="" ${!tsOfflineSel ? "selected" : ""}>Online — download.tune.audio (Latest + SHA-256)</option>
              ${offlines
                .map(
                  (a) =>
                    `<option value="${escAttr(a.filename)}" ${tsOfflineSel === a.filename ? "selected" : ""}>Offline: ${escAttr(a.filename)} (${escAttr(a.size_mb)} MB)</option>`
                )
                .join("")}
            </select>
          </label>`
        : "";

    const dataPills = mounts
      .map(
        (m) =>
          `<button type="button" class="cm-pill" data-ts-fill="cm-ts-datadir" data-ts-path="${escAttr(m.path + "/TuneData")}">${escAttr(m.path.split("/").pop())} (${formatMb(m.free_mb)} free)</button>`
      )
      .join("");
    const bkpPills = mounts
      .map(
        (m) =>
          `<button type="button" class="cm-pill" data-ts-fill="cm-ts-bkpdir" data-ts-path="${escAttr(m.path + "/TuneBackups")}">${escAttr(m.path.split("/").pop())} (${formatMb(m.free_mb)} free)</button>`
      )
      .join("");

    const bkpListHtml =
      backups.length > 0
        ? `<div class="cm-bkp-list">${backups
            .map(
              (b) => `
              <div class="cm-bkp-item">
                <div class="cm-bkp-info">
                  <span class="cm-bkp-name">${escAttr(b.filename)}</span>
                  <span class="cm-bkp-sub">${escAttr(b.mtime || "")} &middot; ${formatKb(b.size_kb)}</span>
                </div>
                <div class="cm-actions">
                  <button type="button" class="cm-btn" data-ts-restore="${escAttr(b.filename)}" ${lock ? "disabled" : ""}>Restore</button>
                  <button type="button" class="cm-btn-danger" data-ts-del-bkp="${escAttr(b.filename)}" ${lock ? "disabled" : ""}>Delete</button>
                </div>
              </div>`
            )
            .join("")}</div>`
        : `<div class="cm-ts-meta">No backups found in <code>${escAttr(cfg.backup_dir || "")}</code> yet.</div>`;

    page.innerHTML = `
      <div class="cm-ts-card">
        <div class="cm-ts-hero">
          <div class="cm-ts-hero-left">
            <div class="cm-ts-hero-title">Tune Server ${statusBadges}</div>
            <div class="cm-ts-hero-sub">Native Tune music server (local library, Qobuz/TIDAL, OAAT/UPnP/AirPlay/Diretta &mdash; no Docker).</div>
          </div>
          <div class="cm-ts-hero-right">
            ${running ? `<a class="cm-open-link" href="http://${escAttr(window.location.hostname)}:${escAttr(port)}" target="_blank" rel="noopener">Open UI :${escAttr(port)} &#8599;</a>` : ""}
            <button type="button" class="cm-btn" id="cm-ts-refresh" ${lock ? "disabled" : ""}>Refresh</button>
            <a class="cm-btn" href="/celmusperos">&#8592; Music Services</a>
            <button
              type="button"
              role="switch"
              aria-checked="${running ? "true" : "false"}"
              aria-label="Toggle Tune Server"
              class="cm-toggle ${running ? "checked" : ""}"
              id="cm-ts-toggle"
              title="${installed ? "Start / Stop Tune Server" : "Install Tune Server first"}"
              ${lock || !installed ? "disabled" : ""}
            ></button>
          </div>
        </div>
        ${tsMsg ? `<div class="cm-drawer-msg ${tsErr ? "error" : ""}" style="margin-top:10px;">${escAttr(tsMsg)}</div>` : ""}
      </div>

      <div class="cm-ts-card">
        <div class="cm-ts-sec-title">
          <span>Installation &amp; Updates ${updBadge}</span>
          <span style="font-weight:400;font-size:12px;color:#9ca3af;">eMMC free: ${formatMb(db.musicapps_free_mb)} &middot; /tmp RAM free: ${formatMb(db.tmp_free_mb)}</span>
        </div>
        <div class="cm-ts-meta">${instSummary}</div>
        <div class="cm-ts-grid">
          <label class="cm-field">
            <span>Release Variant</span>
            <select class="cm-select" id="cm-ts-flavor" ${lock ? "disabled" : ""}>
              <option value="standard" ${flavorVal !== "diretta" ? "selected" : ""}>Standard — Linux x86_64 (ALSA / OAAT / UPnP / AirPlay)</option>
              <option value="diretta" ${flavorVal === "diretta" ? "selected" : ""}>Diretta Edition — Linux x86_64 glibc 2.38+ (includes Diretta Target output)</option>
            </select>
          </label>
          ${offlineSelectHtml}
        </div>
        <div class="cm-ts-row">
          <button type="button" class="cm-btn-primary" id="cm-ts-install" ${lock ? "disabled" : ""}>${installed ? "Update / Reinstall" : "Install Tune Server"}</button>
          <button type="button" class="cm-btn" id="cm-ts-check-upd" ${lock ? "disabled" : ""}>Check Updates</button>
          ${installed ? `<button type="button" class="cm-btn-danger" id="cm-ts-uninstall" ${lock ? "disabled" : ""}>Uninstall Binaries</button>` : ""}
        </div>
        ${flavorVal === "diretta" || tsCfg.installed_flavor === "diretta" ? `<div class="cm-ts-meta" style="margin-bottom:0;">Tip: Always update Diretta Edition from this button rather than Tune's in-app updater (which installs the standard build).</div>` : ""}
        <div id="cm-ts-job-box">${renderTsJobBoxHtml(tsCfg.job)}</div>
      </div>

      <div class="cm-ts-card">
        <div class="cm-ts-sec-title"><span>Execution Mode, Storage &amp; Runtime</span></div>
        <div class="cm-ts-grid">
          <label class="cm-field">
            <span>Execution Mode (Live Switch, No Reboot)</span>
            <select class="cm-select" id="cm-ts-position" ${lock ? "disabled" : ""}>
              <option value="0" ${cfg.position !== "1" ? "selected" : ""}>Disk — /musicapps/TuneServer</option>
              <option value="1" ${cfg.position === "1" ? "selected" : ""}>RAM — /tmp/TuneServer (~250 MB in 2.9 GB tmpfs)</option>
            </select>
          </label>
          <label class="cm-field">
            <span>Web UI / API Port (1024-65535)</span>
            <input type="number" class="cm-input-wide" id="cm-ts-port" min="1024" max="65535" value="${escAttr(port)}" ${lock ? "disabled" : ""}>
          </label>
          <label class="cm-field">
            <span>Data Directory (tune.db &amp; artwork)</span>
            <input type="text" class="cm-input-wide" id="cm-ts-datadir" value="${escAttr(cfg.data_dir || "/mnt/localdisk/disk0/TuneData")}" ${lock ? "disabled" : ""}>
            ${dataPills ? `<div class="cm-ts-pills">${dataPills}</div>` : ""}
          </label>
          <label class="cm-field">
            <span>Backup Directory</span>
            <input type="text" class="cm-input-wide" id="cm-ts-bkpdir" value="${escAttr(cfg.backup_dir || "/mnt/localdisk/disk0/TuneBackups")}" ${lock ? "disabled" : ""}>
            ${bkpPills ? `<div class="cm-ts-pills">${bkpPills}</div>` : ""}
          </label>
          <label class="cm-field">
            <span>Backup Retention (copies, 1-100)</span>
            <input type="number" class="cm-input-wide" id="cm-ts-keep" min="1" max="100" value="${escAttr(cfg.backup_keep || "7")}" ${lock ? "disabled" : ""}>
          </label>
          <label class="cm-field">
            <span>Log Level</span>
            <select class="cm-select" id="cm-ts-loglevel" ${lock ? "disabled" : ""}>
              <option value="info" ${cfg.log_level === "info" || !cfg.log_level ? "selected" : ""}>info (Default)</option>
              <option value="warn" ${cfg.log_level === "warn" ? "selected" : ""}>warn</option>
              <option value="error" ${cfg.log_level === "error" ? "selected" : ""}>error</option>
              <option value="debug" ${cfg.log_level === "debug" ? "selected" : ""}>debug</option>
            </select>
          </label>
          <label class="cm-field">
            <span>Initial Music Folders (comma-separated, first init)</span>
            <input type="text" class="cm-input-wide" id="cm-ts-musicdirs" value="${escAttr(cfg.music_dirs || "")}" placeholder="/mnt/localdisk/disk0,/mnt/localdisk/disk4" ${lock ? "disabled" : ""}>
          </label>
          <label class="cm-field">
            <span>Audio RT Priority (0-95)</span>
            <input type="number" class="cm-input-wide" id="cm-ts-rtprio" min="0" max="95" value="${escAttr(cfg.audio_rt_priority || "80")}" ${lock ? "disabled" : ""}>
          </label>
        </div>
        <div class="cm-ts-row">
          <label class="cm-check-inline">
            <input type="checkbox" id="cm-ts-notel" ${cfg.telemetry !== "1" ? "checked" : ""} ${lock ? "disabled" : ""}>
            <span>Disable Tune Telemetry (<code>TUNE_TELEMETRY=false</code>)</span>
          </label>
          <label class="cm-check-inline">
            <input type="checkbox" id="cm-ts-mlock" ${cfg.audio_mlock !== "0" ? "checked" : ""} ${lock ? "disabled" : ""}>
            <span>Lock Audio Memory (<code>TUNE_AUDIO_MLOCK=true</code>)</span>
          </label>
        </div>
        <div class="cm-drawer-footer">
          <button type="button" class="cm-btn-primary" id="cm-ts-save" ${lock ? "disabled" : ""}>Save &amp; Apply</button>
          <span class="cm-drawer-msg ${tsErr ? "error" : ""}">${escAttr(tsMsg)}</span>
        </div>
      </div>

      <div class="cm-ts-card">
        <div class="cm-ts-sec-title">
          <span>Database &amp; Backups</span>
          <span style="font-weight:400;font-size:12px;color:#9ca3af;">DB: ${db.exists ? formatKb(db.size_kb) + (db.wal_size_kb ? " + WAL " + formatKb(db.wal_size_kb) : "") : "Not initialized"} &middot; Artwork: ${formatKb(db.artwork_size_kb)}</span>
        </div>
        <div class="cm-ts-row">
          <button type="button" class="cm-btn-primary" id="cm-ts-backup" ${lock || !db.exists ? "disabled" : ""}>Backup Now</button>
          <label class="cm-check-inline">
            <input type="checkbox" id="cm-ts-inc-art" ${tsIncludeArtwork ? "checked" : ""} ${lock ? "disabled" : ""}>
            <span>Include artwork cache</span>
          </label>
          <button type="button" class="cm-btn" id="cm-ts-scan" ${lock || !running ? "disabled" : ""}>Rescan Library</button>
        </div>
        <div class="cm-ts-row">
          <button type="button" class="cm-btn-danger" id="cm-ts-initdb" ${lock ? "disabled" : ""}>Initialize / Reset Database</button>
          <label class="cm-check-inline">
            <input type="checkbox" id="cm-ts-bkp-before" ${tsBackupBeforeReset ? "checked" : ""} ${lock ? "disabled" : ""}>
            <span>Auto-backup before reset</span>
          </label>
        </div>
        ${bkpListHtml}
      </div>

      <div class="cm-ts-card">
        <div class="cm-ts-sec-title"><span>Server Log (<code>/var/log/tuneserver.log</code>)</span></div>
        <div class="cm-ts-row" style="margin-bottom:0;">
          <button type="button" class="cm-btn" id="cm-ts-logs-btn" ${tsBusy ? "disabled" : ""}>${tsLogs === null ? "Show Recent Logs" : "Refresh Logs"}</button>
          ${tsLogs !== null ? `<button type="button" class="cm-btn" id="cm-ts-logs-hide">Hide Logs</button>` : ""}
        </div>
        ${tsLogs !== null ? `<pre class="cm-log-box">${escAttr(tsLogs || "(log is empty)")}</pre>` : ""}
      </div>
    `;

    const refreshBtn = page.querySelector("#cm-ts-refresh");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", () => loadTuneConfig(false));
    }

    const toggleBtn = page.querySelector("#cm-ts-toggle");
    if (toggleBtn) {
      toggleBtn.addEventListener("click", async () => {
        const nextVal = running ? "0" : "1";
        tsBusy = true;
        tsErr = false;
        tsMsg = nextVal === "1" ? "Starting Tune Server..." : "Stopping Tune Server...";
        renderTunePage();
        try {
          const res = await callApi({ op: "set", service: "tune_server", enabled: nextVal });
          tsErr = !(res && res.success);
          tsMsg = (res && res.message) || (nextVal === "1" ? "Started" : "Stopped");
          await loadTuneConfig(true);
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsFlavorEl = page.querySelector("#cm-ts-flavor");
    if (tsFlavorEl) {
      tsFlavorEl.addEventListener("change", () => {
        tsFlavorSel = tsFlavorEl.value;
        renderTunePage();
      });
    }
    const tsOfflineEl = page.querySelector("#cm-ts-offline");
    if (tsOfflineEl) {
      tsOfflineEl.addEventListener("change", () => {
        tsOfflineSel = tsOfflineEl.value;
      });
    }
    const tsIncArtEl = page.querySelector("#cm-ts-inc-art");
    if (tsIncArtEl) {
      tsIncArtEl.addEventListener("change", () => {
        tsIncludeArtwork = !!tsIncArtEl.checked;
      });
    }
    const tsBkpBeforeEl = page.querySelector("#cm-ts-bkp-before");
    if (tsBkpBeforeEl) {
      tsBkpBeforeEl.addEventListener("change", () => {
        tsBackupBeforeReset = !!tsBkpBeforeEl.checked;
      });
    }
    page.querySelectorAll("[data-ts-fill]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const targetId = btn.getAttribute("data-ts-fill");
        const val = btn.getAttribute("data-ts-path");
        const inp = page.querySelector("#" + targetId);
        if (inp && val) inp.value = val;
      });
    });

    const tsCheckBtn = page.querySelector("#cm-ts-check-upd");
    if (tsCheckBtn) {
      tsCheckBtn.addEventListener("click", async () => {
        tsBusy = true;
        tsErr = false;
        tsMsg = "Checking latest Tune Server release...";
        renderTunePage();
        try {
          const data = await callTuneApi({ op: "check_update" });
          if (data && data.success) {
            tsUpdateInfo = data;
            tsMsg = data.update_available
              ? `Update available: v${data.latest_version}`
              : `Already up to date (v${data.latest_version})`;
          } else {
            tsErr = true;
            tsMsg = (data && data.message) || "Failed to check updates";
          }
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsInstallBtn = page.querySelector("#cm-ts-install");
    if (tsInstallBtn) {
      tsInstallBtn.addEventListener("click", async () => {
        const flavor = (page.querySelector("#cm-ts-flavor") || {}).value || tsFlavorSel || "standard";
        const offline = (page.querySelector("#cm-ts-offline") || {}).value || "";
        const autoStart = tsCfg && !tsCfg.installed ? "1" : "0";
        tsFlavorSel = flavor;
        tsBusy = true;
        tsErr = false;
        tsMsg = "Starting Tune Server installer...";
        renderTunePage();
        try {
          const data = await callTuneApi({
            op: "install",
            flavor,
            version: "latest",
            offline_file: offline,
            auto_start: autoStart
          });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Installer started";
          if (data && data.success) startTsJobPoll();
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsUninstallBtn = page.querySelector("#cm-ts-uninstall");
    if (tsUninstallBtn) {
      tsUninstallBtn.addEventListener("click", async () => {
        if (!window.confirm("Remove Tune Server binaries from /musicapps/TuneServer?\n\nYour database (TuneData) and backups (TuneBackups) will NOT be deleted.")) {
          return;
        }
        tsBusy = true;
        tsErr = false;
        tsMsg = "Stopping and removing Tune Server binaries...";
        renderTunePage();
        try {
          const data = await callTuneApi({ op: "uninstall" });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Uninstalled";
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsSaveBtn = page.querySelector("#cm-ts-save");
    if (tsSaveBtn) {
      tsSaveBtn.addEventListener("click", async () => {
        const noTelEl = page.querySelector("#cm-ts-notel");
        const mlockEl = page.querySelector("#cm-ts-mlock");
        const payload = {
          op: "save_config",
          position: (page.querySelector("#cm-ts-position") || {}).value || "0",
          flavor: (page.querySelector("#cm-ts-flavor") || {}).value || tsFlavorSel || "standard",
          port: (page.querySelector("#cm-ts-port") || {}).value || "8888",
          data_dir: (page.querySelector("#cm-ts-datadir") || {}).value || "",
          backup_dir: (page.querySelector("#cm-ts-bkpdir") || {}).value || "",
          backup_keep: (page.querySelector("#cm-ts-keep") || {}).value || "7",
          music_dirs: (page.querySelector("#cm-ts-musicdirs") || {}).value || "",
          log_level: (page.querySelector("#cm-ts-loglevel") || {}).value || "info",
          audio_rt_priority: (page.querySelector("#cm-ts-rtprio") || {}).value || "80",
          telemetry: noTelEl && noTelEl.checked ? "0" : "1",
          audio_mlock: mlockEl && mlockEl.checked ? "1" : "0"
        };
        tsBusy = true;
        tsErr = false;
        tsMsg = "Saving Tune Server settings...";
        renderTunePage();
        try {
          const data = await callTuneApi(payload);
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Saved";
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsBackupBtn = page.querySelector("#cm-ts-backup");
    if (tsBackupBtn) {
      tsBackupBtn.addEventListener("click", async () => {
        tsBusy = true;
        tsErr = false;
        tsMsg = "Starting consistent SQLite backup...";
        renderTunePage();
        try {
          const data = await callTuneApi({
            op: "backup_now",
            include_artwork: tsIncludeArtwork ? "1" : "0"
          });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Backup started";
          if (data && data.success) startTsJobPoll();
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsScanBtn = page.querySelector("#cm-ts-scan");
    if (tsScanBtn) {
      tsScanBtn.addEventListener("click", async () => {
        tsBusy = true;
        tsErr = false;
        tsMsg = "Triggering library scan...";
        renderTunePage();
        try {
          const data = await callTuneApi({ op: "scan", full: "0" });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Scan triggered";
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    const tsInitDbBtn = page.querySelector("#cm-ts-initdb");
    if (tsInitDbBtn) {
      tsInitDbBtn.addEventListener("click", async () => {
        const msg = tsBackupBeforeReset
          ? "Initialize / reset Tune Server database (tune.db and artwork cache)?\n\nA safety backup will be created first in your Backup Directory."
          : "Initialize / reset Tune Server database WITHOUT creating a backup first?\n\nAll library metadata, playlists, and Tune settings in tune.db will be permanently cleared.";
        if (!window.confirm(msg)) return;
        tsBusy = true;
        tsErr = false;
        tsMsg = "Resetting Tune Server database...";
        renderTunePage();
        try {
          const data = await callTuneApi({
            op: "init_db",
            backup_first: tsBackupBeforeReset ? "1" : "0",
            keep_artwork: "0"
          });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Database reset";
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }

    page.querySelectorAll("[data-ts-restore]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const filename = btn.getAttribute("data-ts-restore");
        if (!filename) return;
        if (!window.confirm(`Restore database from ${filename}?\n\nTune Server will restart cleanly and a pre-restore safety backup of the current database will be saved automatically.`)) {
          return;
        }
        tsBusy = true;
        tsErr = false;
        tsMsg = `Restoring ${filename}...`;
        renderTunePage();
        try {
          const data = await callTuneApi({ op: "restore_backup", filename });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Restore started";
          if (data && data.success) startTsJobPoll();
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    });

    page.querySelectorAll("[data-ts-del-bkp]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const filename = btn.getAttribute("data-ts-del-bkp");
        if (!filename) return;
        if (!window.confirm(`Delete backup archive ${filename}?`)) return;
        tsBusy = true;
        tsErr = false;
        tsMsg = `Deleting ${filename}...`;
        renderTunePage();
        try {
          const data = await callTuneApi({ op: "delete_backup", filename });
          if (data) tsCfg = data;
          tsErr = !(data && data.success);
          tsMsg = (data && data.message) || "Deleted";
        } catch (err) {
          tsErr = true;
          tsMsg = "Error: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    });

    const tsLogsBtn = page.querySelector("#cm-ts-logs-btn");
    if (tsLogsBtn) {
      tsLogsBtn.addEventListener("click", async () => {
        tsBusy = true;
        renderTunePage();
        try {
          const data = await callTuneApi({ op: "logs" });
          tsLogs = data && typeof data.logs === "string" ? data.logs : "";
        } catch (err) {
          tsLogs = "Error loading logs: " + (err && err.message ? err.message : String(err));
        } finally {
          tsBusy = false;
          renderTunePage();
        }
      });
    }
    const tsLogsHide = page.querySelector("#cm-ts-logs-hide");
    if (tsLogsHide) {
      tsLogsHide.addEventListener("click", () => {
        tsLogs = null;
        renderTunePage();
      });
    }
  }

  function tryMount() {
    const path = window.location.pathname;
    const isCelmusperosPage = path === "/celmusperos" || path === "/celmusperos/";
    const isSettingsPage = path.startsWith("/player/celmusperos-settings") || path.startsWith("/system-setting");
    const isRoonAppPage = path === "/celmusperos/apps/roon" || path === "/celmusperos/apps/roon/";
    const isTuneAppPage = path === "/celmusperos/apps/tune" || path === "/celmusperos/apps/tune/";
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

    const existingTunePage = document.getElementById(TUNE_PAGE_ID);
    if (!isTuneAppPage) {
      clearTuneFallbackTimer();
      if (existingTunePage) existingTunePage.remove();
      stopTsJobPoll();
    } else {
      const appSettingsHost = document.querySelector(".app-settings-page");
      if (appSettingsHost) {
        clearTuneFallbackTimer();
        if (!existingTunePage) {
          const tunePage = document.createElement("section");
          tunePage.id = TUNE_PAGE_ID;
          appSettingsHost.appendChild(tunePage);
          renderTunePage();
          loadTuneConfig(false);
        } else if (existingTunePage.parentElement !== appSettingsHost) {
          existingTunePage.classList.remove("cm-tune-standalone");
          appSettingsHost.appendChild(existingTunePage);
        }
      } else if (!existingTunePage && !tuneFallbackTimer) {
        tuneFallbackTimer = setTimeout(() => {
          tuneFallbackTimer = null;
          const curPath = window.location.pathname;
          if (curPath !== "/celmusperos/apps/tune" && curPath !== "/celmusperos/apps/tune/") return;
          if (document.getElementById(TUNE_PAGE_ID)) return;
          const fallbackHost =
            document.querySelector(".app-settings-page") ||
            document.getElementById("app") ||
            document.body;
          if (!fallbackHost) return;
          const tunePage = document.createElement("section");
          tunePage.id = TUNE_PAGE_ID;
          if (!fallbackHost.classList.contains("app-settings-page")) {
            tunePage.classList.add("cm-tune-standalone");
          }
          fallbackHost.appendChild(tunePage);
          renderTunePage();
          loadTuneConfig(false);
        }, 250);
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
  let roonDrvDraft = { oaat: true, oaatFec: "0", oaatMaxBits: "32", cmsp: true, raatFlac: true, blockTelemetry: false };
  let roonDrvBusy = false;
  let roonDrvMsg = "";
  let roonDrvErr = false;

  function normOaatFec(v) {
    return v === "16" || v === "8" || v === "4" ? v : "0";
  }

  function normOaatBits(v) {
    return v === "24" ? "24" : "32";
  }

  function fecShortLabel(v) {
    if (v === "16") return "FEC 6.25%";
    if (v === "8") return "FEC 12.5%";
    if (v === "4") return "FEC 25%";
    return "FEC 0%";
  }

  function isRoonDrvDirty() {
    if (!roonDrvState) return false;
    const savedOaat = roonDrvState.oaat_enabled !== "0";
    const savedOaatFec = normOaatFec(roonDrvState.oaat_fec);
    const savedOaatBits = normOaatBits(roonDrvState.oaat_max_bits);
    const savedCmsp = roonDrvState.cmsp_enabled !== "0";
    const savedRaatFlac = roonDrvState.raat_flac_enabled !== "0";
    const savedBlockTel = roonDrvState.block_telemetry === "1";
    return (
      roonDrvDraft.oaat !== savedOaat ||
      roonDrvDraft.oaatFec !== savedOaatFec ||
      roonDrvDraft.oaatMaxBits !== savedOaatBits ||
      roonDrvDraft.cmsp !== savedCmsp ||
      roonDrvDraft.raatFlac !== savedRaatFlac ||
      roonDrvDraft.blockTelemetry !== savedBlockTel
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

  function buildTelemetryBadge(telBlockedLive, savedBlocked, roonRunning, rbRunning, rbTelBlockedLive) {
    if (roonRunning || rbRunning) {
      const serverOk = !roonRunning || telBlockedLive;
      const bridgeOk = !rbRunning || rbTelBlockedLive;
      if (serverOk && bridgeOk) {
        return `<span class="cm-badge running">Privacy Active</span>`;
      }
      if (telBlockedLive || rbTelBlockedLive) {
        return `<span class="cm-badge">Partial — Restart Needed</span>`;
      }
      return `<span class="cm-badge">Stock Telemetry</span>`;
    }
    return savedBlocked
      ? `<span class="cm-badge">Blocked on Start</span>`
      : `<span class="cm-badge">Stock</span>`;
  }

  function renderRoonDriversPanel() {
    const panel = document.getElementById(ROON_DRIVERS_PANEL_ID);
    if (!panel) return;

    const roonRunning = !!(roonDrvState && roonDrvState.roon_running);
    const rbRunning = !!(roonDrvState && roonDrvState.roon_bridge_running);
    const anyRoonRunning = roonRunning || rbRunning;
    const savedOaat = roonDrvState ? roonDrvState.oaat_enabled !== "0" : true;
    const savedOaatFec = roonDrvState ? normOaatFec(roonDrvState.oaat_fec) : "0";
    const savedOaatBits = roonDrvState ? normOaatBits(roonDrvState.oaat_max_bits) : "32";
    const savedCmsp = roonDrvState ? roonDrvState.cmsp_enabled !== "0" : true;
    const savedRaatFlac = roonDrvState ? roonDrvState.raat_flac_enabled !== "0" : true;
    const savedBlockTel = roonDrvState ? roonDrvState.block_telemetry === "1" : false;
    const oaatLoaded = !!(roonDrvState && roonDrvState.oaat_loaded);
    const liveOaatFec = roonDrvState && roonDrvState.oaat_fec_live ? normOaatFec(roonDrvState.oaat_fec_live) : savedOaatFec;
    const liveOaatBits = roonDrvState && roonDrvState.oaat_max_bits_live ? normOaatBits(roonDrvState.oaat_max_bits_live) : savedOaatBits;
    const oaatParamsBadge = roonDrvState && (oaatLoaded || savedOaat)
      ? `<span class="cm-badge">${fecShortLabel(oaatLoaded ? liveOaatFec : savedOaatFec)} &middot; ${oaatLoaded ? liveOaatBits : savedOaatBits}-bit</span>`
      : "";
    const cmspLoaded = !!(roonDrvState && roonDrvState.cmsp_loaded);
    const raatFlacDisabledLive = !!(roonDrvState && roonDrvState.raat_flac_disabled_live);
    const telBlockedLive = !!(roonDrvState && roonDrvState.telemetry_blocked_live);
    const rbTelBlockedLive = !!(roonDrvState && roonDrvState.roon_bridge_telemetry_blocked_live);
    const dirty = isRoonDrvDirty();

    const roonBadge = roonDrvState
      ? `<span class="cm-badge ${roonRunning ? "running" : ""}">${roonRunning ? "Roon Running" : "Roon Stopped"}</span>`
      : "";
    const applyLabel = anyRoonRunning ? "Save &amp; Restart Roon" : "Save Settings";
    const hintMsg =
      roonDrvMsg ||
      (dirty
        ? anyRoonRunning
          ? "Unsaved changes — click Save & Restart Roon to apply."
          : "Unsaved changes — click Save Settings to persist."
        : "");

    panel.innerHTML = `
      <div class="cm-header">
        <div class="cm-title">Roon Server Transport, Drivers &amp; Privacy ${roonBadge}</div>
        <div class="cm-actions">
          <button type="button" class="cm-btn" id="cm-rdrv-refresh" ${roonDrvBusy ? "disabled" : ""}>Refresh</button>
        </div>
      </div>
      <div class="cm-subtitle">
        Configure virtual ALSA host drivers, remote RAAT wire compression, and outbound telemetry / remote-push privacy controls for Roon Server &amp; Roon Bridge.
      </div>
      <div class="cm-list">
        <div class="cm-card ${roonDrvDraft.oaat ? "is-active" : ""}">
          <div class="cm-card-info">
            <div class="cm-card-name">
              OAAT Host Driver
              ${roonDrvState ? buildDriverBadge(oaatLoaded, savedOaat, roonRunning) : ""}
              ${oaatParamsBadge}
            </div>
            <div class="cm-card-desc">Stream bit-perfect PCM (up to 768 kHz) &amp; Native DSD from Roon to OAAT / Tune Bridge endpoints</div>
            <div class="cm-oaat-subgrid ${roonDrvDraft.oaat ? "" : "is-disabled"}">
              <label class="cm-oaat-field">
                <span>FEC Overhead (XOR Parity)</span>
                <select class="cm-select" id="cm-rdrv-oaat-fec" ${roonDrvBusy || !roonDrvState || !roonDrvDraft.oaat ? "disabled" : ""}>
                  <option value="0" ${roonDrvDraft.oaatFec === "0" ? "selected" : ""}>0% — Off (Wired LAN, Recommended)</option>
                  <option value="16" ${roonDrvDraft.oaatFec === "16" ? "selected" : ""}>6.25% — Light (1 parity / 16 pkts)</option>
                  <option value="8" ${roonDrvDraft.oaatFec === "8" ? "selected" : ""}>12.5% — Medium (1 parity / 8 pkts)</option>
                  <option value="4" ${roonDrvDraft.oaatFec === "4" ? "selected" : ""}>25% — Strong (Wi-Fi Recommended)</option>
                </select>
              </label>
              <label class="cm-oaat-field">
                <span>Max PCM Depth (DSD unaffected)</span>
                <select class="cm-select" id="cm-rdrv-oaat-bits" ${roonDrvBusy || !roonDrvState || !roonDrvDraft.oaat ? "disabled" : ""}>
                  <option value="32" ${roonDrvDraft.oaatMaxBits === "32" ? "selected" : ""}>32-bit (PCM_S32LE — Default / Roon DSP)</option>
                  <option value="24" ${roonDrvDraft.oaatMaxBits === "24" ? "selected" : ""}>24-bit (PCM_S24LE — Packed 3-byte, -25% traffic)</option>
                </select>
              </label>
            </div>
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
        <div class="cm-card ${roonDrvDraft.blockTelemetry ? "is-active" : ""}">
          <div class="cm-card-info">
            <div class="cm-card-name">
              Block Roon Telemetry &amp; Remote Push
              ${roonDrvState ? buildTelemetryBadge(telBlockedLive, savedBlockTel, roonRunning, rbRunning, rbTelBlockedLive) : ""}
            </div>
            <div class="cm-card-desc">Passes Roon's built-in CLI flags (<code>-nopush=1</code>, Sentry disabled, DeviceMap &amp; 60s event analytics diverted to loopback) to both Roon Server and Roon Bridge. Survives Roon auto-updates; login, metadata, Qobuz/TIDAL, and playback stay unaffected. Trade-off: disables Roon Support remote log pulls and cloud-triggered ARC port-forwarding re-announcements.</div>
          </div>
          <div class="cm-card-right">
            <button
              type="button"
              role="switch"
              aria-checked="${roonDrvDraft.blockTelemetry ? "true" : "false"}"
              aria-label="Toggle Block Roon Telemetry and Remote Push"
              class="cm-toggle ${roonDrvDraft.blockTelemetry ? "checked" : ""}"
              id="cm-rdrv-block-tel"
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

    const oaatFecSel = panel.querySelector("#cm-rdrv-oaat-fec");
    if (oaatFecSel) {
      oaatFecSel.addEventListener("change", () => {
        roonDrvDraft.oaatFec = normOaatFec(oaatFecSel.value);
        roonDrvErr = false;
        roonDrvMsg = "";
        renderRoonDriversPanel();
      });
    }

    const oaatBitsSel = panel.querySelector("#cm-rdrv-oaat-bits");
    if (oaatBitsSel) {
      oaatBitsSel.addEventListener("change", () => {
        roonDrvDraft.oaatMaxBits = normOaatBits(oaatBitsSel.value);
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

    const blockTelBtn = panel.querySelector("#cm-rdrv-block-tel");
    if (blockTelBtn) {
      blockTelBtn.addEventListener("click", () => {
        roonDrvDraft.blockTelemetry = !roonDrvDraft.blockTelemetry;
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
        roonDrvMsg = anyRoonRunning
          ? "Saving and restarting Roon..."
          : "Saving settings...";
        renderRoonDriversPanel();
        try {
          const data = await callExtraApi({
            op: "save_roon_drivers",
            oaat_driver: roonDrvDraft.oaat ? "1" : "0",
            oaat_fec: roonDrvDraft.oaatFec,
            oaat_max_bits: roonDrvDraft.oaatMaxBits,
            cmsp_driver: roonDrvDraft.cmsp ? "1" : "0",
            raat_flac: roonDrvDraft.raatFlac ? "1" : "0",
            block_telemetry: roonDrvDraft.blockTelemetry ? "1" : "0"
          });
          if (data && data.roon_drivers) {
            roonDrvState = data.roon_drivers;
            roonDrvDraft.oaat = roonDrvState.oaat_enabled !== "0";
            roonDrvDraft.oaatFec = normOaatFec(roonDrvState.oaat_fec);
            roonDrvDraft.oaatMaxBits = normOaatBits(roonDrvState.oaat_max_bits);
            roonDrvDraft.cmsp = roonDrvState.cmsp_enabled !== "0";
            roonDrvDraft.raatFlac = roonDrvState.raat_flac_enabled !== "0";
            roonDrvDraft.blockTelemetry = roonDrvState.block_telemetry === "1";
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
        roonDrvDraft.oaatFec = normOaatFec(roonDrvState.oaat_fec);
        roonDrvDraft.oaatMaxBits = normOaatBits(roonDrvState.oaat_max_bits);
        roonDrvDraft.cmsp = roonDrvState.cmsp_enabled !== "0";
        roonDrvDraft.raatFlac = roonDrvState.raat_flac_enabled !== "0";
        roonDrvDraft.blockTelemetry = roonDrvState.block_telemetry === "1";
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
