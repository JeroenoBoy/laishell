//! Wallpaper thumbnails: decoded once, off the UI thread, and reused.
//!
//! Full-size wallpapers (often 4K PNGs) take tens of milliseconds each to decode. They used to be
//! decoded on the GTK main thread every time the grid was rebuilt (every filter keystroke). Now:
//!
//! 1. A small PNG is written to `$XDG_CACHE_HOME/laishell/thumbs` by worker threads, keyed by the
//!    source path, size and mtime (so edited files get a fresh thumbnail).
//! 2. Loaded thumbnails stay in an in-memory texture cache, so rebuilds are instant.
//! 3. Video-only wallpapers get a frame grabbed with `ffmpeg`, when it is installed.

use gtk4::gdk;
use gtk4::gdk_pixbuf::Pixbuf;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Thumbnail width in pixels (cards are 240px wide; 2x keeps them sharp on HiDPI).
const THUMB_WIDTH: i32 = 480;
const WORKERS: usize = 4;

thread_local! {
    /// Source path → decoded thumbnail. Lives on the GTK main thread only.
    static TEXTURES: RefCell<HashMap<PathBuf, gdk::Texture>> = RefCell::new(HashMap::new());
    /// Pictures waiting for a thumbnail that is being generated, by source path. An entry exists
    /// exactly while that source is queued, which also de-duplicates jobs.
    static WAITING: RefCell<HashMap<PathBuf, Vec<glib::WeakRef<gtk4::Picture>>>> =
        RefCell::new(HashMap::new());
    /// Job channel to the worker pool, started on first use.
    static JOBS: async_channel::Sender<PathBuf> = start_workers();
}

/// Shows `src`'s thumbnail on `pic`: immediately when cached, otherwise once a worker made it.
pub fn set_thumbnail(pic: &gtk4::Picture, src: &Path) {
    if let Some(tex) = TEXTURES.with(|t| t.borrow().get(src).cloned()) {
        pic.set_paintable(Some(&tex));
        return;
    }
    let first_waiter = WAITING.with(|w| {
        let mut w = w.borrow_mut();
        let entry = w.entry(src.to_path_buf()).or_default();
        entry.push(pic.downgrade());
        entry.len() == 1
    });
    if first_waiter {
        JOBS.with(|jobs| {
            let _ = jobs.send_blocking(src.to_path_buf());
        });
    }
}

/// Spawns the worker threads and the main-loop task that receives their results.
fn start_workers() -> async_channel::Sender<PathBuf> {
    let (job_tx, job_rx) = async_channel::unbounded::<PathBuf>();
    let (done_tx, done_rx) = async_channel::unbounded::<(PathBuf, Option<PathBuf>)>();
    for _ in 0..WORKERS {
        let job_rx = job_rx.clone();
        let done_tx = done_tx.clone();
        std::thread::spawn(move || {
            while let Ok(src) = job_rx.recv_blocking() {
                let thumb = ensure_thumbnail(&src);
                if done_tx.send_blocking((src, thumb)).is_err() {
                    break;
                }
            }
        });
    }
    glib::spawn_future_local(async move {
        while let Ok((src, thumb)) = done_rx.recv().await {
            deliver(&src, thumb.as_deref());
        }
    });
    job_tx
}

/// Main thread: load the finished thumbnail, cache it, and hand it to every waiting picture.
fn deliver(src: &Path, thumb: Option<&Path>) {
    let waiting = WAITING
        .with(|w| w.borrow_mut().remove(src))
        .unwrap_or_default();
    let Some(tex) = thumb.and_then(|t| gdk::Texture::from_filename(t).ok()) else {
        return;
    };
    TEXTURES.with(|t| t.borrow_mut().insert(src.to_path_buf(), tex.clone()));
    for weak in waiting {
        if let Some(pic) = weak.upgrade() {
            pic.set_paintable(Some(&tex));
        }
    }
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("laishell").join("thumbs")
}

/// Cache file for `src`, keyed by path + size + mtime so edits produce a new thumbnail.
fn thumb_path(src: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(src).ok()?;
    let mut h = DefaultHasher::new();
    src.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    THUMB_WIDTH.hash(&mut h);
    Some(cache_dir().join(format!("{:016x}.png", h.finish())))
}

fn is_video(src: &Path) -> bool {
    matches!(
        src.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("mp4" | "webm" | "mkv" | "mov")
    )
}

/// Worker thread: returns the cached thumbnail for `src`, creating it if needed.
fn ensure_thumbnail(src: &Path) -> Option<PathBuf> {
    let out = thumb_path(src)?;
    if out.is_file() {
        return Some(out);
    }
    std::fs::create_dir_all(out.parent()?).ok()?;
    // Write under a unique temp name first so a half-written file is never picked up.
    let tmp = out.with_extension(format!(
        "{}-{:?}.tmp.png",
        std::process::id(),
        std::thread::current().id()
    ));
    let ok = if is_video(src) {
        Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-ss", "1", "-i"])
            .arg(src)
            .args(["-frames:v", "1", "-vf", &format!("scale={THUMB_WIDTH}:-2")])
            .arg(&tmp)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    } else {
        Pixbuf::from_file_at_scale(src, THUMB_WIDTH, -1, true)
            .and_then(|pb| pb.savev(&tmp, "png", &[]))
            .is_ok()
    };
    if ok && std::fs::rename(&tmp, &out).is_ok() {
        Some(out)
    } else {
        let _ = std::fs::remove_file(&tmp);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_reuses_small_thumbnails() {
        let dir = std::env::temp_dir().join(format!("laishell-thumb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Only this test touches XDG_CACHE_HOME.
        std::env::set_var("XDG_CACHE_HOME", &dir);

        let src = dir.join("big.png");
        let pb = Pixbuf::new(gtk4::gdk_pixbuf::Colorspace::Rgb, false, 8, 1920, 1080).unwrap();
        pb.fill(0x3366ccff);
        pb.savev(&src, "png", &[]).unwrap();

        let thumb = ensure_thumbnail(&src).expect("thumbnail created");
        assert!(thumb.starts_with(dir.join("laishell/thumbs")));
        let small = Pixbuf::from_file(&thumb).unwrap();
        assert_eq!((small.width(), small.height()), (480, 270));
        assert_eq!(
            ensure_thumbnail(&src),
            Some(thumb),
            "second call reuses the cache"
        );

        // Video frames need ffmpeg; skip that half when it is not installed.
        let video = dir.join("clip.mp4");
        let made_video = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=1280x720:rate=10:duration=2",
            ])
            .arg(&video)
            .status()
            .is_ok_and(|s| s.success());
        if made_video {
            let vthumb = ensure_thumbnail(&video).expect("video thumbnail created");
            assert_eq!(Pixbuf::from_file(&vthumb).unwrap().width(), 480);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
