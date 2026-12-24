//! Makes new files from parts of video and sound. This is done by a mpv of its own, which writes instead of playing.
//! Only the MP3 is made here.

use crate::player::reachable;
use anyhow::{anyhow, bail, ensure, Context, Result};
use mp3lame_encoder::{
    max_required_buffer_size, Bitrate, BuildError, Builder, EncodeError, FlushGap, InterleavedPcm, MonoPcm, Quality,
};
use serde::Deserialize;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Mp4,
    Gif,
    M4a,
    Mp3,
    Wav,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Gif => "gif",
            Format::M4a => "m4a",
            Format::Mp3 => "mp3",
            Format::Wav => "wav",
        }
    }

    pub fn has_picture(self) -> bool {
        matches!(self, Format::Mp4 | Format::Gif)
    }
}

/// What is taken from a file.
#[derive(Debug, Clone, Deserialize)]
pub struct Clip {
    pub format: Format,
    /// In seconds. Without them, it is all of the file.
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// How many pixels the longer side of a GIF gets at most.
    pub longest: u32,
}

/// Windows has these encoders itself. The bundled mpv comes without others for these formats.
const H264: &[&str] = if cfg!(windows) {
    // 100 is the number of the high profile. The encoder would take the simplest one.
    &["--ovc=h264_mf", "--ovcopts-add=rate_control=quality,quality=80,profile=100"]
} else {
    &["--ovc=libx264", "--ovcopts-add=preset=fast,crf=19"]
};
/// Samples for each second of an MP3.
const RATE: u32 = 44_100;

/// What a video has to be for the encoder of Windows: at most this many pixels, and an even number on each side.
const FITTING: &str = "scale=w='2*trunc(iw*min(1,min(4096/max(iw,ih),2304/min(iw,ih)))/2)'\
                       :h='2*trunc(ih*min(1,min(4096/max(iw,ih),2304/min(iw,ih)))/2)':flags=bicubic";

/// A file that is removed in the end.
pub struct Temporary(pub PathBuf);

