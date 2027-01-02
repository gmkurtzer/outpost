#!/bin/sh
set -eu

project_root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)
cache_dir=${OUTPOST_QEMU_CACHE_DIR:-"$project_root/.cache/outpost-qemu"}
rocky_release=10.3
rocky_build=10.3-20261112.0
case "$(uname -m)" in
    arm64|aarch64) guest_arch=aarch64; machine_type=virt; machine_options=,gic-version=3 ;;
    x86_64) guest_arch=x86_64; machine_type=q35; machine_options= ;;
    *) printf '%s\n' 'Unsupported QEMU host architecture' >&2; exit 1 ;;
esac
qemu_system="qemu-system-$guest_arch"
rocky_image="Rocky-10-GenericCloud-Base-${rocky_build}.${guest_arch}.qcow2"
rocky_url="https://download.rockylinux.org/pub/rocky/${rocky_release}/images/$guest_arch"
cloud_image="$cache_dir/$rocky_image"
checksum_file="$cache_dir/$rocky_image.CHECKSUM"
prepared_image="$cache_dir/outpost-rocky-${rocky_build}-prepared.qcow2"
prepared_stamp="$cache_dir/outpost-rocky-${rocky_build}-prepared.sha256"
# Preserve existing ARM cache names; never reuse that disk for x86 CI.
if [ "$guest_arch" != aarch64 ]; then
    prepared_image="$cache_dir/outpost-rocky-${rocky_build}-${guest_arch}-prepared.qcow2"
    prepared_stamp="$prepared_image.sha256"
fi
ssh_key="$cache_dir/outpost-qemu-ed25519"
ssh_user=outpost
ssh_port=${OUTPOST_QEMU_SSH_PORT:-2222}
guest_cpus=${OUTPOST_QEMU_CPUS:-4}
guest_memory=${OUTPOST_QEMU_MEMORY:-16384}
guest_disk_size=${OUTPOST_QEMU_DISK_SIZE:-40G}
soak_seconds=${OUTPOST_QEMU_SOAK_SECONDS:-300}
performance_warmup_seconds=${OUTPOST_QEMU_WARMUP_SECONDS:-15}
active_cpu_percent_budget=${OUTPOST_QEMU_ACTIVE_CPU_PERCENT_BUDGET:-35}
active_rss_kib_budget=98304
active_rss_growth_kib_budget=8192
active_switches_per_second_budget=120
active_frames_per_second_budget=90
render_p999_us_budget=33333
render_absolute_us_budget=100000
input_to_present_us_budget=25000
idle_cpu_percent_budget=1
idle_rss_growth_kib_budget=1024
idle_switches_per_second_budget=5
qemu_pid=
run_dir=
test_passed=false
diagnostic_report=
qemu_exit_status=
security_profile=
security_evidence_dir=
security_evidence_collected=false

say() {
    printf 'outpost-qemu: %s\n' "$*"
}

fail() {
    printf 'outpost-qemu: %s\n' "$*" >&2
    if [ -n "$diagnostic_report" ] && [ -f "$diagnostic_report" ]; then
        printf 'outpost-qemu: retained failure evidence: %s\n' \
            "$diagnostic_report" >&2
    fi
    exit 1
}

require_command() {
    command -v "$1" >/dev/null 2>&1 ||
        fail "missing host command '$1' (see tools/qemu/README.md)"
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    else
        shasum -a 256 "$1" | awk '{ print $1 }'
    fi
}

find_firmware() {
    if [ -n "${OUTPOST_QEMU_FIRMWARE:-}" ]; then
        test -f "$OUTPOST_QEMU_FIRMWARE" ||
            fail "OUTPOST_QEMU_FIRMWARE is not a file: $OUTPOST_QEMU_FIRMWARE"
        printf '%s\n' "$OUTPOST_QEMU_FIRMWARE"
        return
    fi

    if [ "$guest_arch" = x86_64 ]; then
        for candidate in /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd /usr/share/edk2/ovmf/OVMF_CODE.fd; do
            if [ -f "$candidate" ]; then printf '%s\n' "$candidate"; return; fi
        done
        fail 'x86_64 UEFI firmware not found; set OUTPOST_QEMU_FIRMWARE'
    fi
    qemu_binary=$(command -v "$qemu_system")
    qemu_prefix=$(CDPATH= cd -- "$(dirname -- "$qemu_binary")/.." && pwd -P)
    for candidate in \
        "$qemu_prefix/share/qemu/edk2-aarch64-code.fd" \
        /usr/share/AAVMF/AAVMF_CODE.fd \
        /usr/share/edk2/aarch64/QEMU_EFI.fd \
        /usr/share/qemu-efi-aarch64/QEMU_EFI.fd; do
        if [ -f "$candidate" ]; then
            printf '%s\n' "$candidate"
            return
        fi
    done
    fail 'AArch64 UEFI firmware not found; set OUTPOST_QEMU_FIRMWARE'
}

select_acceleration() {
    if [ -n "${OUTPOST_QEMU_ACCEL:-}" ]; then
        printf '%s\n' "$OUTPOST_QEMU_ACCEL"
        return
    fi
    case "$(uname -s)" in
        Darwin) printf '%s\n' hvf ;;
        Linux)
            if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
                printf '%s\n' kvm
            else
                printf '%s\n' tcg
            fi
            ;;
        *) printf '%s\n' tcg ;;
    esac
}

select_cpu() {
    case "$1" in
        hvf|kvm) printf '%s\n' host ;;
        *) printf '%s\n' max ;;
    esac
}

select_display() {
    if [ -n "${OUTPOST_QEMU_DISPLAY:-}" ]; then
        printf '%s\n' "$OUTPOST_QEMU_DISPLAY"
        return
    fi
    case "$(uname -s)" in
        Darwin) printf '%s\n' cocoa ;;
        *) printf '%s\n' gtk ;;
    esac
}

select_audio_backend() {
    mode=$1
    if [ "$mode" = verify ]; then
        printf '%s\n' none
        return
    fi
    if [ -n "${OUTPOST_QEMU_AUDIO:-}" ]; then
        printf '%s\n' "$OUTPOST_QEMU_AUDIO"
        return
    fi
    case "$(uname -s)" in
        Darwin) printf '%s\n' coreaudio ;;
        *) printf '%s\n' dbus ;;
    esac
}

check_host() {
    require_command "$qemu_system"
    require_command qemu-img
    require_command curl
    require_command ssh
    require_command ssh-keygen
    require_command rsync
    require_command awk
    require_command nc
    if ! command -v sha256sum >/dev/null 2>&1; then
        require_command shasum
    fi
    if ! command -v hdiutil >/dev/null 2>&1 &&
       ! command -v xorriso >/dev/null 2>&1 &&
       ! command -v genisoimage >/dev/null 2>&1 &&
       ! command -v mkisofs >/dev/null 2>&1; then
        fail 'need hdiutil, xorriso, genisoimage, or mkisofs to create cloud-init media'
    fi

    host_arch=$(uname -m)
    case "$host_arch" in
        arm64|aarch64|x86_64) ;;
        *) fail "unsupported host: $host_arch" ;;
    esac
    firmware=$(find_firmware)
    acceleration=$(select_acceleration)
    display=$(select_display)
    say "host ready: firmware=$firmware acceleration=$acceleration display=$display"
}

create_seed() {
    seed_dir=$1
    seed_image=$2
    if command -v hdiutil >/dev/null 2>&1; then
        hdiutil makehybrid -quiet -iso -joliet \
            -default-volume-name CIDATA -o "$seed_image" "$seed_dir"
    elif command -v xorriso >/dev/null 2>&1; then
        xorriso -as mkisofs -quiet -V CIDATA -J -R \
            -o "$seed_image" "$seed_dir"
    elif command -v genisoimage >/dev/null 2>&1; then
        genisoimage -quiet -V CIDATA -J -R -o "$seed_image" "$seed_dir"
    else
        mkisofs -quiet -V CIDATA -J -R -o "$seed_image" "$seed_dir"
    fi
}

make_cloud_init() {
    instance_id=$1
    seed_dir=$2
    seed_image=$3
    public_key=$(sed -n '1p' "$ssh_key.pub")
    mkdir -p "$seed_dir"
    cat >"$seed_dir/meta-data" <<EOF
instance-id: $instance_id
local-hostname: outpost-qemu
EOF
    cat >"$seed_dir/user-data" <<EOF
#cloud-config
users:
  - default
  - name: outpost
    gecos: Outpost Test User
    groups: [wheel]
    sudo: ALL=(ALL) NOPASSWD:ALL
    shell: /bin/bash
    lock_passwd: false
    ssh_authorized_keys:
      - $public_key
ssh_pwauth: false
disable_root: true
growpart:
  mode: auto
  devices: ['/']
resize_rootfs: true
EOF
    create_seed "$seed_dir" "$seed_image"
}

download_cloud_image() {
    mkdir -p "$cache_dir"
    if [ ! -f "$checksum_file" ]; then
        say "downloading Rocky checksum"
        curl --fail --location --retry 3 \
            --output "$checksum_file.part" "$rocky_url/$rocky_image.CHECKSUM"
        mv "$checksum_file.part" "$checksum_file"
    fi
    expected_checksum=$(awk '
        {
            for (field = 1; field <= NF; field++) {
                value = $field
                gsub(/[^[:xdigit:]]/, "", value)
                if (length(value) == 64) {
                    print value
                    exit
                }
            }
        }
    ' "$checksum_file")
    test -n "$expected_checksum" ||
        fail "could not parse SHA-256 from $checksum_file"

    if [ ! -f "$cloud_image" ]; then
        say "downloading $rocky_image"
        curl --fail --location --retry 3 --continue-at - \
            --output "$cloud_image.part" "$rocky_url/$rocky_image"
        mv "$cloud_image.part" "$cloud_image"
    fi
    actual_checksum=$(sha256_file "$cloud_image")
    test "$actual_checksum" = "$expected_checksum" ||
        fail "Rocky image checksum mismatch (remove $cloud_image and retry)"
    rocky_checksum=$actual_checksum
}

ensure_ssh_key() {
    if [ ! -f "$ssh_key" ]; then
        say 'creating a local VM-only SSH key'
        case "$ssh_key" in
            *-rsa) ssh-keygen -q -t rsa -b 3072 -N '' -C outpost-qemu -f "$ssh_key" ;;
            *) ssh-keygen -q -t ed25519 -N '' -C outpost-qemu -f "$ssh_key" ;;
        esac
    fi
    test -f "$ssh_key.pub" || fail "missing public key $ssh_key.pub"
}

