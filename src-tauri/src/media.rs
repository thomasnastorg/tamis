//! Lecture des formats d'image : détection, métadonnées EXIF et génération des miniatures.
//!
//! Les originaux sont uniquement **lus**, jamais modifiés.

use anyhow::{Context, Result, bail};
use exif::{In, Tag, Value};
use image::{DynamicImage, ImageReader, codecs::jpeg::JpegEncoder, metadata::Orientation};
use std::{fs::File, io::BufReader, path::Path};

/// Côté le plus long d'une miniature, en pixels (≈ 2× la taille d'une case de la grille sur un écran Retina).
pub const THUMB_SIZE: u32 = 480;
const THUMB_QUALITY: u8 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Png,
    Heic,
    Tiff,
    Webp,
    Gif,
    Bmp,
    Raw,
}

impl Kind {
    pub fn from_path(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "jpg" | "jpeg" | "jpe" => Kind::Jpeg,
            "png" => Kind::Png,
            "heic" | "heif" | "hif" => Kind::Heic,
            "tif" | "tiff" => Kind::Tiff,
            "webp" => Kind::Webp,
            "gif" => Kind::Gif,
            "bmp" => Kind::Bmp,
            "dng" | "cr2" | "cr3" | "crw" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "raf" | "orf"
            | "rw2" | "pef" | "srw" | "x3f" | "3fr" | "erf" | "kdc" | "mrw" | "rwl" | "iiq" => {
                Kind::Raw
            }
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Jpeg => "jpeg",
            Kind::Png => "png",
            Kind::Heic => "heic",
            Kind::Tiff => "tiff",
            Kind::Webp => "webp",
            Kind::Gif => "gif",
            Kind::Bmp => "bmp",
            Kind::Raw => "raw",
        }
    }

    /// HEIC et RAW ne sont pas décodables en Rust pur : on passe par le décodeur du système.
    fn needs_system_decoder(self) -> bool {
        matches!(self, Kind::Heic | Kind::Raw)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Metadata {
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Date de prise de vue telle qu'écrite par l'appareil (heure locale), format `YYYY-MM-DDTHH:MM:SS`.
    pub taken_at: Option<String>,
    /// Même date convertie en secondes (interprétée comme UTC), utilisée uniquement pour trier.
    pub taken_ts: Option<i64>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub exposure: Option<String>,
    pub aperture: Option<f64>,
    pub focal_length: Option<f64>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
    pub orientation: Option<u32>,
}

/// Lit l'EXIF d'un fichier. Ne renvoie jamais d'erreur : un fichier sans EXIF donne des champs vides.
pub fn read_metadata(path: &Path) -> Metadata {
    let Ok(file) = File::open(path) else {
        return Metadata::default();
    };
    let mut reader = BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return Metadata::default();
    };
    let field = |tag| exif.get_field(tag, In::PRIMARY);
    let uint = |tag| field(tag).and_then(|f| f.value.get_uint(0));

    let mut m = Metadata {
        camera_make: field(Tag::Make).and_then(ascii),
        camera_model: field(Tag::Model).and_then(ascii),
        lens: field(Tag::LensModel).and_then(ascii),
        iso: uint(Tag::PhotographicSensitivity),
        aperture: field(Tag::FNumber).and_then(rational),
        focal_length: field(Tag::FocalLength).and_then(rational),
        exposure: field(Tag::ExposureTime).and_then(rational).and_then(format_exposure),
        orientation: uint(Tag::Orientation),
        width: uint(Tag::PixelXDimension).or_else(|| uint(Tag::ImageWidth)),
        height: uint(Tag::PixelYDimension).or_else(|| uint(Tag::ImageLength)),
        gps_lat: gps_coord(&exif, Tag::GPSLatitude, Tag::GPSLatitudeRef),
        gps_lon: gps_coord(&exif, Tag::GPSLongitude, Tag::GPSLongitudeRef),
        ..Default::default()
    };

    let date = [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime]
        .into_iter()
        .find_map(|tag| field(tag).and_then(parse_datetime));
    if let Some((text, ts)) = date {
        m.taken_at = Some(text);
        m.taken_ts = Some(ts);
    }
    m
}

/// Génère la miniature JPEG de `path` dans `out`, avec l'orientation EXIF appliquée.
/// Renvoie les dimensions de l'original quand elles sont connues grâce au décodage.
pub fn make_thumbnail(
    path: &Path,
    kind: Kind,
    orientation: Option<u32>,
    out: &Path,
) -> Result<Option<(u32, u32)>> {
    let (thumb, dims) = if kind.needs_system_decoder() {
        (decode_with_system(path, out)?, None)
    } else {
        let img = ImageReader::open(path)
            .context("lecture impossible")?
            .with_guessed_format()?
            .decode()
            .context("décodage impossible")?;
        let dims = (img.width(), img.height());
        let mut thumb = img.thumbnail(THUMB_SIZE, THUMB_SIZE);
        apply_orientation(&mut thumb, orientation);
        (thumb, Some(dims))
    };
    write_jpeg(&thumb, out)?;
    Ok(dims)
}

