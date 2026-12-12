//! Pictures: PNG, JPG, WEBP, BMP, GIF, TIFF and ICO.

use std::fs::File;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;

use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{
    DynamicImage, ExtendedColorType, Frame, GrayImage, ImageDecoder, ImageEncoder, ImageError,
    ImageFormat, ImageReader, Luma, Rgb, RgbImage, RgbaImage,
};

use super::{Converter, Error, Options};

const FORMATS: [&str; 7] = ["png", "jpg", "webp", "bmp", "gif", "tiff", "ico"];

/// Sizes stored in a new icon, up to the first one the picture fits in.
const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

pub struct ImageConverter;

impl Converter for ImageConverter {
    fn detect(&self, header: &[u8]) -> Option<&'static str> {
        Some(match image::guess_format(header).ok()? {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::WebP => "webp",
            ImageFormat::Bmp => "bmp",
            ImageFormat::Gif => "gif",
            ImageFormat::Tiff => "tiff",
            ImageFormat::Ico => "ico",
            _ => return None,
        })
    }

    fn can_convert(&self, input: &str) -> Vec<&'static str> {
        if !FORMATS.contains(&input) {
            return Vec::new();
        }
        FORMATS.into_iter().filter(|&f| f != input).collect()
    }

    fn convert(&self, input: &Path, output: &Path, options: &Options) -> Result<(), Error> {
        let reader = ImageReader::open(input)
            .and_then(|reader| reader.with_guessed_format())
            .map_err(Error::Read)?;
        let source = reader.format();
        let mut decoder = reader.into_decoder().map_err(decode_error)?;
        let profile = decoder.icc_profile().map_err(decode_error)?;
        let orientation = decoder.orientation().map_err(decode_error)?;
        // Animated GIFs and WebPs give their first frame.
        let mut picture = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
        picture.apply_orientation(orientation);

        let target = output.extension().and_then(|e| e.to_str()).unwrap_or("");
        let mut file = BufWriter::new(File::create(output).map_err(Error::Write)?);
        match target {
            "png" => {
                let mut encoder = PngEncoder::new(&mut file);
                with_profile(&mut encoder, profile);
                without_floats(picture)
                    .write_with_encoder(encoder)
                    .map_err(encode_error)?;
            }
            "jpg" => {
                check_size(&picture, 65_535, "JPG")?;
                let mut encoder = JpegEncoder::new_with_quality(&mut file, options.jpg_quality);
                with_profile(&mut encoder, profile);
                on_white(picture)
                    .write_with_encoder(encoder)
                    .map_err(encode_error)?;
            }
            "webp" => {
                check_size(&picture, 16_383, "WEBP")?;
                let lossless = matches!(
                    source,
                    Some(ImageFormat::Png | ImageFormat::Bmp | ImageFormat::Gif)
                        | Some(ImageFormat::Tiff | ImageFormat::Ico)
                );
                if lossless {
                    let mut encoder = WebPEncoder::new_lossless(&mut file);
                    with_profile(&mut encoder, profile);
                    eight_bit(picture)
                        .write_with_encoder(encoder)
                        .map_err(encode_error)?;
                } else {
                    write_lossy_webp(picture, options.webp_quality, &mut file)?;
                }
            }
            "bmp" => {
                // Most programs ignore transparency in BMP files.
                on_white(picture)
                    .write_with_encoder(BmpEncoder::new(&mut file))
                    .map_err(encode_error)?;
            }
            "gif" => {
                check_size(&picture, 65_535, "GIF")?;
                // Speed 10 of 30: good colours without taking ages on photos.
                let mut encoder = GifEncoder::new_with_speed(&mut file, 10);
                encoder
                    .encode_frame(Frame::new(picture.into_rgba8()))
                    .map_err(encode_error)?;
            }
            "tiff" => write_tiff(picture, &mut file)?,
            "ico" => write_icon(&picture, &mut file)?,
            _ => return Err(Error::Other(format!("can't write {target} files"))),
        }
        file.flush().map_err(Error::Write)
    }
}

fn write_lossy_webp(
    picture: DynamicImage,
    quality: f32,
    file: &mut impl Write,
) -> Result<(), Error> {
    let (width, height) = (picture.width(), picture.height());
    let mut config =
        webp::WebPConfig::new().map_err(|()| Error::Other("WEBP encoder failed".to_string()))?;
    config.quality = quality;
    config.method = 4;
    let encoded = if picture.color().has_alpha() {
        let pixels = picture.into_rgba8();
        webp::Encoder::from_rgba(&pixels, width, height).encode_advanced(&config)
    } else {
        let pixels = picture.into_rgb8();
        webp::Encoder::from_rgb(&pixels, width, height).encode_advanced(&config)
    }
    .map_err(|e| Error::Other(format!("WEBP encoder failed: {e:?}")))?;
    file.write_all(&encoded).map_err(Error::Write)
}

