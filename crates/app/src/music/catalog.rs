//! Looking a song up by name, as in the Cyborg Music app: Deezer's public
//! catalog (no account, no key) gives the title, the artist, the length
//! and the album cover; innertube.rs then finds the YouTube video that
//! plays it, once the song is picked.
//!
//! The results come at once; each cover (Deezer's 250 px) is fetched when
//! the UI first shows it (`Music::cover`). With nothing searched, the music window
//! shows Deezer's chart ("Em alta") the same way.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::Value;

/// How many songs one search shows.
const LIMIT: usize = 20;

/// How many songs the chart shows.
const CHART: usize = 24;

/// Side of the cover kept, in pixels (the cards show it at 132 px).
const COVER_PX: u32 = 192;

/// One song in the results.
#[derive(Clone)]
pub struct Found {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds (0 when Deezer does not say).
    pub duration: u32,
    pub cover_url: Option<String>,
}

fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default()
    })
}

/// The songs Deezer finds for `query`, covers included.
pub async fn search(query: &str) -> Result<Vec<Found>, String> {
    let url = reqwest::Url::parse_with_params(
        "https://api.deezer.com/search",
        &[("q", query), ("limit", &LIMIT.to_string())],
    )
    .map_err(|e| e.to_string())?;
    ask(url).await
}

/// What is most played on Deezer now, covers included.
pub async fn chart() -> Result<Vec<Found>, String> {
    let url = reqwest::Url::parse_with_params(
        "https://api.deezer.com/chart/0/tracks",
        &[("limit", CHART.to_string())],
    )
    .map_err(|e| e.to_string())?;
    ask(url).await
}

async fn ask(url: reqwest::Url) -> Result<Vec<Found>, String> {
    let v: Value = http()
        .get(url)
        .send()
        .await
        .map_err(|e| format!("rede: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Deezer: {e}"))?
        .json()
        .await
        .map_err(|e| format!("resposta do Deezer: {e}"))?;
    if let Some(msg) = v.pointer("/error/message").and_then(Value::as_str) {
        return Err(format!("Deezer: {msg}"));
    }
    Ok(parse(&v))
}

fn parse(v: &Value) -> Vec<Found> {
    let Some(items) = v["data"].as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|t| t["type"].as_str().is_none_or(|k| k == "track"))
        .filter_map(|t| {
            let title = t["title"].as_str()?.trim().to_owned();
            let artist = t.pointer("/artist/name")?.as_str()?.trim().to_owned();
            (!title.is_empty() && !artist.is_empty()).then(|| Found {
                title,
                artist,
                album: t
                    .pointer("/album/title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned(),
                duration: t["duration"].as_u64().unwrap_or(0) as u32,
                cover_url: t
                    .pointer("/album/cover_medium")
                    .and_then(Value::as_str)
                    .filter(|u| u.starts_with("https://"))
                    .map(str::to_owned),
            })
        })
        .collect()
}

/// Whether a cover's address is one the app fetches: Deezer's pictures and
/// YouTube's. A song someone else put in the queue brings its cover's
/// address along, and the app goes to no other place for it.
pub fn cover_allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let host = u.host_str().unwrap_or("");
    u.scheme() == "https"
        && (host == "i.ytimg.com"
            || host == "dzcdn.net"
            || host.ends_with(".dzcdn.net")
            || host == "api.deezer.com")
}

/// A cover, downloaded and shrunk to a square. None when it does not come
/// (or is not from Deezer or YouTube): a plain square shows instead.
pub async fn cover(url: &str) -> Option<Arc<egui::ColorImage>> {
    if !cover_allowed(url) {
        return None;
    }
    let bytes = http().get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&bytes).ok()?;
        if u64::from(img.width()) * u64::from(img.height()) > crate::images::MAX_PIXELS {
            return None;
        }
        let small = img
            .resize_to_fill(COVER_PX, COVER_PX, image::imageops::FilterType::Triangle)
            .to_rgba8();
        Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(
            [COVER_PX as usize, COVER_PX as usize],
            small.as_raw(),
        )))
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_deezers_songs() {
        let v: Value = serde_json::from_str(
            r#"{"data":[
                {"type":"track","title":"Human Nature","duration":246,
                 "artist":{"name":"Michael Jackson"},
                 "album":{"title":"Thriller","cover_medium":"https://e-cdns-images.dzcdn.net/x/250x250.jpg"}},
                {"type":"track","title":"","artist":{"name":"X"}},
                {"type":"track","title":"Sem capa","artist":{"name":"Y"},"album":{"cover_medium":"http://inseguro"}}
            ],"total":3}"#,
        )
        .unwrap();
        let f = parse(&v);
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].title.as_str(), f[0].artist.as_str(), f[0].duration), ("Human Nature", "Michael Jackson", 246));
        assert_eq!(f[0].album, "Thriller");
        assert!(f[0].cover_url.is_some());
        assert!(f[1].cover_url.is_none(), "only https covers");
    }

    #[test]
    fn covers_only_from_deezer_and_youtube() {
        assert!(cover_allowed("https://e-cdns-images.dzcdn.net/images/cover/x/250x250.jpg"));
        assert!(cover_allowed("https://cdn-images.dzcdn.net/images/cover/x/250x250.jpg"));
        assert!(cover_allowed("https://i.ytimg.com/vi/abc/mqdefault.jpg"));
        assert!(!cover_allowed("http://i.ytimg.com/vi/abc/mqdefault.jpg"));
        assert!(!cover_allowed("https://evil.example/dzcdn.net/x.jpg"));
        assert!(!cover_allowed("https://dzcdn.net.evil.example/x.jpg"));
    }
}
