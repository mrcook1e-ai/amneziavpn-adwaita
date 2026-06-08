"""Main window — NavigationSplitView + ViewStack tabs.

No modal dialogs for application-level actions.
Import: inline Revealer in sidebar.
Right pane: Dashboard / Details / Routing / Logs tabs.
"""
from __future__ import annotations

import threading
from threading import Lock

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gio, Gtk  # noqa: E402

from . import log, store, tunnel
from .cockpit import Cockpit
from .details import DetailsPage
from .log_page import LogPage
from .routing import RoutingPage
from .vpn_url import Profile, build_conf, decode


def _iface_for(idx: int) -> str:
    return f"awg{idx}"


class MainWindow(Adw.ApplicationWindow):
    def __init__(self, app: Adw.Application) -> None:
        super().__init__(application=app, title="amneziette",
                         default_width=960, default_height=680)

        self.profiles: list[Profile] = store.load()
        self.selected: int | None = 0 if self.profiles else None
        self._tunnel_lock = Lock()   # prevents concurrent up/down/reapply

        self.toasts = Adw.ToastOverlay()
        self.set_content(self.toasts)

        self.split = Adw.NavigationSplitView()
        self.split.set_min_sidebar_width(270)
        self.split.set_max_sidebar_width(340)
        self.split.set_sidebar_width_fraction(0.27)
        self.toasts.set_child(self.split)

        self.split.set_sidebar(self._build_sidebar())
        self.split.set_content(self._build_content())

        self._render_sidebar()
        self._show_selected()

    # ================================================================
    # Sidebar
    # ================================================================
    def _build_sidebar(self) -> Adw.NavigationPage:
        toolbar = Adw.ToolbarView()

        # -- header --
        header = Adw.HeaderBar()
        header.set_title_widget(Gtk.Label(label="amneziette", css_classes=["title-4"]))

        self._import_toggle = Gtk.ToggleButton(
            icon_name="list-add-symbolic",
            tooltip_text="Add server",
        )
        self._import_toggle.connect("toggled", self._on_import_toggle)
        header.pack_start(self._import_toggle)
        toolbar.add_top_bar(header)

        # -- import revealer --
        self._import_revealer = self._build_import_revealer()

        # -- profile list --
        self._sidebar_list = Gtk.ListBox(
            selection_mode=Gtk.SelectionMode.SINGLE,
            css_classes=["navigation-sidebar"],
        )
        self._sidebar_list.connect("row-activated", self._on_sidebar_activate)

        sw = Gtk.ScrolledWindow(
            child=self._sidebar_list,
            vexpand=True,
            hscrollbar_policy=Gtk.PolicyType.NEVER,
        )

        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        body.append(self._import_revealer)
        body.append(sw)
        toolbar.set_content(body)

        return Adw.NavigationPage(child=toolbar, title="Servers")

    def _build_import_revealer(self) -> Gtk.Revealer:
        box = Gtk.Box(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=8,
            margin_top=10,
            margin_bottom=10,
            margin_start=10,
            margin_end=10,
            css_classes=["amz-import-box"],
        )

        lb = Gtk.ListBox(css_classes=["boxed-list"])
        lb.set_selection_mode(Gtk.SelectionMode.NONE)

        self._url_entry = Adw.EntryRow(title="vpn:// link")
        self._url_entry.set_input_hints(Gtk.InputHints.NO_SPELLCHECK)
        self._url_entry.connect("entry-activated", self._on_url_import)

        go_btn = Gtk.Button(
            icon_name="go-next-symbolic",
            tooltip_text="Import URL",
            css_classes=["suggested-action"],
            valign=Gtk.Align.CENTER,
        )
        go_btn.connect("clicked", self._on_url_import)
        self._url_entry.add_suffix(go_btn)
        lb.append(self._url_entry)

        file_row = Adw.ActionRow(title="Import from file…")
        file_row.add_prefix(Gtk.Image(icon_name="document-open-symbolic", pixel_size=16))
        file_row.set_activatable(True)
        file_row.connect("activated", self._on_file_import)
        lb.append(file_row)

        box.append(lb)
        box.append(Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL, margin_top=4))

        return Gtk.Revealer(
            child=box,
            transition_type=Gtk.RevealerTransitionType.SLIDE_DOWN,
            reveal_child=False,
        )

    def _render_sidebar(self) -> None:
        child = self._sidebar_list.get_first_child()
        while child:
            nxt = child.get_next_sibling()
            self._sidebar_list.remove(child)
            child = nxt

        for idx, p in enumerate(self.profiles):
            self._sidebar_list.append(self._make_sidebar_row(idx, p))

        if self.selected is not None:
            row = self._sidebar_list.get_row_at_index(self.selected)
            if row:
                self._sidebar_list.select_row(row)

    def _make_sidebar_row(self, idx: int, p: Profile) -> Gtk.ListBoxRow:
        row = Gtk.ListBoxRow(css_classes=["amz-server-row"])
        box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)

        dot = Gtk.Box(css_classes=["amz-dot"])
        dot.add_css_class("up" if tunnel.is_up(_iface_for(idx)) else "down")
        dot.set_valign(Gtk.Align.CENTER)
        box.append(dot)

        text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        name_lbl = Gtk.Label(label=p.name, xalign=0, css_classes=["amz-server-name"])
        host_lbl = Gtk.Label(label=p.host_port(), xalign=0, css_classes=["amz-server-host"])
        name_lbl.set_ellipsize(3)
        host_lbl.set_ellipsize(3)
        text.append(name_lbl)
        text.append(host_lbl)
        box.append(text)

        del_btn = Gtk.Button(
            icon_name="user-trash-symbolic",
            valign=Gtk.Align.CENTER,
            css_classes=["flat", "amz-del-btn"],
            tooltip_text="Delete",
        )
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

    # ================================================================
    # Content (right pane)
    # ================================================================
    def _build_content(self) -> Adw.NavigationPage:
        toolbar = Adw.ToolbarView()

        # header with ViewSwitcherTitle
        header = Adw.HeaderBar()
        self._switcher_title = Adw.ViewSwitcherTitle()
        header.set_title_widget(self._switcher_title)
        toolbar.add_top_bar(header)

        # outer stack: empty ↔ profile
        self._outer_stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE)

        _empty_btn = Gtk.Button(
            label="Add server",
            css_classes=["pill", "suggested-action"],
            halign=Gtk.Align.CENTER,
        )
        _empty_btn.connect("clicked", lambda _: self._import_toggle.set_active(True))
        empty = Adw.StatusPage(
            icon_name="network-vpn-symbolic",
            title="No server selected",
            description="Import a vpn:// link or a config file to get started",
            child=_empty_btn,
        )
        self._outer_stack.add_named(empty, "empty")

        # ViewStack (tabs)
        self._view_stack = Adw.ViewStack()
        self._switcher_title.set_stack(self._view_stack)

        # create pages (no profile yet — they handle that gracefully)
        self._cockpit  = Cockpit()
        self._details  = DetailsPage()
        self._routing  = RoutingPage(on_change=self._on_routing_change)
        self._log_page = LogPage()

        self._view_stack.add_titled_with_icon(
            Gtk.ScrolledWindow(child=self._cockpit,  vexpand=True),
            "dashboard", "Dashboard", "network-transmit-receive-symbolic",
        )
        self._view_stack.add_titled_with_icon(
            Gtk.ScrolledWindow(child=self._details,  vexpand=True),
            "details", "Details", "dialog-information-symbolic",
        )
        self._view_stack.add_titled_with_icon(
            Gtk.ScrolledWindow(child=self._routing,  vexpand=True),
            "routing", "Routing", "network-workgroup-symbolic",
        )
        self._view_stack.add_titled_with_icon(
            Gtk.ScrolledWindow(child=self._log_page, vexpand=True),
            "logs", "Logs", "utilities-system-monitor-symbolic",
        )

        self._outer_stack.add_named(self._view_stack, "profile")

        # ViewSwitcherBar for narrow widths
        switcher_bar = Adw.ViewSwitcherBar()
        switcher_bar.set_stack(self._view_stack)
        self._switcher_title.connect(
            "notify::title-visible",
            lambda *_: switcher_bar.set_reveal(self._switcher_title.get_title_visible()),
        )
        toolbar.add_bottom_bar(switcher_bar)
        toolbar.set_content(self._outer_stack)

        return Adw.NavigationPage(child=toolbar, title="Tunnel")

    def _show_selected(self) -> None:
        if self.selected is None or not self.profiles:
            self._outer_stack.set_visible_child_name("empty")
            return

        idx = self.selected
        p = self.profiles[idx]
        iface = _iface_for(idx)

        self._cockpit.set_profile(
            p, iface,
            on_toggle=lambda state: self._toggle(idx, iface, p, state),
        )
        self._details.set_profile(p)
        self._routing.set_profile(p)
        self._log_page.refresh()

        self._outer_stack.set_visible_child_name("profile")

    # ================================================================
    # Import
    # ================================================================
    def _on_import_toggle(self, btn: Gtk.ToggleButton) -> None:
        self._import_revealer.set_reveal_child(btn.get_active())
        if btn.get_active():
            self._url_entry.grab_focus()

    def _on_url_import(self, _w=None) -> None:
        text = self._url_entry.get_text().strip()
        if not text:
            return
        if not text.startswith("vpn://"):
            self._toast("Not a vpn:// key")
            return
        self._do_import(text)
        self._url_entry.set_text("")
        self._import_toggle.set_active(False)

    def _on_file_import(self, _btn) -> None:
        chooser = Gtk.FileDialog(title="Import VPN config")
        flt = Gtk.FileFilter(name="VPN config files (*.txt, *.vpn, *.conf)")
        flt.add_pattern("*.txt")
        flt.add_pattern("*.vpn")
        flt.add_pattern("*.conf")
        flt.add_mime_type("text/plain")
        flt_store = Gio.ListStore.new(Gtk.FileFilter)
        flt_store.append(flt)
        chooser.set_filters(flt_store)
        chooser.set_default_filter(flt)

        def cb(d, res):
            try:
                f = d.open_finish(res)
                raw = f.load_contents(None)[1].decode("utf-8", errors="replace")
                # find first vpn:// line
                for line in raw.splitlines():
                    stripped = line.strip()
                    if stripped.startswith("vpn://"):
                        GLib.idle_add(lambda t=stripped: (self._do_import(t), False))
                        return
                GLib.idle_add(lambda: (self._toast("No vpn:// key found in file"), False))
            except GLib.Error:
                pass

        chooser.open(self, None, cb)

    def _do_import(self, text: str) -> None:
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
        self._toast(f"Imported \"{profile.name}\"")

    # ================================================================
    # Delete
    # ================================================================
    def _on_delete(self, _btn, idx: int) -> None:
        if not (0 <= idx < len(self.profiles)):
            return
        name = self.profiles[idx].name
        dialog = Adw.AlertDialog(
            heading=f"Remove \"{name}\"?",
            body="The server will be removed from your list.",
        )
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("remove", "Remove")
        dialog.set_response_appearance("remove", Adw.ResponseAppearance.DESTRUCTIVE)
        dialog.set_default_response("cancel")
        dialog.set_close_response("cancel")
        dialog.connect("response", self._on_delete_response, idx)
        dialog.present(self)

    def _on_delete_response(self, _dialog, response: str, idx: int) -> None:
        if response != "remove":
            return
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

    # ================================================================
    # Tunnel operations
    # ================================================================
    def _on_routing_change(self, p: Profile) -> None:
        """Called by RoutingPage when DNS / split-tunnel settings change."""
        if self.selected is None:
            return
        self.profiles[self.selected] = p
        store.save(self.profiles)
        self._render_sidebar()
        iface = _iface_for(self.selected)
        if tunnel.is_up(iface):
            self._reapply(iface, p)

    def _toggle(self, idx: int, iface: str, p: Profile, state: bool) -> None:
        if not self._tunnel_lock.acquire(blocking=False):
            self._toast("Tunnel busy — please wait")
            return
        log.info("toggle", iface=iface, on=state, profile=p.name)

        def worker() -> None:
            err: str | None = None
            try:
                if state:
                    result = build_conf(p, iface)
                    tunnel.install_conf(iface, result.conf,
                                       postup=result.postup, postdown=result.postdown)
                    tunnel.up(iface)
                else:
                    tunnel.down(iface)
            except Exception as exc:  # noqa: BLE001
                err = str(exc)
                log.error("toggle.fail", iface=iface, on=state, error=err)
            finally:
                self._tunnel_lock.release()

            def done() -> bool:
                if err:
                    self._toast(f"{'Connect' if state else 'Disconnect'} failed: {err}")
                else:
                    self._toast("Connected" if state else "Disconnected")
                self._render_sidebar()
                self._cockpit._refresh_state()
                return False

            GLib.idle_add(done)

        threading.Thread(target=worker, daemon=True).start()

    def _reapply(self, iface: str, p: Profile) -> None:
        """Re-install and restart the tunnel with updated settings."""
        if not self._tunnel_lock.acquire(blocking=False):
            return   # another op in progress — skip silently
        def worker() -> None:
            err: str | None = None
            try:
                tunnel.down(iface)
                result = build_conf(p, iface)
                tunnel.install_conf(iface, result.conf,
                                   postup=result.postup, postdown=result.postdown)
                tunnel.up(iface)
            except Exception as exc:  # noqa: BLE001
                err = str(exc)
            finally:
                self._tunnel_lock.release()
            GLib.idle_add(lambda: (
                self._toast("Reconnected" if not err else f"Reconnect failed: {err}"),
                False,
            ))
        threading.Thread(target=worker, daemon=True).start()

    # ================================================================
    # Helpers
    # ================================================================
    def _toast(self, text: str) -> None:
        self.toasts.add_toast(Adw.Toast(title=text, timeout=2))