/// LZW-compressed, which every TIFF reader understands. 16-bit pictures stay 16-bit.
fn write_tiff(picture: DynamicImage, file: &mut BufWriter<File>) -> Result<(), Error> {
    use tiff::encoder::{colortype, Compression, Predictor, TiffEncoder};

    let failed = |e: tiff::TiffError| match e {
        tiff::TiffError::IoError(e) => Error::Write(e),
        e => Error::Other(format!("TIFF encoder failed: {e}")),
    };
    let mut encoder = TiffEncoder::new(file)
        .map_err(failed)?
        .with_compression(Compression::Lzw)
        .with_predictor(Predictor::Horizontal);
    let (width, height) = (picture.width(), picture.height());
    match picture {
        DynamicImage::ImageLuma16(p) => encoder.write_image::<colortype::Gray16>(width, height, &p),
        DynamicImage::ImageRgb16(p) => encoder.write_image::<colortype::RGB16>(width, height, &p),
        DynamicImage::ImageLumaA16(_) | DynamicImage::ImageRgba16(_) => {
            let p = picture.into_rgba16();
            encoder.write_image::<colortype::RGBA16>(width, height, &p)
        }
        picture => match eight_bit(picture) {
            DynamicImage::ImageLuma8(p) => {
                encoder.write_image::<colortype::Gray8>(width, height, &p)
            }
            DynamicImage::ImageRgb8(p) => encoder.write_image::<colortype::RGB8>(width, height, &p),
            picture => {
                let p = picture.into_rgba8();
                encoder.write_image::<colortype::RGBA8>(width, height, &p)
            }
        },
    }
    .map_err(failed)
}

