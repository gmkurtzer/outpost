use super::*;
use outpost_platform::idle::CornerAction;

impl State {
    pub(super) fn saver_inhibition_managed(&self) -> bool {
        self.machine_policy.require_screen_lock()
            || self
                .machine_policy
                .maximum_screensaver_idle_seconds()
                .is_some()
            || self
                .machine_policy
                .maximum_screensaver_lock_delay_seconds()
                .is_some()
            || self.legacy_lock_idle_seconds.is_some()
    }
    pub(super) fn saver_inhibited(&self) -> bool {
        self.machine_policy
            .capability_allowed(WorkspaceCapability::Keybindings)
            && !self.saver_inhibition_managed()
            && self
                .idle_runtime
                .corners
                .active(&self.preferences.idle)
                .inhibits_saver()
    }
    pub(super) fn display_sleep_property(
        &self,
    ) -> io::Result<Vec<(connector::Handle, control::property::Handle)>> {
        self.output
            .heads
            .iter()
            .map(|head| {
                let properties = self
                    .output
                    .device
                    .as_ref()
                    .ok_or_else(|| io::Error::other("physical output unavailable"))?
                    .get_properties(head.connector)?;
                for handle in properties.as_props_and_values().0 {
                    if self
                        .output
                        .device
                        .as_ref()
                        .ok_or_else(|| io::Error::other("physical output unavailable"))?
                        .get_property(*handle)?
                        .name()
                        .to_bytes()
                        == b"DPMS"
                    {
                        return Ok((head.connector, *handle));
                    }
                }
                Err(io::Error::other(
                    "Display sleep is unavailable on this output",
                ))
            })
            .collect()
    }
    pub(super) fn set_display_sleep(&mut self, asleep: bool) -> io::Result<()> {
        if self.output.device.is_none() {
            self.idle_runtime.display_asleep = asleep;
            self.output_dirty = true;
            self.full_output_damage = true;
            return Ok(());
        }
        let properties = self.display_sleep_property()?;
        let device = self
            .output
            .device
            .as_ref()
            .ok_or_else(|| io::Error::other("physical output unavailable"))?;
        for (i, &(connector, property)) in properties.iter().enumerate() {
            if let Err(e) = device.set_property(connector, property, if asleep { 3 } else { 0 }) {
                for &(c, p) in &properties[..i] {
                    let _ = device.set_property(
                        c,
                        p,
                        if self.idle_runtime.display_asleep {
                            3
                        } else {
                            0
                        },
                    );
                }
                return Err(e);
            }
        }
        self.idle_runtime.display_asleep = asleep;
        if asleep {
            if let Some(cursor) = self.output.cursor.as_mut() {
                let _ = cursor.hide();
            }
        } else {
            if let Some(cursor) = self.output.cursor.as_mut() {
                cursor.invalidate();
            }
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        Ok(())
    }
    fn idle_error(&mut self, error: String) {
        tracing::warn!(%error,"idle action failed");
        let id = self.next_notification_id;
        let _ = self.upsert_application_notification(id, "Power and hot corners".into(), error);
    }
    pub(super) fn advance_idle(&mut self, now: Instant) {
        if !self.output.active() {
            return;
        }
        // The unattended login screen blanks independently of user settings.
        // Input uses the same display wake path as an authenticated session.
        if self.greeter_mode {
            if !self.output.flip_pending && self.idle_runtime.greeter_display_due(now) {
                self.idle_runtime.display_attempted = true;
                if let Err(error) = self.set_display_sleep(true) {
                    tracing::warn!(%error, "login display sleep failed");
                }
            }
            return;
        }
        if let Some(error) = self.idle_runtime.poll(now) {
            self.idle_runtime.sleep_fade = None;
            self.output_dirty = true;
            self.full_output_damage = true;
            self.idle_error(error);
        }
        let action = if self
            .machine_policy
            .capability_allowed(WorkspaceCapability::Keybindings)
        {
            self.idle_runtime.corners.tick(
                (self.pointer_location.x, self.pointer_location.y),
                (self.output.size.w, self.output.size.h),
                now,
                &self.preferences.idle,
            )
        } else {
            self.idle_runtime.corners = idle::Corners::default();
            None
        };
        if self
            .machine_policy
            .capability_allowed(WorkspaceCapability::Keybindings)
            && self.session_lock.is_none()
            && self.screensaver_preview.is_none()
            && !self.idle_runtime.display_asleep
        {
            match action {
                Some(CornerAction::Lock) => {
                    if let Err(error) = self.lock_session() {
                        self.idle_error(error);
                    }
                }
                Some(CornerAction::Saver) => {
                    if self.screensaver.phase() == screensaver::Phase::Awake {
                        self.active_screensaver = self.choose_screensaver();
                        self.screensaver.activate(now);
                        self.output_dirty = true;
                        self.full_output_damage = true;
                    }
                }
                Some(CornerAction::Overview) => self.set_view_mode(ViewMode::Overview, now),
                Some(CornerAction::Settings) => {
                    if let Err(error) = self.open_native_settings() {
                        self.idle_error(error);
                    }
                }
                _ => {}
            }
        }
        if self.saver_inhibited() {
            self.screensaver.reset_idle(now);
        }
        // Settings previews must not trigger power transitions while being reviewed.
        if self.screensaver_preview.is_some() {
            return;
        }
        let power_allowed = self
            .machine_policy
            .capability_allowed(WorkspaceCapability::PowerActions);
        if power_allowed && self.idle_runtime.due(now, &self.preferences.idle) {
            if self.idle_runtime.locking_since.is_none() {
                if let Err(error) = self.lock_session() {
                    self.idle_runtime.suspend_finished();
                    self.idle_error(error);
                    return;
                }
                self.idle_runtime.locking_since = Some(now);
            }
            if self.lock_surface_ready() {
                if self.idle_runtime.sleep_fade.is_none() {
                    self.idle_runtime.sleep_fade = Some(idle::SleepFade::new(now));
                    self.output_dirty = true;
                    self.full_output_damage = true;
                }
                if self
                    .idle_runtime
                    .sleep_fade
                    .as_ref()
                    .is_some_and(|fade| fade.ready(self.output.flip_pending))
                    && self.idle_runtime.suspend()
                {
                    self.idle_runtime.suspend_finished();
                    self.idle_runtime.locking_since = None;
                }
            } else if self
                .idle_runtime
                .locking_since
                .is_some_and(|at| now.saturating_duration_since(at) > Duration::from_secs(5))
            {
                self.idle_runtime.suspend_finished();
                self.idle_error("Sleep canceled because the lock screen is not ready.".into());
            }
        }
        if power_allowed
            && self.idle_runtime.sleep_fade.is_none()
            && !self.output.flip_pending
            && self.idle_runtime.display_due(now, &self.preferences.idle)
        {
            self.idle_runtime.display_attempted = true;
            if let Err(error) = self.set_display_sleep(true) {
                self.idle_error(error.to_string());
            }
        }
    }
}
