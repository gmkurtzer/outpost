//! Global idle policy and corner dwell. OS I/O stays on a bounded worker.
use outpost_platform::idle::{CornerAction, Settings};
use std::{
    collections::BTreeSet,
    fs, io,
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Corners {
    entered: Option<(usize, Instant)>,
    fired: bool,
}
impl Corners {
    pub fn tick(
        &mut self,
        point: (f64, f64),
        size: (i32, i32),
        now: Instant,
        settings: &Settings,
    ) -> Option<CornerAction> {
        let (x, y) = point;
        let horizontal = if x < 4.0 {
            Some(0)
        } else if x >= f64::from(size.0 - 4) {
            Some(1)
        } else {
            None
        };
        let vertical = if y < 4.0 {
            Some(0)
        } else if y >= f64::from(size.1 - 4) {
            Some(2)
        } else {
            None
        };
        let corner = horizontal.zip(vertical).map(|(a, b)| a + b);
        if self.entered.map(|(c, _)| c) != corner {
            self.entered = corner.map(|c| (c, now));
            self.fired = false;
        }
        let (corner, entered) = self.entered?;
        if self.fired
            || now.saturating_duration_since(entered)
                < Duration::from_secs(u64::from(settings.dwell_seconds))
        {
            return None;
        }
        self.fired = true;
        Some(settings.corners[corner])
    }
    pub fn active(&self, settings: &Settings) -> CornerAction {
        if self.fired {
            self.entered
                .map_or(CornerAction::None, |(c, _)| settings.corners[c])
        } else {
            CornerAction::None
        }
    }
}
pub struct SleepFade {
    started: Instant,
    pub black_submitted: bool,
}
impl SleepFade {
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            black_submitted: false,
        }
    }
    pub fn alpha(&self, now: Instant, reduced_motion: bool) -> f32 {
        if reduced_motion {
            return 1.0;
        }
        let t = (now.saturating_duration_since(self.started).as_secs_f32() / 0.6).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    pub fn ready(&self, flip_pending: bool) -> bool {
        self.black_submitted && !flip_pending
    }
}