impl Temporary {
    pub fn new(extension: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let name = format!("tag-appender-{}-{}.{extension}", std::process::id(), COUNT.fetch_add(1, Relaxed));
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A mpv that does one thing and ends. It ends early when this is dropped, or when the app ends.
pub struct Task {
    pub process: Child,
    #[cfg(windows)]
    _tie: std::os::windows::io::OwnedHandle,
}

impl Task {
    pub fn start(command: &mut Command) -> Result<Task> {
        // The app and what is playing in it go first.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(command, 0x4000 /* BELOW_NORMAL_PRIORITY_CLASS */);
        let process = command.spawn().context("Could not start the video player")?;
        Ok(Task {
            #[cfg(windows)]
            _tie: crate::player::tie_to_app(std::os::windows::io::AsRawHandle::as_raw_handle(&process))?,
            process,
        })
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub fn command(mpv: &Path) -> Command {
    let mut command = Command::new(mpv);
    command.args(["--no-config", "--load-scripts=no", "--ytdl=no", "--cover-art-auto=no"]).stdin(Stdio::null());
    command
}

/// Writes a clip into a file that is there already. `progress` gets the share that is done and can end it.
pub fn save(mpv: &Path, file: &Path, clip: &Clip, to: &Path, progress: &dyn Fn(f64) -> Result<()>) -> Result<()> {
    ensure!(clip.start.zip(clip.end).is_none_or(|(start, end)| end > start), "The end has to come after the start.");
    if clip.format == Format::Mp3 {
        // mpv cannot use the encoder of Windows, and does not come with another one.
        let sound = Temporary::new("wav");
        write(mpv, file, clip, &sound.0, &|share| progress(share * 0.2), None)?;
        return encode(&sound.0, to, &|share| progress(0.2 + share * 0.8));
    }
    match write(mpv, file, clip, to, progress, None)? {
        None => Ok(()),
        // HDR. Without this note, it would look dull in the new file.
        Some(colours) => write(mpv, file, clip, to, progress, Some(&colours)).map(drop),
    }
}

/// Stops with what has to be noted about the colours if that is missing.
fn write(
    mpv: &Path,
    file: &Path,
    clip: &Clip,
    to: &Path,
    progress: &dyn Fn(f64) -> Result<()>,
    colours: Option<&str>,
) -> Result<Option<String>> {
    let Clip { format, start, end, longest } = *clip;
    let mut command = command(mpv);
    command.args(["--msg-level=all=error,statusline=status", "--audio-display=no"]);
    command.arg("--term-status-msg=${=time-pos} ${=duration} ${video-params/gamma} ${video-params/primaries}");
    command.args(start.map(|at| format!("--start={at}")));
    // Some formats only give silence for a moment after a jump, so it begins earlier than needed.
    command.arg("--hr-seek-demuxer-offset=0.5");
    command.args(end.map(|at| format!("--end={at}")));
    let output = |name: &str| {
        let mut option = OsString::from(name);
        option.push(reachable(to));
        option
    };
    match format {
        Format::Mp4 => {
            command.arg(output("--o=")).args(["--of=mp4", "--ofopts=movflags=+faststart"]).args(H264);
            command.args(colours.map(|c| format!("--ovcopts-add={c}")));
            command.arg(format!("--vf=lavfi=[{FITTING}],format=yuv420p"));
            command.args(["--oac=aac", "--oacopts=b=192k", "--audio-channels=stereo,mono"]);
        }
        Format::Gif => {
            command.arg(output("--o=")).args(["--of=gif", "--ovc=gif", "--no-audio"]);
            // Each picture gets colours of its own. One set for all would need all pictures in memory.
            command.arg(format!(
                "--vf=lavfi=[fps='min(15,source_fps)',scale=w='min(iw,{longest})':h='min(ih,{longest})'\
                 :force_original_aspect_ratio=decrease:flags=lanczos,split[a][b];\
                 [a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1]"
            ));
        }
        Format::M4a => {
            command.arg(output("--o=")).args(["--of=ipod", "--ofopts=movflags=+faststart", "--no-video"]);
            command.args(["--oac=aac", "--oacopts=b=192k", "--audio-channels=stereo,mono"]);
        }
        // An encoder would fill up the last block with silence. This way, it ends where it should.
        Format::Wav | Format::Mp3 => {
            command.arg(output("--ao-pcm-file=")).args(["--ao=pcm", "--audio-format=s16", "--vo=null", "--no-video"]);
            if format == Format::Mp3 {
                command.args(["--audio-channels=stereo,mono", &format!("--audio-samplerate={RATE}")]);
            }
        }
    }
    command.arg("--").arg(reachable(file));

    // Depending on the version and the system, mpv uses the one or the other.
    let (news, stdout) = std::io::pipe()?;
    command.stderr(stdout.try_clone()?).stdout(stdout);
    let mut task = Task::start(&mut command)?;
    drop(command);
    let mut problem = None;
    for line in BufReader::new(news).split(b'\n') {
        let line = String::from_utf8_lossy(&line?).trim().to_owned();
        let words: Vec<&str> = line.split(' ').collect();
        let (Some(Ok(time)), [_, duration, gamma, primaries]) = (words.first().map(|w| w.parse::<f64>()), &words[..]) else {
            // The first problem is what led to the others.
            problem = problem.or(Some(line).filter(|l| !l.is_empty() && !l.starts_with("(unavailable)")));
            continue;
        };
        if format == Format::Mp4 && colours.is_none() {
            if let Some(colours) = hdr(gamma, primaries) {
                return Ok(Some(colours));
            }
        }
        let start = start.unwrap_or(0.0);
        let end = end.or(duration.parse().ok()).unwrap_or(0.0);
        progress(if end > start { ((time - start) / (end - start)).clamp(0.0, 1.0) } else { 0.0 })?;
    }
    if task.process.wait()?.success() {
        return Ok(None);
    }
    match problem {
        Some(p) if p.starts_with("No video or audio streams") && format.has_picture() => bail!("There is no video in it."),
        Some(p) if p.starts_with("No video or audio streams") => bail!("There is no sound in it."),
        // The encoders of Windows itself.
        Some(p) if p.contains("_mf") || p.to_lowercase().contains("mfplat") => {
            bail!("Windows could not make it: {p}. If this is an N edition of Windows, install its Media Feature Pack.")
        }
        Some(p) => bail!("The video player says: {p}"),
        None => bail!("The video player gave up."),
    }
}

/// Makes an MP3 out of a WAV of 16 bits.
fn encode(wav: &Path, to: &Path, progress: &dyn Fn(f64) -> Result<()>) -> Result<()> {
    let mut from = BufReader::new(File::open(wav)?);
    let all = wav.metadata()?.len() as f64;
    let mut header = [0; 128];
    from.read_exact(&mut header).context("There is no sound in it.")?;
    let channels = header[22];
    let start = header.windows(4).position(|w| w == b"data").context("The sound cannot be read.")? as u64 + 8;
    from.seek(SeekFrom::Start(start))?;

    let failed = |e: BuildError| anyhow!("The sound cannot be saved: {e}");
    let mut encoder = Builder::new().context("There is not enough memory.")?;
    encoder.set_num_channels(channels).map_err(failed)?;
    encoder.set_sample_rate(RATE).map_err(failed)?;
    encoder.set_brate(Bitrate::Kbps192).map_err(failed)?;
    encoder.set_quality(Quality::Good).map_err(failed)?;
    // This says how much silence the format adds at both ends, so that players leave it out.
    encoder.set_to_write_vbr_tag(true).map_err(failed)?;
    let mut encoder = encoder.build().map_err(failed)?;

    let mut to = File::options().write(true).truncate(true).open(to)?;
    let (mut done, mut out) = (start, vec![]);
    let failed = |e: EncodeError| anyhow!("The sound cannot be saved: {e}");
    loop {
        let mut bytes = vec![];
        from.by_ref().take(1 << 18).read_to_end(&mut bytes)?;
        let samples: Vec<i16> = bytes.as_chunks().0.iter().map(|v| i16::from_le_bytes(*v)).collect();
        out.clear();
        out.reserve(max_required_buffer_size(samples.len()));
        match channels {
            _ if samples.is_empty() => encoder.flush_to_vec::<FlushGap>(&mut out),
            1 => encoder.encode_to_vec(MonoPcm(&samples), &mut out),
            _ => encoder.encode_to_vec(InterleavedPcm(&samples), &mut out),
        }
        .map_err(failed)?;
        to.write_all(&out)?;
        if samples.is_empty() {
            break;
        }
        done += bytes.len() as u64;
        progress(done as f64 / all)?;
    }
    out.clear();
    out.reserve(encoder.lame_tag_size());
    if encoder.lame_tag_encode_to_vec(&mut out).is_some() {
        to.rewind()?;
        to.write_all(&out)?;
    }
    Ok(())
}

/// The numbers for how HDR stores brightness and colours.
fn hdr(gamma: &str, primaries: &str) -> Option<String> {
    let gamma = match gamma {
        "pq" => 16,
        "hlg" => 18,
        _ => return None,
    };
    let primaries = if primaries == "bt.2020" { 9 } else { 1 };
    Some(format!("color_trc={gamma},color_primaries={primaries}"))
}

/// The picture at this time, as a PNG.
pub fn frame(mpv: &Path, file: &Path, at: f64) -> Result<Vec<u8>> {
    // At the very end there is none, and the last one is taken.
    for (start, more) in [(at, Some("--frames=1")), ((at - 1.0).max(0.0), None)] {
        let mut command = command(mpv);
        command.args(["--no-terminal", "--no-audio", "--o=-", "--of=image2pipe", "--ovc=png", "--ovcopts=compression_level=1"]);
        command.arg(format!("--start={start}")).args(more).arg("--").arg(reachable(file));
        let mut task = Task::start(command.stdout(Stdio::piped()).stderr(Stdio::null()))?;
        let mut found = vec![];
        task.process.stdout.take().context("no output")?.read_to_end(&mut found)?;
        const BEGINNING: &[u8] = b"\x89PNG\r\n\x1a\n";
        if let Some(last) = found.windows(BEGINNING.len()).rposition(|w| w == BEGINNING) {
            return Ok(found.split_off(last));
        }
    }
    bail!("There is no picture at this time.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn hdr_is_noted() {
        assert_eq!(hdr("bt.1886", "bt.709"), None);
        assert_eq!(hdr("hlg", "bt.2020").unwrap(), "color_trc=18,color_primaries=9");
        assert_eq!(hdr("pq", "display-p3").unwrap(), "color_trc=16,color_primaries=1");
    }

    /// Runs against a real mpv when one is given, with files whose sound and picture are known: MPV=/usr/bin/mpv.
    /// Keeps the results in CLIPS, if that is given.
    #[test]
    fn saves_parts_with_a_real_player() {
        let Some(mpv) = std::env::var_os("MPV").map(PathBuf::from) else { return };
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/media");
        let home = tempfile::tempdir().unwrap();
        let folder = std::env::var_os("CLIPS").map_or(home.path().to_owned(), PathBuf::from);
        std::fs::create_dir_all(&folder).unwrap();
        let make = |name: &str, clip: Clip| {
            let to = folder.join(format!("{name} 切り抜き.{}", clip.format.extension()));
            std::fs::File::create(&to).unwrap();
            let (last, ordered) = (Cell::new(0.0), Cell::new(true));
            let result = save(&mpv, &media.join(name), &clip, &to, &|share| {
                ordered.set(ordered.get() && share >= last.get());
                last.set(share);
                Ok(())
            });
            assert!(ordered.get());
            result.map(|()| (std::fs::read(&to).unwrap(), last.get()))
        };
        let clip = |format, start, end| Clip { format, start, end, longest: 160 };

        let (gif, share) = make("old.avi", clip(Format::Gif, Some(1.0), Some(2.0))).unwrap();
        assert_eq!((&gif[..6], &gif[6..10]), (&b"GIF89a"[..], &[160, 0, 90, 0][..]));
        assert!(share > 0.8, "{share}");
        for (name, format) in [("old.avi", Format::Mp4), ("phone.mp4", Format::Mp4), ("edit.mov", Format::Mp4)] {
            let (mp4, share) = make(name, clip(format, Some(0.1), Some(0.9))).unwrap();
            assert_eq!(&mp4[4..8], b"ftyp", "{name}");
            assert!(share > 0.5, "{share}");
        }
        assert_eq!(&make("old.avi", clip(Format::M4a, None, None)).unwrap().0[4..8], b"ftyp");
        let (mp3, share) = make("old.avi", clip(Format::Mp3, None, None)).unwrap();
        assert!(mp3.len() > 70_000, "{}", mp3.len());
        assert_eq!((&mp3[..2], share), (&[0xff, 0xfb][..], 1.0));
        assert!(mp3[..60].windows(4).any(|w| w == b"Info"), "{:?}", &mp3[..60]);
        // No silence at the start or the end.
        let (wav, _) = make("old.avi", clip(Format::Wav, Some(0.25), Some(1.0))).unwrap();
        let number = |at: usize| u32::from_le_bytes(wav[at..at + 4].try_into().unwrap());
        let (bytes_a_second, header) = (number(28) as usize, wav.windows(4).position(|w| w == b"data").unwrap() + 8);
        assert!((wav.len() - header).abs_diff(bytes_a_second * 3 / 4) <= bytes_a_second / 1000, "{}", wav.len());
        for moment in [&wav[header..header + bytes_a_second / 100], &wav[wav.len() - bytes_a_second / 100..]] {
            let loudest = moment.as_chunks().0.iter().map(|v| i16::from_le_bytes(*v).unsigned_abs()).max().unwrap();
            assert!(loudest > 1000, "{loudest}");
        }

        let missing = make("nothing.mp4", clip(Format::Mp4, None, None)).unwrap_err();
        assert!(format!("{missing:#}").contains("nothing.mp4"), "{missing:#}");
        assert_eq!(make("edit.mov", clip(Format::Mp3, None, None)).unwrap_err().to_string(), "There is no sound in it.");
        assert!(make("old.avi", clip(Format::Mp4, Some(2.0), Some(1.0))).is_err());

        // It was filmed upright. After the end, it is the last picture.
        for at in [0.5, 100.0] {
            let png = frame(&mpv, &media.join("phone.mp4"), at).unwrap();
            let size = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
            assert_eq!((size(16), size(20)), (180, 320));
        }
    }
}
