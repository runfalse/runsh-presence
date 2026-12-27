//! Resolve public artwork for the selected music session without uploading files.
use crate::{
    core::{http_get, Config, Mode, Sources},
    media::Track,
    Preview,
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    fmt::Write,
    io::Cursor,
    sync::{
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq)]
pub struct Cover {
    pub url: String,
    pub caption: String,
    pub pixels: Vec<u8>,
}

pub fn selected<'a>(cfg: &Config, mode: Mode, track: Option<&'a Track>) -> Option<&'a Cover> {
    let track = track?;
    if mode != Mode::Music || !cfg.music_cover || track.video {
        return None;
    }
    track.cover.as_deref()
}

// Do not include playback position or the local player identifier in the catalog key.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Song {
    artist: String,
    title: String,
    album: String,
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .map(|ch| if ch == 'ё' { 'е' } else { ch })
        .collect()
}

fn primary_artist(artist: &str) -> &str {
    let mut name = artist;
    for sep in [", ", "; ", " feat. ", " feat ", " ft. ", " & ", " x "] {
        if let Some((first, _)) = name.split_once(sep) {
            name = first;
        }
    }
    name.trim()
}

impl Song {
    fn from_track(track: &Track) -> Option<Self> {
        if track.video {
            return None;
        }
        let mut artist = track.artist.trim().trim_end_matches(" - Topic").trim();
        let mut title = track.title.trim();
        for sep in [" - ", " – ", " — "] {
            if let Some((prefix, rest)) = title.split_once(sep) {
                if artist.is_empty() {
                    // Some players only supply a single "Artist - Title" field.
                    artist = prefix.trim();
                    title = rest.trim();
                    break;
                } else if normalize(prefix) == normalize(artist) {
                    title = rest.trim();
                }
            }
        }
        for suffix in [
            " (Official Audio)",
            " (Official Music Video)",
            " (Official Video)",
            " (Lyrics)",
        ] {
            title = title.trim_end_matches(suffix);
        }
        if normalize(artist).is_empty()
            || normalize(title).is_empty()
            || artist.chars().count() > 128
            || title.chars().count() > 192
            || [artist, title].iter().any(|s| {
                s.contains("://")
                    || s.contains('\\')
                    || s.starts_with('/')
                    || s.chars().any(char::is_control)
            })
        {
            return None;
        }
        Some(Self {
            artist: artist.into(),
            title: title.into(),
            album: track.album.trim().into(),
        })
    }

    fn search_url(&self) -> String {
        let term = format!("{} {}", primary_artist(&self.artist), self.title);
        let mut url = String::from("https://api.deezer.com/search?q=");
        for b in term.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                url.push(b as char)
            } else {
                write!(url, "%{b:02X}").unwrap()
            }
        }
        url.push_str("&limit=20");
        url
    }
}

fn trusted_image(url: &str) -> bool {
    let Some(path) = url.strip_prefix("https://cdn-images.dzcdn.net/images/cover/") else {
        return false;
    };
    path.len() < 180
        && path.ends_with(".jpg")
        && !path.contains("..")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._".contains(&b))
}

// Prefer the exact release, keeping Deezer's result order on ties. Do not
// substitute the first search result if the artist or title does not match.
fn choose(song: &Song, response: &Value) -> Option<(String, String)> {
    let title = normalize(&song.title);
    let artist = normalize(&song.artist);
    let first = normalize(primary_artist(&song.artist));
    let album = normalize(&song.album);
    let mut best = None;
    let mut best_score = 0;
    for item in response["data"].as_array()? {
        let name = normalize(item["artist"]["name"].as_str().unwrap_or(""));
        if name.is_empty() || (name != artist && name != first) {
            continue;
        }
        let full = normalize(item["title"].as_str().unwrap_or("")) == title;
        let short = normalize(item["title_short"].as_str().unwrap_or("")) == title;
        let record = &item["album"];
        let release = record["title"].as_str().unwrap_or("");
        let same_album = !album.is_empty() && normalize(release) == album;
        if !(full || short && same_album) {
            continue;
        }
        let Some(url) = ["cover_big", "cover_medium"]
            .iter()
            .filter_map(|field| record[*field].as_str())
            .find(|url| trusted_image(url))
        else {
            continue;
        };
        let score = 1 + 4 * u8::from(same_album) + 2 * u8::from(full) + u8::from(name == artist);
        if score > best_score {
            best_score = score;
            let caption = if release.trim().is_empty() {
                &song.title
            } else {
                release
            };
            best = Some((url.to_owned(), format!("{} · {}", song.artist, caption)));
        }
    }
    best
}

