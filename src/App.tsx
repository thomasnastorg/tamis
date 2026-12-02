import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, onScanProgress, type Folder, type PhotoSummary, type ScanProgress } from "./api";
import { PhotoDetail } from "./components/PhotoDetail";
import { PhotoGrid } from "./components/PhotoGrid";
import { Sidebar } from "./components/Sidebar";
import { folderName, plural } from "./format";
import "./styles.css";

/** Pendant un scan, on rafraîchit la grille au plus une fois par intervalle. */
const REFRESH_MS = 1000;

export default function App() {
  const [folders, setFolders] = useState<Folder[]>([]);
  const [progress, setProgress] = useState<Record<number, ScanProgress>>({});
  const [current, setCurrent] = useState<number | null>(null);
  const [total, setTotal] = useState(0);
  const [version, setVersion] = useState(0);
  const [selected, setSelected] = useState<PhotoSummary | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const currentRef = useRef(current);
  currentRef.current = current;

  const refresh = useCallback(async () => {
    const [list, count] = await Promise.all([api.listFolders(), api.countPhotos(currentRef.current)]);
    setFolders(list);
    setTotal(count);
    setVersion((v) => v + 1);
  }, []);

  // Rafraîchissement limité dans le temps pendant les scans.
  const timer = useRef<number | null>(null);
  const scheduleRefresh = useCallback(() => {
    if (timer.current !== null) return;
    timer.current = window.setTimeout(() => {
      timer.current = null;
      refresh();
    }, REFRESH_MS);
  }, [refresh]);

  useEffect(() => {
    refresh();
    const unlisten = onScanProgress((p) => {
      setProgress((prev) => ({ ...prev, [p.folderId]: p }));
      if (p.phase === "indexing") scheduleRefresh();
      else if (p.phase !== "discovering") refresh();
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [refresh, scheduleRefresh]);

  useEffect(() => {
    setSelected(null);
    api.countPhotos(current).then(setTotal);
  }, [current]);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 5000);
    return () => clearTimeout(t);
  }, [toast]);

  const addFolder = async () => {
    const path = await open({ directory: true, multiple: false, title: "Choisir un dossier de photos" });
    if (typeof path !== "string") return;
    try {
      const id = await api.addFolder(path);
      setCurrent(id);
      await refresh();
    } catch (e) {
      setToast(String(e));
    }
  };

  const removeFolder = async (id: number) => {
    await api.removeFolder(id);
    setProgress(({ [id]: _, ...rest }) => rest);
    if (current === id) setCurrent(null);
    await refresh();
  };

  const currentFolder = folders.find((f) => f.id === current);
  const title = currentFolder ? folderName(currentFolder.path) : "Toutes les photos";

  return (
    <div className={`app${selected ? " with-detail" : ""}`}>
      <Sidebar
        folders={folders}
        progress={progress}
        current={current}
        onSelect={setCurrent}
        onAdd={addFolder}
        onRescan={(id) => api.rescanFolder(id).then(refresh)}
        onRemove={removeFolder}
      />

      <main className="main">
        <header className="main-head">
          <div>
            <h1>{title}</h1>
            <p className="subtitle">
              {currentFolder ? <span className="path">{currentFolder.path}</span> : null}
              {plural(total, "photo")}
            </p>
          </div>
        </header>

        {folders.length === 0 ? (
          <EmptyState onAdd={addFolder} />
        ) : total === 0 ? (
          <div className="empty">
            <p>Aucune photo trouvée ici pour l'instant.</p>
          </div>
        ) : (
          <PhotoGrid
            folderId={current}
            total={total}
            version={version}
            selectedId={selected?.id ?? null}
            onSelect={setSelected}
          />
        )}
      </main>

      {selected && <PhotoDetail photo={selected} onClose={() => setSelected(null)} />}

      {toast && (
        <div className="toast" role="alert" onClick={() => setToast(null)}>
          {toast}
        </div>
      )}
    </div>
  );
}

function EmptyState({ onAdd }: { onAdd: () => void }) {
  return (
    <div className="empty">
      <h2>Commence par ajouter un dossier</h2>
      <p>
        Tamis analyse tes photos directement sur cet ordinateur. Tes fichiers ne sont ni modifiés, ni
        déplacés, ni envoyés où que ce soit.
      </p>
      <button type="button" className="primary-btn" onClick={onAdd}>
        + Ajouter un dossier
      </button>
    </div>
  );
}
