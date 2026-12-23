//! Saves the preview of each given file next to it: cargo run --release -p tag-core --example preview -- <files>

fn main() {
    for file in std::env::args().skip(1).map(std::path::PathBuf::from) {
        let start = std::time::Instant::now();
        match tag_core::preview::view(&file) {
            Ok(p) => {
                println!(
                    "{:<12} {} {} KB in {:?}",
                    file.file_name().unwrap_or_default().to_string_lossy(),
                    p.mime,
                    p.bytes.len() >> 10,
                    start.elapsed()
                );
                let _ = std::fs::write(file.with_extension(format!("preview.{}", &p.mime[6..])), p.bytes);
            }
            Err(e) => println!("{}: {e:#}", file.display()),
        }
    }
}
