import DjMixes from "./DjMixes";
import Duplicates, { countDuplicateGroups } from "./Duplicates";
import UnknownLength from "./UnknownLength";
import PlaylistBuilder from "./PlaylistBuilder";
import { invoke } from "./lib/errorLog";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { productByline, productName, productTagline } from "./lib/brand";

type ScanSummary = {
  scan_id: string;
  root: string;
  track_count: number;
  total_bytes: number;
  known_runtime_seconds: number;
  unknown_runtime_count: number;
};

type ScanProgress = {
  phase: "discovering" | "scanning" | "saved";
  current: number;
  total: number;
  path?: string;
};

type TrackRow = {
  path: string;
  relative_folder: string;
  filename: string;
  extension: string;
  file_size_bytes: number;
  title: string;
  artist: string;
  album: string;
  genre: string;
  year: string;
  comment: string;
  bpm: string;
  musical_key: string;
  bitrate_kbps: number | null;
  sample_rate_hz: number | null;
  bit_depth: number | null;
  duration_seconds: number | null;
  proposed_bucket: string;
  live365_readiness: string;
  scan_status: string;
  metadata_dirty: boolean;
  tag_write_status: string;
};

type EditableTrackField =
  | "title"
  | "artist"
  | "album"
  | "genre"
  | "year"
  | "comment"
  | "bpm"
  | "musical_key"
  | "proposed_bucket"
  | "live365_readiness";

type BulkForm = {
  artist: string;
  album: string;
  genre: string;
  year: string;
  comment: string;
  proposed_bucket: string;
  live365_readiness: string;
};


const emptyBulkForm: BulkForm = {
  artist: "",
  album: "",
  genre: "",
  year: "",
  comment: "",
  proposed_bucket: "",
  live365_readiness: "",
};

const bucketOptions = ["day_safe", "day_safe_review", "club_late_night", "longform_radio"];
const readinessOptions = [
  "metadata_review_before_upload",
  "ready_for_upload",
  "needs_rights_review",
  "do_not_upload",
];
const statusOptions = ["all", "new", "changed", "unchanged", "missing", "scanned"];


