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
from .obfuscation import gen_cfg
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

        # ── Generator ────────────────────────────────────────────────────
        grp_gen = Adw.PreferencesGroup(
            title="Parameter generator",
            description="Roll a fresh, protocol-valid obfuscation profile. "
                        "AWG 1.0 = no CPS (I1–I5). AWG 1.5/2.0 supports CPS chains.",
        )
        self._w_awg_ver = Adw.ComboRow(title="AmneziaWG version")
        ver_model = Gtk.StringList.new(["1.0", "1.5", "2.0"])
        self._w_awg_ver.set_model(ver_model)
        self._w_awg_ver.set_selected({"1.0": 0, "1.5": 1, "2.0": 2}.get(
            self.profile.awg_version, 2))
        grp_gen.add(self._w_awg_ver)

        self._w_intensity = Adw.ComboRow(title="Intensity",
                                           subtitle="Higher = larger / more frequent junk")
        self._w_intensity.set_model(Gtk.StringList.new(["low", "medium", "high"]))
        self._w_intensity.set_selected({"low": 0, "medium": 1, "high": 2}.get(
            self.profile.intensity, 1))
        grp_gen.add(self._w_intensity)

        self._w_router = Adw.SwitchRow(
            title="Router / low-power mode",
            subtitle="Tight caps for NanoPi / Keenetic / OpenWrt; disables I2–I5",
        )
        self._w_router.set_active(self.profile.router_mode)
        grp_gen.add(self._w_router)

        btn_row = Adw.ActionRow(title="Generate parameters",
                                 subtitle="Fills all fields below with a fresh set")
        gen_btn = Gtk.Button(label="Generate", valign=Gtk.Align.CENTER,
                               css_classes=["suggested-action", "pill"])
        gen_btn.connect("clicked", lambda _b: self._on_generate())
        btn_row.add_suffix(gen_btn)
        grp_gen.add(btn_row)

        reset_row = Adw.ActionRow(title="Reset to server defaults",
                                    subtitle="Clears all overrides; profile uses values from vpn:// key")
        reset_btn = Gtk.Button(label="Reset", valign=Gtk.Align.CENTER,
                                 css_classes=["destructive-action", "pill"])
        reset_btn.connect("clicked", lambda _b: self._on_reset())
        reset_row.add_suffix(reset_btn)
        grp_gen.add(reset_row)
        page.add(grp_gen)

        # ── Junk train ───────────────────────────────────────────────────
        grp_j = Adw.PreferencesGroup(title="Junk packets (Jc/Jmin/Jmax)",
                                      description="Random padding inserted into handshakes")
        jc_row, self._w_jc = _spin_row("Jc — junk packets count",
                                         "Number of junk packets per handshake (≥4 for AWG 1.0)",
                                         self.profile.jc, 0, 128)
        grp_j.add(jc_row)
        jmin_row, self._w_jmin = _spin_row("Jmin", "Minimum junk packet size",
                                              self.profile.jmin, 0, 1280)
        grp_j.add(jmin_row)
        jmax_row, self._w_jmax = _spin_row("Jmax", "Maximum junk packet size (Jmax > Jmin + 64; >81 for AWG 1.0)",
                                              self.profile.jmax, 0, 1280)
        grp_j.add(jmax_row)
        page.add(grp_j)

        # ── S1–S4 ────────────────────────────────────────────────────────
        grp_s = Adw.PreferencesGroup(
            title="Init headers (S1–S4)",
            description="Packet-size randomization. Rules: S1+56 ≠ S2, S1+56 ≠ S3, "
                        "S2+92 ≠ S3, S4 ≤ 32 recommended.",
        )
        s1_row, self._w_s1 = _spin_row("S1", "Handshake init padding",
                                         self.profile.s1, 0, 1280)
        grp_s.add(s1_row)
        s2_row, self._w_s2 = _spin_row("S2", "Handshake response padding",
                                         self.profile.s2, 0, 1280)
        grp_s.add(s2_row)
        s3_row, self._w_s3 = _spin_row("S3", "Cookie reply padding (AWG 2.0)",
                                         self.profile.s3, 0, 1132)
        grp_s.add(s3_row)
        s4_row, self._w_s4 = _spin_row("S4", "Transport data padding (AWG 2.0, ≤32 recommended)",
                                         self.profile.s4, 0, 128)
        grp_s.add(s4_row)
        page.add(grp_s)

        # ── H1–H4 (entries — AWG 2.0 supports "start-end" ranges) ───────
        grp_h = Adw.PreferencesGroup(
            title="Header magics (H1–H4)",
            description="Replaces standard WireGuard packet headers. "
                        "AWG 2.0 accepts ranges like 100000000-150000000.",
        )
        self._w_h1 = _entry_row("H1 — init magic",        self.profile.h1 or "")
        self._w_h2 = _entry_row("H2 — response magic",    self.profile.h2 or "")
        self._w_h3 = _entry_row("H3 — cookie magic",      self.profile.h3 or "")
        self._w_h4 = _entry_row("H4 — transport magic",   self.profile.h4 or "")
        grp_h.add(self._w_h1); grp_h.add(self._w_h2)
        grp_h.add(self._w_h3); grp_h.add(self._w_h4)
        page.add(grp_h)

        # ── CPS chain I1–I5 ─────────────────────────────────────────────
        grp_i = Adw.PreferencesGroup(
            title="CPS chain (I1–I5)",
            description="Custom Packet Signatures. AWG 1.5 / 2.0 only. "
                        "Format: <b 0xHEX><r N><rc N><c><t><rd N>",
        )
        self._w_i1 = _entry_row("I1", self.profile.i1 or "")
        self._w_i2 = _entry_row("I2", self.profile.i2 or "")
        self._w_i3 = _entry_row("I3", self.profile.i3 or "")
        self._w_i4 = _entry_row("I4", self.profile.i4 or "")
        self._w_i5 = _entry_row("I5", self.profile.i5 or "")
        grp_i.add(self._w_i1); grp_i.add(self._w_i2); grp_i.add(self._w_i3)
        grp_i.add(self._w_i4); grp_i.add(self._w_i5)
        page.add(grp_i)
        return page

    # ------------- generator actions -------------
    def _on_generate(self) -> None:
        versions = ["1.0", "1.5", "2.0"]
        intensities = ["low", "medium", "high"]
        ver = versions[self._w_awg_ver.get_selected()]
        intensity = intensities[self._w_intensity.get_selected()]
        router = self._w_router.get_active()
        mtu = int(self._w_mtu.get_value()) or 1280
        junk_level = int(self._w_jc.get_value()) or 5

        g = gen_cfg(version=ver, intensity=intensity, mtu=mtu,
                    junk_level=junk_level, router_mode=router)

        self._w_jc.set_value(g.jc)
        self._w_jmin.set_value(g.jmin)
        self._w_jmax.set_value(g.jmax)
        self._w_s1.set_value(g.s1)
        self._w_s2.set_value(g.s2)
        self._w_s3.set_value(g.s3)
        self._w_s4.set_value(g.s4)
        # AWG 2.0 = ranges; 1.x = single ints (still stored as string in conf)
        if ver == "2.0":
            self._w_h1.set_text(g.h1); self._w_h2.set_text(g.h2)
            self._w_h3.set_text(g.h3); self._w_h4.set_text(g.h4)
        else:
            self._w_h1.set_text(str(g.h1s)); self._w_h2.set_text(str(g.h2s))
            self._w_h3.set_text(str(g.h3s)); self._w_h4.set_text(str(g.h4s))
        self._w_i1.set_text(g.i1); self._w_i2.set_text(g.i2)
        self._w_i3.set_text(g.i3); self._w_i4.set_text(g.i4); self._w_i5.set_text(g.i5)
        log.info("obf.generate", version=ver, intensity=intensity, router=router)

    def _on_reset(self) -> None:
        for w in (self._w_jc, self._w_jmin, self._w_jmax,
                  self._w_s1, self._w_s2, self._w_s3, self._w_s4):
            w.set_value(0)
        for w in (self._w_h1, self._w_h2, self._w_h3, self._w_h4,
                  self._w_i1, self._w_i2, self._w_i3, self._w_i4, self._w_i5):
            w.set_text("")
        log.info("obf.reset")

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

        def _opt_str(e: Adw.EntryRow) -> str | None:
            v = e.get_text().strip()
            return v or None

        p.name = self._w_name.get_text().strip() or p.name
        p.host = self._w_host.get_text().strip() or p.host
        p.port = int(self._w_port.get_value())
        p.dns = (self._w_dns1.get_text().strip(), self._w_dns2.get_text().strip())
        p.mtu = int(self._w_mtu.get_value())
        p.persistent_keepalive = int(self._w_ka.get_value())

        # Generator metadata
        p.awg_version = ["1.0", "1.5", "2.0"][self._w_awg_ver.get_selected()]  # type: ignore[assignment]
        p.intensity = ["low", "medium", "high"][self._w_intensity.get_selected()]  # type: ignore[assignment]
        p.router_mode = self._w_router.get_active()

        p.jc = _opt_int(self._w_jc)
        p.jmin = _opt_int(self._w_jmin)
        p.jmax = _opt_int(self._w_jmax)
        p.s1 = _opt_int(self._w_s1)
        p.s2 = _opt_int(self._w_s2)
        p.s3 = _opt_int(self._w_s3)
        p.s4 = _opt_int(self._w_s4)
        p.h1 = _opt_str(self._w_h1)
        p.h2 = _opt_str(self._w_h2)
        p.h3 = _opt_str(self._w_h3)
        p.h4 = _opt_str(self._w_h4)
        p.i1 = _opt_str(self._w_i1)
        p.i2 = _opt_str(self._w_i2)
        p.i3 = _opt_str(self._w_i3)
        p.i4 = _opt_str(self._w_i4)
        p.i5 = _opt_str(self._w_i5)

        buf = self._w_list.get_buffer()
        p.split_list = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False)

        log.info("profile.edit", profile=p.name, split_mode=p.split_mode,
                  awg_version=p.awg_version)
        self.on_save(p)
