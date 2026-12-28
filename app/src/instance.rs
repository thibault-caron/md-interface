//! One app at a time: `mdi` started again hands what it was asked to open to
//! the app running, and ends.
//!
//! The app running holds a lock on `instance.lock`, next to `state.json`: the
//! system frees it however the app ends. It listens on a port of this
//! machine only, written with a secret in `instance.json`, which only the
//! user can read: other users, or a web page, can't ask it anything.
//! If anything fails, the app starts on its own, as without all this.

use std::{
    fs::{File, TryLockError},
    hash::{BuildHasher as _, RandomState},
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use serde_json::{Value, json};

/// How long to try to reach the app running, which may be starting, quitting
/// or busy.
const PATIENCE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(50);
/// For another program connected by mistake.
const READ_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_REQUEST: u64 = 64 << 10;

/// What `mdi` was asked to open, as resolved paths. Neither: just the app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub folder: Option<PathBuf>,
    /// In `folder`.
    pub file: Option<PathBuf>,
}

/// What another `mdi` asks. It waits until `done` is told or dropped.
pub struct Request {
    pub target: Target,
    pub done: mpsc::Sender<()>,
}

pub enum Instance {
    /// The app: to answer these requests.
    First(UnboundedReceiver<Request>),
    /// The app running does it: nothing left to do.
    Handed,
}

/// Becomes the app running, or hands `target` to it. `dir`: where the files
/// above are.
pub fn start(dir: &Path, target: &Target) -> io::Result<Instance> {
    start_within(PATIENCE, dir, target)
}

fn start_within(patience: Duration, dir: &Path, target: &Target) -> io::Result<Instance> {
    std::fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("instance.lock"))?;
    let started = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return listen(dir, lock).map(Instance::First),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(err)) => return Err(err),
        }
        let left = patience.saturating_sub(started.elapsed());
        match ask(dir, target, left.max(RETRY)) {
            Ok(()) => return Ok(Instance::Handed),
            Err(err) if left.is_zero() => return Err(err),
            Err(_) => std::thread::sleep(RETRY),
        }
    }
}

fn listen(dir: &Path, lock: File) -> io::Result<UnboundedReceiver<Request>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = secret();
    let address = json!({ "port": listener.local_addr()?.port(), "secret": secret });
    // A new file, not the old one written again: only the user can read it.
    let path = dir.join("instance.json");
    match std::fs::remove_file(&path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    mdi_core::write_atomic(&path, address.to_string().as_bytes())?;
    let (requests, receiver) = unbounded();
    std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || {
            // Held as long as the app answers.
            let _lock = lock;
            for stream in listener.incoming().flatten() {
                // Not ours, or gone: the next one.
                answer(stream, &secret, &requests).ok();
                if requests.is_closed() {
                    return;
                }
            }
        })?;
    Ok(receiver)
}

fn answer(
    mut stream: TcpStream,
    secret: &str,
    requests: &UnboundedSender<Request>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    let mut line = String::new();
    BufReader::new((&mut stream).take(MAX_REQUEST)).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line)?;
    if request["secret"].as_str() != Some(secret) {
        return Ok(());
    }
    let path = |key: &str| request[key].as_str().map(PathBuf::from);
    let target = Target {
        folder: path("folder"),
        file: path("file"),
    };
    let (done, wait) = mpsc::channel();
    if requests.unbounded_send(Request { target, done }).is_ok()
        && wait.recv_timeout(PATIENCE).is_ok()
    {
        stream.write_all(b"ok\n")?;
    }
    Ok(())
}

/// Hands `target` to the app running. An error if it did not answer.
fn ask(dir: &Path, target: &Target, patience: Duration) -> io::Result<()> {
    let text = |path: &Option<PathBuf>| match path {
        Some(path) => {
            let text = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
            io::Result::Ok(Some(text.to_string()))
        }
        None => Ok(None),
    };
    let address: Value = serde_json::from_slice(&std::fs::read(dir.join("instance.json"))?)?;
    let port = address["port"].as_u64().and_then(|p| u16::try_from(p).ok());
    let request = json!({
        "secret": address["secret"],
        "folder": text(&target.folder)?,
        "file": text(&target.file)?,
    });
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port.unwrap_or(0)))?;
    stream.set_read_timeout(Some(patience))?;
    stream.write_all(format!("{request}\n").as_bytes())?;
    let mut reply = String::new();
    BufReader::new(stream.take(16)).read_line(&mut reply)?;
    match reply.as_str() {
        "ok\n" => Ok(()),
        _ => Err(io::Error::other("the app running did not answer")),
    }
}

/// 128 random bits: the standard library's hash keys come from the system.
fn secret() -> String {
    let random = RandomState::new();
    format!("{:016x}{:016x}", random.hash_one(0), random.hash_one(1))
}

#[cfg(test)]
mod tests {
    use futures::{StreamExt as _, executor::block_on};

    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let name = format!("mdi-instance-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn first(dir: &Dir) -> UnboundedReceiver<Request> {
        match start(&dir.0, &Target::default()).unwrap() {
            Instance::First(requests) => requests,
            Instance::Handed => panic!("no app is running"),
        }
    }

    #[test]
    fn the_second_hands_over_to_the_first() {
        let dir = Dir::new("second");
        let mut requests = first(&dir);
        let target = Target {
            folder: Some("/notes/é \"a\"".into()),
            file: Some("/notes/é \"a\"/b\nc.md".into()),
        };
        for target in [target, Target::default()] {
            let asked = std::thread::scope(|s| {
                let second = s.spawn(|| start(&dir.0, &target).unwrap());
                let request = block_on(requests.next()).unwrap();
                request.done.send(()).unwrap();
                assert!(matches!(second.join().unwrap(), Instance::Handed));
                request.target
            });
            assert_eq!(asked, target);
        }
    }

    /// Quitting without an answer: the second one becomes the app.
    #[test]
    fn the_first_quits_meanwhile() {
        let dir = Dir::new("quits");
        let mut requests = first(&dir);
        std::thread::scope(|s| {
            let second = s.spawn(|| start(&dir.0, &Target::default()).unwrap());
            let request = block_on(requests.next()).unwrap();
            drop(requests);
            drop(request);
            assert!(matches!(second.join().unwrap(), Instance::First(_)));
        });
    }

    #[test]
    fn a_stranger_is_not_heard() {
        let dir = Dir::new("stranger");
        let mut requests = first(&dir);
        let path = dir.0.join("instance.json");
        let mut address: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = path.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "only the user can read it");
        }
        address["secret"] = "?".into();
        std::fs::write(&path, address.to_string()).unwrap();
        let short = Duration::from_millis(200);
        assert!(start_within(short, &dir.0, &Target::default()).is_err());
        assert!(requests.try_recv().is_err());
    }
}
