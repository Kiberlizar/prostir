//! Sending the report to the author of Prostir, only when the person agrees: the
//! report, or the report and the video packed into one zip, goes as a document to a
//! Telegram bot (HTTPS through `NSURLSession`). Nothing else is sent.
//!
//! The bot's token and the chat are not in the code: CI builds them in from its
//! secrets (`MAC_PROBE_BOT_TOKEN`, `MAC_PROBE_CHAT_ID`). Without them (a local build,
//! a fork) sending is off and the probe only says where the report is. The token is
//! never printed, shown or written anywhere: the address that holds it is made only
//! for the request, and the text of every error is scrubbed of it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLResponse,
    NSURLSession, NSURLSessionConfiguration,
};

use super::REPORT_FILE;
use super::util::{describe_error, sysctl_string};

/// Built in by CI; absent or empty everywhere else.
const BOT_TOKEN: Option<&str> = option_env!("MAC_PROBE_BOT_TOKEN");
const CHAT_ID: Option<&str> = option_env!("MAC_PROBE_CHAT_ID");

/// The zip of the report and the video, in the output folder.
pub const ZIP_FILE: &str = "prostir-mac-probe.zip";
/// What a bot may send (Telegram's limit is 50 MB).
const MAX_BYTES: u64 = 50 * 1000 * 1000;
/// How long the upload may go without an answer.
const IDLE_SECS: f64 = 30.0;
/// How long the upload may take in all (a zip of tens of MB on a slow connection).
const TOTAL_SECS: f64 = 180.0;

/// The token and the chat, when this build has both. GitHub gives an empty value for a
/// secret it does not pass (a fork, a pull request), so empty counts as absent.
fn bot() -> Option<(&'static str, &'static str)> {
    match (BOT_TOKEN, CHAT_ID) {
        (Some(token), Some(chat)) if !token.trim().is_empty() && !chat.trim().is_empty() => {
            Some((token.trim(), chat.trim()))
        }
        _ => None,
    }
}

/// Whether this build can send the report.
pub fn enabled() -> bool {
    bot().is_some()
}

/// What is sent: the report alone, or the report and the video in one zip.
pub struct Package {
    /// The files that go (inside the zip when there are two).
    pub files: Vec<PathBuf>,
    /// The name it is sent under.
    pub name: &'static str,
    /// Where the zip goes: the report's folder.
    pub out_dir: PathBuf,
}

impl Package {
    pub fn new(report: &Path, video: Option<&Path>) -> Self {
        let out_dir = report.parent().map(Path::to_owned).unwrap_or_default();
        match video {
            Some(video) => Self {
                files: vec![report.to_owned(), video.to_owned()],
                name: ZIP_FILE,
                out_dir,
            },
            None => Self {
                files: vec![report.to_owned()],
                name: REPORT_FILE,
                out_dir,
            },
        }
    }
}

/// Why it was not sent.
pub enum Failure {
    /// The file is over Telegram's limit for bots; its size in bytes.
    TooBig(u64),
    /// The zip could not be made, or the file read.
    File(String),
    /// No answer, or an answer that is not a success.
    Network(String),
}

impl Failure {
    /// For the app's window.
    pub fn uk(&self) -> String {
        match self {
            Self::TooBig(bytes) => format!(
                "файл завеликий ({:.1} МБ, а можна до 50 МБ)",
                *bytes as f64 / 1e6
            ),
            Self::File(e) => format!("не вдалося підготувати файл ({e})"),
            Self::Network(e) => format!("немає з'єднання або сервер не прийняв файл ({e})"),
        }
    }

    /// For Terminal.
    pub fn en(&self) -> String {
        match self {
            Self::TooBig(bytes) => format!(
                "the file is too big ({:.1} MB; at most 50 MB can be sent)",
                *bytes as f64 / 1e6
            ),
            Self::File(e) => format!("could not prepare the file ({e})"),
            Self::Network(e) => format!("no connection, or the server did not take it ({e})"),
        }
    }
}

