"""Cockpit — the right-hand pane showing one profile's live state."""
from __future__ import annotations

import json
import subprocess
import threading
import time
from typing import Callable

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from . import tunnel
from .sparkline import Sparkline
from .vpn_url import Profile


def _human_bytes(n: float) -> tuple[str, str]:
    for unit in ("B", "KiB", "MiB", "GiB", "TiB"):
        if n < 1024 or unit == "TiB":
            return (f"{n:.1f}" if unit != "B" else f"{int(n)}", unit)
        n /= 1024
    return (f"{n:.1f}", "TiB")


def _human_rate(bps: float) -> tuple[str, str]:
    val, unit = _human_bytes(bps)
    return val, unit + "/s"


def _awg_handshake_age(iface: str) -> int | None:
    try:
        cp = subprocess.run(["awg", "show", iface, "latest-handshakes"],
                             capture_output=True, text=True, timeout=2)
        if cp.returncode != 0:
            return None
        ts = int(cp.stdout.split()[-1])
        if ts == 0:
            return None
        return int(time.time()) - ts
    except (subprocess.TimeoutExpired, ValueError, IndexError, FileNotFoundError):
        return None


class _Tile(Gtk.Box):
    def __init__(self, label: str):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=2,
                          hexpand=True)
        self.add_css_class("amz-tile")
        lab = Gtk.Label(label=label, xalign=0)
        lab.add_css_class("amz-tile-label")
        self.append(lab)

        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=4)
        self.value = Gtk.Label(label="—", xalign=0)
        self.value.add_css_class("amz-tile-value")
        self.unit = Gtk.Label(label="", xalign=0, valign=Gtk.Align.END)
        self.unit.add_css_class("amz-tile-unit")
        row.append(self.value)
        row.append(self.unit)
        self.append(row)

    def set(self, value: str, unit: str = "") -> None:
        self.value.set_label(value)
        self.unit.set_label(unit)