ssh_guest() {
    ssh -i "$ssh_key" -p "$ssh_port" \
        -o BatchMode=yes \
        -o ConnectTimeout=5 \
        -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null \
        -o LogLevel=ERROR \
        "$ssh_user@127.0.0.1" "$@"
}

ssh_desktop_guest() {
    if [ "$ssh_user" = outpost-qemu-harness ]; then
        printf '%s\n' "$1" | ssh_guest 'cd / && sudo -u outpost /bin/sh'
    else
        ssh_guest "$@"
    fi
}

start_qemu() {
    mode=$1
    disk_image=$2
    seed_image=$3
    serial_log=$4
    firmware=$(find_firmware)
    acceleration=$(select_acceleration)
    cpu=$(select_cpu "$acceleration")
    # x86 OVMF uses separate code and writable variable flash devices.
    # Keep variables inside this disposable run; never mutate packaged firmware.
    if [ "$guest_arch" = x86_64 ]; then
        firmware_vars=${OUTPOST_QEMU_FIRMWARE_VARS:-$(printf '%s' "$firmware" | sed 's/OVMF_CODE/OVMF_VARS/')}
        test -f "$firmware_vars" || fail 'matching OVMF variable template not found'
        cp "$firmware_vars" "$run_dir/efivars.fd"
        set -- -drive "if=pflash,format=raw,readonly=on,file=$firmware" \
            -drive "if=pflash,format=raw,file=$run_dir/efivars.fd"
    else
        set -- -bios "$firmware"
    fi

    if [ "$mode" = gui ] || [ "$mode" = verify ]; then
        # q35 adds a default VGA console even with an explicit virtio GPU.
        # Keep one display so QMP captures and input target the Outpost output.
        if [ "$guest_arch" = x86_64 ]; then
            set -- "$@" -vga none
        fi
        if [ "$mode" = gui ]; then
            display=$(select_display)
        else
            display=none
        fi
        audio_backend=$(select_audio_backend "$mode")
        "$qemu_system" \
            -name 'Outpost Gate 4' \
            -machine "$machine_type,accel=$acceleration$machine_options" \
            -cpu "$cpu" -smp "$guest_cpus" -m "$guest_memory" \
            "$@" \
            -drive "if=none,id=osdisk,file=$disk_image,format=qcow2,discard=unmap" \
            -device virtio-blk-pci,drive=osdisk,bootindex=0 \
            -drive "if=none,id=seed,file=$seed_image,format=raw,readonly=on" \
            -device virtio-blk-pci,drive=seed \
            -device virtio-net-pci,netdev=net0 \
            -netdev "user,id=net0,hostfwd=tcp:127.0.0.1:$ssh_port-:22" \
            -device virtio-rng-pci \
            -device virtio-gpu-pci,xres=1280,yres=800 \
            -audiodev "$audio_backend,id=audio0" \
            -device virtio-sound-pci,audiodev=audio0 \
            -device qemu-xhci \
            -device usb-kbd \
            -device usb-tablet \
            -display "$display" \
            -serial "file:$serial_log" \
            -monitor "unix:$run_dir/monitor.sock,server=on,wait=off" \
            -qmp "unix:$run_dir/qmp.sock,server=on,wait=off" \
            >"$run_dir/qemu.log" 2>&1 &
    else
        "$qemu_system" \
            -name 'Outpost Rocky base preparation' \
            -machine "$machine_type,accel=$acceleration$machine_options" \
            -cpu "$cpu" -smp "$guest_cpus" -m "$guest_memory" \
            "$@" \
            -drive "if=none,id=osdisk,file=$disk_image,format=qcow2,discard=unmap" \
            -device virtio-blk-pci,drive=osdisk,bootindex=0 \
            -drive "if=none,id=seed,file=$seed_image,format=raw,readonly=on" \
            -device virtio-blk-pci,drive=seed \
            -device virtio-net-pci,netdev=net0 \
            -netdev "user,id=net0,hostfwd=tcp:127.0.0.1:$ssh_port-:22" \
            -device virtio-rng-pci \
            -display none \
            -serial "file:$serial_log" \
            -monitor none -no-reboot >"$run_dir/qemu.log" 2>&1 &
    fi
    qemu_pid=$!
}

verify_guest_audio() {
    mode=$1
    ssh_guest '
        set -eu
        grep -qi virtio /proc/asound/cards
        wpctl get-volume @DEFAULT_AUDIO_SINK@ >/dev/null
        aplay -L | grep -qx default
    ' || fail 'Rocky did not expose the virtio-sound device through PipeWire/ALSA'
    say 'Rocky exposes the QEMU virtio-sound device and default audio path'
    if [ "$mode" = gui ]; then
        ssh_guest '
            set +e
            wpctl set-mute @DEFAULT_AUDIO_SINK@ 0
            wpctl set-volume @DEFAULT_AUDIO_SINK@ 0.70
            timeout 2 speaker-test -D default -t sine -f 523 -c 2 >/dev/null 2>&1
            status=$?
            test "$status" -eq 0 || test "$status" -eq 124
        ' || fail 'Rocky could not play the bounded QEMU CoreAudio test tone'
        say 'bounded Rocky playback reached the QEMU CoreAudio backend'
    fi
}

wait_for_ssh() {
    attempts=180
    while [ "$attempts" -gt 0 ]; do
        if ssh_guest true >/dev/null 2>&1; then
            return
        fi
        if ! kill -0 "$qemu_pid" 2>/dev/null; then
            tail -n 80 "$run_dir/qemu.log" "$run_dir/serial.log" >&2 || true
            fail 'QEMU exited before SSH became ready'
        fi
        attempts=$((attempts - 1))
        sleep 5
    done
    tail -n 80 "$run_dir/serial.log" >&2 || true
    fail 'timed out waiting for Rocky Linux SSH'
}

wait_for_guest_condition() {
    guest_condition=$1
    attempts=90
    stable_checks=0
    while [ "$attempts" -gt 0 ]; do
        if ssh_guest "$guest_condition" >/dev/null 2>&1; then
            stable_checks=$((stable_checks + 1))
            if [ "$stable_checks" -ge 5 ]; then
                return
            fi
        else
            stable_checks=0
        fi
        if ! kill -0 "$qemu_pid" 2>/dev/null; then
            tail -n 80 "$run_dir/qemu.log" "$run_dir/serial.log" >&2 || true
            fail 'QEMU exited before the guest condition became true'
        fi
        attempts=$((attempts - 1))
        sleep 2
    done
    fail "guest condition did not become true: $guest_condition"
}

wait_for_guest_reboot() {
    previous_boot_id=$1
    attempts=180
    while [ "$attempts" -gt 0 ]; do
        current_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null || true)
        if [ -n "$current_boot_id" ] && \
           [ "$current_boot_id" != "$previous_boot_id" ]; then
            return
        fi
        if ! kill -0 "$qemu_pid" 2>/dev/null; then
            tail -n 80 "$run_dir/qemu.log" "$run_dir/serial.log" >&2 || true
            fail 'QEMU exited before the guest completed its reboot'
        fi
        attempts=$((attempts - 1))
        sleep 5
    done
    fail 'guest boot ID did not change after reboot'
}

wait_for_qemu_exit() {
    attempts=120
    while kill -0 "$qemu_pid" 2>/dev/null && [ "$attempts" -gt 0 ]; do
        attempts=$((attempts - 1))
        sleep 1
    done
    if kill -0 "$qemu_pid" 2>/dev/null; then
        fail 'guest did not power off within two minutes'
    fi
    qemu_exit_status=0
    wait "$qemu_pid" || qemu_exit_status=$?
    qemu_pid=
    if [ "$qemu_exit_status" -ne 0 ]; then
        say "QEMU exited with status $qemu_exit_status after the guest powered off"
    fi
}

report_outpost_readiness() {
    ssh_guest '
        printf "login_manager="
        systemctl is-active outpost-login-manager.service || true
        printf "login_manager_restarts="
        systemctl show outpost-login-manager.service -p NRestarts --value || true
        printf "shells="
        pgrep -x outpost-shell | wc -l
        printf "%s\n" "--- metrics ---"
        cat /run/user/1000/outpost-gate4-metrics 2>/dev/null || true
        printf "%s\n" "--- overview ---"
        cat /run/user/1000/outpost-overview-ready 2>/dev/null || true
        printf "%s\n" "--- session journal ---"
        sudo journalctl -u outpost-login-manager.service -b --no-pager -n 120 || true
        printf "%s\n" "--- SELinux audit ---"
        for kind in AVC USER_AVC USER_ROLE_CHANGE USER_START USER_END; do
            sudo ausearch --input-logs -m "$kind" -ts today --raw 2>/dev/null || true
        done | tail -n 160
    ' >&2 || true
}

wait_for_login_manager() {
    attempts=60
    while [ "$attempts" -gt 0 ]; do
        if ssh_guest 'systemctl is-active --quiet outpost-login-manager.service && test -S /run/outpost/login-manager-v1.sock && ps -C outpost-greeter -o stat= | grep -qv "^[[:space:]]*Z"'; then
            return
        fi
        attempts=$((attempts - 1))
        sleep 2
    done
    report_outpost_readiness
    fail 'Outpost Login Manager did not reach the greeter'
}

request_authentication() {
    test_username=$1
    test_password=$2
    expected_response=$3
    test_answers=${4:-}
    ssh_guest "sudo -u outpost-greeter env TEST_USERNAME='$test_username' TEST_PASSWORD='$test_password' TEST_ANSWERS='$test_answers' EXPECTED_RESPONSE='$expected_response' python3 - <<'PY'
import os
import socket

username = os.environ['TEST_USERNAME'].encode()
password = os.environ['TEST_PASSWORD'].encode()
answers = [part.encode() for part in os.environ['TEST_ANSWERS'].split(',') if part]
session = b'outpost'
frame = (
    f'v1 authenticate {len(username)} {len(password)} {len(session)}\\n'.encode()
    + username + password + session
)
client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
client.connect('/run/outpost/login-manager-v1.sock')
client.sendall(frame)
# The write half stays open: PAM prompts are answered on this connection.
stream = client.makefile('rb')
while True:
    line = stream.readline().decode(errors='replace')
    fields = line.split()
    if len(fields) >= 3 and fields[0] == 'v1' and fields[1] in ('info', 'error'):
        if len(stream.read(int(fields[2]))) != int(fields[2]):
            raise SystemExit('message frame was truncated')
        continue
    if len(fields) >= 4 and fields[0] == 'v1' and fields[1] == 'prompt':
        number, length = int(fields[2]), int(fields[3])
        if len(stream.read(length)) != length:
            raise SystemExit('prompt frame was truncated')
        if not answers:
            raise SystemExit('prompt arrived without a prepared answer')
        answer = answers.pop(0)
        client.sendall(f'v1 answer {number} {len(answer)}\\n'.encode() + answer)
        continue
    break
if len(fields) < 2 or fields[0] != 'v1' or fields[1] != os.environ['EXPECTED_RESPONSE']:
    raise SystemExit(f'authentication failed: {line!r}')
if answers:
    raise SystemExit('a prepared answer was not asked for')
PY"
}

