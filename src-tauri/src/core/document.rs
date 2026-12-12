//! Documents: TXT, MD and HTML to PDF, and MD to HTML.

use std::fs;
use std::io::Write;
use std::path::Path;

use pulldown_cmark::{html, Options as Markdown, Parser};
use url::Url;

use super::{detect_format, pdf, Converter, Error, Options};

pub struct DocumentConverter;

impl Converter for DocumentConverter {
    fn detect(&self, header: &[u8]) -> Option<&'static str> {
        if header.starts_with(b"%PDF-") {
            return Some("pdf");
        }
        let header = header.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(header);
        let start = String::from_utf8_lossy(header)
            .trim_start()
            .to_ascii_lowercase();
        (start.starts_with("<!doctype html") || start.starts_with("<html")).then_some("html")
    }

    fn can_convert(&self, input: &str) -> Vec<&'static str> {
        match input {
            "txt" => vec!["pdf"],
            "md" => vec!["html", "pdf"],
            "html" => vec!["pdf"],
            _ => Vec::new(),
        }
    }

    fn convert(&self, input: &Path, output: &Path, _options: &Options) -> Result<(), Error> {
        let to = output.extension().and_then(|e| e.to_str()).unwrap_or("");
        let title = input.file_stem().unwrap_or_default().to_string_lossy();
        match (detect_format(input)?.as_str(), to) {
            ("md", "html") => {
                let page = markdown_page(&read_text(input)?, &title, None);
                fs::write(output, page).map_err(Error::Write)
            }
            ("md", "pdf") => {
                // Relative links, such as pictures, are relative to the original.
                let folder = std::path::absolute(input).ok().and_then(|p| {
                    p.parent()
                        .and_then(|dir| Url::from_directory_path(dir).ok())
                });
                let page = markdown_page(&read_text(input)?, &title, folder.as_ref());
                print_page(&page, output)
            }
            ("txt", "pdf") => print_page(&text_page(&read_text(input)?, &title), output),
            ("html", "pdf") => pdf::print(&file_url(input)?, output),
            (from, to) => Err(Error::Unsupported {
                from: from.to_string(),
                to: to.to_string(),
            }),
        }
    }
}

/// Write a page to a temporary file and print that, which (unlike passing the
/// page as a string) has no size limit.
fn print_page(page: &str, output: &Path) -> Result<(), Error> {
    let mut file = tempfile::Builder::new()
        .prefix("fileconv-")
        .suffix(".html")
        .tempfile()
        .map_err(Error::Write)?;
    file.write_all(page.as_bytes()).map_err(Error::Write)?;
    let file = file.into_temp_path();
    pdf::print(&file_url(&file)?, output)
}

fn file_url(path: &Path) -> Result<Url, Error> {
    std::path::absolute(path)
        .ok()
        .and_then(|path| Url::from_file_path(path).ok())
        .ok_or_else(|| Error::Other("can't open this location".to_string()))
}

const STYLE: &str = r#"
body { font: 11pt/1.5 "Segoe UI", system-ui, sans-serif; color: #1f2328;
       max-width: 48em; margin: 2em auto; padding: 0 1em; }
@media print { body { max-width: none; margin: 0; padding: 0; } }
pre, code { font-family: Consolas, "Cascadia Mono", monospace; font-size: 0.92em; }
pre { background: #f6f8fa; padding: 0.75em 1em; border-radius: 4px;
      white-space: pre-wrap; overflow-wrap: anywhere; }
code { background: #f6f8fa; padding: 0.1em 0.3em; border-radius: 3px; }
pre code { background: none; padding: 0; }
h1, h2 { border-bottom: 1px solid #d8dee4; padding-bottom: 0.2em; }
table { border-collapse: collapse; }
th, td { border: 1px solid #d0d7de; padding: 0.3em 0.6em; }
blockquote { margin-left: 0; padding-left: 1em; border-left: 0.25em solid #d0d7de; color: #59636e; }
img { max-width: 100%; }
pre.text { background: none; padding: 0; border-radius: 0; font-size: 10pt; }
"#;

fn page(title: &str, base: Option<&Url>, body: &str) -> String {
    let base = base
        .map(|url| format!("<base href=\"{}\">", escape(url.as_str())))
        .unwrap_or_default();
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n{base}<title>{}</title>\n\
         <style>{STYLE}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        escape(title)
    )
}

/// A complete HTML page from Markdown, with tables, footnotes, strikethrough
/// and task lists. `base` sets where relative links point.
fn markdown_page(markdown: &str, title: &str, base: Option<&Url>) -> String {
    let options = Markdown::ENABLE_TABLES
        | Markdown::ENABLE_FOOTNOTES
        | Markdown::ENABLE_STRIKETHROUGH
        | Markdown::ENABLE_TASKLISTS;
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(markdown, options));
    page(title, base, &body)
}

/// Plain text keeps its line breaks and spacing, and long lines wrap.
fn text_page(text: &str, title: &str) -> String {
    page(
        title,
        None,
        &format!("<pre class=\"text\">{}</pre>\n", escape(text)),
    )
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            c => escaped.push(c),
        }
    }
    escaped
}

