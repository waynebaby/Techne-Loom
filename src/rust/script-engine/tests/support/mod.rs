//! Parallel tests may start on the same clock tick. Each fixture must own
//! its directory exclusively before it can remove it during Drop.
use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

pub fn isolated_dir(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    loop {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("loom-{label}-{}-{seq}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => panic!("cannot create {path:?}: {err}"),
        }
    }
}