class Cockpit(Gtk.Box):
    """One-profile dashboard. Owns its own polling timer."""

    def __init__(self, profile: Profile, iface: str,
                 on_toggle: Callable[[bool], None],
                 on_edit: Callable[[], None]):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=16,
                          margin_top=24, margin_bottom=24,
                          margin_start=24, margin_end=24)
        self.profile = profile
        self.iface = iface
        self.on_toggle = on_toggle
        self.on_edit = on_edit

        self._poll_id: int | None = None
        self._prev_bytes: tuple[int, int, float] | None = None  # rx, tx, ts

        self.append(self._build_hero())
        self.append(self._build_tiles())
        self.append(self._build_chart())
        self.append(self._build_details())

        self._refresh_state()
        self._poll_id = GLib.timeout_add(1000, self._tick)
        self.connect("unrealize", self._stop_polling)

    # -------- layout --------
    def _build_hero(self) -> Gtk.Widget:
        hero = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=20)
        hero.add_css_class("amz-hero")

        left = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        eyebrow = Gtk.Label(label="AMNEZIA · TUNNEL", xalign=0)
        eyebrow.add_css_class("amz-hero-eyebrow")
        self._w_title = Gtk.Label(label=self.profile.name, xalign=0)
        self._w_title.add_css_class("amz-hero-title")
        self._w_host = Gtk.Label(label=self.profile.host_port(), xalign=0)
        self._w_host.add_css_class("amz-hero-host")

        status_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10,
                              margin_top=12)
        self._w_status = Gtk.Label(label="OFFLINE")
        self._w_status.add_css_class("amz-hero-status")
        self._w_status.add_css_class("down")
        status_row.append(self._w_status)

        left.append(eyebrow)
        left.append(self._w_title)
        left.append(self._w_host)
        left.append(status_row)

        right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8,
                         valign=Gtk.Align.CENTER)
        self._w_pill = Gtk.Button(label="CONNECT")
        self._w_pill.add_css_class("amz-pill")
        self._w_pill.add_css_class("down")
        self._w_pill.connect("clicked", self._on_pill_clicked)
        right.append(self._w_pill)

        edit = Gtk.Button(label="Edit profile", css_classes=["flat"])
        edit.connect("clicked", lambda _b: self.on_edit())
        right.append(edit)

        hero.append(left)
        hero.append(right)
        return hero

    def _build_tiles(self) -> Gtk.Widget:
        grid = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12, homogeneous=True)
        self._t_rx = _Tile("Received")
        self._t_tx = _Tile("Sent")
        self._t_hs = _Tile("Handshake")
        self._t_split = _Tile("Routing")
        grid.append(self._t_rx)
        grid.append(self._t_tx)
        grid.append(self._t_hs)
        grid.append(self._t_split)
        return grid

    def _build_chart(self) -> Gtk.Widget:
        self._spark = Sparkline(capacity=60)
        return self._spark

    def _build_details(self) -> Gtk.Widget:
        grp = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        eyebrow = Gtk.Label(label="OBFUSCATION", xalign=0, hexpand=True)
        eyebrow.add_css_class("amz-tile-label")
        bar.append(eyebrow)
        grp.append(bar)

        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12, homogeneous=True)
        self._t_jc  = _Tile("Jc")
        self._t_s1  = _Tile("S1")
        self._t_s2  = _Tile("S2")
        self._t_mtu = _Tile("MTU")
        row.append(self._t_jc); row.append(self._t_s1); row.append(self._t_s2); row.append(self._t_mtu)
        grp.append(row)
        return grp

    # -------- bind to profile --------
    def set_profile(self, p: Profile, iface: str) -> None:
        self.profile = p
        self.iface = iface
        self._w_title.set_label(p.name)
        self._w_host.set_label(p.host_port())
        self._t_split.set(p.split_mode.upper(), "")
        self._spark.clear()
        self._prev_bytes = None
        self._refresh_state()
        self._refresh_obf()

    # -------- polling --------
    def _tick(self) -> bool:
        self._refresh_state()
        self._refresh_traffic()
        return True

    def _stop_polling(self, *_a) -> None:
        if self._poll_id:
            GLib.source_remove(self._poll_id)
            self._poll_id = None

    def _refresh_state(self) -> None:
        up = tunnel.is_up(self.iface)
        if up:
            self._w_status.remove_css_class("down")
            self._w_status.remove_css_class("busy")
            self._w_status.add_css_class("up")
            self._w_status.set_label("ONLINE")
            self._w_pill.remove_css_class("down")
            self._w_pill.add_css_class("up")
            self._w_pill.set_label("DISCONNECT")
        else:
            self._w_status.remove_css_class("up")
            self._w_status.remove_css_class("busy")
            self._w_status.add_css_class("down")
            self._w_status.set_label("OFFLINE")
            self._w_pill.remove_css_class("up")
            self._w_pill.add_css_class("down")
            self._w_pill.set_label("CONNECT")
            self._t_rx.set("—"); self._t_tx.set("—"); self._t_hs.set("—")
        self._refresh_obf()
        self._t_split.set(self.profile.split_mode.upper(), "")

    def _refresh_obf(self) -> None:
        # Show effective values if user overrode them; "auto" if inherited
        def _v(val):
            return (str(val), "") if val not in (None, 0) else ("auto", "")
        jc_v, _ = _v(self.profile.jc)
        s1_v, _ = _v(self.profile.s1)
        s2_v, _ = _v(self.profile.s2)
        mtu_v   = (str(self.profile.mtu), "") if self.profile.mtu else ("auto", "")
        self._t_jc.set(jc_v)
        self._t_s1.set(s1_v)
        self._t_s2.set(s2_v)
        self._t_mtu.set(*mtu_v)

    def _refresh_traffic(self) -> None:
        if not tunnel.is_up(self.iface):
            return
        s = tunnel.stats(self.iface)
        now = time.monotonic()
        rx_total, tx_total = s["rx"], s["tx"]

        rx_bps = tx_bps = 0.0
        if self._prev_bytes is not None:
            prx, ptx, pts = self._prev_bytes
            dt = max(now - pts, 0.001)
            rx_bps = max(0.0, (rx_total - prx) / dt)
            tx_bps = max(0.0, (tx_total - ptx) / dt)
        self._prev_bytes = (rx_total, tx_total, now)

        rxv, rxu = _human_bytes(rx_total)
        txv, txu = _human_bytes(tx_total)
        self._t_rx.set(rxv, rxu)
        self._t_tx.set(txv, txu)

        age = _awg_handshake_age(self.iface)
        if age is None:
            self._t_hs.set("—")
        elif age < 60:
            self._t_hs.set(str(age), "S AGO")
        else:
            self._t_hs.set(f"{age // 60}", "M AGO")

        self._spark.push(rx_bps, tx_bps)

    # -------- actions --------
    def _on_pill_clicked(self, _btn) -> None:
        up = tunnel.is_up(self.iface)
        self._w_status.remove_css_class("up")
        self._w_status.remove_css_class("down")
        self._w_status.add_css_class("busy")
        self._w_status.set_label("DISCONNECTING…" if up else "CONNECTING…")
        self.on_toggle(not up)
