import { useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "./lib/errorLog";

export type DuplicateTrack = {
  path: string;
  relative_folder: string;
  filename: string;
  extension: string;
  file_size_bytes: number;
  title: string;
  artist: string;
  duration_seconds: number | null;
  bitrate_kbps: number | null;
  sample_rate_hz: number | null;
  bit_depth: number | null;
  scan_status: string;
};

type Copy = DuplicateTrack & { score: number; quality: Quality };
type Group = { key: string; title: string; artist: string; copies: Copy[] };
type Quality = { label: string; detail: string; tier: "lossless" | "high" | "ok" | "low" | "unknown" };

const losslessExtensions = new Set([".flac", ".wav", ".aif", ".aiff", ".alac"]);
const standardBitrates = [64, 96, 112, 128, 160, 192, 224, 256, 320];

export default function Duplicates({
  tracks,
  scanId,
  onTrashed,
  onOpenFolder,
}: {
  tracks: DuplicateTrack[];
  scanId: string | null;
  onTrashed: (paths: string[]) => void;
  onOpenFolder: (relativeFolder: string) => void;
}) {
  const [confirming, setConfirming] = useState<{ copy: Copy; group: Group } | null>(null);
  const [isTrashing, setIsTrashing] = useState(false);
  const [status, setStatus] = useState("");
  const [onlyLowQuality, setOnlyLowQuality] = useState(false);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [bulkConfirming, setBulkConfirming] = useState(false);
  const [bulkProgress, setBulkProgress] = useState<{ done: number; total: number } | null>(null);

  const groups = useMemo(() => findDuplicates(tracks), [tracks]);
  const shown = onlyLowQuality
    ? groups.filter((group) => group.copies.some((copy) => copy.quality.tier === "low"))
    : groups;
  const extraCopies = groups.reduce((sum, group) => sum + group.copies.length - 1, 0);
  const extraBytes = groups.reduce(
    (sum, group) => sum + group.copies.slice(1).reduce((inner, copy) => inner + copy.file_size_bytes, 0),
    0,
  );
  // Only extra copies can be picked: the best copy of a song is never selectable.
  const selectable = (copy: Copy, index: number) => index > 0 && copy.scan_status !== "missing";
  const shownExtras = shown.flatMap((group) => group.copies.filter(selectable));
  const pickedCopies = groups.flatMap((group) =>
    group.copies.filter((copy, index) => selectable(copy, index) && checked.has(copy.path)),
  );
  const pickedBytes = pickedCopies.reduce((sum, copy) => sum + copy.file_size_bytes, 0);
  const pickedSongs = groups.filter((group) =>
    group.copies.some((copy, index) => selectable(copy, index) && checked.has(copy.path)),
  ).length;
  const pickedUnknown = pickedCopies.some((copy) => copy.quality.tier === "unknown");
  const allShownPicked = shownExtras.length > 0 && shownExtras.every((copy) => checked.has(copy.path));

  function toggleCopy(path: string) {
    setChecked((current) => {
      const next = new Set(current);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  function toggleAllShown() {
    setChecked((current) => {
      const next = new Set(current);
      for (const copy of shownExtras) {
        if (allShownPicked) next.delete(copy.path);
        else next.add(copy.path);
      }
      return next;
    });
  }

  async function moveCheckedToTrash() {
    if (!scanId || pickedCopies.length === 0) return;
    setIsTrashing(true);
    setStatus("");
    const total = pickedCopies.length;
    setBulkProgress({ done: 0, total });
    const unlisten = await listen<number>("trash-progress", (event) => setBulkProgress({ done: event.payload, total }));
    let moved: string[] = [];
    let failure = "";
    try {
      const result = await invoke<{ moved: string[]; failed_path: string | null; error: string | null }>(
        "move_tracks_to_trash",
        { args: { scan_id: scanId, paths: pickedCopies.map((copy) => copy.path) } },
      );
      moved = result.moved;
      if (result.failed_path) {
        const name = result.failed_path.split("/").pop();
        failure = `Stopped at “${name}”: ${result.error ?? "it couldn’t be moved"}`;
      }
    } catch (error) {
      failure = error instanceof Error ? error.message : String(error);
    } finally {
      unlisten();
    }
    if (moved.length > 0) onTrashed(moved);
    const gone = new Set(moved);
    setChecked((current) => new Set([...current].filter((path) => !gone.has(path))));
    setStatus(
      `Moved ${moved.length.toLocaleString()} ${moved.length === 1 ? "copy" : "copies"} to the Trash. To undo, drag them back out of the Trash.` +
        (failure ? ` ${failure}` : ""),
    );
    setBulkProgress(null);
    setBulkConfirming(false);
    setIsTrashing(false);
  }

  const needsRescan = tracks.length > 0 && tracks.every((track) => track.bitrate_kbps == null);

  async function moveToTrash() {
    if (!confirming || !scanId) return;
    setIsTrashing(true);
    setStatus("");
    try {
      await invoke("move_track_to_trash", { args: { scan_id: scanId, path: confirming.copy.path } });
      onTrashed([confirming.copy.path]);
      setStatus(`Moved “${confirming.copy.filename}” to the Trash. To undo, drag it back out of the Trash.`);
      setConfirming(null);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setIsTrashing(false);
    }
  }

  return (
    <section className="panel dupes">
      <div className="dupes-head">
        <div>
          <h2>Duplicates</h2>
          <p className="status">
            {groups.length === 0
              ? "No songs with more than one copy were found."
              : `${groups.length.toLocaleString()} songs have more than one copy. Keeping only the best copy of each would free ${formatBytes(extraBytes)} (${extraCopies.toLocaleString()} files).`}
          </p>
          <p className="dupes-note">
            Copies match when the artist and title are the same and the lengths are within a few seconds, so an
            extended mix and a radio edit stay separate. Nothing is deleted unless you choose it, and files go to
            the Trash, where you can drag them back out.
          </p>
        </div>
        <label className="dupes-filter">
          <input type="checkbox" checked={onlyLowQuality} onChange={(event) => setOnlyLowQuality(event.target.checked)} />
          Only songs with a low-quality copy
        </label>
      </div>
      {needsRescan ? (
        <p className="dupes-warning">Scan your library again to see the quality of each copy. Older scans didn’t record it.</p>
      ) : null}
      {status ? <p className="status">{status}</p> : null}

      {shownExtras.length > 0 ? (
        <div className="dupes-bulk">
          <label>
            <input type="checkbox" checked={allShownPicked} onChange={toggleAllShown} />
            Select all extra copies{onlyLowQuality ? " in these songs" : ""} ({shownExtras.length.toLocaleString()}). The best
            copy of each song is always kept.
          </label>
          <button
            type="button"
            className="danger-button"
            disabled={!scanId || pickedCopies.length === 0 || isTrashing}
            onClick={() => setBulkConfirming(true)}
          >
            Move {pickedCopies.length.toLocaleString()} {pickedCopies.length === 1 ? "copy" : "copies"} to Trash
          </button>
        </div>
      ) : null}

      <div className="dupe-groups">
        {shown.map((group) => (
          <article key={group.key} className="dupe-group">
            <div className="dupe-group-head">
              <span className="note-icon" aria-hidden="true">♪</span>
              <div>
                <strong>{group.title}</strong>
                <span>{group.artist || "Unknown artist"}</span>
              </div>
              <em>{group.copies.length} copies</em>
            </div>
            <ul>
              {group.copies.map((copy, index) => (
                <li key={copy.path} className={index === 0 ? "best" : undefined}>
                  {selectable(copy, index) ? (
                    <input
                      type="checkbox"
                      aria-label={`Select ${copy.filename}`}
                      checked={checked.has(copy.path)}
                      onChange={() => toggleCopy(copy.path)}
                    />
                  ) : (
                    <span />
                  )}
                  <span className={`quality ${copy.quality.tier}`}>{copy.quality.label}</span>
                  <span className="quality-detail">{copy.quality.detail}</span>
                  <span className="copy-size">{formatBytes(copy.file_size_bytes)}</span>
                  <span className="copy-time">{formatClock(copy.duration_seconds)}</span>
                  <button
                    type="button"
                    className="copy-folder"
                    title={copy.path}
                    onClick={() => onOpenFolder(copy.relative_folder)}
                  >
                    {folderLabel(copy.relative_folder)} / {copy.filename}
                  </button>
                  {index === 0 ? (
                    <span className="keep-tag">Best copy</span>
                  ) : (
                    <button
                      type="button"
                      className="trash-button"
                      disabled={!scanId || copy.scan_status === "missing"}
                      onClick={() => setConfirming({ copy, group })}
                    >
                      Move to Trash
                    </button>
                  )}
                </li>
              ))}
            </ul>
          </article>
        ))}
      </div>

      {bulkConfirming ? (
        <div className="modal-backdrop" role="presentation" onClick={() => !isTrashing && setBulkConfirming(false)}>
          <div
            className="modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="bulk-trash-title"
            onClick={(event) => event.stopPropagation()}
          >
            <h3 id="bulk-trash-title">
              Move {pickedCopies.length.toLocaleString()} {pickedCopies.length === 1 ? "copy" : "copies"} to the Trash?
            </h3>
            <p>
              {formatBytes(pickedBytes)} from {pickedSongs.toLocaleString()} {pickedSongs === 1 ? "song" : "songs"}.
            </p>
            <p className="modal-keep">The best copy of each song stays where it is.</p>
            {pickedUnknown ? (
              <p className="dupes-warning">
                Some of these songs have copies of unknown quality, so the “best copy” is a guess. Rescan first to be
                sure.
              </p>
            ) : null}
            <p className="dupes-note">
              They go to the Trash, so you can drag them back out. Playlists in other DJ apps that point at these files will
              lose them.
            </p>
            {bulkProgress ? (
              <p className="status">
                Moving {bulkProgress.done.toLocaleString()} of {bulkProgress.total.toLocaleString()}…
              </p>
            ) : null}
            <div className="modal-actions">
              <button type="button" className="ghost-button" disabled={isTrashing} onClick={() => setBulkConfirming(false)}>
                Cancel
              </button>
              <button type="button" className="danger-button" disabled={isTrashing} onClick={moveCheckedToTrash}>
                {isTrashing ? "Moving…" : `Move ${pickedCopies.length.toLocaleString()} to Trash`}
              </button>
            </div>
          </div>
        </div>
      ) : null}

      {confirming ? (
        <div className="modal-backdrop" role="presentation" onClick={() => !isTrashing && setConfirming(null)}>
          <div
            className="modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="trash-title"
            onClick={(event) => event.stopPropagation()}
          >
            <h3 id="trash-title">Move this copy to the Trash?</h3>
            <p>
              <strong>{confirming.copy.filename}</strong>
              <br />
              <span className="modal-path">{confirming.copy.path}</span>
            </p>
            <p>
              {confirming.copy.quality.label} · {confirming.copy.quality.detail} · {formatBytes(confirming.copy.file_size_bytes)}
            </p>
            <p className="modal-keep">
              You’ll still have the {confirming.group.copies[0].quality.label} copy in{" "}
              {folderLabel(confirming.group.copies[0].relative_folder)}.
            </p>
            <p className="dupes-note">
              It goes to the Trash, so you can drag it back out. Playlists in other DJ apps that point at this file will
              lose it.
            </p>
            <div className="modal-actions">
              <button type="button" className="ghost-button" disabled={isTrashing} onClick={() => setConfirming(null)}>
                Cancel
              </button>
              <button type="button" className="danger-button" disabled={isTrashing} onClick={moveToTrash}>
                {isTrashing ? "Moving…" : "Move to Trash"}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </section>
  );
}

export function countDuplicateGroups(tracks: DuplicateTrack[]) {
  return findDuplicates(tracks).length;
}

function findDuplicates(tracks: DuplicateTrack[]): Group[] {
  const byName = new Map<string, DuplicateTrack[]>();
  for (const track of tracks) {
    if (track.scan_status === "missing") continue;
    const title = comparable(track.title || stripCopySuffix(track.filename.replace(/\.[^.]+$/, "")));
    if (!title) continue;
    const key = `${comparable(track.artist)}|${title}`;
    const list = byName.get(key) ?? [];
    list.push(track);
    byName.set(key, list);
  }

  const groups: Group[] = [];
  for (const [key, list] of byName) {
    if (list.length < 2) continue;
    // Split by length so different edits of the same song are not called duplicates.
    const sorted = [...list].sort((a, b) => (a.duration_seconds ?? 0) - (b.duration_seconds ?? 0));
    let cluster: DuplicateTrack[] = [];
    const flush = () => {
      if (cluster.length > 1) {
        const copies = cluster
          .map((track) => ({ ...track, quality: describeQuality(track), score: qualityScore(track) }))
          .sort((a, b) => b.score - a.score || b.file_size_bytes - a.file_size_bytes);
        groups.push({
          key: `${key}|${groups.length}`,
          title: copies[0].title || copies[0].filename,
          artist: copies[0].artist,
          copies,
        });
      }
      cluster = [];
    };
    for (const track of sorted) {
      const last = cluster[cluster.length - 1];
      const close =
        !last ||
        last.duration_seconds == null ||
        track.duration_seconds == null ||
        Math.abs(track.duration_seconds - last.duration_seconds) <= 4;
      if (!close) flush();
      cluster.push(track);
    }
    flush();
  }
  return groups.sort((a, b) => `${a.artist} ${a.title}`.localeCompare(`${b.artist} ${b.title}`));
}

function comparable(value: string) {
  return value
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/&/g, " and ")
    .replace(/[^a-z0-9()[\]]+/g, " ")
    .trim();
}

function stripCopySuffix(stem: string) {
  return stem.replace(/(\s*-?\s*copy(\s*\d+)?|\s*\(\d+\))$/i, "");
}

function isLossless(track: DuplicateTrack) {
  return losslessExtensions.has(track.extension.toLowerCase()) || (track.extension === ".m4a" && track.bit_depth != null);
}

function snapBitrate(kbps: number) {
  const near = standardBitrates.find((rate) => Math.abs(rate - kbps) <= 4);
  return near ?? kbps;
}

function describeQuality(track: DuplicateTrack): Quality {
  const format = track.extension.replace(".", "").toUpperCase() || "Audio";
  const khz = track.sample_rate_hz ? `${(track.sample_rate_hz / 1000).toLocaleString()} kHz` : "";
  if (isLossless(track)) {
    const detail = [track.bit_depth ? `${track.bit_depth}-bit` : "", khz].filter(Boolean).join(" / ");
    return { label: `${format} lossless`, detail: detail || "Lossless", tier: "lossless" };
  }
  if (track.bitrate_kbps == null) {
    return { label: format, detail: "Quality unknown, rescan", tier: "unknown" };
  }
  const kbps = snapBitrate(track.bitrate_kbps);
  const tier = kbps >= 256 ? "high" : kbps >= 192 ? "ok" : "low";
  return { label: `${format} ${kbps} kbps`, detail: [tierWord(tier), khz].filter(Boolean).join(" · "), tier };
}

function tierWord(tier: Quality["tier"]) {
  if (tier === "high") return "High quality";
  if (tier === "ok") return "OK";
  if (tier === "low") return "Low quality";
  return "";
}

function qualityScore(track: DuplicateTrack) {
  if (isLossless(track)) {
    return 100000 + (track.bit_depth ?? 16) * 1000 + (track.sample_rate_hz ?? 44100) / 100;
  }
  return (track.bitrate_kbps ?? 0) * 10 + (track.sample_rate_hz ?? 0) / 10000;
}

function folderLabel(relativeFolder: string) {
  return !relativeFolder || relativeFolder === "(root)" ? "Top folder" : relativeFolder;
}

function formatBytes(bytes: number) {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
}

function formatClock(seconds: number | null) {
  if (seconds == null) return "—";
  const rounded = Math.round(seconds);
  return `${Math.floor(rounded / 60)}:${(rounded % 60).toString().padStart(2, "0")}`;
}
