//! Blocking file downloads with size and sha1 checks.
//!
//! [`FileFetcher`] is the only way to reach the network. Tests use
//! [`crate::test_support::FakeFetcher`]; the app uses [`UreqFetcher`].

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use sha1::{Digest, Sha1};

use crate::error::Error;
use crate::json::{read_bytes, write_bytes_atomic};

/// How many files the downloader fetches at the same time.
pub const DEFAULT_WORKERS: usize = 4;

/// One HTTP answer, possibly empty for `304 Not Modified`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// `None` means the server said the cached copy is still current.
    pub body: Option<Vec<u8>>,
    pub etag: Option<String>,
}

/// A source of bytes. Implementations must be usable from worker threads.
pub trait FileFetcher: Send + Sync {
    /// Fetch `url`. When `etag` is given it is sent as `If-None-Match`.
    fn fetch(&self, url: &str, etag: Option<&str>) -> Result<Fetched, Error>;
}

/// The real fetcher: blocking HTTP over rustls.
pub struct UreqFetcher {
    agent: ureq::Agent,
}

impl UreqFetcher {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .user_agent(concat!("PandaLauncher/", env!("CARGO_PKG_VERSION")))
            .build();
        Self { agent }
    }
}

impl Default for UreqFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FileFetcher for UreqFetcher {
    fn fetch(&self, url: &str, etag: Option<&str>) -> Result<Fetched, Error> {
        let mut request = self.agent.get(url);
        if let Some(etag) = etag {
            request = request.set("If-None-Match", etag);
        }

        match request.call() {
            Ok(response) => {
                let etag = response.header("etag").map(str::to_string);
                let mut body = Vec::new();
                response
                    .into_reader()
                    .take(512 * 1024 * 1024)
                    .read_to_end(&mut body)
                    .map_err(|error| Error::Network {
                        url: url.to_string(),
                        detail: error.to_string(),
                    })?;
                Ok(Fetched {
                    body: Some(body),
                    etag,
                })
            }
            Err(ureq::Error::Status(304, _)) => Ok(Fetched {
                body: None,
                etag: etag.map(str::to_string),
            }),
            Err(ureq::Error::Status(status, _)) => Err(Error::Http {
                url: url.to_string(),
                status,
            }),
            Err(ureq::Error::Transport(transport)) => Err(Error::Network {
                url: url.to_string(),
                detail: transport.to_string(),
            }),
        }
    }
}

/// The sha1 of some bytes, as lowercase hex.
pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

/// The sha1 of a file, as lowercase hex.
pub fn sha1_file(path: &Path) -> Result<String, Error> {
    let bytes = read_bytes(path)?;
    Ok(sha1_hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// One file to fetch: where from, where to, and what it must contain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTask {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: String,
    pub size: u64,
}

impl FileTask {
    pub fn new(
        url: impl Into<String>,
        dest: impl Into<PathBuf>,
        sha1: impl Into<String>,
        size: u64,
    ) -> Self {
        Self {
            url: url.into(),
            dest: dest.into(),
            sha1: sha1.into(),
            size,
        }
    }
}

/// Work done so far. Sent to the progress callback from worker threads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadProgress {
    pub total_files: usize,
    pub done_files: usize,
    pub total_bytes: u64,
    pub done_bytes: u64,
    /// The name of a file being fetched right now.
    pub current: String,
}

impl DownloadProgress {
    /// A fraction between 0 and 1, by bytes when possible.
    pub fn fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            return if self.done_files >= self.total_files && self.total_files > 0 {
                1.0
            } else {
                0.0
            };
        }
        (self.done_bytes as f64 / self.total_bytes as f64).min(1.0) as f32
    }
}

/// The result of one download run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadStats {
    pub fetched: usize,
    pub reused: usize,
    pub bytes: u64,
}

impl std::ops::AddAssign for DownloadStats {
    fn add_assign(&mut self, other: Self) {
        self.fetched += other.fetched;
        self.reused += other.reused;
        self.bytes += other.bytes;
    }
}

/// Check one file already on disk against the task.
pub fn file_is_current(task: &FileTask) -> bool {
    match std::fs::metadata(&task.dest) {
        Ok(metadata) if metadata.is_file() && metadata.len() == task.size => sha1_file(&task.dest)
            .map(|sha1| sha1 == task.sha1)
            .unwrap_or(false),
        _ => false,
    }
}

