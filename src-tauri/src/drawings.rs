//! What only the web view can draw, such as the pages of a PDF. It is asked for one after the other and sends them back.

use anyhow::{anyhow, Result};
use percent_encoding::{percent_encode, NON_ALPHANUMERIC};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tag_core::export::Cut;
use tauri::ipc::Channel;

type Answer = std::result::Result<Drawing, String>;

pub enum Drawing {
    /// A whole file.
    File(Vec<u8>),
    /// Four bytes for each pixel, in rows that are this wide.
    Pixels(usize, Vec<u8>),
}

#[derive(Default)]
pub struct Drawings {
    waiting: Mutex<HashMap<usize, Sender<Answer>>>,
    count: AtomicUsize,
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
pub enum What {
    /// One of the files that it offered.
    Offered { nth: usize },
    /// An SVG that only the web view can draw, cut and sized like this.
    Svg { address: String, cut: Cut },
}

impl What {
    pub fn svg(bytes: &[u8], cut: Cut) -> Self {
        // From any other address, the web view might draw it but not let anyone read the pixels.
        What::Svg { address: format!("data:image/svg+xml,{}", percent_encode(bytes, NON_ALPHANUMERIC)), cut }
    }
}

impl Drawings {
    /// Waits for what a file will show, unless the user has had enough.
    pub fn get(&self, what: What, ask: &Channel<Ask>, cancel: &AtomicBool) -> Result<Drawing> {
        let id = self.count.fetch_add(1, Relaxed);
        let (send, answer) = mpsc::channel();
        self.waiting.lock().unwrap().insert(id, send);
        let result = ask.send(Ask { id, what }).map_err(Into::into).and_then(|()| loop {
            match answer.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => break answer.map_err(|e| anyhow!(e)),
                Err(RecvTimeoutError::Timeout) if !cancel.load(Relaxed) => {}
                Err(_) => break Err(anyhow!("Cancelled.")),
            }
        });
        self.waiting.lock().unwrap().remove(&id);
        result
    }

    /// Does nothing if nobody waits for it any more.
    pub fn arrived(&self, id: usize, answer: Answer) {
        if let Some(waiting) = self.waiting.lock().unwrap().remove(&id) {
            let _ = waiting.send(answer);
        }
    }
}