/// How sending ended: the file that went, or the file left in the output folder (if
/// there is one) and why.
pub type Outcome = Result<PathBuf, (Option<PathBuf>, Failure)>;

/// Packs and sends `package` on a thread of its own; meanwhile the main thread runs
/// `pump`, so the app's windows answer.
pub fn send_pumped(package: &Package, pump: &dyn Fn()) -> Outcome {
    let (out_dir, files, name) = (package.out_dir.clone(), package.files.clone(), package.name);
    let spawned = thread::Builder::new()
        .name("send report".into())
        .spawn(move || autoreleasepool(|_| send(&out_dir, &files, name)));
    let handle = match spawned {
        Ok(handle) => handle,
        Err(e) => {
            return Err((None, Failure::File(format!("cannot start a thread: {e}"))));
        }
    };
    while !handle.is_finished() {
        pump();
    }
    // A panic's text is not shown: it is ours, never the person's to read.
    handle
        .join()
        .unwrap_or_else(|_| Err((None, Failure::Network("internal error".into()))))
}

fn send(out_dir: &Path, files: &[PathBuf], name: &'static str) -> Outcome {
    let path = match files {
        [report] => report.clone(),
        _ => match zip(out_dir, files) {
            Ok(path) => path,
            Err(e) => return Err((None, Failure::File(e))),
        },
    };
    let left = |failure| Err((Some(path.clone()), failure));
    let size = match std::fs::metadata(&path) {
        Ok(meta) => meta.len(),
        Err(e) => return left(Failure::File(e.to_string())),
    };
    if size > MAX_BYTES {
        return left(Failure::TooBig(size));
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => return left(Failure::File(e.to_string())),
    };
    match upload(name, &bytes) {
        Ok(()) => Ok(path),
        Err(e) => left(Failure::Network(e)),
    }
}