/// Fetch every task with a small worker pool.
///
/// Files that already match their sha1 are skipped. Every new file is checked
/// for size and sha1 before it replaces the old one. The callback is called
/// from worker threads and must be safe to share.
pub fn download_files(
    fetcher: &dyn FileFetcher,
    tasks: &[FileTask],
    workers: usize,
    progress: &(dyn Fn(&DownloadProgress) + Send + Sync),
) -> Result<DownloadStats, Error> {
    let total_bytes = tasks.iter().map(|task| task.size).sum();
    let shared = Mutex::new(DownloadProgress {
        total_files: tasks.len(),
        total_bytes,
        ..DownloadProgress::default()
    });
    let queue = Mutex::new(VecDeque::from_iter(tasks.iter().cloned()));
    let stop = AtomicBool::new(false);
    let first_error: Mutex<Option<Error>> = Mutex::new(None);
    let fetched = AtomicUsize::new(0);
    let reused = AtomicUsize::new(0);
    let bytes = std::sync::atomic::AtomicU64::new(0);

    progress(
        &shared
            .lock()
            .ok()
            .map(|guard| guard.clone())
            .unwrap_or_default(),
    );

    let worker_count = workers.max(1).min(tasks.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let Some(task) = queue.lock().ok().and_then(|mut queue| queue.pop_front()) else {
                    return;
                };

                if let Ok(mut state) = shared.lock() {
                    state.current = file_label(&task.dest);
                }
                notify(progress, &shared);

                let result = fetch_one(fetcher, &task);
                match result {
                    Ok(reused_file) => {
                        if reused_file {
                            reused.fetch_add(1, Ordering::Relaxed);
                        } else {
                            fetched.fetch_add(1, Ordering::Relaxed);
                            bytes.fetch_add(task.size, Ordering::Relaxed);
                        }
                        if let Ok(mut state) = shared.lock() {
                            state.done_files += 1;
                            state.done_bytes += task.size;
                            state.current = String::new();
                        }
                        notify(progress, &shared);
                    }
                    Err(error) => {
                        stop.store(true, Ordering::Relaxed);
                        if let Ok(mut slot) = first_error.lock() {
                            if slot.is_none() {
                                *slot = Some(error);
                            }
                        }
                        return;
                    }
                }
            });
        }
    });

    if let Some(error) = first_error.into_inner().unwrap_or_default() {
        return Err(error);
    }

    Ok(DownloadStats {
        fetched: fetched.load(Ordering::Relaxed),
        reused: reused.load(Ordering::Relaxed),
        bytes: bytes.load(Ordering::Relaxed),
    })
}

