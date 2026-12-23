//! Plays video and sound with the bundled mpv, which knows far more formats than the web view.
//!
//! mpv runs as its own process and draws into a child window that lies over the preview area, so a
//! broken file can never take the app down with it. The controls are part of the interface.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, watch};

/// A part of the window, in real pixels.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Playing {
    /// The file this is about, because news about the previous one can still arrive.
    path: String,
    time: f64,
    duration: f64,
    paused: bool,
    ended: bool,
    volume: f64,
    muted: bool,
    width: u32,
    height: u32,
    error: Option<String>,
}

pub struct Player {
    app: AppHandle,
    starting: tokio::sync::Mutex<()>,
    link: Mutex<Option<Link>>,
    playing: Arc<Mutex<Playing>>,
    surface: Mutex<Option<surface::Surface>>,
    /// Where the interface wants the picture, or `None` while something else is there.
    bounds: Arc<Mutex<Option<Bounds>>>,
}

/// What mpv tells about.
const OBSERVED: [&str; 9] =
    ["time-pos", "duration", "pause", "eof-reached", "volume", "mute", "dwidth", "dheight", "idle-active"];

/// A running mpv and the way to talk to it.
struct Link {
    commands: mpsc::UnboundedSender<Value>,
    /// Whether mpv has let go of every file.
    idle: watch::Receiver<bool>,
    /// Ends mpv when dropped.
    process: Child,
    #[cfg(windows)]
    _tie: std::os::windows::io::OwnedHandle,
}

impl Player {
    pub fn new(app: AppHandle) -> Self {
        Player {
            app,
            starting: Default::default(),
            link: Default::default(),
            playing: Default::default(),
            surface: Default::default(),
            bounds: Default::default(),
        }
    }

    pub fn is_available<R: Runtime>(app: &AppHandle<R>) -> bool {
        surface::SUPPORTED && program(app).is_ok()
    }

    /// Starts mpv ahead of time, so that a video begins at once.
    pub async fn prepare(&self) -> Result<()> {
        let _one_at_a_time = self.starting.lock().await;
        self.start().await
    }

    async fn start(&self) -> Result<()> {
        if self.link.lock().unwrap().as_ref().is_some_and(|l| !l.commands.is_closed()) {
            return Ok(());
        }
        let surface = surface::create(&self.app).await?;
        *self.surface.lock().unwrap() = Some(surface);
        self.follow();
        let link = connect(&program(&self.app)?, Some(surface.id()), self.playing.clone(), {
            let app = self.app.clone();
            move |playing| drop(app.emit("player", playing))
        })
        .await?;
        *self.link.lock().unwrap() = Some(link);
        Ok(())
    }

    pub async fn open(&self, path: &Path, volume: f64, muted: bool) -> Result<()> {
        // Kept until the end, so that files asked for while mpv starts are opened in the same order.
        let _one_at_a_time = self.starting.lock().await;
        self.start().await?;
        let path = path.to_string_lossy().into_owned();
        *self.playing.lock().unwrap() = Playing { path: path.clone(), volume, muted, ..Default::default() };
        self.send(&["set_property".into(), "volume".into(), volume.into()]);
        self.send(&["set_property".into(), "mute".into(), muted.into()]);
        self.send(&["set_property".into(), "pause".into(), false.into()]);
        self.send(&["loadfile".into(), path.into(), "replace".into()]);
        Ok(())
    }

    pub fn send(&self, command: &[Value]) {
        if let Some(link) = &*self.link.lock().unwrap() {
            let _ = link.commands.send(json!({ "command": command }));
        }
    }

    /// Moves the picture, or hides it so that dialogs and menus are not covered.
    pub fn place(&self, bounds: Option<Bounds>) {
        *self.bounds.lock().unwrap() = bounds;
        self.follow();
    }

