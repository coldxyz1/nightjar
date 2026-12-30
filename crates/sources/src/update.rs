//! Keeps the app itself up to date from its releases on GitHub.

use crate::json::Json;
use crate::{Error, Result, err, files, net};
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const API: &str = "https://api.github.com/repos/coldxyz1/nightjar/releases?per_page=20";
const DOWNLOADS: &str = "https://github.com/coldxyz1/nightjar/releases/download/";
const PROGRAM: &str = "Nightjar.exe";
const MAX: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    url: String,
    sha256: String,
    size: u64,
}

/// The newest release after `current`. Only a beta is offered other betas.
pub fn check(current: &str) -> Result<Option<Release>> {
    let answer = net::get_json(API, &[])?;
    Ok(newest(&answer, current, DOWNLOADS))
}

fn newest(answer: &Value, current: &str, downloads: &str) -> Option<Release> {
    let current = Version::parse(current).ok()?;
    let releases = answer.as_array()?;
    releases
        .iter()
        .filter(|r| r.flag("/draft") != Some(true))
        .filter_map(|r| release(r, downloads))
        .filter(|r| r.version > current)
        .filter(|r| r.version.pre.is_empty() || !current.pre.is_empty())
        .max_by(|a, b| a.version.cmp(&b.version))
}

/// `None` also while the program is still being built, because it's added a little later.
fn release(r: &Value, downloads: &str) -> Option<Release> {
    let version = Version::parse(r.text("/tag_name").strip_prefix('v')?).ok()?;
    let file = r
        .list("/assets")
        .iter()
        .find(|a| a.text("/name") == PROGRAM && a.text("/state") == "uploaded")?;
    let url = file.text("/browser_download_url");
    let sha256 = file
        .text("/digest")
        .strip_prefix("sha256:")?
        .to_ascii_lowercase();
    let size = file.number("/size")? as u64;
    let good = url.starts_with(downloads)
        && sha256.len() == 64
        && sha256.bytes().all(|b| b.is_ascii_hexdigit())
        && (1..=MAX).contains(&size);
    good.then(|| Release {
        version,
        url: url.to_owned(),
        sha256,
        size,
    })
}

/// Downloads `release` and puts it in the place of `program`, which can be running: Windows lets a
/// running program be renamed. The new one is used from the next start.
///
/// `works` tries the new program out before anything is replaced.
pub fn install(
    release: &Release,
    program: &Path,
    works: &dyn Fn(&Path) -> bool,
    progress: &dyn Fn(u64, u64),
) -> Result<()> {
    let folder = |_: io::Error| {
        Error("Nightjar can't write to the folder it's in, so it can't update itself. Move it to another folder.".into())
    };
    let new = Leftover(beside(program, "new"));
    let mut file = File::create(&new.0).map_err(folder)?;
    download(release, &mut file, progress)?;
    file.sync_all().map_err(folder)?;
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&new.0, fs::Permissions::from_mode(0o755));
    }
    if !works(&new.0) {
        return err("The new version doesn't start on this computer, so Nightjar kept this one.");
    }
    let old = beside(program, "old");
    let _ = fs::remove_file(&old);
    fs::rename(program, &old).map_err(folder)?;
    if let Err(e) = fs::rename(&new.0, program) {
        let _ = fs::rename(&old, program);
        return Err(folder(e));
    }
    Ok(())
}

