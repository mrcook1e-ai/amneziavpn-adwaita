"""GTK4 + libadwaita main window."""
from __future__ import annotations

import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from . import log, store, tunnel
from .prefs import ProfileDialog
from .vpn_url import Profile, build_conf, decode


def _iface_for(idx: int) -> str:
    """Linux iface names are capped at 15 chars; use a stable short slot."""
    return f"awg{idx}"


class MainWindow(Adw.ApplicationWindow):
    def __init__(self, app: Adw.Application):
        super().__init__(application=app, title="Amneziette",
                          default_width=560, default_height=680)

        self.profiles: list[Profile] = store.load()

        toolbar = Adw.ToolbarView()

        header = Adw.HeaderBar()
        add_btn = Gtk.Button.new_from_icon_name("list-add-symbolic")
        add_btn.set_tooltip_text("Import vpn:// key")
        add_btn.connect("clicked", self._on_import_clicked)
        header.pack_start(add_btn)
        toolbar.add_top_bar(header)

        self.toasts = Adw.ToastOverlay()
        self.set_content(self.toasts)
        self.toasts.set_child(toolbar)

        self.status_page = Adw.StatusPage(
            icon_name="network-vpn-symbolic",
            title="No profiles yet",
            description="Click + and paste a vpn://… key",
        )

        self.list_box = Gtk.ListBox(
            selection_mode=Gtk.SelectionMode.NONE,
            css_classes=["boxed-list"],
        )
        list_clamp = Adw.Clamp(maximum_size=520, child=self.list_box,
                                margin_top=12, margin_bottom=12,
                                margin_start=12, margin_end=12)

        self.stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE)
        self.stack.add_named(self.status_page, "empty")
        self.stack.add_named(list_clamp, "list")
        toolbar.set_content(self.stack)

        self._render_profiles()

    # ------------- rendering -------------
    def _render_profiles(self) -> None:
        child = self.list_box.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.list_box.remove(child)
            child = nxt

        if not self.profiles:
            self.stack.set_visible_child_name("empty")
            return

        self.stack.set_visible_child_name("list")
        for idx, p in enumerate(self.profiles):
            self.list_box.append(self._row_for(idx, p))

    def _row_for(self, idx: int, p: Profile) -> Adw.ActionRow:
        row = Adw.ActionRow(title=p.name,
                             subtitle=f"{p.host_port()} · {p.split_mode}")
        iface = _iface_for(idx)

        is_active = tunnel.is_up(iface)
        switch = Gtk.Switch(valign=Gtk.Align.CENTER, active=is_active, state=is_active)
        switch.connect("state-set", self._on_toggle, iface, p)
        row.add_suffix(switch)

        edit_btn = Gtk.Button(icon_name="document-edit-symbolic",
                               valign=Gtk.Align.CENTER, css_classes=["flat"])
        edit_btn.set_tooltip_text("Edit profile")
        edit_btn.connect("clicked", self._on_edit, idx, iface)
        row.add_suffix(edit_btn)

        delete_btn = Gtk.Button(icon_name="user-trash-symbolic",
                                 valign=Gtk.Align.CENTER, css_classes=["flat"])
        delete_btn.set_tooltip_text("Delete")
        delete_btn.connect("clicked", self._on_delete, idx)
        row.add_suffix(delete_btn)

        return row

    # ------------- actions -------------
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
        self._render_profiles()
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
        self._render_profiles()

    def _on_edit(self, _btn, idx: int, iface: str) -> None:
        if not (0 <= idx < len(self.profiles)):
            return
        was_up = tunnel.is_up(iface)

        def on_save(p: Profile) -> None:
            store.save(self.profiles)
            self._render_profiles()
            self._toast(f"Saved “{p.name}”")
            if was_up:
                self._reapply(iface, p)

        dlg = ProfileDialog(self.profiles[idx], on_save, connected=was_up)
        dlg.present(self)

    def _reapply(self, iface: str, p: Profile) -> None:
        """Reload the tunnel with a new conf without dropping connectivity for long."""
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

    def _on_toggle(self, switch: Gtk.Switch, state: bool, iface: str, p: Profile) -> bool:
        switch.set_sensitive(False)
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
                switch.set_sensitive(True)
                if err:
                    switch.set_state(not state)
                    self._toast(f"{'Connect' if state else 'Disconnect'} failed: {err}")
                else:
                    switch.set_state(state)
                    self._toast("Connected" if state else "Disconnected")
                return False

            GLib.idle_add(done)

        threading.Thread(target=worker, daemon=True).start()
        return True  # state is set asynchronously via set_state()

    # ------------- helpers -------------
    def _toast(self, text: str) -> None:
        self.toasts.add_toast(Adw.Toast(title=text, timeout=2))
