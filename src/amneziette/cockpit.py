"""Cockpit — dashboard tab (connect/disconnect + live traffic stats).

Использует libadwaita классы вместо хардкода:
  - .card для hero/тайлов/спарклайна
  - .title-2 / .caption / .monospace из libadwaita
  - .pill + .suggested-action для кнопки — работает в любой теме
  - Adw.Clamp — ограничение ширины, не тянется на весь экран
"""
from __future__ import annotations

import subprocess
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


def _handshake_age(iface: str) -> int | None:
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
    """Metric tile: .card + .amz-tile."""

    def __init__(self, label: str) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=0, hexpand=True)
        self.add_css_class("card")
        self.add_css_class("amz-tile")

        lbl = Gtk.Label(label=label, xalign=0)
        lbl.add_css_class("amz-tile-label")
        self.append(lbl)

        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=3,
                       valign=Gtk.Align.BASELINE_FILL)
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
    """Dashboard widget. Создаётся один раз, обновляется через set_profile()."""

    def __init__(self) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL)

        self.profile: Profile | None = None
        self.iface: str = ""
        self.on_toggle: Callable[[bool], None] = lambda _: None

        self._poll_id: int | None = None
        self._prev_bytes: tuple[int, int, float] | None = None
        self._is_busy: bool = False

        # Clamp — контент не растягивается шире 700px
        clamp = Adw.Clamp()
        clamp.set_maximum_size(700)
        clamp.set_tightening_threshold(560)

        inner = Gtk.Box(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=12,
            margin_top=20,
            margin_bottom=24,
            margin_start=16,
            margin_end=16,
        )
        clamp.set_child(inner)
        self.append(clamp)

        inner.append(self._build_hero())
        inner.append(self._build_tiles())
        inner.append(self._build_chart())

        self._poll_id = GLib.timeout_add(1000, self._tick)
        self.connect("unrealize", self._stop_polling)

    # ────── Layout ──────

    def _build_hero(self) -> Gtk.Widget:
        hero = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=16,
                        valign=Gtk.Align.CENTER)
        hero.add_css_class("card")
        hero.add_css_class("amz-hero")

        # Левая часть: название + хост + статус
        left = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)

        self._w_title = Gtk.Label(label="", xalign=0)
        self._w_title.add_css_class("title-2")
        self._w_title.set_ellipsize(3)  # PANGO_ELLIPSIZE_END

        self._w_host = Gtk.Label(label="", xalign=0)
        self._w_host.add_css_class("caption")
        self._w_host.add_css_class("monospace")

        status_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6, margin_top=10)
        self._w_spinner = Gtk.Spinner(visible=False)
        self._w_status = Gtk.Label(label="Offline")
        self._w_status.add_css_class("amz-status")
        self._w_status.add_css_class("down")
        status_box.append(self._w_spinner)
        status_box.append(self._w_status)

        left.append(self._w_title)
        left.append(self._w_host)
        left.append(status_box)

        # Правая часть: кнопка
        right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER)
        self._w_pill = Gtk.Button(label="Connect")
        self._w_pill.add_css_class("pill")
        self._w_pill.add_css_class("suggested-action")
        self._w_pill.connect("clicked", self._on_pill_clicked)
        right.append(self._w_pill)

        hero.append(left)
        hero.append(right)
        return hero

    def _build_tiles(self) -> Gtk.Widget:
        # FlowBox allows tiles to wrap to a second row on narrow panes
        flow = Gtk.FlowBox(
            column_spacing=8,
            row_spacing=8,
            min_children_per_line=2,
            max_children_per_line=4,
            selection_mode=Gtk.SelectionMode.NONE,
            homogeneous=True,
        )
        self._t_rx   = _Tile("Received")
        self._t_tx   = _Tile("Sent")
        self._t_hs   = _Tile("Handshake")
        self._t_mode = _Tile("Routing")
        for t in (self._t_rx, self._t_tx, self._t_hs, self._t_mode):
            flow.append(t)
        return flow

    def _build_chart(self) -> Gtk.Widget:
        self._spark = Sparkline(capacity=60)
        self._spark.add_css_class("card")
        self._spark.add_css_class("amz-spark")
        return self._spark

    # ────── Profile binding ──────

    def set_profile(self, p: Profile, iface: str,
                    on_toggle: Callable[[bool], None]) -> None:
        self.profile = p
        self.iface = iface
        self.on_toggle = on_toggle
        self._prev_bytes = None
        self._is_busy = False
        self._spark.clear()

        self._w_title.set_label(p.name)
        self._w_host.set_label(p.host_port())
        self._t_mode.set(p.split_mode.capitalize())
        self._refresh_state()

    # ────── Polling ──────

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

    def _finish_busy(self) -> None:
        """Called by MainWindow after a connect/disconnect operation completes."""
        self._is_busy = False
        self._refresh_state()

    def _refresh_state(self) -> None:
        if self.profile is None:
            return
        if self._is_busy:
            return
        self._w_spinner.stop()
        self._w_spinner.set_visible(False)
        self._w_pill.set_sensitive(True)
        up = tunnel.is_up(self.iface)
        if up:
            for cls in ("down", "busy"):
                self._w_status.remove_css_class(cls)
            self._w_status.add_css_class("up")
            self._w_status.set_label("Online")
            self._w_pill.remove_css_class("suggested-action")
            self._w_pill.set_label("Disconnect")
        else:
            for cls in ("up", "busy"):
                self._w_status.remove_css_class(cls)
            self._w_status.add_css_class("down")
            self._w_status.set_label("Offline")
            self._w_pill.add_css_class("suggested-action")
            self._w_pill.set_label("Connect")
            self._t_rx.set("—")
            self._t_tx.set("—")
            self._t_hs.set("—")
        self._t_mode.set(self.profile.split_mode.capitalize())

    def _refresh_traffic(self) -> None:
        if not self.iface or not tunnel.is_up(self.iface):
            return
        s = tunnel.stats(self.iface)
        now = time.monotonic()
        rx_total, tx_total = s["rx"], s["tx"]

        if self._prev_bytes is not None:
            prx, ptx, pts = self._prev_bytes
            dt = max(now - pts, 0.001)
            rx_bps = max(0.0, (rx_total - prx) / dt)
            tx_bps = max(0.0, (tx_total - ptx) / dt)
            self._spark.push(rx_bps, tx_bps)

        self._prev_bytes = (rx_total, tx_total, now)

        rxv, rxu = _human_bytes(rx_total)
        txv, txu = _human_bytes(tx_total)
        self._t_rx.set(rxv, rxu)
        self._t_tx.set(txv, txu)

        age = _handshake_age(self.iface)
        if age is None:
            self._t_hs.set("—")
        elif age < 60:
            self._t_hs.set(str(age), "s ago")
        else:
            self._t_hs.set(f"{age // 60}", "m ago")

    # ────── Actions ──────

    def _on_pill_clicked(self, _btn) -> None:
        if self.profile is None:
            return
        up = tunnel.is_up(self.iface)
        for cls in ("up", "down"):
            self._w_status.remove_css_class(cls)
        self._w_status.add_css_class("busy")
        self._w_status.set_label("Connecting…" if not up else "Disconnecting…")
        self._w_pill.set_sensitive(False)
        self._w_spinner.set_visible(True)
        self._w_spinner.start()
        self._is_busy = True
        self.on_toggle(not up)
