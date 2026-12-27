#![windows_subsystem = "windows"]
mod core;
mod cover;
mod draw;
mod media;
mod update;

use core::{wide, Config, Mode};
use image::{codecs::gif::GifDecoder, imageops::FilterType, AnimationDecoder, ImageReader};
use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    UI::{Controls::*, Shell::*, WindowsAndMessaging::*},
};
const TRAY_MSG: u32 = WM_APP + 10;
const TRAY_ID: u32 = 1;
const MENU_SETTINGS: u16 = 101;
const MENU_RESTART: u16 = 102;
const MENU_EXIT: u16 = 103;
const MENU_UPDATE: u16 = 104;
const MODE_BASE: u16 = 200;
const SAVE: u16 = 210;
const CANCEL: u16 = 211;
const REFRESH: u16 = 212;
const MINIMIZE: u16 = 213;
const CLOSE: u16 = 214;
const TIMER: u16 = 215;
const ENABLED: u16 = 216;
const AUTO_MUSIC: u16 = 217;
const FIRST: u16 = 218;
const VIDEO: u16 = 219;
const PORTAL: u16 = 220;
const JUMP: u16 = 221;
const AUTO_UPDATE: u16 = 222;
const MUSIC_COVER: u16 = 223;
const CHECK_UPDATES: usize = 2;
const POLL_UPDATE: usize = 3;
const TAB: u16 = 230;
const KIND: u16 = 240;
const APP_ID: u16 = 300;
const DETAIL: u16 = 301;
const STATE: u16 = 302;
const PROJECT: u16 = 303;
const IMAGE: u16 = 304;
const HOVER: u16 = 305;
const LABEL: u16 = 306;
const URL: u16 = 307;
const LABEL2: u16 = 308;
const URL2: u16 = 309;
const FILTER: u16 = 310;
const TITLE: u16 = 311;
const ARTIST: u16 = 312;
const CODE_APPS: u16 = 313;
const GAME_APPS: u16 = 314;
const CODE: u16 = 315;
const GAME: u16 = 316;
const SERVER: u16 = 317;
const IDLE: u16 = 318;
const IDLE_STATE: u16 = 319;
const WIDTH: i32 = 1032;
const HEIGHT: i32 = 800;
const MODES: [&str; 6] = ["custom", "auto", "music", "code", "game", "idle"];
const MODE_LABELS: [&str; 6] = ["Свой", "Авто", "Музыка", "Код", "Игра", "Отдых"];
const GLYPHS: [&str; 6] = [
    "\u{e70f}", "\u{e945}", "\u{e8d6}", "\u{e943}", "\u{e7fc}", "\u{e708}",
];
const TABS: [&str; 5] = ["Активность", "Музыка", "Авто", "Оформление", "Кнопки"];
const KINDS: [(&str, u8); 4] = [
    ("Играет", 0),
    ("Слушает", 2),
    ("Смотрит", 3),
    ("Соревнуется", 5),
];
// Page, control, label, top, left, width. Mode-specific fields use pages 10..15.
const FIELDS: &[(usize, u16, &str, i32, i32, i32)] = &[
    (0, APP_ID, "Application ID", 610, 44, 534),
    (10, DETAIL, "Заголовок", 307, 44, 534),
    (10, STATE, "Подпись", 389, 44, 534),
    (
        13,
        CODE,
        "Заголовок · оставьте пустым для смены фраз",
        307,
        44,
        534,
    ),
    (13, PROJECT, "Название проекта", 389, 44, 534),
    (14, GAME, "Название игры", 307, 44, 534),
    (14, SERVER, "Сервер или описание", 389, 44, 534),
    (
        15,
        IDLE,
        "Заголовок · оставьте пустым для смены фраз",
        307,
        44,
        534,
    ),
    (15, IDLE_STATE, "Подпись", 389, 44, 534),
    (
        1,
        FILTER,
        "Фильтр плеера · например, Spotify или Chrome",
        381,
        44,
        534,
    ),
    (1, TITLE, "Заголовок трека", 461, 44, 534),
    (1, ARTIST, "Подпись трека", 541, 44, 534),
    (2, GAME_APPS, "Игры", 293, 44, 534),
    (2, CODE_APPS, "Редакторы кода", 373, 44, 534),
    (
        3,
        IMAGE,
        "Изображение · ключ Discord или публичная HTTPS-ссылка",
        293,
        44,
        534,
    ),
    (3, HOVER, "Подсказка при наведении", 373, 44, 534),
    (4, LABEL, "Название первой кнопки", 289, 44, 534),
    (4, URL, "HTTPS-ссылка", 369, 44, 534),
    (4, LABEL2, "Название второй кнопки", 463, 44, 534),
    (4, URL2, "HTTPS-ссылка", 543, 44, 534),
];
fn field_value(c: &mut Config, id: u16) -> &mut String {
    match id {
        APP_ID => &mut c.application_id,
        DETAIL => &mut c.custom_details,
        STATE => &mut c.custom_state,
        PROJECT => &mut c.project,
        IMAGE => &mut c.image_key,
        HOVER => &mut c.image_text,
        LABEL => &mut c.promo_label,
        URL => &mut c.promo_url,
        LABEL2 => &mut c.second_label,
        URL2 => &mut c.second_url,
        FILTER => &mut c.player_filter,
        TITLE => &mut c.music_details,
        ARTIST => &mut c.music_state,
        CODE_APPS => &mut c.code_apps,
        GAME_APPS => &mut c.game_apps,
        CODE => &mut c.code_details,
        GAME => &mut c.game_title,
        SERVER => &mut c.game_state,
        IDLE => &mut c.idle_details,
        IDLE_STATE => &mut c.idle_state,
        _ => unreachable!(),
    }
}
fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}
fn bg() -> u32 {
    rgb(11, 12, 15)
}
fn panel() -> u32 {
    rgb(21, 23, 28)
}
fn field() -> u32 {
    rgb(29, 31, 37)
}
fn muted() -> u32 {
    rgb(154, 158, 168)
}
fn fg() -> u32 {
    rgb(243, 244, 246)
}
fn accent() -> u32 {
    rgb(255, 84, 46)
}
fn border() -> u32 {
    rgb(53, 56, 63)
}
struct Preview {
    frames: Vec<Vec<u8>>,
    idx: usize,
}
impl Preview {
    fn get(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() > 4 * 1024 * 1024 {
            return Err("Изображение больше 4 МБ".into());
        }
        let format = image::guess_format(&bytes).map_err(|e| e.to_string())?;
        let mut frames = Vec::new();
        let add = |frames: &mut Vec<Vec<u8>>, img: image::RgbaImage| {
            let resized = image::imageops::resize(&img, 94, 94, FilterType::Triangle);
            let mut data = Vec::with_capacity(94 * 94 * 4);
            for p in resized.pixels() {
                let a = p[3] as u16;
                let blend = |v: u8, b: u8| ((v as u16 * a + b as u16 * (255 - a)) / 255) as u8;
                data.extend_from_slice(&[blend(p[2], 15), blend(p[1], 12), blend(p[0], 11), 0]);
            }
            frames.push(data);
        };
        if format == image::ImageFormat::Gif {
            let decoder = GifDecoder::new(Cursor::new(&bytes)).map_err(|e| e.to_string())?;
            for f in decoder.into_frames().take(80) {
                let f = f.map_err(|e| e.to_string())?;
                if f.buffer().width() > 4096 || f.buffer().height() > 4096 {
                    return Err("Слишком большое разрешение".into());
                }
                add(&mut frames, f.into_buffer());
            }
        } else {
            let reader = ImageReader::with_format(Cursor::new(bytes), format);
            let img = reader.decode().map_err(|e| e.to_string())?;
            if img.width() > 4096 || img.height() > 4096 {
                return Err("Слишком большое разрешение".into());
            }
            add(&mut frames, img.into_rgba8());
        }
        if frames.is_empty() {
            return Err("Нет кадров".into());
        }
        Ok(Self { frames, idx: 0 })
    }
}
struct App {
    base: PathBuf,
    config: Config,
    updater: update::Updater,
    root: HWND,
    settings: HWND,
    controls: HashMap<u16, HWND>,
    mode: usize,
    editing: Config,
    page: usize,
    live: Arc<core::Live>,
    icons: HFONT,
    bold: HFONT,

