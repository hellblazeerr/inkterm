//! Comic layout, decoded page cache and background prefetching.

use super::{Content, Page, Reader, books, portrait};
use anyhow::Result;
use std::{rc::Rc, sync::mpsc};

impl Reader {
    pub fn width_mode(&self) -> bool {
        self.columns == 1
            && self.image.as_ref().is_some_and(|img| {
                self.fit_width.unwrap_or_else(|| {
                    self.comic.as_ref().is_some_and(|c| !c.pairing) && portrait(img)
                })
            })
    }

    pub fn pairing(&self) -> bool {
        self.comic.as_ref().map_or(self.columns == 2, |c| c.pairing)
    }

    pub fn page_columns(&mut self, available: u16) -> usize {
        let pair = self.spread && available >= 65;
        if self.comic.is_none() {
            return if pair { 2 } else { 1 };
        }
        let columns = if pair
            && self.pos + 1 < self.len()
            && self.image.as_ref().is_some_and(|img| portrait(img))
            && self.right_image().is_ok_and(|img| portrait(img))
        {
            2
        } else {
            1
        };
        let comic = self.comic.as_mut().unwrap();
        comic.pairing = pair;
        if pair {
            comic.previous.insert(self.pos + columns, self.pos);
        }
        columns
    }

    pub(super) fn previous_spread(&mut self, end: usize) -> usize {
        if let Some(&start) = self.comic.as_ref().and_then(|c| c.previous.get(&end)) {
            return start;
        }
        // A direct page jump or resume may have no layout history yet.
        if end >= 2
            && matches!(self.content, Content::Pages(_))
            && self.cached_page(end - 1).is_ok_and(|img| portrait(&img))
            && self.cached_page(end - 2).is_ok_and(|img| portrait(&img))
        {
            return end - 2;
        }
        end.saturating_sub(1)
    }

    fn load_page(&self, n: usize) -> Result<Page> {
        let Content::Pages(names) = &self.content else {
            unreachable!()
        };
        books::page(&self.path, &names[n], 1800).map(|img| Page::prepare(img, self.local_kitty))
    }

    pub(super) fn cached_page(&mut self, n: usize) -> Result<Rc<Page>> {
        if let Some(img) = self.pages.get(&n) {
            self.page_order.retain(|&i| i != n);
            self.page_order.push_back(n);
            return Ok(img.clone());
        }
        let img = match self.pending.remove(&n) {
            Some(rx) => rx.recv().unwrap_or_else(|_| self.load_page(n))?,
            None => self.load_page(n)?,
        };
        let img = Rc::new(img);
        self.pages.insert(n, img.clone());
        self.page_order.push_back(n);
        // Keep two complete spreads, but don't retain a stack of oversized scans.
        while self.page_order.len() > 4
            || (self.page_order.len() > 1
                && self.pages.values().map(|p| p.bytes()).sum::<usize>() > 128 << 20)
        {
            if let Some(old) = self.page_order.pop_front() {
                self.pages.remove(&old);
            }
        }
        Ok(img)
    }

    pub(super) fn prefetch(&mut self, n: usize) {
        if n >= self.len() || self.pages.contains_key(&n) || self.pending.contains_key(&n) {
            return;
        }
        let Content::Pages(names) = &self.content else {
            return;
        };
        // A jump can discard the receiver while its decoder is still busy.
        // Count those workers too, so rapid navigation cannot spawn a backlog.
        self.workers.retain(|w| !w.is_finished());
        if self.workers.len() >= 2 {
            return;
        }
        let (path, name) = (self.path.clone(), names[n].clone());
        let local = self.local_kitty;
        let (tx, rx) = mpsc::channel();
        self.pending.insert(n, rx);
        self.workers.push(std::thread::spawn(move || {
            let _ = tx.send(books::page(&path, &name, 1800).map(|img| Page::prepare(img, local)));
        }));
    }

    pub(super) fn prefetch_neighbors(&mut self) {
        let ahead = if self.comic.as_ref().is_some_and(|c| !c.pairing) {
            1
        } else {
            2
        };
        let range = if self.comic.as_ref().is_some_and(|c| c.backwards) {
            self.pos.saturating_sub(ahead)..self.pos
        } else {
            let base = self.pos + self.columns;
            base..base + ahead
        };
        self.pending.retain(|&n, _| range.contains(&n));
        for n in range {
            self.prefetch(n);
        }
    }

    pub fn right_image(&mut self) -> Result<&Rc<Page>, &anyhow::Error> {
        if self.second.is_none() {
            self.second = Some(self.cached_page(self.pos + 1));
        }
        self.second.as_ref().unwrap().as_ref()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Let in-flight transfer files be cleaned up before the process exits.
        self.pending.clear();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
