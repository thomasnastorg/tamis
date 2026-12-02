import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, useState } from "react";
import { api, thumbUrl, type PhotoSummary } from "../api";

/** Nombre de photos demandées au backend à la fois. */
const PAGE = 240;
const MIN_CELL = 168;
const GAP = 4;
const PADDING = 16;

type Page = { gen: number; items: PhotoSummary[] };

type Props = {
  folderId: number | null;
  total: number;
  /** Incrémenté quand la bibliothèque change (scan en cours) : les pages visibles sont rechargées. */
  version: number;
  selectedId: number | null;
  onSelect: (photo: PhotoSummary | null) => void;
};

/**
 * Grille virtualisée : seules les lignes visibles sont rendues, et les photos sont chargées
 * page par page à la demande. Tient sans problème plusieurs centaines de milliers de photos.
 */
export function PhotoGrid({ folderId, total, version, selectedId, onSelect }: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const pages = useRef(new Map<number, Page>());
  const inflight = useRef(new Set<string>());
  const gen = useRef(0);
  const folderRef = useRef(folderId);
  const [, rerender] = useReducer((x: number) => x + 1, 0);

  // Changement de dossier : on repart de zéro.
  useLayoutEffect(() => {
    folderRef.current = folderId;
    pages.current.clear();
    gen.current++;
    scrollRef.current?.scrollTo({ top: 0 });
    rerender();
  }, [folderId]);

  // Bibliothèque modifiée : on garde l'affichage actuel mais on le marque comme périmé.
  useEffect(() => {
    gen.current++;
    rerender();
  }, [version]);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setWidth(el.clientWidth - PADDING * 2));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const cols = Math.max(1, Math.floor((width + GAP) / (MIN_CELL + GAP)));
  const cell = width > 0 ? (width - GAP * (cols - 1)) / cols : MIN_CELL;
  const rowCount = Math.ceil(total / cols);

  const virtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => cell + GAP,
    overscan: 6,
    paddingStart: PADDING,
    paddingEnd: PADDING,
  });

  useLayoutEffect(() => {
    virtualizer.measure();
  }, [virtualizer, cell]);

  const photoAt = useCallback(
    (index: number) => pages.current.get(Math.floor(index / PAGE))?.items[index % PAGE],
    [],
  );

  const ensurePage = useCallback((page: number) => {
    const g = gen.current;
    const f = folderRef.current;
    if (pages.current.get(page)?.gen === g) return;
    const key = `${g}:${page}`;
    if (inflight.current.has(key)) return;
    inflight.current.add(key);
    api
      .listPhotos(f, page * PAGE, PAGE)
      .then((items) => {
        if (folderRef.current !== f) return;
        const existing = pages.current.get(page);
        if (!existing || existing.gen <= g) pages.current.set(page, { gen: g, items });
        rerender();
      })
      .catch(console.error)
      .finally(() => inflight.current.delete(key));
  }, []);

  const rows = virtualizer.getVirtualItems();

  // Charge les pages qui couvrent les lignes visibles.
  useEffect(() => {
    if (!rows.length || !total) return;
    const first = rows[0].index * cols;
    const last = Math.min(total - 1, (rows[rows.length - 1].index + 1) * cols - 1);
    for (let p = Math.floor(first / PAGE); p <= Math.floor(last / PAGE); p++) ensurePage(p);
  });

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") return onSelect(null);
    const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols }[e.key];
    if (!step || selectedId === null) return;
    e.preventDefault();
    let current = -1;
    for (const [p, page] of pages.current) {
      const i = page.items.findIndex((x) => x.id === selectedId);
      if (i >= 0) current = p * PAGE + i;
    }
    if (current < 0) return;
    const next = Math.min(total - 1, Math.max(0, current + step));
    const photo = photoAt(next);
    if (photo) {
      onSelect(photo);
      virtualizer.scrollToIndex(Math.floor(next / cols));
    }
  };

  return (
    <div className="grid-scroll" ref={scrollRef} tabIndex={0} onKeyDown={onKeyDown}>
      <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
        {rows.map((row) => (
          <div
            key={row.key}
            className="grid-row"
            style={{
              transform: `translateY(${row.start}px)`,
              height: cell,
              gridTemplateColumns: `repeat(${cols}, ${cell}px)`,
              gap: GAP,
              left: PADDING,
            }}
          >
            {Array.from({ length: cols }, (_, c) => {
              const index = row.index * cols + c;
              if (index >= total) return null;
              const photo = photoAt(index);
              return (
                <Cell
                  key={c}
                  photo={photo}
                  selected={photo !== undefined && photo.id === selectedId}
                  onClick={() => photo && onSelect(photo)}
                />
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}

function Cell({ photo, selected, onClick }: { photo?: PhotoSummary; selected: boolean; onClick: () => void }) {
  const [loaded, setLoaded] = useState(false);
  const key = photo?.thumbKey;
  useEffect(() => setLoaded(false), [key]);

  return (
    <button
      type="button"
      className={`cell${selected ? " selected" : ""}`}
      onClick={onClick}
      title={photo?.fileName}
      tabIndex={-1}
    >
      {!photo ? null : photo.thumbOk ? (
        <img
          src={thumbUrl(photo.thumbKey)}
          alt={photo.fileName}
          draggable={false}
          decoding="async"
          className={loaded ? "loaded" : ""}
          onLoad={() => setLoaded(true)}
        />
      ) : (
        <span className="cell-missing">
          <span>{photo.kind.toUpperCase()}</span>
          <small>aperçu indisponible</small>
        </span>
      )}
    </button>
  );
}
