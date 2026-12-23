//! Serves previews to the interface under `media:`. Only files in the opened folder can be read.
//!
//! `file/<path>` is the file itself, `view/<path>` a picture of it, `quick/<path>` one that is there at once if the
//! picture takes long, and `thumb/<path>` a small one. `?screen=<width>x<height>` says how large it has to be.

use crate::state::App;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;
use std::{io, thread};
use tag_core::formats;
use tag_core::preview::{self, Picture, View};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

/// Players ask for the whole rest of a file at once. Answering in parts keeps memory use low.
const PART: u64 = 4 << 20;
const THUMB_SIZE: u32 = 360;
const THUMB_CACHE: usize = 96 << 20;

#[derive(Default)]
pub struct Media {
    queue: Mutex<Queue>,
    ready: Condvar,
    thumbs: Mutex<Cache>,
}

#[derive(Default)]
struct Queue {
    tasks: Vec<Task>,
    /// The file on screen and then the ones around it.
    wanted: Vec<PathBuf>,
    /// The pictures around are made one at a time, so that the one on screen never has to wait for them.
    preparing: bool,
}

struct Task {
    kind: Kind,
    path: PathBuf,
    answer: UriSchemeResponder,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Something to see until the picture is there. The numbers are the size of the screen in pixels.
    Quick(Size),
    /// The picture for a screen of this size, or the largest one there is.
    View(Option<Size>),
    Thumb,
}

type Size = (u32, u32);

/// Which task to do next: the file on screen, then the ones around it, then the thumbnails asked for last.
fn choose<'a>(
    tasks: impl DoubleEndedIterator<Item = (Kind, &'a Path)> + ExactSizeIterator,
    wanted: &[PathBuf],
    preparing: bool,
    only_quick: bool,
) -> Option<usize> {
    let rank = |(kind, path): (Kind, &Path)| match kind {
        Kind::Quick(_) => only_quick.then_some(0),
        _ if only_quick => None,
        Kind::View(_) => {
            let place = wanted.iter().position(|w| w == path).unwrap_or(wanted.len());
            (place == 0 || !preparing).then_some(place)
        }
        Kind::Thumb => Some(usize::MAX),
    };
    tasks.enumerate().rev().filter_map(|(at, task)| Some((rank(task)?, at))).min_by_key(|(rank, _)| *rank).map(|(_, at)| at)
}

impl Queue {
    fn next(&mut self, only_quick: bool) -> Option<Task> {
        let tasks = self.tasks.iter().map(|t| (t.kind, t.path.as_path()));
        let at = choose(tasks, &self.wanted, self.preparing, only_quick)?;
        Some(self.tasks.remove(at))
    }
}

type Key = (PathBuf, u64, Option<SystemTime>);

/// The thumbnails used last, up to a fixed amount of memory.
#[derive(Default)]
struct Cache {
    pictures: HashMap<Key, Arc<Picture>>,
    order: VecDeque<Key>,
    bytes: usize,
}

impl Cache {
    fn add(&mut self, key: Key, picture: Arc<Picture>) {
        self.bytes += picture.bytes.len();
        if self.pictures.insert(key.clone(), picture).is_none() {
            self.order.push_back(key);
        }
        while self.bytes > THUMB_CACHE {
            let Some(old) = self.order.pop_front().and_then(|k| self.pictures.remove(&k)) else { break };
            self.bytes -= old.bytes.len();
        }
    }
}

impl Media {
    pub fn start() -> Arc<Self> {
        let media = Arc::new(Media::default());
        let workers = thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
        for number in 0..=workers {
            let media = media.clone();
            // One is kept free for what has to be there at once.
            thread::spawn(move || media.work(number == 0));
        }
        media
    }