fn lookup(song: &Song) -> Option<Arc<Cover>> {
    let bytes = http_get(&song.search_url(), 512 * 1024).ok()?;
    let data: Value = serde_json::from_slice(&bytes).ok()?;
    let (url, caption) = choose(song, &data)?;
    let bytes = http_get(&url, 2 * 1024 * 1024).ok()?;
    let reader = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Jpeg);
    let (width, height) = reader.into_dimensions().ok()?;
    if width > 1024 || height > 1024 || width == 0 || height == 0 {
        return None;
    }
    let pixels = Preview::get(bytes).ok()?.frames.into_iter().next()?;
    Some(Arc::new(Cover {
        url,
        caption,
        pixels,
    }))
}

struct Entry {
    song: Song,
    cover: Option<Arc<Cover>>,
    expires: Instant,
}

#[derive(Default)]
pub struct Cache {
    entries: VecDeque<Entry>,
    pending: Option<(Song, Receiver<Option<Arc<Cover>>>)>,
}
impl Cache {
    fn collect(&mut self) {
        let Some((song, rx)) = &self.pending else {
            return;
        };
        let cover = match rx.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let ttl = if cover.is_some() { 3600 } else { 120 };
        self.entries.push_front(Entry {
            song: song.clone(),
            cover,
            expires: Instant::now() + Duration::from_secs(ttl),
        });
        self.entries.truncate(32);
        self.pending = None;
    }

