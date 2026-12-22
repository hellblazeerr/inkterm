//! Storage for image pages shared by the reader cache and renderer.

use image::{DynamicImage, GenericImageView};
use std::{io::Write, sync::Arc};

pub enum Page {
    Pixels(Arc<DynamicImage>),
    File {
        path: tempfile::TempPath,
        size: (u32, u32),
    },
}

impl Page {
    // Prepare the transfer in the decoder thread. The cached file replaces the
    // pixel buffer rather than duplicating it for the lifetime of the page.
    pub fn prepare(img: DynamicImage, local: bool) -> Self {
        let size = img.dimensions();
        if local
            && u64::from(size.0) * u64::from(size.1) * 3 <= 40 << 20
            && let Ok(mut file) = tempfile::NamedTempFile::new()
        {
            let rgb = img.into_rgb8();
            if file.write_all(rgb.as_raw()).is_ok() {
                return Self::File {
                    path: file.into_temp_path(),
                    size,
                };
            }
            return Self::Pixels(Arc::new(DynamicImage::ImageRgb8(rgb)));
        }
        Self::Pixels(Arc::new(img))
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Pixels(img) => img.dimensions(),
            Self::File { size, .. } => *size,
        }
    }

    pub fn bytes(&self) -> usize {
        match self {
            Self::Pixels(img) => img.as_bytes().len(),
            Self::File { size: (w, h), .. } => *w as usize * *h as usize * 3,
        }
    }
}
