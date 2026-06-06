"""AmneziaWG obfuscation parameter generator.

Port of AmneziaWG-Architect's generator.ts (Phase 1 — no host pools / protocol
mimics). Provides:

  - low-level utils: rnd, rh, hex_pad, r_range, split_pad, calc_padding
  - Browser Fingerprint (BFP) packet-size tables
  - mk_entropy(): single CPS pattern that does not depend on host pools
  - gen_cfg(): main entry — H1-H4, S1-S4, Jc/Jmin/Jmax, I1-I5 with all
    protocol validation rules baked in.

CPS DSL: I1-I5 are strings of bracket-tags consumed by amneziawg-go / kernel
module:
  <b 0xHEX>  binary block
  <r N>      N bytes random padding (max 1000 per tag — use split_pad)
  <rc N>     N bytes "host-like" ASCII padding
  <rd N>     N bytes random different padding
  <c>        4-byte counter (network byte order)
  <t>        4-byte unix timestamp (network byte order)
"""
from __future__ import annotations

import random
from dataclasses import dataclass
from typing import Literal

AwgVersion = Literal["1.0", "1.5", "2.0"]
Intensity = Literal["low", "medium", "high"]
BrowserProfile = Literal[
    "", "chrome", "edge", "firefox", "safari", "yandex_desktop", "yandex_mobile",
]
BfpSlot = Literal["qi", "q0", "h3", "tls", "nx", "dtls"]


# ── Browser Fingerprint tables ──────────────────────────────────────────────
# UDP payload size ranges [min, max] for each protocol slot, per browser.
# Sourced from RFC 9000 §14.1 + Chromium quiche + empirical capture.
BFP: dict[str, dict[str, tuple[int, int]]] = {
    "chrome": {
        "qi": (1250, 1250), "q0": (1250, 1350), "h3": (1250, 1350),
        "tls": (512, 800), "nx": (1200, 1250), "dtls": (1100, 1200),
    },
    "edge": {
        "qi": (1250, 1250), "q0": (1250, 1350), "h3": (1250, 1350),
        "tls": (512, 800), "nx": (1200, 1250), "dtls": (1100, 1200),
    },
    "firefox": {
        "qi": (1200, 1252), "q0": (1200, 1300), "h3": (1200, 1350),
        "tls": (512, 700), "nx": (1200, 1250), "dtls": (1050, 1200),
    },
    "safari": {
        "qi": (1250, 1252), "q0": (1250, 1300), "h3": (1250, 1350),
        "tls": (512, 750), "nx": (1200, 1250), "dtls": (1100, 1200),
    },
    "yandex_desktop": {
        "qi": (1250, 1250), "q0": (1250, 1350), "h3": (1350, 1350),
        "tls": (512, 800), "nx": (1200, 1250), "dtls": (1100, 1200),
    },
    "yandex_mobile": {
        "qi": (1232, 1232), "q0": (1250, 1350), "h3": (1350, 1350),
        "tls": (512, 800), "nx": (1200, 1250), "dtls": (1100, 1200),
    },
}


# ── Low-level utils ─────────────────────────────────────────────────────────

def rnd(a: int, b: int) -> int:
    """Random int from [a, b] inclusive."""
    return random.randint(a, b)


def rh(n_bytes: int) -> str:
    """N bytes of random hex — always n*2 chars (even length)."""
    n = max(0, int(n_bytes))
    return "".join(f"{random.randint(0, 255):02x}" for _ in range(n))


def hex_pad(value: int, byte_len: int) -> str:
    """Number → hex of exactly byte_len bytes (byte_len*2 chars)."""
    h = format(int(value), "x")
    while len(h) < byte_len * 2:
        h = "0" + h
    return h[-(byte_len * 2):]


def r_range(base: int, spread: int = 500_000) -> str:
    """Generate a "start-end" string for H1-H4 in AWG 2.0."""
    s = base + rnd(0, spread)
    return f"{s}-{s + rnd(1000, 50_000)}"


def split_pad(n: int, tag: str = "r") -> str:
    """Split N bytes padding into <tag N> chunks, max 1000 bytes per tag."""
    n = max(0, int(n))
    if n == 0:
        return ""
    out = ""
    while n > 1000:
        out += f"<{tag} 1000>"
        n -= 1000
    out += f"<{tag} {n}>"
    return out


def tag_overhead(use_c: bool, use_t: bool) -> int:
    """Combined byte weight of <c> (4B counter) and <t> (4B timestamp)."""
    return (4 if use_c else 0) + (4 if use_t else 0)


