"""Cockpit — dashboard tab (connect/disconnect + live traffic stats)."""
from __future__ import annotations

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


def _awg_handshake_age(iface: str) -> int | None:
    try:
        cp = subprocess.run(
            ["awg", "show", iface, "latest-handshakes"],
            capture_output=True, text=True, timeout=2,
        )
        if cp.returncode != 0:
            return None
        ts = int(cp.stdout.split()[-1])
        return None if ts == 0 else int(time.time()) - ts
    except (subprocess.TimeoutExpired, ValueError, IndexError, FileNotFoundError):
        return None


class _Tile(Gtk.Box):
    def __init__(self, label: str) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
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
    """Dashboard widget. Created once, updated via set_profile()."""

    def __init__(self) -> None:
        super().__init__(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=16,
            margin_top=24,
            margin_bottom=24,
            margin_start=24,
            margin_end=24,
        )
        self.profile: Profile | None = None
        self.iface: str = ""
        self.on_toggle: Callable[[bool], None] = lambda _: None

        self._poll_id: int | None = None
        self._prev_bytes: tuple[int, int, float] | None = None

        self.append(self._build_hero())
        self.append(self._build_tiles())
        self.append(self._build_chart())

        self._poll_id = GLib.timeout_add(1000, self._tick)
        self.connect("unrealize", self._stop_polling)

    # -------- layout --------
    def _build_hero(self) -> Gtk.Widget:
        hero = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=20)
        hero.add_css_class("amz-hero")

        left = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        eyebrow = Gtk.Label(label="AMNEZIA · AWG 2.0", xalign=0)
        eyebrow.add_css_class("amz-hero-eyebrow")
        self._w_title = Gtk.Label(label="", xalign=0)
        self._w_title.add_css_class("amz-hero-title")
        self._w_title.set_ellipsize(3)
        self._w_host = Gtk.Label(label="", xalign=0)
        self._w_host.add_css_class("amz-hero-host")

        status_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10, margin_top=12)
        self._w_status = Gtk.Label(label="OFFLINE")
        self._w_status.add_css_class("amz-hero-status")
        self._w_status.add_css_class("down")
        status_row.append(self._w_status)

        left.append(eyebrow)
        left.append(self._w_title)
        left.append(self._w_host)
        left.append(status_row)

        right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8, valign=Gtk.Align.CENTER)
        self._w_pill = Gtk.Button(label="CONNECT")
        self._w_pill.add_css_class("amz-pill")
        self._w_pill.add_css_class("down")
        self._w_pill.connect("clicked", self._on_pill_clicked)
        right.append(self._w_pill)

        hero.append(left)
        hero.append(right)
        return hero

    def _build_tiles(self) -> Gtk.Widget:
        grid = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12, homogeneous=True)
        self._t_rx    = _Tile("Received")
        self._t_tx    = _Tile("Sent")
        self._t_hs    = _Tile("Handshake")
        self._t_mode  = _Tile("Routing")
        grid.append(self._t_rx)
        grid.append(self._t_tx)
        grid.append(self._t_hs)
        grid.append(self._t_mode)
        return grid

    def _build_chart(self) -> Gtk.Widget:
        self._spark = Sparkline(capacity=60)
        return self._spark

    # -------- bind profile --------
    def set_profile(self, p: Profile, iface: str,
                    on_toggle: Callable[[bool], None]) -> None:
        self.profile = p
        self.iface = iface
        self.on_toggle = on_toggle
        self._prev_bytes = None
        self._spark.clear()

        self._w_title.set_label(p.name)
        self._w_host.set_label(p.host_port())
        self._t_mode.set(p.split_mode.upper())
        self._refresh_state()

    # -------- polling --------
    def _tick(self) -> bool:
        if self.profile is None:
            return True
        self._refresh_state()
        self._refresh_traffic()
        return True

    def _stop_polling(self, *_) -> None:
        if self._poll_id:
            GLib.source_remove(self._poll_id)
            self._poll_id = None

    def _refresh_state(self) -> None:
        if self.profile is None:
            return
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
            self._t_rx.set("—")
            self._t_tx.set("—")
            self._t_hs.set("—")
        self._t_mode.set(self.profile.split_mode.upper())

    def _refresh_traffic(self) -> None:
        if not self.iface or not tunnel.is_up(self.iface):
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
        if self.profile is None:
            return
        up = tunnel.is_up(self.iface)
        self._w_status.remove_css_class("up")
        self._w_status.remove_css_class("down")
        self._w_status.add_css_class("busy")
        self._w_status.set_label("DISCONNECTING…" if up else "CONNECTING…")
        self.on_toggle(not up)