sign_in_and_out() {
    ssh_guest 'test ! -e /run/outpost/active-session-v1'
    request_authentication "$1" "$2" accepted "${3:-}"
    wait_for_guest_condition 'test -f /run/outpost/active-session-v1'
    session_pid=$(ssh_guest "sed -n 's/^pid=//p' /run/outpost/active-session-v1")
    ssh_guest "sudo kill -TERM -- -$session_pid 2>/dev/null || true"
    wait_for_login_manager
    ssh_guest 'test ! -e /run/outpost/active-session-v1'
}

authenticate_test_user() {
    test_password=outpost
    ssh_guest "printf '%s:%s\\n' outpost '$test_password' | sudo chpasswd"
    request_authentication outpost "$test_password" accepted
}

wait_for_authenticated_outpost() {
    attempts=90
    while [ "$attempts" -gt 0 ]; do
        if ssh_guest 'test -f /run/outpost/active-session-v1 && pgrep -u outpost -f "^/usr/bin/outpost-compositor$" >/dev/null && pgrep -u outpost -x outpost-shell >/dev/null'; then
            return
        fi
        attempts=$((attempts - 1))
        sleep 2
    done
    report_outpost_readiness
    fail 'authenticated Outpost session did not become ready'
}

wait_for_outpost() {
    attempts=60
    while [ "$attempts" -gt 0 ]; do
        if ssh_desktop_guest "systemctl is-active --quiet outpost-login-manager.service && test -f /run/outpost/active-session-v1 && find /run/user/1000 -maxdepth 1 -type s -name 'wayland-*' | grep -q . && test \"\$(pgrep -x outpost-shell | wc -l)\" -ge 1 && grep -Eq '^[1-9][0-9]* live Workspace framebuffers$' /run/user/1000/outpost-overview-ready"; then
            return
        fi
        if [ -n "$qemu_pid" ] && ! kill -0 "$qemu_pid" 2>/dev/null; then
            tail -n 80 "$run_dir/qemu.log" "$run_dir/serial.log" >&2 || true
            fail 'QEMU exited before the direct Outpost session became ready'
        fi
        attempts=$((attempts - 1))
        sleep 2
    done
    report_outpost_readiness
    if [ -n "$qemu_pid" ] && kill -0 "$qemu_pid" 2>/dev/null; then
        printf '%s\n' \
            'outpost-qemu: QEMU is still running; the harness will stop it after this readiness failure' >&2
    fi
    fail 'direct Outpost session infrastructure did not become ready'
}

verify_live_metrics() {
    first_metrics="$run_dir/metrics-first"
    second_metrics="$run_dir/metrics-second"
    ssh_desktop_guest 'cat /run/user/1000/outpost-gate4-metrics' >"$first_metrics"
    monitor_command 'sendkey ctrl-1'
    wait_for_view workspace-1
    monitor_command 'sendkey ctrl-shift-spc'
    wait_for_view overview
    monitor_command 'sendkey ctrl-2'
    wait_for_view workspace-2
    monitor_command 'sendkey ctrl-shift-spc'
    wait_for_view overview
    ssh_desktop_guest 'cat /run/user/1000/outpost-gate4-metrics' >"$second_metrics"
    for metric in output_frames input_to_present_samples; do
        first_value=$(sed -n "s/^$metric=//p" "$first_metrics")
        second_value=$(sed -n "s/^$metric=//p" "$second_metrics")
        test -n "$first_value" && test -n "$second_value" ||
            fail "Gate 4 metrics omitted $metric"
        test "$second_value" -gt "$first_value" ||
            fail "$metric did not advance during Workspace navigation"
        say "$metric advanced from $first_value to $second_value"
    done
}

monitor_command() {
    printf '%s\n' "$1" | nc -U -w 1 "$run_dir/monitor.sock" >/dev/null 2>&1 ||
        fail "QEMU monitor command failed: $1"
    # QEMU's sendkey default keeps keys pressed for 100 ms. Do not let the
    # following shortcut inherit a modifier whose view change was already
    # visible in the metrics file.
    sleep 0.2
}

wait_for_view() {
    expected_view=$1
    attempts=50
    while [ "$attempts" -gt 0 ]; do
        if ssh_desktop_guest "grep -qx 'view=$expected_view' /run/user/1000/outpost-gate4-metrics"; then
            return
        fi
        attempts=$((attempts - 1))
        sleep 0.1
    done
    observed_view=$(ssh_desktop_guest "sed -n 's/^view=//p' /run/user/1000/outpost-gate4-metrics" || true)
    say "view checkpoint expected $expected_view but observed ${observed_view:-missing}"
    fail "Outpost did not switch to $expected_view"
}

verify_view_switching() {
    minimum_samples=${1:-4}
    samples_before=$(ssh_desktop_guest "sed -n 's/^input_to_present_samples=//p' /run/user/1000/outpost-gate4-metrics")
    monitor_command 'sendkey ctrl-1'
    wait_for_view workspace-1
    monitor_command 'sendkey ctrl-shift-spc'
    wait_for_view overview
    monitor_command 'sendkey ctrl-2'
    wait_for_view workspace-2
    monitor_command 'sendkey ctrl-shift-spc'
    wait_for_view overview
    samples_after=$(ssh_desktop_guest "sed -n 's/^input_to_present_samples=//p' /run/user/1000/outpost-gate4-metrics")
    samples_recorded=$((samples_after - samples_before))
    test "$samples_recorded" -ge "$minimum_samples" ||
        fail 'view switching did not record input-to-present samples'
    say "accepted keyboard navigation recorded $samples_recorded input-to-present samples"
}

verify_shell_controls() {
    monitor_command 'sendkey ctrl-1'
    wait_for_view workspace-1
    monitor_command 'sendkey ctrl-shift-spc'
    wait_for_view overview
    monitor_command 'sendkey ctrl-2'
    wait_for_view workspace-2
    monitor_command 'sendkey ctrl-shift-spc'
    wait_for_view overview
    say 'trusted compositor input switched Overview and both Workspaces'
}

prepare_verification_workspaces() {
    # Cocoa forwards scrolling already interpreted by macOS. Do not invert it
    # again in the guest; direct Linux input retains the normal product default.
    qemu_natural_scroll=enabled
    case "$(uname -s)" in Darwin) qemu_natural_scroll=disabled ;; esac
    ssh_desktop_guest '
        install -d -m 0700 /home/outpost/.config/outpost
        printf "%s\n" "version=1" "workspace-count=2" "natural-scroll='"$qemu_natural_scroll"'" \
            > /home/outpost/.config/outpost/preferences.conf
        chmod 0600 /home/outpost/.config/outpost/preferences.conf
        rm -f /home/outpost/.config/outpost/config.toml
    '
}

snapshot_value() {
    key=$1
    file=$2
    sed -n "s/^$key=//p" "$file"
}

capture_snapshot() {
    destination=$1
    ssh_guest '
        pid=$(sed -n 's/^pid=//p' /run/outpost/active-session-v1)
        set -- $(cut -d " " -f14,15 /proc/$pid/stat)
        printf "clock_ticks=%s\n" "$(getconf CLK_TCK)"
        printf "cpu_ticks=%s\n" "$(( $1 + $2 ))"
        printf "rss_kib=%s\n" "$(grep "^VmRSS:" /proc/$pid/status | tr -cd "0-9")"
        printf "hwm_kib=%s\n" "$(grep "^VmHWM:" /proc/$pid/status | tr -cd "0-9")"
        printf "switches=%s\n" "$(( $(grep "^voluntary_ctxt_switches:" /proc/$pid/status | tr -cd "0-9") + $(grep "^nonvoluntary_ctxt_switches:" /proc/$pid/status | tr -cd "0-9") ))"
        cat /run/user/1000/outpost-gate4-metrics
    ' >"$destination"
}

assert_number_le() {
    value=$1
    budget=$2
    assertion_label=$3
    awk -v value="$value" -v budget="$budget" 'BEGIN { exit !(value <= budget) }' ||
        fail "$assertion_label exceeded budget: $value > $budget"
}

assert_counter_advanced() {
    key=$1
    start_file=$2
    end_file=$3
    start_value=$(snapshot_value "$key" "$start_file")
    end_value=$(snapshot_value "$key" "$end_file")
    test "$end_value" -gt "$start_value" ||
        fail "$key did not advance during the active soak"
}

assert_counter_stable() {
    key=$1
    start_file=$2
    end_file=$3
    start_value=$(snapshot_value "$key" "$start_file")
    end_value=$(snapshot_value "$key" "$end_file")
    test "$end_value" = "$start_value" ||
        fail "$key changed during the idle soak: $start_value -> $end_value"
}

measure_interval() {
    interval_name=$1
    start_file=$2
    end_file=$3
    cpu_budget=$4
    rss_growth_budget=$5
    switches_budget=$6

    clock_ticks=$(snapshot_value clock_ticks "$start_file")
    cpu_start=$(snapshot_value cpu_ticks "$start_file")
    cpu_end=$(snapshot_value cpu_ticks "$end_file")
    rss_start=$(snapshot_value rss_kib "$start_file")
    rss_end=$(snapshot_value rss_kib "$end_file")
    hwm_end=$(snapshot_value hwm_kib "$end_file")
    switches_start=$(snapshot_value switches "$start_file")
    switches_end=$(snapshot_value switches "$end_file")
    cpu_percent=$(awk -v delta="$((cpu_end - cpu_start))" \
        -v hz="$clock_ticks" -v seconds="$soak_seconds" \
        'BEGIN { printf "%.2f", delta * 100 / (hz * seconds) }')
    switches_per_second=$(awk -v delta="$((switches_end - switches_start))" \
        -v seconds="$soak_seconds" 'BEGIN { printf "%.2f", delta / seconds }')
    rss_growth=$((rss_end - rss_start))

    say "$interval_name: cpu=$cpu_percent% rss=${rss_end}KiB growth=${rss_growth}KiB switches=$switches_per_second/s"
    assert_number_le "$cpu_percent" "$cpu_budget" "$interval_name CPU percent"
    assert_number_le "$rss_end" "$active_rss_kib_budget" "$interval_name RSS KiB"
    assert_number_le "$hwm_end" "$active_rss_kib_budget" "$interval_name high-water RSS KiB"
    assert_number_le "$rss_growth" "$rss_growth_budget" "$interval_name RSS growth KiB"
    assert_number_le "$switches_per_second" "$switches_budget" \
        "$interval_name context switches per second"
}

