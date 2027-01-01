//! Screensaver pixels cross a process boundary; lock state and input never do.
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 3840 * 2160 * 4;
// Preserve the original seven 4K frames' byte budget, but allow small
// frames for every distinct output on a DRM device (32-bit CRTC mask).
const MAX_CACHE_BYTES: usize = 7 * MAX_BYTES;
const MAX_VIEWS: usize = 32;
const COLD_TIMEOUT: Duration = Duration::from_secs(20);
const FRAME_TIMEOUT: Duration = Duration::from_secs(2);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub width: u32,
    pub height: u32,
    pub kind: u32,
    pub millis: u64,
    pub reduced: bool,
}
pub fn fits_frame(width: u32, height: u32) -> bool {
    Request {
        width,
        height,
        kind: 0,
        millis: 0,
        reduced: false,
    }
    .size()
    .is_ok()
}

impl Request {
    fn size(self) -> io::Result<usize> {
        let bytes = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4));
        match bytes {
            Some(n)
                if n > 0
                    && n <= MAX_BYTES
                    && self.width <= 8192
                    && self.height <= 8192
                    && self.kind < 6 =>
            {
                Ok(n)
            }
            _ => Err(io::Error::other("invalid screensaver frame dimensions")),
        }
    }
    fn key(self) -> (u32, u32, u32, bool) {
        (self.width, self.height, self.kind, self.reduced)
    }
    fn encode(self) -> [u8; 24] {
        let mut b = [0; 24];
        b[..4].copy_from_slice(&self.width.to_le_bytes());
        b[4..8].copy_from_slice(&self.height.to_le_bytes());
        b[8..12].copy_from_slice(&self.kind.to_le_bytes());
        b[12..20].copy_from_slice(&self.millis.to_le_bytes());
        b[20] = self.reduced as u8;
        b
    }
    fn decode(b: [u8; 24]) -> io::Result<Self> {
        let r = Self {
            width: u32::from_le_bytes(b[..4].try_into().unwrap()),
            height: u32::from_le_bytes(b[4..8].try_into().unwrap()),
            kind: u32::from_le_bytes(b[8..12].try_into().unwrap()),
            millis: u64::from_le_bytes(b[12..20].try_into().unwrap()),
            reduced: b[20] != 0,
        };
        r.size()?;
        if b[20] > 1 || b[21..] != [0; 3] {
            return Err(io::Error::other("invalid renderer request"));
        }
        Ok(r)
    }
}
struct Shared {
    ptr: *mut u8,
    _file: File,
}
impl Shared {
    fn map(file: File) -> io::Result<Self> {
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                MAX_BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            ptr: ptr.cast(),
            _file: file,
        })
    }
    fn create() -> io::Result<Self> {
        let fd = unsafe {
            libc::memfd_create(
                c"outpost-screensaver".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(MAX_BYTES as u64)?;
        // A failed child must not be able to truncate the parent's mapping.
        if unsafe {
            libc::fcntl(
                fd,
                libc::F_ADD_SEALS,
                libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Self::map(file)
    }
}
impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr.cast(), MAX_BYTES);
        }
    }
}
struct Worker {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    shared: Shared,
    pending: Option<(Request, Instant)>,
    ack: Vec<u8>,
    warmed: [bool; 6],
}
// Keep the device choice across worker resets. Only a number crosses the
// process boundary, never the seat descriptor. Standalone thumbnail generation
// has no display and can still use any available hardware.
thread_local! {
    static DISPLAY_GPU: Cell<DisplayGpu> = const { Cell::new(DisplayGpu::Unbound) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DisplayGpu {
    Unbound,
    Direct(Option<u64>),
}

pub fn set_display_gpu(node: Option<u64>) {
    let gpu = DisplayGpu::Direct(node);
    if DISPLAY_GPU.replace(gpu) != gpu {
        reset();
    }
}

fn configure_renderer(command: &mut Command, gpu: DisplayGpu) {
    command.arg("--screensaver-renderer");
    if let DisplayGpu::Direct(node) = gpu {
        command.arg(node.map_or_else(|| "cpu".to_owned(), |id| id.to_string()));
    }
}

impl Worker {
    fn spawn() -> io::Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        configure_renderer(&mut command, DISPLAY_GPU.get());
        Self::spawn_command(command)
    }
    fn spawn_command(mut command: Command) -> io::Result<Self> {
        let shared = Shared::create()?;
        let fd = shared._file.as_raw_fd();
        command
            .env_clear()
            .env("LANG", "C.UTF-8")
            .env("HOME", "/nonexistent")
            // Bound glibc arena reservations when the renderer uses row workers.
            .env("MALLOC_ARENA_MAX", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        unsafe {
            command.pre_exec(move || {
                if libc::dup2(fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                // Do not inherit compositor device, input, Wayland or authentication FDs.
                if libc::close_range(4, u32::MAX, libc::CLOSE_RANGE_CLOEXEC as i32) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 || libc::getppid() == 1 {
                    return Err(io::Error::other("renderer parent unavailable"));
                }
                let limit = libc::rlimit {
                    rlim_cur: 2 * 1024 * 1024 * 1024,
                    rlim_max: 2 * 1024 * 1024 * 1024,
                };
                if libc::setrlimit(libc::RLIMIT_AS, &limit) != 0 {
                    return Err(io::Error::last_os_error());
                }
                let core = libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                };
                libc::setrlimit(libc::RLIMIT_CORE, &core);
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        for fd in [input.as_raw_fd(), output.as_raw_fd()] {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self {
            child,
            input,
            output,
            shared,
            pending: None,
            ack: Vec::with_capacity(8),
            warmed: [false; 6],
        })
    }
    fn submit(&mut self, request: Request) -> io::Result<()> {
        request.size()?;
        self.input.write_all(&request.encode())?;
        self.pending = Some((request, Instant::now()));
        Ok(())
    }
    fn poll(&mut self) -> io::Result<Option<(Request, Rc<Vec<u8>>)>> {
        if let Some(status) = self.child.try_wait()? {
            return Err(io::Error::other(format!("renderer exited: {status}")));
        }
        let Some((request, started)) = self.pending else {
            return Ok(None);
        };
        if started.elapsed()
            > if self.warmed[request.kind as usize] {
                FRAME_TIMEOUT
            } else {
                COLD_TIMEOUT
            }
        {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "screensaver renderer timed out",
            ));
        }
        let mut bytes = [0; 8];
        match self.output.read(&mut bytes[..8 - self.ack.len()]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "renderer closed reply",
                ));
            }
            Ok(n) => self.ack.extend_from_slice(&bytes[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(e) => return Err(e),
        }
        if self.ack.len() != 8 {
            return Ok(None);
        }
        let size = request.size()?;
        if u64::from_le_bytes(self.ack[..].try_into().unwrap()) != size as u64 {
            return Err(io::Error::other("invalid renderer reply length"));
        }
        // Worker waits for the next request after acknowledging this complete frame.
        let mut pixels = unsafe { std::slice::from_raw_parts(self.shared.ptr, size) }.to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        self.ack.clear();
        self.pending = None;
        self.warmed[request.kind as usize] = true;
        Ok(Some((request, Rc::new(pixels))))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn request_due(latest: Option<Request>, next: Request) -> bool {
    latest.is_none_or(|old| {
        old.key() != next.key()
            || (old != next && (next.millis < old.millis || next.millis - old.millis >= 16))
    })
}

#[derive(Default)]
struct Client {
    worker: Option<Worker>,
    failed: bool,
    cache: VecDeque<(Request, Rc<Vec<u8>>)>,
    queue: VecDeque<Request>,
}
impl Client {
    fn remember(&mut self, frame: (Request, Rc<Vec<u8>>)) {
        self.cache.retain(|(r, _)| r.key() != frame.0.key());
        let mut bytes = self
            .cache
            .iter()
            .map(|(_, pixels)| pixels.len())
            .sum::<usize>()
            + frame.1.len();
        while self.cache.len() >= MAX_VIEWS || bytes > MAX_CACHE_BYTES {
            let Some((_, old)) = self.cache.pop_front() else {
                break;
            };
            bytes -= old.len();
        }
        self.cache.push_back(frame);
    }

    fn poll(&mut self) -> bool {
        let result = self.worker.as_mut().map(|w| w.poll());
        match result {
            Some(Ok(Some(frame))) => {
                self.remember(frame);
                true
            }
            Some(Err(error)) => {
                tracing::error!(%error,"screensaver renderer failed; retaining safe cover");
                self.worker = None;
                self.failed = true;
                self.queue.clear();
                true
            }
            _ => false,
        }
    }
    fn request(&mut self, mut r: Request) -> Option<Rc<Vec<u8>>> {
        // Reduced-motion frames are still images; polling must not animate them.
        if r.reduced {
            r.millis = 0;
        }
        if r.size().is_err() {
            return None;
        }
        let cached = self
            .cache
            .iter()
            .find(|(old, _)| old.key() == r.key())
            .cloned();
        // Keep at most one pending/latest request per scene and cap production
        // near 60 Hz even when presentation polls the child every two milliseconds.
        let latest = self
            .worker
            .as_ref()
            .and_then(|w| w.pending.map(|p| p.0))
            .filter(|old| old.key() == r.key())
            .or_else(|| cached.as_ref().map(|(old, _)| *old));
        if !self.failed && request_due(latest, r) {
            // Updating a waiting output must not move it behind faster outputs.
            if let Some(waiting) = self.queue.iter_mut().find(|old| old.key() == r.key()) {
                *waiting = r;
            } else if self.queue.len() < MAX_VIEWS {
                self.queue.push_back(r);
            }
        }
        self.dispatch();
        cached.map(|(_, pixels)| pixels)
    }
    fn dispatch(&mut self) {
        if self.failed
            || self.queue.is_empty()
            || self.worker.as_ref().is_some_and(|w| w.pending.is_some())
        {
            return;
        }
        if self.worker.is_none() {
            match Worker::spawn() {
                Ok(w) => self.worker = Some(w),
                Err(e) => {
                    tracing::error!(%e,"cannot start screensaver renderer");
                    self.failed = true;
                    self.queue.clear();
                    return;
                }
            }
        }
        if let Some(r) = self.queue.pop_front()
            && let Err(e) = self.worker.as_mut().unwrap().submit(r)
        {
            tracing::error!(%e,"screensaver request failed");
            self.worker = None;
            self.failed = true;
            self.queue.clear();
        }
    }
}
thread_local! { static CLIENT:RefCell<Client> = RefCell::new(Client::default()); }
pub fn poll() -> bool {
    CLIENT.with(|c| {
        let mut c = c.borrow_mut();
        let changed = c.poll();
        c.dispatch();
        changed
    })
}
pub fn pending() -> bool {
    CLIENT.with(|c| {
        let c = c.borrow();
        !c.queue.is_empty() || c.worker.as_ref().is_some_and(|w| w.pending.is_some())
    })
}
pub fn reset() {
    CLIENT.with(|c| *c.borrow_mut() = Client::default());
}
pub fn frame(r: Request) -> Option<Rc<Vec<u8>>> {
    CLIENT.with(|c| c.borrow_mut().request(r))
}

pub fn run(mut render: impl FnMut(Request) -> io::Result<Vec<u8>>) -> io::Result<()> {
    // No compositor DRM master, Wayland, input, session or lock descriptors
    // are inherited. The renderer may open its own unprivileged render node.
    let _ = std::fs::write("/proc/self/oom_score_adj", "500");
    let file = unsafe { File::from_raw_fd(3) };
    if file.metadata()?.len() != MAX_BYTES as u64 {
        return Err(io::Error::other("invalid shared frame size"));
    }
    let shared = Shared::map(file)?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut bytes = [0; 24];
        if input.read(&mut bytes[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut bytes[1..])?;
        let request = Request::decode(bytes)?;
        let pixels = render(request)?;
        if pixels.len() != request.size()? {
            return Err(io::Error::other("renderer returned incorrect size"));
        }
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), shared.ptr, pixels.len());
        }
        output.write_all(&(pixels.len() as u64).to_le_bytes())?;
        output.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Request {
        Request {
            width: 32,
            height: 20,
            kind: 0,
            millis: 100,
            reduced: false,
        }
    }
    #[test]
    fn display_device_survives_reset_and_missing_node_requests_cpu() {
        fn args() -> Vec<String> {
            let mut cmd = Command::new("renderer");
            configure_renderer(&mut cmd, DISPLAY_GPU.get());
            cmd.get_args()
                .map(|a| a.to_str().unwrap().to_owned())
                .collect()
        }
        assert_eq!(args(), ["--screensaver-renderer"]);
        set_display_gpu(Some(1234));
        reset();
        assert_eq!(args(), ["--screensaver-renderer", "1234"]);
        CLIENT.with(|client| client.borrow_mut().failed = true);
        set_display_gpu(Some(5678));
        CLIENT.with(|client| assert!(!client.borrow().failed));
        assert_eq!(args(), ["--screensaver-renderer", "5678"]);
        set_display_gpu(None);
        assert_eq!(args(), ["--screensaver-renderer", "cpu"]);
        DISPLAY_GPU.set(DisplayGpu::Unbound);
    }

    #[test]
    fn animation_requests_coalesce_without_replaying_pending_frames() {
        let old = request();
        assert!(request_due(None, old));
        assert!(!request_due(Some(old), old));
        for delta in 1..16 {
            assert!(!request_due(
                Some(old),
                Request {
                    millis: old.millis + delta,
                    ..old
                }
            ));
        }
        assert!(request_due(
            Some(old),
            Request {
                millis: old.millis + 16,
                ..old
            }
        ));
        assert!(request_due(Some(old), Request { millis: 0, ..old }));
        assert!(request_due(Some(old), Request { width: 64, ..old }));
    }

    #[test]
    fn distinct_output_sizes_keep_their_stills_and_queue_positions() {
        let mut client = Client::default();
        for width in 1..=MAX_VIEWS as u32 {
            let r = Request {
                width,
                reduced: true,
                millis: 0,
                ..request()
            };
            client.remember((r, Rc::new(vec![255; r.size().unwrap()])));
        }
        for width in 1..=MAX_VIEWS as u32 {
            assert!(
                client
                    .request(Request {
                        width,
                        reduced: true,
                        ..request()
                    })
                    .is_some()
            );
        }
        assert!(client.worker.is_none());
        let mut worker = shell("exec sleep 10");
        worker.submit(request()).unwrap();
        client.worker = Some(worker);
        for width in [10, 20, 30, 10, 20] {
            let _ = client.request(Request { width, ..request() });
        }
        assert_eq!(
            client.queue.iter().map(|r| r.width).collect::<Vec<_>>(),
            [10, 20, 30]
        );
    }

    #[test]
    fn reduced_motion_reuses_still_without_starting_worker() {
        let r = Request {
            millis: 0,
            reduced: true,
            ..request()
        };
        let pixels = Rc::new(vec![255; r.size().unwrap()]);
        let mut client = Client::default();
        client.cache.push_back((r, pixels.clone()));
        for millis in [10, 1000, 90000] {
            assert!(Rc::ptr_eq(
                &client.request(Request { millis, ..r }).unwrap(),
                &pixels
            ));
        }
        assert!(client.worker.is_none());
        assert!(client.queue.is_empty());
    }

    fn shell(script: &str) -> Worker {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", script]);
        Worker::spawn_command(c).unwrap()
    }
    fn until_failure(worker: &mut Worker) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if worker.poll().is_err() {
                break;
            }
            assert!(Instant::now() < deadline, "child failure not detected");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requires OUTPOST_RENDERER_TEST_BINARY pointing to the built release compositor"]
    fn production_renderer_serves_all_scenes_and_survives_child_loss() {
        let binary = std::env::var("OUTPOST_RENDERER_TEST_BINARY").unwrap();
        let mut command = Command::new(binary);
        command.arg("--screensaver-renderer");
        let mut worker = Worker::spawn_command(command).unwrap();
        assert!(worker.shared._file.set_len(1).is_err());
        for kind in 0..6 {
            for millis in [200_000, 200_100] {
                let r = Request {
                    width: 1280,
                    height: 800,
                    kind,
                    millis,
                    reduced: false,
                };
                let start = Instant::now();
                worker.submit(r).unwrap();
                let pixels = loop {
                    if let Some((_, pixels)) = worker.poll().unwrap() {
                        break pixels;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                };
                assert_eq!(pixels.len(), 1280 * 800 * 4);
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[0] > 10 || p[1] > 10 || p[2] > 10)
                );
                eprintln!("scene {kind}, {millis}ms: {:?}", start.elapsed());
            }
        }
        // A mixed desktop alternates between ultrawide and portrait frames
        // without restarting the renderer or exceeding the warm-frame timeout.
        for millis in [0, 1000] {
            for (width, height) in [(1920, 804), (1080, 1920)] {
                let request = Request {
                    width,
                    height,
                    kind: 5,
                    millis,
                    reduced: false,
                };
                let start = Instant::now();
                worker.submit(request).unwrap();
                loop {
                    if let Some((reply, pixels)) = worker.poll().unwrap() {
                        assert_eq!(reply, request);
                        assert!(
                            pixels
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .any(|p| p[0] > 10 || p[1] > 10 || p[2] > 10)
                        );
                        eprintln!(
                            "Solar Journey {width}x{height} at {millis}ms: {:?}",
                            start.elapsed()
                        );
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
        worker.child.kill().unwrap();
        until_failure(&mut worker);
    }
    #[test]
    fn protocol_rejects_unbounded_dimensions_and_invalid_kinds() {
        let r = request();
        assert_eq!(Request::decode(r.encode()).unwrap(), r);
        for bad in [
            Request {
                width: u32::MAX,
                ..r
            },
            Request { height: 0, ..r },
            Request { kind: 6, ..r },
        ] {
            assert!(bad.size().is_err());
        }
    }
    #[test]
    fn child_native_crash_is_contained_and_reaped() {
        let mut worker = shell("kill -SEGV $$");
        until_failure(&mut worker);
        assert!(worker.child.wait().unwrap().code().is_none());
    }
    #[test]
    fn child_abort_and_renderer_error_do_not_escape_supervisor() {
        for script in ["kill -ABRT $$", "exit 1"] {
            let mut worker = shell(script);
            until_failure(&mut worker);
        }
    }
    #[test]
    fn hung_renderer_is_disabled_without_waiting_for_a_frame() {
        let mut worker = shell("exec sleep 30");
        worker.pending = Some((
            request(),
            Instant::now() - COLD_TIMEOUT - Duration::from_secs(1),
        ));
        let mut client = Client {
            worker: Some(worker),
            ..Default::default()
        };
        let start = Instant::now();
        assert!(client.poll());
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(client.failed);
        assert!(client.worker.is_none());
        assert!(client.request(request()).is_none());
        assert!(client.worker.is_none());
    }
    #[test]
    fn malformed_reply_is_contained() {
        let mut worker = shell("printf 'badframe'; exec sleep 30");
        worker.pending = Some((request(), Instant::now()));
        until_failure(&mut worker);
    }
    #[test]
    fn shared_frame_reply_is_bounded_and_keeps_last_safe_frame_on_failure() {
        let mut worker = shell("printf '\\000\\012\\000\\000\\000\\000\\000\\000'; exec sleep 30");
        worker.pending = Some((request(), Instant::now()));
        let deadline = Instant::now() + Duration::from_secs(3);
        let pixels = loop {
            if let Some((_, p)) = worker.poll().unwrap() {
                break p;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(pixels.len(), 2560);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
        let mut client = Client {
            worker: Some(worker),
            cache: VecDeque::from([(request(), pixels)]),
            ..Default::default()
        };
        client.worker.as_mut().unwrap().child.kill().unwrap();
        client.worker.as_mut().unwrap().child.wait().unwrap();
        assert!(client.poll());
        assert!(client.failed);
        assert!(client.request(request()).is_some());
    }
}
