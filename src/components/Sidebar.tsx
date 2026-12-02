import { useEffect, useState } from "react";
import type { Folder, ScanProgress } from "../api";
import { folderName, formatNumber, plural } from "../format";

type Props = {
  folders: Folder[];
  progress: Record<number, ScanProgress>;
  current: number | null;
  onSelect: (id: number | null) => void;
  onAdd: () => void;
  onRescan: (id: number) => void;
  onRemove: (id: number) => void;
};

export function Sidebar({ folders, progress, current, onSelect, onAdd, onRescan, onRemove }: Props) {
  const total = folders.reduce((sum, f) => sum + f.photoCount, 0);
  const [confirming, setConfirming] = useState<number | null>(null);

  useEffect(() => {
    if (confirming === null) return;
    const t = setTimeout(() => setConfirming(null), 3000);
    return () => clearTimeout(t);
  }, [confirming]);

  return (
    <aside className="sidebar">
      <div className="brand">
        <span className="brand-mark" aria-hidden>
          <svg viewBox="0 0 24 24" width="18" height="18">
            <path d="M3 5h18l-7 8v6l-4-2v-4z" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
          </svg>
        </span>
        Tamis
      </div>

      <nav className="nav">
        <div className="nav-title">Bibliothèque</div>
        <button
          type="button"
          className={`nav-item${current === null ? " active" : ""}`}
          onClick={() => onSelect(null)}
        >
          <span className="nav-label">Toutes les photos</span>
          <span className="nav-count">{formatNumber(total)}</span>
        </button>

        <div className="nav-title">Dossiers</div>
        {folders.length === 0 && <p className="nav-empty">Aucun dossier pour l'instant.</p>}
        {folders.map((f) => {
          const p = progress[f.id];
          const busy = f.scanning || p?.phase === "discovering" || p?.phase === "indexing";
          return (
            <div key={f.id} className={`folder${current === f.id ? " active" : ""}`}>
              <button type="button" className="nav-item" onClick={() => onSelect(f.id)} title={f.path}>
                <span className="nav-label">{folderName(f.path)}</span>
                <span className="nav-count">{formatNumber(f.photoCount)}</span>
              </button>
              <div className="folder-actions">
                <button
                  type="button"
                  className="icon-btn"
                  title="Réanalyser le dossier"
                  disabled={busy}
                  onClick={() => onRescan(f.id)}
                >
                  ↻
                </button>
                <button
                  type="button"
                  className={`icon-btn${confirming === f.id ? " danger" : ""}`}
                  title="Retirer de la bibliothèque (les fichiers ne sont pas supprimés)"
                  onClick={() => {
                    if (confirming === f.id) {
                      setConfirming(null);
                      onRemove(f.id);
                    } else setConfirming(f.id);
                  }}
                >
                  {confirming === f.id ? "Retirer ?" : "×"}
                </button>
              </div>
              <FolderStatus progress={p} busy={busy} />
            </div>
          );
        })}
      </nav>

      <div className="sidebar-footer">
        <button type="button" className="primary-btn" onClick={onAdd}>
          + Ajouter un dossier
        </button>
        <p className="local-note">
          <span className="dot" /> 100 % local : rien ne quitte cet ordinateur
        </p>
      </div>
    </aside>
  );
}

function FolderStatus({ progress: p, busy }: { progress?: ScanProgress; busy: boolean }) {
  if (busy && (!p || p.phase === "discovering")) {
    return <div className="folder-status">Recherche des photos…</div>;
  }
  if (p?.phase === "indexing") {
    const pct = p.total ? (p.processed / p.total) * 100 : 100;
    return (
      <div className="folder-status">
        <div className="progress">
          <div className="progress-bar" style={{ width: `${pct}%` }} />
        </div>
        Analyse {formatNumber(p.processed)} / {formatNumber(p.total)}
      </div>
    );
  }
  if (p?.phase === "error") {
    return <div className="folder-status error">{p.message}</div>;
  }
  if (p?.phase === "done" && p.errors > 0) {
    return <div className="folder-status warn">{plural(p.errors, "fichier illisible", "fichiers illisibles")}</div>;
  }
  return null;
}
