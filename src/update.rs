//! The GitHub tag selects a release. Only the embedded publisher key can
//! authorize a particular version and executable together.
use crate::http::{self, Endpoint};
use std::os::windows::ffi::OsStrExt;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Security::Cryptography::*, Storage::FileSystem::MoveFileExW};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const KEY: &[u8; 72] = include_bytes!("update-public.blob");
const LATEST: &str = "/repos/dikolev1/SnapLingua/releases/latest";
const NETWORK: &str = "Could not check GitHub for updates. Try again later.";
const INVALID: &str = "Update verification failed. The current version was kept.";
const MANUAL: &str = "Download the full ZIP from the SnapLingua GitHub releases page.";
pub type Check = Result<Option<Package>, &'static str>;
pub struct Package {
    data: Vec<u8>,
    offset: usize,
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let s = parts.next()?;
        *n = s.parse().ok()?;
        if n.to_string() != s {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
}

fn candidate(json: &[u8], current: &str) -> Result<Option<String>, &'static str> {
    let r: serde_json::Value = serde_json::from_slice(json).map_err(|_| NETWORK)?;
    if r["prerelease"] != false || r["draft"] != false {
        return Ok(None);
    }
    let tag = r["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .ok_or(INVALID)?;
    if version(tag).ok_or(INVALID)? <= version(current).ok_or(INVALID)? {
        return Ok(None);
    }
    let asset = format!("SnapLingua-v{tag}-windows-x64.update");
    if !r["assets"].as_array().is_some_and(|files| {
        files
            .iter()
            .any(|f| f["name"] == asset && f["state"] == "uploaded")
    }) {
        return Err(MANUAL);
    }
    Ok(Some(tag.into()))
}

pub fn check() -> Check {
    let release = http::get(Endpoint::Release, LATEST).map_err(|_| NETWORK)?;
    let Some(tag) = candidate(&release, VERSION)? else {
        return Ok(None);
    };
    // Never follow an asset URL supplied by the JSON response.
    let path = format!(
        "/dikolev1/SnapLingua/releases/download/v{tag}/SnapLingua-v{tag}-windows-x64.update"
    );
    let bytes = http::get(Endpoint::Package, &path).map_err(|_| NETWORK)?;
    Package::verify(bytes, &tag).map(Some)
}

fn valid_signature(payload: &[u8], signature: &[u8]) -> bool {
    unsafe {
        let mut sha = null_mut();
        if BCryptOpenAlgorithmProvider(&mut sha, BCRYPT_SHA256_ALGORITHM, null(), 0) != 0 {
            return false;
        }
        let mut digest = [0; 32];
        let hashed = BCryptHash(
            sha,
            null(),
            0,
            payload.as_ptr(),
            payload.len() as u32,
            digest.as_mut_ptr(),
            32,
        );
        BCryptCloseAlgorithmProvider(sha, 0);
        let mut alg = null_mut();
        if hashed != 0
            || BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_ECDSA_P256_ALGORITHM, null(), 0) != 0
        {
            return false;
        }
        let mut key = null_mut();
        let imported = BCryptImportKeyPair(
            alg,
            null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut key,
            KEY.as_ptr(),
            KEY.len() as u32,
            0,
        ) == 0;
        let valid = imported
            && BCryptVerifySignature(
                key,
                null(),
                digest.as_ptr(),
                32,
                signature.as_ptr(),
                signature.len() as u32,
                0,
            ) == 0;
        if imported {
            BCryptDestroyKey(key);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        valid
    }
}

impl Package {
    fn verify(data: Vec<u8>, tag: &str) -> Result<Self, &'static str> {
        let header = format!("SnapLingua windows-x64 v{tag}\n");
        let offset = 64 + header.len();
        if data.len() < offset + 1024
            || data.len() > 8 * 1024 * 1024
            || !data[64..].starts_with(header.as_bytes())
            || !data[offset..].starts_with(b"MZ")
            || !valid_signature(&data[64..], &data[..64])
        {
            return Err(INVALID);
        }
        Ok(Self { data, offset })
    }
    pub fn install(self) -> io::Result<()> {
        if unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } != 0 {
            return Err(io::Error::other("Run without elevation to update"));
        }
        let path = std::env::current_exe()?;
        replace(&path, &self.data[self.offset..], |exe| {
            Command::new(exe).arg("--updated").spawn().map(|_| ())
        })
    }
}

// The staged file and the backup are siblings of the executable. A move
// must never overwrite an unrelated file, even if another process races it.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let encode = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if unsafe { MoveFileExW(encode(from).as_ptr(), encode(to).as_ptr(), 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn replace(
    path: &Path,
    bytes: &[u8],
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let stage = path.with_extension(format!("exe.{}.part", std::process::id()));
    let backup = path.with_extension(format!("exe.v{VERSION}.bak"));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stage)?;
    let written = out.write_all(bytes).and_then(|_| out.sync_all());
    drop(out);
    let result = (|| {
        written?;
        if fs::read(&stage)? != bytes {
            return Err(io::Error::other("Incomplete update"));
        }
        move_new(path, &backup)?;
        if let Err(error) = move_new(&stage, path) {
            move_new(&backup, path)?;
            return Err(error);
        }
        if let Err(error) = launch(path) {
            move_new(path, &stage)?;
            move_new(&backup, path)?;
            return Err(error);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&stage);
    }
    result
}