write_performance_report() {
    report_stage=$1
    report_path=$2
    shift 2

    {
        printf 'Outpost Gate 4 performance report\n'
        printf 'stage=%s\n' "$report_stage"
        printf 'soak_seconds=%s\n' "$soak_seconds"
        printf 'budgets: active_cpu_percent<=%s active_rss_kib<=%s active_rss_growth_kib<=%s active_switches_per_second<=%s active_frames_per_second<=%s frames_at_or_below_%sus>=99.9%% absolute_max_render_us<=%s max_input_to_present_us<=%s idle_cpu_percent<=%s idle_rss_growth_kib<=%s idle_switches_per_second<=%s\n' \
            "$active_cpu_percent_budget" "$active_rss_kib_budget" \
            "$active_rss_growth_kib_budget" "$active_switches_per_second_budget" \
            "$active_frames_per_second_budget" "$render_p999_us_budget" \
            "$render_absolute_us_budget" \
            "$input_to_present_us_budget" "$idle_cpu_percent_budget" \
            "$idle_rss_growth_kib_budget" "$idle_switches_per_second_budget"
        while [ "$#" -ge 2 ]; do
            snapshot_label=$1
            snapshot_path=$2
            shift 2
            if [ -f "$snapshot_path" ]; then
                printf '\n[%s]\n' "$snapshot_label"
                cat "$snapshot_path"
            fi
        done
    } >"$report_path"
}

verify_performance_soaks() {
    active_start="$run_dir/active-start"
    active_end="$run_dir/active-end"
    idle_start="$run_dir/idle-start"
    idle_end="$run_dir/idle-end"
    performance_report="$cache_dir/last-gate4-performance.txt"
    diagnostic_report=$performance_report

    say "stabilizing the active workload for ${performance_warmup_seconds}s"
    sleep "$performance_warmup_seconds"
    say "starting ${soak_seconds}s active Gate 4 soak"
    capture_snapshot "$active_start"
    active_deadline=$(( $(date +%s) + soak_seconds ))
    while [ "$(date +%s)" -lt "$active_deadline" ]; do
        monitor_command 'sendkey ctrl-1'
        monitor_command 'sendkey ctrl-shift-spc'
        monitor_command 'sendkey ctrl-2'
        monitor_command 'sendkey ctrl-shift-spc'
    done
    capture_snapshot "$active_end"
    write_performance_report active-captured "$performance_report" \
        active-start "$active_start" active-end "$active_end"
    measure_interval active "$active_start" "$active_end" \
        "$active_cpu_percent_budget" "$active_rss_growth_kib_budget" \
        "$active_switches_per_second_budget"
    for metric in output_frames input_to_present_samples; do
        assert_counter_advanced "$metric" "$active_start" "$active_end"
    done
    active_inputs=$(( $(snapshot_value input_to_present_samples "$active_end") - $(snapshot_value input_to_present_samples "$active_start") ))
    active_frames=$(( $(snapshot_value output_frames "$active_end") - $(snapshot_value output_frames "$active_start") ))
    active_frame_rate=$(awk -v frames="$active_frames" -v seconds="$soak_seconds" \
        'BEGIN { printf "%.2f", frames / seconds }')
    assert_number_le "$active_frame_rate" "$active_frames_per_second_budget" \
        'active output frames per second'
    active_slow_frames=$(( $(snapshot_value render_frames_over_33ms "$active_end") - $(snapshot_value render_frames_over_33ms "$active_start") ))
    test $((active_slow_frames * 1000)) -le "$active_frames" ||
        fail "more than 0.1% of active frames exceeded ${render_p999_us_budget}us: $active_slow_frames of $active_frames"
    assert_number_le "$(snapshot_value max_render_us "$active_end")" \
        "$render_absolute_us_budget" 'absolute maximum render microseconds'
    assert_number_le "$(snapshot_value max_input_to_present_us "$active_end")" \
        "$input_to_present_us_budget" 'maximum input-to-present microseconds'
    say "active: frames=$active_frames inputs=$active_inputs rate=$active_frame_rate/s over_${render_p999_us_budget}us=$active_slow_frames max_render=$(snapshot_value max_render_us "$active_end")us max_input=$(snapshot_value max_input_to_present_us "$active_end")us"

    sleep 2
    say "starting ${soak_seconds}s idle Gate 4 soak"
    capture_snapshot "$idle_start"
    sleep "$soak_seconds"
    capture_snapshot "$idle_end"
    write_performance_report idle-captured "$performance_report" \
        active-start "$active_start" active-end "$active_end" \
        idle-start "$idle_start" idle-end "$idle_end"
    measure_interval idle "$idle_start" "$idle_end" \
        "$idle_cpu_percent_budget" "$idle_rss_growth_kib_budget" \
        "$idle_switches_per_second_budget"
    for metric in output_frames workspace_1_frames workspace_2_frames \
        input_to_present_samples; do
        assert_counter_stable "$metric" "$idle_start" "$idle_end"
    done
    say 'idle: Workspace renders, output frames, and input samples stayed unchanged'

    write_performance_report passed "$performance_report" \
        active-start "$active_start" active-end "$active_end" \
        idle-start "$idle_start" idle-end "$idle_end"
    say "retained performance trace: $performance_report"
}

verify_restart_recovery() {
    old_manager=$(ssh_guest 'systemctl show -p MainPID --value outpost-login-manager.service')
    old_session=$(ssh_guest "sed -n 's/^pid=//p' /run/outpost/active-session-v1")
    test "$old_manager" -gt 0 || fail 'OLM had no main PID before recovery probe'
    test "$old_session" -gt 0 || fail 'Outpost had no authenticated session PID'

    ssh_guest "sudo kill -KILL -- -$old_session"
    wait_for_login_manager
    ssh_guest 'test ! -e /run/outpost/active-session-v1'
    say "OLM recovered to a fresh greeter after session $old_session exited"

    authenticate_test_user
    wait_for_authenticated_outpost
    wait_for_outpost

    second_session=$(ssh_guest "sed -n 's/^pid=//p' /run/outpost/active-session-v1")
    ssh_guest 'sudo systemctl kill --kill-whom=main --signal=KILL outpost-login-manager.service'
    attempts=30
    while [ "$attempts" -gt 0 ]; do
        new_manager=$(ssh_guest 'systemctl show -p MainPID --value outpost-login-manager.service')
        if test "$new_manager" -gt 0 && test "$new_manager" != "$old_manager"; then
            break
        fi
        attempts=$((attempts - 1))
        sleep 1
    done
    test "$attempts" -gt 0 || fail 'OLM did not restart with a new manager PID'
    wait_for_login_manager
    ssh_guest "! kill -0 '$second_session' 2>/dev/null"
    authenticate_test_user
    wait_for_authenticated_outpost
    wait_for_outpost
    verify_view_switching 1
    verify_live_metrics
    say "OLM recovered from forced manager failure: pid $old_manager -> $new_manager"
}

