//! What only the web view can draw, such as the pages of a PDF. It is asked for one after the other and sends them back.

use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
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

/// Asks for one of the files that the web view offered.
#[derive(Clone, Serialize)]
pub struct Ask {
    id: usize,
    nth: usize,
}

impl Drawings {
    /// Waits for what a file will show, unless the user has had enough.
    pub fn get(&self, nth: usize, ask: &Channel<Ask>, cancel: &AtomicBool) -> Result<Drawing> {
        let id = self.count.fetch_add(1, Relaxed);
        let (send, answer) = mpsc::channel();
        self.waiting.lock().unwrap().insert(id, send);
        let result = ask.send(Ask { id, nth }).map_err(Into::into).and_then(|()| loop {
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