    /// Puts the picture where it is wanted by the time this runs, whatever was asked for before.
    fn follow(&self) {
        if let Some(surface) = *self.surface.lock().unwrap() {
            let bounds = self.bounds.clone();
            let _ = self.app.run_on_main_thread(move || surface.place(*bounds.lock().unwrap()));
        }
    }

    pub fn stop(&self) {
        self.place(None);
        self.send(&["stop".into()]);
    }

    /// Stops and waits until the file is closed, so that it can be moved. Not for async code.
    pub fn release(&self) {
        let Some(mut idle) = self.link.lock().unwrap().as_ref().map(|l| l.idle.clone()) else { return };
        self.stop();
        let closed = async { tokio::time::timeout(Duration::from_secs(2), idle.wait_for(|idle| *idle)).await.is_ok() };
        if !tauri::async_runtime::block_on(closed) {
            // It does not answer. Ending it closes its files, and the next video starts a new one.
            *self.link.lock().unwrap() = None;
        }
    }

    /// Ends mpv and waits until it is gone, so that its files can be replaced.
    pub async fn quit(&self) {
        let link = self.link.lock().unwrap().take();
        if let Some(mut link) = link {
            let _ = link.process.kill().await;
        }
    }
}

fn program<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf> {
    let name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    let path = app.path().resource_dir()?.join("mpv").join(name);
    if path.is_file() {
        Ok(path)
    } else {
        bail!("The video player is missing from this installation.")
    }
}

async fn connect(
    program: &Path,
    window: Option<isize>,
    playing: Arc<Mutex<Playing>>,
    tell: impl Fn(Playing) + Send + 'static,
) -> Result<Link> {
    let address = address();
    let mut command = Command::new(program);
    command
        .args([
            "--no-config",
            "--no-terminal",
            "--idle=yes",
            "--force-window=yes",
            "--keep-open=yes",
            "--no-osc",
            "--osd-level=0",
        ])
        .args(["--no-input-default-bindings", "--input-vo-keyboard=no", "--input-cursor=no", "--ytdl=no", "--load-scripts=no"])
        .args([
            "--hwdec=auto-safe",
            "--audio-fallback-to-null=yes",
            "--cover-art-auto=no",
            "--background=color",
            "--background-color=#141517",
        ])
        .arg(format!("--input-ipc-server={address}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match window {
        Some(id) => command.arg(format!("--wid={id}")),
        None => command.args(["--vo=null", "--ao=null"]),
    };
    let mut process = command.spawn().context("Could not start the video player")?;
    #[cfg(windows)]
    let tie = tie_to_app(&process)?;
    let started = Instant::now();
    let stream = loop {
        match dial(&address).await {
            Ok(stream) => break stream,
            Err(_) if process.try_wait()?.is_some() => bail!("The video player stopped right after starting."),
            Err(e) if started.elapsed() > Duration::from_secs(10) => return Err(e).context("The video player does not answer"),
            Err(_) => tokio::time::sleep(Duration::from_millis(15)).await,
        }
    };
    let (read, mut write) = tokio::io::split(stream);
    let (commands, mut queue) = mpsc::unbounded_channel::<Value>();
    // Each gets a number, by which it can be given up again.
    let observe = |commands: &mpsc::UnboundedSender<Value>, names: &[&str]| {
        for name in names {
            let id = OBSERVED.iter().position(|o| o == name).map(|at| at + 1);
            let _ = commands.send(json!({ "command": ["unobserve_property", id] }));
            let _ = commands.send(json!({ "command": ["observe_property", id, name] }));
        }
    };
    observe(&commands, &OBSERVED);
    let again = commands.clone();
    tokio::spawn(async move {
        while let Some(command) = queue.recv().await {
            if write.write_all(format!("{command}\n").as_bytes()).await.is_err() {
                break;
            }
        }
    });
    let (now_idle, idle) = watch::channel(true);
    tokio::spawn(async move {
        let mut lines = BufReader::new(read).lines();
        let mut told = Instant::now();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(news) = serde_json::from_str::<Value>(&line) else { continue };
            // mpv only tells what has changed, but the next file can be as long and as large as the last one.
            if matches!(news["event"].as_str(), Some("file-loaded" | "video-reconfig")) {
                observe(&again, &["duration", "dwidth", "dheight"]);
            }
            let only_time = news["name"] == "time-pos";
            if news["name"] == "idle-active" {
                let _ = now_idle.send(news["data"] == true);
            }
            let changed = {
                let mut playing = playing.lock().unwrap();
                let before = playing.clone();
                playing.update(&news);
                (*playing != before).then(|| playing.clone())
            };
            // mpv reports the time with every frame, which is far more often than a clock needs.
            if let Some(playing) = changed.filter(|_| !only_time || told.elapsed() > Duration::from_millis(200)) {
                told = Instant::now();
                tell(playing);
            }
        }
        let _ = now_idle.send(true);
    });
    Ok(Link {
        commands,
        idle,
        process,
        #[cfg(windows)]
        _tie: tie,
    })
}

