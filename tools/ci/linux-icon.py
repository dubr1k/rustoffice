"""Значок из системного меню GTK и фактические пиксели окна под Xvfb."""
from pathlib import Path
from subprocess import Popen
from time import monotonic, sleep

import gi
from PIL import Image
from Xlib import X, Xatom, display, error

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gio, Gtk

icons = Path("packaging/linux/icons")
prefix = Path.home() / ".local"
Gtk.init()
app = Gio.DesktopAppInfo.new("rustoffice.desktop")
if not app or app.get_startup_wm_class() != "rustoffice":
    raise SystemExit("Missing desktop entry or unexpected StartupWMClass")
theme = Gtk.IconTheme.get_for_display(Gdk.Display.get_default())
for size in (16, 32, 128, 256):
    icon = theme.lookup_by_gicon(app.get_icon(), size, 1, Gtk.TextDirection.NONE,
                                 Gtk.IconLookupFlags.FORCE_REGULAR)
    path = Path(icon.get_file().get_path())
    if not path.is_relative_to(prefix) or path.read_bytes() != (icons / f"{size}.png").read_bytes():
        raise SystemExit(f"Unexpected menu icon at {size}px: {path}")
    print(f"GTK menu: {path}", flush=True)


def verify_window(process):
    screen = display.Display()
    pid_key = screen.intern_atom("_NET_WM_PID")
    icon_key = screen.intern_atom("_NET_WM_ICON")
    with Image.open(icons / "256.png") as picture:
        expected = [256, 256] + [
            (a << 24) | (r << 16) | (g << 8) | b
            for r, g, b, a in picture.convert("RGBA").getdata()
        ]
    deadline = monotonic() + 45
    while monotonic() < deadline:
        status = process.poll()
        if status is not None:
            raise SystemExit(f"RustOffice exited before the window appeared: {status}")
        for win in screen.screen().root.query_tree().children:
            try:
                owner = win.get_full_property(pid_key, Xatom.CARDINAL)
                if not owner or owner.value[0] != process.pid or win.get_attributes().map_state != X.IsViewable:
                    continue
                classes = win.get_wm_class()
                icon = win.get_full_property(icon_key, Xatom.CARDINAL, len(expected))
            except error.BadWindow:
                continue
            if not icon:
                continue
            if not classes or classes[1] != app.get_startup_wm_class():
                raise SystemExit(f"Unexpected WM_CLASS: {classes}")
            if icon.format != 32 or list(icon.value) != expected:
                raise SystemExit("Unexpected window icon")
            print(f"X11: WM_CLASS={classes}, _NET_WM_ICON matches all 65536 pixels")
            return
        sleep(0.25)
    raise SystemExit("No visible RustOffice window with an icon")


with Popen([prefix / "bin/rustoffice-desktop"]) as desktop:
    try:
        verify_window(desktop)
    finally:
        desktop.terminate()
