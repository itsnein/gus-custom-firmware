#!/usr/bin/env python3
"""
ota_server.py — Baseline-Guarded Local OTA HTTP Server for gus-custom-firmware

Serves custom OTA files under /firmware/<MODEL>/... ONLY when the requesting
device is confirmed to be running an eligible baseline firmware:
  - S26:
      * Official stock 6.0.0 (build 2273), 6.0.1 (build 2279), or 6.0.2 (build 2282), OR
      * Existing custom 6.0.x firmware (-custom / inner build 2272, 2278, or 2281)
  - R30 / X30 / R26II / X26III / DR80 (mapped to firmware/GDAC):
      * Official stock 5.1.0 (build 2267), OR
      * Existing custom 5.1.0 firmware (-custom / inner build 2266)
  - DR70 (mapped to firmware/DR70):
      * Official stock 5.1.0 (build 1000 or 2267), OR
      * Existing custom 5.1.0 firmware (-custom / inner build 999 or 2266)

If a device on an older untested firmware (e.g. 4.x, DAC 5.0.x, or S26 5.1.x)
checks for updates:
  - /firmware/<MODEL>/build, /kernel_version, and /musicapps_version return "0\\n"
    so firmware_check.sh evaluates hasUpgrade=false and hides the custom update
    option cleanly in the device Web UI.
  - /firmware/<MODEL>/install.tar.gz and /rootfs.tar.gz return HTTP 403 Forbidden.
"""

from __future__ import annotations

import concurrent.futures
import ipaddress
import json
import mimetypes
import os
import re
import shutil
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


@dataclass(frozen=True)
class BaselineRule:
    folder: str
    required_versions: tuple[str, ...]
    allowed_stock_builds: frozenset[str]
    allowed_custom_builds: frozenset[str]
    human_requirement: str


MODEL_RULES: dict[str, BaselineRule] = {
    "S26": BaselineRule(
        folder="S26",
        required_versions=("6.0.0", "6.0.1", "6.0.2"),
        allowed_stock_builds=frozenset({"2273", "2279", "2282"}),
        allowed_custom_builds=frozenset({"2272", "2278", "2281"}),
        human_requirement="official 6.0.0 (2273), 6.0.1 (2279), 6.0.2 (2282), or existing 6.0.x-custom",
    ),
    "R30": BaselineRule(
        folder="GDAC",
        required_versions=("5.1.0",),
        allowed_stock_builds=frozenset({"2267"}),
        allowed_custom_builds=frozenset({"2266"}),
        human_requirement="official 5.1.0 (build 2267) or existing 5.1.0-custom",
    ),
    "X30": BaselineRule(
        folder="GDAC",
        required_versions=("5.1.0",),
        allowed_stock_builds=frozenset({"2267"}),
        allowed_custom_builds=frozenset({"2266"}),
        human_requirement="official 5.1.0 (build 2267) or existing 5.1.0-custom",
    ),
    "R26II": BaselineRule(
        folder="GDAC",
        required_versions=("5.1.0",),
        allowed_stock_builds=frozenset({"2267"}),
        allowed_custom_builds=frozenset({"2266"}),
        human_requirement="official 5.1.0 (build 2267) or existing 5.1.0-custom",
    ),
    "X26III": BaselineRule(
        folder="GDAC",
        required_versions=("5.1.0",),
        allowed_stock_builds=frozenset({"2267"}),
        allowed_custom_builds=frozenset({"2266"}),
        human_requirement="official 5.1.0 (build 2267) or existing 5.1.0-custom",
    ),
    "DR80": BaselineRule(
        folder="GDAC",
        required_versions=("5.1.0",),
        allowed_stock_builds=frozenset({"2267"}),
        allowed_custom_builds=frozenset({"2266"}),
        human_requirement="official 5.1.0 (build 2267) or existing 5.1.0-custom",
    ),
    "DR70": BaselineRule(
        folder="DR70",
        required_versions=("5.1.0",),
        allowed_stock_builds=frozenset({"1000", "2267"}),
        allowed_custom_builds=frozenset({"999", "2266"}),
        human_requirement="official 5.1.0 (build 1000) or existing 5.1.0-custom",
    ),
}