pub struct Runtime {
    pub corners: Corners,
    pub last_input: Instant,
    pub held: BTreeSet<(u8, u32)>,
    pub on_battery: Option<bool>,
    pub next_power_poll: Instant,
    pub attempted: bool,
    suspend_requested: bool,
    pub display_asleep: bool,
    pub display_attempted: bool,
    pub locking_since: Option<Instant>,
    pub sleep_fade: Option<SleepFade>,
    worker: Worker,
}
impl Runtime {
    pub fn new() -> io::Result<Self> {
        let now = Instant::now();
        Ok(Self {
            corners: Corners::default(),
            last_input: now,
            held: BTreeSet::new(),
            on_battery: None,
            next_power_poll: now,
            attempted: false,
            suspend_requested: false,
            display_asleep: false,
            display_attempted: false,
            locking_since: None,
            sleep_fade: None,
            worker: Worker::new()?,
        })
    }
    pub fn activity(&mut self, now: Instant) {
        self.last_input = now;
        self.attempted = false;
        self.display_attempted = false;
        // A requested suspend goes on while the pointer still moves.
        if !self.suspend_requested {
            self.locking_since = None;
            self.sleep_fade = None;
        }
    }
    pub fn held(&mut self, kind: u8, code: u32, pressed: bool) {
        if pressed {
            self.held.insert((kind, code));
        } else {
            self.held.remove(&(kind, code));
        }
    }
    /// Suspend from the Power dialog: locks and fades like the idle suspend,
    /// without its timeout and its inhibitors.
    pub fn request_suspend(&mut self) {
        self.suspend_requested = true;
    }
    /// The computer slept or the attempt failed. Input after that must not
    /// start the request again.
    pub fn suspend_finished(&mut self) {
        self.attempted = true;
        self.suspend_requested = false;
    }
    pub fn due(&self, now: Instant, settings: &Settings) -> bool {
        if self.suspend_requested {
            return true;
        }
        let timeout = match self.on_battery {
            Some(true) => settings.sleep_battery_seconds,
            Some(false) => settings.sleep_ac_seconds,
            None => None,
        };
        !self.attempted
            && self.held.is_empty()
            && !self.corners.active(settings).inhibits_sleep()
            && timeout.is_some_and(|s| {
                now.saturating_duration_since(self.last_input) >= Duration::from_secs(u64::from(s))
            })
    }
    /// Login has no user session preferences or hot-corner inhibitors.
    pub fn greeter_display_due(&self, now: Instant) -> bool {
        !self.display_asleep
            && !self.display_attempted
            && self.held.is_empty()
            && now.saturating_duration_since(self.last_input) >= Duration::from_secs(300)
    }
    pub fn display_due(&self, now: Instant, settings: &Settings) -> bool {
        !self.display_asleep
            && !self.display_attempted
            && self.held.is_empty()
            && !self.corners.active(settings).inhibits_sleep()
            && settings.display_sleep_seconds.is_some_and(|seconds| {
                now.saturating_duration_since(self.last_input)
                    >= Duration::from_secs(u64::from(seconds))
            })
    }
    pub fn poll(&mut self, now: Instant) -> Option<String> {
        if now >= self.next_power_poll && self.worker.requests.try_send(Request::Power).is_ok() {
            self.next_power_poll = now + Duration::from_secs(5);
        }
        let mut failure = None;
        while let Ok(result) = self.worker.results.try_recv() {
            match result {
                Response::Power(power) => self.on_battery = power,
                Response::Suspend(Err(e)) => failure = Some(e),
                Response::Suspend(Ok(())) => {}
            }
        }
        failure
    }
    /// False only while the worker has another request to take first. Without a
    /// worker no later attempt can succeed, so the request ends as well.
    pub fn suspend(&mut self) -> bool {
        !matches!(
            self.worker.requests.try_send(Request::Suspend),
            Err(mpsc::TrySendError::Full(_))
        )
    }
}
enum Request {
    Power,
    Suspend,
}
enum Response {
    Power(Option<bool>),
    Suspend(Result<(), String>),
}
struct Worker {
    requests: SyncSender<Request>,
    results: Receiver<Response>,
}
impl Worker {
    fn new() -> io::Result<Self> {
        let (requests, rx) = mpsc::sync_channel(1);
        let (tx, results) = mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("idle-power".into())
            .spawn(move || {
                while let Ok(request) = rx.recv() {
                    let result = match request {
                        Request::Power => {
                            Response::Power(power_source(Path::new("/sys/class/power_supply")))
                        }
                        Request::Suspend => Response::Suspend(
                            super::hardware_keys::run(
                                "systemctl",
                                &[
                                    "--no-ask-password",
                                    "--check-inhibitors=yes",
                                    "--no-block",
                                    "suspend",
                                ],
                            )
                            .map(|_| ())
                            .map_err(|e| e.to_string()),
                        ),
                    };
                    if tx.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self { requests, results })
    }
}
fn power_source(path: &Path) -> Option<bool> {
    let entries = fs::read_dir(path).ok()?;
    let mut battery = false;
    let mut discharging = false;
    let mut unknown = false;
    for entry in entries {
        let path = entry.ok()?.path();
        if fs::read_to_string(path.join("scope"))
            .ok()
            .is_some_and(|s| s.trim() == "Device")
        {
            continue;
        }
        match fs::read_to_string(path.join("type")).ok()?.trim() {
            "Mains" | "USB" | "USB_C" => {
                if fs::read_to_string(path.join("online"))
                    .ok()
                    .is_some_and(|s| s.trim() == "1")
                {
                    return Some(false);
                }
            }
            "Battery" => {
                if fs::read_to_string(path.join("scope"))
                    .ok()
                    .is_some_and(|s| s.trim() == "Device")
                {
                    continue;
                }
                if fs::read_to_string(path.join("present"))
                    .ok()
                    .is_some_and(|s| s.trim() == "0")
                {
                    continue;
                }
                battery = true;
                match fs::read_to_string(path.join("status")).ok()?.trim() {
                    "Discharging" => discharging = true,
                    "Charging" | "Full" | "Not charging" => {}
                    _ => unknown = true,
                }
            }
            _ => {}
        }
    }
    if battery && unknown && !discharging {
        None
    } else {
        Some(discharging)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_fade_waits_for_black_presentation_and_cancels_on_input() {
        let now = Instant::now();
        let mut fade = SleepFade::new(now);
        assert_eq!(fade.alpha(now, false), 0.0);
        assert!((fade.alpha(now + Duration::from_millis(300), false) - 0.5).abs() < 0.001);
        assert_eq!(fade.alpha(now + Duration::from_millis(600), false), 1.0);
        assert!(!fade.ready(false));
        fade.black_submitted = true;
        assert!(!fade.ready(true));
        assert!(fade.ready(false));
        assert_eq!(SleepFade::new(now).alpha(now, true), 1.0);
        let mut runtime = Runtime::new().unwrap();
        runtime.sleep_fade = Some(fade);
        runtime.activity(now);
        assert!(runtime.sleep_fade.is_none());
    }
    #[test]
    fn zero_dwell_fires_on_entry_once_and_rearms_on_exit() {
        let now = Instant::now();
        let settings = Settings {
            dwell_seconds: 0,
            corners: [
                CornerAction::InhibitSleep,
                CornerAction::Lock,
                CornerAction::Saver,
                CornerAction::InhibitSaver,
            ],
            ..Settings::default()
        };
        let mut corners = Corners::default();
        for (point, action) in [
            ((0., 0.), CornerAction::InhibitSleep),
            ((99., 0.), CornerAction::Lock),
            ((0., 99.), CornerAction::Saver),
            ((99., 99.), CornerAction::InhibitSaver),
        ] {
            assert_eq!(
                corners.tick(point, (100, 100), now, &settings),
                Some(action)
            );
            assert_eq!(corners.active(&settings), action);
            assert_eq!(corners.tick(point, (100, 100), now, &settings), None);
            assert_eq!(corners.tick((50., 50.), (100, 100), now, &settings), None);
            assert_eq!(corners.active(&settings), CornerAction::None);
            assert_eq!(
                corners.tick(point, (100, 100), now, &settings),
                Some(action)
            );
            corners.tick((50., 50.), (100, 100), now, &settings);
        }
    }

    #[test]
    fn corner_dwell_is_atomic_and_inhibition_ends_on_exit() {
        let start = Instant::now();
        let mut c = Corners::default();
        let s = Settings {
            corners: [
                CornerAction::InhibitSleep,
                CornerAction::Lock,
                CornerAction::Saver,
                CornerAction::InhibitSaver,
            ],
            ..Settings::default()
        };
        assert_eq!(c.tick((0., 0.), (100, 100), start, &s), None);
        assert_eq!(
            c.tick((2., 1.), (100, 100), start + Duration::from_secs(1), &s),
            None
        );
        assert_eq!(
            c.tick((2., 1.), (100, 100), start + Duration::from_secs(2), &s),
            Some(CornerAction::InhibitSleep)
        );
        assert!(c.active(&s).inhibits_sleep());
        assert_eq!(
            c.tick((0., 0.), (100, 100), start + Duration::from_secs(4), &s),
            None
        );
        c.tick((50., 50.), (100, 100), start + Duration::from_secs(5), &s);
        assert_eq!(c.active(&s), CornerAction::None);
        for (point, action) in [
            ((99., 0.), CornerAction::Lock),
            ((0., 99.), CornerAction::Saver),
            ((99., 99.), CornerAction::InhibitSaver),
        ] {
            let t = start + Duration::from_secs(10);
            assert_eq!(c.tick(point, (100, 100), t, &s), None);
            assert_eq!(
                c.tick(point, (100, 100), t + Duration::from_secs(2), &s),
                Some(action)
            );
            assert_eq!(
                c.tick(point, (100, 100), t + Duration::from_secs(9), &s),
                None
            );
        }
    }
    #[test]
    fn sleep_requires_battery_complete_idle_and_no_inhibitor() {
        let mut r = Runtime::new().unwrap();
        let start = r.last_input;
        let s = Settings::default();
        r.on_battery = Some(false);
        assert!(!r.due(start + Duration::from_secs(1000), &s));
        r.on_battery = Some(true);
        assert!(!r.due(start + Duration::from_secs(599), &s));
        assert!(r.due(start + Duration::from_secs(600), &s));
        r.held(0, 30, true);
        assert!(!r.due(start + Duration::from_secs(700), &s));
        r.held(0, 30, false);
        r.activity(start + Duration::from_secs(700));
        assert!(!r.due(start + Duration::from_secs(701), &s));
        r.attempted = true;
        assert!(!r.due(start + Duration::from_secs(2000), &s));
        r.on_battery = None;
        r.attempted = false;
        assert!(!r.due(start + Duration::from_secs(2000), &s));
    }
    #[test]
    fn requested_suspend_needs_no_timeout_and_happens_once() {
        let mut r = Runtime::new().unwrap();
        let start = r.last_input;
        let s = Settings::default();
        r.attempted = true;
        assert!(!r.due(start, &s));
        r.request_suspend();
        r.held(0, 28, true);
        assert!(r.due(start, &s));
        r.locking_since = Some(start);
        r.sleep_fade = Some(SleepFade::new(start));
        for step in 1..=6 {
            r.activity(start + Duration::from_millis(100 * step));
        }
        assert!(r.due(start, &s), "a moving pointer keeps the request");
        assert_eq!(r.locking_since, Some(start));
        let fade = r.sleep_fade.as_mut().expect("motion keeps the fade");
        assert_eq!(fade.alpha(start + Duration::from_millis(600), false), 1.0);
        fade.black_submitted = true;
        assert!(fade.ready(false));
        r.suspend_finished();
        r.held(0, 28, false);
        r.activity(start);
        assert!(!r.due(start, &s), "input after waking up starts nothing");
        assert!(
            r.sleep_fade.is_none(),
            "input after waking up shows the screen"
        );
    }
    #[test]
    fn suspend_waits_for_a_busy_worker_and_gives_up_without_one() {
        let mut r = Runtime::new().unwrap();
        let (requests, queue) = mpsc::sync_channel(1);
        r.worker.requests = requests;
        assert!(r.suspend());
        assert!(!r.suspend(), "the queue is full, the next turn tries again");
        drop(queue);
        assert!(r.suspend());
    }
    #[test]
    fn login_display_blanks_after_five_minutes_and_rearms_on_input() {
        let mut r = Runtime::new().unwrap();
        let t = r.last_input;
        assert!(!r.greeter_display_due(t + Duration::from_secs(299)));
        assert!(r.greeter_display_due(t + Duration::from_secs(300)));
        r.held(0, 30, true);
        assert!(!r.greeter_display_due(t + Duration::from_secs(301)));
        r.held(0, 30, false);
        r.display_attempted = true;
        assert!(!r.greeter_display_due(t + Duration::from_secs(600)));
        r.activity(t + Duration::from_secs(600));
        assert!(!r.greeter_display_due(t + Duration::from_secs(899)));
        assert!(r.greeter_display_due(t + Duration::from_secs(900)));
        r.display_asleep = true;
        assert!(!r.greeter_display_due(t + Duration::from_secs(901)));
    }
    #[test]
    fn display_sleep_and_corner_inhibitors_follow_activity() {
        let mut r = Runtime::new().unwrap();
        let t = r.last_input;
        let mut s = Settings::default();
        for battery in [Some(false), Some(true), None] {
            r.on_battery = battery;
            assert!(!r.display_due(t + Duration::from_secs(1799), &s));
            assert!(r.display_due(t + Duration::from_secs(1800), &s));
        }
        s.display_sleep_seconds = None;
        assert!(!r.display_due(t + Duration::from_secs(10000), &s));
        s.display_sleep_seconds = Some(60);
        s.corners[0] = CornerAction::InhibitSleep;
        r.on_battery = Some(true);
        r.corners.tick((0., 0.), (100, 100), t, &s);
        r.corners
            .tick((0., 0.), (100, 100), t + Duration::from_secs(2), &s);
        assert!(!r.display_due(t + Duration::from_secs(700), &s));
        assert!(!r.due(t + Duration::from_secs(700), &s));
        r.corners
            .tick((50., 50.), (100, 100), t + Duration::from_secs(700), &s);
        r.activity(t + Duration::from_secs(700));
        assert!(!r.display_due(t + Duration::from_secs(759), &s));
        assert!(r.display_due(t + Duration::from_secs(760), &s));
        r.display_attempted = true;
        assert!(!r.display_due(t + Duration::from_secs(900), &s));
        r.activity(t + Duration::from_secs(900));
        assert!(r.display_due(t + Duration::from_secs(960), &s));
        r.display_asleep = true;
        assert!(!r.display_due(t + Duration::from_secs(1000), &s));
    }
    #[test]
    fn leaving_before_dwell_cancels_and_reentry_starts_a_new_dwell() {
        let t = Instant::now();
        let mut c = Corners::default();
        let s = Settings {
            corners: [CornerAction::Lock; 4],
            ..Settings::default()
        };
        c.tick((0., 0.), (100, 100), t, &s);
        c.tick((50., 50.), (100, 100), t + Duration::from_secs(1), &s);
        assert_eq!(
            c.tick((0., 0.), (100, 100), t + Duration::from_secs(3), &s),
            None
        );
        assert_eq!(
            c.tick((0., 0.), (100, 100), t + Duration::from_secs(4), &s),
            None
        );
        assert_eq!(
            c.tick((0., 0.), (100, 100), t + Duration::from_secs(5), &s),
            Some(CornerAction::Lock)
        );
    }
    #[test]
    fn power_source_handles_ac_battery_absence_and_unknown() {
        let path = std::env::temp_dir().join(format!("outpost-idle-power-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        assert_eq!(power_source(&path), Some(false));
        let bat = path.join("BAT0");
        fs::create_dir(&bat).unwrap();
        fs::write(bat.join("type"), "Battery").unwrap();
        fs::write(bat.join("status"), "Discharging").unwrap();
        assert_eq!(power_source(&path), Some(true));
        fs::write(bat.join("status"), "Unknown").unwrap();
        assert_eq!(power_source(&path), None);
        let ac = path.join("AC");
        fs::create_dir(&ac).unwrap();
        fs::write(ac.join("type"), "Mains").unwrap();
        fs::write(ac.join("online"), "1").unwrap();
        assert_eq!(power_source(&path), Some(false));
        fs::remove_dir_all(path).unwrap();
    }
}
