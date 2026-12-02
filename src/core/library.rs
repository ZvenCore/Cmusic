use crate::config::{atomic_write, library_cache_path};
use crate::core::types::{SortDir, SortField, TrackId, TrackMeta, TrackSource};
use crossbeam_channel::Sender;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SUPPORTED_EXTS: &[&str] = &[
    "flac", "wav", "mp3", "ogg", "oga", "opus", "m4a", "aac", "alac", "webm", "mka",
];

#[derive(Debug, Clone)]
pub enum LibraryEvent {
    CacheLoaded(Vec<TrackMeta>),
    BatchAdded(Vec<TrackMeta>),
    ScanProgress { scanned: usize },
    ScanFinished { total: usize, errors: usize },
}

#[derive(Debug, Serialize, Deserialize)]
struct LibraryCacheFile {
    version: u32,
    tracks: Vec<TrackMeta>,
}

pub fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_EXTS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

pub fn stable_track_id(path: &Path) -> TrackId {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().to_ascii_lowercase().hash(&mut hasher);
    hasher.finish()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_cache() -> HashMap<PathBuf, TrackMeta> {
    let path = library_cache_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return HashMap::new();
    };
    let Ok(cache) = serde_json::from_str::<LibraryCacheFile>(&raw) else {
        return HashMap::new();
    };
    if cache.version != 1 {
        return HashMap::new();
    }
    cache
        .tracks
        .into_iter()
        .filter_map(|t| match &t.source {
            TrackSource::Local(p) => Some((p.clone(), t)),
            _ => None,
        })
        .collect()
}

fn save_cache(tracks: &[TrackMeta]) {
    let file = LibraryCacheFile {
        version: 1,
        tracks: tracks.to_vec(),
    };
    if let Ok(bytes) = serde_json::to_vec(&file) {
        let _ = atomic_write(&library_cache_path(), &bytes);
    }
}

