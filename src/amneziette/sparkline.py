"""Cairo-drawn RX/TX sparkline. Rolling window of (rx_bps, tx_bps) samples."""
from __future__ import annotations

from collections import deque

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402


class Sparkline(Gtk.DrawingArea):
    def __init__(self, capacity: int = 60):
        super().__init__()
        self.set_content_height(96)
        self.set_hexpand(True)
        self.add_css_class("amz-spark")
        self.samples: deque[tuple[float, float]] = deque(maxlen=capacity)
        self.set_draw_func(self._draw)

    def push(self, rx_bps: float, tx_bps: float) -> None:
        self.samples.append((max(0.0, rx_bps), max(0.0, tx_bps)))
        self.queue_draw()

    def clear(self) -> None:
        self.samples.clear()
        self.queue_draw()

    def _draw(self, _widget, cr, width, height):
        pad = 8
        w = width - pad * 2
        h = height - pad * 2
        if w <= 0 or h <= 0:
            return

        # subtle grid — neutral grey works in both light and dark themes
        cr.set_source_rgba(0.5, 0.5, 0.5, 0.12)
        cr.set_line_width(1.0)
        for i in (0.25, 0.5, 0.75):
            y = pad + h * i
            cr.move_to(pad, y)
            cr.line_to(pad + w, y)
            cr.stroke()

        if not self.samples:
            self._caption(cr, pad, pad, "awaiting traffic")
            return

        rx = [s[0] for s in self.samples]
        tx = [s[1] for s in self.samples]
        peak = max(max(rx, default=1.0), max(tx, default=1.0), 1.0)
        n = len(self.samples)
        step = w / max(1, self.samples.maxlen - 1)
        x0 = pad + w - step * (n - 1)

        # RX area (copper)
        self._area(cr, rx, x0, pad, step, h, peak, (0.82, 0.47, 0.32, 0.18))
        # TX area (mint)
        self._area(cr, tx, x0, pad, step, h, peak, (0.30, 0.82, 0.60, 0.14))

        # RX line
        self._line(cr, rx, x0, pad, step, h, peak, (0.82, 0.47, 0.32, 1.0), 1.8)
        # TX line
        self._line(cr, tx, x0, pad, step, h, peak, (0.30, 0.82, 0.60, 1.0), 1.8)

        # legend dots
        self._legend(cr, width, pad, "↓ RX", (0.82, 0.47, 0.32))
        self._legend(cr, width, pad + 16, "↑ TX", (0.30, 0.82, 0.60))

    def _line(self, cr, values, x0, y0, step, h, peak, color, width):
        cr.set_source_rgba(*color)
        cr.set_line_width(width)
        cr.set_line_join(2)  # ROUND
        for i, v in enumerate(values):
            x = x0 + step * i
            y = y0 + h - (v / peak) * h
            if i == 0:
                cr.move_to(x, y)
            else:
                cr.line_to(x, y)
        cr.stroke()

    def _area(self, cr, values, x0, y0, step, h, peak, color):
        cr.set_source_rgba(*color)
        for i, v in enumerate(values):
            x = x0 + step * i
            y = y0 + h - (v / peak) * h
            if i == 0:
                cr.move_to(x, y0 + h)
                cr.line_to(x, y)
            else:
                cr.line_to(x, y)
        cr.line_to(x0 + step * (len(values) - 1), y0 + h)
        cr.close_path()
        cr.fill()

    def _legend(self, cr, width, y, text, color):
        cr.set_source_rgba(*color, 1.0)
        cr.arc(width - 80, y + 6, 3, 0, 6.283)
        cr.fill()
        cr.set_source_rgba(0.7, 0.75, 0.8, 1.0)
        cr.select_font_face("monospace")
        cr.set_font_size(10)
        cr.move_to(width - 70, y + 9)
        cr.show_text(text)

    def _caption(self, cr, x, y, text):
        cr.set_source_rgba(0.5, 0.55, 0.6, 0.7)
        cr.select_font_face("monospace")
        cr.set_font_size(10)
        cr.move_to(x + 4, y + 14)
        cr.show_text(text)
