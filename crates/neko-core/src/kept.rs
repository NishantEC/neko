//! The last two approved copies of a folder plugin's files (docs/knowledge/plugins.md, "Go back"). When the person approves a
//! version, Neko keeps a copy of exactly what was approved beside its store: `plugin-approved/<id>/current`. The version approved
//! before it moves to `previous`. "Go back to the version you approved before" puts `previous` back in the plugin's folder and swaps
//! the two, so nothing the person had is lost and going back twice is going forward.
//!
//! A copy is the manifest file and the files it lists, nothing else, and is checked against the digest before it is trusted. Removing
//! the plugin removes both copies.

use std::path::{Path, PathBuf};

use neko_protocol::plugins::{MANIFEST_FILE, Manifest};

use crate::plugins::{ReadError, read_listed, read_manifest};

/// The folder beside the store that holds the copies.
pub const DIR: &str = "plugin-approved";
const META: &str = ".neko-kept.json";

fn root(data: &Path, id: &str) -> PathBuf {
    data.join(DIR).join(id)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Meta {
    digest: String,
    version: String,
}

fn meta_of(dir: &Path) -> Option<Meta> {
    serde_json::from_slice(&std::fs::read(dir.join(META)).ok()?).ok()
}

/// The digest approved last, as kept.
pub fn current_digest(data: &Path, id: &str) -> Option<String> {
    meta_of(&root(data, id).join("current")).map(|m| m.digest)
}

/// The version text and digest of the copy kept from the approval before the last one.
pub fn previous(data: &Path, id: &str) -> Option<(String, String)> {
    meta_of(&root(data, id).join("previous")).map(|m| (m.version, m.digest))
}

/// What a copy of `folder` holds, written into `into`: the manifest file and each listed file, read the way a run reads them.
fn copy_out(folder: &Path, manifest: &Manifest, into: &Path) -> Result<(), String> {
    let real = folder.canonicalize().map_err(|e| format!("The folder cannot be read: {e}."))?;
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    std::fs::copy(real.join(MANIFEST_FILE), into.join(MANIFEST_FILE)).map_err(|e| e.to_string())?;
    for f in &manifest.files {
        let bytes = read_listed(&real, &f.path)?;
        let dest = into.join(&f.path);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&dest, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Whether `dir` holds what `digest` approved for the plugin of `folder`.
fn holds(dir: &Path, folder: &str, digest: &str) -> bool {
    match read_manifest(&dir.join(MANIFEST_FILE)) {
        Ok(m) => m.digest(Some(folder)) == digest,
        Err(ReadError::Missing | ReadError::Bad(_)) => false,
    }
}

/// Keeps the copy of what was just approved. Best effort: a copy that cannot be made, or that is no longer what was approved (the
/// folder changed in that moment), is not kept, and the approval stands. The version kept before moves to `previous`.
pub fn keep(data: &Path, id: &str, folder: &str, manifest: &Manifest, digest: &str) {
    let base = root(data, id);
    if current_digest(data, id).as_deref() == Some(digest) {
        return;
    }
    let fresh = base.join("incoming");
    let _ = std::fs::remove_dir_all(&fresh);
    if copy_out(Path::new(folder), manifest, &fresh).is_err() || !holds(&fresh, folder, digest) {
        let _ = std::fs::remove_dir_all(&fresh);
        return;
    }
    let meta = Meta { digest: digest.to_owned(), version: manifest.version.clone() };
    if std::fs::write(fresh.join(META), serde_json::to_vec(&meta).unwrap_or_default()).is_err() {
        let _ = std::fs::remove_dir_all(&fresh);
        return;
    }
    let (current, before) = (base.join("current"), base.join("previous"));
    if current.exists() {
        let _ = std::fs::remove_dir_all(&before);
        let _ = std::fs::rename(&current, &before);
    }
    let _ = std::fs::rename(&fresh, &current);
}

/// Puts the `previous` copy into `folder` and swaps the two. Returns the manifest that is now in the folder (read back from the
/// kept copy, which was checked against its digest). On a failure the folder is put back from `current`.
pub fn go_back(data: &Path, id: &str, folder: &str, now: &Manifest) -> Result<Manifest, String> {
    let base = root(data, id);
    let (current, before) = (base.join("current"), base.join("previous"));
    let Some(old) = meta_of(&before) else { return Err("No earlier version is kept.".into()) };
    if !holds(&before, folder, &old.digest) {
        return Err("The kept copy of the earlier version is damaged, so Neko will not use it.".into());
    }
    let real = Path::new(folder).canonicalize().map_err(|e| format!("The folder cannot be read: {e}."))?;
    let old_manifest = read_manifest(&before.join(MANIFEST_FILE)).map_err(|_| "The kept copy cannot be read.".to_owned())?;
    let put = |from: &Path, m: &Manifest| -> Result<(), String> {
        let mut paths: Vec<&str> = m.files.iter().map(|f| f.path.as_str()).collect();
        paths.push(MANIFEST_FILE);
        for rel in paths {
            let dest = real.join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                if !parent.canonicalize().map_err(|e| e.to_string())?.starts_with(&real) {
                    return Err(format!("{rel} would land outside the folder."));
                }
            }
            // A link in the way is replaced, never written through.
            if std::fs::symlink_metadata(&dest).is_ok() {
                std::fs::remove_file(&dest).map_err(|e| e.to_string())?;
            }
            std::fs::copy(from.join(rel), &dest).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    if let Err(e) = put(&before, &old_manifest) {
        let _ = put(&current, now);
        return Err(format!("Neko could not put the files back: {e} The folder was left as it was."));
    }
    // The two copies change places.
    let spare = base.join("swap");
    let _ = std::fs::remove_dir_all(&spare);
    if std::fs::rename(&current, &spare).is_ok() {
        let _ = std::fs::rename(&before, &current);
        let _ = std::fs::rename(&spare, &before);
    }
    Ok(old_manifest)
}

/// Both copies go.
pub fn forget(data: &Path, id: &str) {
    let _ = std::fs::remove_dir_all(root(data, id));
}

/// Whether anything is kept for the plugin.
pub fn any(data: &Path, id: &str) -> bool {
    root(data, id).exists()
}
