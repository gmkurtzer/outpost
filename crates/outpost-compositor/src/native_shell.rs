//! Authenticated native GTK Overview controls, composed through one Wayland surface host.
use super::*;

#[derive(Default)]
pub struct NativeShell {
    pub child: Option<std::process::Child>,
    pub pointer_buttons: std::collections::HashSet<u32>,
    retry_at: Option<Instant>,
    visible: bool,
    pub creation_token: Option<u64>,
    pub windows: Vec<(ToplevelSurface, CoreRect)>,
    pub popups: Vec<(PopupSurface, CoreRect)>,
}
impl NativeShell {
    pub fn owns(&self, surface: &WlSurface) -> bool {
        self.windows
            .iter()
            .any(|(window, _)| window.wl_surface() == surface)
            || self
                .popups
                .iter()
                .any(|(popup, _)| popup.wl_surface() == surface)
    }
    pub fn surfaces(&self) -> Vec<(WlSurface, CoreRect)> {
        self.popups
            .iter()
            .rev()
            .filter(|(p, _)| p.wl_surface().is_alive())
            .map(|(p, r)| (p.wl_surface().clone(), *r))
            .chain(
                self.windows
                    .iter()
                    .rev()
                    .filter(|(w, _)| w.wl_surface().is_alive())
                    .map(|(w, r)| (w.wl_surface().clone(), *r)),
            )
            .collect()
    }
}
impl State {
    pub fn reconfigure_native_shell(&mut self) {
        // Popup anchors are invalid after a logical-output change.
        for (popup, _) in self.native_shell.popups.drain(..) {
            popup.send_popup_done();
        }
        for (window, rect) in &mut self.native_shell.windows {
            *rect = self.output.on_primary(native_shell_geometry(
                self.output.primary_size(),
                native_role(window),
            ));
            with_states(window.wl_surface(), |states| {
                fractional_scale::with_fractional_scale(states, |fractional_scale| {
                    fractional_scale.set_preferred_scale(self.output.scale);
                });
            });
            window.with_pending_state(|state| {
                state.size = Some((rect.width, rect.height).into());
            });
            window.send_configure();
        }
    }
    // Drawing and interaction are separate: menus and confirmations must not
    // make the persistent footer disappear, but still own input exclusively.
    pub fn native_shell_drawn(&self) -> bool {
        overview_controls_drawn(
            self.view_mode,
            self.greeter_mode,
            self.session_lock.is_some(),
        )
    }
    pub fn native_shell_visible(&self) -> bool {
        self.native_shell_drawn()
            && self.workspace_close_confirmation.is_none()
            && self.overview_context_menu.is_none()
            && self.workspace_title_edit.is_none()
    }
    pub fn native_modal_visible(&self) -> bool {
        self.native_shell_visible()
            && self.native_shell.windows.iter().any(|(window, _)| {
                !matches!(native_role(window), NativeRole::Footer | NativeRole::Status)
            })
    }
    pub fn global_settings_visible(&self) -> bool {
        self.native_shell_visible()
            && self
                .native_shell
                .windows
                .iter()
                .any(|(window, _)| native_role(window) == NativeRole::Settings)
    }
    pub fn native_keyboard_focused(&self) -> bool {
        self.native_shell_visible()
            && self
                .seat
                .get_keyboard()
                .and_then(|keyboard| keyboard.current_focus())
                .is_some_and(|surface| self.native_shell.owns(&surface))
    }
    pub fn focus_native_shell(&mut self) {
        let focus = self
            .native_shell
            .windows
            .last()
            .map(|(window, _)| window.wl_surface().clone());
        if self.native_shell_visible()
            && let Some(keyboard) = self.seat.get_keyboard()
        {
            keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
        }
    }
    fn start_native_shell(&mut self, settings: bool) -> Result<(), String> {
        if self.native_shell.child.is_some() {
            return Ok(());
        }
        // An old request must not open its dialog from the new shell.
        let _ = fs::remove_file(outpost_tokens::runtime_path("outpost-workspace-create"));
        let _ = fs::remove_file(outpost_tokens::runtime_path("outpost-power-dialog"));
        self.native_shell.child = Some(
            workspace_shell_command(
                0,
                &self.wayland_display,
                &self.preferences,
                self.effective_screensaver_settings(),
                &self.machine_policy,
                self.legacy_lock_idle_seconds,
            )
            .and_then(|mut command| {
                command
                    .env("OUTPOST_OPEN_SETTINGS", if settings { "1" } else { "0" })
                    .env(
                        "OUTPOST_SETTINGS_WIDTH",
                        (self.output.primary_size().w - 64)
                            .clamp(1, outpost_tokens::PANEL_WIDTH)
                            .to_string(),
                    )
                    .env(
                        "OUTPOST_SETTINGS_HEIGHT",
                        (self.output.primary_size().h - 64)
                            .clamp(1, outpost_tokens::PANEL_HEIGHT)
                            .to_string(),
                    )
                    .env(
                        "OUTPOST_WORKSPACE_TINT",
                        workspace_tint(&self.preferences.overview_background).label(),
                    )
                    .spawn()
            })
            .map_err(|e| format!("Overview controls could not start: {e}"))?,
        );
        Ok(())
    }
    pub fn power_key_dialog(&mut self) -> Result<(), String> {
        self.present_native_overlay(false)?;
        fs::write(outpost_tokens::runtime_path("outpost-power-dialog"), b"")
            .map_err(|error| format!("Power and session dialog could not open: {error}"))
    }
    pub fn open_native_settings(&mut self) -> Result<(), String> {
        self.open_native_settings_page("")
    }
    pub fn open_native_settings_page(&mut self, page: &str) -> Result<(), String> {
        if !page.is_empty() && !outpost_tokens::GLOBAL_SETTINGS_PAGES.contains(&page) {
            return Err("That global settings page is unavailable.".into());
        }
        fs::write(
            outpost_tokens::runtime_path("outpost-system-settings-page"),
            page,
        )
        .map_err(|error| format!("Settings could not open: {error}"))?;
        self.present_native_overlay(true)
    }
    // Both runtime-file requests share this tail. Each caller writes its own
    // request file, in the order its stale-request handling requires.
    fn present_native_overlay(&mut self, settings: bool) -> Result<(), String> {
        self.set_view_mode(ViewMode::Overview, Instant::now());
        self.start_native_shell(settings)?;
        self.set_overview_hovered(None);
        self.output_dirty = true;
        self.full_output_damage = true;
        Ok(())
    }
    pub fn classify_native_shell(&mut self, surface: &ToplevelSurface) -> bool {
        if self.native_shell.owns(surface.wl_surface()) {
            return true;
        }
        let Some(child) = self.native_shell.child.as_ref() else {
            return false;
        };
        let Some(client) = surface.wl_surface().client() else {
            return false;
        };
        if !client
            .get_credentials(&self.display_handle)
            .is_ok_and(|credentials| credentials.pid as u32 == child.id())
        {
            return false;
        }
        let geometry = self.output.on_primary(native_shell_geometry(
            self.output.primary_size(),
            native_role(surface),
        ));
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Activated);
            state.size = Some((geometry.width, geometry.height).into());
        });
        surface.send_configure();
        self.native_shell.windows.push((surface.clone(), geometry));
        if self.native_shell_visible()
            && let Some(keyboard) = self.seat.get_keyboard()
        {
            keyboard.set_focus(
                self,
                Some(surface.wl_surface().clone()),
                SERIAL_COUNTER.next_serial(),
            );
        }
        self.output_dirty = true;
        self.full_output_damage = true;
        true
    }
    pub fn native_popup(&mut self, popup: &PopupSurface, positioner: PositionerState) -> bool {
        let Some(parent) = popup.get_parent_surface() else {
            return false;
        };
        let Some((_, parent_rect)) = self
            .native_shell
            .surfaces()
            .into_iter()
            .find(|(s, _)| *s == parent)
        else {
            return false;
        };
        let parent_origin = surface_tree_origin(parent_rect, xdg_window_geometry(&parent));
        let (geometry, configured_local) = constrain_popup_geometry(
            CorePoint::new(f64::from(parent_origin.0), f64::from(parent_origin.1)),
            positioner.get_geometry(),
            self.output.primary_rect(),
        );
        self.native_shell.popups.retain(|(p, _)| p != popup);
        self.native_shell.popups.push((popup.clone(), geometry));
        popup.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = configured_local;
        });
        let _ = popup.send_configure();
        self.output_dirty = true;
        self.full_output_damage = true;
        true
    }
    pub fn native_pointer_target(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.native_target_at(self.pointer_location)
    }

    pub fn native_target_at(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        // Notifications are drawn above the shell, so they also cover its input:
        // pointer focus, touch and drops.
        if !self.native_shell_visible() || self.notification_at(location).is_some() {
            return None;
        }
        self.native_shell
            .surfaces()
            .into_iter()
            .find_map(|(surface, geometry)| {
                // A modal owns input; its parent footer must not receive clicks
                // through the surrounding transparent desktop.
                if self.native_modal_visible()
                    && self.native_shell.windows.iter().any(|(w, _)| {
                        w.wl_surface() == &surface
                            && matches!(native_role(w), NativeRole::Footer | NativeRole::Status)
                    })
                {
                    return None;
                }
                if !geometry.contains(CorePoint::new(location.x, location.y)) {
                    return None;
                }
                let origin = surface_tree_origin(geometry, xdg_window_geometry(&surface));
                Some((surface, (f64::from(origin.0), f64::from(origin.1)).into()))
            })
    }
    pub fn advance_native_shell(&mut self) {
        let visible = self.native_shell_drawn();
        let exited = self
            .native_shell
            .child
            .as_mut()
            .is_some_and(|child| !matches!(child.try_wait(), Ok(None)));
        if exited {
            self.workspace_creation = None;
            let _ = fs::remove_file(outpost_tokens::runtime_path("outpost-workspace-create"));
            let owned_focus = self.native_keyboard_focused();
            self.native_shell = NativeShell {
                retry_at: Some(Instant::now() + Duration::from_secs(2)),
                ..Default::default()
            };
            if owned_focus && let Some(keyboard) = self.seat.get_keyboard() {
                keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
            }
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        if visible
            && self.native_shell.child.is_none()
            && self
                .native_shell
                .retry_at
                .is_none_or(|at| Instant::now() >= at)
            && let Err(error) = self.start_native_shell(false)
        {
            tracing::warn!(%error, "native Overview unavailable; retrying in two seconds");
            self.native_shell.retry_at = Some(Instant::now() + Duration::from_secs(2));
        }
        if !visible
            && (self.workspace_creation.is_some() || self.native_shell.creation_token.is_some())
        {
            self.workspace_creation = None;
            self.native_shell.creation_token = None;
            let _ = fs::remove_file(outpost_tokens::runtime_path("outpost-workspace-create"));
        }
        if self.native_shell.visible != visible {
            self.native_shell.visible = visible;
            let _ = fs::write(
                outpost_tokens::runtime_path("outpost-overview-visible"),
                if visible { "1" } else { "0" },
            );
            if visible {
                self.focus_native_shell();
            }
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        self.native_shell
            .popups
            .retain(|(p, _)| p.wl_surface().is_alive());
        self.native_shell
            .windows
            .retain(|(w, _)| w.wl_surface().is_alive());
    }
}

fn overview_controls_drawn(view: ViewMode, greeter: bool, locked: bool) -> bool {
    view == ViewMode::Overview && !greeter && !locked
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativeRole {
    Footer,
    Status,
    Power,
    Settings,
    Dialog,
}
fn native_role(window: &ToplevelSurface) -> NativeRole {
    with_states(window.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok().and_then(|data| data.title.clone()))
            .map(|title| match title.as_str() {
                "Outpost Overview" => NativeRole::Footer,
                "Outpost Overview Status" => NativeRole::Status,
                "Power and session" => NativeRole::Power,
                "Outpost Global Settings" => NativeRole::Settings,
                _ => NativeRole::Dialog,
            })
            .unwrap_or(NativeRole::Dialog)
    })
}
fn native_shell_geometry(size: Size<i32, Physical>, role: NativeRole) -> CoreRect {
    match role {
        NativeRole::Footer => {
            let width = (size.w - 32).clamp(1, 540);
            let height = size.h.clamp(1, 64);
            CoreRect::new(
                (size.w - width) / 2,
                (size.h - height - 20).max(0),
                width,
                height,
            )
        }
        NativeRole::Status => {
            let width = (size.w - 32).clamp(1, 196);
            let height = size.h.clamp(1, 44);
            CoreRect::new(
                (size.w - width - 16).max(0),
                12.min((size.h - height).max(0)),
                width,
                height,
            )
        }
        NativeRole::Power => {
            let width = (size.w - 32).clamp(1, 420);
            let height = (size.h - 32).clamp(1, 468);
            CoreRect::new((size.w - width) / 2, (size.h - height) / 2, width, height)
        }
        NativeRole::Settings => native_window_geometry(size, true),
        NativeRole::Dialog => native_window_geometry(size, false),
    }
}
fn native_window_geometry(size: Size<i32, Physical>, primary: bool) -> CoreRect {
    if primary {
        return core_rect(size);
    }
    let width = (size.w - 48).clamp(1, 800);
    let height = (size.h - 48).clamp(1, 560);
    CoreRect::new((size.w - width) / 2, (size.h - height) / 2, width, height)
}

