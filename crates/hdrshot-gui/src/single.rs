//! Keeps one window per user: files opened while the app is already running
//! (e.g. several screenshots picked with "Open with", which starts one
//! process per file) go to the open window instead of opening another.
//!
//! The first instance listens on a local socket (a named pipe on Windows).
//! Later ones send it their file paths, one per line, and exit.

use crate::events::{AppEvent, Events};
use std::io::{BufRead, BufReader, Read as _, Write};
use std::path::PathBuf;

use crate::startup::TRAY_FLAG;
use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};

/// The most a later instance may send: thousands of paths, but not enough
/// to run the app out of memory.
const MAX_MESSAGE: u64 = 1024 * 1024;

/// Sent by [`wait_for_exit`], which only asks whether the old instance is
/// still there; without it, the empty message would bring its window up.
const PROBE_FLAG: &str = "--probe";

pub enum Claim {
    /// No other instance runs; this one now receives the files of later
    /// ones.
    First(Listener),
    /// The files went to the instance that was already running.
    HandedOff,
}

pub struct Listener(interprocess::local_socket::Listener);

/// Before the files on the command line, as Explorer's "Convert with
/// hdrshot" passes them: convert them right away. Sent to a running
/// instance as the first line.
pub const CONVERT_FLAG: &str = "--convert";

/// How hdrshot was started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// To open the files on the command line, if any.
    Open,
    /// With [`CONVERT_FLAG`], to convert them right away.
    Convert,
    /// With [`TRAY_FLAG`], at sign-in, to run in the tray.
    Tray,
    /// With [`PROBE_FLAG`], from [`wait_for_exit`].
    Probe,
}

/// Hands `files` to a running instance if there is one, or else becomes the
/// instance that later ones hand theirs to. `None` when the socket can't be
/// used at all, in which case every launch simply opens its own window.
pub fn claim(files: &[PathBuf], launch: Launch) -> Option<Claim> {
    let name = name()?;
    if send(&name, files, launch) {
        return Some(Claim::HandedOff);
    }
    match ListenerOptions::new()
        .name(name.borrow())
        // A socket file left behind by a crash would block the name.
        .try_overwrite(true)
        .create_sync()
    {
        Ok(listener) => Some(Claim::First(Listener(listener))),
        // Another instance started at the same moment and won.
        Err(_) if send(&name, files, launch) => Some(Claim::HandedOff),
        Err(_) => None,
    }
}

impl Listener {
    /// Sends the file lists of later instances as [`AppEvent::Opened`], or
    /// each file as [`AppEvent::Convert`] when they came with
    /// [`CONVERT_FLAG`], from a background thread. An empty list means the app was started again without
    /// files; either way the window should come to the front. A start in
    /// the tray, with [`TRAY_FLAG`], changes nothing.
    ///
    /// Each connection is read on its own thread, so a client that
    /// connects and never writes can't hold up the next launch.
    pub fn serve(self, events: Events) {
        std::thread::spawn(move || {
            for stream in self.0.incoming().flatten() {
                let events = events.clone();
                std::thread::spawn(move || answer(stream, &events));
            }
        });
    }
}

/// Reads one later instance's message and passes it on.
fn answer(stream: Stream, events: &Events) {
    let lines = BufReader::new(stream.take(MAX_MESSAGE))
        .lines()
        .map_while(Result::ok);
    match parse(lines) {
        (Launch::Tray | Launch::Probe, _) => {}
        (Launch::Convert, files) => {
            if files.into_iter().all(|f| events.send(AppEvent::Convert(f))) {
                events.send(AppEvent::Opened(Vec::new()));
            }
        }
        (Launch::Open, files) => {
            events.send(AppEvent::Opened(files));
        }
    }
}

/// Waits up to `timeout` for the running instance to quit, as the old
/// version does right after starting the new one in an update.
pub fn wait_for_exit(timeout: std::time::Duration) {
    let Some(name) = name() else { return };
    let start = std::time::Instant::now();
    while start.elapsed() < timeout && send(&name, &[], Launch::Probe) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Sends `files` to a running instance, with how this one was started;
/// false if none answers.
fn send(name: &Name<'_>, files: &[PathBuf], launch: Launch) -> bool {
    let Ok(mut stream) = Stream::connect(name.borrow()) else {
        return false;
    };
    stream.write_all(message(files, launch).as_bytes()).is_ok()
}

/// What a later instance sends: how it was started, if not plainly, then
/// one file per line.
fn message(files: &[PathBuf], launch: Launch) -> String {
    let mut message = String::new();
    match launch {
        Launch::Open => {}
        Launch::Convert => message.push_str(CONVERT_FLAG),
        Launch::Tray => message.push_str(TRAY_FLAG),
        Launch::Probe => message.push_str(PROBE_FLAG),
    }
    if launch != Launch::Open {
        message.push('\n');
    }
    for file in files {
        // The running instance has its own working directory.
        let file = std::path::absolute(file).unwrap_or_else(|_| file.clone());
        message.push_str(&file.to_string_lossy());
        message.push('\n');
    }
    message
}

/// How a later instance was started and the files it sent, from the lines
/// of its [`message`].
fn parse(lines: impl Iterator<Item = String>) -> (Launch, Vec<PathBuf>) {
    let mut lines = lines.filter(|line| !line.is_empty()).peekable();
    let launch = match lines.peek().map(String::as_str) {
        Some(CONVERT_FLAG) => Launch::Convert,
        Some(TRAY_FLAG) => Launch::Tray,
        Some(PROBE_FLAG) => Launch::Probe,
        _ => Launch::Open,
    };
    if launch != Launch::Open {
        lines.next();
    }
    (launch, lines.map(PathBuf::from).collect())
}

/// One socket per user, in a folder only that user can open, rather than
/// an abstract socket, which anyone on the machine could connect to.
#[cfg(unix)]
fn name() -> Option<Name<'static>> {
    use hdrshot_core::share::{create_private_dir, private_temp_dir};
    use interprocess::local_socket::{GenericFilePath, ToFsName as _};

    let user: String = std::env::var("USER")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    let dir = private_temp_dir(&format!("hdrshot-ipc-{user}"));
    // Fails when someone else owns a folder of that name: no socket then.
    create_private_dir(&dir).ok()?;
    dir.join("instance.sock")
        .to_fs_name::<GenericFilePath>()
        .ok()
        .map(Name::into_owned)
}

/// One pipe name per user, since named pipes are shared by everyone on
/// the machine.
#[cfg(windows)]
fn name() -> Option<Name<'static>> {
    use interprocess::local_socket::{GenericNamespaced, ToNsName as _};

    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    let user: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    format!("hdrshot-{user}.sock")
        .to_ns_name::<GenericNamespaced>()
        .ok()
        .map(Name::into_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_say_how_hdrshot_was_started() {
        let file = std::path::absolute("shot.jxr").unwrap();
        let round_trip =
            |files: &[PathBuf], launch| parse(message(files, launch).lines().map(str::to_owned));
        let files = vec![file];
        assert_eq!(
            round_trip(&files, Launch::Open),
            (Launch::Open, files.clone())
        );
        assert_eq!(
            round_trip(&files, Launch::Convert),
            (Launch::Convert, files)
        );
        assert_eq!(round_trip(&[], Launch::Tray), (Launch::Tray, vec![]));
        assert_eq!(round_trip(&[], Launch::Probe), (Launch::Probe, vec![]));
        // Started again without files: the window comes to the front.
        assert_eq!(message(&[], Launch::Open), "");
        assert_eq!(round_trip(&[], Launch::Open), (Launch::Open, vec![]));
    }
}
