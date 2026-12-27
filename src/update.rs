//! Only signed, stable Windows builds from this project's releases are accepted.
use crate::core::{http_get, release_asset, wide};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
use windows_sys::Win32::{
    Security::Cryptography::*, Storage::FileSystem::FILE_SHARE_READ, System::Registry::*,
};

const API: &str = "https://api.github.com/repos/runfalse/runsh-presence/releases/latest";
const DOWNLOAD: &str = "https://github.com/runfalse/runsh-presence/releases/download";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const KEY: &[u8; 72] = include_bytes!("../assets/update-public.bin");
const MAX_BYTES: usize = 32 * 1024 * 1024;
type FetchResult = Result<Option<Package>, String>;

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(result)
}

fn latest() -> Result<String, String> {
    let bytes =
        http_get(API, 512 * 1024).map_err(|e| format!("Ошибка проверки обновлений. {e}"))?;
    let data: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "Неверный ответ GitHub.")?;
    let tag = data["tag_name"].as_str().unwrap_or("");
    if data["draft"] != false
        || data["prerelease"] != false
        || !tag.starts_with('v')
        || version(tag).is_none()
    {
        return Err("Не удалось определить стабильную версию.".into());
    }
    Ok(tag[1..].into())
}

// The signature covers the target platform and version as well as the entire EXE.
// CNG's SHA-256 and ECDSA P-256 pseudo-handles are available on Windows 10+.
fn verified(release: &str, bytes: &[u8], signature: &[u8]) -> bool {
    if signature.len() != 64 || !bytes.starts_with(b"MZ") || bytes.len() > MAX_BYTES {
        return false;
    }
    let mut payload = format!("RUNSH.PW|win-x64|{release}\n").into_bytes();
    payload.extend_from_slice(bytes);
    unsafe {
        let mut digest = [0u8; 32];
        if BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            payload.as_ptr(),
            payload.len() as u32,
            digest.as_mut_ptr(),
            32,
        ) != 0
        {
            return false;
        }
        let mut key = null_mut();
        if BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut key,
            KEY.as_ptr(),
            KEY.len() as u32,
            0,
        ) != 0
        {
            return false;
        }
        let valid =
            BCryptVerifySignature(key, null(), digest.as_ptr(), 32, signature.as_ptr(), 64, 0) == 0;
        BCryptDestroyKey(key);
        valid
    }
}

struct Package {
    release: String,
    bytes: Vec<u8>,
    signature: Vec<u8>,
}
fn fetch(current: &str) -> FetchResult {
    let release = latest()?;
    if version(&release) <= version(current) {
        return Ok(None);
    }
    let url = format!("{DOWNLOAD}/v{release}/runsh-presence.exe");
    let signature = release_asset(&format!("{url}.sig"), 64)
        .map_err(|e| format!("Нет подписи обновления. {e}"))?;
    let bytes =
        release_asset(&url, MAX_BYTES).map_err(|e| format!("Ошибка загрузки обновления. {e}"))?;
    if !verified(&release, &bytes, &signature) {
        return Err("Подпись обновления не прошла проверку.".into());
    }
    Ok(Some(Package {
        release,
        bytes,
        signature,
    }))
}

fn suffixed(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

// Windows permits renaming the running image. Keep the previous binary until
// the next upgrade, and restore it immediately if installation or launch fails.
fn swap_and_start(
    exe: &Path,
    stage: &Path,
    start: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let backup = suffixed(exe, ".runsh-previous");
    fs::rename(exe, &backup)?;
    let result = fs::rename(stage, exe).and_then(|_| start(exe));
    if let Err(e) = result {
        fs::rename(&backup, exe).map_err(|restore| {
            io::Error::other(format!(
                "{e}. Файл предыдущей версии — {}. {restore}",
                backup.display()
            ))
        })?;
        return Err(e);
    }
    Ok(())
}

impl Package {
    fn install(self) -> io::Result<()> {
        let exe = std::env::current_exe()?;
        let stage = suffixed(&exe, &format!(".{}.tmp", std::process::id()));
        let mut out = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&stage)?;
        let result = (|| {
            out.write_all(&self.bytes)?;
            out.sync_all()?;
            drop(out);
            swap_and_start(&exe, &stage, |new| {
                // Verify at the final path and deny writes and renames until launch.
                let file = OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ)
                    .open(new)?;
                let mut readback = Vec::new();
                (&file)
                    .take(MAX_BYTES as u64 + 1)
                    .read_to_end(&mut readback)?;
                if !verified(&self.release, &readback, &self.signature) {
                    return Err(io::Error::other("Файл обновления повреждён."));
                }
                Command::new(new).arg("--after-update").spawn().map(|_| ())
            })
        })();
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}

// Update the installed version only for the path registered by our installer.
pub fn refresh_registration(base: &Path) {
    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RunshPresence");
    let mut buf = vec![0u16; 32768];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            wide("InstallLocation").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        ) != 0
        {
            return;
        }
        let len = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
        let installed = PathBuf::from(std::ffi::OsString::from_wide(&buf[..len]));
        if installed != base {
            return;
        }
        let value = wide(CURRENT);
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            wide("DisplayVersion").as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        );
    }
}

