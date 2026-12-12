//! The optional audio/video pack: a small LGPL build of FFmpeg (see
//! `ffmpeg-pack/` in the repository), downloaded from fileconv's own GitHub
//! release the first time someone wants to convert audio or video.
//!
//! The download is checked against a SHA-256 built into the app, so a
//! damaged or tampered file is never run.

use std::env;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use sha2::{Digest, Sha256};

use super::Error;

/// Bump together with URL, DOWNLOAD_SIZE and SHA256 for every new pack build.
const VERSION: &str = "1";
const URL: &str =
    "https://github.com/Abin-mathew00/fileconv/releases/download/ffmpeg-pack-1/ffmpeg.exe.gz";
/// Size of the download in bytes, shown to the user before they agree to it.
pub const DOWNLOAD_SIZE: u64 = 8_618_340;
/// SHA-256 of the unpacked `ffmpeg.exe`.
const SHA256: &str = "6db28e154a6794dc9f76beee61ec353cbd4749fa699ec43d768c6550b9038f03";

/// The FFmpeg to use, if the pack is installed.
///
/// `FILECONV_FFMPEG` can point at another build; tests and developers use it.
pub fn ffmpeg() -> Option<PathBuf> {
    if let Some(path) = env::var_os("FILECONV_FFMPEG") {
        return Some(PathBuf::from(path)).filter(|p| p.is_file());
    }
    Some(install_dir()?.join("ffmpeg.exe")).filter(|p| p.is_file())
}

/// `%LOCALAPPDATA%\fileconv\ffmpeg-pack-N`: per user, so no admin rights.
fn install_dir() -> Option<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("fileconv")
            .join(format!("ffmpeg-pack-{VERSION}")),
    )
}

/// Download, check and install the pack, returning the path of `ffmpeg.exe`.
///
/// `progress` gets (bytes so far, total bytes). Setting `cancel` stops the
/// download with [`Error::Cancelled`].
pub fn install(progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<PathBuf, Error> {
    let dir = install_dir()
        .ok_or_else(|| Error::Other("can't find your local app data folder".to_string()))?;
    let packed = download::get(URL, DOWNLOAD_SIZE, progress, cancel)?;
    let exe = unpack(&packed)?;
    if hex(&Sha256::digest(&exe)) != SHA256 {
        return Err(Error::Other(
            "the audio/video pack was damaged while downloading; please try again".to_string(),
        ));
    }
    fs::create_dir_all(&dir).map_err(Error::Write)?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(Error::Write)?;
    std::io::Write::write_all(&mut temp, &exe).map_err(Error::Write)?;
    let target = dir.join("ffmpeg.exe");
    temp.persist(&target).map_err(|e| Error::Write(e.error))?;
    Ok(target)
}

fn unpack(packed: &[u8]) -> Result<Vec<u8>, Error> {
    let mut exe = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_end(&mut exe)
        .map_err(|_| {
            Error::Other(
                "the audio/video pack was damaged while downloading; please try again".to_string(),
            )
        })?;
    Ok(exe)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(not(windows))]
mod download {
    use super::*;

    pub fn get(_: &str, _: u64, _: &dyn Fn(u64, u64), _: &AtomicBool) -> Result<Vec<u8>, Error> {
        Err(Error::Other(
            "downloading the audio/video pack is only available on Windows for now".to_string(),
        ))
    }
}

#[cfg(windows)]
mod download {
    //! A plain HTTPS GET through WinHTTP, which ships with Windows and uses
    //! the system's proxy settings and certificate store.

    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    use super::Error;

    struct Handle(*mut c_void);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from WinHTTP and is closed only here.
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    pub fn get(
        url: &str,
        expected: u64,
        progress: &dyn Fn(u64, u64),
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, Error> {
        let rest = url.strip_prefix("https://").expect("pack URL is https");
        let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        // SAFETY: every pointer passed below outlives the call it's passed to,
        // and every handle is closed by `Handle`'s Drop.
        unsafe {
            let session = Handle(WinHttpOpen(
                &HSTRING::from(concat!("fileconv/", env!("CARGO_PKG_VERSION"))),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ));
            check(!session.0.is_null())?;
            // Resolve, connect, send, receive: 30 s each.
            WinHttpSetTimeouts(session.0, 30_000, 30_000, 30_000, 30_000).map_err(failed)?;
            let connection = Handle(WinHttpConnect(
                session.0,
                &HSTRING::from(host),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            ));
            check(!connection.0.is_null())?;
            let request = Handle(WinHttpOpenRequest(
                connection.0,
                &HSTRING::from("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            check(!request.0.is_null())?;
            // GitHub redirects release downloads to its file host; WinHTTP
            // follows that by default, but never from https to http.
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(failed)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(failed)?;

            let mut status = 0u32;
            let mut size = size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut c_void),
                &mut size,
                std::ptr::null_mut(),
            )
            .map_err(failed)?;
            if status != 200 {
                return Err(Error::Other(format!(
                    "couldn't download the audio/video pack (the server answered {status})"
                )));
            }

            let mut body = Vec::with_capacity(expected as usize);
            let mut chunk = vec![0u8; 256 * 1024];
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let mut read = 0u32;
                WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr() as *mut c_void,
                    chunk.len() as u32,
                    &mut read,
                )
                .map_err(failed)?;
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                // Never accept far more than expected: the checksum would
                // reject it anyway, so don't fill the memory first.
                if body.len() as u64 > expected + expected / 10 + 1024 * 1024 {
                    return Err(Error::Other(
                        "the audio/video pack download was larger than expected".to_string(),
                    ));
                }
                progress(body.len() as u64, expected);
            }
            Ok(body)
        }
    }

    fn check(ok: bool) -> Result<(), Error> {
        if ok {
            Ok(())
        } else {
            Err(failed(windows::core::Error::from_thread()))
        }
    }

    fn failed(error: windows::core::Error) -> Error {
        // WinHTTP error codes come back as HRESULT_FROM_WIN32.
        let code = (error.code().0 as u32) & 0xFFFF;
        let reason = match code {
            12007 | 12029 | 12005 => "no internet connection".to_string(),
            12002 => "the connection timed out".to_string(),
            12175 | 12037 | 12038 | 12044 | 12045 | 12057 => {
                "the secure connection couldn't be checked".to_string()
            }
            _ => error.message().trim().to_string(),
        };
        Error::Other(format!("couldn't download the audio/video pack: {reason}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_gzip_and_rejects_garbage() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(b"MZ pretend exe").unwrap();
        let packed = gz.finish().unwrap();
        assert_eq!(unpack(&packed).unwrap(), b"MZ pretend exe");
        assert!(unpack(b"not gzip at all").is_err());
    }

    #[test]
    fn pack_details_are_filled_in() {
        assert_eq!(SHA256.len(), 64);
        assert!(SHA256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert!(URL.contains(&format!("ffmpeg-pack-{VERSION}/")));
        const { assert!(DOWNLOAD_SIZE > 1_000_000) };
    }

    #[test]
    fn hashes_as_lowercase_hex() {
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
