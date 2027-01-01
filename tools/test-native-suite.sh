#!/bin/sh
# Component/model coverage; run only in a disposable Linux test environment.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
: "${OUTPOST_TEST_DISPOSABLE:?Set only inside an owned disposable test environment}"
[ "$OUTPOST_TEST_DISPOSABLE" = yes ] || exit 2
artifacts=${1:?usage: test-native-suite.sh ARTIFACT_DIRECTORY}
mkdir -p "$artifacts"
artifacts=$(CDPATH= cd -- "$artifacts" && pwd)
export CARGO_TARGET_DIR="$root/target/regression"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
export RUST_BACKTRACE=1
# Fail before compiling if this checkout is missing the real GTK test assets.
[ -r "$root/design/backgrounds/aurora-fold.png" ] || {
    echo 'Missing bundled wallpaper fixture: aurora-fold.png' >&2; exit 2;
}
# Rendering regressions exercise many frames. Optimize without disabling test
# assertions or debug assertions, rather than filtering those regressions out.
export CARGO_PROFILE_TEST_OPT_LEVEL=1
export CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=true
# Include library-only crates as well as every shipped application.
for manifest in crates/*/Cargo.toml applications/*/Cargo.toml; do
    name=$(basename "$(dirname "$manifest")")
    printf 'Testing %s\n' "$name"
    if ! cargo test --locked --manifest-path "$manifest" -- --test-threads=1 >"$artifacts/$name.log" 2>&1; then
        cat "$artifacts/$name.log"
        exit 1
    fi
done
# Explicit test builds must enforce socket ownership/restart behavior and the
# default builds above must reject headless startup.
for package in outpost-login-manager outpost-compositor; do
    if ! cargo test --locked --manifest-path "crates/$package/Cargo.toml" --features test-headless headless -- --test-threads=1 >"$artifacts/$package-headless.log" 2>&1; then
        cat "$artifacts/$package-headless.log"
        exit 1
    fi
done
cargo build --locked --manifest-path crates/outpost-flatpak/Cargo.toml
python3 tests/test-flatpak-lifecycle.py "$CARGO_TARGET_DIR/debug/outpost-flatpak" "$artifacts/flatpak" >"$artifacts/flatpak.log" 2>&1 || { cat "$artifacts/flatpak.log"; exit 1; }
# Resolve the actual Cargo test artifact rather than guessing its hashed name.
for package in outpost-shell outpost-greeter; do
    cargo test --locked --manifest-path "crates/$package/Cargo.toml" --no-run --message-format=json >"$artifacts/$package-build.jsonl"
    python3 - "$artifacts/$package-build.jsonl" >"$artifacts/$package-executable" <<'PY'
import json, sys
paths = {row['executable'] for line in open(sys.argv[1])
         for row in [json.loads(line)] if row.get('reason') == 'compiler-artifact'
         and row.get('profile', {}).get('test') and row.get('executable')}
assert len(paths) == 1, paths
print(paths.pop())
PY
done
dbus-run-session -- sh tools/test-settings-ui.sh "$(cat "$artifacts/outpost-shell-executable")" "$artifacts/settings" >"$artifacts/settings-ui.log" 2>&1 || { cat "$artifacts/settings-ui.log"; exit 1; }
dbus-run-session -- sh tools/test-login-splash.sh "$(cat "$artifacts/outpost-greeter-executable")" >"$artifacts/greeter-ui.log" 2>&1 || { cat "$artifacts/greeter-ui.log"; exit 1; }
for test in tests::lock_screen_uses_animated_logo_and_keeps_password_focus focus::tests::credential_focus_handles_login_unlock_and_form_return banner::tests::native_markdown_banner_is_bounded tests::banner_line_breaks_scroll_inside_a_bounded_overlay tests::login_feedback_keeps_the_button_and_form_geometry_stable tests::a_long_question_wraps_in_the_form tests::the_next_answer_starts_hidden tests::login_settings_use_native_menu_dropdowns_and_switches; do
    dbus-run-session -- sh tools/test-login-splash.sh "$(cat "$artifacts/outpost-greeter-executable")" "$test" >>"$artifacts/greeter-ui.log" 2>&1 || { cat "$artifacts/greeter-ui.log"; exit 1; }
done
sh tools/test-configuration.sh "$CARGO_TARGET_DIR/debug/outpost" "$(cat "$artifacts/outpost-shell-executable")" >"$artifacts/configuration.log" 2>&1 || { cat "$artifacts/configuration.log"; exit 1; }
printf '%s\n' 'Native model and isolated GTK component suite passed.'
