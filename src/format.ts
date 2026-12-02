const dateFmt = new Intl.DateTimeFormat("fr-FR", { dateStyle: "long", timeStyle: "short" });
const numberFmt = new Intl.NumberFormat("fr-FR");

export const formatNumber = (n: number) => numberFmt.format(n);

/** `takenAt` est l'heure locale de l'appareil, sans fuseau : on l'affiche telle quelle. */
export const formatTakenAt = (takenAt: string) => dateFmt.format(new Date(takenAt));

export const formatUnix = (seconds: number) => dateFmt.format(new Date(seconds * 1000));

export function formatSize(bytes: number) {
  const units = ["o", "Ko", "Mo", "Go"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toLocaleString("fr-FR", { maximumFractionDigits: unit ? 1 : 0 })} ${units[unit]}`;
}

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export function plural(n: number, singular: string, pluralForm = `${singular}s`) {
  return `${formatNumber(n)} ${n > 1 ? pluralForm : singular}`;
}