DECISION_FILES = {"build", "kernel_version", "musicapps_version"}
PROTECTED_ARCHIVES = {
    "install.tar.gz",
    "install.tar.gz.sha512",
    "rootfs.tar.gz",
    "rootfs.tar.gz.sha512",
    "kernel.tar.gz",
    "kernel.tar.gz.sha512",
    "musicapps.tar.gz",
    "musicapps.tar.gz.sha512",
}


def evaluate_baseline(model: str, version_str: str, build_str: str | None = None) -> tuple[bool, str]:
    """Check whether (version_str, build_str) satisfies the baseline rule for model."""
    rule = MODEL_RULES.get(model)
    if not rule:
        return False, f"Unknown model '{model}'"

    ver = (version_str or "").strip()
    builds = re.findall(r"\bbuild\s+(\d+)\b", ver, flags=re.IGNORECASE)
    effective_build = (build_str or "").strip() or (builds[-1] if builds else "")

    if not any(rv in ver for rv in rule.required_versions):
        return (
            False,
            f"{model} reports '{ver}' (build '{effective_build or '?'}'); requires {rule.human_requirement}",
        )

    is_custom = ("-custom" in ver.lower()) or (effective_build in rule.allowed_custom_builds)
    is_stock_exact = effective_build in rule.allowed_stock_builds

    if is_stock_exact or is_custom:
        kind = "custom" if is_custom else "official stock"
        return True, f"{model} eligible ({kind}: '{ver}', build='{effective_build}')"

    return (
        False,
        f"{model} reports build '{effective_build or '?'}' ('{ver}'); requires {rule.human_requirement}",
    )


