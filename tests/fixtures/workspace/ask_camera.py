"""Ask the desktop portal for the camera after a delay and record the answer in a file."""
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib

PORTAL = 'org.freedesktop.portal.Desktop'
loop = GLib.MainLoop()
bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def answered(_bus, _sender, path, _interface, _signal, values):
    if path != request:
        return
    Path(sys.argv[1]).write_text(str(values[0]))
    loop.quit()


time.sleep(int(sys.argv[2]))
bus.signal_subscribe(PORTAL, 'org.freedesktop.portal.Request', 'Response', None, None, 0, answered)
request = bus.call_sync(PORTAL, '/org/freedesktop/portal/desktop', 'org.freedesktop.portal.Camera',
                        'AccessCamera', GLib.Variant('(a{sv})', ({},)), None, 0, -1).unpack()[0]
loop.run()