#[cfg(test)]
mod tests {
    #[test]
    fn overview_controls_stay_drawn_until_leaving_overview_or_locking() {
        use super::*;
        assert!(overview_controls_drawn(ViewMode::Overview, false, false));
        assert!(!overview_controls_drawn(
            ViewMode::Workspace(0),
            false,
            false
        ));
        assert!(!overview_controls_drawn(ViewMode::Overview, true, false));
        assert!(!overview_controls_drawn(ViewMode::Overview, false, true));
    }

    use super::*;
    #[test]
    fn footer_and_modal_geometry_fit_small_and_scaled_outputs() {
        for (w, h) in [
            (320, 240),
            (640, 360),
            (1280, 800),
            (1920, 1080),
            (3840, 2160),
        ] {
            let size = (w, h).into();
            for role in [
                NativeRole::Footer,
                NativeRole::Power,
                NativeRole::Settings,
                NativeRole::Dialog,
            ] {
                let r = native_shell_geometry(size, role);
                assert!(r.x >= 0 && r.y >= 0 && r.right() <= w && r.bottom() <= h);
                assert_eq!(r.x, (w - r.width) / 2);
                if role == NativeRole::Power {
                    assert_eq!(r.y, (h - r.height) / 2);
                }
            }
            let status = native_shell_geometry(size, NativeRole::Status);
            assert!(status.x >= 0 && status.y >= 0 && status.right() <= w && status.bottom() <= h);
            assert_eq!(status.right(), w - 16);
            let footer = native_shell_geometry(size, NativeRole::Footer);
            assert!(footer.height <= 64 && footer.width <= 540);
            assert!(
                footer.y >= h - 84,
                "footer cannot cover the workspace cards"
            );
        }
    }
    #[test]
    fn native_power_commands_preserve_administrator_capability_checks() {
        for action in ["restart", "power-off"] {
            assert_eq!(
                shell_command_capability(&["v1", "overview-action", action]),
                Some(WorkspaceCapability::PowerActions)
            );
        }
        assert_eq!(
            shell_command_capability(&["v1", "overview-action", "lock"]),
            None
        );
    }
    #[test]
    fn native_settings_root_and_child_dialogs_fit_output() {
        for (w, h) in [
            (3840, 2160),
            (1920, 1080),
            (1280, 800),
            (1024, 768),
            (800, 600),
            (640, 360),
        ] {
            let size = (w, h).into();
            assert_eq!(
                native_window_geometry(size, true),
                CoreRect::new(0, 0, w, h)
            );
            let child = native_window_geometry(size, false);
            assert_eq!(child.x, (w - child.width) / 2);
            assert_eq!(child.y, (h - child.height) / 2);
            assert!(child.x >= 0 && child.y >= 0 && child.right() <= w && child.bottom() <= h);
        }
    }
}