/// Deletes what an earlier update left behind. The old program can take a moment to close.
pub fn clean_up(program: &Path) {
    let old = beside(program, "old");
    for _ in 0..20 {
        if !old.exists() || fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// `Nightjar.exe` becomes `Nightjar.new.exe`.
fn beside(program: &Path, what: &str) -> PathBuf {
    program.with_extension(match program.extension() {
        Some(e) => format!("{what}.{}", e.to_string_lossy()),
        None => what.to_owned(),
    })
}

/// Deleted at the end if it's still there.
struct Leftover(PathBuf);

impl Drop for Leftover {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn download(release: &Release, to: &mut File, progress: &dyn Fn(u64, u64)) -> Result<()> {
    let response = net::agent()
        .get(&release.url)
        .config()
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .build()
        .call()
        .map_err(|e| net::unreachable("GitHub", &e))?;
    if response.status().as_u16() != 200 {
        return err(format!(
            "GitHub didn't send the new version (error {}).",
            response.status().as_u16()
        ));
    }
    let mut body = response.into_body();
    let mut reader = body.as_reader().take(release.size + 1);
    let mut buffer = vec![0; 64 * 1024];
    let (mut hash, mut done) = (Sha256::new(), 0);
    loop {
        let read = reader.read(&mut buffer).map_err(|_| {
            Error("The download stopped. Check your internet connection and try again.".into())
        })?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        to.write_all(&buffer[..read]).map_err(|_| {
            Error("Nightjar couldn't save the new version. Check that the disk isn't full.".into())
        })?;
        done += read as u64;
        progress(done, release.size);
    }
    if done != release.size || files::hex(&hash.finalize()) != release.sha256 {
        return err("The new version arrived damaged, so Nightjar kept this one.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server, TempDir};
    use serde_json::json;

    fn listed(tag: &str, base: &str, bytes: &[u8]) -> Value {
        json!({ "tag_name": tag, "draft": false, "assets": [
            { "name": "SHA256SUMS.txt", "state": "uploaded" },
            { "name": PROGRAM, "state": "uploaded", "size": bytes.len(),
              "digest": format!("sha256:{}", files::hex(&Sha256::digest(bytes))),
              "browser_download_url": format!("{base}{tag}/{PROGRAM}") },
        ]})
    }

    #[test]
    fn picks_the_newest_that_fits() {
        let r = |tag| listed(tag, DOWNLOADS, b"x");
        let pick = |list: Vec<Value>, current| {
            newest(&json!(list), current, DOWNLOADS).map(|r| r.version.to_string())
        };
        let all = || {
            vec![
                r("v1.0.0-beta.2"),
                r("v1.0.0-beta.10"),
                r("v1.0.0-beta.9"),
                r("nonsense"),
            ]
        };
        assert_eq!(
            pick(all(), "1.0.0-beta.2").as_deref(),
            Some("1.0.0-beta.10")
        );
        assert_eq!(pick(all(), "1.0.0-beta.10"), None);
        assert_eq!(pick(all(), "0.9.0"), None);
        let with = |tag| [all(), vec![r(tag)]].concat();
        assert_eq!(
            pick(with("v1.0.0"), "1.0.0-beta.10").as_deref(),
            Some("1.0.0")
        );
        assert_eq!(pick(with("v1.0.1"), "1.0.0").as_deref(), Some("1.0.1"));
        assert_eq!(pick(with("v1.1.0-beta.1"), "1.0.0"), None);
        assert_eq!(newest(&json!({}), "1.0.0", DOWNLOADS), None);
    }

    #[test]
    fn leaves_out_what_is_not_finished_or_safe() {
        let good = listed("v2.0.0", DOWNLOADS, b"x");
        let is_offered = |r: &Value| newest(&json!([r]), "1.0.0", DOWNLOADS).is_some();
        assert!(is_offered(&good));
        for (at, value) in [
            ("/draft", json!(true)),
            ("/assets", json!([])),
            ("/assets/1/state", json!("starter")),
            ("/assets/1/digest", json!(null)),
            ("/assets/1/digest", json!("sha256:12")),
            ("/assets/1/size", json!(0)),
            ("/assets/1/size", json!(MAX + 1)),
            (
                "/assets/1/browser_download_url",
                json!("https://example.com/Nightjar.exe"),
            ),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(at).unwrap() = value;
            assert!(!is_offered(&bad), "{at}");
        }
    }

    #[test]
    fn replaces_the_program_only_when_all_is_well() {
        let dir = TempDir::new();
        let program = dir.path().join("My player.exe");
        fs::write(&program, b"one").unwrap();
        let server = Server::start(|r| match r.path.as_str() {
            "/v2.0.0/Nightjar.exe" => Reply::new(200, "two"),
            _ => Reply::new(404, ""),
        });
        let base = server.url("/");
        let of = |tag, bytes| newest(&json!([listed(tag, &base, bytes)]), "1.0.0", &base).unwrap();
        let names = || {
            let mut n: Vec<_> = fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            n.sort();
            n
        };
        let yes = |_: &Path| true;
        let quiet = |_, _| ();

        let e = install(&of("v2.0.0", b"tow"), &program, &yes, &quiet).unwrap_err();
        assert!(e.0.contains("damaged"));
        let e = install(&of("v2.0.0", b"tw"), &program, &yes, &quiet).unwrap_err();
        assert!(e.0.contains("damaged"));
        let e = install(&of("v3.0.0", b"two"), &program, &yes, &quiet).unwrap_err();
        assert!(e.0.contains("404"));
        let e = install(&of("v2.0.0", b"two"), &program, &|_| false, &quiet).unwrap_err();
        assert!(e.0.contains("doesn't start"));
        assert_eq!(fs::read(&program).unwrap(), b"one");
        assert_eq!(names(), ["My player.exe"]);

        let tried = |p: &Path| fs::read(p).unwrap() == b"two";
        install(&of("v2.0.0", b"two"), &program, &tried, &quiet).unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"two");
        assert_eq!(names(), ["My player.exe", "My player.old.exe"]);
        clean_up(&program);
        assert_eq!(names(), ["My player.exe"]);
    }

    #[test]
    #[cfg(windows)]
    fn replaces_a_program_that_is_running() {
        let dir = TempDir::new();
        let program = dir.path().join("Nightjar.exe");
        fs::copy(r"C:\Windows\System32\PING.EXE", &program).unwrap();
        let mut running = std::process::Command::new(&program)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let server = Server::start(|_| Reply::new(200, "new"));
        let base = server.url("/");
        let r = newest(&json!([listed("v2.0.0", &base, b"new")]), "1.0.0", &base).unwrap();
        let result = install(&r, &program, &|_| true, &|_, _| ());
        let still = running.try_wait().unwrap().is_none();
        let _ = running.kill();
        let _ = running.wait();
        result.unwrap();
        assert!(still);
        assert_eq!(fs::read(&program).unwrap(), b"new");
        clean_up(&program);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_releases() {
        check("0.0.1").unwrap();
    }
}
