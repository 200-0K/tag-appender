//! Saves what the interface would show for each file: cargo run --release -p tag-core --example preview -- <files>

use tag_core::preview::{quick, view, View};

fn main() {
    for file in std::env::args().skip(1).map(std::path::PathBuf::from) {
        let start = std::time::Instant::now();
        let early = quick(&file, (1920, 1080), None).map(|_| start.elapsed());
        let start = std::time::Instant::now();
        let found = view(&file, (1920, 1080));
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        print!("{name:<14} in {:?}, first picture after {early:?}: ", start.elapsed());
        match found {
            Ok(View::Moving { mime, bytes }) => println!("{mime}, an animation of {bytes} bytes"),
            Ok(View::File(p)) => println!("{} as it is, {} KB", p.mime, p.bytes.len() >> 10),
            Ok(View::Pixels { image, whole }) => {
                println!("{:?} of {whole:?}", image.dimensions());
                let _ = image.save(file.with_extension("preview.png"));
            }
            Err(e) => println!("{e:#}"),
        }
    }
}
