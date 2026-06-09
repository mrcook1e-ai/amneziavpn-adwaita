"""Decode/encode AmneziaVPN `vpn://` URLs and the editable profile model.

Mirrors the encoder in `amneziawg-panel/internal/awg/amneziavpn.go`.
Pipeline: JSON -> qCompress (4-byte BE length + zlib) -> base64url (no padding).
"""
from __future__ import annotations

import base64
import ipaddress
import json
import re
import struct
import zlib
from dataclasses import dataclass, field
from typing import Literal


SplitMode = Literal["all", "whitelist", "blacklist"]

CONF_DIR = "/etc/amnezia/amneziawg"


@dataclass
class BuildResult:
    """Result of build_conf: the WireGuard conf text plus optional helper scripts."""
    conf: str
    postup: str = ""    # bash script written to .{iface}-postup.sh by helper
    postdown: str = ""  # bash script written to .{iface}-postdown.sh by helper


@dataclass
class Profile:
    # ---- core (from vpn:// or first import) ----
    name: str
    host: str
    port: int
    dns: tuple[str, str]
    conf: str          # raw .conf as shipped by the server (preserved verbatim)
    raw: dict = field(default_factory=dict)  # full root JSON

    # ---- user overrides ----
    mtu: int = 0                          # 0 = inherit from conf, otherwise force
    persistent_keepalive: int = 0         # 0 = off
    jc: int | None = None                 # None = inherit
    jmin: int | None = None
    jmax: int | None = None
    s1: int | None = None
    s2: int | None = None
    h1: int | None = None
    h2: int | None = None
    h3: int | None = None
    h4: int | None = None

    # ---- routing / split tunnel ----
    split_mode: SplitMode = "all"
    split_list: str = ""                  # newline-separated CIDR/IP, # comments

    def host_port(self) -> str:
        return f"{self.host}:{self.port}"


# ===== decoder =====
def decode(url: str) -> Profile:
    payload = url.removeprefix("vpn://")
    raw = base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4))
    struct.unpack(">I", raw[:4])
    root = json.loads(zlib.decompress(raw[4:]))

    awg = root["containers"][0]["awg"]
    last = awg["last_config"]
    if isinstance(last, str):
        last = json.loads(last)

    return Profile(
        name=root.get("description") or root.get("hostName", "amnezia"),
        host=root.get("hostName", ""),
        port=int(last.get("port", awg.get("port", 51820))),
        dns=(root.get("dns1") or "1.1.1.1", root.get("dns2") or ""),
        conf=last["config"],
        raw=root,
    )


def encode(root: dict) -> str:
    body = json.dumps(root, separators=(",", ":")).encode()
    prefix = struct.pack(">I", len(body))
    compressed = zlib.compress(body, level=9)
    return "vpn://" + base64.urlsafe_b64encode(prefix + compressed).rstrip(b"=").decode()


# ===== conf transformations =====
_DNS = re.compile(r"^\s*DNS\s*=.*$", re.MULTILINE)
_MTU = re.compile(r"^\s*MTU\s*=.*$", re.MULTILINE)
_KEEP = re.compile(r"^\s*PersistentKeepalive\s*=.*$", re.MULTILINE)
_ALLOWED = re.compile(r"^\s*AllowedIPs\s*=.*$", re.MULTILINE)
_OBF_LINE = re.compile(r"^\s*(Jc|Jmin|Jmax|S1|S2|H1|H2|H3|H4)\s*=.*$", re.MULTILINE)
_POSTUP = re.compile(r"^\s*PostUp\s*=.*$", re.MULTILINE)
_POSTDOWN = re.compile(r"^\s*PostDown\s*=.*$", re.MULTILINE)
_TABLE = re.compile(r"^\s*Table\s*=.*$", re.MULTILINE)


def _set_iface_field(conf: str, pattern: re.Pattern, line: str) -> str:
    if pattern.search(conf):
        return pattern.sub(line, conf, count=1)
    return conf.replace("[Interface]", f"[Interface]\n{line}", 1)


def _set_peer_field(conf: str, pattern: re.Pattern, line: str) -> str:
    if pattern.search(conf):
        return pattern.sub(line, conf, count=1)
    return conf.replace("[Peer]", f"[Peer]\n{line}", 1)


