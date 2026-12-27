use crate::core::{http_get, wide};
use std::{
    ptr::null,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::*};

const API: &str = "https://api.github.com/repos/runfalse/runsh-presence/releases/latest";
const RELEASE: &str = "https://github.com/runfalse/runsh-presence/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
static CHECKING: AtomicBool = AtomicBool::new(false);

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut numbers = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = numbers.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    numbers.next().is_none().then_some(result)
}

fn latest() -> Option<[u32; 3]> {
    let bytes = http_get(API, 512 * 1024).ok()?;
    let data: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    version(data["tag_name"].as_str()?)
}

pub fn check() {
    if CHECKING.swap(true, Ordering::Relaxed) {
        return;
    }
    thread::spawn(|| {
        let (message, flags) = match latest() {
            Some(v) if Some(v) > version(CURRENT) => (
                format!("Доступна версия {}.{}.{}. Сейчас установлена {CURRENT}.\n\nОткрыть страницу релиза на GitHub? Для обновления запустите runsh-presence-setup.exe.",v[0],v[1],v[2]),
                MB_YESNO | MB_ICONINFORMATION
            ),
            Some(_) => (format!("Установлена версия {CURRENT}. Обновлений нет."), MB_OK | MB_ICONINFORMATION),
            None => ("Не удалось проверить обновления. Открыть страницу релизов на GitHub?".to_owned(), MB_YESNO | MB_ICONWARNING),
        };
        unsafe {
            if MessageBoxW(
                std::ptr::null_mut(),
                wide(&message).as_ptr(),
                wide("RUNSH.PW · Обновления").as_ptr(),
                flags | MB_SETFOREGROUND,
            ) == IDYES
            {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    wide("open").as_ptr(),
                    wide(RELEASE).as_ptr(),
                    null(),
                    null(),
                    SW_SHOW,
                );
            }
        }
        CHECKING.store(false, Ordering::Relaxed);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_are_numeric() {
        assert!(version("v2.10.0") > version("2.9.9"));
        assert_eq!(version("v2.0.0"), Some([2, 0, 0]));
        assert_eq!(version("v2.1.0-beta"), None);
        assert_eq!(version("2.1"), None);
        assert!(version(CURRENT).is_some());
    }
    #[test]
    #[ignore = "requires a published GitHub release and network access"]
    fn github_release_available() {
        assert!(latest().is_some());
    }
}