def calc_padding(
    header_b: int,
    extra_b: int,
    fp_range: tuple[int, int] | None,
    iv: int,
    mtu: int,
) -> int:
    """Compute padding bytes to fill packet to fp_range or fall back to iv."""
    max_pad = max(0, mtu - header_b - extra_b)
    if fp_range is None:
        return min(rnd(20, 80) * iv, 500, max_pad)
    occupied = header_b + extra_b
    cmin = min(fp_range[0], mtu)
    cmax = min(fp_range[1], mtu)
    needed = max(0, cmin - occupied)
    jitter = max(0, min(cmax - cmin, cmax - occupied - needed, 20))
    pad = needed + (rnd(0, jitter) if jitter > 0 else 0)
    return min(pad, max_pad)


def align_to_128(n: int) -> int:
    """Align to next multiple of 128 (Chrome TLS ClientHello padding ext)."""
    return ((n + 127) // 128) * 128


# ── CPS tag flags (defaults) ────────────────────────────────────────────────

@dataclass
class TagFlags:
    """Which CPS tags to include in generated I1-I5. Defaults match the
    Architect's "all tags on" preset, which is what most users want."""
    use_c: bool = True
    use_t: bool = True
    use_r: bool = True
    use_rc: bool = True
    use_rd: bool = True


# ── Entropy CPS pattern ─────────────────────────────────────────────────────

_ENTROPY_PATTERNS = [
    "{b}{r}{t}{rc}{c}{rd}",
    "{c}{t}{b}{r}{rc}{rd}",
    "{rc}{b}{r}{c}{t}{rd}",
    "{t}{r}{c}{rc}{b}{rd}",
    "{r}{rc}{b}{t}{c}{rd}",
    "{b2}{t}{r}{b}{rc}{c}{rd}",
    "{rd}{b}{rc}{r}{t}{c}{b2}",
    "{c}{b}{b2}{t}{rc}{r}{rd}",
]


def mk_entropy(idx: int, iv: int, mtu: int, flags: TagFlags) -> str:
    """Single entropy CPS packet — bimodal size distribution (60% small
    ACK-like 4-20B, 40% large DATA-like 200-500B). No host pool required."""
    is_big = rnd(1, 10) > 6
    base_len = rnd(200, 500) if is_big else rnd(4, 20)
    r_cap = 500 if is_big else 60
    r_len = min(
        base_len * iv,
        r_cap,
        max(0, mtu - 20 - tag_overhead(flags.use_c, flags.use_t)),
    )
    rc_len = rnd(4, 12)
    rd_len = rnd(4, 8)

    c = "<c>" if flags.use_c else ""
    t = "<t>" if flags.use_t else ""
    r = split_pad(r_len) if flags.use_r else ""
    rc = f"<rc {rc_len}>" if flags.use_rc else ""
    rd = f"<rd {rd_len}>" if flags.use_rd else ""
    b = f"<b 0x{rh(rnd(4, 8 * iv))}>" if iv >= 2 else ""
    b2 = f"<b 0x{rh(rnd(2, 4))}>" if iv >= 3 else ""

    pat = _ENTROPY_PATTERNS[(idx + rnd(0, len(_ENTROPY_PATTERNS) - 1))
                            % len(_ENTROPY_PATTERNS)]
    result = pat.format(b=b, b2=b2, r=r, rc=rc, rd=rd, c=c, t=t)
    return result or "<r 10>"


# ── Main config generator ───────────────────────────────────────────────────

@dataclass
class AwgParams:
    """Generated AmneziaWG obfuscation parameters."""
    version: AwgVersion
    # H1-H4 — ranges for AWG 2.0 ("start-end"), single ints for 1.x
    h1: str
    h2: str
    h3: str
    h4: str
    h1s: int
    h2s: int
    h3s: int
    h4s: int
    # Packet-size prefixes
    s1: int
    s2: int
    s3: int
    s4: int
    # Junk train
    jc: int
    jmin: int
    jmax: int
    # CPS chain (empty strings for AWG 1.0)
    i1: str
    i2: str
    i3: str
    i4: str
    i5: str


_JMIN_RANGES: dict[str, tuple[int, int]] = {
    "low": (64, 256), "medium": (128, 512), "high": (256, 768),
}
_JMAX_RANGES: dict[str, tuple[int, int]] = {
    "low": (256, 512), "medium": (512, 1024), "high": (768, 1280),
}


def gen_cfg(
    version: AwgVersion = "2.0",
    intensity: Intensity = "medium",
    mtu: int = 1280,
    junk_level: int = 5,
    router_mode: bool = False,
    extreme: bool = False,
    flags: TagFlags | None = None,
) -> AwgParams:
    """Generate a fresh set of AmneziaWG obfuscation parameters.

    Validation rules enforced:
      S1 + 56 ≠ S2, S1 + 56 ≠ S3, S2 + 92 ≠ S3
      S4 ≤ 32 (default) / ≤ 128 (extreme)
      AWG 1.0: Jc ≥ 4, Jmax > 81
      Jmax > Jmin + 64
      H1..H4 in non-overlapping bands

    For AWG 1.0 no CPS (I1-I5 empty). For 1.5/2.0 I1-I5 are entropy packets.
    Router mode shrinks S/J caps and disables I2-I5.
    """
    flags = flags or TagFlags()
    iv_map = {"low": 1, "medium": 2, "high": 3}
    iv = iv_map[intensity]

    # ── H1-H4 ranges (AWG 2.0) ────────────────────────────────────────────
    h_spread = 10_000_000 if extreme else 100_000_000
    h4_spread = 15_000_000 if extreme else 150_000_000
    h1 = r_range(rnd(100_000_000, 900_000_000), h_spread)
    h2 = r_range(rnd(1_200_000_000, 2_000_000_000), h_spread)
    h3 = r_range(rnd(2_400_000_000, 3_200_000_000), h_spread)
    h4 = r_range(rnd(3_600_000_000, 4_000_000_000), h4_spread)

    # Single values for AWG 1.x
    h1s_spread = 10_000_000 if extreme else 4_000_000
    h1s = 100_000_000 + rnd(0, h1s_spread)
    h2s = 1_200_000_000 + rnd(0, h_spread)
    h3s = 2_400_000_000 + rnd(0, h_spread)
    h4s = 3_600_000_000 + rnd(0, h4_spread)

    # ── S1-S4 with uniqueness constraints ─────────────────────────────────
    s1 = rnd(1, 150)
    s2 = rnd(1, 150)
    while s2 == s1 + 56:
        s2 = rnd(1, 150)

    s3 = rnd(1, 64)
    for _ in range(10):
        if s3 != s1 + 56 and s3 != s2 + 92:
            break
        s3 = rnd(1, 64)

    s4 = rnd(1, 32)

    if extreme:
        s3 = rnd(65, 256)
        s4 = rnd(33, 128)
        for _ in range(10):
            if s3 != s1 + 56 and s3 != s2 + 92:
                break
            s3 = rnd(65, 256)

    # ── Junk train ────────────────────────────────────────────────────────
    min_jc = 4 if version == "1.0" else 3
    max_jc = 128 if extreme else 15

    jc = junk_level
    if version == "1.0":
        jc = max(4, jc)
    else:
        if jc > 0:
            jc = max(1, min(max_jc, jc + rnd(-1, 1)))
    if extreme and junk_level == 0 and version != "1.0":
        jc = rnd(1, 8)

    jmin = rnd(*_JMIN_RANGES[intensity])
    jmax = rnd(*_JMAX_RANGES[intensity])
    if jmax < jmin + 64:
        jmax = jmin + 64 + rnd(64, 256)
    if version == "1.0" and jmax <= 81:
        jmax = 82 + rnd(50, 200)

    # ── Router low-power mode ─────────────────────────────────────────────
    if router_mode:
        s1 = min(s1, 20)
        s2 = min(s2, 20)
        if s2 == s1 + 56:
            s2 = min(s2 + 1, 20)
        jc = max(min_jc, min(jc, 2))
        jmin = min(jmin, 40)
        jmax = min(jmax, 128)

    # ── CPS chain (entropy only — no host pool needed) ────────────────────
    has_cps = version != "1.0"
    i1 = i2 = i3 = i4 = i5 = ""
    if has_cps:
        i1 = mk_entropy(0, iv, mtu, flags)
        if not router_mode:
            i2 = mk_entropy(1, iv, mtu, flags)
            i3 = mk_entropy(2, iv, mtu, flags)
            i4 = mk_entropy(3, iv, mtu, flags)
            i5 = mk_entropy(4, iv, mtu, flags)

    return AwgParams(
        version=version,
        h1=h1, h2=h2, h3=h3, h4=h4,
        h1s=h1s, h2s=h2s, h3s=h3s, h4s=h4s,
        s1=s1, s2=s2, s3=s3, s4=s4,
        jc=jc, jmin=jmin, jmax=jmax,
        i1=i1, i2=i2, i3=i3, i4=i4, i5=i5,
    )