configure_security_profile() {
    profile=$1
    case "$profile" in
        targeted)
            ssh_guest 'getenforce; sestatus'
            ;;
        mls)
            say 'installing and selecting the Rocky full MLS policy'
            previous_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id')
            # Schedule the generic full relabel before installing the
            # alternate policy. Once selinux-policy-mls is present, fixfiles
            # reloads policy and makes the current targeted SSH domain
            # unusable. The marker is consumed only on the next boot, after
            # SELINUXTYPE=mls has been selected.
            ssh_guest 'sudo fixfiles -F onboot; sync'
            wait_for_guest_condition 'test -e /.autorelabel'
            say 'full relabel is scheduled for the MLS boot'
            # Installing an additional SELinux policy can reload policy and
            # terminate the SSH domain that performed the transaction. Treat
            # that transport loss as expected, reconnect, and verify the RPMs
            # before changing the inactive MLS store.
            ssh_guest '
                set -eu
                sudo dnf install -y selinux-policy-mls policycoreutils-python-utils
            ' || true
            wait_for_guest_condition \
                'rpm -q selinux-policy-mls policycoreutils-python-utils'
            say 'MLS policy packages are installed and SSH is stable'
            ssh_guest 'sudo semodule -N -s mls -i \
                /usr/share/outpost/selinux/outpost_login_manager.pp' || true
            wait_for_guest_condition \
                'sudo semodule -N -s mls -l | grep -qx outpost_login_manager'
            say 'MLS network-broker policy is installed in the inactive store'
            ssh_guest 'sudo semanage login -N -S mls -a -s sysadm_u \
                -r s0-s15:c0.c1023 outpost' || true
            wait_for_guest_condition \
                'sudo grep -qx "outpost:sysadm_u:s0-s15:c0.c1023" /var/lib/selinux/mls/active/seusers.local'
            say 'MLS administrator login mapping is persisted and SSH is stable'
            # Permit the administrator mapping through both stock login paths:
            # SSH keeps the disposable harness control channel available and
            # XDM authorizes OLM's graphical PAM transition. These are MLS
            # policy switches, not Outpost allow rules, and remain scoped to
            # the throwaway matrix guest.
            ssh_guest 'sudo semanage boolean -N -S mls -m --on \
                ssh_sysadm_login; \
                sudo semanage boolean -N -S mls -m --on \
                xdm_sysadm_login' || true
            wait_for_guest_condition \
                'sudo grep -qx "ssh_sysadm_login=1" /var/lib/selinux/mls/active/booleans.local && \
                 sudo grep -qx "xdm_sysadm_login=1" /var/lib/selinux/mls/active/booleans.local'
            say 'MLS administrator login transitions are persisted'
            ssh_guest 'sudo semanage fcontext -N -S mls -a -t xdm_exec_t \
                /usr/bin/outpost-login-manager' || true
            wait_for_guest_condition \
                'sudo grep -Fqx "/usr/bin/outpost-login-manager    system_u:object_r:xdm_exec_t:s0" /var/lib/selinux/mls/active/file_contexts.local'
            say 'MLS login-manager executable context is persisted'
            ssh_guest 'sudo semanage fcontext -N -S mls -a \
                -t outpost_network_broker_exec_t \
                /usr/bin/outpost-network-broker' || true
            wait_for_guest_condition \
                'sudo grep -Fqx "/usr/bin/outpost-network-broker    system_u:object_r:outpost_network_broker_exec_t:s0" /var/lib/selinux/mls/active/file_contexts.local'
            say 'MLS network-broker executable context is persisted'
            ssh_guest 'sudo semanage fcontext -N -S mls -a -t xdm_var_run_t \
                "/run/outpost(/.*)?"' || true
            wait_for_guest_condition \
                'sudo grep -Fqx "/run/outpost(/.*)?    system_u:object_r:xdm_var_run_t:s0" /var/lib/selinux/mls/active/file_contexts.local'
            say 'MLS login-manager runtime context is persisted'
            ssh_guest 'sudo semanage fcontext -N -S mls -a -t xdm_var_lib_t \
                "/var/lib/outpost-greeter(/.*)?"' || true
            wait_for_guest_condition \
                'sudo grep -Fqx "/var/lib/outpost-greeter(/.*)?    system_u:object_r:xdm_var_lib_t:s0" /var/lib/selinux/mls/active/file_contexts.local'
            say 'MLS greeter state context is persisted'
            ssh_guest '
                set -eu
                sudo sed -i "s/^SELINUX=.*/SELINUX=permissive/" /etc/selinux/config
                sudo sed -i "s/^SELINUXTYPE=.*/SELINUXTYPE=mls/" /etc/selinux/config
                sync
            '
            say 'MLS permissive first boot is configured'
            monitor_command system_reset
            wait_for_guest_reboot "$previous_boot_id"
            ssh_guest '
                set -eu
                test "$(getenforce)" = Permissive
                test "$(sestatus | sed -n "s/^Loaded policy name:[[:space:]]*//p")" = mls
                test ! -e /.autorelabel
                sudo grep -qx "outpost:sysadm_u:s0-s15:c0.c1023" \
                    /var/lib/selinux/mls/active/seusers.local
                sudo sed -i "s/^SELINUX=.*/SELINUX=enforcing/" /etc/selinux/config
                sync
            '
            previous_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id')
            monitor_command system_reset
            wait_for_guest_reboot "$previous_boot_id"
            ssh_guest '
                set -eu
                test "$(getenforce)" = Enforcing
                test "$(sestatus | sed -n "s/^Loaded policy name:[[:space:]]*//p")" = mls
                sudo grep -qx "outpost:sysadm_u:s0-s15:c0.c1023" \
                    /var/lib/selinux/mls/active/seusers.local
            '
            ;;
        stig|stig_gui)
            say "installing and applying the RHEL 10 $profile SCAP profile"
            profile_id="xccdf_org.ssgproject.content_profile_$profile"
            ssh_guest "
                set -eu
                sudo dnf install -y openscap-scanner scap-security-guide
                sudo install -d -o outpost -g outpost -m 0700 /var/tmp/outpost-security
                rpm -q openscap-scanner scap-security-guide selinux-policy \
                    | sudo tee /var/tmp/outpost-security/package-versions.txt >/dev/null
                sudo oscap info /usr/share/xml/scap/ssg/content/ssg-rl10-ds.xml \
                    > /var/tmp/outpost-security/content-info.txt
                set +e
                sudo oscap xccdf eval --profile '$profile_id' \
                    --results-arf /var/tmp/outpost-security/pre-remediation.arf.xml \
                    --report /var/tmp/outpost-security/pre-remediation.html \
                    /usr/share/xml/scap/ssg/content/ssg-rl10-ds.xml \
                    > /var/tmp/outpost-security/pre-remediation.log 2>&1
                status=\$?
                printf '%s\n' \"\$status\" | sudo tee \
                    /var/tmp/outpost-security/pre-remediation.status >/dev/null
                test \"\$status\" -eq 0 || test \"\$status\" -eq 2 || exit \"\$status\"
                sudo env OUTPOST_SCAP_PROFILE='$profile_id' sh -c '
                    set +e
                    oscap xccdf eval --remediate \
                        --profile \"\$OUTPOST_SCAP_PROFILE\" \
                        --results-arf /var/tmp/outpost-security/remediation.arf.xml \
                        --report /var/tmp/outpost-security/remediation.html \
                        /usr/share/xml/scap/ssg/content/ssg-rl10-ds.xml \
                        > /var/tmp/outpost-security/remediation.log 2>&1
                    status=\$?
                    printf \"%s\n\" \"\$status\" \
                        > /var/tmp/outpost-security/remediation.status
                    usermod -p \"\$(openssl passwd -6 outpost)\" outpost
                    chage -E -1 -I -1 -M 60 -m 1 -W 7 \
                        -d \"\$(date +%F)\" outpost
                    faillock --user outpost --reset 2>/dev/null || true
                    useradd --create-home --shell /bin/bash \
                        outpost-qemu-harness 2>/dev/null || true
                    usermod -p \"\$(openssl passwd -6 \"\$(openssl rand -hex 24)\")\" \
                        outpost-qemu-harness
                    install -d -o outpost-qemu-harness -g outpost-qemu-harness \
                        -m 0700 /home/outpost-qemu-harness/.ssh
                    install -o outpost-qemu-harness -g outpost-qemu-harness \
                        -m 0600 /home/outpost/.ssh/authorized_keys \
                        /home/outpost-qemu-harness/.ssh/authorized_keys
                    restorecon -RF /home/outpost-qemu-harness
                    printf \"%s\n\" \
                        \"outpost-qemu-harness ALL=(ALL) NOPASSWD: ALL\" \
                        > /etc/sudoers.d/outpost-qemu-harness
                    chmod 0440 /etc/sudoers.d/outpost-qemu-harness
                    if command -v fapolicyd-cli >/dev/null 2>&1; then
                        find /usr/bin /usr/sbin /usr/libexec \
                            -maxdepth 2 -type f -name "outpost-*" -print | \
                            while IFS= read -r path; do
                                fapolicyd-cli --file add "\$path" \
                                    --trust-file outpost
                            done
                        fapolicyd-cli --update
                    fi
                    test \"\$status\" -eq 0 || test \"\$status\" -eq 2
                '
            "
            ssh_user=outpost-qemu-harness
            previous_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id')
            ssh_guest 'sudo reboot' >/dev/null 2>&1 || true
            wait_for_guest_reboot "$previous_boot_id"
            ssh_guest 'sudo chown outpost-qemu-harness:outpost-qemu-harness \
                /var/tmp/outpost-security && sudo chmod 0700 \
                /var/tmp/outpost-security'
            ssh_guest "
                set -eu
                set +e
                sudo oscap xccdf eval --profile '$profile_id' \
                    --results-arf /var/tmp/outpost-security/post-remediation.arf.xml \
                    --report /var/tmp/outpost-security/post-remediation.html \
                    /usr/share/xml/scap/ssg/content/ssg-rl10-ds.xml \
                    > /var/tmp/outpost-security/post-remediation.log 2>&1
                status=\$?
                printf '%s\n' \"\$status\" | sudo tee \
                    /var/tmp/outpost-security/post-remediation.status >/dev/null
                test \"\$status\" -eq 0 || test \"\$status\" -eq 2
            "
            # SCAP selects the non-graphical boot target. Preserve that result
            # above, then restore the product's documented boot contract so
            # the reboot probe exercises OLM rather than stopping at a TTY.
            ssh_guest 'sudo systemctl set-default graphical.target'
            ;;
        *) fail "unknown security profile: $profile" ;;
    esac
}

verify_security_contexts() {
    profile=$1
    expected_policy=targeted
    if [ "$profile" = mls ]; then
        expected_policy=mls
    fi
    ssh_guest "
        set -eu
        test \"\$(getenforce)\" = Enforcing
        test \"\$(sestatus | sed -n 's/^Loaded policy name:[[:space:]]*//p')\" = '$expected_policy'
        systemctl is-active --quiet outpost-login-manager.service
        test \"\$(ps -eZ | awk '/outpost-login-m/ { print \$1; exit }')\" != \
            system_u:system_r:unconfined_service_t:s0
        ps -eZ | awk '/outpost-greeter/ && /:xdm_t:/ { found=1 } END { exit !found }'
        test \"\$(stat -c %C /run/outpost/login-manager-v1.sock)\" = \
            system_u:object_r:xdm_var_run_t:s0
    "
}

verify_security_lifecycle() {
    profile=$1
    prepare_verification_workspaces
    ssh_guest 'sudo faillock --user outpost --reset 2>/dev/null || true'
    wait_for_login_manager
    verify_security_contexts "$profile"
    authenticate_test_user
    wait_for_authenticated_outpost
    wait_for_outpost
    verify_shell_controls
    ssh_guest '
        ps -eZ | awk "/outpost-network/ && /:outpost_network_broker_t:/ { found=1 } END { exit !found }"
    ' || fail "$profile network broker did not enter its dedicated SELinux domain"
    ssh_guest '
        pgrep -u outpost -f "^/usr/bin/outpost-workspace-supervisor" >/dev/null
    ' || fail "$profile Workspace supervisors are not running as the authenticated user"
    if [ "$profile" = mls ]; then
        ssh_guest '
            set -eu
            ps -e -o label= -o comm= | grep -Eq \
                "^sysadm_u:sysadm_r:sysadm_t:.*[[:space:]]+outpost-shell$"
            ps -e -o label= -o comm= | grep -Eq \
                "^sysadm_u:sysadm_r:sysadm_t:.*[[:space:]]+outpost-composi$"
        ' || fail 'MLS graphical processes did not enter the mapped administrator context'
    else
        ssh_guest '
            ps -eZ | awk "/outpost-shell/ && !/:xdm_t:/ && !/:unconfined_service_t:/ { found=1 } END { exit !found }"
        '
    fi
    session_pid=$(ssh_guest "sed -n 's/^pid=//p' /run/outpost/active-session-v1")
    ssh_guest "sudo kill -TERM -- -$session_pid" ||
        fail "$profile authenticated session could not be terminated"
    wait_for_login_manager
    ssh_guest 'test ! -e /run/outpost/active-session-v1'
    verify_security_contexts "$profile"
    ssh_guest '
        records=$(
            sudo ausearch --input-logs -m AVC -ts today --raw 2>/dev/null || true
            sudo ausearch --input-logs -m USER_AVC -ts today --raw 2>/dev/null || true
        )
        if printf "%s\n" "$records" | grep -Eq \
            "comm=\"outpost|scontext=[^ ]*:(xdm_t|outpost_network_broker_t):|path=\"/run/outpost"; then
            printf "%s\n" "$records" >&2
            exit 1
        fi
    '
    say "$profile security login, Workspace, logout, and greeter recovery passed"
}

