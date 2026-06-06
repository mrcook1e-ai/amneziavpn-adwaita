"""Per-profile preferences dialog (Adw.PreferencesDialog).

Pages: General, DNS, Obfuscation, Routing (split tunnel), Logs.
"""
from __future__ import annotations

from typing import Callable

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from . import log
from .vpn_url import Profile

DNS_PRESETS = [
    ("Cloudflare",   "1.1.1.1",       "1.0.0.1"),
    ("Quad9",        "9.9.9.9",       "149.112.112.112"),
    ("Google",       "8.8.8.8",       "8.8.4.4"),
    ("AdGuard",      "94.140.14.14",  "94.140.15.15"),
    ("Server (in-tunnel)", "10.8.0.1", ""),
]


def _spin(value: int | None, lower: int, upper: int, step: int = 1) -> Gtk.SpinButton:
    adj = Gtk.Adjustment(lower=lower, upper=upper, step_increment=step, page_increment=step * 10)
    sb = Gtk.SpinButton(adjustment=adj, climb_rate=step, digits=0, valign=Gtk.Align.CENTER)
    sb.set_value(value if value is not None else lower)
    return sb


def _spin_row(title: str, subtitle: str, value: int | None,
              lower: int, upper: int, step: int = 1) -> tuple[Adw.ActionRow, Gtk.SpinButton]:
    row = Adw.ActionRow(title=title, subtitle=subtitle)
    sb = _spin(value, lower, upper, step)
    row.add_suffix(sb)
    row.set_activatable_widget(sb)
    return row, sb


def _entry_row(title: str, text: str, placeholder: str = "") -> Adw.EntryRow:
    e = Adw.EntryRow(title=title)
    if placeholder:
        e.set_show_apply_button(False)
    e.set_text(text or "")
    return e


