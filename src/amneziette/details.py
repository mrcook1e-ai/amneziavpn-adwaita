"""Read-only connection parameters page.

Shows all fields from the .conf as non-editable rows.
No modals, no editing — pure display.
"""
from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from .vpn_url import Profile, parse_conf_fields

# Fields we want to show and their display names (in order)
_IFACE_FIELDS: list[tuple[str, str]] = [
    ("Interface.Address",           "Client address"),
    ("Interface.DNS",               "DNS"),
    ("Interface.MTU",               "MTU"),
    ("Interface.Jc",                "Jc — junk count"),
    ("Interface.Jmin",              "Jmin"),
    ("Interface.Jmax",              "Jmax"),
    ("Interface.S1",                "S1"),
    ("Interface.S2",                "S2"),
    ("Interface.H1",                "H1"),
    ("Interface.H2",                "H2"),
    ("Interface.H3",                "H3"),
    ("Interface.H4",                "H4"),
    # AWG 2.0 fields
    ("Interface.S3",                "S3"),
    ("Interface.S4",                "S4"),
    ("Interface.I1",                "I1 — CPS init"),
    ("Interface.I2",                "I2"),
    ("Interface.I3",                "I3"),
    ("Interface.I4",                "I4"),
    ("Interface.I5",                "I5"),
]

_PEER_FIELDS: list[tuple[str, str]] = [
    ("Peer.Endpoint",               "Endpoint"),
    ("Peer.PublicKey",              "Server public key"),
    ("Peer.AllowedIPs",             "Allowed IPs"),
    ("Peer.PersistentKeepalive",    "Keepalive"),
]

# Fields whose value should be truncated in the middle (long keys)
_TRUNCATE_KEYS = {"Peer.PublicKey", "Interface.PrivateKey"}


def _truncate(s: str, max_len: int = 44) -> str:
    if len(s) <= max_len:
        return s
    half = (max_len - 3) // 2
    return s[:half] + "…" + s[-half:]


def _value_row(title: str, value: str, truncate: bool = False) -> Adw.ActionRow:
    row = Adw.ActionRow(title=title)
    row.add_css_class("amz-mono-row")
    display = (_truncate(value) if truncate else value) or "—"
    # escape < > & so GTK doesn't try to parse AWG field values as Pango markup
    row.set_subtitle(GLib.markup_escape_text(display))
    row.set_subtitle_selectable(True)
    row.set_activatable(False)
    return row


class DetailsPage(Gtk.Box):
    """Read-only parameters view — one row per .conf field."""

    def __init__(self) -> None:
        super().__init__(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=0,
            margin_top=16,
            margin_bottom=24,
            margin_start=16,
            margin_end=16,
        )
        self._placeholder = Adw.StatusPage(
            icon_name="dialog-information-symbolic",
            title="No profile selected",
            vexpand=True,
        )
        self.append(self._placeholder)

        self._content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=20)
        self._content.set_visible(False)
        self.append(self._content)

        self._iface_group = Adw.PreferencesGroup(title="Interface")
        self._peer_group  = Adw.PreferencesGroup(title="Peer")
        self._meta_group  = Adw.PreferencesGroup(title="Profile")

        self._content.append(self._meta_group)
        self._content.append(self._iface_group)
        self._content.append(self._peer_group)

        # pre-create rows we'll fill in set_profile()
        self._meta_rows: dict[str, Adw.ActionRow] = {}
        self._iface_rows: dict[str, Adw.ActionRow] = {}
        self._peer_rows:  dict[str, Adw.ActionRow] = {}

        # meta rows
        for key, label in [("name", "Name"), ("host_port", "Endpoint (from URL)")]:
            r = _value_row(label, "")
            self._meta_group.add(r)
            self._meta_rows[key] = r

        # interface rows
        for key, label in _IFACE_FIELDS:
            r = _value_row(label, "", truncate=(key in _TRUNCATE_KEYS))
            self._iface_group.add(r)
            self._iface_rows[key] = r

        # peer rows
        for key, label in _PEER_FIELDS:
            r = _value_row(label, "", truncate=(key in _TRUNCATE_KEYS))
            self._peer_group.add(r)
            self._peer_rows[key] = r

    def set_profile(self, p: Profile) -> None:
        self._placeholder.set_visible(False)
        self._content.set_visible(True)

        fields = parse_conf_fields(p.conf)

        self._meta_rows["name"].set_subtitle(p.name or "—")
        self._meta_rows["host_port"].set_subtitle(p.host_port() or "—")

        for key, _label in _IFACE_FIELDS:
            val = fields.get(key, "")
            row = self._iface_rows[key]
            display = (_truncate(val) if key in _TRUNCATE_KEYS else val) or "—"
            row.set_subtitle(GLib.markup_escape_text(display))
            row.set_visible(bool(val))

        for key, _label in _PEER_FIELDS:
            val = fields.get(key, "")
            row = self._peer_rows[key]
            display = (_truncate(val) if key in _TRUNCATE_KEYS else val) or "—"
            row.set_subtitle(GLib.markup_escape_text(display))
            row.set_visible(bool(val))