/// Read a text file in whatever encoding it uses: UTF-8, UTF-16 (with a byte
/// order mark) or, failing those, the computer's legacy code page.
fn read_text(path: &Path) -> Result<String, Error> {
    Ok(decode(&fs::read(path).map_err(Error::Read)?))
}

fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return utf16(rest, u16::from_be_bytes);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => legacy(bytes),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| unit(pair))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(windows)]
fn legacy(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{
        MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS,
    };
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: both calls only read `bytes` and write within `wide`.
    unsafe {
        let length = MultiByteToWideChar(CP_ACP, flags, bytes, None);
        let mut wide = vec![0; usize::try_from(length).unwrap_or(0)];
        let written = MultiByteToWideChar(CP_ACP, flags, bytes, Some(&mut wide));
        wide.truncate(usize::try_from(written).unwrap_or(0));
        String::from_utf16_lossy(&wide)
    }
}

#[cfg(not(windows))]
fn legacy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/samples")
    }

    #[test]
    fn markdown_becomes_a_full_page() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out.html");
        DocumentConverter
            .convert(&samples().join("sample.md"), &output, &Options::default())
            .unwrap();
        let page = fs::read_to_string(output).unwrap();
        for expected in [
            "<meta charset=\"utf-8\">",
            "<title>sample</title>",
            "<h1>Sample document</h1>",
            "<table>",
            "<del>struck</del>",
            "<input disabled=\"\" type=\"checkbox\" checked=\"\"/>",
            "<img src=\"sample.png\"",
            "Größe, 大小 &amp; <angle>",
        ] {
            assert!(page.contains(expected), "missing {expected}:\n{page}");
        }
    }

    #[test]
    fn text_is_escaped_and_titles_too() {
        let page = text_page("a < b & \"c\"", "x<y");
        assert!(page.contains("<pre class=\"text\">a &lt; b &amp; &quot;c&quot;</pre>"));
        assert!(page.contains("<title>x&lt;y</title>"));
    }

    #[test]
    fn reads_common_text_encodings() {
        let text = "Größe 大小";
        let utf16le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let utf16be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(decode(&utf16le), text);
        assert_eq!(decode(&utf16be), text);
        assert_eq!(decode(format!("\u{FEFF}{text}").as_bytes()), text);
        assert_eq!(decode(text.as_bytes()), text);
        // Not UTF-8: decoded with the legacy code page rather than rejected.
        assert!(!decode(b"caf\xE9").is_empty());
    }

    #[test]
    fn detects_html_and_pdf_from_content() {
        assert_eq!(
            DocumentConverter.detect(b"\xEF\xBB\xBF  <!DOCTYPE html>"),
            Some("html")
        );
        assert_eq!(DocumentConverter.detect(b"<html lang=en>"), Some("html"));
        assert_eq!(DocumentConverter.detect(b"%PDF-1.7"), Some("pdf"));
        assert_eq!(DocumentConverter.detect(b"# Heading"), None);
    }

    fn assert_is_pdf(path: &Path) {
        let data = fs::read(path).unwrap();
        assert!(data.starts_with(b"%PDF-"), "{} isn't a PDF", path.display());
        let end = String::from_utf8_lossy(&data[data.len().saturating_sub(64)..]).into_owned();
        assert!(end.contains("%%EOF"), "{} is incomplete", path.display());
    }

    #[cfg(windows)]
    #[test]
    fn every_document_prints_to_pdf() {
        let dir = tempfile::tempdir().unwrap();
        for from in ["txt", "md", "html"] {
            let output = dir.path().join(format!("{from}.pdf"));
            DocumentConverter
                .convert(
                    &samples().join(format!("sample.{from}")),
                    &output,
                    &Options::default(),
                )
                .unwrap_or_else(|e| panic!("{from}: {e}"));
            assert_is_pdf(&output);
        }
    }

    #[cfg(windows)]
    #[test]
    fn printing_never_goes_online() {
        use std::net::TcpListener;

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let address = server.local_addr().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("tracker.html");
        fs::write(
            &input,
            format!(
                "<!doctype html><img src=\"http://{address}/pixel.png\">\
                 <link rel=\"stylesheet\" href=\"http://{address}/style.css\">\
                 <script>document.write('<img src=\"http://{address}/script.png\">')</script>"
            ),
        )
        .unwrap();
        let output = dir.path().join("tracker.pdf");
        DocumentConverter
            .convert(&input, &output, &Options::default())
            .unwrap();
        assert_is_pdf(&output);
        assert!(
            server.accept().is_err(),
            "the printer connected to a web server"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_page_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let missing = Url::from_file_path(dir.path().join("gone.html")).unwrap();
        assert!(pdf::print(&missing, &dir.path().join("out.pdf")).is_err());
        // The printer still works afterwards.
        let output = dir.path().join("after.pdf");
        DocumentConverter
            .convert(&samples().join("sample.txt"), &output, &Options::default())
            .unwrap();
        assert_is_pdf(&output);
    }
}
