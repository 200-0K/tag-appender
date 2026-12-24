//! Reads from anywhere in zipped data, which can only be unpacked from the start. The state is noted now and then while
//! that is done once, so that it can go on from there later. This takes far less memory than what was unpacked.

use super::super::decode::room;
use anyhow::{Context, Result};
use miniz_oxide::inflate::core::inflate_flags::*;
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use std::ops::Range;
use std::sync::OnceLock;

/// How much is unpacked between two notes.
pub const PIECE: usize = 1 << 20;
/// How far back the data can refer to what came before.
const WINDOW: usize = 32 << 10;
const READ_AT_ONCE: u64 = 256 << 10;

#[derive(Debug)]
pub struct Zipped {
    len: u64,
    notes: OnceLock<Option<Vec<Note>>>,
}

/// What it takes to go on from the start of a piece.
#[derive(Clone)]
struct Note {
    at: u64,
    state: Box<DecompressorOxide>,
    before: Vec<u8>,
}

impl std::fmt::Debug for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Note at {}", self.at)
    }
}

impl Zipped {
    pub fn new(len: u64) -> Self {
        Zipped { len, notes: OnceLock::new() }
    }

    /// Reads a part of what is `whole` bytes long when unpacked. If the data is damaged, the rest of it is zero. `source`
    /// fills the bytes with those from a place in the zipped data.
    pub fn read(&self, part: Range<usize>, whole: usize, source: impl Fn(&mut [u8], u64) -> Result<()>) -> Result<Vec<u8>> {
        let notes = self.notes.get_or_init(|| self.take_notes(whole, &source).ok());
        let notes = notes.as_ref().context("This file cannot be read.")?;
        let mut out = room(part.len())?;
        for number in part.start / PIECE..part.end.div_ceil(PIECE) {
            let Some(note) = notes.get(number) else { break };
            let start = number * PIECE;
            let (from, to) = (part.start.max(start), part.end.min(start + PIECE));
            let (piece, _) = self.unpack(note.clone(), to - start, &source)?;
            out[from - part.start..to - part.start].copy_from_slice(&piece[WINDOW + from - start..]);
        }
        Ok(out)
    }

    fn take_notes(&self, whole: usize, source: &impl Fn(&mut [u8], u64) -> Result<()>) -> Result<Vec<Note>> {
        let mut notes = vec![Note { at: 0, state: Box::default(), before: vec![0; WINDOW] }];
        for start in (PIECE..whole).step_by(PIECE) {
            let (_, next) = self.unpack(notes[start / PIECE - 1].clone(), PIECE, source)?;
            match next {
                Some(next) => notes.push(next),
                None => break,
            }
        }
        Ok(notes)
    }

    /// Unpacks as many bytes after a note, behind what came before them. The next note is missing where the data ends.
    fn unpack(
        &self,
        Note { mut at, mut state, before }: Note,
        bytes: usize,
        source: &impl Fn(&mut [u8], u64) -> Result<()>,
    ) -> Result<(Vec<u8>, Option<Note>)> {
        const FLAGS: u32 = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF | TINFL_FLAG_IGNORE_ADLER32;
        let mut out = before;
        out.resize(WINDOW + bytes, 0);
        let mut full = WINDOW;
        while full < out.len() {
            let mut input = vec![0; READ_AT_ONCE.min(self.len - at) as usize];
            source(&mut input, at)?;
            let more = if at + (input.len() as u64) < self.len { TINFL_FLAG_HAS_MORE_INPUT } else { 0 };
            let (status, read, made) = decompress(&mut state, &input, &mut out, full, FLAGS | more);
            (at, full) = (at + read as u64, full + made);
            let goes_on = matches!(status, TINFLStatus::HasMoreOutput | TINFLStatus::NeedsMoreInput);
            if !goes_on || read + made == 0 {
                return Ok((out, None));
            }
        }
        let before = out[bytes..].to_vec();
        Ok((out, Some(Note { at, state, before })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Numbers that are neither all the same nor without any order.
    fn numbers(count: usize) -> Vec<u8> {
        let mut n = 1u32;
        let mut next = || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            (n >> 24) as u8
        };
        (0..count).map(|at| if at / 5000 % 2 == 0 { next() } else { (at / 3) as u8 }).collect()
    }

    fn zipped(data: &[u8]) -> Vec<u8> {
        let mut zip = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
        zip.write_all(data).unwrap();
        zip.finish().unwrap()
    }

    fn read(file: &[u8], part: Range<usize>, whole: usize) -> Vec<u8> {
        let source = |out: &mut [u8], at: u64| {
            out.copy_from_slice(&file[at as usize..][..out.len()]);
            Ok(())
        };
        Zipped::new(file.len() as u64).read(part, whole, source).unwrap()
    }

    #[test]
    fn any_part() {
        let data = numbers(3 * PIECE + 12345);
        let file = zipped(&data);
        for part in [0..10, 0..data.len(), PIECE - 5..PIECE + 5, 2 * PIECE..3 * PIECE, 3 * PIECE + 12340..data.len(), 7..7] {
            assert!(read(&file, part.clone(), data.len()) == data[part.clone()], "{part:?}");
        }
    }

    #[test]
    fn damaged_data_ends_in_nothing() {
        let data = numbers(2 * PIECE);
        let file = zipped(&data);
        let half = read(&file[..file.len() / 2], 0..data.len(), data.len());
        let good = half.iter().zip(&data).take_while(|(a, b)| a == b).count();
        assert!(good > PIECE / 2 && half[good + PIECE / 2..].iter().all(|b| *b == 0));
        assert!(read(&[], 0..100, 100) == [0; 100]);
        assert!(read(&[1, 2, 3, 4], 0..100, 100) == [0; 100]);
        assert!(read(&file, data.len() - 5..data.len() + 5, data.len() + 10)[5..] == [0; 5], "less than there should be");
    }
}
