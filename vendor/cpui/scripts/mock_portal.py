"""A stand-in for the XDG desktop portal's Settings interface, for scripts/portal-test.sh.

It reports a dark color scheme, and switches to light 1.5 seconds after the first read.
"""
import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

INTERFACE = "org.freedesktop.portal.Settings"
NAMESPACE = "org.freedesktop.appearance"
KEY = "color-scheme"


class Settings(dbus.service.Object):
    scheduled = False

    @dbus.service.method(INTERFACE, in_signature="ss", out_signature="v")
    def Read(self, namespace, key):
        if not self.scheduled:
            self.scheduled = True
            GLib.timeout_add(1500, self.switch_to_light)
        # The real portal wraps the value in a variant twice.
        return dbus.UInt32(1, variant_level=2)

    @dbus.service.signal(INTERFACE, signature="ssv")
    def SettingChanged(self, namespace, key, value):
        pass

    def switch_to_light(self):
        self.SettingChanged(NAMESPACE, KEY, dbus.UInt32(2, variant_level=1))
        return False


dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus)
settings = Settings(bus, "/org/freedesktop/portal/desktop")
GLib.MainLoop().run()