fn apply_orientation(img: &mut DynamicImage, orientation: Option<u32>) {
    if let Some(o) = orientation.and_then(|o| u8::try_from(o).ok()).and_then(Orientation::from_exif) {
        img.apply_orientation(o);
    }
}

fn write_jpeg(img: &DynamicImage, out: &Path) -> Result<()> {
    // Écriture atomique : fichier temporaire puis renommage.
    let tmp = out.with_extension("part");
    {
        let file = File::create(&tmp).context("écriture de la miniature impossible")?;
        let mut writer = std::io::BufWriter::new(file);
        JpegEncoder::new_with_quality(&mut writer, THUMB_QUALITY).encode_image(&img.to_rgb8())?;
    }
    std::fs::rename(&tmp, out)?;
    Ok(())
}

/// macOS : `sips` (ImageIO) sait lire le HEIC et la plupart des formats RAW.
#[cfg(target_os = "macos")]
fn decode_with_system(path: &Path, out: &Path) -> Result<DynamicImage> {
    use std::process::{Command, Stdio};

    let tmp = out.with_extension("sips.jpg");
    let output = Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "90", "-Z"])
        .arg(THUMB_SIZE.to_string())
        .arg(path)
        .arg("--out")
        .arg(&tmp)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .context("impossible de lancer sips")?;
    if !output.status.success() || !tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
        bail!("format non lisible par le système");
    }
    let result = (|| {
        let mut img = ImageReader::open(&tmp)?.with_guessed_format()?.decode()?;
        // On relit l'orientation sur la sortie de sips : correct qu'il ait déjà pivoté l'image ou non.
        apply_orientation(&mut img, read_metadata(&tmp).orientation);
        Ok(img)
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

#[cfg(not(target_os = "macos"))]
fn decode_with_system(_path: &Path, _out: &Path) -> Result<DynamicImage> {
    bail!("HEIC et RAW ne sont pas encore pris en charge sur cette plateforme")
}

// --- Aides EXIF -----------------------------------------------------------

fn ascii(f: &exif::Field) -> Option<String> {
    let Value::Ascii(values) = &f.value else {
        return None;
    };
    let s = String::from_utf8_lossy(values.first()?);
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!s.is_empty()).then(|| s.to_string())
}

fn rational(f: &exif::Field) -> Option<f64> {
    match &f.value {
        Value::Rational(v) => v.first().map(|r| r.to_f64()).filter(|x| x.is_finite() && *x > 0.0),
        _ => None,
    }
}

fn format_exposure(seconds: f64) -> Option<String> {
    Some(if seconds < 1.0 {
        format!("1/{} s", (1.0 / seconds).round())
    } else {
        format!("{} s", (seconds * 10.0).round() / 10.0)
    })
}

fn gps_coord(exif: &exif::Exif, tag: Tag, ref_tag: Tag) -> Option<f64> {
    let Value::Rational(v) = &exif.get_field(tag, In::PRIMARY)?.value else {
        return None;
    };
    if v.len() < 3 {
        return None;
    }
    let deg = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
    if !deg.is_finite() {
        return None;
    }
    let reference = exif.get_field(ref_tag, In::PRIMARY).and_then(ascii).unwrap_or_default();
    Some(if reference == "S" || reference == "W" { -deg } else { deg })
}

fn parse_datetime(f: &exif::Field) -> Option<(String, i64)> {
    let Value::Ascii(values) = &f.value else {
        return None;
    };
    let dt = exif::DateTime::from_ascii(values.first()?).ok()?;
    if dt.year == 0 || dt.month == 0 || dt.day == 0 {
        return None;
    }
    let text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    );
    let days = days_from_civil(dt.year.into(), dt.month.into(), dt.day.into());
    let ts = days * 86_400 + i64::from(dt.hour) * 3600 + i64::from(dt.minute) * 60 + i64::from(dt.second);
    Some((text, ts))
}

/// Nombre de jours depuis le 1970-01-01 (algorithme de Howard Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2024, 2, 29), 19_782);
    }

    #[test]
    fn kinds() {
        assert_eq!(Kind::from_path(Path::new("/a/IMG_1.JPG")), Some(Kind::Jpeg));
        assert_eq!(Kind::from_path(Path::new("/a/b.HEIC")), Some(Kind::Heic));
        assert_eq!(Kind::from_path(Path::new("/a/b.nef")), Some(Kind::Raw));
        assert_eq!(Kind::from_path(Path::new("/a/b.mov")), None);
        assert_eq!(Kind::from_path(Path::new("/a/noext")), None);
    }

    #[test]
    fn exposure_format() {
        assert_eq!(format_exposure(0.004).as_deref(), Some("1/250 s"));
        assert_eq!(format_exposure(2.5).as_deref(), Some("2.5 s"));
    }
}