// Update checks have their own lifetime. Opening or dismissing a card
// invalidates OCR work, but must not discard an update result.
#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    Checking {
        rx: std::sync::mpsc::Receiver<Check>,
        manual: bool,
    },
    Ready(Package),
}

impl State {
    pub fn start(&mut self, manual: bool) {
        if let Self::Checking {
            manual: requested, ..
        } = self
        {
            *requested |= manual;
        } else if matches!(self, Self::Idle) {
            let (tx, rx) = std::sync::mpsc::channel();
            *self = Self::Checking { rx, manual };
            std::thread::spawn(move || {
                let _ = tx.send(check());
            });
        }
    }

    pub fn poll(&mut self, idle: bool) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Checking { rx, manual } => {
                let result = match rx.try_recv() {
                    Ok(value) => value,
                    Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                    Err(_) => Err(NETWORK),
                };
                let asked = *manual;
                *self = Self::Idle;
                match result {
                    Ok(Some(package)) => {
                        *self = Self::Ready(package);
                        Some("Update verified. Close Settings and the overlay to restart SnapLingua.")
                    }
                    Ok(None) => asked.then_some("SnapLingua is up to date."),
                    Err(NETWORK) if !asked => None,
                    Err(error) => Some(error),
                }
            }
            Self::Ready(_) if !idle => None,
            Self::Ready(_) => {
                let Self::Ready(package) = std::mem::take(self) else {
                    unreachable!()
                };
                if package.install().is_ok() {
                    unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
                    }
                    None
                } else {
                    Some("Could not install the update. Use a writable folder and run without administrator rights.")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_only() {
        let release = |v: &str, pre: bool| {
            serde_json::json!({"tag_name":format!("v{v}"),"prerelease":pre,"draft":false,
            "assets":[{"name":format!("SnapLingua-v{v}-windows-x64.update"),"state":"uploaded"}]})
            .to_string()
            .into_bytes()
        };
        assert_eq!(
            candidate(&release("0.10.0", false), "0.9.0"),
            Ok(Some("0.10.0".to_string()))
        );
        for tag in ["0.5.0", "0.4.9"] {
            assert_eq!(candidate(&release(tag, false), "0.5.0"), Ok(None));
        }
        assert_eq!(candidate(&release("2.0.0", true), "0.5.0"), Ok(None));
        for s in [
            "2.0",
            "2.0.0-beta",
            "2.0.0/other",
            "2.0.0.0",
            "+1.2.3",
            "01.2.3",
        ] {
            assert!(version(s).is_none());
        }
        assert!(candidate(
            br#"{"tag_name":"v2.0.0","draft":false,"prerelease":false,"assets":[]}"#,
            "1.0.0"
        )
        .is_err());
    }

    #[test]
    fn unsigned_data_is_rejected() {
        let mut bytes = vec![0; 64];
        bytes.extend_from_slice(b"SnapLingua windows-x64 v1.0.0\nMZ");
        bytes.resize(2048, 0);
        assert!(Package::verify(bytes, "1.0.0").is_err());
        assert!(Package::verify(vec![], "1.0.0").is_err());
    }

    #[test]
    fn install_and_rollback() {
        let dir = std::env::temp_dir().join(format!("SnapLingua-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("Sample.exe");
        let backup = exe.with_extension(format!("exe.v{VERSION}.bak"));
        fs::write(&exe, b"old").unwrap();
        assert!(replace(&exe, b"new", |_| Err(io::Error::other("blocked"))).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        replace(&exe, b"new", |p| {
            assert_eq!(fs::read(p)?, b"new");
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        assert!(replace(&exe, b"newer", |_| panic!()).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        fs::remove_file(exe).unwrap();
        fs::remove_file(backup).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "requires SNAP_UPDATE pointing to the signed release artifact"]
    fn signed_artifact() {
        let bytes = fs::read(std::env::var_os("SNAP_UPDATE").unwrap()).unwrap();
        let verified = Package::verify(bytes.clone(), VERSION).unwrap();
        assert_eq!(
            verified.data[verified.offset..],
            fs::read(std::env::var_os("SNAP_RELEASE_EXE").unwrap()).unwrap()
        );
        assert!(Package::verify(bytes.clone(), "999.0.0").is_err());
        let mut changed = bytes;
        *changed.last_mut().unwrap() ^= 1;
        assert!(Package::verify(changed, VERSION).is_err());
    }
}