pub fn spawn_library_scan(
    roots: Vec<PathBuf>,
    tx: Sender<LibraryEvent>,
    cancel: Arc<AtomicBool>,
) {
    std::thread::Builder::new()
        .name("library-scanner".into())
        .spawn(move || {
            let cache = load_cache();
            if !cache.is_empty() {
                let cached_list: Vec<TrackMeta> = cache
                    .values()
                    .filter(|t| match &t.source {
                        TrackSource::Local(p) => {
                            roots.iter().any(|r| p.starts_with(r)) && p.exists()
                        }
                        _ => false,
                    })
                    .cloned()
                    .collect();
                if !cached_list.is_empty() {
                    let _ = tx.send(LibraryEvent::CacheLoaded(cached_list));
                }
            }

            let mut all_tracks: Vec<TrackMeta> = Vec::new();
            let mut batch: Vec<TrackMeta> = Vec::with_capacity(64);
            let mut scanned = 0usize;
            let mut errors = 0usize;

            let mut stack: Vec<PathBuf> = roots.iter().rev().cloned().collect();
            while let Some(dir) = stack.pop() {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if dir.is_file() {
                    if is_supported_audio(&dir) {
                        if let Some(meta) = inspect_file_with_roots(&dir, &cache, &roots) {
                            all_tracks.push(meta.clone());
                            batch.push(meta);
                            scanned += 1;
                        } else {
                            errors += 1;
                        }
                    }
                    continue;
                }

                let Ok(entries) = fs::read_dir(&dir) else {
                    errors += 1;
                    continue;
                };

                let mut subdirs = Vec::new();
                for entry in entries.flatten() {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let path = entry.path();
                    let Ok(ft) = entry.file_type() else {
                        continue;
                    };
                    // Skip symlinks / junctions to avoid directory loops.
                    if ft.is_symlink() {
                        continue;
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                        if let Ok(md) = fs::symlink_metadata(&path)
                            && (md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
                        {
                            continue;
                        }
                    }

                    if ft.is_dir() {
                        subdirs.push(path);
                    } else if ft.is_file() && is_supported_audio(&path) {
                        if let Some(meta) = inspect_file_with_roots(&path, &cache, &roots) {
                            all_tracks.push(meta.clone());
                            batch.push(meta);
                            scanned += 1;
                            if batch.len() >= 48 {
                                let _ = tx.send(LibraryEvent::BatchAdded(std::mem::take(&mut batch)));
                                let _ = tx.send(LibraryEvent::ScanProgress { scanned });
                            }
                        } else {
                            errors += 1;
                        }
                    }
                }
                subdirs.sort();
                for s in subdirs.into_iter().rev() {
                    stack.push(s);
                }
            }

            if !batch.is_empty() {
                let _ = tx.send(LibraryEvent::BatchAdded(batch));
            }
            if !all_tracks.is_empty() {
                save_cache(&all_tracks);
            }
            let _ = tx.send(LibraryEvent::ScanFinished {
                total: all_tracks.len(),
                errors,
            });
        })
        .ok();
}

pub fn inspect_file_with_roots(
    path: &Path,
    cache: &HashMap<PathBuf, TrackMeta>,
    roots: &[PathBuf],
) -> Option<TrackMeta> {
    let md = fs::metadata(path).ok()?;
    let file_size = md.len();
    let mtime_secs = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Some(existing) = cache.get(path)
        && existing.file_size == file_size
        && existing.mtime_secs == mtime_secs
    {
        let mut cached = existing.clone();
        // Refresh folder-derived metadata even for caches created by older versions.
        if cached.artist.is_empty()
            || cached.artist == "Неизвестный артист"
            || cached.album.is_empty()
        {
            let (folder_artist, folder_album) = folder_metadata(path, roots);
            if (cached.artist.is_empty() || cached.artist == "Неизвестный артист")
                && let Some(artist) = folder_artist
            {
                cached.artist = artist;
            }
            if cached.album.is_empty() {
                cached.album = folder_album.unwrap_or_default();
            }
            cached.search_haystack = format!(
                "{} {} {} {}",
                cached.title.to_lowercase(),
                cached.artist.to_lowercase(),
                cached.album.to_lowercase(),
                cached.file_name.to_lowercase()
            );
        }
        return Some(cached);
    }

    let file_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut track_number = None;
    let mut disc_number = None;
    let mut duration_ms = None;
    let mut sample_rate = None;
    let mut channels = None;
    let mut bit_depth = None;
    let mut bitrate_kbps = None;

    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        let props = tagged.properties();
        let dur = props.duration();
        if !dur.is_zero() {
            duration_ms = Some(dur.as_millis() as u64);
        }
        sample_rate = props.sample_rate();
        channels = props.channels().map(|c| c as u16);
        bit_depth = props.bit_depth();
        bitrate_kbps = props.audio_bitrate().or_else(|| props.overall_bitrate());

        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(t) = tag.title() {
                title = sanitize_text(&t);
            }
            if let Some(a) = tag.artist() {
                artist = sanitize_text(&a);
            }
            if let Some(al) = tag.album() {
                album = sanitize_text(&al);
            }
            track_number = tag.track();
            disc_number = tag.disk();
        }
    }

    // Fallback: parse "Artist - Title" from filename if tags are missing
    if title.is_empty() {
        if let Some((a, t)) = file_name.split_once(" - ") {
            if artist.is_empty() {
                artist = sanitize_text(a);
            }
            title = sanitize_text(t);
        } else {
            title = sanitize_text(&file_name);
        }
    }
    // Folder fallback for "Artist/Album/track" and "Artist/Album/Disc N/track".
    // Tags and the filename-based artist always take precedence over folder names.
    if artist.is_empty() || album.is_empty() {
        let (folder_artist, folder_album) = folder_metadata(path, roots);
        if artist.is_empty() {
            artist = folder_artist.unwrap_or_else(|| "Неизвестный артист".to_string());
        }
        if album.is_empty() {
            album = folder_album.unwrap_or_default();
        }
    }

    let codec = match ext.as_str() {
        "flac" => "FLAC",
        "wav" => "WAV",
        "mp3" => "MP3",
        "ogg" | "oga" => "OGG",
        "opus" => "OPUS",
        "m4a" | "aac" => "AAC",
        "alac" => "ALAC",
        "webm" | "mka" => "WEBM",
        _ => "AUDIO",
    }
    .to_string();

    let search_haystack = format!(
        "{} {} {} {}",
        title.to_lowercase(),
        artist.to_lowercase(),
        album.to_lowercase(),
        file_name.to_lowercase()
    );

    let first_seen_secs = cache
        .get(path)
        .map(|old| old.first_seen_secs)
        .unwrap_or_else(now_secs);

    Some(TrackMeta {
        id: stable_track_id(path),
        source: TrackSource::Local(path.to_path_buf()),
        file_name,
        title,
        artist,
        album,
        track_number,
        disc_number,
        duration_ms,
        container: ext,
        codec,
        sample_rate,
        channels,
        bit_depth,
        bitrate_kbps,
        file_size,
        mtime_secs,
        first_seen_secs,
        search_haystack,
    })
}

