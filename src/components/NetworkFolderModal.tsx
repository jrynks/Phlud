import { useEffect, useState } from "react";
import { api } from "../api";
import type { NetworkFolder } from "../types";

interface Props {
  title: string;
  onPick: (path: string) => void;
  onClose: () => void;
}

/**
 * Lists network folders (SMB/NFS/SSHFS shares, gvfs mounts, mapped drives)
 * detected on this machine so the user can file downloads there.
 */
export default function NetworkFolderModal({ title, onPick, onClose }: Props) {
  const [folders, setFolders] = useState<NetworkFolder[] | null>(null);

  useEffect(() => {
    api
      .listNetworkFolders()
      .then(setFolders)
      .catch(() => setFolders([]));
  }, []);

  return (
    <div
      className="modal-overlay"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div className="modal-card" role="dialog" aria-label="Network folders">
        <h3>Network folders</h3>
        <p className="modal-subtitle" title={title}>
          {title}
        </p>
        {folders === null ? (
          <p className="section-note">Scanning for network shares…</p>
        ) : folders.length === 0 ? (
          <p className="section-note">
            No network shares detected. Mount a share or connect to a server in
            your file manager, then reopen this list — or type a path directly,
            e.g. \\server\share or /mnt/nas.
          </p>
        ) : (
          <div className="tag-choices">
            {folders.map((f) => (
              <button
                key={f.path}
                className="tag-choice"
                onClick={() => onPick(f.path)}
              >
                <span className="tag-choice-name">{f.label}</span>
                <span className="tag-choice-folder">{f.path}</span>
              </button>
            ))}
          </div>
        )}
        <div className="modal-actions">
          <button className="btn" onClick={onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}