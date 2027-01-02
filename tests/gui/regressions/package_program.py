"""Regression: an installed program without a line for Outpost is in Applications and opens its window in its Workspace."""
BACKEND = "system-session"
FRAME = 'Outpost Shell Workspace 1'
ENTRIES = '/home/outpost/.local/share/applications'
WINDOW = """import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gtk
application = Gtk.Application()
application.connect('activate', lambda it: Gtk.ApplicationWindow(application=it, title='Zebra crossing').present())
application.run()
"""


def test_program_opens_its_window_in_its_workspace(desktop, report):
    # The session bus would start an entry with DBusActivatable, and it does not know the Workspace.
    program = desktop.guest('mktemp /home/outpost/gui-zebra.XXXXXX').strip()
    entry = desktop.guest(f'mkdir -p {ENTRIES} && mktemp --suffix=.desktop {ENTRIES}/gui-zebra.XXXXXX').strip()
    lines = ['[Desktop Entry]', 'Type=Application', 'Name=Zebra', 'DBusActivatable=true', 'Exec=python3 ' + program]
    try:
        desktop.fixture_write(entry, '\n'.join(lines) + '\n')
        desktop.fixture_write(program, WINDOW)
        desktop.login()
        desktop.enter_workspace()
        desktop.click(74, 766)
        desktop.wait(lambda: desktop.control(FRAME, 'Favorites', 'button'), 'Applications panel')
        desktop.keyboard_focus(FRAME, '', 'entry')
        desktop.type('zebra')
        desktop.wait(lambda: desktop.control(FRAME, 'Zebra', 'button'), 'installed program found')
        desktop.capture('package-program')
        desktop.keyboard_focus(FRAME, 'Zebra')
        desktop.key('ret')
        desktop.wait(lambda: 'Zebra crossing' in desktop.state()['windows'].get('outpost-windows-v2-1', ''),
                     'window of the program in its Workspace')
        desktop.logout()
    finally:
        desktop.guest(f'rm -f {entry} {program}')
    report['checks'].append('A program of a package was found by search and opened its window in its Workspace')
