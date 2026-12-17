import { useEffect, useState } from "react";
import { api } from "../api";
import type { NetworkFolder } from "../types";

interface Props {
  title: string;
  onPick: (path: string) => void;
  onClose: () => void;
}

/**
 * Lists network locations for download destinations: mounted shares (POSIX
 * paths) and SMB servers discovered on the LAN. smb:// entries are mounted
 * on demand; servers that need a login take username/password (a graphical
 * password prompt confirms the mount).
 */
export default function NetworkFolderModal({ title, onPick, onClose }: Props) {
  const [folders, setFolders] = useState<NetworkFolder[] | null>(null);
  const [connecting, setConnecting] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [manual, setManual] = useState("");
  // Credentials shown after a failed anonymous connect attempt.
  const [showCreds, setShowCreds] = useState(false);
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");

  useEffect(() => {
    api
      .listNetworkFolders()
      .then(setFolders)
      .catch(() => setFolders([]));
  }, []);

  const connect = async (url: string, withCreds = false) => {
    setConnecting(url);
    setError(null);
    try {
      const path = await api.connectSmbShare(
        url,
        withCreds ? user : undefined,
        withCreds ? pass : undefined,
      );
      onPick(path);
    } catch (e) {
      const msg = String(e);
      setError(msg);
      // Servers that need a login fail the anonymous attempt; offer creds.
      if (!msg.toLowerCase().includes("credential")) setShowCreds(true);
    } finally {
      setConnecting(null);
    }
  };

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
          <p className="section-note">Scanning the network…</p>
        ) : folders.length === 0 ? (
          <p className="section-note">
            No network shares detected. Connect a server below, or type a path
            directly — e.g. \\server\share or /mnt/nas.
          </p>
        ) : (
          <div className="tag-choices">
            {folders.map((f) => (
              <button
                key={f.path}
                className="tag-choice"
                disabled={connecting !== null}
                onClick={() =>
                  f.kind === "smb" ? connect(f.path) : onPick(f.path)
                }
              >
                <span className="tag-choice-name">
                  {connecting === f.path ? "Connecting…" : f.label}
                </span>
                <span className="tag-choice-folder">{f.path}</span>
              </button>
            ))}
          </div>
        )}

        <div className="net-manual">
          <input
            type="text"
            value={manual}
            placeholder="smb://server/share"
            onChange={(e) => setManual(e.target.value)}
            onKeyDown={(e) =>
              e.key === "Enter" && manual.trim() && connect(manual.trim(), showCreds)
            }
          />
          <button
            className="btn"
            disabled={!manual.trim() || connecting !== null}
            onClick={() => connect(manual.trim(), showCreds)}
          >
            {connecting && connecting === manual.trim() ? "Connecting…" : "Connect"}
          </button>
        </div>

        {showCreds && (
          <div className="net-creds">
            <input
              type="text"
              value={user}
              placeholder="Username"
              autoComplete="off"
              onChange={(e) => setUser(e.target.value)}
            />
            <input
              type="password"
              value={pass}
              placeholder="Password"
              autoComplete="off"
              onChange={(e) => setPass(e.target.value)}
              onKeyDown={(e) =>
                e.key === "Enter" &&
                manual.trim() &&
                user.trim() &&
                connect(manual.trim(), true)
              }
            />
            <button
              className="btn primary"
              disabled={!manual.trim() || !user.trim() || connecting !== null}
              onClick={() => connect(manual.trim(), true)}
            >
              Connect with credentials
            </button>
          </div>
        )}

        {error && <p className="dl-error">{error}</p>}

        <div className="modal-actions">
          <button className="btn" onClick={onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}