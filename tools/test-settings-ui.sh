#!/bin/sh
# Run a built Shell test executable on a private display with fake system services.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
exe=${1:?usage: test-settings-ui.sh /absolute/path/to/shell-test-executable [screenshot-directory]}
case "$exe" in /*) ;; *) exe="$PWD/$exe" ;; esac
# Use this checkout's assets, not an unrelated installed desktop package.
export OUTPOST_BUNDLED_BACKGROUND_DIR="$root/design/backgrounds"
[ -r "$OUTPOST_BUNDLED_BACKGROUND_DIR/aurora-fold.png" ] || {
 echo 'Missing bundled wallpaper fixture: aurora-fold.png' >&2; exit 2;
}
scratch=$(mktemp -d /tmp/outpost-settings-review.XXXXXX)
pid=
cleanup() { if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi; rm -rf "$scratch"; }
trap cleanup EXIT HUP INT TERM
export XDG_RUNTIME_DIR="$scratch/runtime" XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data"
export OUTPOST_SYSTEM_TEST_DIR="$scratch/services"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$OUTPOST_SYSTEM_TEST_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
for service in wpctl nmcli; do
 cp "$root/crates/outpost-shell/tests/fixtures/system-control" "$OUTPOST_SYSTEM_TEST_DIR/$service"
 chmod 700 "$OUTPOST_SYSTEM_TEST_DIR/$service"
done
export PATH="$OUTPOST_SYSTEM_TEST_DIR:$PATH"
weston --backend=headless --width=3200 --height=2000 --socket=review --idle-time=0 --log="$scratch/weston.log" &
pid=$!
for attempt in 1 2 3 4 5; do [ ! -S "$XDG_RUNTIME_DIR/review" ] || break; sleep 1; done
export WAYLAND_DISPLAY=review GDK_BACKEND=wayland GSK_RENDERER=cairo
export OUTPOST_ALLOWED_SCREENSAVERS=outpost-drift,outpost-tide,outpost-aurora,outpost-relay,ember-field,orbit-garden
export OUTPOST_SETTINGS_TEST=1 OUTPOST_SHORTCUT_TEST=1 XDG_CURRENT_DESKTOP=Outpost
checked_test() {
 filter=$1
 "$exe" "$filter" --ignored --list | grep -Fx "$filter: test" >/dev/null || {
  printf 'Missing required GTK test: %s\n' "$filter" >&2; return 1;
 }
 "$exe" "$filter" --ignored --nocapture
}
checked_test system_settings::tests::background_page_restores_selection_and_decodes_previews_off_thread --ignored --nocapture
checked_test system_settings::tests::saves_remain_responsive_and_restore_rejected_values --ignored --nocapture
checked_test shortcuts::tests::recorder_captures_saves_clears_and_restores --ignored --nocapture
checked_test system_settings::tests::audio_refreshes_without_reopening --ignored --nocapture
if [ "$#" -ge 2 ]; then export OUTPOST_UI_REVIEW_DIR="$2/interaction"; fi
checked_test wifi::tests::native_wifi_journey --ignored --nocapture
checked_test power_profiles::tests::choices_follow_the_service_and_keep_a_press_during_a_read
checked_test panel_tests::settings_restore_page_and_scroll_after_reconstruction --ignored --nocapture
checked_test panel_tests::files_restore_folder_sort_selection_and_scroll --ignored --nocapture
checked_test panel_tests::panel_resize_remembers_size_and_ignores_interior_drags --ignored --nocapture
checked_test panel_tests::rail_buttons_open_and_switch_popovers --ignored --nocapture
checked_test panel_tests::escape_in_a_search_field_closes_its_panel --ignored --nocapture
checked_test panel_tests::escape_closes_a_panel_without_keyboard_focus
checked_test panel_tests::enter_in_search_opens_the_first_result --ignored --nocapture
checked_test panel_tests::a_file_dialog_stays_until_it_is_answered
checked_test panel_tests::panel_search_fields_take_focus_and_select_the_previous_query --ignored --nocapture
checked_test panel_tests::hot_corner_controls_follow_screen_positions --ignored --nocapture
checked_test panel_tests::global_panel_refits_when_logical_output_changes --ignored --nocapture
checked_test panel_tests::applications_use_equal_full_width_tiles_and_reset_favorites --ignored --nocapture
checked_test panel_tests::setting_rows_share_one_height_and_reserve_no_empty_line
checked_test panel_tests::a_chosen_application_opens_all_types_of_its_row --ignored --nocapture
checked_test panel_tests::a_save_leaves_the_open_menu_of_another_row --ignored --nocapture
checked_test panel_tests::different_defaults_are_shown_until_one_application_is_chosen --ignored --nocapture
checked_test panel_tests::an_application_that_opens_one_type_of_a_row_stays_the_choice --ignored --nocapture
checked_test panel_tests::a_save_that_misses_the_first_type_reports_it_and_keeps_the_choice --ignored --nocapture
checked_test panel_tests::applications_with_the_same_name_show_their_ids --ignored --nocapture
checked_test panel_tests::the_last_of_many_applications_can_be_reached --ignored --nocapture
checked_test panel_tests::a_removed_default_application_is_no_longer_the_choice --ignored --nocapture
checked_test applications::tests::native_storefront_navigation_and_full_catalog_search --ignored --nocapture
checked_test rail_settings::tests::native_battery_icon_tracks_capacity_charging_and_removal
checked_test rail_settings::tests::native_volume_icon_tracks_published_sink_state
checked_test rail_settings::tests::native_running_window_hover_commands_preserve_click_activation
checked_test rail_settings::tests::native_running_window_focus_updates_without_replacing_buttons
checked_test rail_settings::tests::native_rail_labels_fit_and_focus_preserves_positions
checked_test window_menu::tests::native_menu_dispatches_exact_window_and_confirms_kill
checked_test monitors::display_editor_round_trip
checked_test monitors::native_display_page_review
for variant in compact standard hidpi; do
 case "$variant" in compact) width=800; height=600; scale=1;; standard) width=1000; height=700; scale=1;; hidpi) width=1000; height=700; scale=2;; esac
 export XDG_CONFIG_HOME="$scratch/config-$variant"
 mkdir -p "$XDG_CONFIG_HOME"
 export OUTPOST_SETTINGS_WIDTH="$width" OUTPOST_SETTINGS_HEIGHT="$height" GDK_SCALE="$scale"
 if [ "$#" -ge 2 ]; then export OUTPOST_UI_REVIEW_DIR="$2/$variant"; fi
 checked_test system_settings::tests::native_settings_widget_review --ignored --nocapture
done

# Non-preset administrator ceilings must show their effective value, not a default.
export OUTPOST_SCREENSAVER_IDLE_LOCKED=yes OUTPOST_SCREENSAVER_IDLE_SECONDS=45
export OUTPOST_SCREENSAVER_LOCK_DELAY_LOCKED=yes OUTPOST_SCREENSAVER_LOCK_DELAY_SECONDS=12
export GDK_SCALE=1
if [ "$#" -ge 2 ]; then export OUTPOST_UI_REVIEW_DIR="$2/managed"; fi
checked_test system_settings::tests::native_settings_widget_review --ignored --nocapture