#[derive(Default)]
pub struct Updater {
    rx: Option<Receiver<FetchResult>>,
    pending: Option<Package>,
    manual: bool,
    notified: bool,
}

pub enum Status {
    Idle,
    Notice(String),
    Error(String),
    Restart,
}

impl Updater {
    pub fn busy(&self) -> bool {
        self.rx.is_some() || self.pending.is_some()
    }
    pub fn start(&mut self, manual: bool) {
        if manual {
            self.notified = false;
        }
        if self.rx.is_some() || self.pending.is_some() {
            self.manual |= manual;
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.manual = manual;
        thread::spawn(move || {
            let _ = tx.send(fetch(CURRENT));
        });
    }
    pub fn label(&self) -> String {
        if self.pending.is_some() {
            "Обновление после закрытия настроек".into()
        } else if self.rx.is_some() {
            "Проверка и загрузка обновлений…".into()
        } else {
            format!("Проверить обновления · v{CURRENT}")
        }
    }
    pub fn poll(&mut self, enabled: bool, settings_open: bool) -> Status {
        if !enabled && !self.manual {
            *self = Self::default();
            return Status::Idle;
        }
        if let Some(rx) = &self.rx {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return Status::Idle,
                Err(TryRecvError::Disconnected) => Err("Проверка обновлений прервана.".into()),
            };
            self.rx = None;
            match result {
                Ok(Some(p)) => self.pending = Some(p),
                Ok(None) if self.manual => {
                    return Status::Notice(format!("Установлена версия {CURRENT}. Обновлений нет."))
                }
                Err(e) if self.manual => return Status::Error(e),
                _ => return Status::Idle,
            }
        }
        if self.pending.is_some() && settings_open && self.manual && !self.notified {
            self.notified = true;
            return Status::Notice("Обновление загружено. Сохраните изменения или закройте настройки. Приложение обновится и перезапустится автоматически.".into());
        }
        if !settings_open {
            if let Some(package) = self.pending.take() {
                return match package.install() {
                    Ok(()) => Status::Restart,
                    Err(e) => Status::Error(format!("Не удалось установить обновление. {e}")),
                };
            }
        }
        Status::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_are_numeric() {
        assert!(version("v2.10.0") > version("2.9.9"));
        assert_eq!(version("v2.0.0"), Some([2, 0, 0]));
        for bad in [
            "v2.1.0-beta",
            "2.1",
            "../other",
            "2.01.0",
            "1.2.3.4",
            "2.1.0/",
        ] {
            assert_eq!(version(bad), None);
        }
        assert!(version(CURRENT).is_some());
    }
    #[test]
    fn missing_or_bogus_signature_is_rejected() {
        assert!(!verified(CURRENT, b"MZ", b""));
        assert!(!verified(CURRENT, b"MZ", &[0; 64]));
        assert!(release_asset("https://example.com/runsh-presence.exe", 1).is_err());
    }
    #[test]
    fn hold_update_until_settings_close_and_respect_opt_out() {
        let mut updater = Updater {
            pending: Some(Package {
                release: CURRENT.into(),
                bytes: vec![],
                signature: vec![],
            }),
            ..Default::default()
        };
        assert!(matches!(updater.poll(true, true), Status::Idle));
        assert!(updater.busy());
        assert!(matches!(updater.poll(false, false), Status::Idle));
        assert!(!updater.busy());
    }
    #[test]
    fn failed_swap_restores_running_version() {
        let dir = std::env::temp_dir().join(format!("runsh-swap-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("test.exe");
        let stage = dir.join("new.tmp");
        fs::write(&exe, b"old").unwrap();
        assert!(swap_and_start(&exe, &stage, |_| panic!("missing stage")).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        fs::write(&stage, b"new").unwrap();
        assert!(swap_and_start(&exe, &stage, |_| Err(io::Error::other("launch error"))).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        fs::write(&stage, b"new").unwrap();
        swap_and_start(&exe, &stage, |path| {
            assert_eq!(fs::read(path)?, b"new");
            Ok(())
        })
        .unwrap();
        let backup = suffixed(&exe, ".runsh-previous");
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        fs::remove_file(backup).unwrap();
        fs::remove_file(exe).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore = "requires a signed release build in RUNSH_RELEASE_DIR"]
    fn verify_signed_build_and_reject_changes() {
        let dir = PathBuf::from(std::env::var_os("RUNSH_RELEASE_DIR").unwrap());
        let mut bytes = fs::read(dir.join("runsh-presence.exe")).unwrap();
        let mut sig = fs::read(dir.join("runsh-presence.exe.sig")).unwrap();
        assert!(verified(CURRENT, &bytes, &sig));
        assert!(!verified("999.0.0", &bytes, &sig));
        bytes[10] ^= 1;
        assert!(!verified(CURRENT, &bytes, &sig));
        bytes[10] ^= 1;
        sig[1] ^= 1;
        assert!(!verified(CURRENT, &bytes, &sig));
    }
    #[test]
    #[ignore = "requires public signed GitHub release and network"]
    fn github_release_available() {
        let package = fetch("0.0.0").unwrap().unwrap();
        assert!(version(&package.release).is_some());
        assert!(fetch(&package.release).unwrap().is_none());
    }
}
