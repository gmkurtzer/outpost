#!/usr/bin/env python3
"""Real greeter -> authenticated desktop -> logout, on an owned disposable Linux system."""
import argparse
import importlib.util
import json
from pathlib import Path
import signal
import subprocess
import re
import hashlib
import time
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "gui"))
import cases
from workspace_checks import WorkspaceChecks

spec = importlib.util.spec_from_file_location('workspace_gui', Path(__file__).with_name('gui-workspaces.py'))
workspace_gui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(workspace_gui)


class SessionDesktop(WorkspaceChecks, workspace_gui.Desktop):
    secret_input = False

    def qmp(self, command, arguments=None):
        # Never retain password keycodes, including when a command fails.
        before = len(self.events)
        try:
            return super().qmp(command, arguments)
        finally:
            if self.secret_input:
                del self.events[before:]

    def password(self, value):
        self.secret_input = True
        try:
            self.type(value)
        finally:
            self.secret_input = False
        self.events.append({'input': 'password entry redacted'})

    def verify_installation(self):
        candidates = {path: getattr(self, name, None) for name, path in (
            ('olm_sha256', '/usr/sbin/outpost-login-manager'),
            ('launcher_sha256', '/usr/bin/outpost-workspace-launcher'))}
        candidates = {path: digest for path, digest in candidates.items() if digest}
        if not candidates:
            return super().verify_installation()
        try:
            output = self.guest('rpm -V --noconfig outpost')
        except subprocess.CalledProcessError as error:
            if error.returncode != 1:
                raise
            output = error.stdout or ''
        changed = {line.split()[-1] for line in output.splitlines() if line.strip()}
        assert changed <= candidates.keys(), 'Unexpected RPM drift: ' + output
        verified = []
        for path, digest in candidates.items():
            actual = self.guest('sha256sum ' + path).split()[0]
            assert actual == digest, 'Candidate checksum mismatch: ' + path
            verified.append(path + ': ' + actual)
        (self.artifacts / 'candidate-verification.txt').write_text(
            'Explicit development candidates:\n' + '\n'.join(verified) + '\n' + output)

    def capture(self, name):
        case = getattr(self, 'case_name', '').replace('/', '-').replace('::', '-')
        return super().capture((case + '-' if case else '') + name)

    def source_identity(self, root):
        identity = {}
        for name, command in [('head', ['rev-parse', 'HEAD']), ('status', ['status', '--short'])]:
            identity[name] = subprocess.run(['git', '-c', 'safe.directory=' + str(root)] + command,
                cwd=root, check=True, capture_output=True, text=True).stdout
        diff = subprocess.run(['git', '-c', 'safe.directory=' + str(root), 'diff', 'HEAD'],
                              cwd=root, check=True, capture_output=True).stdout
        identity['tracked_diff_sha256'] = hashlib.sha256(diff).hexdigest()
        return identity

    def evidence(self):
        root = Path(__file__).resolve().parents[2]
        identity = self.source_identity(root)
        sources = [Path(__file__), root / 'tools/qemu/gui-workspaces.py',
                   root / 'tools/qemu/gui-observe.py', root / 'tools/gui/cases.py', root / 'tools/gui/workspace_checks.py',
                   root / 'tests/fixtures/workspace/probe.py', root / 'tests/fixtures/workspace/network_server.py']
        sources.extend((root / 'tools/gui').glob('*.py'))
        sources.extend((root / 'tests/gui').rglob('*.py'))
        identity['harness_sha256'] = {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
                                      for p in sources}
        (self.artifacts / 'source-identity.json').write_text(json.dumps(identity, indent=2))
        super().evidence()
        (self.artifacts / 'active-session.txt').write_text(self.session_record()+'\n')
        (self.artifacts / 'login-binaries.txt').write_text(self.guest(
            'sha256sum /usr/sbin/outpost-login-manager '
            '/usr/bin/outpost-greeter /usr/bin/outpost-shell'))

    def greeter_controls(self):
        try:
            output = self.guest("uid=$(id -u outpost-greeter); "
                                "sudo test -S /run/user/$uid/bus || exit 75; "
                                "sudo -u outpost-greeter env "
                                "XDG_RUNTIME_DIR=/run/user/$uid "
                                "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus "
                                "python3 /run/outpost-gui-observe.py")
        except subprocess.CalledProcessError as error:
            # This read-only observer can race the old bus shutting down and
            # the new greeter starting. The caller's deadline remains binding.
            (self.artifacts / 'greeter-observer-error.txt').write_text(
                str(error) + "\n" + (error.stderr or '')[-8192:])
            return []
        rows = json.loads(output)
        (self.artifacts / 'greeter-accessibility.json').write_text(json.dumps(rows, indent=2))
        return rows

    def greeter_label(self, label):
        return any(row.get('name') == label and row.get('showing')
                   for row in self.greeter_controls())

    def greeter_field(self, role):
        rows = self.greeter_controls()
        frames = [r for r in rows if r.get('role') == 'frame'
                  and r.get('name') == 'Outpost Login' and r.get('showing')]
        if len(frames) != 1 or frames[0]['bounds'] != [0, 0, self.width, self.height]:
            raise AssertionError('Greeter does not match the fullscreen test geometry')
        path = frames[0]['path']
        matches = [r for r in rows if r.get('role') == role and r.get('showing')
                   and r.get('enabled') and r['path'][:len(path)] == path]
        assert len(matches) == 1, 'Expected one greeter field: '+role
        return matches[0]

    def focus_greeter_field(self, role):
        item = self.greeter_field(role)
        x, y, width, height = item['bounds']
        self.click(x+width/2, y+height/2)
        self.wait(lambda: self.greeter_field(role).get('focused'), 'focused '+role)

    def session_record(self):
        return self.guest('cat /run/outpost/active-session-v1 2>/dev/null || true').strip()

    def login(self, reject_invalid=False):
        assert not self.session_record(), 'Expected greeter with no authenticated session'
        self.wait(lambda: self.greeter_label('Sign In'), 'greeter ready', timeout=60)
        self.capture('greeter')
        # The visible control and focused-field assertions establish readiness.
        self.focus_greeter_field('text')
        self.key('ctrl-a')
        self.type('outpost')
        self.focus_greeter_field('password text')
        if reject_invalid:
            self.password('incorrect-test-password')
            self.key('ret')
            self.wait(lambda: self.greeter_label('That sign-in could not be completed.'),
                      'visible invalid-password rejection', timeout=30)
            assert not self.session_record(), 'Rejected login created a session'
            self.capture('login-rejected')
            self.focus_greeter_field('password text')
        self.password('outpost')
        self.key('ret')
        record = self.wait(self.session_record, 'OLM registered session', timeout=60)
        self.authenticated_record = record
        self.wait(lambda: self.control('Outpost Overview', 'Power', 'button'),
                  'authenticated desktop', timeout=60)
        self.capture('desktop')

    def editor(self):
        self.launch_editor('1')
        self.type('gui smoke')
        def entered_text():
            rows = json.loads(self.guest(
                f'XDG_RUNTIME_DIR=/run/user/{self.user_uid} '
                f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{self.user_uid}/bus '
                'python3 /home/outpost/src/tools/qemu/gui-observe.py editor-text'))
            return any('gui smoke' in row.get('text', '') for row in rows)
        self.wait(entered_text, 'Editor received typed text')
        self.key('ctrl-a')
        self.key('backspace')
        # Empty new document closes without a save prompt.
        root, close = self.wait(lambda: self.control('Outpost Editor', 'Close', 'button'),
                                'Editor close button')
        _, _, width, height = root['bounds']
        x, y, w, h = close['bounds']
        assert (self.width, self.height) == (1280, 800), 'Unsupported system-test geometry'
        # Fresh single floating window is centered in the Workspace above its 56px rail.
        self.click((self.width-width)/2+x+w/2, (self.height-56-height)/2+y+h/2)
        self.wait(lambda: 'outpost-editor' not in self.state()['windows'].get('outpost-windows-v2-1', ''),
                  'Editor window closed')

    def editor_text(self):
        rows = json.loads(self.guest(
            f'XDG_RUNTIME_DIR=/run/user/{self.user_uid} '
            f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{self.user_uid}/bus '
            'python3 /home/outpost/src/tools/qemu/gui-observe.py editor-text'))
        return [row['text'] for row in rows if 'text' in row and row.get('showing')]

    def close_editor(self):
        # A native portal chooser can return a visible but unfocused Editor.
        # Establish the focused-window precondition before testing Close.
        self.wait(lambda: not any(r.get('showing') and r.get('role') in ('dialog', 'file chooser')
                                 for r in self.accessible()), 'file chooser dismissed')
        self.wait(lambda: self.control('Outpost Editor', 'Close', 'button'),
                  'Editor available after chooser')
        self.click(self.width / 2, (self.height - 56) / 2)
        self.wait(lambda: any('outpost-editor' in line and '\tfocused\t' in line
                             for line in self.state()['windows'].get('outpost-windows-v2-1', '').splitlines()),
                  'Editor focused before close')
        root, close = self.wait(lambda: self.control('Outpost Editor', 'Close', 'button'),
                                'Editor close button')
        _, _, width, height = root['bounds']
        x, y, w, h = close['bounds']
        self.click((self.width-width)/2+x+w/2, (self.height-56-height)/2+y+h/2)
        self.wait(lambda: 'outpost-editor' not in self.state()['windows'].get('outpost-windows-v2-1', ''),
                  'Editor closed')

    def document_roundtrip(self):
        # SSH creates only an empty fixture directory; GUI writes and reopens the file.
        directory = self.guest('mktemp -d /home/outpost/gui-document.XXXXXX').strip()
        assert re.fullmatch('/home/outpost/gui-document[.][A-Za-z0-9]+', directory)
        path = directory + '/document.txt'
        self.launch_editor('1')
        self.type('critical path document')
        self.wait(lambda: 'critical path document' in self.editor_text(), 'typed document')
        self.key('ctrl-a')
        self.key('ctrl-c')
        self.key('backspace')
        self.wait(lambda: '' in self.editor_text(), 'selected text deleted')
        self.key('ctrl-v')
        self.wait(lambda: 'critical path document' in self.editor_text(), 'clipboard restored text')
        self.key('ctrl-s')
        self.wait(lambda: any(r.get('name') == 'Name' and r.get('role') == 'text'
                             and r.get('focused') for r in self.accessible()), 'Save filename field')
        self.key('ctrl-a')
        self.type(path)
        self.key('ret')
        self.wait(lambda: self.guest('cat ' + path + ' 2>/dev/null || true').strip()
                  == 'critical path document', 'GUI saved exact document')
        self.capture('document-saved')
        self.close_editor()
        self.launch_editor('1')
        self.key('ctrl-o')
        self.wait(lambda: any(r.get('role') in ('dialog', 'file chooser') and r.get('showing')
                             for r in self.accessible()), 'Open dialog')
        self.key('ctrl-l')
        self.type(path)
        self.key('ret')
        self.wait(lambda: 'critical path document' in self.editor_text(), 'reopened document')
        self.capture('document-reopened')
        self.close_editor()

    def keyboard_focus(self, frame, name, role='button'):
        for _ in range(40):
            match = self.control(frame, name, role)
            if match and match[1].get('focused'):
                return
            self.key('tab')
        raise AssertionError('Keyboard cannot reach ' + frame + ': ' + name)

    def enter_workspace(self):
        self.key('ctrl-1')
        self.wait(lambda: 'view=work' in self.state()['metrics'], 'Workspace view')
        time.sleep(.7)  # Same production transition boundary as launch_editor.

    def application_search(self):
        self.enter_workspace()
        self.click(74, 766)
        frame = 'Outpost Shell Workspace 1'
        self.wait(lambda: self.control(frame, 'Favorites', 'button'), 'Applications panel')
        self.keyboard_focus(frame, '', 'entry')
        self.type('zzzz-no-such-application')
        self.wait(lambda: not self.control(frame, 'Editor', 'button'), 'search removes nonmatches')
        self.key('ctrl-a')
        self.type('editor')
        self.wait(lambda: self.control(frame, 'Editor', 'button'), 'Editor search result')
        assert not self.control(frame, 'Terminal', 'button'), 'Search retained an unrelated app'
        self.capture('application-search')
        self.keyboard_focus(frame, 'Editor')
        self.key('ret')
        self.wait(lambda: self.application_domain(self.state(), '1'), 'searched app launched')
        self.close_editor()

    def files_and_search(self):
        directory = self.guest('mktemp -d /home/outpost/gui-browser.XXXXXX').strip()
        assert re.fullmatch('/home/outpost/gui-browser[.][A-Za-z0-9]+', directory)
        self.guest("printf '%s\\n' 'browser fixture' > " + directory + '/sample.txt')
        self.enter_workspace()
        self.click(126, 766)
        frame = 'Outpost Shell Workspace 1'
        self.wait(lambda: self.control(frame, 'Parent folder', 'button'), 'Files panel')
        self.keyboard_focus(frame, '', 'text')
        self.key('ctrl-a')
        self.type(directory)
        self.key('ret')
        self.wait(lambda: self.control(frame, 'sample.txt', 'label'), 'fixture file listed')
        self.capture('files-list')
        self.key('esc')
        self.click(178, 766)
        self.keyboard_focus(frame, '', 'entry')
        self.type('editor')
        self.wait(lambda: self.control(frame, 'Editor', 'label'), 'Workspace search result')
        self.wait(lambda: not self.control(frame, 'Minesweeper', 'label'), 'search excludes other apps')
        self.capture('workspace-search')
        self.key('esc')

    def appearance(self, name):
        self.enter_workspace()
        frame = 'Outpost Shell Workspace 1'
        if not self.control(frame, 'Appearance', 'button'):
            self.click(230, 766)
        self.wait(lambda: self.control(frame, 'Appearance', 'button'), 'Workspace settings')
        self.keyboard_focus(frame, 'Appearance')
        self.key('ret')
        self.keyboard_focus(frame, name, 'toggle button')
        self.key('spc')
        self.wait(lambda: '"' + name.lower() + '" [user]' in self.guest(
            'outpost config get workspaces.1.theme'), 'appearance saved')
        self.capture('appearance-' + name.lower())
        self.close_settings()

    def expect_appearance(self, name):
        self.enter_workspace()
        frame = 'Outpost Shell Workspace 1'
        if not self.control(frame, 'Appearance', 'button'):
            self.click(230, 766)
        self.wait(lambda: self.control(frame, name, 'toggle button'), 'restored appearance control')
        self.wait(lambda: self.control(frame, name, 'toggle button')[1].get('pressed'),
                  'restored selected appearance')
        self.close_settings()

    def close_settings(self):
        self.click(230, 766)
        self.wait(lambda: not self.control('Outpost Shell Workspace 1', 'Appearance', 'button'),
                  'settings popup closed')

    def lock_unlock(self):
        record = self.session_record()
        self.key('meta_l-l')
        self.wait(lambda: self.control('Outpost Login', 'Session locked', 'label'), 'lock screen')
        assert self.session_record() == record, 'Lock replaced the session'
        self.password('incorrect-test-password')
        self.key('ret')
        self.wait(lambda: self.control('Outpost Login', 'That sign-in could not be completed.', 'label'),
                  'wrong unlock password rejected', timeout=30)
        self.capture('unlock-rejected')
        self.password('outpost')
        self.key('ret')
        self.wait(lambda: not self.control('Outpost Login', 'Session locked', 'label'),
                  'lock screen dismissed', timeout=30)
        assert self.session_record() == record, 'Unlock replaced the session'
        self.capture('unlocked')

    def logout(self):
        state = self.state()
        root = dict(line.split('=', 1) for line in self.authenticated_record.splitlines() if '=' in line)['pid']
        owned = self.descendants(state, root)
        self.overview()
        self.press('Outpost Overview', 'Power')
        # Move focus through the real GTK dialog; label bounds exclude CSS padding.
        for _ in range(12):
            root_control, item = self.wait(
                lambda: self.control('Power and session', 'Log Out', 'label'), 'Log Out control')
            buttons = [row for row in self.accessible() if row.get('role') == 'button'
                       and item['path'][:len(row['path'])] == row['path']]
            assert len(buttons) == 1, 'Expected one button owning the Log Out label'
            if buttons[0].get('focused'):
                self.key('ret')
                break
            self.key('tab')
        else:
            raise AssertionError('Could not focus Log Out through keyboard navigation')
        self.wait(lambda: not self.session_record(), 'OLM session removed', timeout=30)
        self.wait(lambda: self.greeter_label('Sign In'), 'returned greeter', timeout=60)
        self.wait(lambda: not owned.intersection(self.guest('ps -eo pid=').split()),
                  'session descendants cleaned')
        self.capture('returned-greeter')

    def crash_worker(self):
        record = dict(line.split('=', 1) for line in self.authenticated_record.splitlines() if '=' in line)
        pid = int(record['pid'])
        start = int(record['start_time'])
        # Explicit fault injection, bound to the compositor/worker/manager chain.
        # Never accept a caller-provided arbitrary kill target.
        script = """import os, signal
from pathlib import Path
pid = %d
stat = Path('/proc/%%d/stat' %% pid).read_text().rsplit(') ', 1)[1].split()
assert int(stat[19]) == %d
worker = int(stat[1])
worker_stat = Path('/proc/%%d/stat' %% worker).read_text().rsplit(') ', 1)[1].split()
manager = int(worker_stat[1])
assert Path('/proc/%%d/comm' %% worker).read_text().strip().startswith('outpost-login')
assert Path('/proc/%%d/comm' %% manager).read_text().strip().startswith('outpost-login')
children = Path('/proc/%%d/task/%%d/children' %% (worker, worker)).read_text().split()
print(' '.join(children), flush=True)
os.kill(worker, signal.SIGKILL)
""" % (pid, start)
        children = self.guest("sudo python3 - <<'PY'\n" + script + "PY").split()
        self.wait(lambda: not self.session_record(), 'crashed session record removed', timeout=30)
        self.wait(lambda: not set(children).intersection(self.guest('ps -eo pid=').split()),
                  'crashed session compositor and broker removed', timeout=30)
        self.wait(lambda: self.greeter_label('Sign In'), 'greeter recovered after worker crash', timeout=60)
        self.capture('worker-crash-recovered')