    fn work(&self, quick: bool) {
        loop {
            let mut queue = self.queue.lock().unwrap();
            let task = loop {
                match queue.next(quick) {
                    Some(task) => break task,
                    None => queue = self.ready.wait(queue).unwrap(),
                }
            };
            let early = matches!(task.kind, Kind::View(_)) && queue.wanted.first() != Some(&task.path);
            queue.preparing |= early;
            drop(queue);
            task.answer.respond(
                self.picture(task.kind, &task.path)
                    .unwrap_or_else(|e| refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("{e:#}"))),
            );
            if early {
                self.queue.lock().unwrap().preparing = false;
                self.ready.notify_all();
            }
        }
    }

    /// Says which file is on screen and which ones may be next. Work for others that has not begun is dropped.
    pub fn expect(&self, wanted: Vec<PathBuf>) {
        let mut queue = self.queue.lock().unwrap();
        let (keep, dropped): (Vec<_>, Vec<_>) =
            std::mem::take(&mut queue.tasks).into_iter().partition(|t| t.kind == Kind::Thumb || wanted.contains(&t.path));
        queue.tasks = keep;
        queue.wanted = wanted;
        drop(queue);
        // The file on screen may be one that waited to be prepared.
        self.ready.notify_all();
        for task in dropped {
            task.answer.respond(refuse(StatusCode::GONE, "This picture is no longer needed."));
        }
    }

    fn picture(&self, kind: Kind, path: &Path) -> anyhow::Result<Response<Vec<u8>>> {
        Ok(match kind {
            Kind::View(screen) => show(preview::view(path, screen)?),
            Kind::Quick(screen) => match preview::quick(path, screen, self.known(path).ok().and_then(|(_, p)| p).as_deref()) {
                Some(view) => show(view),
                None => reply(StatusCode::NO_CONTENT).body(vec![]).unwrap(),
            },
            Kind::Thumb => {
                let (key, known) = self.known(path)?;
                let picture = match known {
                    Some(picture) => picture,
                    None => {
                        let picture = Arc::new(preview::thumbnail(path, THUMB_SIZE)?);
                        self.thumbs.lock().unwrap().add(key, picture.clone());
                        picture
                    }
                };
                reply(StatusCode::OK).header(header::CONTENT_TYPE, picture.mime).body(picture.bytes.clone()).unwrap()
            }
        })
    }

    fn known(&self, path: &Path) -> io::Result<(Key, Option<Arc<Picture>>)> {
        let about = path.metadata()?;
        let key = (path.to_owned(), about.len(), about.modified().ok());
        let found = self.thumbs.lock().unwrap().pictures.get(&key).cloned();
        Ok((key, found))
    }
}

/// Pixels are sent as they are, with their size and that of the whole picture beside them.
fn show(view: View) -> Response<Vec<u8>> {
    match view {
        View::File(picture) => reply(StatusCode::OK).header(header::CONTENT_TYPE, picture.mime).body(picture.bytes),
        View::Pixels { image, whole } => reply(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header("X-Size", format!("{},{}", image.width(), image.height()))
            .header("X-Whole", format!("{},{}", whole.0, whole.1))
            .body(image.into_raw()),
    }
    .unwrap()
}

pub fn answer<R: Runtime>(context: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, answer: UriSchemeResponder) {
    let app = context.app_handle();
    let uri = percent_encoding::percent_decode_str(request.uri().path().trim_start_matches('/')).decode_utf8_lossy().into_owned();
    let Some((kind, path)) = uri.split_once('/') else {
        return answer.respond(refuse(StatusCode::BAD_REQUEST, "unknown request"));
    };
    let path = PathBuf::from(path);
    let Some(state) = app.try_state::<App>().filter(|a| a.view().library.find(&path).is_some()) else {
        return answer.respond(refuse(StatusCode::NOT_FOUND, "This file is no longer in the list."));
    };
    let screen = request.uri().query().and_then(|q| {
        let (w, h) = q.strip_prefix("screen=")?.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let kind = match kind {
        "file" => {
            let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned);
            thread::spawn(move || {
                answer.respond(file(&path, range.as_deref()).unwrap_or_else(|e| refuse(StatusCode::NOT_FOUND, &e.to_string())))
            });
            return;
        }
        "view" => Kind::View(screen),
        "quick" => Kind::Quick(screen.unwrap_or_default()),
        "thumb" => Kind::Thumb,
        _ => return answer.respond(refuse(StatusCode::BAD_REQUEST, "unknown request")),
    };
    state.media.queue.lock().unwrap().tasks.push(Task { kind, path, answer });
    // Not every worker takes every task.
    state.media.ready.notify_all();
}

fn file(path: &Path, range: Option<&str>) -> io::Result<Response<Vec<u8>>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let extension = path.extension().unwrap_or_default().as_encoded_bytes();
    let response =
        reply(StatusCode::OK).header(header::CONTENT_TYPE, formats::mime(extension)).header(header::ACCEPT_RANGES, "bytes");
    let Some((start, end)) = range.and_then(|r| parse_range(r, len)) else {
        let mut bytes = Vec::with_capacity(len as usize);
        file.read_to_end(&mut bytes)?;
        return Ok(response.body(bytes).unwrap());
    };
    let end = end.min(start + PART);
    let mut bytes = Vec::with_capacity((end - start) as usize);
    file.seek(SeekFrom::Start(start))?;
    file.take(end - start).read_to_end(&mut bytes)?;
    let range = format!("bytes {start}-{}/{len}", (start + bytes.len() as u64).saturating_sub(1));
    Ok(response.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, range).body(bytes).unwrap())
}

