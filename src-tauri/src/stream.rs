//! Streams video and sound to the web view on Linux, which cannot play them from `media:`.
//!
//! Listens on this computer only. The address holds a secret, and only files in the opened folder are sent.

use crate::media::parse_range;
use crate::state::App;
use percent_encoding::percent_decode_str;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use tag_core::formats;
use tauri::{AppHandle, Manager};

/// The address to put in front of an encoded path.
pub struct Stream(pub String);

pub fn start(app: AppHandle) -> io::Result<Stream> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let secret: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let address = format!("http://{}/{secret}/", listener.local_addr()?);
    let prefix = format!("/{secret}/");
    thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            let (app, prefix) = (app.clone(), prefix.clone());
            // An error here means that the player stopped listening, as it does when jumping ahead.
            thread::spawn(move || serve(&app, &prefix, socket));
        }
    });
    Ok(Stream(address))
}

fn serve(app: &AppHandle, prefix: &str, mut socket: TcpStream) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lines = BufReader::new(socket.try_clone()?.take(32 << 10)).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    let mut range = None;
    for line in lines {
        let line = line?;
        match line.split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("range") => range = Some(value.trim().to_owned()),
            None => break,
            _ => {}
        }
    }

    let mut words = request.split(' ');
    let only_head = words.next() == Some("HEAD");
    let path = words.next().and_then(|target| target.strip_prefix(prefix));
    let path = path.map(|p| PathBuf::from(percent_decode_str(p).decode_utf8_lossy().into_owned()));
    let listed = path.filter(|p| app.state::<App>().view().library.find(p).is_some());
    let Some((path, mut file)) = listed.and_then(|p| File::open(&p).ok().map(|f| (p, f))) else {
        return socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };

    let len = file.metadata()?.len();
    let part = range.and_then(|r| parse_range(&r, len));
    let (start, end) = part.unwrap_or((0, len));
    let mut head = String::from(if part.is_some() { "HTTP/1.1 206 Partial Content\r\n" } else { "HTTP/1.1 200 OK\r\n" });
    if part.is_some() {
        head += &format!("Content-Range: bytes {start}-{}/{len}\r\n", end - 1);
    }
    let mime = formats::mime(path.extension().unwrap_or_default().as_encoded_bytes());
    head += &format!("Content-Type: {mime}\r\nContent-Length: {}\r\n", end - start);
    head += "Accept-Ranges: bytes\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    socket.write_all(head.as_bytes())?;
    if !only_head {
        file.seek(SeekFrom::Start(start))?;
        io::copy(&mut file.take(end - start), &mut socket)?;
    }
    Ok(())
}
