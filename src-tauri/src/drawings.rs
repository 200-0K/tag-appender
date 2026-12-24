//! What only the web view can draw, such as the pages of a PDF. It is asked for what is needed, and sends it back.

use anyhow::{anyhow, bail, Result};
use percent_encoding::{percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tag_core::export::Cut;
use tag_core::preview::Whole;
use tauri::ipc::Channel;

type Answer = std::result::Result<Drawing, String>;

pub enum Drawing {
    /// A whole file.
    File(Vec<u8>),
    /// Four bytes for each pixel, in rows that are this wide.
    Pixels(usize, Vec<u8>),
    Count(u32),
}

const UNEXPECTED: &str = "This is another kind of file than expected.";

#[derive(Default)]
pub struct Drawings {
    waiting: Mutex<HashMap<usize, Sender<Answer>>>,
    count: AtomicUsize,
}

/// A page of a document, and how many pixels an inch of it gets.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Page {
    pub number: u32,
    pub dpi: u32,
}

/// Asks the web view for something.
#[derive(Clone, Serialize)]
pub struct Ask {
    id: usize,
    #[serde(flatten)]
    what: What,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum What {
    /// An SVG that only the web view can draw, cut and sized like this.
    Svg { address: String, cut: Cut },
    /// A page of a PDF.
    Page {
        path: String,
        #[serde(flatten)]
        page: Page,
    },
    /// These pages as a PDF of their own.
    Pages { path: String, pages: Vec<u32> },
    /// How many pages a PDF has.
    Count { path: String },
}

/// Where the web view hears what is needed, until the user has had enough.
#[derive(Clone, Copy)]
pub struct Asking<'a> {
    pub drawings: &'a Drawings,
    pub ask: &'a Channel<Ask>,
    pub cancel: &'a AtomicBool,
}

impl Asking<'_> {
    pub fn svg(&self, bytes: &[u8], cut: Cut) -> Result<Whole> {
        // From any other address, the web view might draw it but not let anyone read the pixels.
        let address = format!("data:image/svg+xml,{}", percent_encode(bytes, NON_ALPHANUMERIC));
        self.picture(What::Svg { address, cut })
    }

    pub fn page(&self, path: &Path, page: Page) -> Result<Whole> {
        self.picture(What::Page { path: text(path), page })
    }

    pub fn pages(&self, path: &Path, pages: Vec<u32>) -> Result<Vec<u8>> {
        match self.get(What::Pages { path: text(path), pages })? {
            Drawing::File(bytes) => Ok(bytes),
            _ => bail!(UNEXPECTED),
        }
    }

    pub fn count(&self, path: &Path) -> Result<u32> {
        match self.get(What::Count { path: text(path) })? {
            Drawing::Count(pages) => Ok(pages),
            _ => bail!(UNEXPECTED),
        }
    }

    fn picture(&self, what: What) -> Result<Whole> {
        match self.get(what)? {
            Drawing::Pixels(width, pixels) => Whole::of_pixels(width, pixels),
            _ => bail!(UNEXPECTED),
        }
    }

    fn get(&self, what: What) -> Result<Drawing> {
        let id = self.drawings.count.fetch_add(1, Relaxed);
        let (send, answer) = mpsc::channel();
        self.drawings.waiting.lock().unwrap().insert(id, send);
        let result = self.ask.send(Ask { id, what }).map_err(Into::into).and_then(|()| loop {
            match answer.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => break answer.map_err(|e| anyhow!(e)),
                Err(RecvTimeoutError::Timeout) if !self.cancel.load(Relaxed) => {}
                Err(_) => break Err(anyhow!("Cancelled.")),
            }
        });
        self.drawings.waiting.lock().unwrap().remove(&id);
        result
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

impl Drawings {
    /// Does nothing if nobody waits for it any more.
    pub fn arrived(&self, id: usize, answer: Answer) {
        if let Some(waiting) = self.waiting.lock().unwrap().remove(&id) {
            let _ = waiting.send(answer);
        }
    }
}
