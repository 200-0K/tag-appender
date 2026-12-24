//! Plays video and sound with the bundled mpv, which knows far more formats than the web view.
//!
//! mpv runs as its own process and draws into a child window that lies over the preview area, so a
//! broken file can never take the app down with it. The controls are part of the interface.

use crate::waves::Waves;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};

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
    /// How often it was told to go somewhere, by which the interface recognises older news.
    seeks: u64,
    /// Nothing is open, because the file is being moved or was let go of.
    idle: bool,
    /// The size of the video or of the cover, or 0 if there is nothing to see.
    width: u32,
    height: u32,
    error: Option<String>,
    #[serde(skip)]
    picture: Picture,
    #[serde(skip)]
    going: Going,
    #[serde(skip)]
    seekable: bool,
}

/// How far mpv is with going to another time. Until it is there, it can still tell the old one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Going {
    #[default]
    There,
    /// The number of the command.
    Asked(u64),
    /// An earlier one may have to end first.
    Accepted,
    Underway,
}

/// What mpv tells about the picture.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Picture {
    /// Without one, mpv tells the size of its empty window.
    exists: bool,
    width: u32,
    height: u32,
    /// Phones film upright by noting how to turn the picture. mpv does so only while drawing.
    turned: u32,
}

pub struct Player {
    app: AppHandle,
    starting: tokio::sync::Mutex<()>,
    link: Mutex<Option<Link>>,
    playing: Arc<Mutex<Playing>>,
    surface: Mutex<Option<surface::Surface>>,
    /// Where the interface wants the picture, or `None` while something else is there.
    bounds: Arc<Mutex<Option<Bounds>>>,
    pub waves: Waves,
}

/// What mpv tells about.
const OBSERVED: [&str; 10] = [
    "time-pos",
    "pause",
    "eof-reached",
    "idle-active",
    "duration",
    "seekable",
    "vid",
    "dwidth",
    "dheight",
    "video-out-params/rotate",
];

/// Those that can be the same for the next file. mpv only tells what has changed.
const REPEATED: &[&str] = &["duration", "seekable", "vid", "dwidth", "dheight", "video-out-params/rotate"];

/// What does not count while mpv goes to another time.
const PLACE: &[&str] = &["time-pos", "eof-reached"];

/// How often the interface hears about the time, which is often enough for a smooth timeline.
const TICK: Duration = Duration::from_millis(33);

type Asked = Arc<Mutex<HashMap<u64, oneshot::Sender<bool>>>>;

/// A running mpv and the way to talk to it.
struct Link {
    commands: mpsc::UnboundedSender<Value>,
    /// Whether mpv has let go of every file.
    idle: watch::Receiver<bool>,
    /// Who waits for the answer to which command.
    asked: Asked,
    /// Changes whenever there is news and mpv is not on its way to another time.
    there: watch::Receiver<()>,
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
            waves: Default::default(),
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

    pub async fn open(&self, path: &Path, settings: &BTreeMap<String, Value>) -> Result<()> {
        // Kept until the end, so that files asked for while mpv starts are opened in the same order.
        let _one_at_a_time = self.starting.lock().await;
        self.start().await?;
        let file = reachable(path).to_string_lossy().into_owned();
        let path = path.to_string_lossy().into_owned();
        {
            let mut playing = self.playing.lock().unwrap();
            *playing = Playing { path, seeks: playing.seeks, ..Default::default() };
        }
        let usual = [("volume", json!(100)), ("muted", json!(false)), ("loop", json!(false)), ("speed", json!(1))];
        for (name, usual) in usual {
            self.set(name, settings.get(name).cloned().unwrap_or(usual))?;
        }
        self.send(&["set_property".into(), "pause".into(), false.into()]);
        self.send(&["loadfile".into(), file.into(), "replace".into()]);
        Ok(())
    }

    /// Changes how the file plays, or where. A new time and a pause count at once, however long mpv takes.
    pub fn set(&self, name: &str, value: Value) -> Result<()> {
        if name == "time" {
            let time = value.as_f64().context("The time has to be a number")?;
            let command = self.playing.lock().unwrap().go(time);
            if let Some(link) = &*self.link.lock().unwrap() {
                let _ = link.commands.send(command);
            }
            self.tell();
            return Ok(());
        }
        let (property, value) = match name {
            "pause" | "volume" | "speed" => (name, value),
            "muted" => ("mute", value),
            "loop" => ("loop-file", if value == true { "inf" } else { "no" }.into()),
            _ => bail!("Unknown player setting {name}"),
        };
        let paused = (name == "pause").then_some(value == true);
        self.send(&["set_property".into(), property.into(), value]);
        if let Some(paused) = paused {
            self.playing.lock().unwrap().paused = paused;
            self.tell();
        }
        Ok(())
    }

