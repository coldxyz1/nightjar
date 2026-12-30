//! Downloads and unpacks Soloist. Nightjar never ships it, because only Spotify may.

use crate::{Error, Result, err, files, net};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zip::ZipArchive;

pub const WINDOWS_URL: &str =
    "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
const DOWNLOAD_MAX: u64 = 300 * 1024 * 1024;
const UNPACKED_MAX: u64 = 800 * 1024 * 1024;
const FILES_MAX: usize = 2000;

pub fn install(dir: &Path, progress: &dyn Fn(u64, Option<u64>)) -> Result<PathBuf> {
    if cfg!(all(
        windows,
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        install_from(WINDOWS_URL, "soloist.exe", dir, progress)
    } else {
        err("Nightjar can only play Spotify on Windows for now.")
    }
}

pub fn install_from(
    url: &str,
    program: &str,
    dir: &Path,
    progress: &dyn Fn(u64, Option<u64>),
) -> Result<PathBuf> {
    let disk = |_: io::Error| {
        Error("Nightjar couldn't save Spotify's player. Check that the disk isn't full.".into())
    };
    fs::create_dir_all(dir).map_err(disk)?;
    let work = WorkDir(dir.join(format!("new-{}", files::random_hex(8).map_err(disk)?)));
    let fresh = work.0.join("program");
    fs::create_dir_all(&fresh).map_err(disk)?;

    let archive = work.0.join("download.zip");
    download(url, &archive, progress)?;
    let inside = unpack(&archive, &fresh, program)?;

    let current = dir.join("program");
    let old = work.0.join("old");
    if current.exists() {
        // Windows doesn't move programs that are running.
        fs::rename(&current, &old).map_err(|_| {
            Error("Spotify's player is still running. Restart Nightjar and try again.".into())
        })?;
    }
    if let Err(e) = fs::rename(&fresh, &current) {
        let _ = fs::rename(&old, &current);
        return Err(disk(e));
    }
    Ok(current.join(inside))
}

/// Where the program is after `install`.
pub fn installed(dir: &Path) -> Option<PathBuf> {
    find(
        &dir.join("program"),
        if cfg!(windows) {
            "soloist.exe"
        } else {
            "soloist"
        },
        4,
    )
}

/// The one closest to the top, as in `unpack`.
fn find(dir: &Path, program: &str, depth: usize) -> Option<PathBuf> {
    let mut folders = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            folders.push(path);
        } else if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(program)
        {
            return Some(path);
        }
    }
    folders.sort();
    let deeper = depth.checked_sub(1)?;
    folders.iter().find_map(|f| find(f, program, deeper))
}

/// Deletes everything that's left in it at the end, also after an error.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn download(url: &str, to: &Path, progress: &dyn Fn(u64, Option<u64>)) -> Result<()> {
    let response = net::agent()
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .build()
        .call()
        .map_err(|e| net::unreachable("Spotify", &e))?;
    if response.status().as_u16() != 200 {
        return err(format!(
            "Spotify didn't send its player (error {}). Try again later.",
            response.status().as_u16()
        ));
    }
    let mut body = response.into_body();
    let total = body.content_length();
    if total.is_some_and(|size| size > DOWNLOAD_MAX) {
        return err("Spotify sent a file that's too big. Try again later.");
    }
    let full =
        |_| Error("Nightjar couldn't save the download. Check that the disk isn't full.".into());
    let mut file = File::create(to).map_err(full)?;
    let mut reader = body.as_reader();
    let mut buffer = vec![0; 64 * 1024];
    let mut done = 0;
    progress(0, total);
    loop {
        let read = reader.read(&mut buffer).map_err(|_| {
            Error("The download stopped. Check your internet connection and try again.".into())
        })?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > DOWNLOAD_MAX {
            return err("Spotify sent a file that's too big. Try again later.");
        }
        file.write_all(&buffer[..read]).map_err(full)?;
        progress(done, total);
    }
    if total.is_some_and(|size| size != done) {
        return err("The download stopped. Check your internet connection and try again.");
    }
    Ok(())
}