/// Several sizes, each a square with the picture centred on a transparent background.
fn write_icon(picture: &DynamicImage, file: &mut impl Write) -> Result<(), Error> {
    let longest = picture.width().max(picture.height());
    let largest = ICON_SIZES
        .into_iter()
        .find(|&s| s >= longest)
        .unwrap_or(256);
    // Shrink once first, so big photos aren't resampled at every size.
    let base = picture.resize(largest, largest, FilterType::Lanczos3);
    let frames = ICON_SIZES
        .into_iter()
        .filter(|&size| size <= largest)
        .map(|size| {
            let scaled = base.resize(size, size, FilterType::Lanczos3).into_rgba8();
            let mut square = RgbaImage::new(size, size);
            let x = (size - scaled.width()) / 2;
            let y = (size - scaled.height()) / 2;
            imageops::overlay(&mut square, &scaled, x.into(), y.into());
            IcoFrame::as_png(square.as_raw(), size, size, ExtendedColorType::Rgba8)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(encode_error)?;
    IcoEncoder::new(file)
        .encode_images(&frames)
        .map_err(encode_error)
}

fn with_profile(encoder: &mut impl ImageEncoder, profile: Option<Vec<u8>>) {
    if let Some(profile) = profile {
        // Formats that can't store a colour profile just go without.
        let _ = encoder.set_icc_profile(profile);
    }
}

fn check_size(picture: &DynamicImage, max: u32, format: &str) -> Result<(), Error> {
    if picture.width() > max || picture.height() > max {
        return Err(Error::Other(format!(
            "too large for {format}, which allows at most {max} × {max} pixels"
        )));
    }
    Ok(())
}

/// Keep the channels but use 8 bits each.
fn eight_bit(picture: DynamicImage) -> DynamicImage {
    let colour = picture.color();
    match (colour.has_color(), colour.has_alpha()) {
        (true, true) => picture.into_rgba8().into(),
        (true, false) => picture.into_rgb8().into(),
        (false, true) => picture.into_luma_alpha8().into(),
        (false, false) => picture.into_luma8().into(),
    }
}

/// PNG can't store floating-point pixels (from some TIFFs), so use 16 bits.
fn without_floats(picture: DynamicImage) -> DynamicImage {
    match picture {
        DynamicImage::ImageRgb32F(_) => picture.into_rgb16().into(),
        DynamicImage::ImageRgba32F(_) => picture.into_rgba16().into(),
        other => other,
    }
}

/// For formats without transparency: put the picture on a white background.
/// Greyscale stays greyscale so that its colour profile still applies.
fn on_white(picture: DynamicImage) -> DynamicImage {
    let blend = |value: u8, alpha: u8| {
        let (value, alpha) = (u32::from(value), u32::from(alpha));
        ((value * alpha + 255 * (255 - alpha) + 127) / 255) as u8
    };
    let colour = picture.color();
    match (colour.has_color(), colour.has_alpha()) {
        (true, false) => picture.into_rgb8().into(),
        (false, false) => picture.into_luma8().into(),
        (true, true) => {
            let source = picture.into_rgba8();
            RgbImage::from_fn(source.width(), source.height(), |x, y| {
                let [r, g, b, a] = source.get_pixel(x, y).0;
                Rgb([blend(r, a), blend(g, a), blend(b, a)])
            })
            .into()
        }
        (false, true) => {
            let source = picture.into_luma_alpha8();
            GrayImage::from_fn(source.width(), source.height(), |x, y| {
                let [l, a] = source.get_pixel(x, y).0;
                Luma([blend(l, a)])
            })
            .into()
        }
    }
}

fn decode_error(error: ImageError) -> Error {
    match error {
        ImageError::IoError(e) if e.kind() != ErrorKind::UnexpectedEof => Error::Read(e),
        ImageError::Limits(_) => Error::Other("the image is too large".to_string()),
        ImageError::Unsupported(e) => Error::Other(e.to_string()),
        _ => Error::Damaged,
    }
}

fn encode_error(error: ImageError) -> Error {
    match error {
        ImageError::IoError(e) => Error::Write(e),
        e => Error::Other(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, Rgba};

    fn samples() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/samples")
    }

    /// Every sample is 32 × 16: red on the left, white or transparent on the right.
    fn assert_red_and_white(picture: &DynamicImage, what: &str) {
        let flat = |Rgba([r, g, b, a]): Rgba<u8>| {
            let blend =
                |v: u8| ((u32::from(v) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
            [blend(r), blend(g), blend(b)]
        };
        // Icons are square, with the picture centred vertically.
        let y = picture.height() / 2;
        let [r, g, b] = flat(picture.get_pixel(4, y));
        assert!(r > 230 && g < 30 && b < 30, "{what}: left was {r},{g},{b}");
        let [r, g, b] = flat(picture.get_pixel(28, y));
        assert!(
            r > 230 && g > 230 && b > 230,
            "{what}: right was {r},{g},{b}"
        );
    }

    #[test]
    fn samples_cover_every_format() {
        for format in FORMATS {
            let path = samples().join(format!("sample.{format}"));
            let header = std::fs::read(&path).unwrap();
            assert_eq!(ImageConverter.detect(&header), Some(format), "{format}");
        }
    }

    #[test]
    fn converts_every_format_to_every_other() {
        let dir = tempfile::tempdir().unwrap();
        for from in FORMATS {
            let input = samples().join(format!("sample.{from}"));
            for to in ImageConverter.can_convert(from) {
                let what = format!("{from} -> {to}");
                let output = dir.path().join(format!("{from}-to.{to}"));
                ImageConverter
                    .convert(&input, &output, &Options::default())
                    .unwrap_or_else(|e| panic!("{what}: {e}"));

                let data = std::fs::read(&output).unwrap();
                assert_eq!(ImageConverter.detect(&data), Some(to), "{what}");
                let picture = image::load_from_memory(&data).unwrap();
                let size = if to == "ico" { (32, 32) } else { (32, 16) };
                assert_eq!(picture.dimensions(), size, "{what}");
                assert_red_and_white(&picture, &what);
            }
        }
    }

    #[test]
    fn transparency_survives_where_the_format_allows_it() {
        let dir = tempfile::tempdir().unwrap();
        let input = samples().join("sample.png");
        for to in ["png", "webp", "gif", "tiff", "ico"] {
            let output = dir.path().join(format!("out.{to}"));
            let input = if to == "png" {
                samples().join("sample.ico")
            } else {
                input.clone()
            };
            ImageConverter
                .convert(&input, &output, &Options::default())
                .unwrap();
            let picture = image::open(&output).unwrap();
            let y = picture.height() / 2;
            assert_eq!(picture.get_pixel(28, y).0[3], 0, "{to} lost transparency");
        }
    }

    #[test]
    fn photos_become_lossy_webp_and_graphics_lossless() {
        let dir = tempfile::tempdir().unwrap();
        let chunk = |format: &str| {
            let output = dir.path().join(format!("{format}.webp"));
            let input = samples().join(format!("sample.{format}"));
            ImageConverter
                .convert(&input, &output, &Options::default())
                .unwrap();
            std::fs::read(&output).unwrap()[12..16].to_vec()
        };
        assert_eq!(chunk("jpg"), b"VP8 ");
        assert_eq!(chunk("png"), b"VP8L");
    }

    #[test]
    fn icons_hold_several_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out.ico");
        ImageConverter
            .convert(&samples().join("sample.png"), &output, &Options::default())
            .unwrap();
        let data = std::fs::read(&output).unwrap();
        // ICO header: reserved, type 1, then the number of images.
        assert_eq!(u16::from_le_bytes([data[4], data[5]]), 3, "16, 24 and 32");
    }
}
