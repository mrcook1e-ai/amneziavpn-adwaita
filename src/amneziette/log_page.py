"""Inline log viewer — no modal, no dialog."""
from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gtk  # noqa: E402

from . import log


class LogPage(Gtk.Box):
    def __init__(self) -> None:
        super().__init__(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=0,
            margin_top=16,
            margin_bottom=24,
            margin_start=16,
            margin_end=16,
        )

        grp_inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        grp = Adw.PreferencesGroup(
            title="Application log",
            description="Client-side events. For tunnel kernel logs: journalctl -u awg-quick@awg0",
        )
        grp_inner.append(grp)
        clamp = Adw.Clamp(child=grp_inner, maximum_size=860, tightening_threshold=700)
        self.append(clamp)

        self._view = Gtk.TextView(
            monospace=True,
            editable=False,
            cursor_visible=False,
            top_margin=10,
            bottom_margin=10,
            left_margin=10,
            right_margin=10,
            wrap_mode=Gtk.WrapMode.WORD_CHAR,
        )
        sw = Gtk.ScrolledWindow(
            child=self._view,
            min_content_height=380,
            vexpand=True,
            css_classes=["card"],
        )
        grp.add(sw)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8,
                       halign=Gtk.Align.END, margin_top=4)
        refresh_btn = Gtk.Button(label="Refresh", css_classes=["flat"])
        refresh_btn.connect("clicked", lambda _b: self.refresh())
        clear_btn = Gtk.Button(label="Clear", css_classes=["flat", "destructive-action"])
        clear_btn.connect("clicked", lambda _b: (log.clear(), self.refresh()))
        bar.append(refresh_btn)
        bar.append(clear_btn)
        grp.add(bar)

        self.refresh()

    def refresh(self) -> None:
        lines = []
        for r in log.tail(500):
            extra = " ".join(
                f"{k}={v}" for k, v in r.items()
                if k not in ("ts", "level", "msg")
            )
            lines.append(f"{r['ts']}  [{r['level']:5}] {r['msg']}  {extra}".rstrip())
        buf = self._view.get_buffer()
        buf.set_text("\n".join(lines))
        # scroll to end
        end = buf.get_end_iter()
        self._view.scroll_to_iter(end, 0.0, False, 0.0, 1.0)