/// Derives metadata from the library-relative path without reading any files.
fn folder_metadata(path: &Path, roots: &[PathBuf]) -> (Option<String>, Option<String>) {
    let root = roots
        .iter()
        .filter(|root| path.starts_with(root))
        .max_by_key(|root| root.components().count());
    let Some(root) = root else {
        return (None, None);
    };
    let Ok(relative) = path.strip_prefix(root) else {
        return (None, None);
    };
    let Some(parent) = relative.parent() else {
        return (None, None);
    };

    let folders: Vec<String> = parent
        .components()
        .filter_map(|part| {
            let name = sanitize_text(&part.as_os_str().to_string_lossy());
            (!name.is_empty()).then_some(name)
        })
        .collect();
    if folders.is_empty() {
        return (None, None);
    }

    let artist = (folders.len() >= 2).then(|| folders[0].clone());
    let album_idx = if folders.len() >= 2 && is_disc_folder_name(folders.last().unwrap()) {
        folders.len() - 2
    } else {
        folders.len() - 1
    };
    let album = folders.get(album_idx).cloned();
    (artist, album)
}

fn is_disc_folder_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    ["cd", "disc", "disk", "диск"].iter().any(|prefix| {
        lower.strip_prefix(prefix).is_some_and(|rest| {
            let rest = rest.trim_start_matches([' ', '-', '_', '.', ':']);
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
        })
    })
}

pub fn sanitize_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn sort_tracks(tracks: &mut [TrackMeta], field: SortField, dir: SortDir) {
    tracks.sort_by(|a, b| {
        let ord = match field {
            SortField::Title => a
                .title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.artist.to_lowercase().cmp(&b.artist.to_lowercase())),
            SortField::Artist => a
                .artist
                .to_lowercase()
                .cmp(&b.artist.to_lowercase())
                .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                .then_with(|| a.disc_number.unwrap_or(u32::MAX).cmp(&b.disc_number.unwrap_or(u32::MAX)))
                .then_with(|| a.track_number.unwrap_or(u32::MAX).cmp(&b.track_number.unwrap_or(u32::MAX)))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
            SortField::Album => a
                .album
                .to_lowercase()
                .cmp(&b.album.to_lowercase())
                .then_with(|| a.disc_number.unwrap_or(u32::MAX).cmp(&b.disc_number.unwrap_or(u32::MAX)))
                .then_with(|| a.track_number.unwrap_or(u32::MAX).cmp(&b.track_number.unwrap_or(u32::MAX)))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
            // "Date added" means first appearance in the library; file mtime is a fallback.
            SortField::DateAdded => a
                .first_seen_secs
                .cmp(&b.first_seen_secs)
                .then_with(|| a.mtime_secs.cmp(&b.mtime_secs)),
            SortField::Duration => a
                .duration_ms
                .unwrap_or(u64::MAX)
                .cmp(&b.duration_ms.unwrap_or(u64::MAX)),
            SortField::Quality => a.quality_score().cmp(&b.quality_score()),
        };

        let directed = match dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        };
        directed.then_with(|| a.id.cmp(&b.id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_metadata_understands_artist_album_and_disc_layouts() {
        let root = if cfg!(windows) {
            PathBuf::from(r"C:\Music")
        } else {
            PathBuf::from("/music")
        };
        let roots = vec![root.clone()];

        let (artist, album) = folder_metadata(
            &root.join("ArtistA").join("AlbumB").join("song.flac"),
            &roots,
        );
        assert_eq!(artist.as_deref(), Some("ArtistA"));
        assert_eq!(album.as_deref(), Some("AlbumB"));

        let (artist, album) = folder_metadata(
            &root
                .join("ArtistA")
                .join("AlbumB")
                .join("Disc 1")
                .join("song.flac"),
            &roots,
        );
        assert_eq!(artist.as_deref(), Some("ArtistA"));
        assert_eq!(album.as_deref(), Some("AlbumB"));

        let (artist, album) = folder_metadata(&root.join("PlaylistX").join("song.flac"), &roots);
        assert_eq!(artist, None);
        assert_eq!(album.as_deref(), Some("PlaylistX"));
    }

    #[test]
    fn date_sort_puts_newest_first() {
        fn track(id: u64, first_seen_secs: u64) -> TrackMeta {
            TrackMeta {
                id,
                source: TrackSource::Local(PathBuf::from(format!("{id}.flac"))),
                file_name: format!("{id}"),
                title: format!("Track {id}"),
                artist: String::new(),
                album: String::new(),
                track_number: None,
                disc_number: None,
                duration_ms: None,
                container: "flac".into(),
                codec: "FLAC".into(),
                sample_rate: None,
                channels: None,
                bit_depth: None,
                bitrate_kbps: None,
                file_size: 0,
                mtime_secs: 0,
                first_seen_secs,
                search_haystack: String::new(),
            }
        }

        let mut tracks = vec![track(1, 100), track(2, 300), track(3, 200)];
        sort_tracks(&mut tracks, SortField::DateAdded, SortDir::Desc);
        let ids: Vec<u64> = tracks.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3, 1]);
    }
}
