"""Routing page — inline DNS + split-tunnel configuration.

No modal dialogs. Changes auto-save via debounce.
Supports importing IP lists as plain text (.txt) or Amnezia JSON format.
"""
from __future__ import annotations

import json
from typing import Callable

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gio, Gtk  # noqa: E402

from .vpn_url import Profile

DNS_PRESETS = [
    ("Cloudflare",        "1.1.1.1",       "1.0.0.1"),
    ("Quad9",             "9.9.9.9",        "149.112.112.112"),
    ("Google",            "8.8.8.8",        "8.8.4.4"),
    ("AdGuard",           "94.140.14.14",   "94.140.15.15"),
    ("From tunnel (VPN)", "10.8.0.1",       ""),
]


def _parse_amnezia_json(text: str) -> str | None:
    """Try to parse Amnezia route JSON list → newline-separated CIDRs.

    Returns None if the text is not valid JSON or not the expected format.
    """
    try:
        data = json.loads(text)
        if not isinstance(data, list):
            return None
        lines = []
        for entry in data:
            h = entry.get("hostname", "").strip()
            if h:
                lines.append(h)
        return "\n".join(lines) if lines else None
    except (json.JSONDecodeError, AttributeError):
        return None


class RoutingPage(Gtk.Box):
    """Inline DNS + split-tunnel configuration, no modals."""

    def __init__(self, on_change: Callable[[Profile], None]) -> None:
        super().__init__(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=0,
            margin_top=16,
            margin_bottom=24,
            margin_start=16,
            margin_end=16,
        )
        self._on_change = on_change
        self._profile: Profile | None = None
        self._save_id: int | None = None
        self._loading: bool = False

        self._placeholder = Adw.StatusPage(
            icon_name="network-workgroup-symbolic",
            title="No profile selected",
            vexpand=True,
        )
        self.append(self._placeholder)

        inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=20)
        clamp = Adw.Clamp(child=inner, maximum_size=700, tightening_threshold=560)
        self._content = clamp
        self._content.set_visible(False)
        self.append(self._content)

        inner.append(self._build_dns_section())
        inner.append(self._build_mode_section())
        inner.append(self._build_list_section())

    # -------- DNS section --------
    def _build_dns_section(self) -> Adw.PreferencesGroup:
        grp = Adw.PreferencesGroup(
            title="DNS",
            description="Custom resolvers used inside the tunnel. Leave blank to use the server's DNS.",
        )

        self._dns1 = Adw.EntryRow(title="Primary DNS")
        self._dns1.set_input_hints(Gtk.InputHints.NO_SPELLCHECK)
        self._dns1.connect("changed", self._schedule_save)
        grp.add(self._dns1)

        self._dns2 = Adw.EntryRow(title="Secondary DNS")
        self._dns2.set_input_hints(Gtk.InputHints.NO_SPELLCHECK)
        self._dns2.connect("changed", self._schedule_save)
        grp.add(self._dns2)

        # quick presets
        presets_grp = Adw.PreferencesGroup(title="Quick presets")
        for label, d1, d2 in DNS_PRESETS:
            row = Adw.ActionRow(title=label, subtitle=", ".join(s for s in (d1, d2) if s))
            btn = Gtk.Button(label="Use", valign=Gtk.Align.CENTER, css_classes=["flat"])
            btn.connect("clicked", self._on_preset, d1, d2)
            row.add_suffix(btn)
            row.set_activatable_widget(btn)
            presets_grp.add(row)

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        box.append(grp)
        box.append(presets_grp)
        return box  # type: ignore[return-value]

    def _on_preset(self, _btn, d1: str, d2: str) -> None:
        self._dns1.set_text(d1)
        self._dns2.set_text(d2)
        # changed signal fires → schedule save

    # -------- split mode section --------
    def _build_mode_section(self) -> Adw.PreferencesGroup:
        grp = Adw.PreferencesGroup(
            title="Split tunneling",
            description="Choose which traffic goes through the VPN",
        )
        modes = [
            ("all",       "Full tunnel",
             "All traffic goes through VPN — simplest, no exceptions"),
            ("whitelist", "Whitelist — listed IPs via VPN",
             "Only the networks below are routed through VPN; everything else is direct"),
            ("blacklist", "Blacklist — listed IPs direct",
             "All traffic through VPN except the networks below (they use your local internet)"),
        ]
        self._mode_buttons: dict[str, Gtk.CheckButton] = {}
        first: Gtk.CheckButton | None = None
        for mode, label, subtitle in modes:
            row = Adw.ActionRow(title=label, subtitle=subtitle)
            cb = Gtk.CheckButton(valign=Gtk.Align.CENTER)
            if first is None:
                first = cb
            else:
                cb.set_group(first)
            cb.connect("toggled", self._on_mode_toggle, mode)
            row.add_prefix(cb)
            row.set_activatable_widget(cb)
            grp.add(row)
            self._mode_buttons[mode] = cb
        return grp

    def _on_mode_toggle(self, btn: Gtk.CheckButton, mode: str) -> None:
        if self._loading:
            return
        if btn.get_active() and self._profile:
            self._profile.split_mode = mode  # type: ignore[assignment]
            self._immediate_save()

    # -------- IP list section --------
    def _build_list_section(self) -> Adw.PreferencesGroup:
        grp = Adw.PreferencesGroup(
            title="IP / CIDR list",
            description="One address or network per line (e.g. 192.168.1.0/24). "
                        "Lines starting with # are comments.",
        )

        self._ip_list = Gtk.TextView(
            monospace=True,
            top_margin=10,
            bottom_margin=10,
            left_margin=10,
            right_margin=10,
            wrap_mode=Gtk.WrapMode.NONE,
        )
        self._ip_list.get_buffer().connect("changed", self._schedule_save)

        sw = Gtk.ScrolledWindow(
            child=self._ip_list,
            min_content_height=240,
            vexpand=True,
            css_classes=["card"],
        )
        grp.add(sw)

        # action bar below the text view
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8,
                       halign=Gtk.Align.END, margin_top=4)

        import_btn = Gtk.Button(label="Import .txt / .json…", css_classes=["flat"])
        import_btn.connect("clicked", self._on_import_list)

        clear_btn = Gtk.Button(label="Clear", css_classes=["flat", "destructive-action"])
        clear_btn.connect("clicked", self._on_clear_list)

        bar.append(import_btn)
        bar.append(clear_btn)
        grp.add(bar)
        return grp

    def _on_clear_list(self, _btn) -> None:
        self._ip_list.get_buffer().set_text("")

    def _on_import_list(self, _btn) -> None:
        chooser = Gtk.FileDialog(title="Import IP list")
        flt = Gtk.FileFilter(name="IP list files")
        flt.add_pattern("*.txt")
        flt.add_pattern("*.json")
        flt.add_pattern("*.list")
        flt.add_mime_type("text/plain")
        flt.add_mime_type("application/json")
        flt_store = Gio.ListStore.new(Gtk.FileFilter)
        flt_store.append(flt)
        chooser.set_filters(flt_store)
        chooser.set_default_filter(flt)

        def cb(d, res):
            try:
                f = d.open_finish(res)
                raw = f.load_contents(None)[1].decode("utf-8", errors="replace")
                # try Amnezia JSON first
                parsed = _parse_amnezia_json(raw)
                text = parsed if parsed is not None else raw
                GLib.idle_add(lambda: (
                    self._ip_list.get_buffer().set_text(text.strip()),
                    False,
                ))
            except GLib.Error:
                pass

        chooser.open(self.get_root(), None, cb)

    # -------- profile binding --------
    def set_profile(self, p: Profile) -> None:
        self._loading = True
        self._profile = p
        self._placeholder.set_visible(False)
        self._content.set_visible(True)

        self._dns1.set_text(p.dns[0] or "")
        self._dns2.set_text(p.dns[1] or "")
        # Set IP list BEFORE radio buttons — _on_mode_toggle would otherwise
        # fire _immediate_save() and read the stale (previous profile) buffer.
        self._ip_list.get_buffer().set_text(p.split_list or "")
        for mode, btn in self._mode_buttons.items():
            btn.set_active(mode == p.split_mode)

        self._loading = False

    # -------- save --------
    def _schedule_save(self, *_) -> None:
        if self._loading:
            return
        if self._save_id:
            GLib.source_remove(self._save_id)
        self._save_id = GLib.timeout_add(700, self._do_save)

    def _immediate_save(self) -> None:
        if self._save_id:
            GLib.source_remove(self._save_id)
            self._save_id = None
        self._do_save()

    def _do_save(self) -> bool:
        self._save_id = None
        if self._profile is None:
            return False
        self._profile.dns = (
            self._dns1.get_text().strip(),
            self._dns2.get_text().strip(),
        )
        buf = self._ip_list.get_buffer()
        self._profile.split_list = buf.get_text(
            buf.get_start_iter(), buf.get_end_iter(), False
        )
        self._on_change(self._profile)
        return False
