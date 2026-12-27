use super::*;
const LINE: u32 = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
const CENTER: u32 = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
unsafe fn bitmap(dc: HDC, r: RECT, w: i32, h: i32, data: &[u8]) {
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    SetStretchBltMode(dc, HALFTONE);
    StretchDIBits(
        dc,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        0,
        0,
        w,
        h,
        data.as_ptr() as _,
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
fn duration(t: u64) -> String {
    if t < 3600 {
        format!("{:02}:{:02}", t / 60, t % 60)
    } else {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}
impl App {
    pub unsafe fn draw_button(&self, d: &DRAWITEMSTRUCT) {
        let dc = d.hDC;
        let id = d.CtlID as u16;
        let r = d.rcItem;
        let active = match id {
            200..=205 => (id - MODE_BASE) as usize == self.mode,
            230..=234 => (id - TAB) as usize == self.page,
            240..=243 => KINDS[(id - KIND) as usize].1 == self.editing.activity_type,
            _ => false,
        };
        let pressed = d.itemState & ODS_SELECTED != 0;
        let focus = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
        let scale = |v| self.px(v);
        let h = r.bottom;
        let text = match id {
            MINIMIZE => "–".into(),
            CLOSE => "×".into(),
            PORTAL => "Открыть Developer Portal  ↗".into(),
            JUMP => {
                if self.mode == 1 {
                    "Настроить правила  →".into()
                } else {
                    "Настроить музыку  →".into()
                }
            }
            _ => self.get(id),
        };
        let backdrop = if matches!(
            id,
            MINIMIZE | CLOSE | SAVE | CANCEL | TIMER | ENABLED | AUTO_UPDATE
        ) {
            bg()
        } else {
            panel()
        };
        fill(dc, r, backdrop);
        if (TIMER..=VIDEO).contains(&id) || matches!(id, AUTO_UPDATE | MUSIC_COVER) {
            let on = match id {
                TIMER => self.editing.show_timer,
                ENABLED => self.editing.enabled,
                FIRST => self.editing.music_first,
                VIDEO => self.editing.include_video,
                AUTO_UPDATE => self.editing.auto_update,
                MUSIC_COVER => self.editing.music_cover,
                _ => self.editing.auto_music,
            };
            let y = (h - scale(22)) / 2;
            let color = if on { accent() } else { rgb(65, 68, 76) };
            rounded(
                dc,
                RECT {
                    left: 0,
                    top: y,
                    right: scale(40),
                    bottom: y + scale(22),
                },
                color,
                color,
                scale(22),
            );
            let x = scale(if on { 21 } else { 3 });
            let dot = fg();
            rounded(
                dc,
                RECT {
                    left: x,
                    top: y + scale(3),
                    right: x + scale(16),
                    bottom: y + scale(19),
                },
                dot,
                dot,
                scale(16),
            );
            txt(
                dc,
                RECT {
                    left: scale(52),
                    ..r
                },
                &text,
                self.font,
                if focus { accent() } else { fg() },
                LINE,
            );
            return;
        }
        let tab = (TAB..TAB + 5).contains(&id);
        if tab {
            if active {
                fill(
                    dc,
                    RECT {
                        top: h - scale(2),
                        ..r
                    },
                    accent(),
                );
            }
            txt(
                dc,
                r,
                &text,
                if active { self.bold } else { self.font },
                if active || focus { accent() } else { muted() },
                CENTER,
            );
            return;
        }
        if id == PORTAL {
            txt(
                dc,
                r,
                &text,
                self.small,
                accent(),
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
            return;
        }
        let primary = active || id == SAVE;
        let color = if pressed {
            rgb(196, 64, 33)
        } else if primary {
            accent()
        } else {
            field()
        };
        let line = if focus {
            fg()
        } else if primary {
            accent()
        } else {
            border()
        };
        rounded(dc, r, color, line, scale(15));
        txt(
            dc,
            r,
            &text,
            if primary { self.bold } else { self.font },
            fg(),
            CENTER,
        );
    }
    pub unsafe fn render(&mut self, dc: HDC) {
        let c = self.draft();
        let sources = self.live.draft_sources.lock().unwrap().clone();
        let (mode, track) = sources.select(&c);
        let now = core::timestamp();
        let start = self.clock.update(mode, track, now);
        let a = core::activity(
            &c,
            mode,
            start,
            now,
            *self.live.online.lock().unwrap(),
            track,
        );
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let label = |x, y, w, s: &str| txt(dc, r(x, y, w, 20), s, self.small, muted(), LINE);
        let body = |x, y, w, s: &str| txt(dc, r(x, y, w, 72), s, self.font, muted(), DT_WORDBREAK);
        let title = |x, y, w, s: &str| txt(dc, r(x, y, w, 30), s, self.big, fg(), LINE);
        fill(dc, r(0, 0, WIDTH, HEIGHT), bg());
        rounded(dc, r(0, 0, WIDTH, HEIGHT), bg(), border(), self.px(32));
        rounded(dc, r(27, 27, 55, 55), field(), accent(), self.px(16));
        txt(dc, r(28, 26, 54, 49), ">_", self.big, accent(), CENTER);
        txt(
            dc,
            r(99, 13, 545, 21),
            "RUNSH.PW / DESKTOP · RUST",
            self.small,
            accent(),
            LINE,
        );
        txt(
            dc,
            r(98, 33, 575, 38),
            "Rich Presence Studio",
            self.big,
            fg(),
            LINE,
        );
        label(100, 72, 540, "Собери собственную активность Discord");
        let status = *self.live.status.lock().unwrap();
        let color = if status.starts_with("Подключено") {
            accent()
        } else {
            muted()
        };
        txt(
            dc,
            r(631, 21, 252, 31),
            &format!("●   {}", status),
            self.small,
            color,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
        fill(dc, r(27, 103, 978, 1), rgb(70, 51, 48));
        rounded(dc, r(24, 115, 574, 602), panel(), border(), self.px(24));
        rounded(dc, r(614, 115, 394, 602), panel(), border(), self.px(24));
        fill(dc, r(44, 168, 534, 1), border());
        let section = |x, y, w, s: &str| txt(dc, r(x, y, w, 22), s, self.bold, accent(), LINE);
        section(
            44,
            190,
            535,
            [
                "01  АКТИВНОСТЬ",
                "02  МУЗЫКА",
                "03  АВТОМАТИЧЕСКИЙ РЕЖИМ",
                "04  ОФОРМЛЕНИЕ",
                "05  КНОПКИ",
            ][self.page],
        );
        for &(page, _, name, y, x, w) in FIELDS {
            if self.visible(page) {
                label(x + 1, y, w, name);
                rounded(dc, r(x, y + 24, w, 40), field(), border(), self.px(16));
            }
        }
        match self.page {
            0 => {
                label(44, 225, 340, "Режим активности");
                match self.mode {
                    0 => label(44, 471, 450, "Тип активности в Discord"),
                    1 => {
                        title(44, 327, 525, "Автоматическое переключение");
                        body(
                            44,
                            376,
                            529,
                            if c.auto_music {
                                if c.music_first {
                                    "Сначала музыка, затем игра и редактор кода. Когда всё закрыто, включается отдых."
                                } else {
                                    "Игра важнее музыки. Дальше идут редактор кода и режим отдыха."
                                }
                            } else {
                                "Игра имеет приоритет над редактором кода. Если оба закрыты, включается отдых. Музыку можно добавить на вкладке «Музыка»."
                            },
                        );
                    }
                    2 => {
                        title(44, 327, 520, "Сейчас играет");
                        body(44,376,525,"Windows передаёт название трека и исполнителя. При паузе или остановке плеера активность скрывается.");
                    }
                    _ => body(
                        44,
                        488,
                        525,
                        "Эти же строки используются при автоматическом переключении режима.",
                    ),
                }
                fill(dc, r(44, 556, 534, 1), border());
                section(44, 574, 535, "DISCORD  /  ПОДКЛЮЧЕНИЕ");
            }
            1 => {
                label(
                    44,
                    622,
                    530,
                    "Шаблоны     {title}    {artist}    {album}    {player}",
                );
                label(
                    44,
                    650,
                    530,
                    "Пустой фильтр разрешает все плееры, включая браузеры.",
                );
                label(
                    44,
                    677,
                    530,
                    "Для обложки Deezer получит исполнителя и название трека.",
                );
            }
            2 => {
                label(
                    44,
                    239,
                    530,
                    "Имена процессов через запятую, как в диспетчере задач Windows.",
                );
                body(44,470,528,"Укажите программы, при запуске которых нужно менять статус. Для каждого списка можно задать свой текст на вкладке «Активность».");
                label(44, 563, 530, "Порядок выбора");
                txt(
                    dc,
                    r(44, 592, 530, 30),
                    if !c.auto_music {
                        "Игра   →   Код   →   Отдых"
                    } else if c.music_first {
                        "Музыка   →   Игра   →   Код   →   Отдых"
                    } else {
                        "Игра   →   Музыка   →   Код   →   Отдых"
                    },
                    self.bold,
                    accent(),
                    LINE,
                );
            }
            3 => {
                label(
                    44,
                    239,
                    530,
                    "Оставьте поле пустым, чтобы убрать изображение.",
                );
                body(
                    44,
                    537,
                    526,
                    if self.preview_notice.is_empty() {
                        "Для предпросмотра доступны PNG, JPEG, GIF и WebP до 4 МБ. Ключи ассетов отображаются в Discord."
                    } else {
                        &self.preview_notice
                    },
                );
            }
            _ => {
                label(
                    44,
                    239,
                    530,
                    "До двух кнопок. Оставьте оба поля пустыми, чтобы убрать кнопку.",
                );
                body(44, 632, 530, "В Discord кнопки видны другим пользователям.");
            }
        }

        let kind = if a.is_null() {
            2
        } else {
            a["type"].as_u64().unwrap_or(0)
        };
        let verb = match kind {
            2 => "СЛУШАЕТ",
            3 => "СМОТРИТ",
            5 => "СОРЕВНУЕТСЯ",
            _ => "ИГРАЕТ В",
        };
        section(635, 136, 343, "LIVE PREVIEW");
        txt(
            dc,
            r(635, 164, 350, 23),
            "Как будет выглядеть активность",
            self.font,
            fg(),
            LINE,
        );
        let buttons = a["buttons"].as_array();
        let count = buttons.map_or(0, Vec::len) as i32;
        let bottom = 363 + count * 40;
        rounded(
            dc,
            r(632, 203, 358, bottom - 203),
            field(),
            border(),
            self.px(20),
        );
        label(646, 215, 320, verb);
        let card = r(646, 246, 94, 94);
        let artwork = crate::cover::selected(&c, mode, track);
        if let Some(cover) = artwork {
            bitmap(dc, card, 94, 94, &cover.pixels);
        } else if let Some(p) = &self.preview {
            bitmap(dc, card, 94, 94, &p.frames[p.idx]);
        } else {
            rounded(dc, card, bg(), rgb(81, 51, 44), self.px(16));
            if mode == Mode::Custom {
                txt(dc, card, ">_", self.big, accent(), CENTER)
            } else {
                txt(
                    dc,
                    card,
                    GLYPHS[match mode {
                        Mode::Custom => 0,
                        Mode::Music => 2,
                        Mode::Code => 3,
                        Mode::Game => 4,
                        Mode::Idle => 5,
                    }],
                    self.icons,
                    accent(),
                    CENTER,
                );
            }
        }
        txt(
            dc,
            r(755, 245, 219, 24),
            if c.application_id == self.config.application_id {
                &self.app_label
            } else {
                "Ваше приложение"
            },
            self.bold,
            fg(),
            LINE,
        );
        txt(
            dc,
            r(755, 270, 219, 21),
            a["details"].as_str().unwrap_or("Ожидание музыки"),
            self.small,
            fg(),
            LINE,
        );
        label(755, 292, 219, a["state"].as_str().unwrap_or(""));
        if let Some(stamp) = a["timestamps"]["start"].as_u64() {
            let elapsed = now.saturating_sub(stamp);
            let mut time = duration(elapsed);
            if let Some(end) = a["timestamps"]["end"].as_u64() {
                let total = end.saturating_sub(stamp).max(1);
                time += &format!("  /  {}", duration(total));
                fill(dc, r(646, 348, 328, 3), border());
                fill(
                    dc,
                    r(646, 348, (328 * elapsed.min(total) / total) as i32, 3),
                    accent(),
                );
            }
            txt(
                dc,
                r(755, 315, 219, 22),
                &time,
                self.small,
                rgb(77, 202, 126),
                LINE,
            );
        }
        if let Some(buttons) = buttons {
            for (i, b) in buttons.iter().enumerate() {
                let btn = r(646, 357 + i as i32 * 40, 328, 33);
                rounded(dc, btn, border(), border(), self.px(12));
                txt(
                    dc,
                    btn,
                    b["label"].as_str().unwrap_or(""),
                    self.small,
                    fg(),
                    CENTER,
                );
            }
        }
        txt(
            dc,
            r(635, bottom + 17, 350, 21),
            if artwork.is_some() {
                "●  LOCAL IPC  /  ОБЛОЖКА DEEZER"
            } else {
                "●  LOCAL IPC  /  NO TOKEN"
            },
            self.small,
            accent(),
            LINE,
        );
        fill(dc, r(634, bottom + 54, 352, 1), border());
        let (heading,description)=match mode{
 Mode::Code=>("КОД","Заголовок и проект видны в Discord. Если оставить заголовок пустым, фразы будут меняться каждую минуту."),
 Mode::Idle=>("ОТДЫХ","Этот статус появляется в режиме «Авто», когда нет подходящих программ или музыки."),
 Mode::Custom=>("СВОЙ РЕЖИМ","Задайте тип активности, заголовок и подпись. На вкладках «Оформление» и «Кнопки» можно добавить изображение и ссылки."),
 Mode::Music=>("МУЗЫКА","На вкладке «Музыка» можно выбрать плеер, изменить шаблоны и настроить приоритет над игрой."),
 Mode::Game=>("ИГРА","Настройте название игры и подпись. Для стандартного профиля Majestic RP доступен онлайн сервера Memphis.")};
        section(635, bottom + 64, 347, heading);
        body(635, bottom + 91, 346, description);
        rounded(dc, r(632, 610, 358, 88), field(), border(), self.px(18));
        txt(
            dc,
            r(649, 620, 322, 21),
            "СОВЕТ",
            self.small,
            accent(),
            LINE,
        );

        let hint = if !c.enabled {
            "Публикация выключена. Карточка видна только здесь."
        } else if !c.valid_id() {
            "Для публикации укажите Application ID из Discord Developer Portal."
        } else if sources.media_error && c.needs_media() {
            "Windows не предоставила доступ к медиасеансам."
        } else if a.is_null() {
            "Запустите воспроизведение и проверьте фильтр плеера."
        } else if c != self.config {
            "Изменения вступят в силу после сохранения."
        } else if mode == Mode::Music && c.music_cover && track.is_some_and(|t| !t.video) {
            "Если обложки в Deezer нет, появится картинка из «Оформления»."
        } else {
            "Название приложения задаётся в Discord Developer Portal."
        };
        txt(
            dc,
            r(649, 648, 324, 52),
            hint,
            self.small,
            muted(),
            DT_WORDBREAK,
        );
    }
}