fn notify(progress: &(dyn Fn(&DownloadProgress) + Send + Sync), shared: &Mutex<DownloadProgress>) {
    if let Ok(state) = shared.lock() {
        progress(&state);
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Fetch one file. Returns true when the file was already correct.
fn fetch_one(fetcher: &dyn FileFetcher, task: &FileTask) -> Result<bool, Error> {
    if file_is_current(task) {
        return Ok(true);
    }

    if let Ok(metadata) = std::fs::metadata(&task.dest) {
        if metadata.is_file() && metadata.len() == task.size {
            // Same size, wrong hash: do not trust it, fetch again.
        }
    }

    let fetched = fetcher.fetch(&task.url, None)?;
    let body = fetched
        .body
        .ok_or_else(|| Error::message(format!("{} returned no data", task.url)))?;

    if body.len() as u64 != task.size {
        return Err(Error::SizeMismatch {
            path: task.dest.clone(),
            expected: task.size,
            actual: body.len() as u64,
        });
    }

    let actual = sha1_hex(&body);
    if actual != task.sha1.to_lowercase() {
        return Err(Error::HashMismatch {
            path: task.dest.clone(),
            expected: task.sha1.clone(),
            actual,
        });
    }

    write_bytes_atomic(&task.dest, &body)?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{FakeFetcher, TempDir};

    fn task(dir: &TempDir, name: &str, body: &[u8]) -> FileTask {
        FileTask::new(
            format!("https://example.test/{name}"),
            dir.path().join(name),
            sha1_hex(body),
            body.len() as u64,
        )
    }

    #[test]
    fn sha1_matches_a_known_value() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn a_downloaded_file_is_written_and_hashed() {
        let dir = TempDir::new("download");
        let fetcher = FakeFetcher::new();
        let body = b"hello panda".to_vec();
        let task = task(&dir, "a.txt", &body);
        fetcher.insert(&task.url, &body);

        let stats = download_files(
            &fetcher,
            std::slice::from_ref(&task),
            DEFAULT_WORKERS,
            &|_| {},
        )
        .unwrap();
        assert_eq!(stats.fetched, 1);
        assert_eq!(stats.reused, 0);
        assert_eq!(std::fs::read(&task.dest).unwrap(), body);
        assert_eq!(sha1_file(&task.dest).unwrap(), task.sha1);

        // A second run does no network work.
        let before = fetcher.request_count();
        let stats = download_files(
            &fetcher,
            std::slice::from_ref(&task),
            DEFAULT_WORKERS,
            &|_| {},
        )
        .unwrap();
        assert_eq!(stats.reused, 1);
        assert_eq!(fetcher.request_count(), before);
    }

    #[test]
    fn a_bad_hash_fails_loudly() {
        let dir = TempDir::new("download-hash");
        let fetcher = FakeFetcher::new();
        let body = b"real bytes".to_vec();
        let mut task = task(&dir, "b.bin", &body);
        task.sha1 = "0".repeat(40);
        fetcher.insert(&task.url, &body);

        let error = download_files(&fetcher, &[task.clone()], 1, &|_| {}).unwrap_err();
        assert!(matches!(error, Error::HashMismatch { .. }), "{error}");
        assert!(!task.dest.exists());
    }

    #[test]
    fn a_wrong_size_fails_before_hashing() {
        let dir = TempDir::new("download-size");
        let fetcher = FakeFetcher::new();
        let body = b"short".to_vec();
        let mut task = task(&dir, "c.bin", &body);
        task.size = 99;
        fetcher.insert(&task.url, &body);

        let error = download_files(&fetcher, &[task], 1, &|_| {}).unwrap_err();
        assert!(matches!(error, Error::SizeMismatch { .. }), "{error}");
    }

    #[test]
    fn progress_reaches_one() {
        let dir = TempDir::new("download-progress");
        let fetcher = FakeFetcher::new();
        let mut tasks = Vec::new();
        for index in 0..6 {
            let body = format!("file {index}").into_bytes();
            let task = task(&dir, &format!("p{index}.txt"), &body);
            fetcher.insert(&task.url, &body);
            tasks.push(task);
        }

        let last = Mutex::new(DownloadProgress::default());
        let stats = download_files(&fetcher, &tasks, DEFAULT_WORKERS, &|state| {
            *last.lock().unwrap() = state.clone();
        })
        .unwrap();
        assert_eq!(stats.fetched, 6);

        let state = last.into_inner().unwrap();
        assert_eq!(state.done_files, 6);
        assert_eq!(state.total_files, 6);
        assert_eq!(state.fraction(), 1.0);
    }

    #[test]
    fn a_network_error_is_reported() {
        let dir = TempDir::new("download-net");
        let fetcher = FakeFetcher::new();
        let task = task(&dir, "missing.bin", b"x");
        let error = download_files(&fetcher, &[task], 1, &|_| {}).unwrap_err();
        assert!(matches!(error, Error::Network { .. }), "{error}");
    }

    #[test]
    fn an_unchanged_fetch_can_return_no_body() {
        let fetcher = FakeFetcher::new();
        fetcher.insert_etag("https://example.test/m.json", "\"abc\"");
        let fetched = fetcher
            .fetch("https://example.test/m.json", Some("\"abc\""))
            .unwrap();
        assert!(fetched.body.is_none());
        assert_eq!(fetched.etag.as_deref(), Some("\"abc\""));
    }

    #[test]
    fn fraction_without_bytes_uses_file_count() {
        let progress = DownloadProgress {
            total_files: 4,
            done_files: 2,
            ..DownloadProgress::default()
        };
        assert_eq!(progress.fraction(), 0.0);
        let done = DownloadProgress {
            total_files: 4,
            done_files: 4,
            ..DownloadProgress::default()
        };
        assert_eq!(done.fraction(), 1.0);
    }
}
