//! How loud the sound of a file is over time, for the timeline.

use crate::clip::{command, Task};
use crate::player::reachable;
use anyhow::{bail, Context, Result};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

/// The timeline is hardly ever wide enough for more.
const COUNT: usize = 256;
/// Samples for each second, which is enough to see where it is loud.
const RATE: f64 = 8000.0;
/// Files that are longer or larger than this are only listened to here and there, for so many seconds each time.
const LONG: f64 = 600.0;
const LARGE: u64 = 200 << 20;
const PART: f64 = 0.2;
/// How much of such a part does not count. Some formats only give silence for a moment after a jump.
const START: f64 = 0.5;
/// Fills what is missing with silence, so that every sample is at its time.
const IN_PLACE: &str = "--af=lavfi=[aresample=async=1:min_hard_comp=0.01:first_pts=0]";

/// One file at a time is listened to.
#[derive(Default)]
pub struct Waves(Mutex<Option<Listening>>);

struct Listening {
    path: PathBuf,
    task: Task,
}

/// Files for mpv, which are removed in the end.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Waves {
    /// Lets go of a file.
    pub fn stop(&self, mut fits: impl FnMut(&Path) -> bool) {
        let mut now = self.0.lock().unwrap();
        if now.as_ref().is_some_and(|l| fits(&l.path)) {
            *now = None;
        }
    }

    /// Tells how loud each part is, from 0 to 255, and tells it again as it hears more. Ends early when another file is
    /// wanted.
    pub fn listen(&self, mpv: &Path, path: &Path, duration: f64, tell: impl Fn(Vec<u8>)) -> Result<()> {
        // The parts of a short file would be all of it.
        let is_short = duration <= COUNT as f64 * PART;
        let all = is_short || (duration <= LONG && path.metadata()?.len() <= LARGE);
        if !self.hear(mpv, path, duration, all, false, &tell)? {
            // In some MKV files, mpv does not find its way without the picture.
            self.hear(mpv, path, duration, all, true, &tell)?;
        }
        Ok(())
    }

    /// Returns whether it got ahead.
    fn hear(
        &self,
        mpv: &Path,
        path: &Path,
        duration: f64,
        all: bool,
        with_picture: bool,
        tell: &impl Fn(Vec<u8>),
    ) -> Result<bool> {
        let name = format!("tag-appender-{}-{:?}", std::process::id(), Instant::now());
        let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        let sound = Temporary(std::env::temp_dir().join(format!("{name}.pcm")));
        let list = Temporary(std::env::temp_dir().join(format!("{name}.edl")));
        File::create(&sound.0)?;
        if !all {
            fs::write(&list.0, parts(&reachable(path).to_string_lossy(), duration))?;
        }
        let mut command = command(mpv);
        command.args(["--no-terminal", "--vo=null", "--ao=pcm", "--ao-pcm-waveheader=no", "--untimed"]);
        command.args([IN_PLACE, "--audio-format=s16", "--audio-channels=mono"]).arg(format!("--audio-samplerate={RATE}"));
        let mut to = std::ffi::OsString::from("--ao-pcm-file=");
        to.push(&sound.0);
        command.arg(to);
        if with_picture {
            command.args(["--audio-display=no", "--vd-lavc-skipframe=nonkey", "--hwdec=auto-copy"]);
            // Otherwise, the sound before the first picture is left out, and everything after it moves.
            command.arg("--initial-audio-sync=no");
        } else {
            command.arg("--no-video");
        }
        command.arg("--").arg(if all { reachable(path) } else { list.0.clone().into_os_string() });

        let started = Instant::now();
        let id = {
            let mut now = self.0.lock().unwrap();
            // The one before ends first.
            *now = None;
            let task = Task::start(&mut command)?;
            let id = task.process.id();
            *now = Some(Listening { path: path.to_owned(), task });
            id
        };
        let (part, start) = if all { (duration / COUNT as f64, 0.0) } else { (PART, START) };
        let mut heard = Heard { part, start, ..Default::default() };
        let mut from = File::open(&sound.0).context("The sound is gone")?;
        loop {
            thread::sleep(Duration::from_millis(50));
            let ended = {
                let mut now = self.0.lock().unwrap();
                let Some(listening) = now.as_mut().filter(|l| l.task.process.id() == id) else {
                    bail!("Another file is wanted.")
                };
                let ended = listening.task.process.try_wait()?.is_some();
                if ended {
                    *now = None;
                }
                ended
            };
            let mut news = vec![];
            from.read_to_end(&mut news)?;
            if !news.is_empty() {
                heard.more(&news);
                tell(heard.levels());
            }
            if ended {
                return Ok(true);
            }
            let is_stuck = started.elapsed() > Duration::from_millis(1500) && heard.samples < (2.0 * part * RATE) as usize;
            if is_stuck && !all && !with_picture {
                self.stop(|p| p == path);
                return Ok(false);
            }
        }
    }
}

/// A list of short parts from all over a file, which mpv plays like one file.
fn parts(path: &str, duration: f64) -> String {
    let mut list = String::from("# mpv EDL v0\n");
    for at in 0..COUNT {
        let start = duration * (at as f64 + 0.5) / COUNT as f64 - PART / 2.0;
        list += &format!("%{}%{path},start={start:.4},length={PART}\n", path.len());
    }
    list
}

