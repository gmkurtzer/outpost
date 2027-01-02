"""Open a window after a delay and record the keys that it gets in a file."""
import sys
import time
from pathlib import Path

import gi

gi.require_version('Gtk', '4.0')
from gi.repository import GLib, Gtk


def activate(application):
    entry = Gtk.Entry()
    entry.connect('changed', lambda entry: Path(sys.argv[1]).write_text(entry.get_text()))
    window = Gtk.ApplicationWindow(application=application, title='Late window', child=entry)
    window.present()


time.sleep(int(sys.argv[2]))
GLib.set_prgname('late-window')
application = Gtk.Application()
application.connect('activate', activate)
application.run()