    pub fn attach(&mut self, cfg: &Config, sources: &mut Sources) {
        self.collect();
        if !cfg.enabled || !cfg.music_cover || !cfg.needs_media() || !cfg.valid_id() {
            return;
        }
        let Some(song) = sources.select(cfg).1.and_then(Song::from_track) else {
            return;
        };
        self.entries.retain(|entry| entry.expires > Instant::now());
        if let Some(hit) = self.entries.iter().find(|entry| entry.song == song) {
            for track in &mut sources.tracks {
                if Song::from_track(track).as_ref() == Some(&song) {
                    track.cover = hit.cover.clone();
                }
            }
        } else if self.pending.is_none() {
            // One in-flight lookup. A late result only applies to its own song.
            let (tx, rx) = mpsc::channel();
            self.pending = Some((song.clone(), rx));
            thread::spawn(move || {
                let _ = tx.send(lookup(&song));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::activity;
    use serde_json::json;

    const URL: &str = "https://cdn-images.dzcdn.net/images/cover/abcdef/500x500-000000-80-0-0.jpg";
    fn track() -> Track {
        Track {
            title: "Группа крови".into(),
            artist: "Кино".into(),
            album: "Группа крови".into(),
            player: "Example.exe".into(),
            ..Default::default()
        }
    }
    fn config() -> Config {
        Config {
            application_id: "123456789012345678".into(),
            mode: "music".into(),
            image_key: "my_image".into(),
            image_text: "custom".into(),
            ..Default::default()
        }
    }
    fn cover() -> Arc<Cover> {
        Arc::new(Cover {
            url: URL.into(),
            caption: "Кино · Группа крови".into(),
            pixels: Vec::new(),
        })
    }
    #[test]
    fn exact_album_wins_and_wrong_matches_are_rejected() {
        let song = Song::from_track(&track()).unwrap();
        let other = "https://cdn-images.dzcdn.net/images/cover/abcdef/250x250.jpg";
        let result = |artist: &str, title: &str, album: &str, url: &str| json!({"artist":{"name":artist},"title":title,"album":{"title":album,"cover_big":url}});
        let mut data = json!({"data":[
          result("Другая группа","Группа крови","Группа крови",URL),
          result("Кино","Другая песня","Группа крови",URL),
          result("Кино","Группа крови","Группа крови","https://cdn-images.dzcdn.net.invalid/images/cover/test.jpg")
        ]});
        assert!(choose(&song, &data).is_none());
        let items = data["data"].as_array_mut().unwrap();
        items.push(result("Кино", "Группа крови", "Сборник", other));
        items.push(result("КИНО", "Группа крови", "Группа крови", URL));
        assert_eq!(choose(&song, &data).unwrap().0, URL);
    }
    #[test]
    fn query_escapes_utf8_and_preserves_no_player_details() {
        let input = Track {
            title: "Кино - Мир & мир? (Official Audio)".into(),
            artist: "Кино - Topic".into(),
            ..track()
        };
        let song = Song::from_track(&input).unwrap();
        assert_eq!(song.artist, "Кино");
        assert_eq!(song.title, "Мир & мир?");
        let url = song.search_url();
        assert!(url.contains("%D0%9A") && url.contains("%26") && url.contains("%3F"));
        assert!(!url.contains("Example") && !url.contains("album"));
        assert!(Song::from_track(&Track {
            artist: String::new(),
            ..track()
        })
        .is_none());
        let combined = Track {
            title: "Кино — Группа крови".into(),
            artist: String::new(),
            ..track()
        };
        assert_eq!(Song::from_track(&combined), Song::from_track(&track()));
    }
    #[test]
    fn skip_video_filters_inactive_and_disabled_lookups() {
        let mut cache = Cache::default();
        let mut sources = Sources {
            tracks: vec![track()],
            detected: Some(Mode::Game),
            ..Default::default()
        };
        for cfg in [
            Config {
                music_cover: false,
                ..config()
            },
            Config {
                enabled: false,
                ..config()
            },
            Config {
                mode: "auto".into(),
                auto_music: true,
                music_first: false,
                ..config()
            },
            Config {
                player_filter: "other".into(),
                ..config()
            },
            Config {
                mode: "custom".into(),
                ..config()
            },
        ] {
            cache.attach(&cfg, &mut sources);
            assert!(cache.pending.is_none());
        }
        sources.tracks[0].video = true;
        cache.attach(
            &Config {
                include_video: true,
                ..config()
            },
            &mut sources,
        );
        assert!(cache.pending.is_none());
    }
    #[test]
    fn stale_response_cannot_override_new_track() {
        let (tx, rx) = mpsc::channel();
        let song = Song::from_track(&track()).unwrap();
        let mut cache = Cache {
            pending: Some((song, rx)),
            ..Default::default()
        };
        let mut sources = Sources {
            tracks: vec![Track {
                title: "Вторая песня".into(),
                ..track()
            }],
            ..Default::default()
        };
        cache.entries.push_back(Entry {
            song: Song::from_track(&sources.tracks[0]).unwrap(),
            cover: None,
            expires: Instant::now() + Duration::from_secs(30),
        });
        tx.send(Some(cover())).unwrap();
        cache.attach(&config(), &mut sources);
        assert!(sources.tracks[0].cover.is_none());
        assert!(cache.pending.is_none());
        sources.tracks[0] = track();
        let c = Config {
            mode: "auto".into(),
            auto_music: true,
            ..config()
        };
        cache.attach(&c, &mut sources);
        let (mode, t) = sources.select(&c);
        let a = activity(&c, mode, 12, 14, None, t);
        assert_eq!(a["assets"]["large_image"], URL);
        assert_eq!(a["assets"]["large_text"], "Кино · Группа крови");
        assert_eq!(a["timestamps"]["start"], 12);
        assert_eq!(a["type"], 2);
    }
    #[test]
    fn configured_image_is_preserved_as_fallback() {
        let mut t = track();
        t.cover = Some(cover());
        let c = config();
        let image = |c: &Config, m, t: &Track| {
            activity(c, m, 1, 1, None, Some(t))["assets"]["large_image"].clone()
        };
        assert_eq!(image(&c, Mode::Music, &t), URL);
        assert_eq!(image(&c, Mode::Game, &t), "my_image");
        assert_eq!(
            image(
                &Config {
                    music_cover: false,
                    ..config()
                },
                Mode::Music,
                &t
            ),
            "my_image"
        );
        t.video = true;
        assert_eq!(image(&c, Mode::Music, &t), "my_image");
        assert_eq!(image(&c, Mode::Music, &track()), "my_image");
    }
    #[test]
    #[ignore = "requires Deezer catalog and cover CDN"]
    fn real_cover_and_discord_payload() {
        for t in [
            track(),
            Track {
                artist: "Daft Punk".into(),
                title: "One More Time".into(),
                album: "Discovery".into(),
                ..Default::default()
            },
        ] {
            let song = Song::from_track(&t).unwrap();
            let art = lookup(&song).expect("catalog lookup and JPEG decoding");
            assert_eq!(art.pixels.len(), 94 * 94 * 4);
            let mut t = t;
            t.cover = Some(art.clone());
            let a = activity(&config(), Mode::Music, 123, 128, None, Some(&t));
            assert_eq!(a["assets"]["large_image"], art.url);
            assert!(trusted_image(&art.url));
        }
    }
}