/// Lets Windows end mpv together with the app, even if the app crashes. This works as long as the result is kept,
/// because Windows closes it with the app.
#[cfg(windows)]
fn tie_to_app(process: &Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    let process = process.raw_handle().context("The video player stopped right after starting.")?;
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        let handle = HANDLE(job.as_raw_handle());
        let size = size_of_val(&limits) as u32;
        SetInformationJobObject(handle, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
        AssignProcessToJobObject(handle, HANDLE(process))?;
        Ok(job)
    }
}

impl Playing {
    fn update(&mut self, news: &Value) {
        let data = &news["data"];
        match (news["event"].as_str(), news["name"].as_str()) {
            (Some("property-change"), Some(name)) => match name {
                "time-pos" => self.time = data.as_f64().unwrap_or(self.time),
                "duration" => self.duration = data.as_f64().unwrap_or(0.0),
                "pause" => self.paused = data == true,
                "eof-reached" => self.ended = data == true,
                "volume" => self.volume = data.as_f64().unwrap_or(self.volume),
                "mute" => self.muted = data == true,
                "dwidth" => self.width = data.as_u64().unwrap_or(0) as u32,
                "dheight" => self.height = data.as_u64().unwrap_or(0) as u32,
                _ => {}
            },
            (Some("start-file"), _) => (self.time, self.error) = (0.0, None),
            (Some("end-file"), _) if news["reason"] == "error" => {
                self.error =
                    Some(format!("This file cannot be played ({}).", news["file_error"].as_str().unwrap_or("unknown reason")));
            }
            _ => {}
        }
    }
}

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

#[cfg(windows)]
fn address() -> String {
    format!(r"\\.\pipe\tag-appender-{}-{}", std::process::id(), stamp())
}

#[cfg(windows)]
async fn dial(address: &str) -> std::io::Result<Box<dyn Stream>> {
    Ok(Box::new(tokio::net::windows::named_pipe::ClientOptions::new().open(address)?))
}

#[cfg(unix)]
fn address() -> String {
    std::env::temp_dir().join(format!("tag-appender-{}-{}", std::process::id(), stamp())).display().to_string()
}

#[cfg(unix)]
async fn dial(address: &str) -> std::io::Result<Box<dyn Stream>> {
    Ok(Box::new(tokio::net::UnixStream::connect(address).await?))
}

/// Makes the address hard to guess and new for every start.
fn stamp() -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    RandomState::new().build_hasher().finish()
}

