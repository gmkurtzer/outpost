//! Finds the program behind a dialog of the shared GTK portal.
//!
//! The portal draws the camera question or the file choice of every Host
//! Access program. Its window does not name the program. The portal keeps an
//! object for each open request, and the path of this object holds the bus
//! name of the program that asked.
use super::hardware_keys::run;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use std::{
    collections::VecDeque,
    io,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

const REQUESTS: &str = "/org/freedesktop/portal/desktop/request/";
/// The dialog is hidden for this long at most, and a helper call more.
const LOOKUP_LIMIT: Duration = Duration::from_secs(2);

/// Dialogs that wait for the portal's answer. The lookup belongs to the first one.
pub struct PortalDialogs<Surface = WlSurface> {
    waiting: VecDeque<Surface>,
    lookup: Option<Receiver<Vec<u32>>>,
}

impl<Surface> Default for PortalDialogs<Surface> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            lookup: None,
        }
    }
}

impl<Surface: Clone + PartialEq> PortalDialogs<Surface> {
    pub fn add(&mut self, surface: &Surface) {
        if !self.waiting.contains(surface) {
            self.waiting.push_back(surface.clone());
        }
    }

    /// Forget a dialog that closed. Its lookup is dropped with it: the answer
    /// can be older than the request of the next dialog.
    pub fn remove(&mut self, surface: &Surface) {
        if self.waiting.front() == Some(surface) {
            self.lookup = None;
        }
        self.waiting.retain(|waiting| waiting != surface);
    }

    pub fn pending(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The next dialog and the process of each open request. A program can
    /// hold a request without a dialog, for example to keep the screen on, and
    /// nothing tells the two apart.
    pub fn poll(&mut self) -> Option<(Surface, Vec<u32>)> {
        self.waiting.front()?;
        let lookup = self.lookup.get_or_insert_with(|| {
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let processes = asking_processes().unwrap_or_else(|error| {
                    tracing::warn!(%error, "the portal did not name its open requests");
                    Vec::new()
                });
                let _ = sender.send(processes);
            });
            receiver
        });
        let processes = match lookup.try_recv() {
            Ok(processes) => processes,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        self.lookup = None;
        Some((self.waiting.pop_front()?, processes))
    }
}

/// The process of each open request, or an error when one of them has no known
/// process: the others alone could name the wrong Workspace.
fn asking_processes() -> io::Result<Vec<u32>> {
    let started = Instant::now();
    let tree = run(
        "busctl",
        &[
            "--user",
            "--list",
            "tree",
            "org.freedesktop.impl.portal.desktop.gtk",
        ],
    )?;
    asking_connections(&tree)
        .into_iter()
        .map(|connection| {
            if started.elapsed() >= LOOKUP_LIMIT {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let reply = run(
                "busctl",
                &[
                    "--user",
                    "call",
                    "org.freedesktop.DBus",
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "GetConnectionUnixProcessID",
                    "s",
                    &connection,
                ],
            )?;
            process_id(&reply).ok_or_else(|| io::ErrorKind::InvalidData.into())
        })
        .collect()
}

fn process_id(reply: &str) -> Option<u32> {
    reply.strip_prefix("u ")?.parse().ok()
}

/// The bus name in each request path: `1_44` stands for `:1.44`.
fn asking_connections(tree: &str) -> Vec<String> {
    tree.lines()
        .filter_map(|path| {
            let (sender, _token) = path.strip_prefix(REQUESTS)?.split_once('/')?;
            Some(format!(":{}", sender.replace('_', ".")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_open_request_names_the_bus_connection_that_asked() {
        let tree = "/\n/org/freedesktop/portal/desktop\n/org/freedesktop/portal/desktop/request\n\
                    /org/freedesktop/portal/desktop/request/1_44\n\
                    /org/freedesktop/portal/desktop/request/1_44/t\n\
                    /org/freedesktop/portal/desktop/request/1_50\n\
                    /org/freedesktop/portal/desktop/request/1_50/t\n";
        assert_eq!(asking_connections(tree), [":1.44", ":1.50"]);
        assert!(asking_connections("").is_empty());
    }

    #[test]
    fn a_closed_dialog_does_not_hold_up_the_next_one() {
        let lookup = |processes: &[u32]| {
            let (sender, receiver) = mpsc::channel();
            sender.send(processes.to_vec()).unwrap();
            Some(receiver)
        };
        let mut dialogs = PortalDialogs::default();
        for dialog in ["closed", "open", "closed later"] {
            dialogs.add(&dialog);
        }
        dialogs.lookup = lookup(&[1]);
        dialogs.remove(&"closed");
        assert!(dialogs.lookup.is_none(), "the old answer is not used");

        dialogs.lookup = lookup(&[2]);
        dialogs.remove(&"closed later");
        assert_eq!(dialogs.poll(), Some(("open", vec![2])));
        assert!(!dialogs.pending());
        assert_eq!(dialogs.poll(), None);
    }

    #[test]
    fn a_reply_without_a_process_is_no_answer() {
        assert_eq!(process_id("u 4242"), Some(4242));
        assert_eq!(process_id(""), None);
        assert_eq!(process_id("s 4242"), None);
    }
}
