use crate::steve::Method;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: String,
    #[serde(default)]
    author: String,
    sounds: BTreeMap<String, String>,
}
#[derive(Debug)]
pub struct Pack {
    pub name: String,
    pub method: Option<Method>,
    files: BTreeMap<String, PathBuf>,
}
fn relative(p: &Path) -> Result<()> {
    ensure!(
        !p.as_os_str().is_empty() && p.components().all(|c| {
            matches!(c, Component::Normal(name) if !name.to_string_lossy().contains([':', '\\']))
        }),
        "Unsafe sound path {}",
        p.display()
    );
    Ok(())
}
impl Pack {
    pub fn load(dir: &Path) -> Result<Self> {
        ensure!(dir.is_dir() && !dir.is_symlink(), "Invalid pack folder");
        let mut files = BTreeMap::new();
        let manifest = dir.join("clock.json");
        if manifest.try_exists()? {
            ensure!(
                !manifest.is_symlink() && manifest.metadata()?.len() < 1024 * 1024,
                "Invalid manifest"
            );
            let m: Manifest = serde_json::from_slice(&fs::read(manifest)?)?;
            ensure!(
                !m.name.trim().is_empty() && !m.version.trim().is_empty() && !m.sounds.is_empty(),
                "Expected name, version and sounds"
            );
            let root = dir.canonicalize()?;
            for (id, file) in m.sounds {
                let file = PathBuf::from(file.replace('\\', "/"));
                relative(&file)?;
                let path = dir.join(file);
                ensure!(
                    path.is_file() && path.canonicalize()?.starts_with(&root),
                    "Missing or unsafe clip {id}"
                );
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                ensure!(
                    matches!(ext.as_str(), "wav" | "ogg" | "flac" | "mp3"),
                    "Unsupported audio for {id}"
                );
                files.insert(id, path);
            }
            Ok(Self {
                name: format!("{} {} {}", m.name, m.version, m.author),
                files,
                method: None,
            })
        } else {
            for e in fs::read_dir(dir)? {
                let e = e?;
                let p = e.path();
                if !e.file_type()?.is_file()
                    || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                {
                    continue;
                }
                let id = p
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                ensure!(files.insert(id, p).is_none(), "Duplicate WAV name");
            }
            let method = Method::detect(|id| files.contains_key(id))?;
            Ok(Self {
                name: format!("Steve's Clock {method:?}"),
                files,
                method: Some(method),
            })
        }
    }
    pub fn has(&self, id: &str) -> bool {
        self.files.contains_key(id)
    }
    pub fn resolve(&self, id: &str) -> Result<PathBuf> {
        let key = if id == "ambient_tock" && !self.has(id) {
            "ambient_tick"
        } else {
            id
        };
        self.files
            .get(key)
            .cloned()
            .with_context(|| format!("{} has no {key} clip", self.name))
    }
}
pub type Catalog = BTreeMap<String, Pack>;
// Resolve scheduled cues independently. Recorded speech still validates its
// whole sequence before playback, so missing words cannot change the time.
pub fn cues(all: &Catalog, selected: &str, ids: &[&str]) -> (Vec<PathBuf>, Vec<String>) {
    let mut files = vec![];
    let mut warnings = std::collections::BTreeSet::new();
    for id in ids {
        let chosen = all
            .get(selected)
            .and_then(|p| p.files.get(*id))
            .filter(|p| p.is_file());
        if let Some(path) = chosen {
            files.push(path.clone());
        } else if (*id != "tick" || !all.contains_key(selected))
            && let Some(path) = all
                .get("default")
                .and_then(|p| p.files.get(*id))
                .filter(|p| p.is_file())
        {
            files.push(path.clone());
            warnings.insert(format!("{selected}: using default {id}"));
        } else {
            warnings.insert(format!("{selected}: skipping missing {id}"));
        }
    }
    (files, warnings.into_iter().collect())
}
pub fn scan(bundled: &Path, user: &Path) -> (Catalog, Vec<String>) {
    let mut all = Catalog::new();
    let mut errors = vec![];
    for root in [bundled, user] {
        if !root.exists() {
            continue;
        }
        let folders = match fs::read_dir(root) {
            Ok(f) => f,
            Err(e) => {
                errors.push(e.to_string());
                continue;
            }
        };
        for entry in folders.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().into_owned();
            if id.starts_with('.') {
                continue;
            }
            if all.contains_key(&id) {
                errors.push(format!("Duplicate pack {id}"));
                continue;
            }
            match Pack::load(&dir) {
                Ok(p) => {
                    all.insert(id, p);
                }
                Err(e) => errors.push(format!("{id}: {e}")),
            }
        }
    }
    (all, errors)
}
pub fn import(source: &Path, user: &Path, all: &Catalog) -> Result<String> {
    let id = source
        .file_name()
        .and_then(|s| s.to_str())
        .context("Select a named folder")?;
    ensure!(
        !id.starts_with('.') && !all.contains_key(id) && !user.join(id).try_exists()?,
        "Choose a new, unique folder name"
    );
    let pack = Pack::load(source)?;
    fs::create_dir_all(user)?;
    let temp = tempfile::tempdir_in(user)?;
    let mut total = 0;
    let manifest = source.join("clock.json");
    for path in pack
        .files
        .values()
        .chain(manifest.is_file().then_some(&manifest))
    {
        let dest = temp.path().join(path.strip_prefix(source)?);
        if dest.exists() {
            continue;
        }
        total += path.metadata()?.len();
        if total > 512 * 1024 * 1024 {
            bail!("Pack exceeds 512 MiB")
        }
        fs::create_dir_all(dest.parent().context("Invalid destination")?)?;
        fs::copy(path, &dest)?;
        if path != &manifest {
            rodio::Decoder::try_from(fs::File::open(&dest)?)
                .with_context(|| format!("Cannot decode {}", path.display()))?;
        }
    }
    Pack::load(temp.path())?;
    fs::rename(temp.path(), user.join(id))?;
    Ok(id.into())
}
pub fn import_zip(file: &Path, user: &Path, all: &Catalog) -> Result<String> {
    use std::io::Read;
    const LIMIT: u64 = 512 * 1024 * 1024;
    let mut archive = zip::ZipArchive::new(fs::File::open(file)?)?;
    ensure!(archive.len() <= 2048, "Too many files in ZIP");
    let temp = tempfile::tempdir()?;
    let root = temp
        .path()
        .join(file.file_stem().context("Invalid ZIP name")?);
    let mut budget = LIMIT;
    let mut manifest = None;
    let mut voice_dirs = std::collections::BTreeSet::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let name = entry.enclosed_name().context("Unsafe ZIP path")?;
        relative(&name)?;
        ensure!(!entry.is_symlink(), "ZIP links are not supported");
        if entry.is_dir() {
            continue;
        }
        ensure!(entry.size() <= budget, "ZIP exceeds 512 MiB");
        let path = root.join(name);
        let dir = path.parent().context("Invalid archive entry")?;
        if path.file_name().is_some_and(|n| n == "clock.json") {
            ensure!(
                manifest.replace(dir.to_owned()).is_none(),
                "Import one pack per ZIP"
            );
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            voice_dirs.insert(dir.to_owned());
        }
        fs::create_dir_all(dir)?;
        let mut dest = fs::File::create_new(path)?;
        let bytes = std::io::copy(&mut entry.take(budget + 1), &mut dest)?;
        budget = budget.checked_sub(bytes).context("ZIP exceeds 512 MiB")?;
    }
    ensure!(
        if let Some(dir) = &manifest {
            voice_dirs.iter().all(|p| p.starts_with(dir))
        } else {
            voice_dirs.len() <= 1
        },
        "ZIP contains multiple packs. Import one folder at a time"
    );
    let folder = manifest
        .or_else(|| voice_dirs.pop_first())
        .context("Missing clock.json or voice WAV files")?;
    import(&folder, user, all)
}

