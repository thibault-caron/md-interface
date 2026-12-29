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
/// To send all of a request: another program may be connected by mistake.
const READ_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_REQUEST: usize = 64 << 10;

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
                if requests.is_closed() {
                    return;
                }
                // Each on its own: one that is slow, or not ours, keeps no
                // other waiting.
                let (secret, requests) = (secret.clone(), requests.clone());
                let answer = move || answer(stream, &secret, &requests).ok();
                std::thread::Builder::new()
                    .name("instance request".into())
                    .spawn(answer)
                    .ok();
            }
        })?;
    Ok(receiver)
}

fn answer(
    mut stream: TcpStream,
    secret: &str,
    requests: &UnboundedSender<Request>,
) -> io::Result<()> {
    let request: Value = serde_json::from_slice(&read_request(&mut stream)?)?;
    if request["secret"].as_str() != Some(secret) {
        return Ok(());
    }
    let path = |key: &str| path_from(&request[key]);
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

/// A line, all of it within `READ_TIMEOUT`.
fn read_request(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let end = Instant::now() + READ_TIMEOUT;
    let (mut line, mut buffer) = (Vec::new(), [0; 4096]);
    while !line.ends_with(b"\n") {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || line.len() > MAX_REQUEST {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut buffer)? {
            0 => break,
            len => line.extend_from_slice(&buffer[..len]),
        }
    }
    Ok(line)
}

/// As text, or as the system's own units if it is not Unicode.
fn path_to(path: &Path) -> Value {
    #[cfg(unix)]
    let units = || std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(windows)]
    let units = || {
        let units = std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str());
        units.collect::<Vec<u16>>()
    };
    path.to_str().map_or_else(|| units().into(), Value::from)
}

fn path_from(value: &Value) -> Option<PathBuf> {
    if let Some(text) = value.as_str() {
        return Some(text.into());
    }
    let units = value.as_array()?.iter();
    #[cfg(unix)]
    let path = {
        let units: Option<Vec<u8>> = units.map(|u| u.as_u64()?.try_into().ok()).collect();
        std::os::unix::ffi::OsStringExt::from_vec(units?)
    };
    #[cfg(windows)]
    let path = {
        let units: Option<Vec<u16>> = units.map(|u| u.as_u64()?.try_into().ok()).collect();
        std::os::windows::ffi::OsStringExt::from_wide(&units?)
    };
    let path: std::ffi::OsString = path;
    Some(path.into())
}

/// Hands `target` to the app running. An error if it did not answer.
fn ask(dir: &Path, target: &Target, patience: Duration) -> io::Result<()> {
    let address: Value = serde_json::from_slice(&std::fs::read(dir.join("instance.json"))?)?;
    let port = address["port"].as_u64().and_then(|p| u16::try_from(p).ok());
    let request = json!({
        "secret": address["secret"],
        "folder": target.folder.as_deref().map(path_to),
        "file": target.file.as_deref().map(path_to),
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

    /// Slow strangers don't keep the others waiting.
    #[test]
    fn strangers_that_send_slowly() {
        let dir = Dir::new("slow");
        let mut requests = first(&dir);
        let address = std::fs::read(dir.0.join("instance.json")).unwrap();
        let address: Value = serde_json::from_slice(&address).unwrap();
        let port = address["port"].as_u64().unwrap() as u16;
        let connect = || TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let mut slow: Vec<_> = (0..3).map(|_| connect()).collect();
        let mut send = move || {
            let mut sent = slow.iter_mut().map(|s| s.write_all(b" "));
            sent.any(|sent| sent.is_ok())
        };
        std::thread::scope(|s| {
            let second = s.spawn(|| start(&dir.0, &Target::default()).unwrap());
            let started = Instant::now();
            let request = loop {
                match requests.try_recv() {
                    Ok(request) => break request,
                    Err(_) => assert!(started.elapsed() < Duration::from_secs(3)),
                }
                send();
                std::thread::sleep(Duration::from_millis(50));
            };
            request.done.send(()).unwrap();
            assert!(matches!(second.join().unwrap(), Instance::Handed));
        });
        // Not listened to for ever either.
        let started = Instant::now();
        while send() {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_unicode() {
        use std::os::unix::ffi::OsStrExt as _;
        let dir = Dir::new("bytes");
        let mut requests = first(&dir);
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/notes/\xe9.md"));
        let target = Target {
            folder: Some("/notes".into()),
            file: Some(path),
        };
        std::thread::scope(|s| {
            let second = s.spawn(|| {
                let short = Duration::from_millis(500);
                start_within(short, &dir.0, &target)
            });
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(1) {
                if let Ok(request) = requests.try_recv() {
                    assert_eq!(request.target, target);
                    request.done.send(()).unwrap();
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(matches!(second.join().unwrap(), Ok(Instance::Handed)));
        });
    }
}