verify_stig_pam_controls() {
    ssh_guest '
        set -eu
        sudo useradd --create-home --shell /bin/bash outpost-expired
        hash=$(openssl passwd -6 outpost)
        sudo usermod -p "$hash" outpost-expired
        sudo chage -d 0 outpost-expired
    '
    # The expired token is renewed inside one conversation: PAM asks for the
    # current password again and then twice for the new one. After that the new
    # password alone is enough.
    sign_in_and_out outpost-expired outpost 'outpost,Re7new-Al4Vau-Lt9!,Re7new-Al4Vau-Lt9!'
    sign_in_and_out outpost-expired 'Re7new-Al4Vau-Lt9!'
    # systemd keeps the service manager of the account for some seconds.
    wait_for_guest_condition '! pgrep -u outpost-expired'
    ssh_guest '
        set -eu
        sudo userdel --remove outpost-expired
        sudo useradd --create-home --shell /bin/bash outpost-locked
        hash=$(openssl passwd -6 outpost)
        sudo usermod -p "$hash" outpost-locked
        sudo faillock --user outpost-locked --reset 2>/dev/null || true
    '

    attempts=3
    while [ "$attempts" -gt 0 ]; do
        request_authentication outpost-locked definitely-wrong denied
        attempts=$((attempts - 1))
    done
    request_authentication outpost-locked outpost denied
    ssh_guest '
        set -eu
        sudo faillock --user outpost-locked | grep -q outpost-locked
        sudo faillock --user outpost-locked --reset
        sudo userdel --remove outpost-locked
    '
    say 'STIG password-expiry and PAM lockout controls passed'
}

verify_stig_system_controls() {
    ssh_guest '
        set -eu
        systemctl is-active --quiet auditd.service
        sudo auditctl -s | grep -Eq "^enabled[[:space:]]+[12]$"
        findmnt -n -o OPTIONS /run | grep -Eq "(^|,)rw(,|$)"
        findmnt -n -o OPTIONS /run | grep -Eq "(^|,)nosuid(,|$)"
        findmnt -n -o OPTIONS /run | grep -Eq "(^|,)nodev(,|$)"
        test "$(stat -c %U:%G:%a /etc/outpost/login-manager.conf)" = root:root:644
        test "$(stat -c %U:%G:%a /etc/systemd/system/outpost-login-manager.service)" = root:root:644
        test "$(systemctl show outpost-login-manager.service -p UMask --value)" = 0027
        test "$(systemctl show outpost-login-manager.service -p RuntimeDirectoryMode --value)" = 0755
        systemctl show outpost-login-manager.service -p RestrictAddressFamilies --value |
            grep -q AF_UNIX
        systemd-analyze security outpost-login-manager.service --no-pager \
            > /var/tmp/outpost-security/service-security.txt
    '
    say 'STIG audit, filesystem, and service-hardening controls passed'
}

verify_stig_audit_lifecycle() {
    ssh_guest '
        set -eu
        starts=$(sudo ausearch --input-logs -m USER_START -ts today --raw 2>/dev/null)
        ends=$(sudo ausearch --input-logs -m USER_END -ts today --raw 2>/dev/null)
        printf "%s\n" "$starts" | grep -F "/usr/sbin/outpost-login-manager" |
            grep -q "acct=\"outpost\".*res=success"
        printf "%s\n" "$ends" | grep -F "/usr/sbin/outpost-login-manager" |
            grep -q "acct=\"outpost\""
    '

    authenticate_test_user
    wait_for_authenticated_outpost
    failed_pid=$(ssh_guest "sed -n 's/^pid=//p' /run/outpost/active-session-v1")
    ssh_guest "sudo kill -KILL $failed_pid"
    wait_for_login_manager
    ssh_guest 'test ! -e /run/outpost/active-session-v1'

    previous_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id')
    ssh_guest 'sudo reboot' >/dev/null 2>&1 || true
    wait_for_guest_reboot "$previous_boot_id"
    wait_for_login_manager
    verify_security_contexts targeted
    say 'STIG audit, forced-child recovery, and reboot controls passed'
}

verify_mls_denial() {
    ssh_guest '
        set -eu
        printf "%s\n" "[SELinux]" "Level=s99" | \
            sudo tee /etc/outpost/login-manager.conf >/dev/null
        sudo systemctl restart outpost-login-manager.service
    '
    wait_for_login_manager
    authenticate_test_user
    sleep 3
    ssh_guest '
        set -eu
        test ! -e /run/outpost/active-session-v1
        ! pgrep -u outpost -f "^/usr/bin/outpost-compositor$" >/dev/null
        sudo install -m 0644 /home/outpost/src/platform/login-manager/login-manager.conf \
            /etc/outpost/login-manager.conf
        sudo systemctl restart outpost-login-manager.service
    '
    wait_for_login_manager
    say 'MLS unavailable level failed closed before graphical session creation'
}

collect_security_evidence() {
    test -n "$security_evidence_dir" || return 0
    mkdir -p "$security_evidence_dir"
    cp "$run_dir/qemu.log" "$run_dir/serial.log" "$security_evidence_dir/" \
        2>/dev/null || true
    if ssh_guest true >/dev/null 2>&1; then
        ssh_guest '
            printf "%s\n" "--- release ---"
            cat /etc/os-release
            printf "%s\n" "--- selinux ---"
            sestatus
            printf "%s\n" "--- mappings ---"
            sudo semanage login -l 2>/dev/null || true
            printf "%s\n" "--- contexts ---"
            ps -eZ | grep -E "outpost|COMMAND" || true
            printf "%s\n" "--- service ---"
            systemctl status outpost-login-manager.service --no-pager -l || true
        ' >"$security_evidence_dir/environment.txt" 2>&1 || true
        ssh_guest 'sudo journalctl -b --no-pager' \
            >"$security_evidence_dir/guest-journal.log" 2>&1 || true
        ssh_guest 'for kind in AVC USER_AVC USER_LOGIN USER_START USER_END; do sudo ausearch --input-logs -m "$kind" -ts today --raw 2>/dev/null || true; done' \
            >"$security_evidence_dir/audit.log" 2>&1 || true
        ssh_guest 'sudo cat /var/log/audit/audit.log 2>/dev/null || true' \
            >"$security_evidence_dir/audit-raw.log" 2>&1 || true
        ssh_guest 'if sudo test -d /var/tmp/outpost-security; then sudo tar -C /var/tmp/outpost-security -cf - .; fi' \
            >"$security_evidence_dir/scap-artifacts.tar" 2>/dev/null || true
    fi
    printf '%s\n' "${qemu_exit_status:-running}" \
        >"$security_evidence_dir/qemu-exit-status"
    security_evidence_collected=true
    say "retained $security_profile evidence: $security_evidence_dir"
}

verify_final_empty_state() {
    attempts=40
    while [ "$attempts" -gt 0 ]; do
        if ssh_desktop_guest "grep -qx 'client_windows=0' /run/user/1000/outpost-gate4-metrics && grep -qx 'shell_empty_states=2' /run/user/1000/outpost-gate4-metrics"; then
            say 'both native GTK Workspace empty states remained visible'
            return
        fi
        attempts=$((attempts - 1))
        sleep 0.25
    done
    ssh_desktop_guest 'cat /run/user/1000/outpost-gate4-metrics; ps -u outpost -o pid=,ppid=,comm=,args=' >&2 || true
    fail 'final verification did not retain both Workspace empty states'
}

prepare_base() {
    provision_hash=$(sha256_file "$project_root/tools/qemu/provision-base.sh")
    printf '%s\n%s\n%s\n' "$rocky_checksum" "$provision_hash" "$guest_disk_size" \
        >"$run_dir/base-inputs"
    base_fingerprint=$(sha256_file "$run_dir/base-inputs")
    if [ -f "$prepared_image" ] && [ -f "$prepared_stamp" ] &&
       [ "$(sed -n '1p' "$prepared_stamp")" = "$base_fingerprint" ]; then
        say 'reusing prepared Rocky desktop base'
        return
    fi

    say 'preparing Rocky Outpost base (first run installs the exact test dependencies)'
    base_build="$run_dir/prepared.qcow2"
    qemu-img create -q -f qcow2 -F qcow2 -b "$cloud_image" "$base_build"
    qemu-img resize -q "$base_build" "$guest_disk_size"
    make_cloud_init "outpost-base-$base_fingerprint" \
        "$run_dir/base-seed" "$run_dir/base-seed.iso"
    start_qemu headless "$base_build" "$run_dir/base-seed.iso" \
        "$run_dir/serial.log"
    wait_for_ssh
    say 'installing the Rocky Outpost test dependencies and Rust'
    ssh_guest 'sudo sh -s' <"$project_root/tools/qemu/provision-base.sh"
    ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
    wait_for_qemu_exit
    qemu-img check -q "$base_build" ||
        fail 'prepared Rocky image failed structural validation'
    mv "$base_build" "$prepared_image"
    printf '%s\n' "$base_fingerprint" >"$prepared_stamp"
    say 'prepared Rocky desktop base cached'
}

copy_and_install_rpm() {
    run_mode=$1
    mkdir -p "$project_root/.cache/outpost-rpm"
    rpm_release=$(sh "$project_root/tools/rpm/test-source.sh" "$project_root" \
        "$project_root/.cache/outpost-rpm/test-source.tar")
    require_command scp
    say "copying test sources and selecting RPM $rpm_release"
    ssh_transport="ssh -i $ssh_key -p $ssh_port -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR"
    rsync -a --delete \
        --exclude .cache \
        --exclude '*.rpm' \
        --exclude build \
        --exclude rpmbuild \
        --exclude target \
        --exclude '*/target' \
        -e "$ssh_transport" \
        "$project_root/" "$ssh_user@127.0.0.1:/home/outpost/src/"

    # A linked Git worktree stores an absolute host-side gitdir pointer in its
    # .git file. That pointer cannot resolve inside the guest. The verification
    # checks need repository-root semantics, not host history, so establish
    # bounded ephemeral metadata for the copied checkout when necessary.
    ssh_guest '
        cd /home/outpost/src
        if ! git rev-parse --show-toplevel >/dev/null 2>&1; then
            rm -f .git
            git init -q
        fi
    '

    scp -i "$ssh_key" -P "$ssh_port" -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
        "$project_root/.cache/outpost-rpm/test-source.tar" \
        "$ssh_user@127.0.0.1:/home/outpost/source.tar"
    ssh_guest 'rm -f /home/outpost/outpost-test.rpm'
    host_rpm="$project_root/outpost-0.1.0-$rpm_release.el10.$guest_arch.rpm"
    if [ -f "$host_rpm" ]; then
        scp -i "$ssh_key" -P "$ssh_port" -o BatchMode=yes -o StrictHostKeyChecking=no \
            -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$host_rpm" \
            "$ssh_user@127.0.0.1:/home/outpost/outpost-test.rpm"
    fi
    if [ "$run_mode" = verify ]; then
        say 'verifying sources and installing the matching RPM inside Rocky Linux'
        ssh_guest "OUTPOST_RPM_RELEASE=$rpm_release sh -s" <"$project_root/tools/qemu/run-gate4-verify.sh"
    else
        say 'installing the matching Outpost RPM inside Rocky Linux'
        ssh_guest "OUTPOST_RPM_RELEASE=$rpm_release sh -s" <"$project_root/tools/qemu/run-gate4.sh"
    fi

}

