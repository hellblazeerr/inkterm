//! One preview transfer at a time, independent of catalog and book requests.

use super::fetch;
use anyhow::{Result, ensure};
use image::{DynamicImage, ImageReader, Limits};
use std::{
    collections::VecDeque,
    io::{BufReader, Seek},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

type Thumbnail = Option<Arc<DynamicImage>>;

struct Pending {
    url: String,
    cancel: Arc<AtomicBool>,
    worker: thread::JoinHandle<Thumbnail>,
}

#[derive(Default)]
pub struct Covers {
    cache: VecDeque<(String, Thumbnail)>,
    pending: Option<Pending>,
}

impl Covers {
    pub fn select(&mut self, url: Option<&str>) -> Thumbnail {
        if let Some(job) = &self.pending
            && Some(job.url.as_str()) != url
        {
            job.cancel.store(true, Ordering::Relaxed);
        }
        let url = url?;
        if let Some((_, image)) = self.cache.iter().find(|(key, _)| key == url) {
            return image.clone();
        }
        if self.pending.is_some() {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let source = url.to_owned();
        self.pending = Some(Pending {
            url: url.into(),
            cancel,
            worker: thread::spawn(move || {
                // Skip transient selections during rapid scrolling.
                thread::sleep(Duration::from_millis(120));
                if flag.load(Ordering::Relaxed) {
                    return None;
                }
                load(&source, &flag).ok().map(Arc::new)
            }),
        });
        None
    }

    pub fn timeout(&self) -> Option<Duration> {
        self.pending.as_ref().map(|_| Duration::from_millis(50))
    }

    pub fn poll(&mut self) -> bool {
        if !self
            .pending
            .as_ref()
            .is_some_and(|p| p.worker.is_finished())
        {
            return false;
        }
        let job = self.pending.take().unwrap();
        let image = job.worker.join().unwrap_or_default();
        if !job.cancel.load(Ordering::Relaxed) {
            self.cache.push_front((job.url, image));
            self.cache.truncate(24);
        }
        true
    }
}

impl Drop for Covers {
    fn drop(&mut self) {
        if let Some(job) = self.pending.take() {
            job.cancel.store(true, Ordering::Relaxed);
            let _ = job.worker.join();
        }
    }
}

fn load(source: &str, cancel: &AtomicBool) -> Result<DynamicImage> {
    let url = url::Url::parse(source)?;
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && url.username().is_empty()
            && url.password().is_none(),
        "Invalid cover URL"
    );
    let mut file = tempfile::tempfile()?;
    fetch(url.as_str(), "8", &file, 5 << 20, cancel)?;
    file.rewind()?;
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 << 20);
    reader.limits(limits);
    Ok(reader.decode()?.thumbnail(320, 480))
}