/// Unpacks into the empty folder `to` and returns where `program` is inside it.
fn unpack(archive: &Path, to: &Path, program: &str) -> Result<PathBuf> {
    let damaged = || Error("The download from Spotify is damaged. Try again later.".into());
    let file = File::open(archive).map_err(|_| damaged())?;
    let mut zip = ZipArchive::new(file).map_err(|_| damaged())?;
    if zip.len() > FILES_MAX {
        return Err(damaged());
    }
    let mut found: Option<PathBuf> = None;
    let mut left = UNPACKED_MAX;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|_| damaged())?;
        let name = entry.name().map_err(|_| damaged())?.into_owned();
        let path = safe_path(&name)
            .filter(|_| !entry.is_symlink())
            .ok_or_else(damaged)?;
        let target = to.join(&path);
        if entry.is_dir() || name.ends_with(['/', '\\']) {
            fs::create_dir_all(&target).map_err(|_| damaged())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|_| damaged())?;
        }
        let mut out = File::create_new(&target).map_err(|_| damaged())?;
        // Counts what comes out, because the sizes in the archive can lie.
        let written =
            io::copy(&mut entry.by_ref().take(left + 1), &mut out).map_err(|_| damaged())?;
        left = left.checked_sub(written).ok_or_else(damaged)?;
        #[cfg(unix)]
        if path.ends_with(program) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
        }
        let is_program = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(program));
        let depth = |p: &PathBuf| p.components().count();
        if is_program && found.as_ref().is_none_or(|best| depth(&path) < depth(best)) {
            found = Some(path);
        }
    }
    found.ok_or_else(damaged)
}

/// `None` for names that would end up outside the folder, on any system.
fn safe_path(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    if name.starts_with(['/', '\\']) {
        return None;
    }
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => {}
            _ if part.contains([':', '\0']) || part.trim_end_matches(['.', ' ']).is_empty() => {
                return None;
            }
            _ => path.push(part),
        }
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server, TempDir};
    use std::cell::RefCell;
    use std::io::Cursor;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn try_install(dir: &Path, reply: impl Fn() -> Reply + Send + 'static) -> Result<PathBuf> {
        let server = Server::start(move |_| reply());
        install_from(&server.url("/soloist.zip"), "soloist.exe", dir, &|_, _| ())
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn installs_and_replaces() {
        let dir = TempDir::new();
        let data = vec![9; 200_000];
        let first = zip_of(&[
            ("soloist/bin/soloist.exe", &data),
            ("soloist/readme.txt", b"hi"),
        ]);
        let size = first.len() as u64;
        let server = Server::start(move |_| Reply::new(200, first.clone()));
        let steps = RefCell::new(Vec::new());
        let exe = install_from(
            &server.url("/x.zip"),
            "soloist.exe",
            dir.path(),
            &|done, total| {
                steps.borrow_mut().push((done, total));
            },
        )
        .unwrap();
        assert_eq!(fs::read(&exe).unwrap(), data);
        assert_eq!(
            find(&dir.path().join("program"), "soloist.exe", 4),
            Some(exe)
        );
        assert_eq!(steps.borrow().first(), Some(&(0, Some(size))));
        assert_eq!(steps.borrow().last(), Some(&(size, Some(size))));

        let second = zip_of(&[("soloist.exe", b"new")]);
        let exe = try_install(dir.path(), move || Reply::new(200, second.clone())).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(names(dir.path()), ["program"]);
        assert_eq!(names(&dir.path().join("program")), ["soloist.exe"]);
    }

    #[test]
    fn bad_downloads_keep_the_old_version() {
        let dir = TempDir::new();
        let good = zip_of(&[("soloist.exe", b"good")]);
        let exe = try_install(dir.path(), move || Reply::new(200, good.clone())).unwrap();
        for name in [
            "../evil.exe",
            "a/../../evil.exe",
            "/evil.exe",
            "..\\evil.exe",
            "C:\\evil.exe",
            "a/.. /x",
        ] {
            let bad = zip_of(&[("soloist.exe", b"bad"), (name, b"bad")]);
            let result = try_install(dir.path(), move || Reply::new(200, bad.clone()));
            assert!(result.unwrap_err().0.contains("damaged"), "{name}");
        }
        let empty = zip_of(&[("readme.txt", b"")]);
        assert!(try_install(dir.path(), move || Reply::new(200, empty.clone())).is_err());
        assert!(try_install(dir.path(), || Reply::new(200, "not a zip")).is_err());
        assert!(
            try_install(dir.path(), || Reply::new(404, ""))
                .unwrap_err()
                .0
                .contains("404")
        );
        assert_eq!(fs::read(&exe).unwrap(), b"good");
        assert_eq!(names(dir.path()), ["program"]);
        assert!(!dir.path().parent().unwrap().join("evil.exe").exists());
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_soloist_download() {
        let dir = TempDir::new();
        let exe = install_from(WINDOWS_URL, "soloist.exe", dir.path(), &|_, _| ()).unwrap();
        assert!(fs::metadata(&exe).unwrap().len() > 100_000);
        #[cfg(windows)]
        {
            assert_eq!(installed(dir.path()), Some(exe.clone()));
            let answer = std::process::Command::new(&exe)
                .arg("--version")
                .output()
                .unwrap();
            assert!(answer.status.success(), "{answer:?}");
            assert!(!answer.stdout.is_empty() || !answer.stderr.is_empty());
        }
    }
}
