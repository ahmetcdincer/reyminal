//! Git bilgisi — ayrı işlem başlatmadan, doğrudan `.git` dosyalarından okunur.
//! (Warp'ın 30 saniyede bir PowerShell + git çalıştırmasının tam tersi.)

use std::path::{Path, PathBuf};

/// Klasörün içinde bulunduğu deponun `.git` klasörünü bulur (worktree'lerde
/// `.git` bir dosyadır ve gerçek klasörü gösterir).
fn git_dir(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        let candidate = d.join(".git");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if candidate.is_file() {
            let text = std::fs::read_to_string(&candidate).ok()?;
            let target = text.trim().strip_prefix("gitdir:")?.trim();
            let path = PathBuf::from(target);
            return Some(if path.is_absolute() { path } else { d.join(path) });
        }
        dir = d.parent();
    }
    None
}

/// Etkin dalın adı; dal dışındaysa (detached HEAD) kısa commit kimliği.
pub fn branch(dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir(dir)?.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref: ") {
        Some(r) => Some(r.strip_prefix("refs/heads/").unwrap_or(r).to_string()),
        None => Some(head.chars().take(7).collect()),
    }
}