def main(desktop_type=SessionDesktop, local=False):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('monitor', 'key', 'owner', 'artifacts'):
        parser.add_argument('--'+name)
    parser.add_argument('--port', type=int)
    parser.add_argument('--list', action='store_true')
    parser.add_argument('--olm-sha256', help='Exact development OLM binary; all other RPM files must verify')
    parser.add_argument('--launcher-sha256', help='Exact development Workspace launcher; other RPM files must verify')
    parser.add_argument('--case', action='append', default=[], help='Module or module::test_name; repeatable')
    args = parser.parse_args()
    available = cases.discover(Path(__file__).resolve().parents[2] / 'tests/gui', 'system-session')
    try:
        selected = cases.select(available, args.case)
    except ValueError as error:
        parser.error(str(error))
    if args.list:
        print('\n'.join(selected))
        return 0
    required = ('owner', 'artifacts') if local else ('monitor', 'key', 'port', 'owner', 'artifacts')
    if any(getattr(args, name) is None for name in required):
        parser.error('Execution requires ' + ' '.join('--' + name for name in required))
    if args.olm_sha256 and not re.fullmatch('[0-9a-f]{64}', args.olm_sha256):
        parser.error('--olm-sha256 must be a lowercase SHA-256 digest')
    if args.launcher_sha256 and not re.fullmatch('[0-9a-f]{64}', args.launcher_sha256):
        parser.error('--launcher-sha256 must be a lowercase SHA-256 digest')
    desktop = desktop_type(args.artifacts) if local else desktop_type(args.monitor, args.key, args.port, args.artifacts)
    desktop.olm_sha256 = args.olm_sha256
    desktop.launcher_sha256 = args.launcher_sha256
    report = {'status': 'failed', 'coverage': 'local-headless-olm-session' if local else 'full-system-gui-session', 'checks': []}
    owned = False
    started = time.monotonic()
    try:
        marker = desktop.guest('cat /run/outpost-gui-test-owner').strip()
        if not args.owner or marker != args.owner:
            raise RuntimeError('Refusing an environment not owned by this disposable test run')
        owned = True
        def expired(_signal, _frame):
            raise TimeoutError('Session GUI suite exceeded thirty-minute deadline')
        def cancelled(_signal, _frame):
            raise InterruptedError('Session GUI suite cancelled')
        signal.signal(signal.SIGTERM, cancelled)
        signal.signal(signal.SIGINT, cancelled)
        signal.signal(signal.SIGALRM, expired)
        signal.alarm(1800)
        desktop.verify_installation()
        desktop.capture('initial')
        assert (desktop.width, desktop.height) == (1280, 800), (
            f'Expected 1280x800 laboratory fixture, captured {desktop.width}x{desktop.height}; '
            'check the configured display and active output')
        cases.execute(selected, desktop, report)
        report['status'] = 'passed'
    except Exception as error:
        report['error'] = str(error)
        if owned:
            try:
                desktop.capture('failure')
            except Exception as capture_error:
                report['capture_error'] = str(capture_error)
    finally:
        signal.alarm(0)
        if owned:
            try:
                desktop.evidence()
            except Exception as error:
                report['evidence_error'] = str(error)
                report['status'] = 'failed'
        report['duration_seconds'] = time.monotonic()-started
        (desktop.artifacts/'result.json').write_text(json.dumps(report, indent=2)+'\n')
        cases.junit(report, desktop.artifacts / 'junit.xml')
        print(json.dumps(report, indent=2))
    return 0 if report['status'] == 'passed' else 1


if __name__ == '__main__':
    raise SystemExit(main())
