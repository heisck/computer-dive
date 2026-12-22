//! Where things live on disk.
use std::path::PathBuf;

/// Private per-user runtime directory for the socket and shared frames.
pub fn runtime() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let d = base.join("computer-dive");
    let _ = std::fs::create_dir_all(&d);
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // Without XDG_RUNTIME_DIR this is in /tmp, where somebody else could have put it first.
    // SAFETY: only reads who we are.
    if !std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir() && m.uid() == unsafe { libc::geteuid() }) {
        eprintln!("dive: {} is not a folder of yours, so secrets can't be kept in it", d.display());
        std::process::exit(1);
    }
    let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    d
}

pub fn socket() -> PathBuf {
    std::env::var_os("DIVE_SOCK").map(PathBuf::from).unwrap_or_else(|| runtime().join("core.sock"))
}

pub fn data() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    let d = base.join("computer-dive");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Folder that holds `voice/`, `ui/` and `eyes/`: `DIVE_HOME`, or found upwards from the program.
pub fn repo() -> PathBuf {
    if let Some(d) = std::env::var_os("DIVE_HOME") {
        return d.into();
    }
    let exe = std::env::current_exe().unwrap_or_default();
    exe.ancestors().find(|d| d.join("eyes/dive_eyes.py").exists()).map(Into::into).unwrap_or_else(|| ".".into())
}
