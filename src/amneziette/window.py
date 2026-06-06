"""GTK4 + libadwaita main window."""
from __future__ import annotations

import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from . import store, tunnel
from .vpn_url import Profile, decode, effective_conf

def _iface_for(name: str, idx: int) -> str:
    """Linux iface names are capped at 15 chars; use a stable short slot."""
    return f"awg{idx}"


class MainWindow(Adw.ApplicationWindow):
    def __init__(self, app: Adw.Application):
        super().__init__(application=app, title="Amneziette", default_width=520, default_height=620)

        self.profiles: list[Profile] = store.load()
        self.active_iface: str | None = None

        toolbar = Adw.ToolbarView()
        self.set_content(toolbar)

        header = Adw.HeaderBar()
        add_btn = Gtk.Button.new_from_icon_name("list-add-symbolic")
        add_btn.set_tooltip_text("Import vpn:// key")
        add_btn.connect("clicked", self._on_import_clicked)
        header.pack_start(add_btn)
        toolbar.add_top_bar(header)

        self.status_page = Adw.StatusPage(
            icon_name="network-vpn-symbolic",
            title="No profiles yet",
            description="Click + and paste a vpn://… key",
        )

        self.list_box = Gtk.ListBox(
            selection_mode=Gtk.SelectionMode.NONE,
            css_classes=["boxed-list"],
        )
        list_clamp = Adw.Clamp(maximum_size=480, child=self.list_box, margin_top=12,
                                margin_bottom=12, margin_start=12, margin_end=12)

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
        row = Adw.ActionRow(title=p.name, subtitle=f"{p.host}:{p.port}")
        iface = _iface_for(p.name, idx)

        is_active = tunnel.is_up(iface)
        switch = Gtk.Switch(valign=Gtk.Align.CENTER, active=is_active)
        switch.connect("state-set", self._on_toggle, iface, p)
        row.add_suffix(switch)

        delete_btn = Gtk.Button(icon_name="user-trash-symbolic",
                                 valign=Gtk.Align.CENTER,
                                 css_classes=["flat"])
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

    def _on_import_response(self, dialog, response: str, entry: Gtk.Entry) -> None:
        if response != "import":
            return
        text = entry.get_text().strip()
        if not text.startswith("vpn://"):
            self._toast("Not a vpn:// key")
            return
        try:
            profile = decode(text)
        except Exception as exc:  # noqa: BLE001
            self._toast(f"Decode failed: {exc}")
            return
        self.profiles.append(profile)
        store.save(self.profiles)
        self._render_profiles()
        self._toast(f"Imported “{profile.name}”")

    def _on_delete(self, _btn, idx: int) -> None:
        if 0 <= idx < len(self.profiles):
            del self.profiles[idx]
            store.save(self.profiles)
            self._render_profiles()

    def _on_toggle(self, switch: Gtk.Switch, state: bool, iface: str, p: Profile) -> bool:
        switch.set_sensitive(False)
        print(f"[toggle] iface={iface} -> {state}")

        def worker():
            err: str | None = None
            try:
                if state:
                    tunnel.install_conf(iface, effective_conf(p))
                    tunnel.up(iface)
                else:
                    tunnel.down(iface)
            except Exception as exc:  # noqa: BLE001
                err = str(exc)
                print(f"[toggle] ERROR: {exc}")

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
        return True  # we set state asynchronously via set_state()

    # ------------- helpers -------------
    def _toast(self, text: str) -> None:
        overlay = self.get_content()
        # ToolbarView doesn't host toasts directly; pop simple AlertDialog for now.
        # TODO: wrap content into Adw.ToastOverlay for nicer UX.
        print(f"[toast] {text}")