redeploy_running_vm() {
    require_command ssh
    require_command rsync
    mkdir -p "$cache_dir"
    ensure_ssh_key
    ssh_guest true >/dev/null 2>&1 ||
        fail "no running Outpost QEMU VM is reachable on SSH port $ssh_port"

    copy_and_install_rpm review
    say 'restarting the rebuilt Outpost desktop'
    ssh_guest 'sudo systemctl restart outpost-login-manager.service'
    wait_for_login_manager
    say 'matching RPM installed in the running QEMU VM'
}

cleanup() {
    if [ -n "$run_dir" ] && [ -d "$run_dir" ] && \
       [ -n "$security_profile" ] && \
       [ "$security_evidence_collected" != true ]; then
        # Collect while the guest is still reachable. Stopping QEMU first
        # discards the journal and audit evidence needed to diagnose a failed
        # hardened login transition.
        collect_security_evidence
    fi
    if [ -n "$run_dir" ] && [ -d "$run_dir" ]; then
        if [ "$test_passed" != true ]; then
            evidence_dir=$(mktemp -d "$cache_dir/qemu-failure.XXXXXX") || evidence_dir=
        fi
        if [ -n "${evidence_dir:-}" ]; then
            cp "$run_dir/qemu.log" "$run_dir/serial.log" "$evidence_dir/" 2>/dev/null || true
            if ssh_guest true >/dev/null 2>&1; then
                ssh_guest 'sudo journalctl -b --no-pager' \
                    >"$evidence_dir/guest-journal.log" 2>&1 || true
            fi
            printf '%s\n' "${qemu_exit_status:-unknown}" >"$evidence_dir/qemu-exit-status"
            diagnostic_report="$evidence_dir/qemu-exit-status"
            printf 'outpost-qemu: retained failure evidence: %s\n' "$evidence_dir" >&2
        fi
        if [ -n "$qemu_pid" ] && kill -0 "$qemu_pid" 2>/dev/null; then
            kill "$qemu_pid" 2>/dev/null || true
            wait "$qemu_pid" 2>/dev/null || true
            qemu_pid=
        fi
        case "$run_dir" in
            "${TMPDIR:-/tmp}"/outpost-qemu.*) rm -rf -- "$run_dir" ;;
            *) printf 'outpost-qemu: refusing to remove unexpected path %s\n' "$run_dir" >&2 ;;
        esac
    fi
}

handle_interrupt() {
    if [ "$test_passed" = true ]; then
        exit 0
    fi
    exit 1
}

run_test() {
    run_mode=$1
    check_host
    mkdir -p "$cache_dir"
    if nc -z 127.0.0.1 "$ssh_port" >/dev/null 2>&1; then
        fail "SSH port $ssh_port is already in use; use redeploy or choose OUTPOST_QEMU_SSH_PORT"
    fi
    run_dir=$(mktemp -d "${TMPDIR:-/tmp}/outpost-qemu.XXXXXX") ||
        fail 'could not create temporary VM directory'
    trap cleanup 0
    trap handle_interrupt HUP INT TERM
    ensure_ssh_key
    download_cloud_image
    prepare_base

    say 'creating a fresh ephemeral test overlay'
    qemu-img create -q -f qcow2 -F qcow2 -b "$prepared_image" \
        "$run_dir/test.qcow2"
    qemu-img resize -q "$run_dir/test.qcow2" "$guest_disk_size"
    make_cloud_init "outpost-test-$(date +%s)" \
        "$run_dir/test-seed" "$run_dir/test-seed.iso"
    qemu_mode=gui
    if [ "$run_mode" = verify ] || [ "$run_mode" = rpm-verify ] || [ "$run_mode" = session-verify ]; then
        qemu_mode=verify
    fi
    start_qemu "$qemu_mode" "$run_dir/test.qcow2" "$run_dir/test-seed.iso" \
        "$run_dir/serial.log"
    wait_for_ssh
    if [ "$run_mode" = rpm-verify ]; then
        say 'preparing an enabled GDM fixture before the Outpost RPM transaction'
        ssh_guest 'sudo dnf -y install gdm; sudo systemctl enable --force gdm.service; systemctl is-enabled --quiet gdm.service'
    fi
    copy_and_install_rpm "$run_mode"
    if [ "$run_mode" = rpm-verify ]; then
        say 'checking repeated RPM installation and boot-time display-manager selection'
        ssh_guest 'set -e; sudo dnf -y reinstall /home/outpost/outpost-test.rpm;
            sudo rpm -V --noconfig outpost;
            systemctl is-enabled --quiet outpost-login-manager.service;
            test "$(systemctl is-enabled gdm.service || true)" = disabled;
            test "$(readlink -f /etc/systemd/system/display-manager.service)" = /usr/lib/systemd/system/outpost-login-manager.service'
        previous_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id')
        ssh_guest 'sudo reboot' >/dev/null 2>&1 || true
        wait_for_guest_reboot "$previous_boot_id"
        wait_for_login_manager
        say 'packaged Outpost Login Manager started automatically after reboot'
    fi

    if [ "$run_mode" = verify ]; then
        prepare_verification_workspaces
    fi
    if [ "$run_mode" = session-verify ]; then
        ssh_guest 'mkdir -p /home/outpost/.config/outpost;
            printf "%s\n" version=1 workspace-count=1 zoom-percent=100 zoom-output=1280x800 \
                reduced-motion=enabled workspace.1.profile=host-access workspace.1.root=blocked \
                > /home/outpost/.config/outpost/preferences.conf;
            chmod 0600 /home/outpost/.config/outpost/preferences.conf;
            rm -f /home/outpost/.config/outpost/config.toml'
    fi
    say 'starting Outpost Login Manager'
    ssh_guest 'sudo systemctl start graphical.target'
    ssh_guest 'sudo systemctl restart outpost-login-manager.service'
    wait_for_login_manager
    if [ "$run_mode" = review ]; then
        say 'Outpost Horizon greeter is ready'
        say 'close the QEMU window or press Ctrl-C to discard the VM'
        qemu_exit_status=0
        wait "$qemu_pid" || qemu_exit_status=$?
        qemu_pid=
        test "$qemu_exit_status" -eq 0 || fail "QEMU exited with status $qemu_exit_status"
        test_passed=true
        return
    fi
    if [ "$run_mode" = session-verify ]; then
        require_command python3
        gui_artifacts="$cache_dir/session-$(date +%Y%m%d-%H%M%S)-$$"
        gui_owner="outpost-session-$(date +%s)-$$"
        ssh_guest "printf '%s\n' '$gui_owner' | sudo tee /run/outpost-gui-test-owner >/dev/null"
        ssh_guest 'sudo install -m 0644 /home/outpost/src/tools/qemu/gui-observe.py /run/outpost-gui-observe.py'
        # Synthetic account fixture only; authentication is entered through GUI input.
        ssh_guest "printf '%s:%s\n' outpost outpost | sudo chpasswd"
        if [ "${OUTPOST_QEMU_NATIVE_TESTS:-0}" = 1 ]; then
            mkdir -p "$gui_artifacts/native"
            ssh_guest 'set -e; sudo dnf -y install weston python3-gobject-base dbus-daemon gnupg2;
                cd /home/outpost/src;
                PATH=/usr/bin:/bin OUTPOST_TEST_DISPOSABLE=yes sh tools/test-native-suite.sh /home/outpost/native-results' || native_failed=true
            scp -q -r -i "$ssh_key" -P "$ssh_port" -o StrictHostKeyChecking=no \
                -o UserKnownHostsFile=/dev/null outpost@127.0.0.1:/home/outpost/native-results/. \
                "$gui_artifacts/native/" || fail 'could not collect native test results'
            [ "${native_failed:-false}" = false ] || fail 'native regression suite failed'
        fi
        python3 "$project_root/tools/qemu/gui-session.py" \
            --monitor "$run_dir/qmp.sock" --key "$ssh_key" --port "$ssh_port" \
            --owner "$gui_owner" --artifacts "$gui_artifacts"
        ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
        wait_for_qemu_exit
        test_passed=true
        say "OLM GUI session journey passed; artifacts: $gui_artifacts"
        return
    fi
    say 'authenticating the disposable test user through OLM'
    authenticate_test_user
    wait_for_authenticated_outpost
    wait_for_outpost
    if [ "$run_mode" = gui-verify ]; then
        require_command python3
        gui_artifacts="$cache_dir/gui-$(date +%Y%m%d-%H%M%S)-$$"
        gui_owner="outpost-gui-$(date +%s)-$$"
        # Only the freshly created overlay is marked. The runner refuses other VMs.
        ssh_guest "printf '%s\n' '$gui_owner' | sudo tee /run/outpost-gui-test-owner >/dev/null"
        say "running real Workspace GUI journeys; artifacts: $gui_artifacts"
        python3 "$project_root/tools/qemu/gui-workspaces.py" \
            --monitor "$run_dir/qmp.sock" --key "$ssh_key" --port "$ssh_port" \
            --owner "$gui_owner" --artifacts "$gui_artifacts"
        ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
        wait_for_qemu_exit
        test_passed=true
        say "Workspace GUI journeys passed; artifacts: $gui_artifacts"
        return
    fi
    verify_guest_audio "$qemu_mode"
    if [ "$run_mode" = rpm-verify ]; then
        say 'RPM-installed greeter and authenticated desktop passed startup checks'
        ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
        wait_for_qemu_exit
        test_passed=true
        return
    fi
    if [ "$run_mode" = verify ]; then
        verify_shell_controls
        verify_view_switching
        verify_live_metrics
        verify_performance_soaks
        verify_final_empty_state
        verify_restart_recovery
        say 'Gate 4 verification passed in Rocky Linux'
        ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
        wait_for_qemu_exit
        test_passed=true
        return
    fi
    test_passed=true
    say 'direct Outpost Overview is rendering changing Ptyxis and Firefox clients without GNOME/Mutter'
    say 'click an Overview card or use Control+Shift+O/J/K to navigate on macOS'
    say 'close the QEMU window or press Ctrl-C to discard the VM'
    wait "$qemu_pid"
    qemu_pid=
}