def _set_allowed_ips(conf: str, cidrs: list[str], chunk: int = 50) -> str:
    """Replace AllowedIPs in [Peer] with chunked multi-line entries.

    awg-quick reads conf with a fixed C buffer (~4 KB per line).
    WireGuard accumulates multiple AllowedIPs lines per peer — safe to split.
    """
    conf = _ALLOWED.sub("", conf)
    lines = []
    for i in range(0, len(cidrs), chunk):
        lines.append("AllowedIPs = " + ", ".join(cidrs[i:i + chunk]))
    block = "\n".join(lines)
    return conf.replace("[Peer]", f"[Peer]\n{block}", 1)


def _build_iprules_scripts(cidrs: list[str]) -> tuple[str, str]:
    """PostUp/PostDown for blacklist mode using ip -batch.

    Uses a single ip process per address family instead of one subprocess per
    CIDR — 10 000 CIDRs run in ~1 s instead of ~100 s.
    """
    v4: list[str] = []
    v6: list[str] = []
    for cidr in cidrs:
        try:
            net = ipaddress.ip_network(cidr, strict=False)
            (v6 if net.version == 6 else v4).append(cidr)
        except ValueError:
            v4.append(cidr)

    def _batch(ver: str, rules: list[str], op: str) -> str:
        if not rules:
            return ""
        body = "\n".join(f"rule {op} to {c} lookup main priority 50" for c in rules)
        return f"ip -{ver} -batch - 2>/dev/null << 'AMZEOF'\n{body}\nAMZEOF\n"

    postup = (
        "#!/bin/bash\n"
        "# amneziette blacklist: route listed CIDRs direct (bypass VPN)\n"
        + _batch("4", v4, "add") + _batch("6", v6, "add")
    )
    postdown = (
        "#!/bin/bash\n"
        "# amneziette blacklist: remove direct-routing rules\n"
        + _batch("4", v4, "del") + _batch("6", v6, "del")
    )
    return postup, postdown


def _build_whitelist_scripts(cidrs: list[str], server_host: str, iface: str) -> tuple[str, str]:
    """PostUp/PostDown for whitelist mode via batch ip route commands.

    With Table=off awg-quick skips its own routing table setup; PostUp adds
    explicit routes only for the listed CIDRs through the VPN interface.
    This avoids loading thousands of entries into the WireGuard kernel trie.
    """
    v4: list[str] = []
    v6: list[str] = []
    for cidr in cidrs:
        try:
            net = ipaddress.ip_network(cidr, strict=False)
            (v6 if net.version == 6 else v4).append(cidr)
        except ValueError:
            v4.append(cidr)

    try:
        ver = ipaddress.ip_address(server_host).version
        pfx = "128" if ver == 6 else "32"
        bypass_add = (
            f"GW=$(ip -{ver} route show default 2>/dev/null | awk 'NR==1{{print $3}}')\n"
            f'[ -n "$GW" ] && ip -{ver} route add {server_host}/{pfx} via "$GW" 2>/dev/null || true\n'
        )
        bypass_del = f"ip -{ver} route del {server_host}/{pfx} 2>/dev/null || true\n"
    except ValueError:
        bypass_add = bypass_del = ""

    def _batch(ver: str, routes: list[str], op: str) -> str:
        if not routes:
            return ""
        body = "\n".join(f"route {op} {c} dev {iface}" for c in routes)
        return f"ip -{ver} -batch - 2>/dev/null << 'AMZEOF'\n{body}\nAMZEOF\n"

    postup = (
        "#!/bin/bash\n"
        "# amneziette whitelist: route listed CIDRs through VPN\n"
        + bypass_add
        + _batch("4", v4, "add") + _batch("6", v6, "add")
    )
    postdown = (
        "#!/bin/bash\n"
        "# amneziette whitelist: remove VPN routes\n"
        + bypass_del
        + _batch("4", v4, "del") + _batch("6", v6, "del")
    )
    return postup, postdown


def _parse_iplist(text: str) -> list[str]:
    out = []
    for raw in (text or "").splitlines():
        s = raw.split("#", 1)[0].strip()
        if not s:
            continue
        out.append(s if "/" in s else f"{s}/32")
    return out


