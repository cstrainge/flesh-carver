"""How the window of the disk image looks. For dmgbuild, see build.sh."""

app = defines["app"]  # noqa: F821, dmgbuild puts it there
format = "ULMO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "crates/flesh-carver/icon/mac.icns"
# dmgbuild takes window@2x.png, for dense screens, by itself.
background = "packaging/mac/window.png"
window_rect = ((200, 200), (660, 468))
default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
icon_size = 128
text_size = 13
icon_locations = {"Flesh Carver.app": (170, 250), "Applications": (490, 250)}
# No `hide_extensions` for the app: that puts a mark on it, and macOS then calls its signature broken.