def probe_device_model_get(ip: str, timeout: float = 0.6) -> dict[str, str] | None:
    """Query CelMusperOS 5.x/6.x /celmusper/sbin/init/model_get.sh over HTTP."""
    url = f"http://{ip}/api/action?action=/celmusper/sbin/init/model_get.sh"
    req = urllib.request.Request(url, headers={"User-Agent": "gus-ota-precheck/1.0"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            if resp.status != 200:
                return None
            raw = resp.read(16384).decode("utf-8", "replace")
        obj = json.loads(raw)
        if isinstance(obj, dict) and obj.get("modelName") and obj.get("version"):
            return {
                "ip": ip,
                "modelName": str(obj["modelName"]).strip(),
                "version": str(obj["version"]).strip(),
            }
    except Exception:
        return None
    return None


class SubnetDiscoveryCache:
    """Caches /24 LAN device probes for 10 minutes when running behind Docker Desktop NAT."""

    def __init__(self, ota_host_ip: str, explicit_device_ip: str) -> None:
        self.ota_host_ip = ota_host_ip.strip()
        self.explicit_device_ip = explicit_device_ip.strip()
        self._lock = threading.Lock()
        self._cache_at = 0.0
        self._cached_devices: list[dict[str, str]] = []
        self.last_decision: dict[str, object] = {}

    def _same_subnet24(self, ip_a: str, ip_b: str) -> bool:
        try:
            net = ipaddress.ip_network(f"{ip_a}/24", strict=False)
            return ipaddress.ip_address(ip_b) in net
        except ValueError:
            return False

    def _scan_subnet24(self) -> list[dict[str, str]]:
        now = time.monotonic()
        with self._lock:
            if self._cached_devices and (now - self._cache_at) < 600.0:
                return list(self._cached_devices)

        try:
            net = ipaddress.ip_network(f"{self.ota_host_ip}/24", strict=False)
        except ValueError:
            return []

        candidates = [
            str(ip) for ip in net.hosts() if str(ip) != self.ota_host_ip
        ]
        found: list[dict[str, str]] = []
        with concurrent.futures.ThreadPoolExecutor(max_workers=48) as pool:
            futures = [pool.submit(probe_device_model_get, ip, 1.2) for ip in candidates]
            for fut in concurrent.futures.as_completed(futures):
                res = fut.result()
                if res is not None:
                    found.append(res)

        with self._lock:
            self._cached_devices = found
            self._cache_at = time.monotonic()
        return list(found)

    def verify_requester(
        self,
        model: str,
        client_ip: str,
        hdr_version: str,
        hdr_build: str,
    ) -> tuple[bool, str]:
        # 1. Self-identifying headers sent by custom firmware's firmware_check.sh
        if hdr_version:
            ok, detail = evaluate_baseline(model, hdr_version, hdr_build)
            self._record(model, client_ip, "custom-headers", ok, detail)
            return ok, detail

        # 2. Explicit DEVICE_IP configured in docker-compose environment
        if self.explicit_device_ip:
            info = probe_device_model_get(self.explicit_device_ip, timeout=1.5)
            if not info:
                detail = (
                    f"Could not query model_get.sh on DEVICE_IP={self.explicit_device_ip} "
                    "(device offline or running legacy 4.x firmware)"
                )
                self._record(model, self.explicit_device_ip, "explicit-device-ip", False, detail)
                return False, detail
            if info["modelName"] != model:
                detail = (
                    f"DEVICE_IP={self.explicit_device_ip} is model '{info['modelName']}', "
                    f"not '{model}'"
                )
                self._record(model, self.explicit_device_ip, "explicit-device-ip", False, detail)
                return False, detail
            ok, detail = evaluate_baseline(model, info["version"])
            self._record(model, self.explicit_device_ip, "explicit-device-ip", ok, detail)
            return ok, detail

        # 3. Direct LAN client IP (Linux Docker / non-NAT bridge)
        if client_ip and not client_ip.startswith("127."):
            if not self.ota_host_ip or self._same_subnet24(self.ota_host_ip, client_ip):
                info = probe_device_model_get(client_ip, timeout=1.2)
                if info and info["modelName"] == model:
                    ok, detail = evaluate_baseline(model, info["version"])
                    self._record(model, client_ip, "direct-client-ip", ok, detail)
                    return ok, detail

        # 4. Docker Desktop NAT fallback (macOS / Windows): discover matching model on OTA_HOST_IP/24
        if not self.ota_host_ip:
            detail = "Cannot verify baseline firmware: OTA_HOST_IP and DEVICE_IP are both unset"
            self._record(model, client_ip, "nat-no-subnet", False, detail)
            return False, detail

        matches = [d for d in self._scan_subnet24() if d["modelName"] == model]
        if not matches:
            detail = (
                f"No {model} device responded to 5.x/6.x model_get.sh on {self.ota_host_ip}/24 "
                "(if your device is on another subnet, set DEVICE_IP=<device_ip>; legacy 4.x is blocked)"
            )
            self._record(model, client_ip, "subnet-scan", False, detail)
            return False, detail

        results = [(d["ip"], *evaluate_baseline(model, d["version"])) for d in matches]
        ineligible = [(ip, msg) for ip, ok, msg in results if not ok]
        if ineligible:
            bad_summary = "; ".join(f"{ip}: {msg}" for ip, msg in ineligible)
            if len(results) > 1:
                detail = (
                    f"Multiple {model} devices found on {self.ota_host_ip}/24 including unsupported baseline "
                    f"({bad_summary}); set DEVICE_IP=<eligible_device_ip> to target a specific unit"
                )
            else:
                detail = f"Blocked unsafe upgrade ({bad_summary})"
            self._record(model, ineligible[0][0], "subnet-scan", False, detail)
            return False, detail

        ips = ", ".join(ip for ip, _, _ in results)
        detail = f"{results[0][2]} [verified at {ips}]"
        self._record(model, ips, "subnet-scan", True, detail)
        return True, detail

    def _record(self, model: str, ip: str, method: str, allowed: bool, detail: str) -> None:
        tag = "ALLOW" if allowed else "BLOCK"
        print(f"[OTA SAFEGUARD:{tag}] model={model} src={ip} via={method} -> {detail}", flush=True)
        self.last_decision = {
            "model": model,
            "source": ip,
            "method": method,
            "allowed": allowed,
            "detail": detail,
            "timestamp": int(time.time()),
        }


class OtaRequestHandler(BaseHTTPRequestHandler):
    server_version = "GusCustomOTA/1.0"

    @property
    def root_dir(self) -> Path:
        return self.server.firmware_root  # type: ignore[attr-defined]

    @property
    def verifier(self) -> SubnetDiscoveryCache:
        return self.server.verifier  # type: ignore[attr-defined]

    def do_HEAD(self) -> None:
        self._handle(send_body=False)

    def do_GET(self) -> None:
        self._handle(send_body=True)

    def _send_bytes(self, status: int, body: bytes, content_type: str, send_body: bool) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        if send_body:
            self.wfile.write(body)

    def _handle(self, send_body: bool) -> None:
        parsed = urllib.parse.urlsplit(self.path)
        clean_path = re.sub(r"/+", "/", parsed.path)
        query = urllib.parse.parse_qs(parsed.query)

        if clean_path in ("/", "/health"):
            payload = json.dumps(
                {
                    "status": "ok",
                    "ota_host_ip": self.verifier.ota_host_ip,
                    "explicit_device_ip": self.verifier.explicit_device_ip or None,
                    "available_folders": sorted(
                        p.name for p in self.root_dir.iterdir() if p.is_dir()
                    )
                    if self.root_dir.is_dir()
                    else [],
                    "last_precheck": self.verifier.last_decision or None,
                },
                indent=2,
            ).encode("utf-8") + b"\n"
            self._send_bytes(200, payload, "application/json; charset=utf-8", send_body)
            return

        m = re.match(r"^/firmware/([A-Za-z0-9_-]+)/([A-Za-z0-9_.-]+)$", clean_path)
        if not m:
            self._send_bytes(404, b"Not Found\n", "text/plain; charset=utf-8", send_body)
            return

        model, filename = m.group(1), m.group(2)
        rule = MODEL_RULES.get(model)
        if not rule:
            self._send_bytes(404, b"Unsupported model\n", "text/plain; charset=utf-8", send_body)
            return

        target_file = (self.root_dir / rule.folder / filename).resolve()
        folder_root = (self.root_dir / rule.folder).resolve()
        if not str(target_file).startswith(str(folder_root) + os.sep) or not target_file.is_file():
            self._send_bytes(404, b"Not Found\n", "text/plain; charset=utf-8", send_body)
            return

        is_selftest = query.get("selftest", [""])[0] == "1"
        if not is_selftest and (filename in DECISION_FILES or filename in PROTECTED_ARCHIVES):
            hdr_ver = self.headers.get("X-Cel-Version", "").strip()
            hdr_bld = self.headers.get("X-Cel-Build", "").strip()
            allowed, reason = self.verifier.verify_requester(
                model=model,
                client_ip=self.client_address[0],
                hdr_version=hdr_ver,
                hdr_build=hdr_bld,
            )
            if not allowed:
                if filename in DECISION_FILES:
                    # Return "0" so stock firmware_check.sh computes hasUpgrade=false (hides update in UI)
                    self._send_bytes(200, b"0\n", "text/plain; charset=utf-8", send_body)
                    return
                msg = f"OTA Safeguard Blocked: {reason}\n".encode("utf-8")
                self._send_bytes(403, msg, "text/plain; charset=utf-8", send_body)
                return

        ctype, _ = mimetypes.guess_type(str(target_file))
        st = target_file.stat()
        self.send_response(200)
        self.send_header("Content-Type", ctype or "application/octet-stream")
        self.send_header("Content-Length", str(st.st_size))
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        if send_body:
            with target_file.open("rb") as f:
                shutil.copyfileobj(f, self.wfile, length=256 * 1024)


def run_server(firmware_root: Path, host: str = "0.0.0.0", port: int = 80) -> None:
    ota_host_ip = os.environ.get("OTA_HOST_IP", "")
    device_ip = os.environ.get("DEVICE_IP", "")
    httpd = ThreadingHTTPServer((host, port), OtaRequestHandler)
    httpd.firmware_root = firmware_root.resolve()  # type: ignore[attr-defined]
    httpd.verifier = SubnetDiscoveryCache(ota_host_ip=ota_host_ip, explicit_device_ip=device_ip)  # type: ignore[attr-defined]
    print(
        f"[OTA SERVER] Listening on {host}:{port} root={httpd.firmware_root} "
        f"OTA_HOST_IP={ota_host_ip or '(unset)'} DEVICE_IP={device_ip or '(auto)'}",
        flush=True,
    )
    httpd.serve_forever()


if __name__ == "__main__":
    fw_dir = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("/srv/firmware")
    listen_port = int(sys.argv[2]) if len(sys.argv) > 2 else int(os.environ.get("OTA_PORT", "80"))
    run_server(fw_dir, port=listen_port)
