#!/usr/bin/env bash
# Opens a small GNOME desktop in a window, with the widget in it. No logout needed. Close the window to stop.
export MUTTER_DEBUG_DUMMY_MODE_SPECS="${1:-1280x800}"
exec dbus-run-session -- gnome-shell --nested --wayland --wayland-display ucap-try
