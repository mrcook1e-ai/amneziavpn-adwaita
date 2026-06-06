"""Decode/encode AmneziaVPN `vpn://` URLs.

Mirrors the encoder in `amneziawg-panel/internal/awg/amneziavpn.go`.
Pipeline: JSON -> qCompress (4-byte BE length + zlib) -> base64url (no padding).
"""
from __future__ import annotations

import base64
import json
import re
import struct
import zlib
from dataclasses import dataclass


@dataclass
class Profile:
    name: str
    host: str
    port: int
    dns: tuple[str, str]
    conf: str          # ready-to-use AmneziaWG .conf text
    raw: dict          # full decoded JSON for debugging / re-encode


def decode(url: str) -> Profile:
    payload = url.removeprefix("vpn://")
    raw = base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4))
    # Qt qCompress prefix: 4-byte big-endian length of uncompressed data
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


_DNS_LINE = re.compile(r"^DNS\s*=.*$", re.MULTILINE)


def apply_dns(conf_text: str, servers: list[str]) -> str:
    """Replace the DNS line in a wg-style conf with the given servers (comma-separated)."""
    servers = [s.strip() for s in servers if s and s.strip()]
    if not servers:
        return _DNS_LINE.sub("", conf_text)
    line = "DNS = " + ", ".join(servers)
    if _DNS_LINE.search(conf_text):
        return _DNS_LINE.sub(line, conf_text, count=1)
    # no DNS line yet — insert after [Interface] header
    return conf_text.replace("[Interface]", f"[Interface]\n{line}", 1)


def effective_conf(p: "Profile") -> str:
    """Apply profile.dns (both primary and secondary) onto the embedded .conf."""
    dns1, dns2 = p.dns
    return apply_dns(p.conf, [dns1, dns2])
