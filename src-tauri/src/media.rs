//! Serves previews to the interface under `media:`. Only files in the opened folder can be read.
//!
//! `file/<path>` is the file itself and `thumb/<path>` a small picture of it. `view/<path>?screen=<width>,<height>` is
//! the picture for a screen of this size, and `quick/<path>?screen=...` one that is there at once if that takes long.
//! `part/<path>?area=<x>,<y>,<width>,<height>` has every pixel of a part.
//!
//! `layers/<path>?looks=<width>,<height>,<look>...` is drawn from the layers of a Photoshop file for a place on the
//! screen of this size. There is a number from 0, for hidden, to 255 for each layer. They can also follow the area of a
//! part. `layer/<path>?at=<width>,<height>,<number>,<side>` is a little picture of one layer.

use crate::state::App;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;
use std::{io, thread};
use tag_core::formats;
use tag_core::preview::layers::{Area, Layers, Look, OnScreen};
use tag_core::preview::{self, Picture, View, Whole};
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
    /// The part of the list that is on screen, with the place of each file in the order to make thumbnails.
    listed: HashMap<PathBuf, usize>,
    /// What is being done of the work that is done one at a time.
    busy: Busy,
    /// The picture that is looked at closely.
    close: Option<(Key, Arc<Whole>)>,
    /// The layers of the file on screen.
    layers: Option<(PathBuf, Arc<OnScreen>)>,
}

#[derive(Clone, Copy, Default)]
struct Busy {
    /// Pictures around the one on screen, so that it never has to wait for them.
    preparing: bool,
    /// Parts of a picture and its layers, because they share the work of opening it.
    parts: bool,
}

struct Task {
    kind: Kind,
    path: PathBuf,
    answer: UriSchemeResponder,
}

#[derive(Clone, PartialEq)]
enum Kind {
    /// Something to see until the picture is there. The numbers are the size of the screen in pixels.
    Quick(Size),
    /// The picture for a screen of this size.
    View(Size),
    /// Every pixel of a part, from here on and of this size. It is drawn from the layers if there are looks for them.
    Part(Size, Size, Vec<Look>),
    /// Drawn from the layers for a screen of this size.
    Layers(Size, Vec<Look>),
    /// One layer on a screen of this size, in a square with this side.
    Layer(Size, usize, u32),
    Thumb,
}

impl Kind {
    fn is_part(&self) -> bool {
        matches!(self, Kind::Part(..) | Kind::Layers(..) | Kind::Layer(..))
    }
}

type Size = (u32, u32);

/// Which task to do next: the file on screen, then the ones around it, then the thumbnails in the order of the list.
fn choose<'a>(
    tasks: impl DoubleEndedIterator<Item = (&'a Kind, &'a Path)> + ExactSizeIterator,
    wanted: &[PathBuf],
    listed: &HashMap<PathBuf, usize>,
    busy: Busy,
    only_quick: bool,
) -> Option<usize> {
    let rank = |(kind, path): (&Kind, &Path)| match kind {
        Kind::Quick(_) => only_quick.then_some(0),
        _ if only_quick => None,
        Kind::View(_) => {
            let place = wanted.iter().position(|w| w == path).unwrap_or(wanted.len());
            (place == 0 || !busy.preparing).then_some(place)
        }
        _ if kind.is_part() && busy.parts => None,
        Kind::Part(..) | Kind::Layers(..) => Some(0),
        // The list of layers begins with the last one.
        Kind::Layer(_, at, _) => Some((usize::MAX / 2).saturating_sub(*at + 1)),
        Kind::Thumb => Some(listed.get(path).map_or(usize::MAX, |place| usize::MAX / 2 + place)),
    };
    tasks.enumerate().rev().filter_map(|(at, task)| Some((rank(task)?, at))).min_by_key(|(rank, _)| *rank).map(|(_, at)| at)
}

impl Queue {
    fn next(&mut self, only_quick: bool) -> Option<Task> {
        let tasks = self.tasks.iter().map(|t| (&t.kind, t.path.as_path()));
        let at = choose(tasks, &self.wanted, &self.listed, self.busy, only_quick)?;
        Some(self.tasks.remove(at))
    }

    /// Takes out the tasks that are no longer needed, to be refused once the queue is free again.
    fn drop_unless(&mut self, needed: impl Fn(&Task) -> bool) -> Dropped {
        let (needed, dropped) = std::mem::take(&mut self.tasks).into_iter().partition(needed);
        self.tasks = needed;
        Dropped(dropped)
    }
}

#[must_use]
struct Dropped(Vec<Task>);

