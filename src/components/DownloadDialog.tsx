import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { DownloadTag, Torrent } from "../types";

interface Props {
  torrent: Torrent;
  magnet: string;
  /** Default download folder label ("" = system Downloads). */
  defaultDir: string;
  tags: DownloadTag[];
  onCreateTag: (tag: DownloadTag) => void;
  onToast: (message: string) => void;
  onStarted: () => void;
  onClose: () => void;
}

/**
 * Modal shown when the user clicks the download button: pick the default
 * folder or one of the user's tags, or create a new tag on the spot.
 */
export default function DownloadDialog({
  torrent,
  magnet,
  defaultDir,
  tags,
  onCreateTag,
  onToast,
  onStarted,
  onClose,
}: Props) {
  const [creating, setCreating] = useState(tags.filter((t) => t.name.trim()).length === 0);
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");

  const start = async (outputFolder: string | null) => {
    try {
      await api.startDownload(magnet, outputFolder);
      onToast("Download started");
      onStarted();
    } catch (e) {
      onToast(`Download failed: ${e}`);
      onClose();
    }
  };

  const namedTags = tags.filter((t) => t.name.trim());

  const createTagAndStart = async () => {
    const cleanName = name.trim();
    if (!cleanName) return;
    let tag: DownloadTag | undefined = namedTags.find((t) => t.name === cleanName);
    if (!tag) {
      tag = { name: cleanName, folder: folder.trim() };
      onCreateTag(tag);
    }
    await start(tag.folder.trim() ? tag.folder : null);
  };

  const pickFolder = async () => {
    const dir = await open({ directory: true, title: "Choose folder for this tag" });
    if (typeof dir === "string") setFolder(dir);
  };

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal-card" role="dialog" aria-label="Download torrent">
        <h3>Download</h3>
        <p className="modal-subtitle" title={torrent.name}>
          {torrent.name}
        </p>

        {creating ? (
          <div className="tag-form">
            <label>
              Tag name
              <input
                type="text"
                autoFocus
                value={name}
                placeholder="e.g. Movies, Linux ISOs…"
                onChange={(e) => setName(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && createTagAndStart()}
              />
            </label>
            <label>
              Folder
              <div className="folder-row">
                <input
                  type="text"
                  value={folder}
                  placeholder="Empty = default download folder"
                  onChange={(e) => setFolder(e.target.value)}
                />
                <button type="button" className="btn" onClick={pickFolder}>
                  Choose…
                </button>
              </div>
            </label>
            <div className="modal-actions">
              {namedTags.length > 0 && (
                <button className="btn" onClick={() => setCreating(false)}>
                  Back
                </button>
              )}
              <button
                className="btn primary"
                disabled={!name.trim()}
                onClick={createTagAndStart}
              >
                Download
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="tag-choices">
              <button className="tag-choice" onClick={() => start(null)}>
                <span className="tag-choice-name">Default folder</span>
                <span className="tag-choice-folder">
                  {defaultDir.trim() || "System Downloads"}
                </span>
              </button>
              {namedTags.map((tag) => (
                <button
                  key={tag.name}
                  className="tag-choice"
                  onClick={() => start(tag.folder.trim() ? tag.folder : null)}
                >
                  <span className="tag-choice-name">{tag.name}</span>
                  <span className="tag-choice-folder">
                    {tag.folder.trim() || "System Downloads"}
                  </span>
                </button>
              ))}
            </div>
            <div className="modal-actions">
              <button className="btn" onClick={() => setCreating(true)}>
                ＋ New tag
              </button>
              <button className="btn" onClick={onClose}>
                Cancel
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}