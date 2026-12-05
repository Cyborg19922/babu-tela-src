//! What is the user's own in the music: the songs liked, the playlists
//! made, and what played lately. Kept on this PC only (`musica.json` in
//! the app's folder), never sent anywhere.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::catalog::Found;

/// How many songs the history keeps.
const HISTORY: usize = 100;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MyPlaylist {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub tracks: Vec<Found>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    /// Liked songs, the latest first.
    #[serde(default)]
    pub liked: Vec<Found>,
    #[serde(default)]
    pub playlists: Vec<MyPlaylist>,
    /// What played, the latest first.
    #[serde(default)]
    pub history: VecDeque<Found>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Library {
    /// The library in `path`, or an empty one (a file that does not read
    /// is kept aside as `.ruim`, not lost).
    pub fn load(path: &Path) -> Library {
        let mut lib = match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<Library>(&bytes) {
                Ok(lib) => lib,
                Err(e) => {
                    crate::logln!("música: biblioteca ilegível ({e}); guardada como .ruim");
                    let _ = std::fs::rename(path, path.with_extension("json.ruim"));
                    Library::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Library::default(),
            Err(e) => {
                crate::logln!("música: biblioteca: {e}");
                Library::default()
            }
        };
        lib.path = Some(path.to_owned());
        lib
    }

    /// Writes it down (a new file, then put in place of the old one).
    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let tmp = path.with_extension("json.novo");
        let written = serde_json::to_vec_pretty(self)
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&tmp, bytes).map_err(|e| e.to_string()))
            .and_then(|()| std::fs::rename(&tmp, path).map_err(|e| e.to_string()));
        if let Err(e) = written {
            crate::logln!("música: não deu para salvar a biblioteca: {e}");
        }
    }

    pub fn is_liked(&self, song: &Found) -> bool {
        let key = song.key();
        self.liked.iter().any(|s| s.key() == key)
    }

    /// Likes the song, or takes the like back. Returns whether it is liked
    /// now.
    pub fn toggle_like(&mut self, song: &Found) -> bool {
        let key = song.key();
        if let Some(i) = self.liked.iter().position(|s| s.key() == key) {
            self.liked.remove(i);
            false
        } else {
            self.liked.insert(0, song.clone());
            true
        }
    }

    /// A song began: first in the history (once).
    pub fn played(&mut self, song: &Found) {
        let key = song.key();
        self.history.retain(|s| s.key() != key);
        self.history.push_front(song.clone());
        self.history.truncate(HISTORY);
    }

    /// A new playlist, empty. Returns its id.
    pub fn new_playlist(&mut self, name: &str) -> u64 {
        let id = self.playlists.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let name = name.trim();
        let name = if name.is_empty() {
            format!("Playlist {id}")
        } else {
            name.to_owned()
        };
        self.playlists.push(MyPlaylist {
            id,
            name,
            tracks: Vec::new(),
        });
        id
    }

    pub fn playlist(&self, id: u64) -> Option<&MyPlaylist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn rename_playlist(&mut self, id: u64, name: &str) {
        if let Some(p) = self.playlists.iter_mut().find(|p| p.id == id)
            && !name.trim().is_empty()
        {
            p.name = name.trim().to_owned();
        }
    }

    pub fn delete_playlist(&mut self, id: u64) {
        self.playlists.retain(|p| p.id != id);
    }

    /// Adds songs to a playlist (those already in it are not doubled).
    /// Returns how many went in.
    pub fn add_to_playlist(&mut self, id: u64, songs: &[Found]) -> usize {
        let Some(p) = self.playlists.iter_mut().find(|p| p.id == id) else {
            return 0;
        };
        let mut added = 0;
        for song in songs {
            let key = song.key();
            if !p.tracks.iter().any(|s| s.key() == key) {
                p.tracks.push(song.clone());
                added += 1;
            }
        }
        added
    }

    pub fn remove_from_playlist(&mut self, id: u64, index: usize) {
        if let Some(p) = self.playlists.iter_mut().find(|p| p.id == id)
            && index < p.tracks.len()
        {
            p.tracks.remove(index);
        }
    }

    /// Moves a playlist's song one place up (`up`) or down.
    pub fn move_in_playlist(&mut self, id: u64, index: usize, up: bool) {
        if let Some(p) = self.playlists.iter_mut().find(|p| p.id == id) {
            let to = if up { index.checked_sub(1) } else { Some(index + 1) };
            if let Some(to) = to
                && to < p.tracks.len()
                && index < p.tracks.len()
            {
                p.tracks.swap(index, to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: u64) -> Found {
        Found {
            title: format!("s{id}"),
            artist: "a".into(),
            id,
            ..Found::default()
        }
    }

    #[test]
    fn likes_playlists_and_history_go_and_come_back() {
        let dir = std::env::temp_dir().join(format!("babutela-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("musica.json");
        let mut lib = Library::load(&path);
        assert!(lib.toggle_like(&song(1)));
        assert!(lib.is_liked(&song(1)));
        let id = lib.new_playlist("  Festa ");
        assert_eq!(lib.add_to_playlist(id, &[song(1), song(2), song(1)]), 2);
        lib.move_in_playlist(id, 1, true);
        assert_eq!(lib.playlist(id).unwrap().tracks[0].id, 2);
        for i in 0..150 {
            lib.played(&song(i));
        }
        lib.played(&song(3));
        assert_eq!(lib.history.len(), HISTORY);
        assert_eq!(lib.history[0].id, 3);
        lib.save();

        let back = Library::load(&path);
        assert!(back.is_liked(&song(1)));
        assert_eq!(back.playlist(id).unwrap().name, "Festa");
        assert_eq!(back.playlist(id).unwrap().tracks.len(), 2);
        assert_eq!(back.history.len(), HISTORY);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