    clock: core::SessionClock,
    font: HFONT,
    small: HFONT,
    big: HFONT,
    edit_brush: HBRUSH,
    icon: HICON,
    scale: f32,
    preview: Option<Preview>,
    preview_result: Option<mpsc::Receiver<Result<Preview, String>>>,
    preview_notice: String,
    app_label: String,
    name_result: Option<mpsc::Receiver<String>>,
    opened: Instant,
    last_second: u64,
    stop: Arc<AtomicBool>,
    restart: Arc<AtomicBool>,
}
impl App {
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    fn control(&self, id: u16) -> HWND {
        *self.controls.get(&id).unwrap_or(&null_mut())
    }
    fn get(&self, id: u16) -> String {
        unsafe {
            let h = self.control(id);
            if h.is_null() {
                return String::new();
            }
            let n = GetWindowTextLengthW(h);
            let mut b = vec![0u16; n as usize + 1];
            let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
            String::from_utf16_lossy(&b[..n.max(0) as usize])
        }
    }
    fn draft(&self) -> Config {
        let mut c = self.editing.clone();
        for &(_, id, _, _, _, _) in FIELDS {
            *field_value(&mut c, id) = self.get(id).trim().to_owned();
        }
        c.mode = MODES[self.mode].into();
        c
    }
    fn visible(&self, page: usize) -> bool {
        page == self.page || (self.page == 0 && page == 10 + self.mode)
    }
    unsafe fn layout(&mut self) {
        let show = |id, visible| {
            ShowWindow(self.control(id), if visible { SW_SHOW } else { SW_HIDE });
        };
        for &(page, id, _, _, _, _) in FIELDS {
            show(id, self.visible(page));
        }
        for i in 0..6 {
            show(MODE_BASE + i, self.page == 0)
        }
        for i in 0..4 {
            show(KIND + i, self.visible(10))
        }
        for id in [FIRST, AUTO_MUSIC, VIDEO, MUSIC_COVER] {
            show(id, self.page == 1)
        }
        show(PORTAL, self.page == 0);
        show(REFRESH, self.page == 3);
        show(JUMP, self.visible(11) || self.visible(12));
        self.sync();
    }
    unsafe fn sync(&self) {
        *self.live.preview.lock().unwrap() = Some(self.draft());
        InvalidateRect(self.settings, null(), 0);
        for (&id, &h) in &self.controls {
            if id < APP_ID {
                InvalidateRect(h, null(), 0);
            }
        }
    }
    unsafe fn edit(&mut self, parent: HWND, id: u16, value: &str, y: i32, x: i32, w: i32) {
        self.child(
            parent,
            id,
            "EDIT",
            value,
            x + 13,
            y + 33,
            w - 26,
            22,
            ES_AUTOHSCROLL as u32,
        );
        SendMessageW(
            self.control(id),
            EM_SETLIMITTEXT,
            match id {
                IMAGE | URL | URL2 | CODE_APPS | GAME_APPS => 512,
                LABEL | LABEL2 => 32,
                APP_ID => 20,
                _ => 128,
            },
            0,
        );
    }
    unsafe fn save_settings(&mut self) {
        let c = self.draft();
        if let Err(s) = c.validate() {
            MessageBoxW(
                self.settings,
                wide(s).as_ptr(),
                wide("RUNSH.PW").as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
            return;
        }
        match c.save(&self.base.join("config.json")) {
            Ok(()) => {
                self.config = c;
                self.restart.store(true, Ordering::Relaxed);
                self.log("settings saved");
                DestroyWindow(self.settings);
            }
            Err(e) => {
                MessageBoxW(
                    self.settings,
                    wide(&e.to_string()).as_ptr(),
                    wide("RUNSH.PW").as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
    }
    unsafe fn click(&mut self, id: u16) {
        match id {
            200..=205 => self.mode = (id - MODE_BASE) as usize,
            230..=234 => self.page = (id - TAB) as usize,
            240..=243 => self.editing.activity_type = KINDS[(id - KIND) as usize].1,
            SAVE => {
                self.save_settings();
                return;
            }
            CANCEL | CLOSE => {
                DestroyWindow(self.settings);
                return;
            }
            MINIMIZE => {
                ShowWindow(self.settings, SW_MINIMIZE);
                return;
            }
            REFRESH => self.refresh_image(),
            JUMP => self.page = if self.mode == 1 { 2 } else { 1 },
            TIMER => self.editing.show_timer ^= true,
            ENABLED => self.editing.enabled ^= true,
            AUTO_MUSIC => self.editing.auto_music ^= true,
            MUSIC_COVER => self.editing.music_cover ^= true,
            FIRST => self.editing.music_first ^= true,
            VIDEO => self.editing.include_video ^= true,
            AUTO_UPDATE => self.editing.auto_update ^= true,
            PORTAL => {
                ShellExecuteW(
                    self.settings,
                    wide("open").as_ptr(),
                    wide("https://discord.com/developers/applications").as_ptr(),
                    null(),
                    null(),
                    SW_SHOW,
                );
                return;
            }
            _ => return,
        }
        self.layout()
    }

    fn log(&self, txt: &str) {
        let _ = std::fs::write(self.base.join("rust-ui-status.txt"), txt);
    }
    fn default_preview(&mut self) {
        self.preview = if self
            .config
            .image_key
            .starts_with("https://runsh.pw/presence/")
            || self.config.image_key == "runfalse"
        {
            std::fs::read(self.base.join("runsh-pw.gif"))
                .ok()
                .and_then(|b| Preview::get(b).ok())
        } else {
            None
        };
    }
    #[allow(clippy::too_many_arguments)]
    unsafe fn child(
        &mut self,
        parent: HWND,
        id: u16,
        kind: &str,
        label: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        style: u32,
    ) {
        let instance = GetModuleHandleW(null());
        let name = wide(kind);
        let text = wide(label);
        let hwnd = CreateWindowExW(
            0,
            name.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            parent,
            id as usize as HMENU,
            instance,
            null_mut(),
        );
        SendMessageW(hwnd, WM_SETFONT, self.font as WPARAM, 1);
        self.controls.insert(id, hwnd);
    }
    #[allow(clippy::too_many_arguments)]
    unsafe fn button(
        &mut self,
        parent: HWND,
        id: u16,
        label: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        self.child(parent, id, "BUTTON", label, x, y, w, h, BS_OWNERDRAW as u32);
    }
    unsafe fn open_settings(&mut self) {
        if !self.settings.is_null() {
            ShowWindow(self.settings, SW_RESTORE);
            SetForegroundWindow(self.settings);
            return;
        }
        if let Ok(c) = Config::read(&self.base.join("config.json")) {
            self.config = c;
        }
        self.mode = MODES
            .iter()
            .position(|&x| x == self.config.mode)
            .unwrap_or(1);
        self.editing = self.config.clone();
        self.page = 0;
        self.app_label = "Ваше приложение".into();
        self.clock = core::SessionClock::default();
        self.opened = Instant::now();
        self.last_second = 0;
        self.preview_notice = "".into();
        self.default_preview();
        let app_id = self.config.application_id.clone();
        if self.config.valid_id() {
            let (tx, rx) = mpsc::channel();
            self.name_result = Some(rx);
            thread::spawn(move || {
                let url = format!("https://discord.com/api/v10/applications/{}/rpc", app_id);
                if let Ok(bytes) = core::http_get(&url, 65536) {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                        if let Some(name) = v["name"].as_str() {
                            let trimmed: String =
                                name.chars().filter(|c| !c.is_control()).take(100).collect();
                            if !trimmed.is_empty() {
                                let _ = tx.send(trimmed);
                            }
                        }
                    }
                }
            });
        }
        let instance = GetModuleHandleW(null());
        let h = GetSystemMetrics(SM_CYSCREEN);
        let w = GetSystemMetrics(SM_CXSCREEN);
        self.scale = ((h - 62) as f32 / HEIGHT as f32)
            .min((w - 40) as f32 / WIDTH as f32)
            .clamp(0.65, 1.0);
        if !self.font.is_null() {
            DeleteObject(self.font);
            DeleteObject(self.small);
            DeleteObject(self.big);
            DeleteObject(self.bold);
            DeleteObject(self.icons);
        }
        self.font = make_font(self.px(15), 400);
        self.small = make_font(self.px(14), 400);
        self.big = make_font(self.px(29), 700);
        self.bold = make_font(self.px(16), 600);
        self.icons = CreateFontW(
            -self.px(29),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe MDL2 Assets").as_ptr(),
        );
        let title = wide("RUNSH.PW | Rich Presence");
        let class = wide("RunshPresenceRustSettings");
        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            (w - self.px(WIDTH)) / 2,
            (h - self.px(HEIGHT)) / 2,
            self.px(WIDTH),
            self.px(HEIGHT),
            null_mut(),
            null_mut(),
            instance,
            self as *mut App as _,
        );
        if window.is_null() {
            return;
        }
        self.settings = window;
        let region = CreateRoundRectRgn(
            0,
            0,
            self.px(WIDTH) + 1,
            self.px(HEIGHT) + 1,
            self.px(36),
            self.px(36),
        );
        if !region.is_null() && SetWindowRgn(window, region, 1) == 0 {
            DeleteObject(region);
        }
        for (i, label) in TABS.iter().enumerate() {
            self.button(
                window,
                TAB + i as u16,
                label,
                [44, 169, 264, 341, 477][i],
                129,
                [121, 91, 73, 132, 101][i],
                40,
            );
        }
        for &(page, id, _, y, x, w) in FIELDS {
            let v = field_value(&mut self.editing, id).clone();
            self.edit(window, id, &v, y, x, w);
            if !self.visible(page) {
                ShowWindow(self.control(id), SW_HIDE);
            }
        }
        self.button(
            window,
            PORTAL,
            "Открыть Developer Portal",
            375,
            604,
            203,
            30,
        );
        for (i, index) in [1, 0, 3, 4, 5, 2].into_iter().enumerate() {
            self.button(
                window,
                MODE_BASE + index as u16,
                MODE_LABELS[index],
                44 + 90 * i as i32,
                251,
                84,
                36,
            );
        }
        for (i, (s, _)) in KINDS.iter().enumerate() {
            self.button(
                window,
                KIND + i as u16,
                s,
                44 + 136 * i as i32,
                497,
                126,
                37,
            );
        }
        self.button(window, JUMP, "Настроить", 44, 455, 225, 38);
        self.button(
            window,
            AUTO_MUSIC,
            "Музыка в режиме «Авто»",
            44,
            229,
            534,
            38,
        );
        self.button(window, FIRST, "Музыка важнее игры", 44, 274, 534, 38);
        self.button(window, VIDEO, "Включать видео", 44, 319, 230, 38);
        self.button(window, MUSIC_COVER, "Обложка трека", 315, 319, 263, 38);
        self.button(window, REFRESH, "Обновить картинку", 44, 465, 202, 39);
        self.button(window, MINIMIZE, "Свернуть", 912, 22, 39, 31);
        self.button(window, CLOSE, "Закрыть в трей", 960, 22, 39, 31);
        self.button(window, ENABLED, "Показывать в Discord", 28, 738, 231, 40);
        self.button(window, TIMER, "Таймер активности", 272, 738, 230, 40);
        self.button(window, AUTO_UPDATE, "Автообновления", 501, 738, 210, 40);
        self.button(window, CANCEL, "Отмена", 728, 738, 115, 41);
        self.button(window, SAVE, "Сохранить", 854, 738, 148, 41);
        self.layout();
        SetTimer(window, 1, 100, None);
        ShowWindow(window, SW_SHOW);
        UpdateWindow(window);
        SetForegroundWindow(window);
        self.log("settings window opened");
    }

    unsafe fn refresh_image(&mut self) {
        let value = self.get(IMAGE);
        if self.base.join("runsh-pw.gif").exists()
            && value.starts_with("https://runsh.pw/presence/")
        {
            self.preview = std::fs::read(self.base.join("runsh-pw.gif"))
                .ok()
                .and_then(|b| Preview::get(b).ok());
            self.preview_notice = "Фирменная анимация загружена.".into();
            return;
        }
        if !core::valid_https(&value) {
            self.preview_notice = "Для ключа Discord картинка появится в самом Discord.".into();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.preview_result = Some(rx);
        self.preview_notice = "Загрузка изображения…".into();
        thread::spawn(move || {
            let r = core::http_get(&value, 4 * 1024 * 1024)
                .map_err(|e| e.to_string())
                .and_then(Preview::get);
            let _ = tx.send(r);
        });
    }
}
unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    let face = wide("Segoe UI");
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        face.as_ptr(),
    )
}
unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
unsafe fn rounded(dc: HDC, r: RECT, color: u32, line: u32, diam: i32) {
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, line);
    let ob = SelectObject(dc, brush);
    let op = SelectObject(dc, pen);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, diam, diam);
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(pen);
    DeleteObject(brush);
}
unsafe fn txt(dc: HDC, mut r: RECT, s: &str, font: HFONT, color: u32, flags: u32) {
    let utf = wide(s);
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(dc, utf.as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
    SelectObject(dc, old);
}
unsafe fn ptr(hwnd: HWND, msg: u32, lparam: LPARAM) -> *mut App {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
    }
    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App
}
unsafe extern "system" fn settings_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let p = ptr(hwnd, msg, lparam);
    if p.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let a = &mut *p;
    match msg {
        WM_NCCREATE => DefWindowProcW(hwnd, msg, wparam, lparam),
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let mut p = POINT {
                x: (lparam as i16) as i32,
                y: ((lparam >> 16) as i16) as i32,
            };
            ScreenToClient(hwnd, &mut p);
            if p.y < a.px(100) && p.x < a.px(890) {
                HTCAPTION as LRESULT
            } else {
                HTCLIENT as LRESULT
            }
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut area: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut area);
            let w = area.right.max(1);
            let h = area.bottom.max(1);
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w, h);
            if !mem.is_null() && !bmp.is_null() {
                let old = SelectObject(mem, bmp);
                a.render(mem);
                let r = ps.rcPaint;
                BitBlt(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    mem,
                    r.left,
                    r.top,
                    SRCCOPY,
                );
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
            } else {
                a.render(dc);
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                if !mem.is_null() {
                    DeleteDC(mem);
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let dc = wparam as HDC;
            SetTextColor(dc, fg());
            SetBkColor(dc, field());
            a.edit_brush as LRESULT
        }
        WM_DRAWITEM => {
            a.draw_button(&*(lparam as *const DRAWITEMSTRUCT));
            1
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u16;
            let notification = ((wparam >> 16) & 0xFFFF) as u16;
            if notification == BN_CLICKED as u16 {
                a.click(id)
            } else if notification == EN_CHANGE as u16 && a.controls.contains_key(&id) {
                if id == IMAGE {
                    a.preview = None;
                    a.preview_result = None;
                    a.preview_notice.clear();
                }
                a.sync()
            }
            0
        }
        WM_TIMER => {
            if let Some(rx) = &a.name_result {
                match rx.try_recv() {
                    Ok(name) => {
                        a.app_label = name.clone();
                        a.name_result = None;
                        InvalidateRect(hwnd, &a.rect(608, 110, 404, 617), 0);
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        a.name_result = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if let Some(rx) = &a.preview_result {
                if let Ok(r) = rx.try_recv() {
                    match r {
                        Ok(p) => {
                            a.preview = Some(p);
                            a.preview_notice = "Предпросмотр обновлён.".into();
                        }
                        Err(e) => a.preview_notice = format!("Ошибка загрузки: {}", e),
                    }
                    a.preview_result = None;
                    InvalidateRect(hwnd, &a.rect(0, 0, WIDTH, HEIGHT), 0);
                }
            }
            let sec = a.opened.elapsed().as_secs();
            let mut redraw = sec != a.last_second;
            a.last_second = sec;
            if let Some(p) = a.preview.as_mut() {
                if p.frames.len() > 1 {
                    p.idx = (p.idx + 1) % p.frames.len();
                    redraw = true;
                }
            }
            if redraw {
                InvalidateRect(hwnd, &a.rect(600, 10, 295, 58), 0);
                InvalidateRect(hwnd, &a.rect(608, 110, 404, 617), 0);
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            *a.live.preview.lock().unwrap() = None;
            a.settings = null_mut();
            a.controls.clear();
            a.preview = None;
            a.preview_result = None;
            a.name_result = None;
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
unsafe extern "system" fn root_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let p = ptr(hwnd, msg, lparam);
    if p.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let a = &mut *p;
    match msg {
        WM_NCCREATE => DefWindowProcW(hwnd, msg, wparam, lparam),
        WM_TIMER if wparam == CHECK_UPDATES => {
            SetTimer(hwnd, CHECK_UPDATES, 6 * 60 * 60 * 1000, None);
            if a.config.auto_update {
                a.updater.start(false);
                SetTimer(hwnd, POLL_UPDATE, 1000, None);
            }
            0
        }
        WM_TIMER if wparam == POLL_UPDATE => {
            let status = a.updater.poll(a.config.auto_update, !a.settings.is_null());
            if !a.updater.busy() {
                KillTimer(hwnd, POLL_UPDATE);
            }
            match status {
                update::Status::Restart => {
                    DestroyWindow(hwnd);
                }
                update::Status::Idle => {}
                update::Status::Notice(message) | update::Status::Error(message) => {
                    MessageBoxW(
                        hwnd,
                        wide(&message).as_ptr(),
                        wide("RUNSH.PW · Обновления").as_ptr(),
                        MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
                    );
                }
            }
            0
        }
        TRAY_MSG => {
            let ev = lparam as u32;
            if ev == WM_LBUTTONDBLCLK {
                a.open_settings();
            } else if ev == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                let s = wide("Настройки");
                AppendMenuW(menu, MF_STRING, MENU_SETTINGS as usize, s.as_ptr());
                let s = wide("Перезапустить");
                AppendMenuW(menu, MF_STRING, MENU_RESTART as usize, s.as_ptr());
                let s = wide(&a.updater.label());
                AppendMenuW(menu, MF_STRING, MENU_UPDATE as usize, s.as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                let s = wide("Выход");
                AppendMenuW(menu, MF_STRING, MENU_EXIT as usize, s.as_ptr());
                let mut point: POINT = std::mem::zeroed();
                GetCursorPos(&mut point);
                SetForegroundWindow(hwnd);
                let cmd = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    point.x,
                    point.y,
                    0,
                    hwnd,
                    null(),
                ) as u16;
                DestroyMenu(menu);
                PostMessageW(hwnd, WM_NULL, 0, 0);
                match cmd {
                    MENU_SETTINGS => a.open_settings(),
                    MENU_RESTART => a.restart.store(true, Ordering::Relaxed),
                    MENU_UPDATE => {
                        a.updater.start(true);
                        SetTimer(hwnd, POLL_UPDATE, 500, None);
                    }
                    MENU_EXIT => {
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            a.stop.store(true, Ordering::Relaxed);
            if !a.settings.is_null() {
                DestroyWindow(a.settings);
            }
            let mut nd: NOTIFYICONDATAW = std::mem::zeroed();
            nd.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nd.hWnd = hwnd;
            nd.uID = TRAY_ID;
            Shell_NotifyIconW(NIM_DELETE, &nd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
fn main() {
    unsafe {
        let args: Vec<String> = std::env::args().collect();
        let base = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));

        let test = args.iter().any(|s| s == "--ui-test");
        let path = base.join("config.json");
        let config = if path.exists() {
            match Config::read(&path) {
                Ok(c) => c,
                Err(e) => {
                    MessageBoxW(
                        null_mut(),
                        wide(&format!("Не удалось прочитать config.json.\n{}", e)).as_ptr(),
                        wide("RUNSH.PW").as_ptr(),
                        MB_OK | MB_ICONERROR,
                    );
                    return;
                }
            }
        } else {
            Config {
                mode: "custom".into(),
                ..Config::default()
            }
        };
        let setup = !config.valid_id();
        let m = wide(if test {
            "Local\\RunshPresenceRust.test"
        } else {
            "Local\\RunshPresenceRust.v1"
        });
        let mutex = CreateMutexW(null(), 1, m.as_ptr());
        if mutex.is_null() {
            return;
        }
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        let after_update = args.iter().any(|arg| arg == "--after-update");
        if already_running && after_update {
            if !matches!(
                WaitForSingleObject(mutex, 30000),
                WAIT_OBJECT_0 | WAIT_ABANDONED
            ) {
                CloseHandle(mutex);
                return;
            }
        } else if already_running {
            if !test {
                let h = FindWindowW(
                    wide("RunshPresenceRustTray").as_ptr(),
                    wide("RUNSH.PW").as_ptr(),
                );
                if !h.is_null() {
                    PostMessageW(h, TRAY_MSG, 0, WM_LBUTTONDBLCLK as isize);
                }
            }
            CloseHandle(mutex);
            return;
        }
        let live = Arc::new(core::Live::default());
        *live.status.lock().unwrap() = if test {
            "Предпросмотр без отправки"
        } else if setup {
            "Нужен Application ID"
        } else {
            "Подключение…"
        };
        let stop = Arc::new(AtomicBool::new(false));
        let restart = Arc::new(AtomicBool::new(false));
        let mut a = Box::new(App {
            base: base.clone(),
            config,
            updater: update::Updater::default(),
            root: null_mut(),
            settings: null_mut(),
            controls: HashMap::new(),
            mode: 0,
            editing: Config::default(),
            page: 0,
            live: live.clone(),
            bold: null_mut(),
            icons: null_mut(),

            clock: core::SessionClock::default(),
            font: null_mut(),
            small: null_mut(),
            big: null_mut(),
            edit_brush: CreateSolidBrush(field()),
            icon: null_mut(),
            scale: 1.0,
            preview: None,
            preview_result: None,
            preview_notice: String::new(),
            app_label: String::new(),
            name_result: None,
            opened: Instant::now(),
            last_second: 0,
            stop: stop.clone(),
            restart: restart.clone(),
        });
        let instance = GetModuleHandleW(null());
        let icon_path = wide(&base.join("runsh.ico").to_string_lossy());
        a.icon = LoadImageW(
            null_mut(),
            icon_path.as_ptr(),
            IMAGE_ICON,
            32,
            32,
            LR_LOADFROMFILE,
        ) as HICON;
        if a.icon.is_null() {
            a.icon = LoadIconW(instance, 1usize as _);
        }
        let rootclass = wide("RunshPresenceRustTray");
        let settingsclass = wide("RunshPresenceRustSettings");
        for (name, proc) in [
            (
                &rootclass,
                root_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            ),
            (
                &settingsclass,
                settings_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            ),
        ] {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(proc);
            wc.hInstance = instance;
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.hIcon = a.icon;
            wc.lpszClassName = name.as_ptr();
            RegisterClassW(&wc);
        }
        let title = wide(if test { "RUNSH.PW Test" } else { "RUNSH.PW" });
        let root = CreateWindowExW(
            0,
            rootclass.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            &mut *a as *mut App as _,
        );
        if root.is_null() {
            a.log("tray window creation failed");
            return;
        }
        a.root = root;
        let mut nd: NOTIFYICONDATAW = std::mem::zeroed();
        nd.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nd.hWnd = root;
        nd.uID = TRAY_ID;
        nd.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nd.uCallbackMessage = TRAY_MSG;
        nd.hIcon = a.icon;
        let tip = wide("RUNSH.PW Rich Presence (Rust)");
        nd.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(NIM_ADD, &nd) == 0 {
            a.log("tray icon creation failed");
            return;
        }
        a.log("tray running");
        if !test {
            if after_update {
                update::refresh_registration(&base);
            }
            SetTimer(root, CHECK_UPDATES, 8000, None);
        }
        let mut w = None;
        {
            let (b, s, l) = (base.clone(), stop.clone(), live.clone());
            thread::spawn(move || core::monitor(b, s, l, test));
        }
        if !test {
            let b = base.clone();
            let s = stop.clone();
            let r = restart.clone();
            w = Some(thread::spawn(move || core::worker(b, s, r, live)));
        }
        if setup || args.iter().any(|s| s == "--settings" || s == "--ui-test") {
            a.open_settings();
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if !a.settings.is_null() && IsDialogMessageW(a.settings, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        stop.store(true, Ordering::Relaxed);
        if let Some(w) = w {
            let _ = w.join();
        }
        if !a.font.is_null() {
            DeleteObject(a.font);
            DeleteObject(a.small);
            DeleteObject(a.big);
            DeleteObject(a.bold);
            DeleteObject(a.icons);
        }
        DeleteObject(a.edit_brush);
        ReleaseMutex(mutex);
        CloseHandle(mutex);
    }
}
