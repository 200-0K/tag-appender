//! New versions come from the project's releases. GitHub tells which one is the newest, and the size and checksum of
//! its files.
//!
//! On Windows the installer of the new version does the work, and an AppImage is replaced as a whole. Everywhere else
//! the page with the downloads opens.

use crate::player::Player;
use crate::state::App;
use anyhow::{bail, ensure, Context, Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

const NEWEST: &str = "https://api.github.com/repos/200-0K/tag-appender/releases/latest";
const PAGE: &str = "https://github.com/200-0K/tag-appender/releases/latest";

/// Where to ask instead of GitHub. Only builds for tests look at it.
fn test_server() -> Option<String> {
    cfg!(debug_assertions).then(|| std::env::var("TAG_APPENDER_RELEASES").ok()).flatten()
}

/// Builds for development stay as they are.
pub fn are_available() -> bool {
    !cfg!(debug_assertions) || test_server().is_some()
}

#[derive(Serialize)]
pub struct Update {
    version: String,
    /// Whether the app can install it by itself.
    installs: bool,
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<Update>, String> {
    if !are_available() {
        return Ok(None);
    }
    let _ = fs::remove_dir_all(download_folder(&app).map_err(|e| e.to_string())?);
    let found = newer(&app).await.map_err(|e| format!("{e:#}"))?;
    Ok(found.map(|r| Update { version: r.version.to_string(), installs: r.file.is_some() }))
}

/// Downloads and installs the newest version, then starts it. Reports progress from 0 to 1.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app).await.map_err(|e| format!("{e:#}"))
}

async fn install(app: &AppHandle) -> Result<()> {
    let state = app.state::<App>();
    drop(state.idle()?);
    let release = newer(app).await?.context("The new version is not offered any more.")?;
    let Some(file) = release.file else { return Ok(app.opener().open_url(PAGE, None::<&str>)?) };
    let to = match appimage(app) {
        // Next to the old one, so that it can take its place in one step.
        Some(old) => old.with_extension("new"),
        None => download_folder(app)?.join(&file.name),
    };
    download(&file, &to, |part| drop(app.emit("update", part))).await?;
    app.state::<Player>().quit().await;
    // Nothing may change files from here on.
    let _idle = state.idle()?;
    start_new(app, &to)
}

#[cfg(windows)]
fn start_new(app: &AppHandle, installer: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let args = installer_args(&restart_args(app)?);
    std::process::Command::new(installer).raw_arg(args).spawn().context("The installer could not be started")?;
    app.cleanup_before_exit();
    std::process::exit(0)
}

#[cfg(not(windows))]
fn start_new(app: &AppHandle, new: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let old = appimage(app).context("Only an AppImage can be replaced.")?;
    fs::set_permissions(new, fs::Permissions::from_mode(0o755))?;
    fs::rename(new, &old)?;
    app.cleanup_before_exit();
    let mut env = app.env();
    env.args_os.truncate(1);
    env.args_os.extend(restart_args(app)?.into_iter().map(Into::into));
    tauri::process::restart(&env)
}

fn appimage(app: &AppHandle) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    return app.env().appimage.map(Into::into);
    #[cfg(not(target_os = "linux"))]
    return Some(app).and(None);
}

/// Holds the installer until the next start.
fn download_folder(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("update"))
}

/// How the file for this system ends, if the app can install it.
fn wanted(app: &AppHandle) -> Option<&'static str> {
    if cfg!(windows) {
        Some("-setup.exe")
    } else {
        appimage(app).map(|_| ".AppImage")
    }
}

// Asking GitHub

#[derive(Debug, PartialEq)]
struct Release {
    version: Version,
    file: Option<File>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct File {
    name: String,
    size: u64,
    /// Such as "sha256:" and 64 digits.
    digest: Option<String>,
    browser_download_url: String,
}

/// The newest release, if it is newer than this version.
async fn newer(app: &AppHandle) -> Result<Option<Release>> {
    let address = test_server().unwrap_or_else(|| NEWEST.into());
    let answer = ask(&address).await?.bytes().await.map_err(plain)?;
    let release = release(&answer, wanted(app))?;
    Ok((release.version > app.package_info().version).then_some(release))
}

fn release(answer: &[u8], wanted: Option<&str>) -> Result<Release> {
    #[derive(Deserialize)]
    struct Answer {
        tag_name: String,
        assets: Vec<File>,
    }
    let answer: Answer = serde_json::from_slice(answer).context("GitHub gave an answer that makes no sense")?;
    let version = answer.tag_name.trim_start_matches('v');
    let version = Version::parse(version).with_context(|| format!("\"{version}\" is not a version"))?;
    let file = answer.assets.into_iter().find(|f| wanted.is_some_and(|end| f.name.ends_with(end)));
    Ok(Release { version, file })
}

async fn ask(address: &str) -> Result<reqwest::Response> {
    // It is there already if this is not the first question.
    #[expect(deprecated, reason = "the other one needs a C library built, and a public download is no secret")]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .user_agent("tag-appender")
        .https_only(!cfg!(debug_assertions))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()?;
    let answer = client.get(address).send().await.map_err(plain)?;
    ensure!(answer.status().is_success(), "GitHub answered with error {}.", answer.status().as_u16());
    Ok(answer)
}

/// Why there was no answer, for people.
fn plain(e: reqwest::Error) -> anyhow::Error {
    anyhow::Error::new(e.without_url()).context("GitHub cannot be reached. Check your internet connection")
}

/// Saves the file, but only if it is exactly what GitHub has.
async fn download(file: &File, to: &Path, progress: impl Fn(f64)) -> Result<()> {
    let expected = file.digest.as_deref().and_then(|d| d.strip_prefix("sha256:"));
    let expected = expected.context("GitHub has no checksum for the new version.")?;
    let result = save(file, expected, to, progress).await;
    if result.is_err() {
        let _ = fs::remove_file(to);
    }
    result
}

async fn save(file: &File, expected: &str, to: &Path, progress: impl Fn(f64)) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut saved = fs::File::create(to).with_context(|| format!("The update could not be saved to {}", to.display()))?;
    let mut answer = ask(&file.browser_download_url).await?;
    let (mut hash, mut size) = (Sha256::new(), 0);
    while let Some(part) = answer.chunk().await.map_err(plain)? {
        size += part.len() as u64;
        if size > file.size {
            break;
        }
        hash.update(&part);
        saved.write_all(&part)?;
        progress(size as f64 / file.size as f64);
    }
    let hash: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if size != file.size || hash != expected {
        bail!("The download arrived damaged. Try it again. Your version stays as it is.");
    }
    Ok(saved.sync_all()?)
}

