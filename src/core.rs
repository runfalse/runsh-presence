use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Pipes::PeekNamedPipe,
    },
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
use crate::media::{Reader, Track};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub application_id: String,
    pub mode: String,
    pub project: String,
    pub image_key: String,
    pub image_text: String,
    pub portfolio_url: String,
    pub github_url: String,
    pub telegram_url: String,
    pub promo_label: String,
    pub promo_url: String,
    pub custom_details: String,
    pub custom_state: String,
    pub show_timer: bool,
    pub enabled: bool,
    pub auto_update: bool,
    pub activity_type: u8,
    pub second_label: String,
    pub second_url: String,
    pub auto_music: bool,
    pub music_cover: bool,
    pub music_first: bool,
    pub include_video: bool,
    pub player_filter: String,
    pub music_details: String,
    pub music_state: String,
    pub code_apps: String,
    pub game_apps: String,
    pub game_title: String,
    pub game_state: String,
    pub idle_details: String,
    pub idle_state: String,
    pub code_details: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            application_id: String::new(),
            mode: "auto".into(),
            project: "Fullstack development".into(),
            image_key: String::new(),
            image_text: String::new(),
            portfolio_url: String::new(),
            github_url: String::new(),
            telegram_url: String::new(),
            promo_label: String::new(),
            promo_url: String::new(),
            custom_details: "Custom Rich Presence".into(),
            custom_state: "RUNSH.PW".into(),
            show_timer: true,
            enabled: true,
            auto_update: true,
            activity_type: 0,
            second_label: String::new(),
            second_url: String::new(),
            auto_music: false,
            music_cover: true,
            music_first: true,
            include_video: false,
            player_filter: String::new(),
            music_details: "{title}".into(),
            music_state: "{artist}".into(),
            code_apps: "Code.exe, Cursor.exe, Codex.exe".into(),
            game_apps: "GTA5.exe, GTA5_Enhanced.exe, Majestic Multiplayer.exe".into(),
            game_title: "Majestic RP".into(),
            game_state: "Memphis | Majestic RP".into(),
            idle_details: String::new(),
            idle_state: "Fullstack developer".into(),
            code_details: String::new(),
        }
    }
}
impl Config {
    pub fn read(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let s = fs::read_to_string(path)?;
        Ok(serde_json::from_str(s.trim_start_matches('\u{feff}'))?)
    }
    pub fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let temp = path.with_extension("rust-new");
        fs::write(&temp, serde_json::to_string_pretty(self)?)?;
        let a = wide(&temp.to_string_lossy());
        let b = wide(&path.to_string_lossy());
        if unsafe {
            MoveFileExW(
                a.as_ptr(),
                b.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
    pub fn valid_id(&self) -> bool {
        (17..=20).contains(&self.application_id.len())
            && self.application_id.bytes().all(|b| b.is_ascii_digit())
            && self.application_id.parse::<u64>().is_ok_and(|n| n > 0)
    }
    pub fn needs_media(&self) -> bool {
        self.mode == "music" || (self.mode == "auto" && self.auto_music)
    }
    fn memphis(&self) -> bool {
        self.game_title == "Majestic RP" && self.game_state == "Memphis | Majestic RP"
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.enabled && !self.valid_id() {
            return Err("Укажите числовой Application ID из Discord Developer Portal.");
        }
        if !self.image_key.is_empty()
            && !valid_https(&self.image_key)
            && !self
                .image_key
                .chars()
                .all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '-')
        {
            return Err("Укажите HTTPS-ссылку на изображение или ключ ассета.");
        }
        for (label, url) in [
            (&self.promo_label, &self.promo_url),
            (&self.second_label, &self.second_url),
        ] {
            if !(label.is_empty() && url.is_empty())
                && (label.trim().is_empty() || !valid_https(url))
            {
                return Err("Для каждой кнопки нужны название и HTTPS-ссылка.");
            }
        }
        if self.mode == "custom" && self.custom_details.trim().is_empty() {
            return Err("Укажите заголовок своего статуса.");
        }
        if self.needs_media() && self.music_details.trim().is_empty() {
            return Err("Укажите шаблон заголовка музыки.");
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Code,
    Game,
    Idle,
    Custom,
    Music,
}
impl Mode {
    pub fn from_config(c: &Config) -> Option<Self> {
        match c.mode.as_str() {
            "code" => Some(Self::Code),
            "game" => Some(Self::Game),
            "idle" => Some(Self::Idle),
            "custom" => Some(Self::Custom),
            "music" => Some(Self::Music),
            _ => None,
        }
    }
}

fn matches_app(list: &str, name: &str) -> bool {
    list.split([',', ';'])
        .any(|s| !s.trim().is_empty() && s.trim().eq_ignore_ascii_case(name))
}
fn detect_mode(c: &Config) -> Mode {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Mode::Idle;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut result = Mode::Idle;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let n = String::from_utf16_lossy(
                    &entry.szExeFile[..entry
                        .szExeFile
                        .iter()
                        .position(|&x| x == 0)
                        .unwrap_or(entry.szExeFile.len())],
                );
                if matches_app(&c.game_apps, &n) {
                    result = Mode::Game;
                    break;
                }
                if matches_app(&c.code_apps, &n) {
                    result = Mode::Code
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
        result
    }
}

#[derive(Clone, Default)]
pub struct Sources {
    pub tracks: Vec<Track>,
    pub media_error: bool,
    pub detected: Option<Mode>,
}
impl Sources {
    pub fn select<'a>(&'a self, c: &Config) -> (Mode, Option<&'a Track>) {
        let filter = c.player_filter.to_lowercase();
        let track = self
            .tracks
            .iter()
            .find(|t| (c.include_video || !t.video) && t.player.to_lowercase().contains(&filter));
        let mode = Mode::from_config(c).unwrap_or_else(|| {
            let fallback = self.detected.unwrap_or(Mode::Idle);
            if c.auto_music && track.is_some() && (c.music_first || fallback != Mode::Game) {
                Mode::Music
            } else {
                fallback
            }
        });
        (mode, if mode == Mode::Music { track } else { None })
    }
}
fn bounded(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub fn valid_https(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
        && !host.contains(['@', ':'])
        && !rest.contains('\\')
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
        && s.len() <= 512
}
fn expand(s: &str, t: &Track) -> String {
    let mut value = String::new();
    for part in s.split_inclusive('}') {
        if let Some((before, tag)) = part.rsplit_once('{') {
            let field = match tag {
                "title}" => Some(&t.title),
                "artist}" => Some(&t.artist),
                "album}" => Some(&t.album),
                "player}" => Some(&t.player),
                _ => None,
            };
            if let Some(field) = field {
                value.push_str(before);
                value.push_str(field);
                continue;
            }
        }
        value.push_str(part);
    }
    value.trim().into()
}
fn fallback(value: &str, default: &str) -> String {
    if value.trim().is_empty() {
        default.into()
    } else {
        value.into()
    }
}
pub fn activity(
    c: &Config,
    mode: Mode,
    start: u64,
    now: u64,
    online: Option<u32>,
    track: Option<&Track>,
) -> Value {
    let phase = ((now.saturating_sub(start) / 60) % 4) as usize;
    let mut kind = 0;
    let mut times = json!({"start":start});
    let (details, state) = match mode {
        Mode::Code => (
            fallback(
                &c.code_details,
                [
                    "> build. ship. repeat.",
                    "> turning ideas into code",
                    "> less noise, more logic",
                    "> work in progress_",
                ][phase],
            ),
            c.project.clone(),
        ),
        Mode::Game => (
            fallback(&c.game_title, "Game"),
            online
                .filter(|_| c.memphis())
                .map(|x| format!("Memphis | Online: {} players", x))
                .unwrap_or_else(|| c.game_state.clone()),
        ),
        Mode::Idle => (
            fallback(
                &c.idle_details,
                [
                    "> runfalse // system online",
                    "> code is a form of art",
                    "> no noise, just signal",
                    "> awaiting next command_",
                ][phase],
            ),
            c.idle_state.clone(),
        ),
        Mode::Custom => {
            if matches!(c.activity_type, 2 | 3 | 5) {
                kind = c.activity_type
            }
            (c.custom_details.clone(), c.custom_state.clone())
        }
        Mode::Music => {
            let Some(t) = track else { return Value::Null };
            kind = if t.video { 3 } else { 2 };
            if let Some((from, to)) = t.timeline {
                times = json!({"start":from,"end":to});
            }
            (
                fallback(&expand(&c.music_details, t), &t.title),
                expand(&c.music_state, t),
            )
        }
    };
    let mut a = json!({"type":kind,"details":bounded(&details,128),"instance":false});
    if !state.trim().is_empty() {
        a["state"] = json!(bounded(&state, 128));
    }
    if let Some(cover) = crate::cover::selected(c, mode, track) {
        a["assets"] = json!({"large_image":cover.url, "large_text":bounded(&cover.caption,128)});
    } else if !c.image_key.is_empty() {
        a["assets"] = json!({"large_image":c.image_key});
        if !c.image_text.is_empty() {
            a["assets"]["large_text"] = json!(bounded(&c.image_text, 128));
        }
    }
    if c.show_timer {
        a["timestamps"] = times;
    }
    let mut buttons = Vec::new();
    for (label, url) in [
        (c.promo_label.as_str(), c.promo_url.as_str()),
        (&c.second_label, &c.second_url),
        ("Portfolio", &c.portfolio_url),
        ("GitHub", &c.github_url),
        ("Telegram", &c.telegram_url),
    ] {
        if !label.is_empty() && valid_https(url) {
            buttons.push(json!({"label":bounded(label,32),"url":url}));
        }
        if buttons.len() == 2 {
            break;
        }
    }
    if !buttons.is_empty() {
        a["buttons"] = json!(buttons);
    }
    a
}
pub fn parse_memphis(s: &str) -> Option<u32> {
    let i = s.find(">Memphis<span")?;
    let section = s.get(i..s.len().min(i + 1800)).unwrap_or(&s[i..]);
    let start = section.find("aria-label=\"")? + 12;
    let value = section.get(start..)?.split('"').next()?;
    let n = value
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .parse::<u32>()
        .ok()?;
    if n <= 50000 {
        Some(n)
    } else {
        None
    }
}
pub fn http_get(url: &str, max: usize) -> io::Result<Vec<u8>> {
    get_https(url, max, false)
}

pub fn release_asset(url: &str, max: usize) -> io::Result<Vec<u8>> {
    if !url.starts_with("https://github.com/runfalse/runsh-presence/releases/download/") {
        return Err(io::Error::other("unexpected release source"));
    }
    get_https(url, max, true)
}

fn get_https(url: &str, max: usize, github_asset: bool) -> io::Result<Vec<u8>> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "HTTPS required"))?;
    let (host, path) = rest
        .split_once('/')
        .map(|(h, p)| (h, format!("/{}", p)))
        .unwrap_or((rest, "/".into()));
    if host.is_empty() || host.contains('@') || host.contains(':') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid host"));
    }
    unsafe {
        struct H(*mut std::ffi::c_void);
        impl Drop for H {
            fn drop(&mut self) {
                unsafe {
                    if !self.0.is_null() {
                        WinHttpCloseHandle(self.0);
                    }
                }
            }
        }
        let agent = wide("RUNSH.PW Presence Rust");
        let session = H(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(io::Error::last_os_error());
        }
        WinHttpSetTimeouts(session.0, 3000, 3500, 3500, 5000);
        let hostw = wide(host);
        let conn = H(WinHttpConnect(session.0, hostw.as_ptr(), 443, 0));
        if conn.0.is_null() {
            return Err(io::Error::last_os_error());
        }
        let verb = wide("GET");
        let pathw = wide(&path);
        let req = H(WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            pathw.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut policy = if github_asset {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        };
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &mut policy as *mut _ as *const _,
            4,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        if WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut status = 0u32;
        let mut len = 4u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut _ as *mut _,
            &mut len,
            std::ptr::null_mut(),
        ) == 0
            || status != 200
        {
            return Err(io::Error::other(format!("HTTP {}", status)));
        }
        let mut bytes = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) == 0 {
                return Err(io::Error::last_os_error());
            }
            if n == 0 {
                break;
            }
            if bytes.len() + n as usize > max {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "response is too large",
                ));
            }
            bytes.extend_from_slice(&buf[..n as usize]);
        }
        Ok(bytes)
    }
}
pub fn encode(op: u32, data: &Value) -> Vec<u8> {
    let p = serde_json::to_vec(data).unwrap_or_default();
    let mut out = Vec::with_capacity(8 + p.len());
    out.extend(op.to_le_bytes());
    out.extend((p.len() as u32).to_le_bytes());
    out.extend(p);
    out
}
pub fn decode(buf: &mut Vec<u8>) -> io::Result<Vec<(u32, Value)>> {
    let mut out = Vec::new();
    loop {
        if buf.len() < 8 {
            break;
        }
        let op = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let n = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
        if n > 1024 * 1024 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "oversize frame"));
        }
        if buf.len() < n + 8 {
            break;
        }
        let v = serde_json::from_slice(&buf[8..8 + n])
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        buf.drain(..8 + n);
        out.push((op, v));
    }
    Ok(out)
}
pub struct Ipc {
    f: File,
    buf: Vec<u8>,
}
impl Ipc {
    fn send(&mut self, op: u32, v: &Value) -> io::Result<()> {
        self.f.write_all(&encode(op, v))
    }
    fn poll(&mut self) -> io::Result<Vec<(u32, Value)>> {
        let mut available = 0u32;
        let ok = unsafe {
            PeekNamedPipe(
                self.f.as_raw_handle() as _,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if available > 0 {
            let mut chunk = vec![0; available.min(65536) as usize];
            let n = self.f.read(&mut chunk)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
        let frames = decode(&mut self.buf)?;
        for (op, v) in &frames {
            if *op == 3 {
                self.send(4, v)?;
            } else if *op == 2 {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "Discord closed",
                ));
            }
        }
        Ok(frames)
    }
    fn connect(id: &str, stop: &AtomicBool) -> Option<Self> {
        for i in 0..10 {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let p = format!(r"\\?\pipe\discord-ipc-{}", i);
            if let Ok(f) = OpenOptions::new().read(true).write(true).open(p) {
                let mut ipc = Self { f, buf: Vec::new() };
                if ipc.send(0, &json!({"v":1,"client_id":id})).is_err() {
                    continue;
                }
                let end = Instant::now() + Duration::from_secs(2);
                while Instant::now() < end && !stop.load(Ordering::Relaxed) {
                    match ipc.poll() {
                        Ok(frames) => {
                            if frames.iter().any(|(_, v)| v["evt"] == "READY") {
                                return Some(ipc);
                            }
                        }
                        Err(_) => break,
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
        None
    }
    fn set(&mut self, a: Value) -> io::Result<()> {
        static N: AtomicU64 = AtomicU64::new(0);
        let nonce = format!(
            "{}-{}-{}",
            std::process::id(),
            timestamp(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        self.send(1,&json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":a},"nonce":nonce}))
    }
}
fn log(base: &Path, line: &str) {
    let p = base.join("rust-ack.log");
    if fs::metadata(&p).map(|m| m.len() > 65536).unwrap_or(false) {
        let _ = fs::write(&p, "");
    }
    if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(p) {
        let _ = writeln!(f, "{} {}", timestamp(), line);
    }
}
#[derive(Default)]
pub struct Live {
    pub sources: Mutex<Sources>,
    pub draft_sources: Mutex<Sources>,
    pub online: Mutex<Option<u32>>,
    pub status: Mutex<&'static str>,
    pub preview: Mutex<Option<Config>>,
}
impl Live {
    fn status(&self, s: &'static str) {
        *self.status.lock().unwrap() = s
    }
}

#[derive(Default)]
pub struct SessionClock {
    last: Option<(Mode, String)>,
    pub start: u64,
}
impl SessionClock {
    pub fn update(&mut self, mode: Mode, track: Option<&Track>, now: u64) -> u64 {
        let key = (
            mode,
            track
                .map(|t| format!("{}\n{}\n{}", t.player, t.title, t.artist))
                .unwrap_or_default(),
        );
        if self.last.as_ref() != Some(&key) {
            self.start = now;
            self.last = Some(key)
        }
        self.start
    }
}

// Keep slow WinRT providers and the optional server query off the IPC thread.
pub fn monitor(base: PathBuf, stop: Arc<AtomicBool>, live: Arc<Live>, test: bool) {
    let mut media = None;
    let mut covers = crate::cover::Cache::default();
    while !stop.load(Ordering::Relaxed) {
        let current = Config::read(&base.join("config.json"))
            .ok()
            .filter(|c| !test && c.enabled && c.valid_id());
        let draft = live.preview.lock().unwrap().clone();
        let mut sources = Sources::default();
        if current.iter().chain(draft.iter()).any(Config::needs_media) {
            match media.get_or_insert_with(Reader::new).playing() {
                Ok(t) => sources.tracks = t,
                Err(_) => sources.media_error = true,
            }
        } else {
            media = None
        }
        if let Some(c) = current.as_ref().filter(|c| c.mode == "auto") {
            sources.detected = Some(detect_mode(c))
        }
        // Only a saved, enabled activity can trigger a catalog request.
        // The settings draft can reuse the result, but never starts a lookup.
        if let Some(cfg) = &current {
            covers.attach(cfg, &mut sources);
        }
        let mut preview = sources.clone();
        if let Some(c) = draft.as_ref().filter(|c| c.mode == "auto") {
            preview.detected = Some(detect_mode(c))
        }
        *live.sources.lock().unwrap() = sources;
        *live.draft_sources.lock().unwrap() = preview;
        for _ in 0..10 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_millis(200))
        }
    }
}

pub fn worker(base: PathBuf, stop: Arc<AtomicBool>, restart: Arc<AtomicBool>, live: Arc<Live>) {
    let path = base.join("config.json");
    let mut conn: Option<Ipc> = None;
    let mut current_id = String::new();
    let mut clock = SessionClock::default();
    let mut last = Value::Null;
    let mut next_update = Instant::now();
    let mut next_connect = Instant::now();
    let mut next_online = Instant::now();
    let mut online = None;
    let (tx, rx) = std::sync::mpsc::channel();
    while !stop.load(Ordering::Relaxed) {
        if restart.swap(false, Ordering::Relaxed) {
            if let Some(mut c) = conn.take() {
                let _ = c.set(Value::Null);
            }
            next_connect = Instant::now();
            next_update = Instant::now();
            last = Value::Null;
        }
        if let Some(ipc) = conn.as_mut() {
            match ipc.poll() {
                Ok(frames) => {
                    for (_, v) in frames {
                        if v["cmd"] == "SET_ACTIVITY" && v["evt"].is_null() {
                            live.status("Подключено к Discord");
                            log(&base, "Discord acknowledged SET_ACTIVITY");
                        } else if v["evt"] == "ERROR" {
                            live.status("Ошибка Discord RPC");
                            log(&base, "Discord RPC error");
                            last = Value::Null;
                            next_update = Instant::now() + Duration::from_secs(10);
                        }
                    }
                }
                Err(_) => {
                    conn = None;
                    last = Value::Null;
                    live.status("Ожидание Discord");
                    next_connect = Instant::now() + Duration::from_secs(2);
                }
            }
        }
        if Instant::now() >= next_update {
            next_update = Instant::now() + Duration::from_secs(2);
            let cfg = Config::read(&path).unwrap_or_default();
            let sources = live.sources.lock().unwrap().clone();
            let (mode, track) = sources.select(&cfg);
            let now = timestamp();
            let start = clock.update(mode, track, now);
            let inactive = if !cfg.enabled {
                Some("Публикация выключена")
            } else if !cfg.valid_id() {
                Some("Нужен Application ID")
            } else if mode == Mode::Music && track.is_none() {
                Some(if sources.media_error {
                    "Медиа недоступны"
                } else {
                    "Ожидание музыки"
                })
            } else {
                None
            };
            if let Some(msg) = inactive {
                if let Some(mut ipc) = conn.take() {
                    let _ = ipc.set(Value::Null);
                }
                last = Value::Null;
                live.status(msg);
                thread::sleep(Duration::from_millis(200));
                continue;
            }
            if current_id != cfg.application_id {
                if let Some(mut ipc) = conn.take() {
                    let _ = ipc.set(Value::Null);
                }
                current_id = cfg.application_id.clone();
                next_connect = Instant::now();
                last = Value::Null;
            }
            if conn.is_none() && Instant::now() >= next_connect {
                live.status("Подключение…");
                conn = Ipc::connect(&cfg.application_id, &stop);
                if conn.is_none() {
                    live.status("Ожидание Discord");
                    next_connect = Instant::now() + Duration::from_secs(8);
                }
                last = Value::Null;
            }
            if let Some(ipc) = conn.as_mut() {
                if mode == Mode::Game && cfg.memphis() && Instant::now() >= next_online {
                    next_online = Instant::now() + Duration::from_secs(120);
                    let sender = tx.clone();
                    thread::spawn(move || {
                        let _ = sender.send(
                            http_get("https://wiki.majestic-rp.ru/ru/servers/", 2 * 1024 * 1024)
                                .ok()
                                .and_then(|b| parse_memphis(&String::from_utf8_lossy(&b))),
                        );
                    });
                }
                if let Ok(result) = rx.try_recv() {
                    online = result;
                    *live.online.lock().unwrap() = online
                }
                let a = activity(&cfg, mode, start, now, online, track);
                if a != last {
                    if ipc.set(a.clone()).is_ok() {
                        last = a;
                    } else {
                        conn = None;
                        live.status("Ожидание Discord");
                        next_connect = Instant::now() + Duration::from_secs(5);
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    if let Some(mut ipc) = conn {
        let _ = ipc.set(Value::Null);
        thread::sleep(Duration::from_millis(150));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn song() -> Track {
        Track {
            title: "Волна".into(),
            artist: "Группа".into(),
            album: "Альбом".into(),
            player: "TestPlayer.exe".into(),
            timeline: Some((100, 320)),
            ..Default::default()
        }
    }

    #[test]
    fn legacy_config_does_not_publish_media() {
        let c: Config = serde_json::from_str(
            r#"{"mode":"auto","applicationId":"123456789012345678","project":"Example"}"#,
        )
        .unwrap();
        assert!(c.valid_id());
        assert!(!c.needs_media());
        let sources = Sources {
            tracks: vec![song()],
            detected: Some(Mode::Code),
            ..Default::default()
        };
        assert_eq!(sources.select(&c), (Mode::Code, None));
    }
    #[test]
    fn music_templates_progress_and_pause() {
        let c = Config {
            mode: "music".into(),
            music_state: "{artist} · {album}".into(),
            ..Default::default()
        };
        let a = activity(&c, Mode::Music, 101, 110, None, Some(&song()));
        assert_eq!(a["type"], 2);
        assert_eq!(a["details"], "Волна");
        assert_eq!(a["state"], "Группа · Альбом");
        assert_eq!(a["timestamps"], json!({"start":100,"end":320}));
        assert!(activity(&c, Mode::Music, 1, 1, None, None).is_null());
        let mut t = song();
        t.title = "{artist}".into();
        assert_eq!(expand("{title}", &t), "{artist}");
    }
    #[test]
    fn filters_and_game_priority() {
        let mut c = Config {
            auto_music: true,
            ..Default::default()
        };
        let mut s = Sources {
            tracks: vec![song()],
            detected: Some(Mode::Game),
            ..Default::default()
        };
        assert_eq!(s.select(&c).0, Mode::Music);
        c.music_first = false;
        assert_eq!(s.select(&c), (Mode::Game, None));
        s.detected = Some(Mode::Code);
        c.player_filter = "other".into();
        assert_eq!(s.select(&c).0, Mode::Code);
        c.player_filter = "testplayer".into();
        s.tracks[0].video = true;
        assert_eq!(s.select(&c).0, Mode::Code);
        c.include_video = true;
        let (mode, track) = s.select(&c);
        assert_eq!(activity(&c, mode, 1, 1, None, track)["type"], 3);
        s.tracks.clear();
        assert_eq!(s.select(&c), (Mode::Code, None));
    }
    #[test]
    fn timer_resets_on_track_change() {
        let mut clock = SessionClock::default();
        let mut t = song();
        assert_eq!(clock.update(Mode::Music, Some(&t), 11), 11);
        t.timeline = None;
        assert_eq!(clock.update(Mode::Music, Some(&t), 12), 11);
        t.title = "Новый трек".into();
        assert_eq!(clock.update(Mode::Music, Some(&t), 13), 13);
    }
    #[test]
    fn configuration_and_buttons() {
        let mut c = Config {
            mode: "custom".into(),
            activity_type: 3,
            application_id: "123456789012345678".into(),
            promo_label: "Первая".into(),
            promo_url: "https://example.org".into(),
            second_label: "Вторая".into(),
            second_url: "https://example.net".into(),
            github_url: "https://github.com".into(),
            ..Default::default()
        };
        assert!(c.validate().is_ok());
        let a = activity(&c, Mode::Custom, 1, 1, None, None);
        assert_eq!(a["type"], 3);
        assert_eq!(a["buttons"].as_array().unwrap().len(), 2);
        assert_eq!(a["buttons"][1]["label"], "Вторая");
        assert!(a["assets"].is_null());
        c.second_url = "https:///invalid".into();
        assert!(c.validate().is_err());
        assert!(!valid_https("https://foo@example.com"));
        assert!(matches_app("Foo.exe, Test App.exe", "TEST APP.EXE"));
        assert!(!matches_app("Foo.exe", "oo.exe"));
    }
    #[test]
    #[ignore = "requires a Windows desktop session"]
    fn windows_media_session_access() {
        Reader::new().playing().unwrap();
    }
    #[test]
    #[ignore = "requires the local Discord desktop client and a configured Application ID"]
    fn discord_handshake_only() {
        let cfg = Config::read(Path::new("app/config.json")).unwrap();
        assert!(Ipc::connect(&cfg.application_id, &AtomicBool::new(false)).is_some());
    }
    #[test]
    fn custom() {
        let mut c = Config::default();
        c.custom_details = "hello".into();
        c.custom_state = "demo".into();
        c.show_timer = false;
        c.promo_label = "Promo".into();
        c.promo_url = "https://example.com".into();
        let a = activity(&c, Mode::Custom, 1, 1, None, None);
        assert_eq!(a["details"], "hello");
        assert!(a["timestamps"].is_null());
        assert_eq!(a["buttons"][0]["label"], "Promo");
    }
    #[test]
    fn decoder() {
        let a = encode(1, &json!({"test":true}));
        let mut buf = a[..9].to_vec();
        assert!(decode(&mut buf).unwrap().is_empty());
        buf.extend_from_slice(&a[9..]);
        assert_eq!(decode(&mut buf).unwrap()[0].1["test"], true);
    }
    #[test]
    fn online() {
        assert_eq!(
            parse_memphis(r#">Memphis<span aria-label="2 177">"#),
            Some(2177)
        );
    }
    #[test]
    fn game_title() {
        let a = activity(&Config::default(), Mode::Game, 1, 1, Some(12), None);
        assert_eq!(a["details"], "Majestic RP");
        assert_eq!(a["state"], "Memphis | Online: 12 players");
    }
    #[test]
    fn mode_and_timer() {
        let c = Config::default();
        assert_eq!(
            activity(&c, Mode::Code, 5, 5, None, None)["timestamps"]["start"],
            5
        );
        assert!(Mode::from_config(&c).is_none());
    }
}
