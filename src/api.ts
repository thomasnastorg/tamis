import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Folder = {
  id: number;
  path: string;
  photoCount: number;
  lastScanAt: number | null;
  scanning: boolean;
};

export type PhotoSummary = {
  id: number;
  fileName: string;
  kind: string;
  takenAt: string | null;
  width: number | null;
  height: number | null;
  thumbKey: string;
  thumbOk: boolean;
};

export type PhotoDetail = PhotoSummary & {
  path: string;
  size: number;
  mtime: number;
  cameraMake: string | null;
  cameraModel: string | null;
  lens: string | null;
  iso: number | null;
  exposure: string | null;
  aperture: number | null;
  focalLength: number | null;
  gpsLat: number | null;
  gpsLon: number | null;
  error: string | null;
};

export type ScanProgress = {
  folderId: number;
  phase: "discovering" | "indexing" | "done" | "cancelled" | "error";
  processed: number;
  total: number;
  errors: number;
  removed: number;
  message: string | null;
};

export const api = {
  listFolders: () => invoke<Folder[]>("list_folders"),
  addFolder: (path: string) => invoke<number>("add_folder", { path }),
  rescanFolder: (id: number) => invoke<void>("rescan_folder", { id }),
  removeFolder: (id: number) => invoke<void>("remove_folder", { id }),
  countPhotos: (folderId: number | null) => invoke<number>("count_photos", { folderId }),
  listPhotos: (folderId: number | null, offset: number, limit: number) =>
    invoke<PhotoSummary[]>("list_photos", { folderId, offset, limit }),
  getPhoto: (id: number) => invoke<PhotoDetail | null>("get_photo", { id }),
};

export const onScanProgress = (cb: (p: ScanProgress) => void): Promise<UnlistenFn> =>
  listen<ScanProgress>("scan-progress", (e) => cb(e.payload));

export const thumbUrl = (key: string) => convertFileSrc(key, "thumb");
