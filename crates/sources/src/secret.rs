//! Keeps small secrets on disk so that only this person's account can read them.

use crate::files::{read_capped, write_atomic};
use std::io::{self, Write};
use std::path::Path;

pub fn save(path: &Path, plain: &[u8]) -> io::Result<()> {
    let sealed = seal(plain)?;
    write_atomic(path, |file| file.write_all(&sealed))
}

/// `None` when there's nothing saved, or when it was saved by someone else.
pub fn load(path: &Path) -> Option<Vec<u8>> {
    unseal(read_capped(path, 1024 * 1024)?)
}

#[cfg(not(windows))]
fn seal(plain: &[u8]) -> io::Result<Vec<u8>> {
    Ok(plain.to_vec())
}

#[cfg(not(windows))]
fn unseal(sealed: Vec<u8>) -> Option<Vec<u8>> {
    Some(sealed)
}

#[cfg(windows)]
fn seal(plain: &[u8]) -> io::Result<Vec<u8>> {
    dpapi::run(plain, true)
}

#[cfg(windows)]
fn unseal(sealed: Vec<u8>) -> Option<Vec<u8>> {
    dpapi::run(&sealed, false).ok()
}

#[cfg(windows)]
mod dpapi {
    use std::{io, ptr};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    pub fn run(data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
        let size = u32::try_from(data.len()).map_err(io::Error::other)?;
        let input = CRYPT_INTEGER_BLOB {
            cbData: size,
            pbData: data.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: `input` points at `data` for the whole call and is only read. On success
        // `output` holds a LocalAlloc buffer of `cbData` bytes, which is copied and freed once.
        unsafe {
            let done = if protect {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if done == 0 {
                return Err(io::Error::last_os_error());
            }
            let bytes = if output.cbData == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec()
            };
            LocalFree(output.pbData.cast());
            Ok(bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn saves_and_loads() {
        let dir = TempDir::new();
        let path = dir.path().join("spotify.key");
        assert_eq!(load(&path), None);
        save(&path, b"hello").unwrap();
        save(&path, b"hello again").unwrap();
        assert_eq!(load(&path).unwrap(), b"hello again");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        #[cfg(windows)]
        assert!(
            !std::fs::read(&path)
                .unwrap()
                .windows(5)
                .any(|w| w == b"hello")
        );
    }
}
