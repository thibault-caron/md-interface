//! Fetches the web images of Visual, a few at a time, into the cache folder:
//! an image fetched less than a day ago is not asked for again.

use std::{
    cell::RefCell,
    collections::VecDeque,
    fs,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use futures::channel::oneshot;
use gpui_kit::{App, Task};
use main_area::markdown_view::WebImages;
use mdi_core::Settings;

/// Images fetched at the same time.
const MAX_FETCHING: usize = 6;
/// Bigger ones are not shown.
const MAX_BYTES: u64 = 32 << 20;
/// For one image, redirections included.
const TIMEOUT: Duration = Duration::from_secs(30);

const DAY: Duration = Duration::from_secs(24 * 3600);
/// Images are kept this long after they were fetched...
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);
/// ...the last ones, up to this many bytes.
const CACHE_BYTES: u64 = 200 << 20;

const OFF: &str = "web images are off (\"web_images\" in the settings)";

/// Shows web images as long as the settings say so.
pub(crate) fn follow_settings(cx: &mut App) {
    let mut on = None;
    let queue = Rc::new(Queue::default());
    let mut follow = move |cx: &mut App| {
        let wanted = cx.global::<Settings>().web_images;
        if on.replace(wanted) == Some(wanted) {
            return;
        }
        let queue = queue.clone();
        cx.set_global(match wanted {
            true => WebImages::Fetched(Rc::new(move |url, cx| fetch(url, queue.clone(), cx))),
            false => WebImages::Off(OFF.into()),
        });
    };
    follow(cx);
    cx.observe_global::<Settings>(follow).detach();
}

/// Those who wait for their turn.
#[derive(Default)]
struct Queue(RefCell<(usize, VecDeque<oneshot::Sender<()>>)>);

/// A turn: the next one's when dropped.
struct Turn(Rc<Queue>);

impl Queue {
    async fn turn(self: Rc<Self>) -> Turn {
        let wait = {
            let (going, waiting) = &mut *self.0.borrow_mut();
            if *going < MAX_FETCHING {
                *going += 1;
                None
            } else {
                let (sender, receiver) = oneshot::channel();
                waiting.push_back(sender);
                Some(receiver)
            }
        };
        if let Some(wait) = wait {
            wait.await.ok();
        }
        Turn(self)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let (going, waiting) = &mut *self.0.0.borrow_mut();
        while let Some(next) = waiting.pop_front() {
            if next.send(()).is_ok() {
                return;
            }
        }
        *going -= 1;
    }
}

fn fetch(url: String, queue: Rc<Queue>, cx: &mut App) -> Task<Result<PathBuf, String>> {
    let Some(folder) = Settings::cache_dir() else {
        return Task::ready(Err("no cache folder found".into()));
    };
    let folder = folder.join("images");
    cx.spawn(async move |_| {
        let _turn = queue.turn().await;
        let (sender, receiver) = oneshot::channel();
        // Not the app's own threads: this one mostly waits.
        let thread = std::thread::Builder::new().name("web image".into());
        thread
            .spawn(move || sender.send(cached(&url, &folder, SystemTime::now())))
            .map_err(|e| e.to_string())?;
        receiver.await.unwrap_or_else(|_| Err("failed".into()))
    })
}

/// The file `url`'s image is in, fetched if it is not there or old. One that
/// can't be fetched again (no network) is still good.
fn cached(url: &str, folder: &Path, now: SystemTime) -> Result<PathBuf, String> {
    static CLEANED: AtomicU64 = AtomicU64::new(0);
    if CLEANED.fetch_add(1, Ordering::Relaxed) == 0 {
        clean(folder, now);
    }
    let mut hash = DefaultHasher::new();
    url.hash(&mut hash);
    let path = folder.join(format!("{:016x}", hash.finish()));
    let age = |path: &Path| {
        let changed = fs::metadata(path)?.modified()?;
        io::Result::Ok(now.duration_since(changed).unwrap_or_default())
    };
    let old = age(&path);
    if old.as_ref().is_ok_and(|age| *age < DAY) {
        return Ok(path);
    }
    let fetched = get(url).and_then(|bytes| {
        // Whole or not at all, and two windows may do it at once.
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let part = path.with_extension(format!("{}-{count}.part", std::process::id()));
        let kept = fs::create_dir_all(folder)
            .and_then(|()| fs::write(&part, bytes))
            .and_then(|()| fs::rename(&part, &path));
        kept.map_err(|e| {
            fs::remove_file(&part).ok();
            format!("{}: {e}", folder.display())
        })
    });
    match fetched {
        Err(why) if old.is_err() => Err(why),
        _ => Ok(path),
    }
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    /// One for all: it keeps the connections open for the next images.
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        // Deprecated for lack of post-quantum keys: public images do
        // without, and the other provider is a long C build.
        #[expect(deprecated)]
        let ring = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(ring);
        ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .tls_config(tls.build())
            .build()
            .into()
    });
    // As browsers do.
    let url = url.trim().replace(' ', "%20");
    let host = || {
        let rest = url.split_once("://").map_or("", |(_, rest)| rest);
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        host.rsplit('@').next().unwrap_or_default().to_string()
    };
    let read = AGENT.get(&url).call().and_then(|mut response| {
        let body = response.body_mut().with_config();
        body.limit(MAX_BYTES).read_to_vec()
    });
    read.map_err(|e| match e {
        ureq::Error::StatusCode(404 | 410) => format!("not found on {}", host()),
        ureq::Error::StatusCode(code) => format!("{} answered with error {code}", host()),
        ureq::Error::BodyExceedsLimit(_) => format!("over {} MB", MAX_BYTES >> 20),
        ureq::Error::Timeout(_) => format!("{} took too long to answer", host()),
        ureq::Error::HostNotFound => format!("{} was not found (no network?)", host()),
        e => format!("{}: {e}", host()),
    })
}