/// What the new version is started with. Repeating the original arguments would open the folder given back then again,
/// and look for the data in the wrong place, because the installer runs in another folder.
fn restart_args(app: &AppHandle) -> Result<Vec<String>> {
    let state = app.state::<App>();
    let data = state.data_file.parent().context("The data has no folder.")?;
    let usual = app.path().app_data_dir()?;
    Ok(if data == usual { vec![] } else { vec!["--current".into(), format!("--data={}", data.display())] })
}

/// Shows only the progress, and starts the new version with these arguments. The installer takes a single text, in which
/// Windows programs find their arguments by spaces and quotes.
#[cfg(any(windows, test))]
fn installer_args(app_args: &[String]) -> String {
    let quoted = app_args.iter().map(|arg| {
        if !arg.contains(' ') {
            return format!(" {arg}");
        }
        // A backslash before the last quote would make it part of the text.
        let backslashes = arg.len() - arg.trim_end_matches('\\').len();
        format!(" \"{arg}{}\"", "\\".repeat(backslashes))
    });
    format!("/P /UPDATE /R /ARGS{}", quoted.collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use tauri::async_runtime::block_on;

    #[test]
    fn folders_with_spaces_reach_the_new_version() {
        let args = |list: &[&str]| installer_args(&list.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(args(&[]), "/P /UPDATE /R /ARGS");
        assert_eq!(args(&["--current", r"--data=D:\tags"]), r"/P /UPDATE /R /ARGS --current --data=D:\tags");
        assert_eq!(args(&["--current", r"--data=D:\my tags\"]), r#"/P /UPDATE /R /ARGS --current "--data=D:\my tags\\""#);
    }

    #[test]
    fn finds_the_file_for_the_system() {
        let answer = br#"{"tag_name": "v3.10.0", "body": "", "assets": [
            {"name": "latest.yml", "size": 1, "digest": null, "browser_download_url": "https://x/latest.yml"},
            {"name": "Tag.Appender_3.10.0_x64-setup.exe", "size": 5, "digest": "sha256:ab", "browser_download_url": "https://x/s"}
        ]}"#;
        let found = release(answer, Some("-setup.exe")).unwrap();
        assert!(found.version > Version::new(3, 9, 1));
        assert_eq!(found.file.unwrap().browser_download_url, "https://x/s");
        assert_eq!(release(answer, Some(".AppImage")).unwrap().file, None);
        assert_eq!(release(answer, None).unwrap().file, None);
        assert!(release(b"<html>", None).is_err());
        assert!(release(br#"{"tag_name": "nightly", "assets": []}"#, None).is_err());
    }

    /// Answers one question with this status and content.
    fn serve(status: &'static str, content: &'static [u8]) -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut to = server.accept().unwrap().0;
            let _ = to.read(&mut [0; 4096]);
            let _ = write!(to, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", content.len());
            let _ = to.write_all(content);
        });
        address
    }

    #[test]
    fn keeps_only_a_download_that_is_exactly_the_published_file() {
        let folder = std::env::temp_dir().join(format!("tag-appender-update-{}", std::process::id()));
        let to = folder.join("new").join("setup.exe");
        let get = |status, content, size, digest: Option<&str>| {
            let digest = digest.map(Into::into);
            let file = File { name: "setup.exe".into(), size, digest, browser_download_url: serve(status, content) };
            block_on(download(&file, &to, |_| ())).map_err(|e| format!("{e:#}"))
        };
        let hello = "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

        get("200 OK", b"hello", 5, Some(hello)).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"hello");

        for (content, size) in [(&b"jello"[..], 5), (b"hell", 5), (b"hello!", 5), (b"hello", 6)] {
            assert!(get("200 OK", content, size, Some(hello)).unwrap_err().contains("damaged"));
            assert!(!to.exists());
        }
        assert!(get("200 OK", b"hello", 5, None).unwrap_err().contains("no checksum"));
        assert_eq!(get("404 Not Found", b"", 5, Some(hello)).unwrap_err(), "GitHub answered with error 404.");
        fs::remove_dir_all(folder).unwrap();
    }
}