#[derive(Default)]
struct Heard {
    /// How many seconds belong together.
    part: f64,
    /// How much of them does not count.
    start: f64,
    samples: usize,
    /// The sum of the squares and how many samples that are.
    sums: Vec<(f64, u32)>,
    /// Half a sample from the last time.
    rest: Option<u8>,
}

impl Heard {
    fn more(&mut self, bytes: &[u8]) {
        let mut bytes = self.rest.take().into_iter().chain(bytes.iter().copied());
        while let Some(low) = bytes.next() {
            let Some(high) = bytes.next() else {
                self.rest = Some(low);
                break;
            };
            let time = self.samples as f64 / RATE / self.part;
            let at = time as usize;
            self.samples += 1;
            // Some files are longer than they say.
            if at >= COUNT || time.fract() < self.start {
                continue;
            }
            if at >= self.sums.len() {
                self.sums.resize(at + 1, (0.0, 0));
            }
            let value = f64::from(i16::from_le_bytes([low, high])) / 32768.0;
            self.sums[at].0 += value * value;
            self.sums[at].1 += 1;
        }
    }

    /// The root makes quiet sounds visible beside loud ones.
    fn levels(&self) -> Vec<u8> {
        let level = |&(sum, count): &(f64, u32)| (sum / f64::from(count.max(1))).sqrt().sqrt();
        self.sums.iter().map(|sum| (level(sum) * 255.0).round() as u8).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_what_is_loud() {
        let mut heard = Heard { part: 1.0 / RATE * 100.0, ..Default::default() };
        let quiet = [0i16; 100].iter().flat_map(|v| v.to_le_bytes());
        let loud = [32767i16, -32768].repeat(50).into_iter().flat_map(|v| v.to_le_bytes());
        let bytes: Vec<u8> = quiet.chain(loud).collect();
        // It arrives in pieces that can end anywhere.
        bytes.chunks(77).for_each(|c| heard.more(c));
        assert_eq!(heard.levels(), [0, 255]);
    }

    #[test]
    fn the_start_after_a_jump_does_not_count() {
        let mut heard = Heard { part: 100.0 / RATE, start: 0.5, ..Default::default() };
        let part = [[0i16; 50], [32767; 50]].concat().into_iter().flat_map(|v| v.to_le_bytes());
        heard.more(&part.clone().chain(part).collect::<Vec<u8>>());
        assert_eq!(heard.levels(), [255, 255]);
    }

    /// Runs against a real mpv when one is given: MPV=/usr/bin/mpv.
    #[test]
    fn listens_with_a_real_player() {
        let Some(mpv) = std::env::var_os("MPV").map(PathBuf::from) else { return };
        let folder = tempfile::tempdir().unwrap();
        // Silent, loud, silent, loud, and so on, for four seconds each.
        let sound: Vec<u8> = (0..512_000i32)
            .map(|at| if at / 32_000 % 2 == 1 && at % 20 < 10 { 20_000 } else { 0i16 })
            .flat_map(i16::to_le_bytes)
            .collect();
        let path = folder.path().join("音 ملف, 1;%.wav");
        let numbers = [16u32, 1 | 1 << 16, 8000, 16_000, 2 | 16 << 16].map(u32::to_le_bytes).concat();
        let length = (sound.len() as u32).to_le_bytes();
        let riff = (sound.len() as u32 + 36).to_le_bytes();
        fs::write(&path, [&b"RIFF"[..], &riff, b"WAVEfmt ", &numbers, b"data", &length, &sound].concat()).unwrap();
        let waves = Waves::default();
        let last = Mutex::new(vec![]);
        let tell = |levels| *last.lock().unwrap() = levels;
        let is_loud = || {
            let levels = last.lock().unwrap();
            assert!(levels.len().abs_diff(COUNT) < 4, "{}", levels.len());
            (0..16).map(|at| levels[at * 16 + 8] > 100).collect::<Vec<bool>>()
        };
        for (all, with_picture) in [(true, false), (false, false), (false, true)] {
            assert!(waves.hear(&mpv, &path, 64.0, all, with_picture, &tell).unwrap());
            assert_eq!(is_loud(), [false, true].repeat(8), "{all} {with_picture}");
        }
        // In the video, it is a second each.
        let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/media/colours.webm");
        waves.listen(&mpv, &video, 4.0, tell).unwrap();
        assert_eq!(is_loud(), [[false; 4], [true; 4]].concat().repeat(2));
        assert!(waves.0.lock().unwrap().is_none());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_parts_are_spread_over_the_file() {
        let list = parts("/動画, 1;%.mkv", 2560.0);
        let lines: Vec<&str> = list.lines().collect();
        assert_eq!(lines.len(), COUNT + 1);
        assert_eq!(lines[1], "%16%/動画, 1;%.mkv,start=4.9000,length=0.2");
        assert_eq!(lines[256], "%16%/動画, 1;%.mkv,start=2554.9000,length=0.2");
    }
}
