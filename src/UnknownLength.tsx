import { useMemo, useState } from "react";
import { invoke } from "./lib/errorLog";

export type UnknownLengthTrack = {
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
  scan_status: string;
};

/// Lists tracks whose length couldn't be read, so they can be checked one by one.
export default function UnknownLength({
  tracks,
  scanId,
  onClose,
  onTrashed,
}: {
  tracks: UnknownLengthTrack[];
  scanId: string | null;
  onClose: () => void;
  onTrashed: (paths: string[]) => void;
}) {
  const [confirming, setConfirming] = useState<UnknownLengthTrack | null>(null);
  const [isTrashing, setIsTrashing] = useState(false);
  const [status, setStatus] = useState("");

  const unknown = useMemo(
    () =>
      tracks
        .filter((track) => track.scan_status !== "missing" && track.duration_seconds == null)
        .sort((a, b) => a.path.localeCompare(b.path)),
    [tracks],
  );

  async function reveal(track: UnknownLengthTrack) {
    if (!scanId) return;
    setStatus("");
    try {
      await invoke("reveal_track_in_finder", { args: { scan_id: scanId, path: track.path } });
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    }
  }

  async function moveToTrash() {
    if (!confirming || !scanId) return;
    setIsTrashing(true);
    setStatus("");
    try {
      await invoke("move_track_to_trash", { args: { scan_id: scanId, path: confirming.path } });
      onTrashed([confirming.path]);
      setStatus(`Moved “${confirming.filename}” to the Trash. You can put it back from the Trash in Finder.`);
      setConfirming(null);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setIsTrashing(false);
    }
  }

  return (
    <div className="modal-backdrop" role="presentation" onClick={() => !isTrashing && !confirming && onClose()}>
      <div
        className="modal review-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="unknown-title"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="review-head">
          <h3 id="unknown-title">Tracks with unknown length ({unknown.length.toLocaleString()})</h3>
          <button type="button" className="ghost-button" onClick={onClose} disabled={isTrashing}>
            Close
          </button>
        </div>
        <p className="dupes-note">
          Crate OS couldn’t read how long these files are. Usually the file is damaged, cut short, or isn’t really
          the format its name says. Try playing one: if it won’t play or sounds wrong, it’s safe to replace.
        </p>
        {status ? <p className="status">{status}</p> : null}

        {unknown.length === 0 ? (
          <p className="status">Every track has a known length.</p>
        ) : (
          <ul className="review-list">
            {unknown.map((track) => (
              <li key={track.path}>
                <div className="review-main">
                  <strong>{track.title || track.filename}</strong>
                  <span>{track.artist || "Unknown artist"}</span>
                  <span className="modal-path" title={track.path}>
                    {track.path}
                  </span>
                </div>
                <div className="review-facts">
                  <span>{describeFormat(track)}</span>
                  <span>{formatBytes(track.file_size_bytes)}</span>
                  <span className="review-reason">{reason(track)}</span>
                </div>
                <div className="review-actions">
                  <button type="button" className="ghost-button" disabled={!scanId} onClick={() => reveal(track)}>
                    Show in Finder
                  </button>
                  <button
                    type="button"
                    className="trash-button"
                    disabled={!scanId}
                    onClick={() => setConfirming(track)}
                  >
                    Move to Trash
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}

        {confirming ? (
          <div className="review-confirm" role="alertdialog" aria-labelledby="unknown-trash-title">
            <h3 id="unknown-trash-title">Move this file to the Trash?</h3>
            <p>
              <strong>{confirming.filename}</strong>
              <br />
              <span className="modal-path">{confirming.path}</span>
            </p>
            <p className="dupes-note">
              It goes to the Trash, so you can put it back. Playlists in other DJ apps that point at this file will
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
        ) : null}
      </div>
    </div>
  );
}

function describeFormat(track: UnknownLengthTrack) {
  const format = track.extension.replace(".", "").toUpperCase() || "Audio";
  const parts = [format];
  if (track.bitrate_kbps != null) parts.push(`${track.bitrate_kbps} kbps`);
  if (track.sample_rate_hz) parts.push(`${(track.sample_rate_hz / 1000).toLocaleString()} kHz`);
  return parts.join(" · ");
}

function reason(track: UnknownLengthTrack) {
  if (track.file_size_bytes < 100 * 1024) return "Very small file, probably cut short or empty";
  if (track.bitrate_kbps == null && track.sample_rate_hz == null) return "Couldn’t read the file at all";
  return "The file doesn’t say how long it is";
}

function formatBytes(bytes: number) {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
}
