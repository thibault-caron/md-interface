//! Fetches the web images of Visual, a few at a time, into the cache folder:
//! an image fetched less than a day ago is not asked for again.

use std::{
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

use futures::{
    StreamExt as _,
    channel::{mpsc, oneshot},
};
use gpui_kit::{App, AppContext as _, Task};
use main_area::markdown_view::{WebImages, is_image};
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
    let mut fetching: Option<Task<()>> = None;
    let mut follow = move |cx: &mut App| {
        let wanted = cx.global::<Settings>().web_images;
        if on.replace(wanted) == Some(wanted) {
            return;
        }
        // Those that wait are not fetched any more.
        drop(fetching.take());
        cx.set_global(match (wanted, Settings::cache_dir()) {
            (false, _) => WebImages::Off(OFF.into()),
            (true, None) => WebImages::Off("no cache folder found".into()),
            (true, Some(folder)) => {
                let (ask, asked) = mpsc::unbounded();
                let folder = folder.join("images");
                let get = move |url: String| cached(&url, &folder, SystemTime::now());
                fetching = Some(cx.background_spawn(fetch_all(asked, get)));
                WebImages::Fetched(Rc::new(move |url, cx| {
                    let (answer, got) = oneshot::channel();
                    ask.unbounded_send((url, answer)).ok();
                    cx.background_spawn(async move { got.await.unwrap_or(Err(OFF.into())) })
                }))
            }
        });
    };
    follow(cx);
    cx.observe_global::<Settings>(follow).detach();
}

/// An image wanted, and whom to tell.
type Asked = (String, oneshot::Sender<Result<PathBuf, String>>);

/// `get`s what is asked, [`MAX_FETCHING`] at a time, but what nobody waits
/// for any more.
async fn fetch_all(
    asked: mpsc::UnboundedReceiver<Asked>,
    get: impl Fn(String) -> Result<PathBuf, String> + Clone + Send + 'static,
) {
    let one = |(url, answer): Asked| {
        let get = get.clone();
        async move {
            if answer.is_canceled() {
                return;
            }
            let (sender, receiver) = oneshot::channel();
            // Not the app's own threads: this one mostly waits.
            let thread = std::thread::Builder::new().name("web image".into());
            let got = match thread.spawn(move || sender.send(get(url))) {
                Ok(_) => receiver.await.unwrap_or_else(|_| Err("failed".into())),
                Err(err) => Err(err.to_string()),
            };
            answer.send(got).ok();
        }
    };
    asked.for_each_concurrent(MAX_FETCHING, one).await;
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
        // Not in place of one that is.
        if !is_image(&bytes) {
            return Err("the answer is not an image".into());
        }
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
            ("200 OK", "<svg>one"),
            ("200 OK", "<!DOCTYPE html><html>log in <svg>"),
            ("200 OK", "<svg>two"),
            ("500 Oops", ""),
        ]);
        let now = SystemTime::now();
        let read = |at| cached(&url, &folder, at).map(|path| fs::read_to_string(path).unwrap());
        assert_eq!(
            read(now).unwrap_err().split(':').next(),
            Some("not found on 127.0.0.1")
        );
        assert_eq!(read(now).as_deref(), Ok("<svg>one"));
        assert_eq!(
            read(now + DAY / 2).as_deref(),
            Ok("<svg>one"),
            "not asked again"
        );
        let kept = read(now + DAY * 2);
        assert_eq!(kept.as_deref(), Ok("<svg>one"), "a page: kept");
        assert_eq!(read(now + DAY * 2).as_deref(), Ok("<svg>two"));
        assert_eq!(
            read(now + DAY * 2).as_deref(),
            Ok("<svg>two"),
            "an error: kept"
        );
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
        use std::sync::{Mutex, atomic::AtomicUsize};

        let (ask, asked) = mpsc::unbounded();
        let (going, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let done = Arc::new(Mutex::new(Vec::new()));
        let (at_once, seen) = (most.clone(), done.clone());
        let get = move |url: String| {
            at_once.fetch_max(going.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(5));
            going.fetch_sub(1, Ordering::SeqCst);
            seen.lock().unwrap().push(url.clone());
            Ok(url.into())
        };
        let mut wait = Vec::new();
        for n in 0..20 {
            let (answer, got) = oneshot::channel();
            ask.unbounded_send((n.to_string(), answer)).unwrap();
            // One left before its turn.
            if n != 10 {
                wait.push(got);
            }
        }
        drop(ask);
        futures::executor::block_on(fetch_all(asked, get));
        assert_eq!(most.load(Ordering::SeqCst), MAX_FETCHING);
        let done = done.lock().unwrap();
        assert_eq!(done.len(), 19);
        assert!(!done.contains(&"10".to_string()));
        for got in wait {
            assert!(futures::executor::block_on(got).unwrap().is_ok());
        }
    }
}