    fn tell(&self) {
        let playing = self.playing.lock().unwrap().clone();
        let _ = self.app.emit("player", playing);
    }

    fn send(&self, command: &[Value]) {
        if let Some(link) = &*self.link.lock().unwrap() {
            let _ = link.commands.send(json!({ "command": command }));
        }
    }

    /// The video as it is seen, as a JPG, to put into its place while it is hidden. Without the area around it, the
    /// picture is `alone`.
    pub async fn view(&self, alone: bool) -> Result<Vec<u8>> {
        self.picture(if alone { "subtitles" } else { "window" }, "jpg").await
    }

    /// The picture that is on screen now, as a PNG with every pixel. `None` if this is not the file that is open.
    pub async fn frame(&self, path: &Path) -> Result<Option<Vec<u8>>> {
        let is_open = Path::new(&self.playing.lock().unwrap().path) == path;
        if !is_open || self.link.lock().unwrap().is_none() {
            return Ok(None);
        }
        self.picture("subtitles", "png").await.map(Some)
    }

    async fn picture(&self, what: &str, format: &str) -> Result<Vec<u8>> {
        let (commands, asked, there) = {
            let link = self.link.lock().unwrap();
            let link = link.as_ref().context("There is no video.")?;
            (link.commands.clone(), link.asked.clone(), link.there.clone())
        };
        arrive(&self.playing, there).await?;
        picture(&commands, &asked, what, format).await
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

    /// Closes the file if it is one of these, and waits until that is done, because Windows cannot move a file that is
    /// being played. Not for async code.
    pub fn release<'a>(&self, paths: impl Iterator<Item = &'a Path>) {
        let open = self.playing.lock().unwrap().path.clone();
        let mut is_open = false;
        for path in paths {
            is_open |= path == Path::new(&open);
            self.waves.stop(|p| p == path);
        }
        if !is_open {
            return;
        }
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

/// The bundled mpv. Other systems use the one that is installed, if there is one.
pub fn program<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf> {
    let folders = if cfg!(windows) {
        vec![app.path().resource_dir()?.join("mpv")]
    } else {
        let usual = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).chain(usual).collect()
    };
    let name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    let found = folders.into_iter().map(|folder| folder.join(name)).find(|path| path.is_file());
    found.context("The video player is missing from this installation.")
}

/// Waits until mpv shows the time it was last told to go to.
async fn arrive(playing: &Mutex<Playing>, mut there: watch::Receiver<()>) -> Result<()> {
    let arriving = async {
        while playing.lock().unwrap().going != Going::There {
            there.changed().await?;
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(10), arriving).await.context("The video takes too long to get there.")?
}

/// Lets mpv write what it shows into a file and reads it, which is the only way to get it.
async fn picture(commands: &mpsc::UnboundedSender<Value>, asked: &Asked, what: &str, format: &str) -> Result<Vec<u8>> {
    let id = stamp() >> 12;
    let path = std::env::temp_dir().join(format!("tag-appender-{id}.{format}"));
    let (tell, answer) = oneshot::channel();
    asked.lock().unwrap().insert(id, tell);
    commands.send(json!({ "command": ["screenshot-to-file", path.to_string_lossy(), what], "request_id": id }))?;
    let answer = tokio::time::timeout(Duration::from_secs(10), answer).await;
    asked.lock().unwrap().remove(&id);
    let found = tokio::fs::read(&path).await;
    let _ = tokio::fs::remove_file(&path).await;
    match answer {
        Ok(Ok(true)) => found.context("The picture is gone"),
        _ => bail!("There is no picture at this time."),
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
            // Stays at the last picture. Pausing there as well could hit the next file, which then would not start.
            "--keep-open=yes",
            "--keep-open-pause=no",
            "--no-osc",
            "--osd-level=0",
        ])
        .args(["--no-input-default-bindings", "--input-vo-keyboard=no", "--input-cursor=no", "--ytdl=no", "--load-scripts=no"])
        .args(["--hwdec=auto-safe", "--audio-fallback-to-null=yes", "--cover-art-auto=no"])
        // Pictures of the video are only passed on, so they do not have to be small.
        .args(["--screenshot-png-compression=1", "--screenshot-high-bit-depth=no", "--screenshot-jpeg-quality=92"])
        .arg(format!("--input-ipc-server={address}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match window {
        Some(id) => command.arg(format!("--wid={id}")).args(["--background=color", "--background-color=#141517"]),
        None => command.args(["--vo=null", "--ao=null"]),
    };
    let mut process = command.spawn().context("Could not start the video player")?;
    #[cfg(windows)]
    let tie = tie_to_app(process.raw_handle().context("The video player stopped right after starting.")?)?;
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
    let (now_there, there) = watch::channel(());
    let asked = Asked::default();
    let answers = asked.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(read).lines();
        let mut told = Instant::now();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(news) = serde_json::from_str::<Value>(&line) else { continue };
            if let Some(waiting) = news["request_id"].as_u64().and_then(|id| answers.lock().unwrap().remove(&id)) {
                let _ = waiting.send(news["error"] == "success");
            }
            if matches!(news["event"].as_str(), Some("file-loaded" | "video-reconfig")) {
                observe(&again, REPEATED);
            }
            let only_time = news["name"] == "time-pos";
            if news["name"] == "idle-active" {
                let _ = now_idle.send(news["data"] == true);
            }
            let changed = {
                let mut playing = playing.lock().unwrap();
                let before = playing.clone();
                playing.update(&news);
                if playing.going == Going::There {
                    now_there.send_replace(());
                    if before.going != Going::There {
                        observe(&again, PLACE);
                    }
                }
                (*playing != before).then(|| playing.clone())
            };
            if let Some(playing) = changed.filter(|_| !only_time || told.elapsed() >= TICK) {
                told = Instant::now();
                tell(playing);
            }
        }
        let _ = now_idle.send(true);
        answers.lock().unwrap().clear();
    });
    Ok(Link {
        commands,
        idle,
        asked,
        there,
        process,
        #[cfg(windows)]
        _tie: tie,
    })
}

