//! Windows exposes metadata for the active media sessions, without microphone access.
use crate::core::timestamp;
use windows::{
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackType,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub player: String,
    pub video: bool,
    pub timeline: Option<(u64, u64)>,
    pub cover: Option<std::sync::Arc<crate::cover::Cover>>,
}

fn timeline(session: &Session) -> Option<(u64, u64)> {
    let t = session.GetTimelineProperties().ok()?;
    let origin = t.StartTime().ok()?.Duration;
    let length = (t.EndTime().ok()?.Duration.checked_sub(origin)? / 10_000_000) as u64;
    let pos = t.Position().ok()?.Duration.checked_sub(origin)? / 10_000_000;
    if !(1..=86400).contains(&length) || pos < 0 {
        return None;
    }
    let updated = t.LastUpdatedTime().ok()?.UniversalTime / 10_000_000 - 11644473600;
    let now = timestamp();
    let elapsed = now.saturating_sub(updated.max(0) as u64);
    let offset = pos as u64 + elapsed;
    if offset >= length {
        return None;
    }
    let start = now.checked_sub(offset)?;
    Some((start, start + length))
}

fn read(session: Session) -> Option<Track> {
    let info = session.GetPlaybackInfo().ok()?;
    if info.PlaybackStatus().ok()? != Status::Playing {
        return None;
    }
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let video = info
        .PlaybackType()
        .or_else(|_| props.PlaybackType())
        .and_then(|v| v.Value())
        .ok()
        == Some(MediaPlaybackType::Video);
    let artist = props.Artist().unwrap_or_default().to_string();
    Some(Track {
        title: title.trim().into(),
        artist: if artist.trim().is_empty() {
            props.AlbumArtist().unwrap_or_default().to_string()
        } else {
            artist
        },
        album: props.AlbumTitle().unwrap_or_default().to_string(),
        player: session
            .SourceAppUserModelId()
            .unwrap_or_default()
            .to_string(),
        video,
        timeline: timeline(&session),
        cover: None,
    })
}

pub struct Reader {
    manager: Option<Manager>,
    initialized: bool,
}
impl Reader {
    pub fn new() -> Self {
        Self {
            manager: None,
            initialized: unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok(),
        }
    }
    pub fn playing(&mut self) -> windows::core::Result<Vec<Track>> {
        if self.manager.is_none() {
            self.manager = Some(Manager::RequestAsync()?.join()?);
        }
        let sessions = match self.manager.as_ref().unwrap().GetSessions() {
            Ok(s) => s,
            Err(e) => {
                self.manager = None;
                return Err(e);
            }
        };
        Ok(sessions.into_iter().filter_map(read).collect())
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.manager = None;
        if self.initialized {
            unsafe { RoUninitialize() }
        }
    }
}