impl Dropped {
    fn refuse(self) {
        for task in self.0 {
            task.answer.respond(refuse(StatusCode::GONE, "This picture is no longer needed."));
        }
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
            let part = task.kind.is_part();
            queue.busy.preparing |= early;
            queue.busy.parts |= part;
            drop(queue);
            task.answer.respond(
                self.picture(&task.kind, &task.path)
                    .unwrap_or_else(|e| refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("{e:#}"))),
            );
            if early || part {
                let mut queue = self.queue.lock().unwrap();
                queue.busy.preparing &= !early;
                queue.busy.parts &= !part;
                self.ready.notify_all();
            }
        }
    }

    /// Says which file is on screen and which ones may be next. Work for others that has not begun is dropped.
    pub fn expect(&self, wanted: Vec<PathBuf>) {
        let mut queue = self.queue.lock().unwrap();
        let on_screen = |path: &PathBuf| wanted.first() == Some(path);
        let dropped = queue.drop_unless(|t| match t.kind {
            Kind::Thumb => true,
            // Nobody looks at parts and layers of the files around it.
            _ if t.kind.is_part() => on_screen(&t.path),
            _ => wanted.contains(&t.path),
        });
        // It takes a lot of memory.
        let closed = queue.close.take_if(|(key, _)| !on_screen(&key.0));
        let layers = queue.layers.take_if(|(path, _)| !on_screen(path));
        queue.wanted = wanted;
        drop(queue);
        drop((closed, layers));
        // The file on screen may be one that waited to be prepared.
        self.ready.notify_all();
        dropped.refuse();
    }

    /// Says which files the list shows, in the order in which their thumbnails are needed.
    pub fn list(&self, files: impl Iterator<Item = PathBuf>) {
        let listed = files.enumerate().map(|(place, path)| (path, place)).collect();
        self.queue.lock().unwrap().listed = listed;
    }

    /// Says which folder is open now. Nothing is made for files elsewhere any more.
    pub fn enter(&self, folder: Option<&Path>) {
        let dropped = self.queue.lock().unwrap().drop_unless(|t| folder.is_some_and(|f| t.path.starts_with(f)));
        dropped.refuse();
    }

    fn picture(&self, kind: &Kind, path: &Path) -> anyhow::Result<Response<Vec<u8>>> {
        Ok(match kind {
            Kind::View(screen) => show(preview::view(path, *screen)?),
            Kind::Quick(screen) => match preview::quick(path, *screen, self.known(path).ok().and_then(|(_, p)| p).as_deref()) {
                Some(view) => show(view),
                None => reply(StatusCode::NO_CONTENT).body(vec![]).unwrap(),
            },
            Kind::Part(at, size, looks) => {
                let image = if looks.is_empty() {
                    self.whole(path)?.part(*at, *size)?
                } else {
                    let side = |from: u32, size: u32| from.saturating_add(size).min(i32::MAX as u32) as i32;
                    let area =
                        Area { left: side(at.0, 0), top: side(at.1, 0), right: side(at.0, size.0), bottom: side(at.1, size.1) };
                    self.layers(path, None)?.all.draw(looks, area)?
                };
                show(View::Pixels { whole: image.dimensions(), image })
            }
            Kind::Layers(screen, looks) => {
                let layers = self.layers(path, Some(*screen))?;
                layers.prepare(looks, &|| self.is_on_screen(path))?;
                show(View::Pixels { image: layers.draw(looks)?, whole: layers.all.size })
            }
            Kind::Layer(screen, at, side) => match self.layers(path, Some(*screen))?.little(*at, (*side, *side))? {
                Some(image) => show(View::Pixels { whole: image.dimensions(), image }),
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

    /// Every pixel of a picture, kept for as long as it is on screen.
    pub fn whole(&self, path: &Path) -> anyhow::Result<Arc<Whole>> {
        // Another program may have changed it since.
        let key = key(path)?;
        if let Some((_, whole)) = self.queue.lock().unwrap().close.as_ref().filter(|(k, _)| *k == key) {
            return Ok(whole.clone());
        }
        let whole = Arc::new(preview::whole(path)?);
        let mut queue = self.queue.lock().unwrap();
        if queue.wanted.first().is_some_and(|w| w == path) {
            queue.close = Some((key, whole.clone()));
        }
        Ok(whole)
    }

    fn is_on_screen(&self, path: &Path) -> bool {
        self.queue.lock().unwrap().wanted.first().is_some_and(|w| w == path)
    }

    /// The layers of a Photoshop file, kept for as long as it is on screen. `screen` is how large it is seen.
    pub fn layers(&self, path: &Path, screen: Option<Size>) -> anyhow::Result<Arc<OnScreen>> {
        let known = self.queue.lock().unwrap().layers.as_ref().filter(|(p, _)| p == path).map(|(_, l)| l.clone());
        if let Some(known) = known.filter(|k| screen.is_none_or(|s| k.is_enough_for(s)) && k.all.is_current()) {
            return Ok(known);
        }
        let layers = Arc::new(OnScreen::new(Layers::open(path)?, screen.unwrap_or((1, 1))));
        let mut queue = self.queue.lock().unwrap();
        if queue.wanted.first().is_some_and(|w| w == path) {
            queue.layers = Some((path.to_owned(), layers.clone()));
        }
        Ok(layers)
    }

    fn known(&self, path: &Path) -> io::Result<(Key, Option<Arc<Picture>>)> {
        let key = key(path)?;
        let found = self.thumbs.lock().unwrap().pictures.get(&key).cloned();
        Ok((key, found))
    }
}

fn key(path: &Path) -> io::Result<Key> {
    let about = path.metadata()?;
    Ok((path.to_owned(), about.len(), about.modified().ok()))
}

/// Pixels are sent as they are, with their size and that of the whole picture beside them.
fn show(view: View) -> Response<Vec<u8>> {
    match view {
        View::File(picture) => reply(StatusCode::OK).header(header::CONTENT_TYPE, picture.mime).body(picture.bytes),
        View::Moving { mime, bytes } => {
            reply(StatusCode::OK).header(header::CONTENT_TYPE, mime).header("X-Moving", bytes).body(vec![])
        }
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
    let query = request.uri().query().and_then(|q| q.split_once('=')).map_or("", |(_, numbers)| numbers);
    let numbers: Vec<u32> = query.split(',').filter_map(|n| n.parse().ok()).collect();
    let looks = |numbers: &[u32]| numbers.iter().map(|n| Look::from((*n).min(255) as u8)).collect();
    let kind = match (kind, numbers.as_slice()) {
        ("file", _) => {
            let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned);
            thread::spawn(move || {
                answer.respond(file(&path, range.as_deref()).unwrap_or_else(|e| refuse(StatusCode::NOT_FOUND, &e.to_string())))
            });
            return;
        }
        ("view", &[w, h]) => Kind::View((w, h)),
        ("quick", &[w, h]) => Kind::Quick((w, h)),
        ("part", &[x, y, w, h, ref rest @ ..]) => Kind::Part((x, y), (w, h), looks(rest)),
        ("layers", &[w, h, ref rest @ ..]) => Kind::Layers((w, h), looks(rest)),
        ("layer", &[w, h, at, side]) => Kind::Layer((w, h), at as usize, side.clamp(1, 512)),
        ("thumb", _) => Kind::Thumb,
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
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "Content-Range, Content-Length, Accept-Ranges, X-Moving, X-Size, X-Whole")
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
        let view = Kind::View((1, 1));
        let tasks = [(view.clone(), &a), (view, &b), (Kind::Thumb, &a), (Kind::Thumb, &c), (Kind::Quick((1, 1)), &c)];
        let next = |wanted: &[&PathBuf], preparing, only_quick| {
            let wanted: Vec<_> = wanted.iter().copied().cloned().collect();
            let busy = Busy { preparing, parts: false };
            choose(tasks.iter().map(|(kind, path)| (kind, path.as_path())), &wanted, &HashMap::new(), busy, only_quick)
        };
        assert_eq!(next(&[&b, &a], false, false), Some(1));
        assert_eq!(next(&[&c, &a, &b], false, false), Some(0), "the next file before the one after it");
        assert_eq!(next(&[&c, &a, &b], true, false), Some(3), "one at a time, and the latest thumbnail meanwhile");
        assert_eq!(next(&[&b], true, false), Some(1), "the file on screen does not wait");
        assert_eq!(next(&[&c], false, true), Some(4));
        assert_eq!(choose([].into_iter(), &[], &HashMap::new(), Busy::default(), false), None);

        let part = Kind::Part((0, 0), (1, 1), vec![]);
        let layer = |at| Kind::Layer((1, 1), at, 1);
        let next = |tasks: &[Kind], parts| {
            choose(tasks.iter().map(|k| (k, a.as_path())), &[], &HashMap::new(), Busy { parts, preparing: false }, false)
        };
        let parts = [part.clone(), Kind::Thumb, part.clone()];
        assert_eq!(next(&parts, false), Some(2), "the part asked for last");
        assert_eq!(next(&parts, true), Some(1));
        let layers = [layer(0), layer(2), layer(1), Kind::Thumb];
        assert_eq!(next(&layers, false), Some(1), "from the top of the list to its end");
        assert_eq!(next(&layers, true), Some(3));
        assert_eq!(next(&[layer(2), Kind::Layers((1, 1), vec![])], false), Some(1), "what was changed shows first");
    }

    #[test]
    fn a_picture_that_was_changed_is_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("絵.png");
        let media = Media::default();
        media.expect(vec![path.clone()]);
        let size = |width| {
            image::RgbImage::new(width, 1).save(&path).unwrap();
            media.whole(&path).unwrap().size()
        };
        assert_eq!([size(2), size(300)], [(2, 1), (300, 1)]);
        assert!(Arc::ptr_eq(&media.whole(&path).unwrap(), &media.whole(&path).unwrap()), "otherwise it is kept");
    }

    #[test]
    fn thumbnails_follow_the_order_of_the_list() {
        let files = ["a", "b", "c", "d"].map(PathBuf::from);
        let next = |listed: &[usize]| {
            let listed = listed.iter().enumerate().map(|(place, file)| (files[*file].clone(), place)).collect();
            choose(files.iter().map(|f| (&Kind::Thumb, f.as_path())), &[], &listed, Busy::default(), false)
        };
        assert_eq!(next(&[0, 1, 2]), Some(0));
        assert_eq!(next(&[2, 3, 1]), Some(2), "what is on screen comes before what is above it");
        assert_eq!(next(&[]), Some(3), "the latest");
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
