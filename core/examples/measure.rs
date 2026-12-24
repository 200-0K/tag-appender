//! Measures the core on a real folder: cargo run --release -p tag-core --example measure -- <folder> [subfolders]

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tag_core::edit::Edit;
use tag_core::library::{mark::TAGGED, scan, Filter, Library};
use tag_core::ops::{plan, Request};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = Instant::now();
    let mut library = Library::default();
    let mut first = None;
    scan(Path::new(&args[0]), args.len() > 1, &AtomicBool::new(false), |l, _| {
        first.get_or_insert((l.len(), start.elapsed()));
        library = l;
    })
    .unwrap();
    println!("first files        {:?}", first.unwrap());
    println!("all {:>9} files {:?}", library.len(), start.elapsed());

    let time = |name: &str, work: &mut dyn FnMut()| {
        let mut runs: Vec<_> = (0..9)
            .map(|_| {
                let t = Instant::now();
                work();
                t.elapsed()
            })
            .collect();
        runs.sort();
        println!("{name:<18} {:?}", runs[4]);
    };
    let len = library.len();
    time("filter by name", &mut || library.set_filter(&Filter { text: "99".into(), ..Default::default() }));
    library.set_filter(&Filter::default());
    time("200 rows", &mut || drop(std::hint::black_box(library.rows(len / 2, 200))));
    time("count tagged", &mut || {
        std::hint::black_box(library.count(TAGGED));
    });
    let mut filter = Filter::default();
    let mut nth = 0;
    time("list a new file", &mut || {
        nth += 1;
        library.insert(&[(len as u32 / 2, format!("{}/new {nth}.png", args[0]).into())], &mut filter);
    });
    let new = library.len() as u32 - 1;
    time("and remove it", &mut || {
        library.remove(&[new], &mut filter);
    });
    let edit = |n: usize| Request {
        ids: (0..n as u32).collect(),
        edit: Some(Edit::Set { on: vec!["x".into()], keep: vec![] }),
        ..Default::default()
    };
    time("plan 1 file", &mut || drop(std::hint::black_box(plan(&library, &edit(1)).unwrap())));
    time("plan 10000 files", &mut || drop(std::hint::black_box(plan(&library, &edit(len.min(10_000))).unwrap())));
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        println!(
            "{}",
            status.lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("VmRSS")).collect::<Vec<_>>().join("  ")
        );
    }
}