/// Lets Windows end mpv together with the app, even if the app crashes. This works as long as the result is kept,
/// because Windows closes it with the app.
#[cfg(windows)]
pub fn tie_to_app(process: std::os::windows::io::RawHandle) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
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
    /// Goes to another time, which counts from now on. Returns the command for mpv.
    fn go(&mut self, time: f64) -> Value {
        let id = stamp() >> 12;
        self.seeks += 1;
        // Otherwise it never gets there.
        if self.seekable {
            (self.time, self.ended, self.going) = (time, false, Going::Asked(id));
        }
        json!({ "command": ["set_property", "time-pos", time], "request_id": id })
    }

    fn update(&mut self, news: &Value) {
        self.going = match (self.going, news["event"].as_str()) {
            (Going::Asked(id), _) if news["request_id"] == id && news["error"] == "success" => Going::Accepted,
            (Going::Asked(id), _) if news["request_id"] == id => Going::There,
            (Going::Asked(_), Some("seek")) => self.going,
            (_, Some("seek")) => Going::Underway,
            (Going::Underway, Some("playback-restart")) | (_, Some("start-file" | "end-file")) => Going::There,
            (going, _) => going,
        };
        if self.going != Going::There && news["name"].as_str().is_some_and(|name| PLACE.contains(&name)) {
            return;
        }
        let data = &news["data"];
        let number = || data.as_u64().unwrap_or(0) as u32;
        match (news["event"].as_str(), news["name"].as_str()) {
            (Some("property-change"), Some(name)) => match name {
                // At the start of a loop, the sound of the last round can still be on its way.
                "time-pos" => self.time = data.as_f64().unwrap_or(self.time).max(0.0),
                "duration" => self.duration = data.as_f64().unwrap_or(0.0),
                "seekable" => self.seekable = data == true,
                "pause" => self.paused = data == true,
                "eof-reached" => self.ended = data == true,
                "idle-active" => self.idle = data == true,
                "vid" => self.picture.exists = data.is_number(),
                "dwidth" => self.picture.width = number(),
                "dheight" => self.picture.height = number(),
                "video-out-params/rotate" => self.picture.turned = number(),
                _ => {}
            },
            (Some("start-file"), _) => (self.time, self.error) = (0.0, None),
            (Some("end-file"), _) if news["reason"] == "error" => {
                self.error =
                    Some(format!("This file cannot be played ({}).", news["file_error"].as_str().unwrap_or("unknown reason")));
            }
            _ => {}
        }
        let Picture { exists, width, height, turned } = self.picture;
        (self.width, self.height) = match (exists, turned % 180) {
            (false, _) => (0, 0),
            (true, 0) => (width, height),
            (true, _) => (height, width),
        };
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
    use tauri::{AppHandle, Emitter, Manager};
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows::Win32::UI::WindowsAndMessaging::*;

    pub const SUPPORTED: bool = true;

    /// The same as `--background-color` above, with blue first.
    const BACKGROUND: COLORREF = COLORREF(0x171514);

    /// A plain child window that mpv draws into. It never takes the keyboard from the interface, and tells it about
    /// clicks of both buttons. mpv's own window in it does not take part in any of this.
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
        let handle = app.clone();
        app.run_on_main_thread(move || {
            // SAFETY: the parent is our own main window, and `answer` frees the handle together with the window.
            let window = unsafe {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(answer),
                    lpszClassName: w!("TagAppenderVideo"),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: CreateSolidBrush(BACKGROUND),
                    ..Default::default()
                };
                // Does nothing if a player was there before.
                RegisterClassW(&class);
                let style = WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
                let parent = Some(HWND(parent as *mut _));
                CreateWindowExW(WS_EX_NOPARENTNOTIFY, class.lpszClassName, w!(""), style, 0, 0, 1, 1, parent, None, None, None)
                    .inspect(|window| {
                        SetWindowLongPtrW(*window, GWLP_USERDATA, Box::into_raw(Box::new(handle)) as isize);
                    })
            };
            let _ = send.send(window.map(|w| Surface(w.0 as isize)));
        })?;
        Ok(made.await??)
    }

    unsafe extern "system" fn answer(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let app = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppHandle;
        match message {
            WM_LBUTTONDOWN => {
                if let Some(app) = app.as_ref() {
                    let _ = app.emit("tap", ());
                }
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                // Two numbers of 16 bits in one.
                let at = (lparam.0 as i16, (lparam.0 >> 16) as i16);
                if let Some(app) = app.as_ref() {
                    let _ = app.emit("menu", at);
                }
                return LRESULT(0);
            }
            WM_NCDESTROY if !app.is_null() => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(app));
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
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

/// A path in the form that other programs can open.
pub fn reachable(path: &Path) -> OsString {
    match path.to_str() {
        Some(path) if cfg!(windows) => long(path).into(),
        _ => path.into(),
    }
}

/// Programs can open a path of 260 characters and more only in this form, unless Windows was set up otherwise.
fn long(path: &str) -> String {
    match path.strip_prefix(r"\\") {
        _ if path.encode_utf16().count() < 260 || path.starts_with(r"\\?\") => path.to_owned(),
        Some(share) => format!(r"\\?\UNC\{share}"),
        None => format!(r"\\?\{path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_get_the_form_that_windows_needs() {
        let deep = r"\とても長いフォルダ".repeat(30);
        assert_eq!(long(r"C:\短い\動画.mp4"), r"C:\短い\動画.mp4");
        assert_eq!(long(&format!("C:{deep}")), format!(r"\\?\C:{deep}"));
        assert_eq!(long(&format!(r"\\server\share{deep}")), format!(r"\\?\UNC\server\share{deep}"));
        assert_eq!(long(&format!(r"\\?\C:{deep}")), format!(r"\\?\C:{deep}"));
    }

    /// Runs against a real mpv when one is given: MPV=/usr/bin/mpv.
    #[test]
    fn plays_a_file_and_lets_go_of_it_with_a_real_player() {
        let Ok(mpv) = std::env::var("MPV") else { return };
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/media/old.avi");
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let playing = Arc::new(Mutex::new(Playing::default()));
            let told = Arc::new(Mutex::new(vec![]));
            let hear = told.clone();
            let tell = move |playing| hear.lock().unwrap().push(playing);
            let mut link = connect(Path::new(&mpv), None, playing.clone(), tell).await.unwrap();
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
            let png = picture(&link.commands, &link.asked, "subtitles", "png").await.unwrap();
            assert_eq!((&png[1..4], &png[18..20], &png[22..24]), (&b"PNG"[..], &[1, 64][..], &[0, 180][..]));
            assert!(picture(&link.commands, &link.asked, "nonsense", "png").await.is_err());
            assert!(link.asked.lock().unwrap().is_empty());
            // A new time counts at once, and the old one does not come back.
            told.lock().unwrap().clear();
            for time in [0.6, 1.2, 2.4, 1.0, 2.0] {
                let command = playing.lock().unwrap().go(time);
                link.commands.send(command).unwrap();
                assert_eq!(playing.lock().unwrap().time, time);
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            arrive(&playing, link.there.clone()).await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
            let times = |told: &[Playing]| told.iter().filter(|p| p.seeks == 5).map(|p| p.time).collect::<Vec<_>>();
            let times = times(&told.lock().unwrap());
            assert!(times.len() > 2 && times.iter().all(|t| (1.9..2.6).contains(t)), "{times:?}");
            // Ending does not pause. That could hit the next file, which then would not start.
            link.commands.send(json!({ "command": ["seek", 99, "absolute-percent"] })).unwrap();
            let start = Instant::now();
            while !playing.lock().unwrap().ended {
                assert!(start.elapsed() < wait, "{:?}", playing.lock().unwrap());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(!playing.lock().unwrap().paused);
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