run_rpm() {
    check_host
    require_command scp
    cd "$project_root"
    if [ "$#" -eq 2 ]; then
        source_snapshot=$1
        rpm_release=$2
    else
        git diff --quiet && git diff --cached --quiet ||
            fail 'commit tracked changes before building RPM sources'
        source_snapshot=
        rpm_release="0.1.git$(git rev-parse --short=12 HEAD)"
    fi
    mkdir -p "$cache_dir" "$project_root/.cache/outpost-rpm"
    if nc -z 127.0.0.1 "$ssh_port" >/dev/null 2>&1; then
        fail "SSH port $ssh_port is already in use; choose OUTPOST_QEMU_SSH_PORT"
    fi
    run_dir=$(mktemp -d "${TMPDIR:-/tmp}/outpost-qemu.XXXXXX")
    trap cleanup 0
    trap handle_interrupt HUP INT TERM
    ensure_ssh_key
    download_cloud_image
    prepare_base
    qemu-img create -q -f qcow2 -F qcow2 -b "$prepared_image" "$run_dir/test.qcow2"
    qemu-img resize -q "$run_dir/test.qcow2" "$guest_disk_size"
    make_cloud_init "outpost-rpm-$(date +%s)" "$run_dir/test-seed" "$run_dir/test-seed.iso"
    start_qemu headless "$run_dir/test.qcow2" "$run_dir/test-seed.iso" "$run_dir/serial.log"
    wait_for_ssh
    if [ -n "$source_snapshot" ]; then
        cp "$source_snapshot" "$run_dir/source.tar"
    else
        git archive --format=tar --prefix=outpost-0.1.0/ HEAD > "$run_dir/source.tar"
    fi
    scp -i "$ssh_key" -P "$ssh_port" -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$run_dir/source.tar" \
        "$ssh_user@127.0.0.1:/home/outpost/source.tar"
    ssh_guest 'set -e; mkdir -p /home/outpost/rpm-source; tar -xf /home/outpost/source.tar -C /home/outpost/rpm-source;
        sudo dnf -y install rpm-build dnf-plugins-core;
        sudo dnf -y builddep /home/outpost/rpm-source/outpost-0.1.0/packaging/outpost.spec'
    # The native target is the sole packaging implementation; QEMU supplies Linux.
    ssh_guest "set -e; export PATH=/usr/bin:/bin; cd /home/outpost/rpm-source/outpost-0.1.0;
        OUTPOST_RPM_SOURCE_TAR=/home/outpost/source.tar OUTPOST_RPM_RELEASE=$rpm_release make rpm" \
        > "$project_root/.cache/outpost-rpm/qemu-build.log" 2>&1 || {
            tail -60 "$project_root/.cache/outpost-rpm/qemu-build.log"
            fail 'RPM build failed; see .cache/outpost-rpm/qemu-build.log'
        }
    scp -i "$ssh_key" -P "$ssh_port" -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
        "$ssh_user@127.0.0.1:/home/outpost/rpm-source/outpost-0.1.0/*.rpm" "$project_root/"
    ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
    wait_for_qemu_exit
    test_passed=true
    say 'source and binary RPMs are in the project root (not installed)'
}

run_clean_rpm_test() {
    check_host
    require_command scp
    mkdir -p "$cache_dir" "$project_root/.cache/outpost-rpm"
    snapshot="$project_root/.cache/outpost-rpm/clean-test-source.tar"
    snapshot_release=$(sh "$project_root/tools/rpm/test-source.sh" "$project_root" "$snapshot")
    say 'building fresh source and binary RPMs in the separate build VM'
    # Subshell cleanup discards the builder before the clean install VM starts.
    (run_rpm "$snapshot" "$snapshot_release")
    rpm_release=$snapshot_release
    binary_rpm="$project_root/outpost-0.1.0-$rpm_release.el10.$guest_arch.rpm"
    test -f "$binary_rpm"
    test -f "$project_root/outpost-0.1.0-$rpm_release.el10.src.rpm"
    run_dir=$(mktemp -d "${TMPDIR:-/tmp}/outpost-qemu.XXXXXX")
    trap cleanup 0
    trap handle_interrupt HUP INT TERM
    ensure_ssh_key
    say 'creating clean install VM directly from the original Rocky cloud image'
    qemu-img create -q -f qcow2 -F qcow2 -b "$cloud_image" "$run_dir/test.qcow2"
    qemu-img resize -q "$run_dir/test.qcow2" "$guest_disk_size"
    make_cloud_init "outpost-clean-rpm-$(date +%s)" "$run_dir/test-seed" "$run_dir/test-seed.iso"
    qemu_mode=gui
    if [ "${OUTPOST_QEMU_RPM_TEST_HEADLESS:-0}" = 1 ]; then qemu_mode=verify; fi
    start_qemu "$qemu_mode" "$run_dir/test.qcow2" "$run_dir/test-seed.iso" "$run_dir/serial.log"
    wait_for_ssh
    # Repository configuration and QEMU kernel drivers only; DNF must resolve
    # every desktop/runtime dependency from the RPM, not the development base.
    ssh_guest 'set -e;
        test ! -e /etc/outpost-qemu-base;
        test ! -d /home/outpost/src;
        for package in outpost cargo rust gcc; do
            if rpm -q "$package" >/dev/null 2>&1; then exit 1; fi;
        done;
        sudo dnf -y install epel-release;
        sudo crb enable;
        sudo dnf -y install "kernel-modules-$(uname -r)";
        printf "%s:%s\n" outpost outpost | sudo chpasswd'
    scp -i "$ssh_key" -P "$ssh_port" -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$binary_rpm" \
        "$ssh_user@127.0.0.1:/home/outpost/outpost-test.rpm"
    scp -i "$ssh_key" -P "$ssh_port" -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
        "$project_root/tools/qemu/install-test-rpm.sh" \
        "$ssh_user@127.0.0.1:/home/outpost/install-test-rpm.sh"
    ssh_guest "OUTPOST_RPM_RELEASE=$rpm_release sh /home/outpost/install-test-rpm.sh"
    previous_boot_id=$(ssh_guest 'cat /proc/sys/kernel/random/boot_id')
    ssh_guest 'sudo reboot' >/dev/null 2>&1 || true
    wait_for_guest_reboot "$previous_boot_id"
    wait_for_login_manager
    say 'RPM installed in clean Rocky; Outpost greeter started automatically after reboot'
    if [ "$qemu_mode" = verify ]; then
        authenticate_test_user
        wait_for_authenticated_outpost
        wait_for_outpost
        say 'clean RPM installation and authenticated desktop startup passed'
        ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
        wait_for_qemu_exit
    else
        say 'login: outpost / outpost; close the QEMU window to discard this clean VM'
        qemu_exit_status=0
        wait "$qemu_pid" || qemu_exit_status=$?
        qemu_pid=
        test "$qemu_exit_status" -eq 0 || fail "QEMU exited with status $qemu_exit_status"
    fi
    test_passed=true
}

run_security_test() {
    security_profile=$1
    ssh_key="$cache_dir/outpost-qemu-rsa"
    check_host
    mkdir -p "$cache_dir"
    if nc -z 127.0.0.1 "$ssh_port" >/dev/null 2>&1; then
        fail "SSH port $ssh_port is already in use; choose a fresh OUTPOST_QEMU_SSH_PORT"
    fi
    run_dir=$(mktemp -d "${TMPDIR:-/tmp}/outpost-qemu.XXXXXX") ||
        fail 'could not create temporary VM directory'
    security_evidence_dir=${OUTPOST_QEMU_SECURITY_EVIDENCE_DIR:-"$cache_dir/security-evidence/$(date -u +%Y%m%dT%H%M%SZ)-$security_profile"}
    trap cleanup 0
    trap handle_interrupt HUP INT TERM
    ensure_ssh_key
    download_cloud_image
    prepare_base

    say "creating a fresh $security_profile security overlay"
    qemu-img create -q -f qcow2 -F qcow2 -b "$prepared_image" \
        "$run_dir/test.qcow2"
    qemu-img resize -q "$run_dir/test.qcow2" "$guest_disk_size"
    make_cloud_init "outpost-security-$security_profile-$(date +%s)" \
        "$run_dir/test-seed" "$run_dir/test-seed.iso"
    start_qemu verify "$run_dir/test.qcow2" "$run_dir/test-seed.iso" \
        "$run_dir/serial.log"
    wait_for_ssh
    copy_and_install_rpm review
    configure_security_profile "$security_profile"
    ssh_guest 'sudo systemctl start graphical.target; sudo systemctl restart outpost-login-manager.service'
    wait_for_login_manager
    case "$security_profile" in
        stig|stig_gui)
            verify_stig_pam_controls
            verify_stig_system_controls
            ;;
    esac
    verify_security_lifecycle "$security_profile"
    if [ "$security_profile" = mls ]; then
        verify_mls_denial
    fi
    case "$security_profile" in
        stig|stig_gui) verify_stig_audit_lifecycle ;;
    esac
    collect_security_evidence
    ssh_guest 'sudo poweroff' >/dev/null 2>&1 || true
    wait_for_qemu_exit
    printf '%s\n' "$qemu_exit_status" >"$security_evidence_dir/qemu-exit-status"
    test_passed=true
    say "$security_profile security matrix passed"
}

case "${1:-test}" in
    check) check_host ;;
    rpm) run_rpm ;;
    rpm-test) run_clean_rpm_test ;;
    rpm-verify) run_test rpm-verify ;;
    redeploy) redeploy_running_vm ;;
    test) run_test review ;;
    verify) run_test verify ;;
    gui-verify) run_test gui-verify ;;
    session-verify) run_test session-verify ;;
    security-targeted) run_security_test targeted ;;
    security-mls) run_security_test mls ;;
    security-stig) run_security_test stig ;;
    security-stig-gui) run_security_test stig_gui ;;
    *) fail "usage: $0 [check|rpm|rpm-test|rpm-verify|redeploy|test|verify|gui-verify|session-verify|security-targeted|security-mls|security-stig|security-stig-gui]" ;;
esac
