use std::path::{Path, PathBuf};

pub fn data() -> PathBuf {
    if let Ok(executable) = std::env::current_exe() {
        if let Some(bin) = executable.parent().filter(|parent| parent.ends_with("bin")) {
            let installed = bin.join("../share/rooz");
            if installed.is_dir() || bin == Path::new("/usr/bin") {
                return installed;
            }
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}
