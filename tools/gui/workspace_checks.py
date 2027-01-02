"""GUI Workspace volume/capability journeys with explicitly prepared fixtures."""
import base64
import errno
import json
from pathlib import Path
import re
import shlex
import time
import uuid


class WorkspaceChecks:
    def workspace_baseline(self):
        running = self.running(self.state())
        assert set(running) == {'1'}, 'Workspace fixture requires only initial Workspace 1'
        return running['1']['supervisor-pid']

    def fixture_write(self, path, contents):
        encoded = base64.b64encode(contents.encode()).decode()
        self.guest('printf %s ' + shlex.quote(encoded) + ' | base64 -d > ' + shlex.quote(path))

    def volume_fixture(self):
        directory = self.guest('mktemp -d /home/outpost/gui-volume.XXXXXX').strip()
        assert re.fullmatch('/home/outpost/gui-volume[.][A-Za-z0-9]+', directory), directory
        token = uuid.uuid4().hex
        config = {'token': token, 'uid': self.user_uid}
        self.fixture_write(directory + '/input.txt', 'shared fixture ' + token)
        self.fixture_write(directory + '/config.json', json.dumps(config))
        probe = Path(__file__).resolve().parents[2] / 'tests/fixtures/workspace/probe.py'
        self.fixture_write(directory + '/probe.py', probe.read_text())
        return directory, config

    def set_creation_switch(self, name, enabled):
        # GTK versions expose Switch as either the older check box or switch.
        roles = ('switch', 'check box')
        current = self.wait(lambda: self.control('New Workspace', name, roles), name)
        if current[1]['checked'] != enabled:
            self.keyboard_focus('New Workspace', name, roles)
            self.key('spc')
        self.wait(lambda: self.control('New Workspace', name, roles)[1]['checked'] == enabled,
                  'Workspace switch ' + name)

    def configure_share(self, source, writable, destination='/mnt/outpost-fixture'):
        self.press('New Workspace', 'Isolation and folder shares')
        self.press('New Workspace', 'Add folder share')
        self.type(source)  # Adding a share focuses its host entry.
        self.key('tab')  # Browse button.
        self.key('tab')  # Destination entry.
        self.type(destination)
        self.set_creation_switch('Allow writing', writable)

    def go_to_workspace(self, workspace):
        self.overview()
        self.click({'1': 320, '2': 934}[workspace], 400)  # Card of one of two Workspaces.
        self.wait(lambda: 'view=workspace-' + workspace in self.state()['metrics'], 'Workspace ' + workspace)
        time.sleep(.7)  # Complete the production Workspace transition.

    def open_terminal(self):
        self.click(74, 766)
        frame = 'Outpost Shell Workspace 2'
        self.keyboard_focus(frame, 'Terminal')
        self.key('ret')
        self.wait(lambda: 'ptyxis' in self.state()['windows'].get('outpost-windows-v2-2', '').lower(),
                  'Workspace Terminal window')

    def run_workspace_probe(self, token):
        descendants = self.launch_editor('2')
        state = self.state()
        editor = next(pid for pid in descendants if state['processes'].get(pid, {}).get('name') == 'outpost-editor')
        self.open_terminal()
        self.type('python3 /mnt/outpost-fixture/probe.py')
        self.key('ret')
        path = '/proc/' + editor + '/root/tmp/outpost-probe-' + token + '.json'
        def read_result():
            text = self.guest('sudo cat ' + path + ' 2>/dev/null || true')
            return json.loads(text) if text else None
        result = self.wait(read_result, 'in-Workspace application probe', timeout=30)
        assert result['token'] == token and result['uid'] == self.user_uid
        assert result['namespaces'] == state['processes'][editor]['namespaces'], 'Probe escaped the Editor Workspace'
        (self.artifacts / ('workspace-probe-' + token + '.json')).write_text(json.dumps(result, indent=2))
        current = self.state()
        # The published supervisor PID is the launcher boundary outside the
        # private PID namespace, so its descendants already include the proxy.
        root = self.running(current)['2']['supervisor-pid']
        return result, self.descendants(current, root)

    def volume_journey(self, profile, writable, report):
        source, config = self.volume_fixture()
        baseline = self.workspace_baseline()
        self.overview()
        self.new_workspace(profile)
        self.configure_share(source, writable)
        self.press('New Workspace', 'Create Workspace')
        self.wait(lambda: self.running(self.state()).get('2'), 'shared Workspace created')
        result, descendants = self.run_workspace_probe(config['token'])
        assert result['read'] == 'shared fixture ' + config['token']
        assert result['write_errno'] == (0 if writable else errno.EROFS), result
        host_write = self.guest('cat ' + source + '/written.txt 2>/dev/null || true')
        assert host_write == (config['token'] if writable else ''), 'Host write does not match share permissions'
        assert self.guest('cat ' + source + '/input.txt') == result['read'], 'Input fixture changed'
        self.capture('volume-' + ('rw' if writable else 'ro'))
        self.close_workspace('2', descendants, baseline)
        assert self.guest('cat ' + source + '/written.txt 2>/dev/null || true') == host_write
        assert source not in self.guest('cat /proc/self/mountinfo'), 'Workspace mount propagated to host'
        report['checks'].append(profile + (' RW share persisted the application write' if writable else ' RO share allowed read and rejected write with EROFS'))

    def capability_fixture(self):
        source, config = self.volume_fixture()
        token = config['token']
        config['capabilities'] = True
        config['devices'] = {'camera': '/dev/video-outpost-' + token,
                             'microphone': '/dev/snd/outpost-' + token,
                             'usb': '/dev/bus/usb/outpost-' + token}
        for path in config['devices'].values():
            parent = str(Path(path).parent)
            self.guest('sudo mkdir -p ' + parent + ' && sudo mknod -m 666 ' + path + ' c 1 3')
        self.fixture_write(source + '/config.json', json.dumps(config))
        server = Path(__file__).resolve().parents[2] / 'tests/fixtures/workspace/network_server.py'
        self.fixture_write(source + '/server.py', server.read_text())
        pid = self.guest('nohup python3 ' + source + '/server.py > ' + source + '/server.log 2>&1 < /dev/null & echo $!').strip()
        assert pid.isdecimal() and int(pid) > 1
        port = self.wait(lambda: self.guest('cat ' + source + '/port 2>/dev/null || true').strip(), 'fixture TCP listener')
        config['endpoint'] = [self.guest('hostname -I').split()[0], int(port)]
        self.fixture_write(source + '/config.json', json.dumps(config))
        return source, config, pid

    def capability_journey(self, disabled, report):
        source, config, server_pid = self.capability_fixture()
        titles = {'accounts': 'Change user accounts', 'camera': 'Camera devices',
                  'microphone': 'Audio devices and services', 'usb': 'USB device access',
                  'fuse': 'Allow FUSE mounts', 'packages': 'Install system software',
                  'configuration': 'Change system configuration',
                  'root': "Permits authenticated sudo within this Workspace's isolation boundary."}
        baseline = self.workspace_baseline()
        try:
            self.overview()
            self.new_workspace('Ephemeral')
            self.configure_share(source, True)
            if 'network' in disabled:
                self.set_creation_switch('Allow network access', False)
            self.press('New Workspace', 'Back')
            self.press('New Workspace', 'Capabilities')
            for capability in disabled:
                if capability != 'network':
                    self.set_creation_switch(titles[capability], False)
            self.press('New Workspace', 'Create Workspace')
            self.wait(lambda: self.running(self.state()).get('2'), 'capability Workspace created')
            result, descendants = self.run_workspace_probe(config['token'])
            if 'root' in disabled:
                assert result['sudo_status'] != 0 and result['system_paths'] is None, result
            else:
                assert result['sudo_status'] == 0, result
                for path, error in result['system_paths'].items():
                    denied = path in disabled or (path == 'accounts' and 'configuration' in disabled)
                    assert error == (errno.EROFS if denied else 0), (disabled, path, result)
            if set(disabled) & {'accounts', 'packages', 'configuration'}:
                assert result['system_bus_address'] == 'unix:path=/run/outpost/system-bus', result
                assert not any(result['upstream_bus'].values()), result
                assert result['proxy_status'] == 0, result
                if 'accounts' in disabled:
                    assert 'org.freedesktop.Accounts' not in result['proxy_names'], result
            for device, error in result['devices'].items():
                assert error == (errno.ENOENT if device in disabled else 0), (disabled, device, result)
            assert result['network'] == ('network' not in disabled), result
            assert result['document_mount'] == ('fuse' not in disabled), result
            self.capture('capabilities-' + ('-'.join(disabled) or 'allowed'))
            self.close_workspace('2', descendants, baseline)
            report['checks'].append('GUI capability behavior: ' + (', '.join(disabled) + ' denied' if disabled else 'all enabled positive control'))
        finally:
            # These are exclusively created test nodes and the fixture listener.
            command = self.guest('cat /proc/' + server_pid + '/cmdline 2>/dev/null || true')
            if source + '/server.py' in command:
                self.guest('kill ' + server_pid)
            for path in config['devices'].values():
                self.guest('sudo rm -f ' + path)

    def camera_question_journey(self, report):
        baseline = self.workspace_baseline()
        self.overview()
        self.new_workspace('Host Access')
        self.press('New Workspace', 'Create Workspace')
        self.wait(lambda: self.running(self.state()).get('2'), 'second Host Access Workspace')
        descendants = self.launch_editor('2')
        directory = self.guest('mktemp -d /home/outpost/gui-camera.XXXXXX').strip()
        source = Path(__file__).resolve().parents[2] / 'tests/fixtures/workspace/ask_camera.py'
        self.fixture_write(directory + '/ask.py', source.read_text())
        windows = lambda: {key: len(self.state()['windows'].get('outpost-windows-v2-' + key, '').splitlines())
                           for key in ('1', '2')}
        answer = lambda: self.guest(f'cat {directory}/answer 2>/dev/null || true').strip()
        # Asked by a program of Workspace 2 while Workspace 1 is in front.
        self.open_terminal()
        self.type(f'python3 {directory}/ask.py {directory}/answer 8')
        self.key('ret')
        before = windows()
        self.go_to_workspace('1')
        assert windows() == before, 'camera question came before the change of Workspace'
        self.wait(lambda: windows() != before, 'camera question')
        assert windows() == {'1': before['1'], '2': before['2'] + 1}, 'camera question left its Workspace'
        self.key('esc')
        time.sleep(1)
        assert answer() == '', 'the camera question took a key from another Workspace'
        self.go_to_workspace('2')
        self.capture('camera-question')
        self.click(860, 475)  # The question. The keyboard follows the pointer.
        self.key('esc')
        assert self.wait(answer, 'camera answer') != '0', 'Escape allowed the camera'
        self.close_workspace('2', descendants, baseline)
        report['checks'].append('camera question stayed in the Workspace of its program')

    def mount_failure_journey(self, report):
        source, config = self.volume_fixture()
        self.workspace_baseline()
        baseline_state = self.state()
        baseline = self.running(baseline_state)['1']['supervisor-pid']
        assert baseline in baseline_state['processes'], 'Initial supervisor missing from observer'
        before_mounts = self.guest('cat /proc/self/mountinfo')
        (self.artifacts / 'mounts-before.txt').write_text(before_mounts)
        self.overview()
        self.new_workspace('Ephemeral')
        # A valid source passes form validation; a regular file as a destination
        # parent fails namespace setup after the launcher has started.
        self.configure_share(source, True, '/etc/hostname/outpost-fixture')
        self.press('New Workspace', 'Create Workspace')
        def failed():
            return any(row.get('role') == 'label' and row.get('showing') and
                       ('share destinations:' in row.get('name', '') or 'share mount:' in row.get('name', ''))
                       for row in self.accessible())
        self.wait(failed, 'visible mount setup failure', timeout=30)
        assert self.state()['creation_pending'], 'Failed creation lost retry dialog'
        self.wait(lambda: set(self.running(self.state())) == {'1'}, 'no partially running Workspace')
        self.wait(lambda: {pid for pid, p in self.state()['processes'].items() if p['name'].startswith('outpost-work')} ==
                  {pid for pid, p in baseline_state['processes'].items() if p['name'].startswith('outpost-work')},
                  'failed launcher/supervisor cleanup')
        after_mounts = self.guest('cat /proc/self/mountinfo')
        (self.artifacts / 'mounts-after.txt').write_text(after_mounts)
        # logind asynchronously removes the logged-out greeter's runtime mount.
        # Compare every other host mount exactly, retaining raw snapshots above.
        greeter_runtime = '/run/user/' + self.guest('id -u outpost-greeter').strip()
        def stable_mounts(snapshot):
            return [line for line in snapshot.splitlines() if line.split()[4] != greeter_runtime]
        assert stable_mounts(after_mounts) == stable_mounts(before_mounts), 'Failed mount changed host mounts'
        self.capture('mount-setup-failed')
        self.keyboard_focus('New Workspace', 'Inside the Workspace', 'text')
        self.key('ctrl-a')
        self.type('/mnt/outpost-fixture')
        self.press('New Workspace', 'Create Workspace')
        self.wait(lambda: self.running(self.state()).get('2'), 'corrected mount retry')
        result, descendants = self.run_workspace_probe(config['token'])
        assert result['write_errno'] == 0 and result['read'] == 'shared fixture ' + config['token']
        self.close_workspace('2', descendants, baseline)
        report['checks'].append('Mount setup failure cleaned up, retained the dialog and recovered after destination correction')