def build_conf(p: Profile, iface: str = "awg0") -> BuildResult:
    """Apply all profile overrides onto the raw .conf and return a BuildResult.

    For blacklist mode the result also contains postup/postdown bash scripts
    that the helper will install alongside the conf.  These scripts use
    ip policy-routing rules (priority 50) to bypass the VPN for blacklisted
    CIDRs — no AllowedIPs complement needed, so the kernel route table stays
    small and the laptop stays cool.
    """
    conf = p.conf

    # ---- DNS ----
    dns = ", ".join(s for s in (p.dns[0], p.dns[1]) if s)
    if dns:
        conf = _set_iface_field(conf, _DNS, f"DNS = {dns}")
    else:
        conf = _DNS.sub("", conf)

    # ---- MTU ----
    if p.mtu > 0:
        conf = _set_iface_field(conf, _MTU, f"MTU = {p.mtu}")

    # ---- Obfuscation (AmneziaWG fields live in [Interface]) ----
    obf = {"Jc": p.jc, "Jmin": p.jmin, "Jmax": p.jmax,
           "S1": p.s1, "S2": p.s2,
           "H1": p.h1, "H2": p.h2, "H3": p.h3, "H4": p.h4}
    for key, val in obf.items():
        if val is None:
            continue
        line = f"{key} = {val}"
        per_key = re.compile(rf"^\s*{key}\s*=.*$", re.MULTILINE)
        conf = _set_iface_field(conf, per_key, line)

    # ---- PersistentKeepalive (peer field) ----
    if p.persistent_keepalive > 0:
        conf = _set_peer_field(conf, _KEEP, f"PersistentKeepalive = {p.persistent_keepalive}")

    # ---- Split tunneling ----
    cidrs = _parse_iplist(p.split_list)
    postup = ""
    postdown = ""

    if p.split_mode == "whitelist" and cidrs:
        # Table=off + ip route batch: awg-quick skips its routing table;
        # PostUp adds explicit routes only for whitelisted CIDRs. This avoids
        # loading all CIDRs into the WireGuard kernel trie (slow / OOM risk).
        dns_ips = [s for s in (p.dns[0], p.dns[1]) if s]
        extra = [f"{ip}/32" for ip in dns_ips
                 if ip and f"{ip}/32" not in cidrs and ip not in cidrs]
        conf = _POSTUP.sub("", conf)
        conf = _POSTDOWN.sub("", conf)
        conf = _set_allowed_ips(conf, ["0.0.0.0/0", "::/0"])
        conf = _set_iface_field(conf, _TABLE, "Table = off")
        up_path   = f"{CONF_DIR}/.{iface}-postup.sh"
        down_path = f"{CONF_DIR}/.{iface}-postdown.sh"
        conf = _set_iface_field(conf, _POSTUP,   f"PostUp   = {up_path}")
        conf = _set_iface_field(conf, _POSTDOWN,  f"PostDown = {down_path}")
        postup, postdown = _build_whitelist_scripts(cidrs + extra, p.host, iface)

    elif p.split_mode == "blacklist" and cidrs:
        # Full tunnel in AllowedIPs (just 2 entries → no route table flood).
        # ip policy-routing rules (priority 50) route blacklisted CIDRs direct.
        # Rules are added/removed by PostUp/PostDown scripts written by the helper.
        conf = _POSTUP.sub("", conf)
        conf = _POSTDOWN.sub("", conf)
        conf = _set_allowed_ips(conf, ["0.0.0.0/0", "::/0"])
        up_path   = f"{CONF_DIR}/.{iface}-postup.sh"
        down_path = f"{CONF_DIR}/.{iface}-postdown.sh"
        conf = _set_iface_field(conf, _POSTUP,   f"PostUp   = {up_path}")
        conf = _set_iface_field(conf, _POSTDOWN,  f"PostDown = {down_path}")
        postup, postdown = _build_iprules_scripts(cidrs)

    else:
        # "all" mode — leave AllowedIPs as is; remove any leftover scripts
        conf = _POSTUP.sub("", conf)
        conf = _POSTDOWN.sub("", conf)
        conf = _TABLE.sub("", conf)

    # squeeze blank lines that may have accumulated
    conf = re.sub(r"\n{3,}", "\n\n", conf).strip() + "\n"
    return BuildResult(conf=conf, postup=postup, postdown=postdown)


# Back-compat thin wrapper
def effective_conf(p: Profile) -> str:
    return build_conf(p).conf


# ===== conf field parser (for read-only display) =====
def parse_conf_fields(conf: str) -> dict[str, str]:
    """Return a flat dict of key→value from a WireGuard .conf.

    Sections are prefixed: Interface.* and Peer.*.
    Unknown/blank lines are skipped.
    """
    result: dict[str, str] = {}
    section = ""
    for raw in conf.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1]
            continue
        if "=" in line:
            k, _, v = line.partition("=")
            result[f"{section}.{k.strip()}"] = v.strip()
    return result
