//! Cancellable curl transfers. Download bodies go directly to temporary files.

use super::{Action, Response, request};
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Seek},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub struct Job {
    pub activity: &'static str,
    pub started: Instant,
    cancelled: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<Result<Response>>>,
}

impl Job {
    pub fn start(action: Action, title: String, dir: PathBuf) -> Self {
        let activity = match &action {
            Action::ZSearch(query, _) if query.is_empty() => "Loading popular books",
            Action::Search(..) | Action::ZSearch(..) => "Searching",
            Action::Download(..) | Action::ZDownload { .. } => "Downloading",
            Action::CopySaved { .. } => "Saving",
            Action::Feed(_) | Action::Bridge | Action::ZLibrary | Action::Opds => "Loading catalog",
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let worker = thread::spawn(move || request(action, title, &dir, &flag));
        Self {
            activity,
            started: Instant::now(),
            cancelled,
            worker: Some(worker),
        }
    }

    pub fn poll(&mut self) -> Option<Result<Response>> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(
            self.worker
                .take()?
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Request failed"))),
        )
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.cancelled.store(true, Ordering::Relaxed);
            let _ = worker.join();
        }
    }
}

// Direct curl's output to a file so large books never pass through a Vec.
pub(super) fn fetch(
    url: &str,
    seconds: &str,
    file: &std::fs::File,
    limit: u64,
    cancelled: &AtomicBool,
) -> Result<()> {
    let mut errors = tempfile::tempfile()?;
    let mut child = Command::new("curl")
        .args([
            "-q",
            "-fsSL",
            "--compressed",
            "--globoff",
            "--proto",
            "=http,https",
            "--connect-timeout",
            "12",
            "--max-time",
            seconds,
            "--max-filesize",
            &limit.to_string(),
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()
        .context("Cannot start curl")?;
    loop {
        if cancelled.load(Ordering::Relaxed) || file.metadata()?.len() > limit {
            let _ = child.kill();
            child.wait()?;
            anyhow::bail!("Request cancelled or size limit exceeded");
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                errors.rewind()?;
                let mut message = Vec::new();
                errors.take(8192).read_to_end(&mut message)?;
                anyhow::bail!(
                    "curl {status}: {}",
                    String::from_utf8_lossy(&message).trim()
                );
            }
            ensure!(
                file.metadata()?.len() <= limit,
                "Transfer exceeds size limit"
            );
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
}
