use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageFormat, ImageReader, Limits, imageops::FilterType};

use super::{missing_config, path};

const MAX_SOURCE: u64 = 32 * 1024 * 1024;
const ID_LEN: usize = 16;
const PREFIX: &str = "wallpaper-";
const SUFFIX: &str = ".png";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AssetId([u8; ID_LEN]);

impl AssetId {
    pub(super) fn parse(id: &str) -> Option<Self> {
        let bytes = id.as_bytes().try_into().ok()?;
        id.bytes()
            .all(|byte| byte.is_ascii_alphanumeric())
            .then_some(Self(bytes))
    }

    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.0).expect("wallpaper ID is ASCII")
    }

    fn path(self) -> io::Result<PathBuf> {
        Ok(path("wallpapers")
            .ok_or_else(missing_config)?
            .join(format!("{PREFIX}{}{SUFFIX}", self.as_str())))
    }

    pub fn bytes(self) -> io::Result<Vec<u8>> {
        read_image_file(&self.path()?)
    }
}

pub fn read_image_file(file: &Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(file)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a regular image file.",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(MAX_SOURCE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SOURCE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The image exceeds 32 MiB.",
        ));
    }
    Ok(bytes)
}

pub fn decode_png(bytes: &[u8]) -> io::Result<DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn frame(source: &DynamicImage, ratio: f64, horizontal: f64, vertical: f64) -> DynamicImage {
    let (width, height) = (source.width(), source.height());
    let crop_w = width.min((f64::from(height) * ratio).round().max(1.0) as u32);
    let crop_h = height.min((f64::from(width) / ratio).round().max(1.0) as u32);
    let x = (horizontal.clamp(0.0, 1.0) * f64::from(width - crop_w)).round() as u32;
    let y = (vertical.clamp(0.0, 1.0) * f64::from(height - crop_h)).round() as u32;
    source.crop_imm(x, y, crop_w, crop_h)
}

pub fn save(image: &DynamicImage) -> io::Result<AssetId> {
    let dir = path("wallpapers").ok_or_else(missing_config)?;
    fs::create_dir_all(&dir)?;
    let mut file = tempfile::Builder::new()
        .prefix(PREFIX)
        .suffix(".tmp")
        .rand_bytes(ID_LEN)
        .tempfile_in(dir)?;
    let id = file
        .path()
        .file_stem()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(PREFIX))
        .and_then(AssetId::parse)
        .ok_or_else(|| io::Error::other("Could not allocate a wallpaper ID."))?;
    let image = if image.width().max(image.height()) > 2560 {
        image.resize(2560, 2560, FilterType::Lanczos3)
    } else {
        image.clone()
    };
    DynamicImage::ImageRgb8(image.into_rgb8())
        .write_to(file.as_file_mut(), ImageFormat::Png)
        .map_err(io::Error::other)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(id.path()?)?;
    Ok(id)
}