/// Removes the images fetched long ago, and the oldest past
/// [`CACHE_BYTES`]. Only files named as [`cached`] does.
fn clean(folder: &Path, now: SystemTime) {
    let ours = |path: &Path| {
        let name = path.file_name().and_then(|n| n.to_str());
        let name = name.map(|n| n.split_once('.').unwrap_or((n, ".part")));
        name.is_some_and(|(hash, end)| {
            let hex = hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            hex && end.ends_with(".part")
        })
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let files = entries.flatten().filter_map(|entry| {
        let meta = entry.metadata().ok().filter(fs::Metadata::is_file)?;
        let age = now.duration_since(meta.modified().ok()?);
        Some((age.unwrap_or_default(), meta.len(), entry.path()))
    });
    let mut files: Vec<_> = files.filter(|(.., path)| ours(path)).collect();
    files.sort();
    let mut total = 0;
    for (age, bytes, path) in files {
        total += bytes;
        // Left by a crash.
        let part = path.extension().is_some() && age > DAY;
        if age > KEPT || total > CACHE_BYTES || part {
            fs::remove_file(path).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read as _, Write as _},
        net::TcpListener,
    };

    use super::*;

    /// Answers each request with the next of `answers`; then it is gone.
    fn server(answers: &'static [(&'static str, &'static str)]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a pic.png", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let len = stream.read(&mut request).unwrap();
                assert!(request[..len].starts_with(b"GET /a%20pic.png "));
                let len = body.len();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        url
    }

    #[test]
    fn images_are_kept_a_day() {
        let folder = std::env::temp_dir().join(format!("mdi-web-{}", std::process::id()));
        let url = server(&[
            ("404 Not Found", ""),
            ("200 OK", "one"),
            ("200 OK", "two"),
            ("500 Oops", ""),
        ]);
        let now = SystemTime::now();
        let read = |at| cached(&url, &folder, at).map(|path| fs::read_to_string(path).unwrap());
        assert_eq!(
            read(now).unwrap_err().split(':').next(),
            Some("not found on 127.0.0.1")
        );
        assert_eq!(read(now).as_deref(), Ok("one"));
        assert_eq!(read(now + DAY / 2).as_deref(), Ok("one"), "not asked again");
        assert_eq!(read(now + DAY * 2).as_deref(), Ok("two"));
        assert_eq!(read(now + DAY * 2).as_deref(), Ok("two"), "an error: kept");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing left");

        let other = folder.join("notes.txt");
        fs::write(&other, "").unwrap();
        clean(&folder, now + DAY * 2);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        clean(&folder, now + KEPT * 2);
        let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].path(), other, "not ours");
        fs::remove_dir_all(&folder).ok();
    }

    /// The encrypted connection, the certificates, a redirection.
    #[test]
    #[ignore = "uses the network"]
    fn from_a_real_server() {
        let svg = get("https://img.shields.io/badge/a b-c-blue").unwrap();
        assert!(String::from_utf8(svg).unwrap().starts_with("<svg"));
        assert!(!get("http://github.com/favicon.ico").unwrap().is_empty());
        assert!(get("https://no-such-host.invalid/a.png").is_err());
    }

    #[test]
    fn a_few_at_a_time() {
        use futures::FutureExt as _;
        let queue = Rc::new(Queue::default());
        let mut turns: Vec<_> = (0..MAX_FETCHING)
            .map(|_| queue.clone().turn().now_or_never().expect("free"))
            .collect();
        let gone = queue.clone().turn().boxed_local();
        let mut next = queue.clone().turn().boxed_local();
        let mut gone = Some(gone);
        assert!(gone.as_mut().unwrap().now_or_never().is_none());
        assert!((&mut next).now_or_never().is_none());
        gone.take();
        turns.pop();
        assert!((&mut next).now_or_never().is_some());
    }
}