export default function App() {
  const [view, setView] = useState<"lib" | "dupes" | "builder" | "mixes">("lib");
  const [folder, setFolder] = useState("");
  const [limit, setLimit] = useState("");
  const [isScanning, setIsScanning] = useState(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [scanError, setScanError] = useState("");
  const [showUnknownLength, setShowUnknownLength] = useState(false);
  const [summary, setSummary] = useState<ScanSummary | null>(null);
  const [tracks, setTracks] = useState<TrackRow[]>([]);
  const [search, setSearch] = useState("");
  const [currentFolder, setCurrentFolder] = useState("");
  const [unsavedPaths, setUnsavedPaths] = useState<Set<string>>(new Set());
  const [statusFilter, setStatusFilter] = useState("all");
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(new Set());
  const [bulkForm, setBulkForm] = useState<BulkForm>(emptyBulkForm);
  const [metadataStatus, setMetadataStatus] = useState("");
  const [exportStatus, setExportStatus] = useState("");
  const [isWritingTags, setIsWritingTags] = useState(false);
  const [isRestoringTags, setIsRestoringTags] = useState(false);
  const [isFileMenuOpen, setIsFileMenuOpen] = useState(false);

  const refreshLatest = useCallback(async () => {
    const latest = await invoke<{ summary: ScanSummary | null; tracks: TrackRow[] }>(
      "latest_scan",
    );
    setSummary(latest.summary);
    setTracks(latest.tracks);
    setSelectedPaths(new Set());
    setUnsavedPaths(new Set());
  }, []);

  useEffect(() => {
    void refreshLatest();
    const unlisten = listen<ScanProgress>("scan-progress", (event) => {
      setProgress(event.payload);
    });
    return () => {
      void unlisten.then((dispose) => dispose());
    };
  }, [refreshLatest]);

  async function chooseFolder() {
    const selected = await invoke<string | null>("choose_folder");
    if (selected) setFolder(selected);
  }

  async function scan() {
    if (!folder) return;
    setIsScanning(true);
    setScanError("");
    try {
      const result = await invoke<ScanSummary>("scan_library", {
        root: folder,
        limit: limit ? Number(limit) : null,
      });
      setSummary(result);
      await refreshLatest();
    } catch (error) {
      setProgress(null);
      setScanError(String(error));
    } finally {
      setIsScanning(false);
    }
  }

  function updateTrackField(path: string, field: EditableTrackField, value: string) {
    setTracks((currentTracks) =>
      currentTracks.map((track) => (track.path === path ? { ...track, [field]: value } : track)),
    );
    setUnsavedPaths((current) => new Set(current).add(path));
  }

  async function saveTrack(track: TrackRow) {
    if (!summary) return;
    await invoke("update_track_metadata", {
      update: {
        scan_id: summary.scan_id,
        path: track.path,
        title: track.title,
        artist: track.artist,
        album: track.album,
        genre: track.genre,
        year: track.year,
        comment: track.comment,
        bpm: track.bpm,
        musical_key: track.musical_key,
        proposed_bucket: track.proposed_bucket,
        live365_readiness: track.live365_readiness,
      },
    });
    setMetadataStatus(`Saved ${track.title || track.filename}`);
    setUnsavedPaths((current) => {
      const next = new Set(current);
      next.delete(track.path);
      return next;
    });
    setTracks((currentTracks) =>
      currentTracks.map((currentTrack) =>
        currentTrack.path === track.path
          ? { ...currentTrack, metadata_dirty: true, tag_write_status: "pending" }
          : currentTrack,
      ),
    );
  }

  function toggleTrack(path: string) {
    setSelectedPaths((current) => {
      const next = new Set(current);
      if (next.has(path)) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  }

  function toggleVisibleTracks() {
    setSelectedPaths((current) => {
      const visiblePaths = filteredTracks.map((track) => track.path);
      const allVisibleSelected = visiblePaths.every((path) => current.has(path));
      const next = new Set(current);
      for (const path of visiblePaths) {
        if (allVisibleSelected) {
          next.delete(path);
        } else {
          next.add(path);
        }
      }
      return next;
    });
  }

  async function applyBulkEdit() {
    if (!summary || selectedPaths.size === 0) return;
    const update = Object.fromEntries(
      Object.entries(bulkForm).filter(([, value]) => value.trim().length > 0),
    );
    if (Object.keys(update).length === 0) return;

    const paths = Array.from(selectedPaths);
    await invoke("bulk_update_tracks", {
      update: {
        scan_id: summary.scan_id,
        paths,
        ...update,
      },
    });
    setTracks((currentTracks) =>
      currentTracks.map((track) =>
        selectedPaths.has(track.path)
          ? { ...track, ...update, metadata_dirty: true, tag_write_status: "pending" }
          : track,
      ),
    );
    setBulkForm(emptyBulkForm);
    setMetadataStatus(`Updated ${paths.length.toLocaleString()} selected tracks`);
  }

  async function exportScan(format: "csv" | "djprep" | "m3u" | "json" | "live365") {
    setIsFileMenuOpen(false);
    setExportStatus("");
    try {
      const selected = Array.from(selectedPaths);
      const result = await invoke<{ path: string }>("export_latest_scan", {
        args: {
          format,
          paths: selected.length > 0 ? selected : null,
          folder: selected.length > 0 || !currentFolder ? null : currentFolder,
          status: statusFilter,
        },
      });
      setExportStatus(`Exported ${result.path}`);
    } catch (error) {
      setExportStatus(error instanceof Error ? error.message : String(error));
    }
  }

  function openFolder(folderPath: string) {
    setCurrentFolder(folderPath);
    setSearch("");
    setSelectedPaths(new Set());
  }

  async function openExportsFolder() {
    setIsFileMenuOpen(false);
    try {
      await invoke("open_exports_folder");
    } catch (error) {
      setExportStatus(error instanceof Error ? error.message : String(error));
    }
  }

  async function writeSelectedTags() {
    if (!summary || selectedPaths.size === 0) return;
    setIsWritingTags(true);
    setMetadataStatus("");
    try {
      const result = await invoke<{
        written_count: number;
        failed_count: number;
        backup_path: string;
      }>("write_tags_to_files", {
        args: {
          scan_id: summary.scan_id,
          paths: Array.from(selectedPaths),
        },
      });
      setMetadataStatus(
        `Wrote ${result.written_count.toLocaleString()} files, ${result.failed_count.toLocaleString()} failed. Backup: ${result.backup_path}`,
      );
      await refreshLatest();
    } catch (error) {
      setMetadataStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setIsWritingTags(false);
    }
  }

  async function restoreLatestTagBackup() {
    if (!summary) return;
    setIsRestoringTags(true);
    setMetadataStatus("");
    try {
      const result = await invoke<{
        restored_count: number;
        failed_count: number;
        backup_path: string;
      }>("restore_latest_tag_backup", {
        args: {
          scan_id: summary.scan_id,
        },
      });
      setMetadataStatus(
        `Restored ${result.restored_count.toLocaleString()} files, ${result.failed_count.toLocaleString()} failed. Backup: ${result.backup_path}`,
      );
      await refreshLatest();
    } catch (error) {
      setMetadataStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setIsRestoringTags(false);
    }
  }

  const folderTree = buildFolderTree(tracks);
  const duplicateCount = countDuplicateGroups(tracks);

  function trackTrashed(paths: string[]) {
    const gone = new Set(paths);
    setTracks((current) => current.filter((track) => !gone.has(track.path)));
    setSelectedPaths((current) => new Set([...current].filter((path) => !gone.has(path))));
    void invoke<{ summary: ScanSummary | null }>("latest_scan").then((latest) => setSummary(latest.summary));
  }
  const currentNode = folderTree.get(currentFolder) ?? folderTree.get("")!;
  const folderStillExists = folderTree.has(currentFolder);
  useEffect(() => {
    // After a rescan the open folder may be gone; fall back to the top.
    if (!folderStillExists) setCurrentFolder("");
  }, [folderStillExists]);
  const breadcrumbs = currentFolder ? currentFolder.split("/") : [];
  const childFolders = currentNode.children
    .map((childPath) => folderTree.get(childPath))
    .filter((node): node is FolderNode => Boolean(node));
  const query = search.trim().toLowerCase();
  const isSearching = query.length > 0;

  const filteredTracks = (() => {
    return tracks
      .filter((track) =>
        isSearching
          ? isInFolder(folderKey(track.relative_folder), currentFolder)
          : folderKey(track.relative_folder) === currentFolder,
      )
      .filter((track) => statusFilter === "all" || track.scan_status === statusFilter)
      .filter((track) => {
        if (!query) return true;
        return [track.artist, track.title, track.album, track.genre, track.comment, track.musical_key, track.filename, track.path]
          .join(" ")
          .toLowerCase()
          .includes(query);
      })
      .slice(0, 500);
  })();

  const scanPercent =
    progress && progress.total > 0 ? Math.min(100, Math.round((progress.current / progress.total) * 100)) : 0;
  const allVisibleSelected =
    filteredTracks.length > 0 && filteredTracks.every((track) => selectedPaths.has(track.path));

  return (
    <main>
      <header className="topbar">
        <div className="brand-lockup">
          {/* eslint-disable-next-line @next/next/no-img-element -- Vite/Tauri app, not a Next.js route. */}
          <img src="/crate-os-logo-midnight.png" alt="" className="brand-logo" />
          <div>
            <h1>
              {productName}
              <sup>™</sup>
            </h1>
            <p className="product-byline">{productByline}</p>
            <p className="product-tagline">{productTagline}</p>
          </div>
        </div>
        <nav className="tabs" aria-label="Sections">
          <button
            type="button"
            className={view === "lib" ? "tab active" : "tab"}
            aria-pressed={view === "lib"}
            onClick={() => setView("lib")}
          >
            Library
          </button>
          <button
            type="button"
            className={view === "dupes" ? "tab active" : "tab"}
            aria-pressed={view === "dupes"}
            onClick={() => setView("dupes")}
          >
            Duplicates
            {duplicateCount > 0 ? <span className="tab-badge">{duplicateCount.toLocaleString()}</span> : null}
          </button>
          <button type="button" className={view === "builder" ? "tab active" : "tab"}
            aria-pressed={view === "builder"} onClick={() => setView("builder")}>Crate Builder</button>
          <button type="button" className={view === "mixes" ? "tab active" : "tab"}
            aria-pressed={view === "mixes"} onClick={() => setView("mixes")}>GOOD MIXX™</button>
          <span className="tabs-spacer" />
          <button type="button" className="tab quiet" title="Support XTRA GOOD LABS"
            onClick={() => void invoke("open_support_page")}>☕ Buy me a coffee</button>
          <button type="button" className="tab quiet"
            title="Opens a bug report on GitHub with the details filled in. Nothing is sent until you submit it."
            onClick={() => void invoke("open_report_problem")}>Report a problem</button>
        </nav>
      </header>

      {view === "builder" ? <PlaylistBuilder tracks={tracks} /> : null}
      {view === "dupes" ? (
        <Duplicates
          tracks={tracks}
          scanId={summary?.scan_id ?? null}
          onTrashed={trackTrashed}
          onOpenFolder={(relativeFolder) => {
            openFolder(folderKey(relativeFolder));
            setView("lib");
          }}
        />
      ) : null}
      {view === "mixes" ? <DjMixes /> : null}
      {showUnknownLength ? (
        <UnknownLength
          tracks={tracks}
          scanId={summary?.scan_id ?? null}
          onClose={() => setShowUnknownLength(false)}
          onTrashed={trackTrashed}
        />
      ) : null}
      {view === "lib" ? (
        <>
          <section className="panel scan-panel">
            <div className="scan-row">
              <div className="scan-source">
                <span className="label">Music folder</span>
                <div className="path-field">
                  <FolderIcon size={18} />
                  <input
                    value={folder}
                    placeholder="Choose the folder that holds your music"
                    onChange={(event) => setFolder(event.target.value)}
                  />
                  <button type="button" className="ghost-button" onClick={chooseFolder}>
                    Browse…
                  </button>
                </div>
              </div>
              <label className="scan-limit">
                <span className="label">Limit</span>
                <input
                  inputMode="numeric"
                  placeholder="All files"
                  value={limit}
                  onChange={(event) => setLimit(event.target.value)}
                />
              </label>
              <button type="button" className="primary-button" disabled={!folder || isScanning} onClick={scan}>
                {isScanning ? "Scanning…" : "Scan library"}
              </button>
            </div>
            {isScanning || (progress && progress.phase !== "saved") ? (
              <div className="scan-progress">
                <div className="progress-track">
                  <div className="progress-fill" style={{ width: `${scanPercent}%` }} />
                </div>
                <p className="status">
                  {progress
                    ? progress.phase === "discovering"
                      ? `${phaseLabel(progress.phase)} ${progress.current.toLocaleString()} so far`
                      : `${phaseLabel(progress.phase)} ${progress.current.toLocaleString()} of ${progress.total.toLocaleString()}`
                    : "Starting scan…"}
                  {progress?.path ? <span className="status-path"> · {progress.path}</span> : null}
                </p>
              </div>
            ) : null}
            {scanError && !isScanning ? (
              <p className="status scan-error" role="alert">
                {scanError}
              </p>
            ) : null}
          </section>

          {summary ? (
            <section className="stats">
              <Stat label="Tracks" value={summary.track_count.toLocaleString()} />
              <Stat label="Size" value={formatBytes(summary.total_bytes)} />
              <Stat label="Runtime" value={formatRuntime(summary.known_runtime_seconds)} />
              <Stat
                label="Unknown length"
                value={summary.unknown_runtime_count.toLocaleString()}
                hint={summary.unknown_runtime_count > 0 ? "Click to review" : undefined}
                onClick={summary.unknown_runtime_count > 0 ? () => setShowUnknownLength(true) : undefined}
              />
            </section>
          ) : null}

          {tracks.length === 0 ? (
            <section className="panel empty-library">
              <FolderIcon size={54} />
              <h2>No music scanned yet</h2>
              <p>Pick the folder that holds your music and press Scan library. Your folders will show up here, ready to open.</p>
            </section>
          ) : (
            <section className="panel browser">
              <div className="browser-bar">
                <div className="crumbs">
                  <button
                    type="button"
                    className="back-button"
                    disabled={!currentFolder}
                    title="Back to the folder above"
                    aria-label="Back to the folder above"
                    onClick={() => openFolder(parentFolder(currentFolder))}
                  >
                    ‹
                  </button>
                  <nav className="breadcrumbs" aria-label="Folder path">
                    <button
                      type="button"
                      className={currentFolder ? "crumb" : "crumb current"}
                      onClick={() => openFolder("")}
                    >
                      All music
                    </button>
                    {breadcrumbs.map((part, index) => {
                      const target = breadcrumbs.slice(0, index + 1).join("/");
                      const isLast = index === breadcrumbs.length - 1;
                      return (
                        <span key={target} className="crumb-wrap">
                          <span className="crumb-sep">/</span>
                          <button
                            type="button"
                            className={isLast ? "crumb current" : "crumb"}
                            onClick={() => openFolder(target)}
                          >
                            {part}
                          </button>
                        </span>
                      );
                    })}
                  </nav>
                </div>
                <div className="browser-tools">
                  <input
                    className="search"
                    placeholder={currentFolder ? `Search in ${breadcrumbs[breadcrumbs.length - 1]}` : "Search all music"}
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                  />
                  <select
                    className="status-select"
                    value={statusFilter}
                    aria-label="Show tracks by scan status"
                    onChange={(event) => setStatusFilter(event.target.value)}
                  >
                    {statusOptions.map((status) => (
                      <option key={status} value={status}>
                        {status === "all" ? "Any status" : humanize(status)}
                      </option>
                    ))}
                  </select>
                  <div className="menu-group">
                    <button
                      type="button"
                      className="ghost-button"
                      aria-haspopup="menu"
                      aria-expanded={isFileMenuOpen}
                      onClick={() => setIsFileMenuOpen((open) => !open)}
                    >
                      Export ▾
                    </button>
                    {isFileMenuOpen ? (
                      <div className="menu-popover" role="menu">
                        <p className="menu-note">
                          {selectedPaths.size > 0
                            ? `${selectedPaths.size.toLocaleString()} selected tracks`
                            : currentFolder
                              ? `Everything in “${breadcrumbs[breadcrumbs.length - 1]}”`
                              : "All music"}
                        </p>
                        <button type="button" role="menuitem" disabled={!summary} onClick={() => exportScan("csv")}>
                          Spreadsheet (CSV)
                        </button>
                        <button type="button" role="menuitem" disabled={!summary} onClick={() => exportScan("djprep")}>
                          DJ prep CSV
                        </button>
                        <button type="button" role="menuitem" disabled={!summary} onClick={() => exportScan("m3u")}>
                          M3U8 playlist
                        </button>
                        <button type="button" role="menuitem" disabled={!summary} onClick={() => exportScan("json")}>
                          JSON
                        </button>
                        <button type="button" role="menuitem" disabled={!summary} onClick={() => exportScan("live365")}>
                          Live365 CSV
                        </button>
                        <div className="menu-divider" />
                        <button type="button" role="menuitem" onClick={openExportsFolder}>
                          Open exports folder
                        </button>
                        <button
                          type="button"
                          role="menuitem"
                          disabled={!summary || isRestoringTags}
                          onClick={() => {
                            setIsFileMenuOpen(false);
                            void restoreLatestTagBackup();
                          }}
                        >
                          {isRestoringTags ? "Restoring…" : "Undo last tag write (restore backup)"}
                        </button>
                      </div>
                    ) : null}
                  </div>
                </div>
              </div>
              {exportStatus ? <p className="status">{exportStatus}</p> : null}

              {!isSearching && childFolders.length > 0 ? (
                <>
                  <div className="section-title">
                    <span className="label">Folders</span>
                    <small>{childFolders.length.toLocaleString()} · click one to open it</small>
                  </div>
                  <div className="folder-grid">
                    {childFolders.map((node) => (
                      <button
                        key={node.path}
                        type="button"
                        className="folder-tile"
                        title={`Open ${node.name}`}
                        onClick={() => openFolder(node.path)}
                      >
                        <FolderIcon size={34} />
                        <span className="folder-text">
                          <strong>{node.name}</strong>
                          <small>
                            {node.childCount > 0
                              ? `${node.childCount.toLocaleString()} ${node.childCount === 1 ? "folder" : "folders"} · `
                              : ""}
                            {node.trackCount.toLocaleString()} {node.trackCount === 1 ? "track" : "tracks"}
                            {node.runtimeSeconds > 0 ? ` · ${formatRuntime(node.runtimeSeconds)}` : ""}
                          </small>
                          {node.newCount + node.changedCount + node.missingCount > 0 ? (
                            <span className="folder-flags">
                              {node.newCount > 0 ? <em className="flag new">{node.newCount} new</em> : null}
                              {node.changedCount > 0 ? <em className="flag changed">{node.changedCount} changed</em> : null}
                              {node.missingCount > 0 ? <em className="flag missing">{node.missingCount} missing</em> : null}
                            </span>
                          ) : null}
                        </span>
                        <span className="folder-open" aria-hidden="true">›</span>
                      </button>
                    ))}
                  </div>
                </>
              ) : null}

              <div className="section-title">
                <span className="label">{isSearching ? "Search results" : "Tracks"}</span>
                <small>
                  {filteredTracks.length.toLocaleString()}
                  {filteredTracks.length === 500 ? "+" : ""}{" "}
                  {isSearching
                    ? `matching “${search.trim()}”${currentFolder ? " in this folder and the folders inside it" : ""}`
                    : currentFolder
                      ? "in this folder"
                      : "loose in the top folder"}
                </small>
              </div>

              {selectedPaths.size > 0 ? (
                <div className="bulk-editor">
                  <div className="bulk-count">
                    <strong>{selectedPaths.size.toLocaleString()}</strong>
                    <span>selected</span>
                  </div>
                  <input
                    placeholder="Set artist"
                    value={bulkForm.artist}
                    onChange={(event) => setBulkForm({ ...bulkForm, artist: event.target.value })}
                  />
                  <input
                    placeholder="Set album"
                    value={bulkForm.album}
                    onChange={(event) => setBulkForm({ ...bulkForm, album: event.target.value })}
                  />
                  <input
                    placeholder="Set genre"
                    value={bulkForm.genre}
                    onChange={(event) => setBulkForm({ ...bulkForm, genre: event.target.value })}
                  />
                  <input
                    placeholder="Set comment"
                    value={bulkForm.comment}
                    onChange={(event) => setBulkForm({ ...bulkForm, comment: event.target.value })}
                  />
                  <select
                    value={bulkForm.proposed_bucket}
                    onChange={(event) => setBulkForm({ ...bulkForm, proposed_bucket: event.target.value })}
                  >
                    <option value="">Set bucket</option>
                    {bucketOptions.map((bucket) => (
                      <option key={bucket} value={bucket}>
                        {humanize(bucket)}
                      </option>
                    ))}
                  </select>
                  <button type="button" className="primary-button" onClick={applyBulkEdit}>
                    Apply
                  </button>
                  <button type="button" className="ghost-button" disabled={isWritingTags} onClick={writeSelectedTags}>
                    {isWritingTags ? "Writing…" : "Write tags to files"}
                  </button>
                  <button type="button" className="link-button" onClick={() => setSelectedPaths(new Set())}>
                    Clear
                  </button>
                </div>
              ) : null}
              {metadataStatus ? <p className="status">{metadataStatus}</p> : null}

              {filteredTracks.length === 0 ? (
                <p className="empty-note">
                  {isSearching
                    ? "No tracks match that search."
                    : childFolders.length > 0
                      ? "No loose tracks here. Open a folder above to see its music."
                      : "No tracks in this folder."}
                </p>
              ) : (
                <div className="table-wrap">
                  <table className="track-table">
                    <thead>
                      <tr>
                        <th className="select-cell">
                          <input
                            type="checkbox"
                            aria-label="Select all visible tracks"
                            checked={allVisibleSelected}
                            onChange={toggleVisibleTracks}
                          />
                        </th>
                        <th>Title</th>
                        <th>Artist</th>
                        <th className="bpm-cell">BPM</th>
                        <th className="key-cell">Key</th>
                        <th>Album</th>
                        <th>Genre</th>
                        <th className="year-cell">Year</th>
                        <th className="time-cell">Time</th>
                        <th>Comment</th>
                        <th>Bucket</th>
                        <th>Readiness</th>
                        <th>Status</th>
                        <th />
                      </tr>
                    </thead>
                    <tbody>
                      {filteredTracks.map((track) => {
                        const isSelected = selectedPaths.has(track.path);
                        const isUnsaved = unsavedPaths.has(track.path);
                        const trackFolder = folderKey(track.relative_folder);
                        return (
                          <tr key={track.path} className={isSelected ? "selected" : undefined}>
                            <td className="select-cell">
                              <input
                                type="checkbox"
                                aria-label={`Select ${track.title || track.filename}`}
                                checked={isSelected}
                                onChange={() => toggleTrack(track.path)}
                              />
                            </td>
                            <td>
                              <div className="title-cell">
                              <span className="note-icon" aria-hidden="true">♪</span>
                              <div>
                                <input
                                  value={track.title}
                                  placeholder={track.filename}
                                  aria-label="Title"
                                  onChange={(event) => updateTrackField(track.path, "title", event.target.value)}
                                />
                                {isSearching && trackFolder !== currentFolder ? (
                                  <button
                                    type="button"
                                    className="track-folder"
                                    title="Open this track's folder"
                                    onClick={() => openFolder(trackFolder)}
                                  >
                                    <FolderIcon size={12} /> {trackFolder || "Top folder"}
                                  </button>
                                ) : null}
                              </div>
                              </div>
                            </td>
                            <td>
                              <input
                                value={track.artist}
                                placeholder="Add artist"
                                aria-label="Artist"
                                onChange={(event) => updateTrackField(track.path, "artist", event.target.value)}
                              />
                            </td>
                            <td className="bpm-cell">
                              <input
                                value={track.bpm}
                                placeholder="—"
                                inputMode="decimal"
                                aria-label="BPM"
                                onChange={(event) => updateTrackField(track.path, "bpm", event.target.value)}
                              />
                            </td>
                            <td className="key-cell">
                              <input
                                value={track.musical_key}
                                placeholder="—"
                                aria-label="Key"
                                title="Musical key, for example 8A or Am"
                                onChange={(event) => updateTrackField(track.path, "musical_key", event.target.value)}
                              />
                            </td>
                            <td>
                              <input
                                value={track.album}
                                placeholder="Add album"
                                aria-label="Album"
                                onChange={(event) => updateTrackField(track.path, "album", event.target.value)}
                              />
                            </td>
                            <td>
                              <input
                                value={track.genre}
                                placeholder="Add genre"
                                aria-label="Genre"
                                onChange={(event) => updateTrackField(track.path, "genre", event.target.value)}
                              />
                            </td>
                            <td className="year-cell">
                              <input
                                value={track.year}
                                placeholder="—"
                                aria-label="Year"
                                onChange={(event) => updateTrackField(track.path, "year", event.target.value)}
                              />
                            </td>
                            <td className="time-cell">{formatClock(track.duration_seconds)}</td>
                            <td className="comment-cell">
                              <input
                                value={track.comment}
                                placeholder="Add comment"
                                aria-label="Comment"
                                title={track.comment || undefined}
                                onChange={(event) => updateTrackField(track.path, "comment", event.target.value)}
                              />
                            </td>
                            <td>
                              <select
                                value={track.proposed_bucket}
                                aria-label="Bucket"
                                onChange={(event) =>
                                  updateTrackField(track.path, "proposed_bucket", event.target.value)
                                }
                              >
                                {bucketOptions.map((bucket) => (
                                  <option key={bucket} value={bucket}>
                                    {humanize(bucket)}
                                  </option>
                                ))}
                              </select>
                            </td>
                            <td>
                              <select
                                value={track.live365_readiness}
                                aria-label="Readiness"
                                onChange={(event) =>
                                  updateTrackField(track.path, "live365_readiness", event.target.value)
                                }
                              >
                                {readinessOptions.map((readiness) => (
                                  <option key={readiness} value={readiness}>
                                    {humanize(readiness)}
                                  </option>
                                ))}
                              </select>
                            </td>
                            <td>
                              <span className={`pill ${track.scan_status}`}>{humanize(track.scan_status)}</span>
                              {track.metadata_dirty ? (
                                <span className="pill dirty" title="Edited here. Use Write tags to save into the file.">
                                  edited
                                </span>
                              ) : null}
                            </td>
                            <td className="save-cell">
                              {isUnsaved ? (
                                <button type="button" className="save-button" onClick={() => saveTrack(track)}>
                                  Save
                                </button>
                              ) : null}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </section>
          )}
        </>
      ) : null}
    </main>
  );
}

type FolderNode = {
  path: string;
  name: string;
  children: string[];
  childCount: number;
  trackCount: number;
  runtimeSeconds: number;
  newCount: number;
  changedCount: number;
  missingCount: number;
};

/** "(root)" and "" both mean the scanned folder itself. Nested folders use "/" between names. */
function folderKey(relativeFolder: string) {
  if (!relativeFolder || relativeFolder === "(root)") return "";
  return relativeFolder.split(/[\\/]+/).filter(Boolean).join("/");
}

function isInFolder(trackFolder: string, folder: string) {
  return !folder || trackFolder === folder || trackFolder.startsWith(`${folder}/`);
}

function parentFolder(folder: string) {
  const parts = folder.split("/");
  parts.pop();
  return parts.join("/");
}

/** Builds every folder level (including in-between folders that hold no tracks themselves) with totals for everything inside. */
function buildFolderTree(tracks: TrackRow[]) {
  const nodes = new Map<string, FolderNode>();
  const ensure = (path: string) => {
    let node = nodes.get(path);
    if (!node) {
      node = {
        path,
        name: path ? path.slice(path.lastIndexOf("/") + 1) : "All music",
        children: [],
        childCount: 0,
        trackCount: 0,
        runtimeSeconds: 0,
        newCount: 0,
        changedCount: 0,
        missingCount: 0,
      };
      nodes.set(path, node);
      if (path) {
        const parent = ensure(parentFolder(path));
        parent.children.push(path);
        parent.childCount += 1;
      }
    }
    return node;
  };
  ensure("");
  for (const track of tracks) {
    const key = folderKey(track.relative_folder);
    ensure(key);
    const parts = key ? key.split("/") : [];
    for (let depth = 0; depth <= parts.length; depth += 1) {
      const node = nodes.get(parts.slice(0, depth).join("/"))!;
      node.trackCount += 1;
      if (track.duration_seconds !== null && track.scan_status !== "missing") {
        node.runtimeSeconds += track.duration_seconds;
      }
      if (track.scan_status === "new") node.newCount += 1;
      if (track.scan_status === "changed") node.changedCount += 1;
      if (track.scan_status === "missing") node.missingCount += 1;
    }
  }
  for (const node of nodes.values()) {
    node.children.sort((a, b) =>
      nodes.get(a)!.name.localeCompare(nodes.get(b)!.name, undefined, { numeric: true, sensitivity: "base" }),
    );
  }
  return nodes;
}

function FolderIcon({ size = 20 }: { size?: number }) {
  return (
    <svg className="folder-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path
        d="M2.5 6.5A2 2 0 0 1 4.5 4.5h4.6l2 2.2h8.4a2 2 0 0 1 2 2V17.5a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z"
        fill="currentColor"
        opacity="0.35"
      />
      <path d="M2.5 9.2h19v8.3a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z" fill="currentColor" />
    </svg>
  );
}

function humanize(value: string) {
  const text = value.replace(/_/g, " ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function phaseLabel(phase: ScanProgress["phase"]) {
  if (phase === "discovering") return "Finding files:";
  if (phase === "scanning") return "Reading tags:";
  return "Saved:";
}

function formatClock(seconds: number | null) {
  if (seconds === null) return "—";
  const rounded = Math.round(seconds);
  const hours = Math.floor(rounded / 3600);
  const minutes = Math.floor((rounded % 3600) / 60);
  const secs = (rounded % 60).toString().padStart(2, "0");
  return hours > 0 ? `${hours}:${minutes.toString().padStart(2, "0")}:${secs}` : `${minutes}:${secs}`;
}

function Stat({
  label,
  value,
  hint,
  onClick,
}: {
  label: string;
  value: string;
  hint?: string;
  onClick?: () => void;
}) {
  if (onClick) {
    return (
      <button type="button" className="stat panel stat-button" onClick={onClick}>
        <div className="label">{label}</div>
        <div className="value">{value}</div>
        {hint ? <div className="stat-hint">{hint}</div> : null}
      </button>
    );
  }
  return (
    <div className="stat panel">
      <div className="label">{label}</div>
      <div className="value">{value}</div>
    </div>
  );
}

function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  for (const unit of units) {
    if (value < 1024) return `${value.toFixed(1)} ${unit}`;
    value /= 1024;
  }
  return `${value.toFixed(1)} PB`;
}

function formatRuntime(seconds: number | null) {
  if (seconds === null) return "Unknown";
  const rounded = Math.round(seconds);
  const hours = Math.floor(rounded / 3600);
  const minutes = Math.floor((rounded % 3600) / 60);
  const secs = rounded % 60;
  if (hours > 0) return `${hours}h ${minutes}m`;
  if (minutes > 0) return `${minutes}m ${secs}s`;
  return `${secs}s`;
}
