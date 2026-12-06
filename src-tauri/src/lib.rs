use chrono::Utc;
mod dj_mixes;
mod error_report;

use dj_mixes::{
    dj_mixes_status, import_legacy_dj_mixes_data, open_dj_mixes_browser,
    open_traktor_link_installer, open_traktor_link_remover, start_dj_mixes, stop_dj_mixes,
    DjMixesState,
};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, ItemKey, Tag};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::default::get_probe;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;
use walkdir::WalkDir;

const AUDIO_EXTENSIONS: &[&str] = &[
    "aac", "aif", "aiff", "alac", "flac", "m4a", "mp3", "mp4", "wav",
];

#[derive(Debug, Serialize, Clone)]
struct ScanProgress {
    phase: String,
    current: usize,
    total: usize,
    path: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
struct ScanSummary {
    scan_id: String,
    root: String,
    track_count: usize,
    total_bytes: i64,
    known_runtime_seconds: f64,
    unknown_runtime_count: usize,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct TrackRow {
    path: String,
    relative_folder: String,
    filename: String,
    extension: String,
    file_size_bytes: i64,
    title: String,
    artist: String,
    album: String,
    genre: String,
    year: String,
    // Older tag backups were saved before these fields existed.
    #[serde(default)]
    comment: String,
    #[serde(default)]
    bpm: String,
    #[serde(default)]
    musical_key: String,
    // Audio quality, read during the scan.
    #[serde(default)]
    bitrate_kbps: Option<i64>,
    #[serde(default)]
    sample_rate_hz: Option<i64>,
    #[serde(default)]
    bit_depth: Option<i64>,
    duration_seconds: Option<f64>,
    proposed_bucket: String,
    live365_readiness: String,
    scan_status: String,
    metadata_dirty: bool,
    tag_write_status: String,
}

#[derive(Debug, Deserialize)]
struct TrackMetadataUpdate {
    scan_id: String,
    path: String,
    title: String,
    artist: String,
    album: String,
    genre: String,
    year: String,
    #[serde(default)]
    comment: String,
    #[serde(default)]
    bpm: String,
    #[serde(default)]
    musical_key: String,
    proposed_bucket: String,
    live365_readiness: String,
}

#[derive(Debug, Deserialize)]
struct BulkMetadataUpdate {
    scan_id: String,
    paths: Vec<String>,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
    year: Option<String>,
    comment: Option<String>,
    proposed_bucket: Option<String>,
    live365_readiness: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ExportArgs {
    format: String,
    paths: Option<Vec<String>>,
    folder: Option<String>,
    status: Option<String>,
}

#[derive(Debug, Serialize)]
struct ExportResponse {
    path: String,
}

#[derive(Debug, Deserialize)]
struct SavePlaylistArgs {
    name: String,
    paths: Vec<String>,
    format: String,
}

#[derive(Debug, Deserialize)]
struct WriteTagsArgs {
    scan_id: String,
    paths: Vec<String>,
}

#[derive(Debug, Serialize)]
struct WriteTagsResponse {
    written_count: usize,
    failed_count: usize,
    backup_path: String,
}

#[derive(Debug, Deserialize)]
struct RestoreTagsArgs {
    scan_id: String,
}

#[derive(Debug, Serialize)]
struct RestoreTagsResponse {
    restored_count: usize,
    failed_count: usize,
    backup_path: String,
}

#[derive(Debug, Serialize)]
struct LatestScanResponse {
    summary: Option<ScanSummary>,
    tracks: Vec<TrackRow>,
}

#[derive(Debug, Deserialize)]
struct ScanArgs {
    root: String,
    limit: Option<usize>,
}

#[tauri::command]
fn choose_folder() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Choose a music library folder for Crate OS")
        .pick_folder()
        .map(|path| path.to_string_lossy().to_string())
}

#[tauri::command]
fn latest_scan(app: AppHandle) -> Result<LatestScanResponse, String> {
    let conn = open_database(&app)?;
    init_database(&conn)?;
    let summary = latest_summary(&conn)?;
    let tracks = if let Some(summary) = &summary {
        tracks_for_scan(&conn, &summary.scan_id)?
    } else {
        Vec::new()
    };
    Ok(LatestScanResponse { summary, tracks })
}

#[tauri::command]
fn export_latest_scan(app: AppHandle, args: ExportArgs) -> Result<ExportResponse, String> {
    let conn = open_database(&app)?;
    init_database(&conn)?;
    let summary =
        latest_summary(&conn)?.ok_or_else(|| "Scan a folder before exporting.".to_string())?;
    let tracks = filtered_export_tracks(tracks_for_scan(&conn, &summary.scan_id)?, &args);
    if tracks.is_empty() {
        return Err("No tracks match the current export scope.".to_string());
    }
    let export_dir = exports_dir(&app)?;
    fs::create_dir_all(&export_dir).map_err(|error| error.to_string())?;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let scope = export_scope_slug(&args);
    let path = match args.format.as_str() {
        "json" => {
            let path = export_dir.join(format!("crate-os-{scope}-{stamp}.json"));
            let body = serde_json::to_string_pretty(&tracks).map_err(|error| error.to_string())?;
            fs::write(&path, body).map_err(|error| error.to_string())?;
            path
        }
        "live365" => {
            let path = export_dir.join(format!("crate-os-live365-{scope}-{stamp}.csv"));
            write_csv_export(&path, &tracks)?;
            path
        }
        "djprep" => {
            let path = export_dir.join(format!("crate-os-dj-prep-{scope}-{stamp}.csv"));
            write_dj_prep_export(&path, &tracks)?;
            path
        }
        "m3u" => {
            let path = export_dir.join(format!("crate-os-playlist-{scope}-{stamp}.m3u8"));
            write_m3u_export(&path, &tracks)?;
            path
        }
        _ => {
            let path = export_dir.join(format!("crate-os-library-{scope}-{stamp}.csv"));
            write_csv_export(&path, &tracks)?;
            path
        }
    };

    Ok(ExportResponse {
        path: path.to_string_lossy().to_string(),
    })
}

#[tauri::command]
fn save_playlist(app: AppHandle, args: SavePlaylistArgs) -> Result<ExportResponse, String> {
    let name = args.name.trim();
    if name.is_empty() {
        return Err("Give the playlist a name before saving.".to_string());
    }
    if args.paths.is_empty() {
        return Err("Add at least one track to the playlist.".to_string());
    }
    let conn = open_database(&app)?;
    init_database(&conn)?;
    let summary = latest_summary(&conn)?
        .ok_or_else(|| "Scan a folder before building a playlist.".to_string())?;
    let by_path = tracks_for_scan(&conn, &summary.scan_id)?
        .into_iter()
        .map(|track| (track.path.clone(), track))
        .collect::<HashMap<_, _>>();
    let tracks = args
        .paths
        .iter()
        .filter_map(|path| by_path.get(path).cloned())
        .filter(|track| track.scan_status != "missing")
        .collect::<Vec<_>>();
    if tracks.is_empty() {
        return Err("None of the playlist tracks are available in the latest scan.".to_string());
    }
    let playlist_dir = exports_dir(&app)?.join("playlists");
    fs::create_dir_all(&playlist_dir).map_err(|error| error.to_string())?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let slug = match slugify(name) {
        slug if slug.is_empty() => "playlist".to_string(),
        slug => slug,
    };
    let path = match args.format.as_str() {
        "csv" => {
            let path = playlist_dir.join(format!("{slug}-{stamp}.csv"));
            write_csv_export(&path, &tracks)?;
            path
        }
        _ => {
            let path = playlist_dir.join(format!("{slug}-{stamp}.m3u8"));
            write_m3u_export(&path, &tracks)?;
            path
        }
    };
    Ok(ExportResponse {
        path: path.to_string_lossy().to_string(),
    })
}

/// Opens the XTRA GOOD LABS Buy Me a Coffee page in the default browser.
#[tauri::command]
fn open_support_page() -> Result<(), String> {
    open_url("https://buymeacoffee.com/xtragoodlabs")
}

/// Keeps an error from the window in the local error log (nothing leaves the Mac).
#[tauri::command]
fn report_client_error(message: String) {
    let short: String = message.chars().take(500).collect();
    error_report::record("window", &short);
}

/// Opens the GitHub bug form, filled in with the version, the Mac and recent errors.
/// Nothing is sent unless the person submits the form.
#[tauri::command]
fn open_report_problem(app: AppHandle) -> Result<(), String> {
    open_url(&error_report::report_url(
        &app.package_info().version.to_string(),
    ))
}

#[tauri::command]
fn open_suggest_idea() -> Result<(), String> {
    open_url(&error_report::idea_url())
}

/// Shows the error log file in Finder.
#[tauri::command]
fn open_error_log() -> Result<(), String> {
    let file = error_report::log_file().ok_or("The error log is not ready yet.")?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    if !file.exists() {
        fs::write(file, "").map_err(|error| error.to_string())?;
    }
    if cfg!(target_os = "macos") {
        Command::new("open")
            .arg("-R")
            .arg(file)
            .status()
            .map_err(|error| error.to_string())?;
        Ok(())
    } else {
        open_path(file)
    }
}

#[tauri::command]
fn open_exports_folder(app: AppHandle) -> Result<(), String> {
    let export_dir = exports_dir(&app)?;
    fs::create_dir_all(&export_dir).map_err(|error| error.to_string())?;
    open_path(&export_dir)
}

#[tauri::command]
fn update_track_metadata(app: AppHandle, update: TrackMetadataUpdate) -> Result<(), String> {
    let conn = open_database(&app)?;
    init_database(&conn)?;
    conn.execute(
        "update tracks
         set title = ?1, artist = ?2, album = ?3, genre = ?4, year = ?5,
             proposed_bucket = ?6, live365_readiness = ?7,
             comment = ?8, bpm = ?9, musical_key = ?10,
             metadata_dirty = 1, tag_write_status = 'pending'
         where scan_id = ?11 and path = ?12",
        params![
            update.title,
            update.artist,
            update.album,
            update.genre,
            update.year,
            update.proposed_bucket,
            update.live365_readiness,
            update.comment,
            update.bpm,
            update.musical_key,
            update.scan_id,
            update.path,
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
fn bulk_update_tracks(app: AppHandle, update: BulkMetadataUpdate) -> Result<(), String> {
    if update.paths.is_empty() {
        return Ok(());
    }

    let conn = open_database(&app)?;
    init_database(&conn)?;
    for path in update.paths {
        if let Some(value) = &update.artist {
            conn.execute(
                "update tracks set artist = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        if let Some(value) = &update.album {
            conn.execute(
                "update tracks set album = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        if let Some(value) = &update.genre {
            conn.execute(
                "update tracks set genre = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        if let Some(value) = &update.year {
            conn.execute(
                "update tracks set year = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        if let Some(value) = &update.comment {
            conn.execute(
                "update tracks set comment = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        if let Some(value) = &update.proposed_bucket {
            conn.execute(
                "update tracks set proposed_bucket = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        if let Some(value) = &update.live365_readiness {
            conn.execute(
                "update tracks set live365_readiness = ?1 where scan_id = ?2 and path = ?3",
                params![value, update.scan_id, path],
            )
            .map_err(|error| error.to_string())?;
        }
        conn.execute(
            "update tracks set metadata_dirty = 1, tag_write_status = 'pending' where scan_id = ?1 and path = ?2",
            params![update.scan_id, path],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct TrashTrackArgs {
    scan_id: String,
    path: String,
}

/// Shows one scanned audio file selected in Finder.
#[tauri::command]
fn reveal_track_in_finder(app: AppHandle, args: TrashTrackArgs) -> Result<(), String> {
    let conn = open_database(&app)?;
    init_database(&conn)?;
    // Only files that are in this scan can be revealed.
    let track = tracks_by_paths(&conn, &args.scan_id, std::slice::from_ref(&args.path))?
        .into_iter()
        .next()
        .ok_or_else(|| "That file is not in the latest scan.".to_string())?;
    let file = Path::new(&track.path);
    if !file.exists() {
        return Err("The file is no longer there. Rescan to update the list.".to_string());
    }
    if cfg!(target_os = "macos") {
        Command::new("open")
            .arg("-R")
            .arg(file)
            .status()
            .map_err(|error| error.to_string())?;
        Ok(())
    } else {
        open_path(file.parent().unwrap_or(file))
    }
}

/// Moves a file to the Trash without Finder's sound. The default macOS method
/// asks Finder to do it, which plays the trash sound once per file, so a bulk
/// clean-up of hundreds of copies sounded like a slot machine. The quiet
/// method still puts files in the Trash; they're dragged back out instead of
/// using Finder's "Put Back".
fn move_to_trash_quietly(file: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context
        .delete(file)
        .map_err(|error| format!("Could not move to Trash: {error}"))
}

/// Moves one scanned audio file to the Trash (never a permanent delete) and drops it from the scan.
#[tauri::command]
fn move_track_to_trash(app: AppHandle, args: TrashTrackArgs) -> Result<(), String> {
    let conn = open_database(&app)?;
    init_database(&conn)?;
    trash_scanned_track(&conn, &args.scan_id, &args.path)
}

#[derive(Debug, Deserialize)]
struct TrashTracksArgs {
    scan_id: String,
    paths: Vec<String>,
}

#[derive(Debug, Serialize)]
struct TrashTracksResponse {
    moved: Vec<String>,
    failed_path: Option<String>,
    error: Option<String>,
}

/// Moves many scanned files to the Trash in one go, quietly. Stops at the
/// first file that can't be moved and reports which one.
#[tauri::command]
fn move_tracks_to_trash(
    app: AppHandle,
    args: TrashTracksArgs,
) -> Result<TrashTracksResponse, String> {
    let conn = open_database(&app)?;
    init_database(&conn)?;
    let mut moved = Vec::new();
    for path in &args.paths {
        if let Err(error) = trash_scanned_track(&conn, &args.scan_id, path) {
            return Ok(TrashTracksResponse {
                moved,
                failed_path: Some(path.clone()),
                error: Some(error),
            });
        }
        moved.push(path.clone());
        let _ = app.emit("trash-progress", moved.len());
    }
    Ok(TrashTracksResponse {
        moved,
        failed_path: None,
        error: None,
    })
}

fn trash_scanned_track(conn: &Connection, scan_id: &str, path: &str) -> Result<(), String> {
    // Only files that are in this scan can be trashed.
    let track = track_in_scan(conn, scan_id, path)?
        .ok_or_else(|| "That file is not in the latest scan.".to_string())?;
    let file = Path::new(&track.path);
    if !file.is_file() {
        return Err("The file is no longer there. Rescan to update the list.".to_string());
    }
    move_to_trash_quietly(file)?;

    conn.execute(
        "delete from tracks where scan_id = ?1 and path = ?2",
        params![scan_id, track.path],
    )
    .map_err(|error| error.to_string())?;
    let counted = track.scan_status != "missing";
    conn.execute(
        "update scans
         set track_count = max(track_count - 1, 0),
             total_bytes = max(total_bytes - ?1, 0),
             known_runtime_seconds = max(known_runtime_seconds - ?2, 0),
             unknown_runtime_count = max(unknown_runtime_count - ?3, 0)
         where id = ?4",
        params![
            if counted { track.file_size_bytes } else { 0 },
            if counted {
                track.duration_seconds.unwrap_or(0.0)
            } else {
                0.0
            },
            (counted && track.duration_seconds.is_none()) as i64,
            scan_id,
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
fn write_tags_to_files(app: AppHandle, args: WriteTagsArgs) -> Result<WriteTagsResponse, String> {
    if args.paths.is_empty() {
        return Err("Select tracks before writing tags.".to_string());
    }

    let conn = open_database(&app)?;
    init_database(&conn)?;
    let tracks = tracks_by_paths(&conn, &args.scan_id, &args.paths)?;
    if tracks.is_empty() {
        return Err("No selected tracks were found in the latest scan.".to_string());
    }

    // Back up the tags as they are in the files right now, so "restore" puts the files back.
    let on_disk = tracks
        .iter()
        .map(|track| {
            let tags = audio_tags(Path::new(&track.path));
            TrackRow {
                title: tags.title,
                artist: tags.artist,
                album: tags.album,
                genre: tags.genre,
                year: tags.year,
                comment: tags.comment,
                bpm: tags.bpm,
                musical_key: tags.musical_key,
                ..track.clone()
            }
        })
        .collect::<Vec<_>>();
    let backup_path = write_tag_backup(&app, &on_disk)?;
    let mut written_count = 0_usize;
    let mut failed_count = 0_usize;

    for track in tracks {
        if track.scan_status == "missing" {
            failed_count += 1;
            set_tag_write_status(&conn, &args.scan_id, &track.path, true, "failed_missing")?;
            continue;
        }

        match write_track_tags(&track) {
            Ok(()) => {
                written_count += 1;
                set_tag_write_status(&conn, &args.scan_id, &track.path, false, "written")?;
            }
            Err(_) => {
                failed_count += 1;
                set_tag_write_status(&conn, &args.scan_id, &track.path, true, "failed")?;
            }
        }
    }

    Ok(WriteTagsResponse {
        written_count,
        failed_count,
        backup_path: backup_path.to_string_lossy().to_string(),
    })
}

#[tauri::command]
fn restore_latest_tag_backup(
    app: AppHandle,
    args: RestoreTagsArgs,
) -> Result<RestoreTagsResponse, String> {
    let backup_path =
        latest_tag_backup_path(&app)?.ok_or_else(|| "No tag backup exists yet.".to_string())?;
    let body = fs::read_to_string(&backup_path).map_err(|error| error.to_string())?;
    let tracks: Vec<TrackRow> = serde_json::from_str(&body).map_err(|error| error.to_string())?;
    if tracks.is_empty() {
        return Err("Latest tag backup is empty.".to_string());
    }

    let conn = open_database(&app)?;
    init_database(&conn)?;
    let mut restored_count = 0_usize;
    let mut failed_count = 0_usize;

    for track in tracks {
        if track.scan_status == "missing" {
            failed_count += 1;
            continue;
        }

        match write_track_tags(&track) {
            Ok(()) => {
                restored_count += 1;
                restore_catalog_metadata(&conn, &args.scan_id, &track)?;
            }
            Err(_) => {
                failed_count += 1;
                set_tag_write_status(&conn, &args.scan_id, &track.path, true, "restore_failed")?;
            }
        }
    }

    Ok(RestoreTagsResponse {
        restored_count,
        failed_count,
        backup_path: backup_path.to_string_lossy().to_string(),
    })
}

#[tauri::command]
async fn scan_library(
    app: AppHandle,
    root: String,
    limit: Option<usize>,
) -> Result<ScanSummary, String> {
    let args = ScanArgs { root, limit };
    tauri::async_runtime::spawn_blocking(move || scan_library_blocking(app, args))
        .await
        .map_err(|error| error.to_string())?
}

fn scan_library_blocking(app: AppHandle, args: ScanArgs) -> Result<ScanSummary, String> {
    let root = PathBuf::from(&args.root);
    if !root.is_dir() {
        return Err(format!(
            "Crate OS can't find the folder {}. If it's on an external drive, check that the drive is plugged in and shows up in Finder, then choose the folder again with Browse.",
            root.display()
        ));
    }

    if let Err(error) = fs::read_dir(&root) {
        return Err(folder_access_message(&root, &error));
    }

    let mut files = Vec::new();
    let mut unreadable_folders = 0_usize;
    let mut first_unreadable: Option<String> = None;
    let walker = WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || !is_hidden_system_entry(entry.path()));
    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                // Don't hide these: on macOS a blocked drive shows up here.
                unreadable_folders += 1;
                if first_unreadable.is_none() {
                    first_unreadable = error.path().map(|path| path.to_string_lossy().to_string());
                }
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        if is_audio_file(entry.path()) {
            files.push(entry.path().to_path_buf());
            if files.len() % 250 == 0 {
                let _ = app.emit(
                    "scan-progress",
                    ScanProgress {
                        phase: "discovering".to_string(),
                        current: files.len(),
                        total: 0,
                        path: Some(entry.path().to_string_lossy().to_string()),
                    },
                );
            }
            if args.limit.is_some_and(|limit| files.len() >= limit) {
                break;
            }
        }
    }

    if files.is_empty() {
        if unreadable_folders > 0 {
            return Err(format!(
                "Crate OS couldn't open {unreadable_folders} folder(s) on this drive{}, so no music was found. {}",
                first_unreadable
                    .map(|path| format!(" (for example {path})"))
                    .unwrap_or_default(),
                PERMISSION_HELP
            ));
        }
        return Err(format!(
            "No music files were found in {}. Crate OS looks for {} files. Check that this is the folder that holds your music.",
            root.display(),
            AUDIO_EXTENSIONS.join(", ")
        ));
    }

    let total = files.len();
    let scan_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let mut tracks = Vec::new();
    let mut total_bytes = 0_i64;
    let conn = open_database(&app)?;
    init_database(&conn)?;
    let previous_tracks = latest_tracks_for_root(&conn, &args.root)?;
    let previous_by_path = previous_tracks
        .into_iter()
        .map(|track| (track.path.clone(), track))
        .collect::<HashMap<_, _>>();
    let mut current_paths = HashSet::new();

    // Sending every file to the screen re-rendered it thousands of times a
    // second on a big drive; a few updates a second is plenty.
    let mut last_progress = std::time::Instant::now() - std::time::Duration::from_secs(1);
    for (index, file) in files.iter().enumerate() {
        let is_last = index + 1 == total;
        if is_last || last_progress.elapsed() >= std::time::Duration::from_millis(150) {
            last_progress = std::time::Instant::now();
            let _ = app.emit(
                "scan-progress",
                ScanProgress {
                    phase: "scanning".to_string(),
                    current: index + 1,
                    total,
                    path: Some(file.to_string_lossy().to_string()),
                },
            );
        }

        // One unreadable file (unplugged mid-scan, odd permissions) shouldn't sink the whole scan.
        let Ok(metadata) = fs::metadata(file) else {
            continue;
        };
        let size = metadata.len() as i64;
        total_bytes += size;
        let mut track = track_from_path(&root, file, size);
        if let Some(previous) = previous_by_path.get(&track.path) {
            if previous.metadata_dirty {
                track.artist = previous.artist.clone();
                track.album = previous.album.clone();
                track.genre = previous.genre.clone();
                track.year = previous.year.clone();
                track.title = previous.title.clone();
                track.comment = previous.comment.clone();
                track.bpm = previous.bpm.clone();
                track.musical_key = previous.musical_key.clone();
                track.metadata_dirty = previous.metadata_dirty;
                track.tag_write_status = previous.tag_write_status.clone();
            } else {
                track.artist = fallback_text(&track.artist, &previous.artist);
                track.album = fallback_text(&track.album, &previous.album);
                track.genre = fallback_text(&track.genre, &previous.genre);
                track.year = fallback_text(&track.year, &previous.year);
                track.title = fallback_text(&track.title, &previous.title);
                track.comment = fallback_text(&track.comment, &previous.comment);
                track.bpm = fallback_text(&track.bpm, &previous.bpm);
                track.musical_key = fallback_text(&track.musical_key, &previous.musical_key);
                track.tag_write_status = "synced".to_string();
            }
            track.proposed_bucket = previous.proposed_bucket.clone();
            track.live365_readiness = previous.live365_readiness.clone();
            track.scan_status = if previous.file_size_bytes != track.file_size_bytes {
                "changed".to_string()
            } else {
                "unchanged".to_string()
            };
        }
        current_paths.insert(track.path.clone());
        tracks.push(track);
    }

    for previous in previous_by_path.values() {
        if !current_paths.contains(&previous.path) {
            let mut missing = previous.clone();
            missing.scan_status = "missing".to_string();
            tracks.push(missing);
        }
    }

    let known_runtime_seconds = tracks
        .iter()
        .filter(|track| track.scan_status != "missing")
        .filter_map(|track| track.duration_seconds)
        .sum::<f64>();
    let unknown_runtime_count = tracks
        .iter()
        .filter(|track| track.scan_status != "missing")
        .filter(|track| track.duration_seconds.is_none())
        .count();

    save_scan(
        &conn,
        &scan_id,
        &args.root,
        &started_at,
        total_bytes,
        &tracks,
    )?;
    let summary = ScanSummary {
        scan_id,
        root: args.root,
        track_count: tracks.len(),
        total_bytes,
        known_runtime_seconds,
        unknown_runtime_count,
    };
    let _ = app.emit(
        "scan-progress",
        ScanProgress {
            phase: "saved".to_string(),
            current: tracks.len(),
            total: tracks.len(),
            path: None,
        },
    );
    Ok(summary)
}

fn track_from_path(root: &Path, file: &Path, size: i64) -> TrackRow {
    let filename = file
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let extension = file
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let file_stem_title = file
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| filename.clone());
    let relative_folder = file
        .parent()
        .and_then(|parent| parent.strip_prefix(root).ok())
        .map(|folder| {
            let value = folder.to_string_lossy().to_string();
            if value.is_empty() {
                "(root)".to_string()
            } else {
                value
            }
        })
        .unwrap_or_else(|| "(root)".to_string());
    let audio_tags = audio_tags(file);
    let title = fallback_text(&audio_tags.title, &file_stem_title);
    let haystack = format!("{} {} {}", file.to_string_lossy(), filename, title).to_lowercase();
    let proposed_bucket = classify(&haystack);
    let live365_readiness = "metadata_review_before_upload".to_string();

    TrackRow {
        path: file.to_string_lossy().to_string(),
        relative_folder,
        filename,
        extension,
        file_size_bytes: size,
        title,
        artist: audio_tags.artist,
        album: audio_tags.album,
        genre: audio_tags.genre,
        year: audio_tags.year,
        comment: audio_tags.comment,
        bpm: audio_tags.bpm,
        musical_key: audio_tags.musical_key,
        bitrate_kbps: audio_tags.bitrate_kbps,
        sample_rate_hz: audio_tags.sample_rate_hz,
        bit_depth: audio_tags.bit_depth,
        duration_seconds: audio_duration_seconds(file),
        proposed_bucket,
        live365_readiness,
        scan_status: "new".to_string(),
        metadata_dirty: false,
        tag_write_status: "scanned".to_string(),
    }
}

#[derive(Default)]
struct AudioTags {
    title: String,
    artist: String,
    album: String,
    genre: String,
    year: String,
    comment: String,
    bpm: String,
    musical_key: String,
    bitrate_kbps: Option<i64>,
    sample_rate_hz: Option<i64>,
    bit_depth: Option<i64>,
}

fn audio_tags(file: &Path) -> AudioTags {
    // A damaged file can make the tag reader panic. In a big library that one
    // file used to sink the whole scan, so treat a panic like unreadable tags.
    let read = std::panic::catch_unwind(|| lofty::read_from_path(file));
    let Ok(Ok(tagged_file)) = read else {
        return AudioTags::default();
    };
    let properties = tagged_file.properties();
    let quality = AudioTags {
        bitrate_kbps: properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
            .filter(|value| *value > 0)
            .map(i64::from),
        sample_rate_hz: properties
            .sample_rate()
            .filter(|value| *value > 0)
            .map(i64::from),
        bit_depth: properties.bit_depth().map(i64::from),
        ..AudioTags::default()
    };
    let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    else {
        return quality;
    };

    AudioTags {
        title: tag
            .title()
            .map(|value| value.into_owned())
            .unwrap_or_default(),
        artist: tag
            .artist()
            .map(|value| value.into_owned())
            .unwrap_or_default(),
        album: tag
            .album()
            .map(|value| value.into_owned())
            .unwrap_or_default(),
        genre: tag
            .genre()
            .map(|value| value.into_owned())
            .unwrap_or_default(),
        year: tag
            .year()
            .map(|value| value.to_string())
            .unwrap_or_default(),
        comment: tag
            .comment()
            .map(|value| value.into_owned())
            .unwrap_or_default(),
        bpm: tag
            .get_string(&ItemKey::IntegerBpm)
            .or_else(|| tag.get_string(&ItemKey::Bpm))
            .map(|value| value.trim().to_string())
            .unwrap_or_default(),
        musical_key: tag
            .get_string(&ItemKey::InitialKey)
            .map(|value| value.trim().to_string())
            .unwrap_or_default(),
        ..quality
    }
}

fn audio_duration_seconds(file: &Path) -> Option<f64> {
    let source = File::open(file).ok()?;
    let media_source = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = file.extension().and_then(|extension| extension.to_str()) {
        hint.with_extension(extension);
    }

    let probed = get_probe()
        .format(
            &hint,
            media_source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;
    let mut format = probed.format;
    let track = format.default_track()?;
    let track_id = track.id;
    let time_base = track.codec_params.time_base?;

    if let Some(frame_count) = track.codec_params.n_frames {
        let duration = time_base.calc_time(frame_count);
        return Some(duration.seconds as f64 + duration.frac);
    }

    let mut last_timestamp = None;
    loop {
        match format.next_packet() {
            Ok(packet) if packet.track_id() == track_id => {
                last_timestamp = Some(packet.ts().saturating_add(packet.dur()));
            }
            Ok(_) => {}
            Err(SymphoniaError::IoError(_)) | Err(SymphoniaError::ResetRequired) => break,
            Err(_) => break,
        }
    }

    last_timestamp.map(|timestamp| {
        let duration = time_base.calc_time(timestamp);
        duration.seconds as f64 + duration.frac
    })
}

fn classify(haystack: &str) -> String {
    if ["mix", "podcast", "interview", "talk"]
        .iter()
        .any(|term| haystack.contains(term))
    {
        return "longform_radio".to_string();
    }
    if ["house", "club", "techno", "dance", "disco", "remix"]
        .iter()
        .any(|term| haystack.contains(term))
    {
        return "club_late_night".to_string();
    }
    if ["folk", "country", "americana", "reggae", "soul", "rock"]
        .iter()
        .any(|term| haystack.contains(term))
    {
        return "day_safe".to_string();
    }
    "day_safe_review".to_string()
}

const PERMISSION_HELP: &str = "On a Mac, open System Settings > Privacy & Security > Files and Folders, find Crate OS, and turn on Removable Volumes (or Network Volumes). If Crate OS isn't listed, add it under Full Disk Access. Then quit Crate OS, reopen it, and pick the folder with Browse.";

fn folder_access_message(root: &Path, error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        format!(
            "macOS isn't letting Crate OS read {}. {}",
            root.display(),
            PERMISSION_HELP
        )
    } else {
        format!(
            "Crate OS couldn't open {}: {}. Check that the drive is plugged in and mounted, then try again.",
            root.display(),
            error
        )
    }
}

/// Skips macOS bookkeeping on external drives: "._song.mp3" resource-fork
/// files that exFAT/FAT drives get next to every track, plus folders such as
/// .Spotlight-V100, .Trashes and .fseventsd that the app can't (and needn't) read.
fn is_hidden_system_entry(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().starts_with('.'))
        .unwrap_or(false)
}

fn is_audio_file(path: &Path) -> bool {
    if is_hidden_system_entry(path) {
        return false;
    }
    path.extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .is_some_and(|ext| AUDIO_EXTENSIONS.contains(&ext.as_str()))
}

fn open_database(app: &AppHandle) -> Result<Connection, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;
    Connection::open(data_dir.join("crate-os.sqlite3")).map_err(|error| error.to_string())
}

fn exports_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("exports"))
}

fn init_database(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(include_str!("../migrations/001_init.sql"))
        .map_err(|error| error.to_string())?;
    let _ = conn.execute(
        "alter table tracks add column scan_status text not null default 'scanned'",
        [],
    );
    let _ = conn.execute(
        "alter table tracks add column metadata_dirty integer not null default 0",
        [],
    );
    let _ = conn.execute(
        "alter table tracks add column tag_write_status text not null default 'scanned'",
        [],
    );
    for column in ["comment", "bpm", "musical_key"] {
        let _ = conn.execute(
            &format!("alter table tracks add column {column} text not null default ''"),
            [],
        );
    }
    for column in ["bitrate_kbps", "sample_rate_hz", "bit_depth"] {
        let _ = conn.execute(
            &format!("alter table tracks add column {column} integer"),
            [],
        );
    }
    Ok(())
}

fn save_scan(
    conn: &Connection,
    scan_id: &str,
    root: &str,
    started_at: &str,
    total_bytes: i64,
    tracks: &[TrackRow],
) -> Result<(), String> {
    conn.execute(
        "insert into scans (id, root, started_at, track_count, total_bytes, known_runtime_seconds, unknown_runtime_count)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            scan_id,
            root,
            started_at,
            tracks.len() as i64,
            total_bytes,
            tracks
                .iter()
                .filter(|track| track.scan_status != "missing")
                .filter_map(|track| track.duration_seconds)
                .sum::<f64>(),
            tracks
                .iter()
                .filter(|track| track.scan_status != "missing")
                .filter(|track| track.duration_seconds.is_none())
                .count() as i64,
        ],
    )
    .map_err(|error| error.to_string())?;

    for track in tracks {
        conn.execute(
            "insert into tracks (
              scan_id, path, relative_folder, filename, extension, file_size_bytes,
              title, artist, album, genre, year, duration_seconds, proposed_bucket, live365_readiness,
              scan_status, metadata_dirty, tag_write_status, comment, bpm, musical_key,
              bitrate_kbps, sample_rate_hz, bit_depth
            ) values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20,
                      ?21, ?22, ?23)",
            params![
                scan_id,
                track.path,
                track.relative_folder,
                track.filename,
                track.extension,
                track.file_size_bytes,
                track.title,
                track.artist,
                track.album,
                track.genre,
                track.year,
                track.duration_seconds,
                track.proposed_bucket,
                track.live365_readiness,
                track.scan_status,
                track.metadata_dirty as i64,
                track.tag_write_status,
                track.comment,
                track.bpm,
                track.musical_key,
                track.bitrate_kbps,
                track.sample_rate_hz,
                track.bit_depth,
            ],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn latest_tracks_for_root(conn: &Connection, root: &str) -> Result<Vec<TrackRow>, String> {
    let mut stmt = conn
        .prepare("select id from scans where root = ?1 order by started_at desc limit 1")
        .map_err(|error| error.to_string())?;
    let scan_id = stmt.query_row([root], |row| row.get::<_, String>(0)).ok();
    if let Some(scan_id) = scan_id {
        tracks_for_scan(conn, &scan_id)
    } else {
        Ok(Vec::new())
    }
}

fn latest_summary(conn: &Connection) -> Result<Option<ScanSummary>, String> {
    let mut stmt = conn
        .prepare(
            "select id, root, track_count, total_bytes, known_runtime_seconds, unknown_runtime_count
             from scans order by started_at desc limit 1",
        )
        .map_err(|error| error.to_string())?;
    let mut rows = stmt.query([]).map_err(|error| error.to_string())?;
    if let Some(row) = rows.next().map_err(|error| error.to_string())? {
        Ok(Some(ScanSummary {
            scan_id: row.get(0).map_err(|error| error.to_string())?,
            root: row.get(1).map_err(|error| error.to_string())?,
            track_count: row.get::<_, i64>(2).map_err(|error| error.to_string())? as usize,
            total_bytes: row.get(3).map_err(|error| error.to_string())?,
            known_runtime_seconds: row
                .get::<_, Option<f64>>(4)
                .map_err(|error| error.to_string())?
                .unwrap_or(0.0),
            unknown_runtime_count: row
                .get::<_, Option<i64>>(5)
                .map_err(|error| error.to_string())?
                .unwrap_or(0) as usize,
        }))
    } else {
        Ok(None)
    }
}

/// Reads a column as text whatever SQLite stored there. Libraries made by
/// earlier builds have NULL, numbers (BPM 128.0) or text in columns that newer
/// builds expect to be text, and one odd value used to break every scan.
fn text_column(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<String> {
    use rusqlite::types::ValueRef;
    Ok(match row.get_ref(index)? {
        ValueRef::Null => String::new(),
        ValueRef::Integer(value) => value.to_string(),
        ValueRef::Real(value) if value.fract() == 0.0 => format!("{value:.0}"),
        ValueRef::Real(value) => value.to_string(),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            String::from_utf8_lossy(bytes).into_owned()
        }
    })
}

const TRACK_COLUMNS: &str =
    "path, relative_folder, filename, extension, file_size_bytes, title, artist, album,
                    genre, year, duration_seconds, proposed_bucket, live365_readiness, scan_status,
                    metadata_dirty, tag_write_status, comment, bpm, musical_key,
                    bitrate_kbps, sample_rate_hz, bit_depth";

fn row_to_track(row: &rusqlite::Row<'_>) -> rusqlite::Result<TrackRow> {
    Ok(TrackRow {
        path: text_column(row, 0)?,
        relative_folder: text_column(row, 1)?,
        filename: text_column(row, 2)?,
        extension: text_column(row, 3)?,
        file_size_bytes: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
        title: text_column(row, 5)?,
        artist: text_column(row, 6)?,
        album: text_column(row, 7)?,
        genre: text_column(row, 8)?,
        year: text_column(row, 9)?,
        duration_seconds: row.get(10)?,
        proposed_bucket: text_column(row, 11)?,
        live365_readiness: text_column(row, 12)?,
        scan_status: text_column(row, 13)?,
        metadata_dirty: row.get::<_, Option<i64>>(14)?.unwrap_or(0) != 0,
        tag_write_status: text_column(row, 15)?,
        comment: text_column(row, 16)?,
        bpm: text_column(row, 17)?,
        musical_key: text_column(row, 18)?,
        bitrate_kbps: row.get(19)?,
        sample_rate_hz: row.get(20)?,
        bit_depth: row.get(21)?,
    })
}

fn tracks_for_scan(conn: &Connection, scan_id: &str) -> Result<Vec<TrackRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "select {TRACK_COLUMNS} from tracks where scan_id = ?1 order by relative_folder, filename"
        ))
        .map_err(|error| error.to_string())?;
    let rows = stmt
        .query_map([scan_id], row_to_track)
        .map_err(|error| error.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

/// One track of a scan, looked up directly (bulk Trash calls this per file,
/// so it mustn't load the whole library each time).
fn track_in_scan(conn: &Connection, scan_id: &str, path: &str) -> Result<Option<TrackRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "select {TRACK_COLUMNS} from tracks where scan_id = ?1 and path = ?2 limit 1"
        ))
        .map_err(|error| error.to_string())?;
    let mut rows = stmt
        .query_map(params![scan_id, path], row_to_track)
        .map_err(|error| error.to_string())?;
    rows.next().transpose().map_err(|error| error.to_string())
}

fn tracks_by_paths(
    conn: &Connection,
    scan_id: &str,
    paths: &[String],
) -> Result<Vec<TrackRow>, String> {
    let all_tracks = tracks_for_scan(conn, scan_id)?;
    let selected = paths.iter().cloned().collect::<HashSet<_>>();
    Ok(all_tracks
        .into_iter()
        .filter(|track| selected.contains(&track.path))
        .collect())
}

fn set_tag_write_status(
    conn: &Connection,
    scan_id: &str,
    path: &str,
    dirty: bool,
    status: &str,
) -> Result<(), String> {
    conn.execute(
        "update tracks set metadata_dirty = ?1, tag_write_status = ?2 where scan_id = ?3 and path = ?4",
        params![dirty as i64, status, scan_id, path],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn write_tag_backup(app: &AppHandle, tracks: &[TrackRow]) -> Result<PathBuf, String> {
    let backup_dir = exports_dir(app)?.join("tag-backups");
    fs::create_dir_all(&backup_dir).map_err(|error| error.to_string())?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let backup_path = backup_dir.join(format!("crate-os-tag-backup-{stamp}.json"));
    let body = serde_json::to_string_pretty(tracks).map_err(|error| error.to_string())?;
    fs::write(&backup_path, body).map_err(|error| error.to_string())?;
    Ok(backup_path)
}

fn latest_tag_backup_path(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let backup_dir = exports_dir(app)?.join("tag-backups");
    if !backup_dir.exists() {
        return Ok(None);
    }

    let mut backups = fs::read_dir(&backup_dir)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("crate-os-tag-backup-") && name.ends_with(".json")
                })
        })
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect::<Vec<_>>();

    backups.sort_by_key(|(modified, _)| *modified);
    Ok(backups.pop().map(|(_, path)| path))
}

fn restore_catalog_metadata(
    conn: &Connection,
    scan_id: &str,
    track: &TrackRow,
) -> Result<(), String> {
    conn.execute(
        "update tracks
         set title = ?1, artist = ?2, album = ?3, genre = ?4, year = ?5,
             proposed_bucket = ?6, live365_readiness = ?7,
             comment = ?8, bpm = ?9, musical_key = ?10,
             metadata_dirty = 0, tag_write_status = 'restored'
         where scan_id = ?11 and path = ?12",
        params![
            track.title,
            track.artist,
            track.album,
            track.genre,
            track.year,
            track.proposed_bucket,
            track.live365_readiness,
            track.comment,
            track.bpm,
            track.musical_key,
            scan_id,
            track.path,
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn write_track_tags(track: &TrackRow) -> Result<(), String> {
    let path = Path::new(&track.path);
    let mut tagged_file = lofty::read_from_path(path).map_err(|error| error.to_string())?;
    let tag_type = tagged_file.primary_tag_type();
    if tagged_file.primary_tag_mut().is_none() {
        tagged_file.insert_tag(Tag::new(tag_type));
    }

    let tag = tagged_file
        .primary_tag_mut()
        .ok_or_else(|| "File does not support writable tags.".to_string())?;
    if track.title.trim().is_empty() {
        tag.remove_title();
    } else {
        tag.set_title(track.title.trim().to_string());
    }
    if track.artist.trim().is_empty() {
        tag.remove_artist();
    } else {
        tag.set_artist(track.artist.trim().to_string());
    }
    if track.album.trim().is_empty() {
        tag.remove_album();
    } else {
        tag.set_album(track.album.trim().to_string());
    }
    if track.genre.trim().is_empty() {
        tag.remove_genre();
    } else {
        tag.set_genre(track.genre.trim().to_string());
    }
    if let Ok(year) = track.year.trim().parse::<u32>() {
        tag.set_year(year);
    } else if track.year.trim().is_empty() {
        tag.remove_year();
    }
    if track.comment.trim().is_empty() {
        tag.remove_comment();
    } else {
        tag.set_comment(track.comment.trim().to_string());
    }
    // ID3 and MP4 store BPM as a whole number; other formats take text.
    tag.remove_key(&ItemKey::IntegerBpm);
    tag.remove_key(&ItemKey::Bpm);
    let bpm = track.bpm.trim();
    if !bpm.is_empty() {
        let whole = bpm
            .parse::<f64>()
            .map(|value| value.round().to_string())
            .unwrap_or_else(|_| bpm.to_string());
        if !tag.insert_text(ItemKey::IntegerBpm, whole) {
            tag.insert_text(ItemKey::Bpm, bpm.to_string());
        }
    }
    tag.remove_key(&ItemKey::InitialKey);
    if !track.musical_key.trim().is_empty() {
        tag.insert_text(ItemKey::InitialKey, track.musical_key.trim().to_string());
    }

    tagged_file
        .save_to_path(path, WriteOptions::default())
        .map_err(|error| error.to_string())
}

fn fallback_text(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_string()
    } else {
        value.to_string()
    }
}

fn write_csv_export(path: &Path, tracks: &[TrackRow]) -> Result<(), String> {
    let mut file = File::create(path).map_err(|error| error.to_string())?;
    writeln!(
        file,
        "artist,title,album,genre,year,duration_seconds,bucket,readiness,status,path,comment,bpm,key"
    )
    .map_err(|error| error.to_string())?;
    for track in tracks {
        writeln!(
            file,
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            csv_field(&track.artist),
            csv_field(&track.title),
            csv_field(&track.album),
            csv_field(&track.genre),
            csv_field(&track.year),
            track
                .duration_seconds
                .map(|value| value.to_string())
                .unwrap_or_default(),
            csv_field(&track.proposed_bucket),
            csv_field(&track.live365_readiness),
            csv_field(&track.scan_status),
            csv_field(&track.path),
            csv_field(&track.comment),
            csv_field(&track.bpm),
            csv_field(&track.musical_key),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn write_dj_prep_export(path: &Path, tracks: &[TrackRow]) -> Result<(), String> {
    let mut file = File::create(path).map_err(|error| error.to_string())?;
    writeln!(
        file,
        "artist,title,album,genre,year,duration,location,comments,crate,readiness,status,bpm,key"
    )
    .map_err(|error| error.to_string())?;
    for track in tracks.iter().filter(|track| track.scan_status != "missing") {
        writeln!(
            file,
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            csv_field(&track.artist),
            csv_field(&track.title),
            csv_field(&track.album),
            csv_field(&track.genre),
            csv_field(&track.year),
            csv_field(&format_duration_colon(track.duration_seconds)),
            csv_field(&track.path),
            csv_field(&if track.comment.trim().is_empty() {
                format!("{} | {}", track.proposed_bucket, track.filename)
            } else {
                track.comment.clone()
            }),
            csv_field(&track.relative_folder),
            csv_field(&track.live365_readiness),
            csv_field(&track.scan_status),
            csv_field(&track.bpm),
            csv_field(&track.musical_key),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn write_m3u_export(path: &Path, tracks: &[TrackRow]) -> Result<(), String> {
    let mut file = File::create(path).map_err(|error| error.to_string())?;
    writeln!(file, "#EXTM3U").map_err(|error| error.to_string())?;
    for track in tracks.iter().filter(|track| track.scan_status != "missing") {
        let duration = track
            .duration_seconds
            .map(|value| value.round() as i64)
            .unwrap_or(-1);
        let artist = if track.artist.trim().is_empty() {
            "Unknown Artist"
        } else {
            track.artist.as_str()
        };
        let title = if track.title.trim().is_empty() {
            track.filename.as_str()
        } else {
            track.title.as_str()
        };
        writeln!(file, "#EXTINF:{duration},{artist} - {title}")
            .map_err(|error| error.to_string())?;
        writeln!(file, "{}", track.path).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn filtered_export_tracks(tracks: Vec<TrackRow>, args: &ExportArgs) -> Vec<TrackRow> {
    let selected_paths = args
        .paths
        .as_ref()
        .map(|paths| paths.iter().cloned().collect::<HashSet<_>>())
        .unwrap_or_default();
    let folder_filter = args
        .folder
        .as_ref()
        .filter(|folder| !folder.is_empty() && folder.as_str() != "all");
    let status_filter = args
        .status
        .as_ref()
        .filter(|status| !status.is_empty() && status.as_str() != "all");

    tracks
        .into_iter()
        .filter(|track| {
            if selected_paths.is_empty() {
                true
            } else {
                selected_paths.contains(&track.path)
            }
        })
        .filter(|track| {
            if selected_paths.is_empty() {
                folder_filter.is_none_or(|folder| {
                    // A folder export includes the folders inside it.
                    track.relative_folder == *folder
                        || track.relative_folder.starts_with(&format!("{folder}/"))
                })
            } else {
                true
            }
        })
        .filter(|track| status_filter.is_none_or(|status| track.scan_status == *status))
        .collect()
}

fn export_scope_slug(args: &ExportArgs) -> String {
    if args.paths.as_ref().is_some_and(|paths| !paths.is_empty()) {
        return "selected".to_string();
    }
    args.folder
        .as_ref()
        .filter(|folder| !folder.is_empty() && folder.as_str() != "all")
        .map(|folder| slugify(folder))
        .unwrap_or_else(|| "latest".to_string())
}

fn slugify(value: &str) -> String {
    let mut slug = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    slug.trim_matches('-').chars().take(48).collect::<String>()
}

fn csv_field(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn format_duration_colon(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds else {
        return String::new();
    };
    let rounded = seconds.round() as i64;
    let hours = rounded / 3600;
    let minutes = (rounded % 3600) / 60;
    let secs = rounded % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

fn open_path(path: &Path) -> Result<(), String> {
    let status = if cfg!(target_os = "macos") {
        Command::new("open").arg(path).status()
    } else if cfg!(target_os = "windows") {
        Command::new("explorer").arg(path).status()
    } else {
        Command::new("xdg-open").arg(path).status()
    }
    .map_err(|error| error.to_string())?;

    if status.success() {
        Ok(())
    } else {
        Err("Could not open exports folder.".to_string())
    }
}

fn open_url(url: &str) -> Result<(), String> {
    let status = if cfg!(target_os = "macos") {
        Command::new("open").arg(url).status()
    } else if cfg!(target_os = "windows") {
        Command::new("cmd").args(["/C", "start", url]).status()
    } else {
        Command::new("xdg-open").arg(url).status()
    }
    .map_err(|error| error.to_string())?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("Could not open {url}."))
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .manage(DjMixesState::default())
        .setup(|app| {
            // problem reports: errors stay in a log on this Mac until the person chooses to report them
            if let Ok(dir) = app.path().app_data_dir() {
                error_report::init(&dir);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            dj_mixes_status,
            start_dj_mixes,
            stop_dj_mixes,
            import_legacy_dj_mixes_data,
            open_dj_mixes_browser,
            open_traktor_link_installer,
            open_traktor_link_remover,
            choose_folder,
            latest_scan,
            scan_library,
            update_track_metadata,
            bulk_update_tracks,
            export_latest_scan,
            save_playlist,
            open_exports_folder,
            open_support_page,
            report_client_error,
            open_report_problem,
            open_suggest_idea,
            open_error_log,
            write_tags_to_files,
            restore_latest_tag_backup,
            move_track_to_trash,
            move_tracks_to_trash,
            reveal_track_in_finder
        ])
        .build(tauri::generate_context!())
        .expect("error while building Crate OS");
    app.run(|app, event| {
        if matches!(
            event,
            tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. }
        ) {
            dj_mixes::stop_on_exit(app);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn tracks_with_null_text_columns_still_load() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        // A library made by an older build, where bpm/comment/key allow NULL.
        conn.execute_batch(
            "create table tracks (
                scan_id text, path text, relative_folder text, filename text, extension text,
                file_size_bytes integer, title text, artist text, album text, genre text, year text,
                duration_seconds real, proposed_bucket text, live365_readiness text,
                scan_status text, metadata_dirty integer, tag_write_status text,
                comment, bpm, musical_key,
                bitrate_kbps integer, sample_rate_hz integer, bit_depth integer
             );
             insert into tracks (scan_id, path, relative_folder, filename, extension, file_size_bytes,
                title, scan_status, metadata_dirty)
             values ('s1', '/m/a.mp3', '(root)', 'a.mp3', '.mp3', 10, 'A', 'scanned', 0);
             insert into tracks (scan_id, path, relative_folder, filename, extension, file_size_bytes,
                title, scan_status, metadata_dirty, bpm, musical_key)
             values ('s1', '/m/b.mp3', '(root)', 'b.mp3', '.mp3', 10, 'B', 'scanned', 0, 128.0, 5);",
        )
        .unwrap();
        let tracks = super::tracks_for_scan(&conn, "s1").unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].bpm, "");
        assert_eq!(tracks[0].comment, "");
        assert_eq!(tracks[0].musical_key, "");
        assert_eq!(tracks[1].bpm, "128");
        assert_eq!(tracks[1].musical_key, "5");
    }
}
