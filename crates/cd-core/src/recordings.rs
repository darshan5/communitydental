//! Recordings of visits on this computer. They are patient data: deleted once their note is saved, or after a day.
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const KEEP: Duration = Duration::from_secs(24 * 3600);
/// Shorter files hold no usable speech.
const MIN_BYTES: u64 = 44 + 32_000;

pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("CommunityDental").join("recordings")
}

/// The name ties a recording to its user and patient, so that one cut off by a crash is only ever offered to the
/// same user for the same patient.
pub fn create(folder: &Path, user_num: i64, pat_num: i64) -> io::Result<(PathBuf, File)> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("{user_num}_{pat_num}_{}.wav", uuid::Uuid::new_v4().simple()));
    let file = exclusive(OpenOptions::new().read(true).write(true).create_new(true)).open(&path)?;
    Ok((path, file))
}

pub fn find_unfinished(folder: &Path, user_num: i64, pat_num: i64) -> Option<PathBuf> {
    let prefix = format!("{user_num}_{pat_num}_");
    let mut found: Vec<(SystemTime, PathBuf)> = wav_files(folder)
        .filter(|(_, path, size)| *size > MIN_BYTES && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&prefix)))
        .filter(|(_, path, _)| exclusive(OpenOptions::new().read(true)).open(path).is_ok()) // else still being recorded
        .map(|(time, path, _)| (time, path))
        .collect();
    found.sort();
    found.pop().map(|x| x.1)
}

pub fn delete_old(folder: &Path, now: SystemTime) {
    for (time, path, _) in wav_files(folder) {
        if now.duration_since(time).is_ok_and(|age| age > KEEP) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn wav_files(folder: &Path) -> impl Iterator<Item = (SystemTime, PathBuf, u64)> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| {
        let meta = e.metadata().ok()?;
        (e.path().extension()? == "wav").then_some((meta.modified().ok()?, e.path(), meta.len()))
    })
}

fn exclusive(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(options, 0);
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unfinished_and_old() {
        let dir = std::env::temp_dir().join(format!("cd-rec-{}", uuid::Uuid::new_v4()));
        let (path, file) = create(&dir, 1, 22).unwrap();
        file.set_len(MIN_BYTES + 1).unwrap();
        #[cfg(windows)]
        assert_eq!(find_unfinished(&dir, 1, 22), None, "in use");
        drop(file);
        assert_eq!(find_unfinished(&dir, 1, 22), Some(path.clone()));
        assert_eq!(find_unfinished(&dir, 1, 2), None, "another patient");
        assert_eq!(find_unfinished(&dir, 2, 22), None, "another user");
        delete_old(&dir, SystemTime::now());
        assert!(path.exists());
        delete_old(&dir, SystemTime::now() + KEEP + Duration::from_secs(60));
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }
}
