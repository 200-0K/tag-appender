//! Serves previews to the interface under `media:`. Only files in the opened folder can be read.
//!
//! `file/<path>` is the file itself, `view/<path>` a picture made from it, `thumb/<path>` a small one.

use crate::state::App;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;
use std::{io, thread};
use tag_core::formats;
use tag_core::preview::{self, Picture};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

/// Players ask for the whole rest of a file at once. Answering in parts keeps memory use low.
const PART: u64 = 4 << 20;
const THUMB_SIZE: u32 = 360;
const THUMB_CACHE: usize = 96 << 20;

#[derive(Default)]
pub struct Media {
    queue: Mutex<Vec<Task>>,
    ready: Condvar,
    thumbs: Mutex<Cache>,
}

struct Task {
    kind: Kind,
    path: PathBuf,
    answer: UriSchemeResponder,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    View,
    Thumb,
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
        for _ in 0..workers {
            let media = media.clone();
            thread::spawn(move || loop {
                let mut queue = media.queue.lock().unwrap();
                let task = loop {
                    // The file being looked at comes first, then the thumbnails asked for last.
                    match queue.iter().rposition(|t| t.kind == Kind::View).or(queue.len().checked_sub(1)) {
                        Some(at) => break queue.remove(at),
                        None => queue = media.ready.wait(queue).unwrap(),
                    }
                };
                drop(queue);
                task.answer.respond(match media.picture(task.kind, &task.path) {
                    Ok(p) => reply(StatusCode::OK).header(header::CONTENT_TYPE, p.mime).body(p.bytes.clone()).unwrap(),
                    Err(e) => refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("{e:#}")),
                });
            });
        }
        media
    }

    fn picture(&self, kind: Kind, path: &Path) -> anyhow::Result<Arc<Picture>> {
        if kind == Kind::View {
            return preview::view(path).map(Arc::new);
        }
        let about = path.metadata()?;
        let key = (path.to_owned(), about.len(), about.modified().ok());
        if let Some(found) = self.thumbs.lock().unwrap().pictures.get(&key) {
            return Ok(found.clone());
        }
        let picture = Arc::new(preview::thumbnail(path, THUMB_SIZE)?);
        self.thumbs.lock().unwrap().add(key, picture.clone());
        Ok(picture)
    }
}

pub fn answer<R: Runtime>(context: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, answer: UriSchemeResponder) {
    let app = context.app_handle();
    let uri = percent_encoding::percent_decode_str(request.uri().path().trim_start_matches('/')).decode_utf8_lossy().into_owned();
    let Some((kind, path)) = uri.split_once('/') else {
        return answer.respond(refuse(StatusCode::BAD_REQUEST, "unknown request"));
    };
    let path = PathBuf::from(path);
    let listed = app.try_state::<App>().is_some_and(|a| a.view().library.find(&path).is_some());
    if !listed {
        return answer.respond(refuse(StatusCode::NOT_FOUND, "This file is no longer in the list."));
    }
    let kind = match kind {
        "file" => {
            let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned);
            thread::spawn(move || {
                answer.respond(file(&path, range.as_deref()).unwrap_or_else(|e| refuse(StatusCode::NOT_FOUND, &e.to_string())))
            });
            return;
        }
        "view" => Kind::View,
        "thumb" => Kind::Thumb,
        _ => return answer.respond(refuse(StatusCode::BAD_REQUEST, "unknown request")),
    };
    let media = app.state::<Arc<Media>>();
    media.queue.lock().unwrap().push(Task { kind, path, answer });
    media.ready.notify_one();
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
    let mut bytes = Vec::with_capacity((end - start) as usize);
    file.seek(SeekFrom::Start(start))?;
    file.take(end - start).read_to_end(&mut bytes)?;
    let range = format!("bytes {start}-{}/{len}", start + bytes.len() as u64 - 1);
    Ok(response.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, range).body(bytes).unwrap())
}

/// Turns `bytes=a-b` into the part to send, or `None` for anything that needs the whole file.
fn parse_range(range: &str, len: u64) -> Option<(u64, u64)> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = match (from.parse::<u64>().ok(), to.parse::<u64>().ok()) {
        (Some(from), to) => (from, to.map_or(len, |t| t.saturating_add(1)).min(len)),
        (None, Some(last)) => (len.saturating_sub(last), len),
        _ => return None,
    };
    (start < end).then(|| (start, end.min(start + PART)))
}

fn reply(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "Content-Range, Content-Length, Accept-Ranges")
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
        assert_eq!(parse_range("bytes=0-", PART * 3), Some((0, PART)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 20)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 100)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("lines=1-2", 100), None);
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
