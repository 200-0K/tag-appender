#![windows_subsystem = "windows"]
use std::{env, fs, time::{SystemTime, UNIX_EPOCH}};
struct Names(Vec<String>);
#[tauri::command] fn rows(n: tauri::State<Names>, start: usize, count: usize) -> Vec<String> { n.0[start.min(n.0.len())..(start + count).min(n.0.len())].to_vec() }
#[tauri::command] fn photo() -> &'static str { if cfg!(windows) { "http://media.localhost/photo" } else { "media://localhost/photo" } }
#[tauri::command] fn ready() { fs::write(env::var("SPIKE_OUT").unwrap() + ".ready", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis().to_string()).unwrap() }
#[tauri::command] fn done(result: serde_json::Value) { fs::write(env::var("SPIKE_OUT").unwrap(), result.to_string()).unwrap() }
fn main() {
  tauri::Builder::default().manage(Names((0..1_000_000).map(|i| format!("IMG_{i:07}.jpg")).collect()))
    .register_asynchronous_uri_scheme_protocol("media", |_, _, r| { std::thread::spawn(move || r.respond(tauri::http::Response::builder().header("content-type", "image/jpeg").body(fs::read(env::var("SPIKE_PHOTO").unwrap()).unwrap()).unwrap())); })
    .invoke_handler(tauri::generate_handler![rows, photo, ready, done]).run(tauri::generate_context!()).unwrap()
}