/// Turns `bytes=a-b` into the part to send, or `None` for anything that needs the whole file.
pub fn parse_range(range: &str, len: u64) -> Option<(u64, u64)> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = match (from.parse::<u64>().ok(), to.parse::<u64>().ok()) {
        (Some(from), to) => (from, to.map_or(len, |t| t.saturating_add(1)).min(len)),
        (None, Some(last)) => (len.saturating_sub(last), len),
        _ => return None,
    };
    (start < end).then_some((start, end))
}

fn reply(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "Content-Range, Content-Length, Accept-Ranges, X-Size, X-Whole")
        // Files change on disk, so the web view must not keep old copies.
        .header(header::CACHE_CONTROL, "no-store")
        // An SVG opened from the folder must not be able to run anything.
        .header(header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; img-src data:")
        .header("X-Content-Type-Options", "nosniff")
}

fn refuse(status: StatusCode, why: &str) -> Response<Vec<u8>> {
    reply(status).header(header::CONTENT_TYPE, "text/plain; charset=utf-8").body(why.as_bytes().to_vec()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 100)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 20)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 100)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("lines=1-2", 100), None);
    }

    #[test]
    fn the_file_on_screen_comes_first() {
        let [a, b, c] = ["a", "b", "c"].map(PathBuf::from);
        let tasks =
            [(Kind::View(None), &a), (Kind::View(None), &b), (Kind::Thumb, &a), (Kind::Thumb, &c), (Kind::Quick((1, 1)), &c)];
        let next = |wanted: &[&PathBuf], preparing, only_quick| {
            let wanted: Vec<_> = wanted.iter().copied().cloned().collect();
            choose(tasks.iter().map(|(kind, path)| (*kind, path.as_path())), &wanted, preparing, only_quick)
        };
        assert_eq!(next(&[&b, &a], false, false), Some(1));
        assert_eq!(next(&[&c, &a, &b], false, false), Some(0), "the next file before the one after it");
        assert_eq!(next(&[&c, &a, &b], true, false), Some(3), "one at a time, and the latest thumbnail meanwhile");
        assert_eq!(next(&[&b], true, false), Some(1), "the file on screen does not wait");
        assert_eq!(next(&[&c], false, true), Some(4));
        assert_eq!(choose([].into_iter(), &[], false, false), None);
    }

    #[test]
    fn the_cache_forgets_the_oldest_pictures_first() {
        let mut cache = Cache::default();
        let key = |n: u64| (PathBuf::new(), n, None);
        for n in 0..5 {
            cache.add(key(n), Arc::new(Picture { mime: "", bytes: vec![0; THUMB_CACHE / 4] }));
        }
        assert!(cache.bytes <= THUMB_CACHE && !cache.pictures.contains_key(&key(0)) && cache.pictures.contains_key(&key(4)));
    }
}