#[cfg(windows)]
mod surface {
    use super::Bounds;
    use anyhow::{Context, Result};
    use tauri::{AppHandle, Manager};
    use windows::core::w;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WS_CHILD, WS_CLIPCHILDREN,
        WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOPARENTNOTIFY,
    };

    pub const SUPPORTED: bool = true;

    /// A plain child window that mpv draws into. Disabled, so the keyboard stays with the interface.
    #[derive(Clone, Copy)]
    pub struct Surface(isize);

    impl Surface {
        pub fn id(self) -> isize {
            self.0
        }

        pub fn place(self, bounds: Option<Bounds>) {
            let window = HWND(self.0 as *mut _);
            // SAFETY: the window belongs to this process and lives as long as the main window.
            unsafe {
                let _ = match bounds {
                    Some(b) => SetWindowPos(
                        window,
                        Some(HWND_TOP),
                        b.x,
                        b.y,
                        b.width.max(1),
                        b.height.max(1),
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ),
                    None => {
                        let _ = ShowWindow(window, SW_HIDE);
                        Ok(())
                    }
                };
            }
        }
    }

    /// Windows belong to the thread that made them, so this happens on the main one.
    pub async fn create(app: &AppHandle) -> Result<Surface> {
        let parent = app.get_webview_window("main").context("no window")?.hwnd()?.0 as isize;
        let (send, made) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let style = WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
            // SAFETY: STATIC is a class built into Windows, and the parent is our own main window.
            let window = unsafe {
                CreateWindowExW(
                    WS_EX_NOPARENTNOTIFY,
                    w!("STATIC"),
                    w!(""),
                    style,
                    0,
                    0,
                    1,
                    1,
                    Some(HWND(parent as *mut _)),
                    None,
                    None,
                    None,
                )
            };
            let _ = send.send(window.map(|w| Surface(w.0 as isize)));
        })?;
        Ok(made.await??)
    }
}

/// Other systems play with the web view until mpv can be embedded there too.
#[cfg(not(windows))]
mod surface {
    use super::Bounds;
    use anyhow::{bail, Result};
    use tauri::AppHandle;

    pub const SUPPORTED: bool = false;

    #[derive(Clone, Copy)]
    pub struct Surface;

    impl Surface {
        pub fn id(self) -> isize {
            0
        }

        pub fn place(self, _: Option<Bounds>) {}
    }

    pub async fn create(_: &AppHandle) -> Result<Surface> {
        bail!("The bundled player is only available on Windows.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs against a real mpv when one is given: MPV=/usr/bin/mpv MPV_FILE=some.avi cargo test
    #[test]
    fn plays_a_file_and_lets_go_of_it() {
        let (Ok(mpv), Ok(file)) = (std::env::var("MPV"), std::env::var("MPV_FILE")) else { return };
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let playing = Arc::new(Mutex::new(Playing::default()));
            let mut link = connect(Path::new(&mpv), None, playing.clone(), |_| {}).await.unwrap();
            link.commands.send(json!({ "command": ["loadfile", file, "replace"] })).unwrap();
            let wait = Duration::from_secs(10);
            tokio::time::timeout(wait, link.idle.wait_for(|i| !*i)).await.unwrap().unwrap();
            let start = Instant::now();
            while playing.lock().unwrap().time < 0.3 {
                assert!(start.elapsed() < wait, "{:?}", playing.lock().unwrap());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let shape = |p: &Playing| (p.duration > 0.0, p.width > 0, p.height > 0);
            assert_eq!(shape(&playing.lock().unwrap()), (true, true, true));
            // The next file has the same length and size.
            *playing.lock().unwrap() = Playing::default();
            link.commands.send(json!({ "command": ["loadfile", file, "replace"] })).unwrap();
            let start = Instant::now();
            while shape(&playing.lock().unwrap()) != (true, true, true) {
                assert!(start.elapsed() < Duration::from_secs(3), "{:?}", playing.lock().unwrap());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            link.commands.send(json!({ "command": ["stop"] })).unwrap();
            tokio::time::timeout(wait, link.idle.wait_for(|i| *i)).await.unwrap().unwrap();
            link.commands.send(json!({ "command": ["loadfile", "/nonexistent.mp4", "replace"] })).unwrap();
            let start = Instant::now();
            while playing.lock().unwrap().error.is_none() {
                assert!(start.elapsed() < wait);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
    }
}