class ProfileDialog(Adw.PreferencesDialog):
    """Edits a Profile in place and calls on_save when user clicks Apply."""

    def __init__(self, profile: Profile, on_save: Callable[[Profile], None],
                 *, connected: bool = False):
        super().__init__(title=f"Edit — {profile.name}", search_enabled=False)
        self.profile = profile
        self.on_save = on_save
        self._connected = connected

        self.add(self._page_general())
        self.add(self._page_dns())
        self.add(self._page_obfuscation())
        self.add(self._page_routing())
        self.add(self._page_logs())

        # Save automatically when the dialog is dismissed (GNOME-style live settings).
        self.connect("closed", lambda _d: self._do_save())

    # ------------- General -------------
    def _page_general(self) -> Adw.PreferencesPage:
        page = Adw.PreferencesPage(title="General", icon_name="preferences-system-symbolic")
        grp = Adw.PreferencesGroup(title="Profile")
        self._w_name = _entry_row("Name", self.profile.name)
        grp.add(self._w_name)
        self._w_host = _entry_row("Host", self.profile.host)
        grp.add(self._w_host)
        port_row, self._w_port = _spin_row("Port", "UDP port on the server",
                                            self.profile.port, 1, 65535)
        grp.add(port_row)
        page.add(grp)

        grp2 = Adw.PreferencesGroup(title="Network",
                                     description="0 = inherit value from server config")
        mtu_row, self._w_mtu = _spin_row("MTU", "Maximum transmission unit",
                                          self.profile.mtu, 0, 9000, 10)
        grp2.add(mtu_row)
        ka_row, self._w_ka = _spin_row("Persistent keepalive", "Seconds, 0 = off",
                                        self.profile.persistent_keepalive, 0, 600)
        grp2.add(ka_row)
        page.add(grp2)
        return page

    # ------------- DNS -------------
    def _page_dns(self) -> Adw.PreferencesPage:
        page = Adw.PreferencesPage(title="DNS", icon_name="network-server-symbolic")
        grp = Adw.PreferencesGroup(title="DNS servers",
                                    description="Empty = use system resolver")
        self._w_dns1 = _entry_row("Primary",   self.profile.dns[0])
        self._w_dns2 = _entry_row("Secondary", self.profile.dns[1])
        grp.add(self._w_dns1)
        grp.add(self._w_dns2)
        page.add(grp)

        preset_grp = Adw.PreferencesGroup(title="Quick presets")
        for label, d1, d2 in DNS_PRESETS:
            row = Adw.ActionRow(title=label,
                                 subtitle=", ".join(s for s in (d1, d2) if s))
            apply_btn = Gtk.Button(label="Use", valign=Gtk.Align.CENTER, css_classes=["flat"])
            apply_btn.connect("clicked", lambda _b, a=d1, b=d2: (self._w_dns1.set_text(a),
                                                                   self._w_dns2.set_text(b)))
            row.add_suffix(apply_btn)
            row.set_activatable_widget(apply_btn)
            preset_grp.add(row)
        page.add(preset_grp)
        return page

    # ------------- Obfuscation -------------
    def _page_obfuscation(self) -> Adw.PreferencesPage:
        page = Adw.PreferencesPage(title="Obfuscation", icon_name="security-medium-symbolic")
        grp_j = Adw.PreferencesGroup(title="Junk packets (Jc/Jmin/Jmax)",
                                      description="Random padding inserted into handshakes")
        jc_row, self._w_jc = _spin_row("Jc — junk packets count",
                                         "Number of junk packets per handshake",
                                         self.profile.jc, 0, 128)
        grp_j.add(jc_row)
        jmin_row, self._w_jmin = _spin_row("Jmin", "Minimum junk packet size",
                                              self.profile.jmin, 0, 1280)
        grp_j.add(jmin_row)
        jmax_row, self._w_jmax = _spin_row("Jmax", "Maximum junk packet size",
                                              self.profile.jmax, 0, 1280)
        grp_j.add(jmax_row)
        page.add(grp_j)

        grp_s = Adw.PreferencesGroup(title="Init headers (S1/S2)",
                                      description="Extra random prefix lengths")
        s1_row, self._w_s1 = _spin_row("S1", "Bytes prepended to first init packet",
                                         self.profile.s1, 0, 1280)
        grp_s.add(s1_row)
        s2_row, self._w_s2 = _spin_row("S2", "Bytes prepended to second init packet",
                                         self.profile.s2, 0, 1280)
        grp_s.add(s2_row)
        page.add(grp_s)

        grp_h = Adw.PreferencesGroup(title="Header magics (H1–H4)",
                                      description="Replaces standard WireGuard packet headers")
        h1_row, self._w_h1 = _spin_row("H1", "Init magic",        self.profile.h1, 0, 2**32 - 1)
        h2_row, self._w_h2 = _spin_row("H2", "Response magic",    self.profile.h2, 0, 2**32 - 1)
        h3_row, self._w_h3 = _spin_row("H3", "Cookie magic",      self.profile.h3, 0, 2**32 - 1)
        h4_row, self._w_h4 = _spin_row("H4", "Transport magic",   self.profile.h4, 0, 2**32 - 1)
        grp_h.add(h1_row); grp_h.add(h2_row); grp_h.add(h3_row); grp_h.add(h4_row)
        page.add(grp_h)
        return page

    # ------------- Routing / split tunnel -------------
    def _page_routing(self) -> Adw.PreferencesPage:
        page = Adw.PreferencesPage(title="Routing", icon_name="network-workgroup-symbolic")

        grp = Adw.PreferencesGroup(title="Split tunneling",
                                    description="Choose what traffic goes through the VPN")
        modes = [("all",       "Everything"),
                 ("whitelist", "Only listed networks"),
                 ("blacklist", "Everything EXCEPT listed")]
        self._mode_buttons: dict[str, Gtk.CheckButton] = {}
        first: Gtk.CheckButton | None = None
        for mode, label in modes:
            row = Adw.ActionRow(title=label)
            cb = Gtk.CheckButton(valign=Gtk.Align.CENTER)
            if first is None:
                first = cb
            else:
                cb.set_group(first)
            cb.set_active(self.profile.split_mode == mode)
            cb.connect("toggled", self._on_mode_changed, mode)
            row.add_prefix(cb)
            row.set_activatable_widget(cb)
            grp.add(row)
            self._mode_buttons[mode] = cb
        page.add(grp)

        list_grp = Adw.PreferencesGroup(title="IP list (one CIDR per line, # for comments)",
                                          description="Compatible with Amnezia .txt route lists")
        self._w_list = Gtk.TextView(monospace=True, top_margin=8, bottom_margin=8,
                                       left_margin=8, right_margin=8,
                                       wrap_mode=Gtk.WrapMode.NONE)
        self._w_list.get_buffer().set_text(self.profile.split_list or "")
        sw = Gtk.ScrolledWindow(child=self._w_list, min_content_height=200,
                                  vexpand=True, css_classes=["card"])
        list_grp.add(sw)

        action_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6,
                              halign=Gtk.Align.END, margin_top=6)
        import_btn = Gtk.Button(label="Import .txt…")
        import_btn.connect("clicked", self._import_list)
        clear_btn = Gtk.Button(label="Clear", css_classes=["destructive-action"])
        clear_btn.connect("clicked", lambda _b: self._w_list.get_buffer().set_text(""))
        action_box.append(import_btn)
        action_box.append(clear_btn)
        list_grp.add(action_box)
        page.add(list_grp)
        return page

    def _on_mode_changed(self, btn: Gtk.CheckButton, mode: str) -> None:
        if btn.get_active():
            self.profile.split_mode = mode  # type: ignore[assignment]

    def _import_list(self, _btn) -> None:
        chooser = Gtk.FileDialog(title="Import IP list", modal=True)
        flt = Gtk.FileFilter(name="Text files")
        flt.add_pattern("*.txt")
        flt.add_pattern("*.list")
        filters = Gtk.FilterListModel.new(None, flt)
        chooser.set_filters(filters)

        def cb(d, res):
            try:
                f = d.open_finish(res)
                path = f.get_path()
                with open(path, encoding="utf-8") as fh:
                    text = fh.read()
                self._w_list.get_buffer().set_text(text)
            except GLib.Error:
                pass

        chooser.open(self.get_root(), None, cb)

    # ------------- Logs -------------
    def _page_logs(self) -> Adw.PreferencesPage:
        page = Adw.PreferencesPage(title="Logs", icon_name="utilities-system-monitor-symbolic")
        grp = Adw.PreferencesGroup(title="Application log",
                                    description="From this client only; for tunnel logs see `journalctl -u systemd-resolved`")
        self._log_view = Gtk.TextView(monospace=True, editable=False, cursor_visible=False,
                                         top_margin=8, bottom_margin=8,
                                         left_margin=8, right_margin=8,
                                         wrap_mode=Gtk.WrapMode.WORD_CHAR)
        sw = Gtk.ScrolledWindow(child=self._log_view, min_content_height=320,
                                  vexpand=True, css_classes=["card"])
        grp.add(sw)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6,
                       halign=Gtk.Align.END, margin_top=6)
        refresh = Gtk.Button(label="Refresh")
        refresh.connect("clicked", lambda _b: self._reload_log())
        clear = Gtk.Button(label="Clear", css_classes=["destructive-action"])
        clear.connect("clicked", lambda _b: (log.clear(), self._reload_log()))
        bar.append(refresh); bar.append(clear)
        grp.add(bar)
        page.add(grp)
        self._reload_log()
        return page

    def _reload_log(self) -> None:
        lines = []
        for r in log.tail(500):
            extra = " ".join(f"{k}={v}" for k, v in r.items()
                              if k not in ("ts", "level", "msg"))
            lines.append(f"{r['ts']}  [{r['level']:5}] {r['msg']}  {extra}".rstrip())
        self._log_view.get_buffer().set_text("\n".join(lines))

    # ------------- save -------------
    def _do_save(self, *_a) -> None:
        p = self.profile

        def _opt_int(sb: Gtk.SpinButton) -> int | None:
            v = int(sb.get_value())
            return v if v != 0 else None

        p.name = self._w_name.get_text().strip() or p.name
        p.host = self._w_host.get_text().strip() or p.host
        p.port = int(self._w_port.get_value())
        p.dns = (self._w_dns1.get_text().strip(), self._w_dns2.get_text().strip())
        p.mtu = int(self._w_mtu.get_value())
        p.persistent_keepalive = int(self._w_ka.get_value())
        p.jc = _opt_int(self._w_jc)
        p.jmin = _opt_int(self._w_jmin)
        p.jmax = _opt_int(self._w_jmax)
        p.s1 = _opt_int(self._w_s1)
        p.s2 = _opt_int(self._w_s2)
        p.h1 = _opt_int(self._w_h1)
        p.h2 = _opt_int(self._w_h2)
        p.h3 = _opt_int(self._w_h3)
        p.h4 = _opt_int(self._w_h4)

        buf = self._w_list.get_buffer()
        p.split_list = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False)

        log.info("profile.edit", profile=p.name, split_mode=p.split_mode)
        self.on_save(p)