// Keep the original folder recoverable, and never touch the bundled assets.
pub fn archive(user: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', ':']),
        "Invalid pack identifier"
    );
    let source = user.join(id);
    ensure!(
        source.is_dir() && !source.is_symlink(),
        "Only installed user packs can be removed"
    );
    let archive = user.join(".removed");
    fs::create_dir_all(&archive)?;
    ensure!(!archive.is_symlink(), "Unsafe archive location");
    let dest = archive.join(format!("{}-{id}", chrono::Utc::now().timestamp_millis()));
    ensure!(!dest.try_exists()?, "Archive already exists");
    fs::rename(source, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled() {
        let d = tempfile::tempdir().unwrap();
        let root = Path::new("src/accessiclock/clocks");
        let (packs, errors) = scan(root, d.path());
        assert!(errors.is_empty());
        for id in ["default", "digital", "westminster"] {
            assert!(packs[id].resolve("tick").is_ok());
            assert!(packs[id].resolve("ambient_tick").is_err());
            import(&root.join(id), d.path(), &Catalog::new()).unwrap();
            assert!(import(&root.join(id), d.path(), &Catalog::new()).is_err());
        }
    }
    #[test]
    fn traversal_and_tock() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("pack");
        fs::create_dir(&dir).unwrap();
        for file in ["../evil.wav", "tick.wav"] {
            fs::write(dir.join(file), []).unwrap();
            let m = serde_json::json!({"name":"a","version":"1","sounds":{"ambient_tick":file}});
            fs::write(dir.join("clock.json"), m.to_string()).unwrap();
            let p = Pack::load(&dir);
            if file.starts_with('.') {
                assert!(p.is_err())
            } else {
                assert_eq!(p.unwrap().resolve("ambient_tock").unwrap(), dir.join(file))
            }
        }
    }
    #[test]
    fn safe_native_separators() {
        assert!(relative(&Path::new("folder").join("test.wav")).is_ok());
        for invalid in [
            "",
            "../file",
            "/absolute",
            "C:/file",
            "folder/../clip",
            r"..\file",
            "a.wav:stream",
        ] {
            assert!(relative(Path::new(invalid)).is_err(), "{invalid}");
        }
    }
    #[test]
    fn zip_import_and_recoverable_removal() -> Result<()> {
        use std::io::Write;
        let d = tempfile::tempdir()?;
        let user = d.path().join("clocks");
        for name in ["set/cuckoo.wav", "../bad.wav"] {
            let file = d.path().join("voice.zip");
            let mut z = zip::ZipWriter::new(fs::File::create(&file)?);
            z.start_file(name, zip::write::SimpleFileOptions::default())?;
            z.write_all(include_bytes!("accessiclock/clocks/default/startup.wav"))?;
            z.finish()?;
            let result = import_zip(&file, &user, &Catalog::new());
            if name.starts_with('.') {
                assert!(result.is_err())
            } else {
                assert_eq!(result?, "set");
                assert!(archive(&user, "../set").is_err());
                assert!(archive(&user, "set")?.join("cuckoo.wav").exists());
                assert!(!user.join("set").exists());
            }
        }
        Ok(())
    }
    #[test]
    fn missing_tick_never_cancels_chime_and_missing_pack_keeps_alarm() {
        let root = Path::new("src/accessiclock/clocks");
        let mut all = Catalog::new();
        all.insert("default".into(), Pack::load(&root.join("default")).unwrap());
        let mut partial = Pack::load(&root.join("digital")).unwrap();
        partial.files.remove("tick");
        partial.files.remove("alarm");
        all.insert("partial".into(), partial);
        let (files, warnings) = cues(&all, "partial", &["tick", "hour", "hour"]);
        assert_eq!(files, vec![root.join("digital/hour.wav"); 2]);
        assert_eq!(warnings.len(), 1);
        for id in ["partial", "removed"] {
            assert_eq!(
                cues(&all, id, &["alarm"]).0,
                [root.join("default/startup.wav")]
            );
        }
        assert_eq!(
            cues(&all, "removed", &["hour"]).0,
            [root.join("default/hour.wav")]
        );
    }
    #[test]
    fn multiple_voice_folders_require_explicit_selection() -> Result<()> {
        use std::io::Write;
        let d = tempfile::tempdir()?;
        let file = d.path().join("voices.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&file)?);
        for id in ["one", "two"] {
            zip.start_file(
                format!("{id}/cuckoo.wav"),
                zip::write::SimpleFileOptions::default(),
            )?;
            zip.write_all(include_bytes!("accessiclock/clocks/default/startup.wav"))?;
        }
        zip.finish()?;
        assert!(
            import_zip(&file, d.path(), &Catalog::new())
                .unwrap_err()
                .to_string()
                .contains("multiple packs")
        );
        Ok(())
    }
}
