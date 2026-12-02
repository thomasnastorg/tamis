import { useEffect, useState } from "react";
import { api, thumbUrl, type PhotoDetail as Detail, type PhotoSummary } from "../api";
import { formatSize, formatTakenAt, formatUnix } from "../format";

export function PhotoDetail({ photo, onClose }: { photo: PhotoSummary; onClose: () => void }) {
  const [detail, setDetail] = useState<Detail | null>(null);

  useEffect(() => {
    let alive = true;
    api.getPhoto(photo.id).then((d) => alive && setDetail(d));
    return () => {
      alive = false;
    };
  }, [photo.id]);

  const d = detail?.id === photo.id ? detail : null;
  const camera = [d?.cameraMake, d?.cameraModel].filter(Boolean).join(" ");
  const settings = [
    d?.aperture && `f/${d.aperture.toLocaleString("fr-FR", { maximumFractionDigits: 1 })}`,
    d?.exposure,
    d?.iso && `ISO ${d.iso}`,
    d?.focalLength && `${Math.round(d.focalLength)} mm`,
  ].filter(Boolean);

  return (
    <aside className="detail">
      <div className="detail-head">
        <h2 title={photo.fileName}>{photo.fileName}</h2>
        <button type="button" className="icon-btn" onClick={onClose} title="Fermer (Échap)">
          ×
        </button>
      </div>

      <div className="detail-preview">
        {photo.thumbOk ? (
          <img src={thumbUrl(photo.thumbKey)} alt={photo.fileName} />
        ) : (
          <span className="cell-missing">
            <span>{photo.kind.toUpperCase()}</span>
            <small>aperçu indisponible</small>
          </span>
        )}
      </div>

      {d && (
        <dl className="meta">
          <Row label="Date">{d.takenAt ? formatTakenAt(d.takenAt) : `${formatUnix(d.mtime)} (fichier)`}</Row>
          {d.width && d.height && (
            <Row label="Dimensions">
              {d.width} × {d.height} px · {((d.width * d.height) / 1e6).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} Mpx
            </Row>
          )}
          <Row label="Fichier">
            {d.kind.toUpperCase()} · {formatSize(d.size)}
          </Row>
          {camera && <Row label="Appareil">{camera}</Row>}
          {d.lens && <Row label="Objectif">{d.lens}</Row>}
          {settings.length > 0 && <Row label="Réglages">{settings.join(" · ")}</Row>}
          {d.gpsLat !== null && d.gpsLon !== null && (
            <Row label="Position">
              {d.gpsLat.toFixed(5)}, {d.gpsLon.toFixed(5)}
            </Row>
          )}
          <Row label="Emplacement">
            <span className="path">{d.path}</span>
          </Row>
          {d.error && (
            <Row label="Problème">
              <span className="error">{d.error}</span>
            </Row>
          )}
        </dl>
      )}
    </aside>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </>
  );
}