/// Packs `files` into `prostir-mac-probe.zip` in `out_dir` with macOS's own `ditto`:
/// they are put together in a folder of their own, which is zipped and then removed.
fn zip(out_dir: &Path, files: &[PathBuf]) -> Result<PathBuf, String> {
    let stage = out_dir.join(".prostir-mac-probe-send");
    let zip = out_dir.join(ZIP_FILE);
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_file(&zip);
    let result = (|| {
        std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
        for file in files {
            let name = file.file_name().ok_or("a file without a name")?;
            std::fs::copy(file, stage.join(name)).map_err(|e| e.to_string())?;
        }
        let status = Command::new("/usr/bin/ditto")
            // Only the files themselves: no resource forks, extended attributes,
            // quarantine or ACLs (no __MACOSX or ._ entries in the zip).
            .args(["-c", "-k", "--norsrc", "--noextattr", "--noqtn", "--noacl"])
            .arg(&stage)
            .arg(&zip)
            .status()
            .map_err(|e| format!("ditto: {e}"))?;
        if status.success() {
            Ok(zip.clone())
        } else {
            Err(format!("ditto: {status}"))
        }
    })();
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// The document's caption: the probe's version, the model and the processor. Nothing
/// that names the computer or its user.
fn caption() -> String {
    format!(
        "Prostir macOS probe {}, {}; {}; {}",
        env!("CARGO_PKG_VERSION"),
        super::report::REVISION,
        sysctl_string("hw.model").unwrap_or_else(|| "unknown model".into()),
        sysctl_string("machdep.cpu.brand_string").unwrap_or_else(|| "unknown processor".into()),
    )
}

/// The body of a `multipart/form-data` request: the chat, the caption and the file.
fn multipart(boundary: &str, chat: &str, caption: &str, name: &str, bytes: &[u8]) -> Vec<u8> {
    let content_type = if name.ends_with(".zip") {
        "application/zip"
    } else {
        "text/plain; charset=utf-8"
    };
    let mut body = Vec::with_capacity(bytes.len() + 1024);
    for (field, value) in [("chat_id", chat), ("caption", caption)] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n\
                 {value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"document\"; \
             filename=\"{name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// A boundary that does not occur in `bytes`.
fn boundary(bytes: &[u8]) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut n = 0u32;
    loop {
        let boundary = format!("prostir-probe-{nanos:x}-{n}");
        if !bytes
            .windows(boundary.len())
            .any(|w| w == boundary.as_bytes())
        {
            return boundary;
        }
        n += 1;
    }
}

/// Removes the token from a text that might hold it (an error of the HTTP layer may
/// name the address, and the address holds the token).
fn scrub(text: &str) -> String {
    match bot() {
        Some((token, _)) => text.replace(token, "<token>"),
        None => text.to_owned(),
    }
}

/// Sends `bytes` as the document `name` with `sendDocument`, and waits for the answer:
/// HTTP 200 and `"ok":true` from Telegram.
fn upload(name: &str, bytes: &[u8]) -> Result<(), String> {
    let (token, chat) = bot().ok_or("sending is not built in")?;
    let boundary = boundary(bytes);
    let body = multipart(&boundary, chat, &caption(), name, bytes);
    let address = NSString::from_str(&format!("https://api.telegram.org/bot{token}/sendDocument"));
    let url = NSURL::URLWithString(&address).ok_or("the bot's address is not valid")?;
    let request = NSMutableURLRequest::requestWithURL(&url);
    request.setHTTPMethod(&NSString::from_str("POST"));
    request.setValue_forHTTPHeaderField(
        Some(&NSString::from_str(&format!(
            "multipart/form-data; boundary={boundary}"
        ))),
        &NSString::from_str("Content-Type"),
    );
    request.setTimeoutInterval(IDLE_SECS);
    let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    config.setTimeoutIntervalForRequest(IDLE_SECS);
    config.setTimeoutIntervalForResource(TOTAL_SECS);
    let session = NSURLSession::sessionWithConfiguration(&config);

    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(
        move |data: *mut NSData, response: *mut NSURLResponse, err: *mut NSError| {
            // SAFETY: macOS passes either null or valid objects.
            let (data, response, err) = unsafe { (data.as_ref(), response.as_ref(), err.as_ref()) };
            let _ = tx.send(answer(data, response, err));
        },
    );
    let data = NSData::with_bytes(&body);
    // SAFETY: the request and the body are valid; the block only sends on a channel,
    // so it may run on any thread.
    let task = unsafe {
        session.uploadTaskWithRequest_fromData_completionHandler(&request, Some(&data), &block)
    };
    task.resume();
    session.finishTasksAndInvalidate();
    let wait = Duration::from_secs_f64(TOTAL_SECS + 5.0);
    let result = rx
        .recv_timeout(wait)
        .unwrap_or_else(|_| Err(format!("no answer within {} s", wait.as_secs())));
    if result.is_err() {
        session.invalidateAndCancel();
    }
    result.map_err(|e| scrub(&e))
}

/// Telegram's answer, read: a success only with HTTP 200 and `"ok":true`.
fn answer(
    data: Option<&NSData>,
    response: Option<&NSURLResponse>,
    err: Option<&NSError>,
) -> Result<(), String> {
    if let Some(err) = err {
        return Err(describe_error(err));
    }
    let status = response
        .and_then(|r| r.downcast_ref::<NSHTTPURLResponse>())
        .map(NSHTTPURLResponse::statusCode);
    let text = data.map(|d| String::from_utf8_lossy(&d.to_vec()).into_owned());
    let text = text.as_deref().unwrap_or("");
    let ok = text.replace(' ', "").contains("\"ok\":true");
    match status {
        Some(200) if ok => Ok(()),
        Some(code) => Err(format!("HTTP {code}{}", description(text))),
        None => Err("no HTTP answer".into()),
    }
}

/// Telegram's `description` of an error, as ": text", or nothing.
fn description(text: &str) -> String {
    let Some(start) = text.find("\"description\":\"") else {
        return String::new();
    };
    let rest = &text[start + "\"description\":\"".len()..];
    let end = rest.find('"').unwrap_or(rest.len());
    let short: String = rest[..end].chars().take(200).collect();
    format!(": {short}")
}
