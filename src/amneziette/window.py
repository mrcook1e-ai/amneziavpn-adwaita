"""GTK4 + libadwaita main window — cockpit-style dashboard."""
from __future__ import annotations

import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from . import log, store, tunnel
from .cockpit import Cockpit
from .prefs import ProfileDialog
from .vpn_url import Profile, build_conf, decode


def _iface_for(idx: int) -> str:
    return f"awg{idx}"


class MainWindow(Adw.ApplicationWindow):
    def __init__(self, app: Adw.Application):
        super().__init__(application=app, title="amneziette",
                          default_width=1080, default_height=720)

        self.profiles: list[Profile] = store.load()
        self.selected: int | None = 0 if self.profiles else None

        self.toasts = Adw.ToastOverlay()
        self.set_content(self.toasts)

        self.split = Adw.NavigationSplitView()
        self.split.set_min_sidebar_width(280)
        self.split.set_max_sidebar_width(360)
        self.split.set_sidebar_width_fraction(0.32)
        self.toasts.set_child(self.split)

        self.split.set_sidebar(self._build_sidebar())
        self.split.set_content(self._build_content())

        self._render_sidebar()
        self._show_selected()

    # ===== sidebar =====
    def _build_sidebar(self) -> Adw.NavigationPage:
        toolbar = Adw.ToolbarView()
        header = Adw.HeaderBar()
        header.set_title_widget(Gtk.Label(label="amneziette", css_classes=["title-4"]))

        add_btn = Gtk.Button.new_from_icon_name("list-add-symbolic")
        add_btn.set_tooltip_text("Import vpn:// key")
        add_btn.connect("clicked", self._on_import_clicked)
        header.pack_start(add_btn)

        menu_btn = Gtk.MenuButton(icon_name="view-more-symbolic")
        menu_model = Adw.PreferencesPage()  # placeholder for future actions
        del menu_model
        header.pack_end(menu_btn)

        toolbar.add_top_bar(header)

        self._sidebar_list = Gtk.ListBox(selection_mode=Gtk.SelectionMode.SINGLE,
                                            css_classes=["navigation-sidebar"])
        self._sidebar_list.connect("row-activated", self._on_sidebar_activate)

        sw = Gtk.ScrolledWindow(child=self._sidebar_list, vexpand=True,
                                  hscrollbar_policy=Gtk.PolicyType.NEVER)
        toolbar.set_content(sw)
        return Adw.NavigationPage(child=toolbar, title="Servers")

    def _render_sidebar(self) -> None:
        # clear
        child = self._sidebar_list.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self._sidebar_list.remove(child)
            child = nxt

        for idx, p in enumerate(self.profiles):
            self._sidebar_list.append(self._sidebar_row(idx, p))

        if self.selected is not None:
            row = self._sidebar_list.get_row_at_index(self.selected)
            if row:
                self._sidebar_list.select_row(row)

    def _sidebar_row(self, idx: int, p: Profile) -> Gtk.ListBoxRow:
        row = Gtk.ListBoxRow(css_classes=["amz-server-row"])

        box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        # status dot
        dot = Gtk.Box(css_classes=["amz-dot"])
        dot.add_css_class("up" if tunnel.is_up(_iface_for(idx)) else "down")
        dot.set_valign(Gtk.Align.CENTER)
        box.append(dot)

        text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        name = Gtk.Label(label=p.name, xalign=0, css_classes=["amz-server-name"])
        host = Gtk.Label(label=p.host_port(), xalign=0, css_classes=["amz-server-host"])
        name.set_ellipsize(3)  # END
        host.set_ellipsize(3)
        text.append(name)
        text.append(host)
        box.append(text)

        del_btn = Gtk.Button(icon_name="user-trash-symbolic",
                               valign=Gtk.Align.CENTER, css_classes=["flat"])
        del_btn.set_tooltip_text("Delete")
        del_btn.connect("clicked", self._on_delete, idx)
        box.append(del_btn)

        row.set_child(box)
        row._idx = idx  # type: ignore[attr-defined]
        return row

    def _on_sidebar_activate(self, _list, row: Gtk.ListBoxRow) -> None:
        idx = getattr(row, "_idx", None)
        if idx is None:
            return
        self.selected = idx
        self._show_selected()

    # ===== content =====
    def _build_content(self) -> Adw.NavigationPage:
        toolbar = Adw.ToolbarView()
        header = Adw.HeaderBar()
        toolbar.add_top_bar(header)

        self._content_stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE)
        self._empty = Adw.StatusPage(
            icon_name="network-vpn-symbolic",
            title="No tunnel selected",
            description="Import a vpn://… key or pick a server on the left",
        )
        self._content_stack.add_named(self._empty, "empty")
        toolbar.set_content(self._content_stack)

        self._cockpit: Cockpit | None = None
        return Adw.NavigationPage(child=toolbar, title="Tunnel")

    def _show_selected(self) -> None:
        if self.selected is None or not self.profiles:
            self._content_stack.set_visible_child_name("empty")
            return

        idx = self.selected
        p = self.profiles[idx]
        iface = _iface_for(idx)

        if self._cockpit is None:
            self._cockpit = Cockpit(p, iface,
                                       on_toggle=lambda state: self._toggle(idx, iface, p, state),
                                       on_edit=lambda: self._on_edit(idx, iface))
            sw = Gtk.ScrolledWindow(child=self._cockpit, vexpand=True)
            self._content_stack.add_named(sw, "cockpit")
        else:
            self._cockpit.set_profile(p, iface)
            self._cockpit.on_toggle = lambda state: self._toggle(idx, iface, p, state)
            self._cockpit.on_edit = lambda: self._on_edit(idx, iface)

        self._content_stack.set_visible_child_name("cockpit")

    # ===== actions =====
    def _on_import_clicked(self, _btn) -> None:
        dialog = Adw.AlertDialog(heading="Import VPN key",
                                  body="Paste your vpn://… connection key:")
        entry = Gtk.Entry(placeholder_text="vpn://…", margin_top=8, hexpand=True)
        dialog.set_extra_child(entry)
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("import", "Import")
        dialog.set_response_appearance("import", Adw.ResponseAppearance.SUGGESTED)
        dialog.set_default_response("import")
        dialog.connect("response", self._on_import_response, entry)
        dialog.present(self)

    def _on_import_response(self, _dialog, response: str, entry: Gtk.Entry) -> None:
        if response != "import":
            return
        text = entry.get_text().strip()
        if not text.startswith("vpn://"):
            self._toast("Not a vpn:// key")
            return
        try:
            profile = decode(text)
        except Exception as exc:  # noqa: BLE001
            log.error("import.fail", error=str(exc))
            self._toast(f"Decode failed: {exc}")
            return
        self.profiles.append(profile)
        store.save(self.profiles)
        log.info("import.ok", profile=profile.name, host=profile.host_port())
        self.selected = len(self.profiles) - 1
        self._render_sidebar()
        self._show_selected()
        self._toast(f"Imported “{profile.name}”")

    def _on_delete(self, _btn, idx: int) -> None:
        if not (0 <= idx < len(self.profiles)):
            return
        name = self.profiles[idx].name
        iface = _iface_for(idx)
        if tunnel.is_up(iface):
            try:
                tunnel.down(iface)
            except Exception:  # noqa: BLE001
                pass
        del self.profiles[idx]
        store.save(self.profiles)
        log.info("profile.delete", profile=name)
        if not self.profiles:
            self.selected = None
        else:
            self.selected = min(idx, len(self.profiles) - 1)
        self._render_sidebar()
        self._show_selected()

    def _on_edit(self, idx: int, iface: str) -> None:
        if not (0 <= idx < len(self.profiles)):
            return
        was_up = tunnel.is_up(iface)

        def on_save(p: Profile) -> None:
            store.save(self.profiles)
            self._render_sidebar()
            self._show_selected()
            self._toast(f"Saved “{p.name}”")
            if was_up:
                self._reapply(iface, p)

        dlg = ProfileDialog(self.profiles[idx], on_save, connected=was_up)
        dlg.present(self)

    def _reapply(self, iface: str, p: Profile) -> None:
        def worker():
            err = None
            try:
                tunnel.down(iface)
                tunnel.install_conf(iface, build_conf(p))
                tunnel.up(iface)
            except Exception as exc:  # noqa: BLE001
                err = str(exc)
            GLib.idle_add(lambda: (self._toast("Reconnected" if not err else f"Reconnect failed: {err}"), False))
        threading.Thread(target=worker, daemon=True).start()

    def _toggle(self, idx: int, iface: str, p: Profile, state: bool) -> None:
        log.info("toggle", iface=iface, on=state, profile=p.name)

        def worker():
            err: str | None = None
            try:
                if state:
                    tunnel.install_conf(iface, build_conf(p))
                    tunnel.up(iface)
                else:
                    tunnel.down(iface)
            except Exception as exc:  # noqa: BLE001
                err = str(exc)
                log.error("toggle.fail", iface=iface, on=state, error=err)

            def done():
                if err:
                    self._toast(f"{'Connect' if state else 'Disconnect'} failed: {err}")
                else:
                    self._toast("Connected" if state else "Disconnected")
                self._render_sidebar()
                if self._cockpit:
                    self._cockpit._refresh_state()
                return False

            GLib.idle_add(done)

        threading.Thread(target=worker, daemon=True).start()

    # ===== helpers =====
    def _toast(self, text: str) -> None:
        self.toasts.add_toast(Adw.Toast(title=text, timeout=2))
