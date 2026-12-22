mod app;
mod books;
mod graphics;
mod online;
mod reader;

use anyhow::Result;

fn main() -> Result<()> {
    // glibc otherwise raises its mmap threshold after freeing a large scan,
    // leaving subsequent page buffers resident in worker heaps.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if std::env::var_os("MALLOC_MMAP_THRESHOLD_").is_none() {
        // SAFETY: valid positive threshold, set once before starting any threads.
        unsafe {
            libc::mallopt(libc::M_MMAP_THRESHOLD, 2 << 20);
        }
    }
    app::run()
}
