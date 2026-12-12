use std::fs::File;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::{
    DynamicImage, GrayImage, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageReader,
    Luma, Rgb, RgbImage,
};

use super::{Converter, Error, Options};

pub struct ImageConverter;

impl Converter for ImageConverter {
    fn detect(&self, header: &[u8]) -> Option<&'static str> {
        match image::guess_format(header).ok()? {
            ImageFormat::Png => Some("png"),
            ImageFormat::Jpeg => Some("jpg"),
            _ => None,
        }
    }

    fn can_convert(&self, input: &str) -> &'static [&'static str] {
        match input {
            "png" => &["jpg"],
            _ => &[],
        }
    }

    fn convert(&self, input: &Path, output: &Path, options: &Options) -> Result<(), Error> {
        let mut decoder = ImageReader::open(input)
            .and_then(|reader| reader.with_guessed_format())
            .map_err(Error::Read)?
            .into_decoder()
            .map_err(decode_error)?;
        let colour_profile = decoder.icc_profile().map_err(decode_error)?;
        let orientation = decoder.orientation().map_err(decode_error)?;
        let mut picture = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
        picture.apply_orientation(orientation);

        let mut file = BufWriter::new(File::create(output).map_err(Error::Write)?);
        let mut encoder = JpegEncoder::new_with_quality(&mut file, options.jpg_quality);
        if let Some(profile) = colour_profile {
            // Only fails for formats that can't store a profile; JPG can.
            let _ = encoder.set_icc_profile(profile);
        }
        without_transparency(picture)
            .write_with_encoder(encoder)
            .map_err(encode_error)?;
        file.flush().map_err(Error::Write)
    }
}

/// JPG has no transparency, so put the picture on a white background.
/// Greyscale stays greyscale so that its colour profile still applies.
fn without_transparency(picture: DynamicImage) -> DynamicImage {
    let on_white = |value: u8, alpha: u8| {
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
                Rgb([on_white(r, a), on_white(g, a), on_white(b, a)])
            })
            .into()
        }
        (false, true) => {
            let source = picture.into_luma_alpha8();
            GrayImage::from_fn(source.width(), source.height(), |x, y| {
                let [l, a] = source.get_pixel(x, y).0;
                Luma([on_white(l, a)])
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
