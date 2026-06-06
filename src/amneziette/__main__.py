"""Entry point: `python -m amneziette`."""
from __future__ import annotations

import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw  # noqa: E402

from .window import MainWindow


class App(Adw.Application):
    def __init__(self):
        super().__init__(application_id="org.mrcook1e.Amneziette")

    def do_activate(self):
        win = self.props.active_window or MainWindow(self)
        win.present()


def main() -> int:
    return App().run(sys.argv)


if __name__ == "__main__":
    raise SystemExit(main())
