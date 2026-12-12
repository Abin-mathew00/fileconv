//! Print web pages to PDF with the WebView2 runtime that comes with Windows.
//!
//! One background thread owns a hidden WebView2 and prints pages one at a
//! time, however many conversions ask at once. Scripts are off and nothing
//! is fetched from the internet, so a page can't run code or phone home.

use std::path::Path;

use url::Url;

use super::Error;

/// Print `page` to the PDF file `output`. Blocks until it is done.
pub fn print(page: &Url, output: &Path) -> Result<(), Error> {
    imp::print(page, output)
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn print(_page: &Url, _output: &Path) -> Result<(), Error> {
        Err(Error::Other(
            "PDF output is only available on Windows for now".to_string(),
        ))
    }
}

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::OnceLock;
    use std::thread;
    use std::time::{Duration, Instant};

    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler,
        PrintToPdfCompletedHandler, WebResourceRequestedEventHandler,
    };
    use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IMEASURE};
    use windows::Win32::System::Com::{CoInitializeEx, IStream, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, MsgWaitForMultipleObjectsEx,
        PeekMessageW, TranslateMessage, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
        WINDOW_EX_STYLE, WS_POPUP,
    };

    use super::*;

    /// How long one page may take to load and print.
    const TIMEOUT: Duration = Duration::from_secs(60);
    /// Page margins, in inches.
    const MARGIN: f64 = 0.6;

    struct Job {
        page: Url,
        output: PathBuf,
        reply: Sender<Result<(), Error>>,
    }

    static QUEUE: OnceLock<Sender<Job>> = OnceLock::new();

    pub fn print(page: &Url, output: &Path) -> Result<(), Error> {
        let queue = QUEUE.get_or_init(|| {
            let (queue, jobs) = mpsc::channel();
            thread::Builder::new()
                .name("pdf printer".to_string())
                .spawn(move || run(jobs))
                .expect("can't start a thread");
            queue
        });
        let stopped = || Error::Other("the PDF printer stopped".to_string());
        let output = std::path::absolute(output).map_err(Error::Write)?;
        let (reply, answer) = mpsc::channel();
        queue
            .send(Job {
                page: page.clone(),
                output,
                reply,
            })
            .map_err(|_| stopped())?;
        answer.recv().map_err(|_| stopped())?
    }

    fn run(jobs: Receiver<Job>) {
        // SAFETY: called once, at the start of this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut browser: Option<Browser> = None;
        for job in jobs {
            if browser.is_none() {
                match Browser::start() {
                    Ok(started) => browser = Some(started),
                    Err(e) => {
                        let _ = job.reply.send(Err(Error::Other(format!(
                            "can't start the PDF printer (Microsoft Edge WebView2): {}",
                            e.message()
                        ))));
                        continue;
                    }
                }
            }
            let result = browser
                .as_ref()
                .map_or(Ok(()), |b| b.print(&job.page, &job.output));
            // Start afresh after any failure, in case the browser is stuck.
            if result.is_err() {
                if let Some(b) = browser.take() {
                    b.close();
                }
            }
            let _ = job.reply.send(result);
        }
    }

    /// A hidden window holding a WebView2.
    struct Browser {
        window: HWND,
        environment: ICoreWebView2Environment,
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
        navigated: Receiver<bool>,
    }

    impl Browser {
        fn start() -> windows::core::Result<Self> {
            let deadline = Instant::now() + TIMEOUT;
            // SAFETY: plain Win32 and COM calls on this thread, which has a
            // message loop (see `pump`). Pointers passed are valid for the call.
            unsafe {
                let window = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("fileconv PDF printer"),
                    WS_POPUP,
                    0,
                    0,
                    800,
                    600,
                    None,
                    None,
                    None,
                    None,
                )?;

                let (tx, rx) = mpsc::channel();
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    &HSTRING::from(data_folder().as_os_str()),
                    &ICoreWebView2EnvironmentOptions::from(
                        CoreWebView2EnvironmentOptions::default(),
                    ),
                    &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                        move |result, environment| {
                            let _ =
                                tx.send(result.and_then(|()| environment.ok_or(E_POINTER.into())));
                            Ok(())
                        },
                    )),
                )?;
                let environment = pump(&rx, deadline).ok_or_else(timed_out)??;

                let (tx, rx) = mpsc::channel();
                environment.CreateCoreWebView2Controller(
                    window,
                    &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                        move |result, controller| {
                            let _ =
                                tx.send(result.and_then(|()| controller.ok_or(E_POINTER.into())));
                            Ok(())
                        },
                    )),
                )?;
                let controller = pump(&rx, deadline).ok_or_else(timed_out)??;
                controller.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: 800,
                    bottom: 600,
                })?;
                let webview = controller.CoreWebView2()?;
                let settings = webview.Settings()?;
                settings.SetIsScriptEnabled(false)?;
                settings.SetAreDefaultContextMenusEnabled(false)?;

                // Answer every web request with "403 Forbidden" instead of fetching it.
                for filter in [w!("http://*"), w!("https://*")] {
                    webview.AddWebResourceRequestedFilter(
                        filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    )?;
                }
                let blocker = environment.clone();
                let mut token = 0;
                webview.add_WebResourceRequested(
                    &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            let response = blocker.CreateWebResourceResponse(
                                None::<&IStream>,
                                403,
                                w!("Blocked"),
                                w!(""),
                            )?;
                            args.SetResponse(&response)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;

                let (tx, navigated) = mpsc::channel();
                webview.add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                        let mut success = BOOL::default();
                        if let Some(args) = args {
                            args.IsSuccess(&mut success)?;
                        }
                        let _ = tx.send(success.as_bool());
                        Ok(())
                    })),
                    &mut token,
                )?;

                Ok(Self {
                    window,
                    environment,
                    controller,
                    webview,
                    navigated,
                })
            }
        }

        fn print(&self, page: &Url, output: &Path) -> Result<(), Error> {
            let failed = |e: windows::core::Error| {
                Error::Other(format!("PDF printer failed: {}", e.message()))
            };
            let deadline = Instant::now() + TIMEOUT;
            while self.navigated.try_recv().is_ok() {}

            // SAFETY: COM calls on the thread that created these objects.
            unsafe {
                self.webview
                    .Navigate(&HSTRING::from(page.as_str()))
                    .map_err(failed)?;
                match pump(&self.navigated, deadline) {
                    None => return Err(Error::Other("the page took too long to load".to_string())),
                    Some(false) => {
                        return Err(Error::Other("the page couldn't be opened".to_string()))
                    }
                    Some(true) => {}
                }

                let settings = self
                    .environment
                    .cast::<ICoreWebView2Environment6>()
                    .and_then(|e| e.CreatePrintSettings())
                    .map_err(failed)?;
                let (width, height) = paper_size();
                settings.SetPageWidth(width).map_err(failed)?;
                settings.SetPageHeight(height).map_err(failed)?;
                settings.SetMarginTop(MARGIN).map_err(failed)?;
                settings.SetMarginBottom(MARGIN).map_err(failed)?;
                settings.SetMarginLeft(MARGIN).map_err(failed)?;
                settings.SetMarginRight(MARGIN).map_err(failed)?;
                settings.SetShouldPrintBackgrounds(true).map_err(failed)?;
                settings
                    .SetShouldPrintHeaderAndFooter(false)
                    .map_err(failed)?;

                let (tx, rx) = mpsc::channel();
                self.webview
                    .cast::<ICoreWebView2_7>()
                    .and_then(|webview| {
                        webview.PrintToPdf(
                            &HSTRING::from(output.as_os_str()),
                            &settings,
                            &PrintToPdfCompletedHandler::create(Box::new(move |result, saved| {
                                let _ = tx.send(result.map(|()| saved));
                                Ok(())
                            })),
                        )
                    })
                    .map_err(failed)?;
                match pump(&rx, deadline) {
                    None => Err(Error::Other("printing took too long".to_string())),
                    Some(Err(e)) => Err(failed(e)),
                    Some(Ok(false)) => Err(Error::Other("the PDF couldn't be saved".to_string())),
                    Some(Ok(true)) => Ok(()),
                }
            }
        }

        fn close(self) {
            // SAFETY: closing objects this thread created.
            unsafe {
                let _ = self.controller.Close();
                let _ = DestroyWindow(self.window);
            }
        }
    }

    fn timed_out() -> windows::core::Error {
        windows::core::Error::new(
            windows::Win32::Foundation::E_ABORT,
            "WebView2 took too long to start",
        )
    }

    /// Handle window messages, which WebView2 needs, until `rx` has a value
    /// or the deadline passes.
    fn pump<T>(rx: &Receiver<T>, deadline: Instant) -> Option<T> {
        let mut message = MSG::default();
        loop {
            if let Ok(value) = rx.try_recv() {
                return Some(value);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            // SAFETY: standard message loop on this thread.
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                let wait = left.min(Duration::from_millis(100)).as_millis() as u32;
                MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }

    /// Letter in countries that use it (going by the Windows region), A4 elsewhere.
    fn paper_size() -> (f64, f64) {
        let mut measure = [0u16; 2];
        // SAFETY: writes at most two characters into `measure`.
        let found = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IMEASURE, Some(&mut measure)) };
        if found > 0 && measure[0] == u16::from(b'1') {
            (8.5, 11.0)
        } else {
            (210.0 / 25.4, 297.0 / 25.4)
        }
    }

    /// WebView2 keeps its working files here, separate from the app window's.
    fn data_folder() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("fileconv")
            .join("pdf-printer")
    }
}
