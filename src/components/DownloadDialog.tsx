import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { DownloadTag, Torrent } from "../types";
import { CloseIcon, DownloadIcon, FolderIcon, PlusIcon, SpinnerIcon, TagIcon } from "./Icons";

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
  const [starting, setStarting] = useState<string | null>(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const start = async (key: string, outputFolder: string | null) => {
    if (starting !== null) return;
    setStarting(key);
    try {
      await api.startDownload(magnet, outputFolder, torrent.name);
      if (!mountedRef.current) return;
      onToast("Cargo transfer started");
      onStarted();
    } catch (e) {
      if (!mountedRef.current) return;
      onToast(`Download failed: ${e}`);
      setStarting(null);
    }
  };

  const namedTags = tags.filter((t) => t.name.trim());

  const createTagAndStart = async () => {
    const cleanName = name.trim();
    if (!cleanName || starting !== null) return;
    let tag: DownloadTag | undefined = namedTags.find((t) => t.name === cleanName);
    if (!tag) {
      tag = { name: cleanName, folder: folder.trim() };
      onCreateTag(tag);
    }
    await start("__create__", tag.folder.trim() ? tag.folder : null);
  };

  const pickFolder = async () => {
    const dir = await open({ directory: true, title: "Choose folder for this tag" });
    if (typeof dir === "string") setFolder(dir);
  };

  return (
    <div
      className="modal-overlay"
      onMouseDown={(e) => e.target === e.currentTarget && starting === null && onClose()}
    >
      <div className="modal-card" role="dialog" aria-label="Download torrent">
        <div className="modal-header">
          <div className="modal-title-group">
            <span className="modal-icon">
              <DownloadIcon size={17} />
            </span>
            <div>
              <h3>Stow Cargo</h3>
              <p className="modal-subtitle" title={torrent.name}>
                {torrent.name}
              </p>
            </div>
          </div>
          <button
            type="button"
            className="icon-btn"
            disabled={starting !== null}
            onClick={onClose}
            aria-label="Close"
          >
            <CloseIcon size={16} />
          </button>
        </div>

        {creating ? (
          <div className="tag-form">
            <label className="field-label">
              <span>Destination tag</span>
              <input
                type="text"
                autoFocus
                value={name}
                disabled={starting !== null}
                placeholder="e.g. Movies, Linux ISOs, Music…"
                onChange={(e) => setName(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && createTagAndStart()}
              />
            </label>
            <label className="field-label">
              <span>Folder</span>
              <div className="folder-row">
                <input
                  type="text"
                  value={folder}
                  disabled={starting !== null}
                  placeholder="Empty = default download folder"
                  onChange={(e) => setFolder(e.target.value)}
                />
                <button
                  type="button"
                  className="btn"
                  disabled={starting !== null}
                  onClick={pickFolder}
                >
                  <FolderIcon size={14} /> Choose…
                </button>
              </div>
            </label>
            <div className="modal-actions">
              {namedTags.length > 0 ? (
                <button
                  type="button"
                  className="btn"
                  disabled={starting !== null}
                  onClick={() => setCreating(false)}
                >
                  Back
                </button>
              ) : (
                <button
                  type="button"
                  className="btn"
                  disabled={starting !== null}
                  onClick={() => start("__default__", null)}
                >
                  Use default folder
                </button>
              )}
              <button
                type="button"
                className="btn primary"
                disabled={!name.trim() || starting !== null}
                onClick={createTagAndStart}
              >
                {starting === "__create__" ? (
                  <>
                    <SpinnerIcon size={14} /> Starting…
                  </>
                ) : (
                  "Start download"
                )}
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="tag-choices">
              <button
                type="button"
                className="tag-choice"
                disabled={starting !== null}
                onClick={() => start("__default__", null)}
              >
                <span className="tag-choice-icon">
                  {starting === "__default__" ? <SpinnerIcon size={15} /> : <FolderIcon size={15} />}
                </span>
                <span className="tag-choice-body">
                  <span className="tag-choice-name">
                    {starting === "__default__" ? "Starting…" : "Default folder"}
                  </span>
                  <span className="tag-choice-folder">
                    {defaultDir.trim() || "System Downloads"}
                  </span>
                </span>
              </button>
              {namedTags.map((tag, i) => (
                <button
                  type="button"
                  key={`${tag.name}-${i}`}
                  className="tag-choice"
                  disabled={starting !== null}
                  onClick={() => start(tag.name, tag.folder.trim() ? tag.folder : null)}
                >
                  <span className="tag-choice-icon">
                    {starting === tag.name ? <SpinnerIcon size={15} /> : <TagIcon size={15} />}
                  </span>
                  <span className="tag-choice-body">
                    <span className="tag-choice-name">
                      {starting === tag.name ? "Starting…" : tag.name}
                    </span>
                    <span className="tag-choice-folder">
                      {tag.folder.trim() || "System Downloads"}
                    </span>
                  </span>
                </button>
              ))}
            </div>
            <div className="modal-actions">
              <button
                type="button"
                className="btn"
                disabled={starting !== null}
                onClick={() => setCreating(true)}
              >
                <PlusIcon size={14} /> New tag
              </button>
              <button
                type="button"
                className="btn subtle"
                disabled={starting !== null}
                onClick={onClose}
              >
                Cancel
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
