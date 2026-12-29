//! Reflow, page boundaries and source-based search highlighting.

use super::{Content, Reader, books};
use anyhow::Result;

impl Reader {
    pub fn layout(&mut self, width: usize, height: usize, columns: usize) {
        self.columns = columns;
        // Only now do we know if the current comic page is part of a spread.
        if self.comic.is_some() {
            self.prefetch_neighbors();
        }
        let resized =
            self.starts.is_empty() || self.width != width.clamp(1, 92) || self.height != height;
        self.height = height.max(1);
        if resized && self.image.is_none() {
            self.reflow(width, self.anchor);
            self.starts.clear();
            let mut used = 0;
            let breaks = matches!(books::ext(&self.path).as_str(), "epub" | "fb2" | "fb2.zip");
            for (i, (at, _)) in self.lines.iter().enumerate() {
                let rows = self.line_height(*at);
                if i == 0
                    || used + rows > self.height
                    || (breaks && self.chapters.binary_search_by_key(at, |c| c.0).is_ok())
                {
                    self.starts.push(i);
                    used = 0;
                }
                used += rows;
            }
            if self.starts.is_empty() {
                self.starts.push(0);
            }
        }
        let last = self.nav_len().saturating_sub(1);
        if let Some(i) = &mut self.sidebar {
            *i = (*i).min(last);
        }
        if !self.figures.is_empty() {
            let first = self.page_index();
            let start = self.lines[self.starts[first]].0;
            let end = self
                .starts
                .get(first + columns)
                .map_or(usize::MAX, |&i| self.lines[i].0);
            self.visible_art.retain(|at, _| (start..end).contains(at));
            for (&at, figure) in self.figures.range(start..end) {
                self.visible_art
                    .entry(at)
                    .or_insert_with(|| figure.load(&self.path).ok().map(std::sync::Arc::new));
            }
        }
    }

    pub fn line_height(&self, offset: usize) -> usize {
        self.figures.get(&offset).map_or(1, |figure| {
            let rows = (self.width as f64 / (2. * figure.aspect)).ceil() as usize;
            rows.max(2).min(self.height.saturating_sub(2).max(1))
        })
    }

    pub fn page_count(&self) -> usize {
        if self.image.is_some() {
            self.len()
        } else {
            self.starts.len().max(1)
        }
    }

    pub fn page_index(&self) -> usize {
        if self.image.is_some() {
            self.pos
        } else {
            self.starts
                .partition_point(|&s| s <= self.pos)
                .saturating_sub(1)
        }
    }

    pub fn page_lines(&self, page: usize) -> std::ops::Range<usize> {
        self.starts[page]
            ..self
                .starts
                .get(page + 1)
                .copied()
                .unwrap_or(self.lines.len())
    }

    pub fn line(&self, i: usize) -> (usize, &str) {
        let Content::Text(text) = &self.content else {
            unreachable!()
        };
        let (at, end) = self.lines[i];
        (at, &text[at..end])
    }

    pub fn highlights(
        &self,
        i: usize,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, bool)> + '_ {
        let (offset, end) = self.lines[i];
        let first = self.matches.partition_point(|m| m.end <= offset);
        self.matches[first..]
            .iter()
            .take_while(move |m| m.start < end)
            .enumerate()
            .map(move |(j, m)| {
                (
                    m.start.saturating_sub(offset)..m.end.min(end) - offset,
                    self.active == Some(first + j),
                )
            })
    }

    pub fn search_status(&self) -> Option<String> {
        (!self.matches.is_empty()).then(|| {
            format!(
                "{}/{}",
                self.active
                    .map_or_else(|| "–".into(), |i| (i + 1).to_string()),
                self.matches.len()
            )
        })
    }

    pub(super) fn reflow(&mut self, width: usize, offset: usize) {
        let Content::Text(text) = &self.content else {
            return;
        };
        let width = width.clamp(1, 92);
        if width == self.width {
            return;
        }
        self.width = width;
        self.lines.clear();
        let mut start = 0;
        let options = textwrap::Options::new(width)
            .word_separator(textwrap::WordSeparator::AsciiSpace)
            .word_splitter(textwrap::WordSplitter::NoHyphenation)
            .wrap_algorithm(textwrap::WrapAlgorithm::FirstFit);
        for raw in text.split_inclusive('\n') {
            let line = raw.trim_end_matches(['\n', '\r']);
            if line.len() <= width {
                self.lines
                    .push((start, start + line.trim_end_matches(' ').len()));
                start += raw.len();
                continue;
            }
            let mut used = 0;
            for part in textwrap::wrap(line, &options) {
                let at = used
                    + line[used..]
                        .find(part.as_ref())
                        .expect("unhyphenated lines are source slices");
                used = at + part.len();
                self.lines.push((start + at, start + used));
            }
            start += raw.len();
        }
        self.pos = self
            .lines
            .partition_point(|l| l.0 <= offset)
            .saturating_sub(1);
    }

    pub fn find(&mut self, q: String) -> Result<()> {
        self.active = None;
        self.matches.clear();
        if q.is_empty() {
            return Ok(());
        }
        let Content::Text(text) = &self.content else {
            return Ok(());
        };
        // Store source offsets, not screen coordinates: a phrase may span two pages.
        let pattern = regex::RegexBuilder::new(&regex::escape(&q))
            .case_insensitive(true)
            .build()?;
        self.matches = pattern.find_iter(text).map(|m| m.range()).collect();
        anyhow::ensure!(!self.matches.is_empty(), "No match for {q}");
        self.seek_match(false);
        Ok(())
    }

    pub(super) fn seek_match(&mut self, back: bool) {
        let count = self.matches.len();
        if count == 0 {
            return;
        }
        let i = match (self.active, back) {
            (Some(i), false) => (i + 1) % count,
            (Some(i), true) => (i + count - 1) % count,
            (None, false) => self.matches.partition_point(|m| m.start < self.anchor) % count,
            (None, true) => {
                (self.matches.partition_point(|m| m.start < self.anchor) + count - 1) % count
            }
        };
        self.active = Some(i);
        self.anchor = self.matches[i].start;
        self.pos = self
            .lines
            .partition_point(|l| l.0 <= self.anchor)
            .saturating_sub(1);
    }
}
