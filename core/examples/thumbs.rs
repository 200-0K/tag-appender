//! Temporary: how long Windows takes for thumbnails, by kind of thread.
#[cfg(windows)]
fn main() {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use windows::Win32::System::Com::*;
    let files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    for (name, mode) in [
        ("own code", None),
        ("MTA", Some(COINIT_MULTITHREADED)),
        ("STA", Some(COINIT_APARTMENTTHREADED)),
        ("MTA again", Some(COINIT_MULTITHREADED)),
    ] {
        let (tx, rx) = std::sync::mpsc::channel();
        let start = Instant::now();
        for (n, file) in files.iter().cloned().enumerate() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let begin = Instant::now();
                let result = match mode {
                    None => image::open(&file)
                        .map(|i| {
                            let t = i.thumbnail(360, 360);
                            format!("{}x{}", t.width(), t.height())
                        })
                        .map_err(|e| e.to_string()),
                    Some(mode) => {
                        let _ = unsafe { CoInitializeEx(None, mode) };
                        tag_core::preview::thumbnail(&file, 360)
                            .map(|p| format!("{} {} bytes", p.mime, p.bytes.len()))
                            .map_err(|e| format!("{e:#}"))
                    }
                };
                let _ = tx.send((n, begin.elapsed(), result));
            });
        }
        drop(tx);
        println!("== {name}");
        for _ in 0..files.len() {
            match rx.recv_timeout(Duration::from_secs(20)) {
                Ok((n, took, result)) => {
                    println!("  {:<10} {took:>12.1?} {result:?}", files[n].file_name().unwrap().to_string_lossy())
                }
                Err(_) => {
                    println!("  still waiting after {:?}", start.elapsed());
                    break;
                }
            }
        }
    }
}
#[cfg(not(windows))]
fn main() {}
