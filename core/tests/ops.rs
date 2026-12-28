//! What happens to real files when tagging, renaming, moving and undoing.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tag_core::create::{self, Name, New};
use tag_core::edit::Edit;
use tag_core::library::{
    mark::{self, SEEN, TAGGED},
    scan, Filter, Id, Library,
};
use tag_core::ops::{self, Clash, Plan, Request, Shared, Step, Unit};
use tag_core::safefs::Stamp;
use tag_core::store::Store;
use tag_core::tagfile::split;

fn name_of(path: &Path) -> String {
    path.file_name().unwrap().to_str().unwrap().to_owned()
}

struct World {
    root: PathBuf,
    _temporary: tempfile::TempDir,
    library: Library,
    store: Store,
}

impl World {
    /// Files are given as `name=content`. `done/` is where files are moved to.
    fn new(files: &[&str]) -> Self {
        Self::reached_by(files, |root| root)
    }

    /// Opens the folder by the path that `name` makes from its usual one.
    fn reached_by(files: &[&str], name: fn(PathBuf) -> PathBuf) -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("files");
        fs::create_dir_all(root.join("done")).unwrap();
        for f in files {
            let (name, content) = f.split_once('=').unwrap_or((f, f));
            fs::write(root.join(name), content).unwrap();
        }
        let root = name(root);
        let mut library = Library::default();
        scan(&root, false, Default::default, &AtomicBool::new(false), |l, _| library = l).unwrap();
        World { root, _temporary: temporary, library, store: Store::in_memory().unwrap() }
    }

    fn id(&self, name: &str) -> Id {
        self.library.find(&self.root.join(name)).unwrap_or_else(|| panic!("{name} is not listed"))
    }

    fn request(&self, names: &[&str], tags: Option<&str>, moving: bool) -> Request {
        Request {
            ids: names.iter().map(|n| self.id(n)).collect(),
            edit: tags.map(|t| Edit::Set { on: split(t), keep: vec![] }),
            move_to: moving.then(|| self.root.join("done")),
            ..Default::default()
        }
    }

    fn plan(&self, request: &Request) -> Plan {
        ops::plan(&self.library, request).unwrap()
    }

    fn run(&mut self, request: &Request) -> i64 {
        let plan = self.plan(request);
        assert!(!plan.needs_answer(), "{:?}", plan.questions);
        let id = self.store.begin_operation("test", &plan.units).unwrap();
        let outcome = ops::run(&plan.units, &AtomicBool::new(false), |_| {});
        assert_eq!(outcome.failed, BTreeMap::new());
        self.store.finish_operation(id, []).unwrap();
        self.done(&plan.units);
        id
    }

    fn done(&mut self, units: &[Unit]) {
        let journeys = ops::journeys(&self.library, units, &BTreeMap::new());
        ops::update_library(&mut self.library, units, &BTreeMap::new());
        self.store.follow(&journeys).unwrap();
        self.store.mark_moved(&mut self.library, &journeys).unwrap();
    }

    fn undo(&mut self, operation: i64) {
        let steps = self.store.operation(operation).unwrap();
        let undone = ops::undo(&steps, &AtomicBool::new(false), |_| {});
        assert_eq!(undone.failed, Vec::<String>::new());
        undone.update_library(&mut self.library);
        let journeys = undone.journeys();
        self.store.follow(&journeys).unwrap();
        self.store.mark_moved(&mut self.library, &journeys).unwrap();
    }

    /// Every file with its content, folders included.
    fn files(&self) -> BTreeMap<String, String> {
        fn walk(dir: &Path, root: &Path, all: &mut BTreeMap<String, String>) {
            for item in fs::read_dir(dir).unwrap() {
                let path = item.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, all);
                } else {
                    let name = path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
                    all.insert(name, fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut all = BTreeMap::new();
        walk(&self.root, &self.root, &mut all);
        all
    }

    /// Makes new files with their own name as the content, and lists them.
    fn save(&mut self, original: &str, new: &[(&str, &'static str)]) -> i64 {
        self.save_in(None, &new.iter().map(|(more, extension)| self.new_file(original, more, extension)).collect::<Vec<_>>())
    }

    fn new_file(&self, original: &str, more: &str, extension: &'static str) -> New {
        New { original: self.root.join(original), name: Name::Added(more.into()), extension }
    }

    fn save_in(&mut self, folder: Option<&Path>, new: &[New]) -> i64 {
        let mut units = create::plan(&self.library, new, folder).unwrap();
        let id = self.store.begin_operation("test", &units).unwrap();
        let names: Vec<String> = units.iter().map(|u| name_of(&u.made.as_ref().unwrap().1)).collect();
        let write = |at: usize, to: &Path| Ok(fs::write(to, &names[at])?);
        let outcome = {
            let store = std::sync::Mutex::new(&mut self.store);
            create::run(&mut units, 4, &AtomicBool::new(false), write, |at, n, step| {
                store.lock().unwrap().note_step(id, at, n, step)
            })
        };
        assert_eq!(outcome.failed, BTreeMap::new());
        self.store.finish_operation(id, []).unwrap();
        let made: Vec<_> = units.into_iter().filter_map(|u| u.made).collect();
        let made: Vec<_> = made.into_iter().filter_map(|(from, to)| Some((self.library.find(&from)?, to))).collect();
        self.library.insert(&made);
        id
    }

    fn listed(&self) -> Vec<String> {
        self.library.rows(0, 100).into_iter().map(|r| r.name).collect()
    }

    #[track_caller]
    fn expect(&self, files: &[&str]) {
        let expected: BTreeMap<_, _> =
            files.iter().map(|f| f.split_once('=').unwrap_or((f, f))).map(|(a, b)| (a.into(), b.into())).collect();
        assert_eq!(self.files(), expected);
    }
}

#[test]
fn tagging_writes_exactly_the_selection_and_can_be_undone() {
    let mut w = World::new(&["cat.jpg", "cat.txt=dog,park,sunny", "new.jpg"]);
    let op = w.run(&w.request(&["cat.jpg"], Some("sunny,blurry"), false));
    w.expect(&["cat.jpg", "cat.txt=blurry,sunny", "new.jpg"]);
    let clear = w.run(&w.request(&["cat.jpg"], Some(""), false));
    w.expect(&["cat.jpg", "cat.txt=", "new.jpg"]);
    assert!(!w.library.has(w.id("cat.jpg"), TAGGED));
    // A file without tags does not get an empty tag file.
    assert!(w.plan(&w.request(&["new.jpg"], Some(""), false)).units.is_empty());
    w.undo(clear);
    w.undo(op);
    w.expect(&["cat.jpg", "cat.txt=dog,park,sunny", "new.jpg"]);
    assert!(w.library.has(w.id("cat.jpg"), TAGGED));
}

#[test]
fn unchanged_tags_are_not_rewritten() {
    let w = World::new(&["cat.jpg", "cat.txt=park, dog"]);
    assert!(w.plan(&w.request(&["cat.jpg"], Some("dog,park"), false)).units.is_empty());
}

#[test]
fn many_files_keep_what_only_some_have() {
    let mut w = World::new(&["a.jpg", "a.txt=coast,old", "b.jpg", "b.txt=old", "c.jpg"]);
    let request =
        Request { ids: vec![0, 1, 2], edit: Some(Edit::Set { on: split("dawn"), keep: split("coast") }), ..Default::default() };
    let op = w.run(&request);
    w.expect(&["a.jpg", "a.txt=coast,dawn", "b.jpg", "b.txt=dawn", "c.jpg", "c.txt=dawn"]);
    assert_eq!(w.library.count(TAGGED), 3);
    w.undo(op);
    w.expect(&["a.jpg", "a.txt=coast,old", "b.jpg", "b.txt=old", "c.jpg"]);
    assert_eq!(w.library.count(TAGGED), 2);
}

#[test]
fn files_sharing_a_tag_file_are_renamed_after_asking() {
    let start = ["cat.jpg", "cat.mp4", "cat.txt=dog"];
    let mut w = World::new(&start);
    let mut request = w.request(&["cat.jpg"], Some("dog,park"), false);
    let questions = w.plan(&request).questions;
    assert_eq!(questions.shared_count, 1);
    assert_eq!(questions.shared[0].renames, [("cat.jpg".into(), "cat (1).jpg".into()), ("cat.mp4".into(), "cat (2).mp4".into())]);
    w.expect(&start);

    request.shared = Some(Shared::Rename);
    let op = w.run(&request);
    w.expect(&["cat (1).jpg=cat.jpg", "cat (1).txt=dog,park", "cat (2).mp4=cat.mp4", "cat (2).txt=dog"]);
    assert_eq!(w.library.rows(0, 9).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["cat (1).jpg", "cat (2).mp4"]);
    w.undo(op);
    w.expect(&start);
    assert_eq!(w.library.sharing(&w.root.join("cat.jpg")).len(), 2);

    request.shared = Some(Shared::Share);
    w.run(&request);
    w.expect(&["cat.jpg", "cat.mp4", "cat.txt=dog,park"]);
}

#[test]
fn renaming_avoids_names_already_in_use() {
    let mut w = World::new(&["cat.jpg", "cat.mp4", "cat (1).png", "cat (2).txt=notes"]);
    w.run(&Request { shared: Some(Shared::Rename), ..w.request(&["cat.jpg"], Some("dog"), false) });
    w.expect(&["cat (1).png", "cat (2).txt=notes", "cat (3).jpg=cat.jpg", "cat (3).txt=dog", "cat (4).mp4=cat.mp4"]);
}

#[test]
fn nothing_is_asked_when_all_files_that_share_are_tagged_together() {
    let mut w = World::new(&["cat.jpg", "cat.mp4", "cat.txt=dog"]);
    let op = w.run(&w.request(&["cat.jpg", "cat.mp4"], Some("park"), true));
    w.expect(&["done/cat.jpg=cat.jpg", "done/cat.mp4=cat.mp4", "done/cat.txt=park"]);
    w.undo(op);
    w.expect(&["cat.jpg", "cat.mp4", "cat.txt=dog"]);
}

#[test]
fn notes_are_never_touched() {
    let start = ["cat.jpg", "cat.txt=My notes.\nSecond line."];
    let mut w = World::new(&start);
    let mut request = w.request(&["cat.jpg"], Some("dog"), false);
    assert!(w.plan(&request).questions.shared[0].notes);
    request.shared = Some(Shared::Rename);
    let op = w.run(&request);
    w.expect(&["cat (2).jpg=cat.jpg", "cat (2).txt=dog", start[1]]);
    w.undo(op);
    w.expect(&start);
    request.shared = Some(Shared::Share);
    let plan = w.plan(&request);
    assert_eq!((plan.units.len(), plan.untaggable), (0, 1));
}

#[test]
fn bookmarks_and_marks_stay_with_files_that_are_renamed_and_moved_at_once() {
    let mut w = World::new(&["cat.jpg", "cat.mp4", "dog.jpg"]);
    let path = |w: &World, id| w.library.path(id).unwrap().to_string_lossy().into_owned();
    for id in [0, 1] {
        w.store.set_bookmark(&path(&w, id), true).unwrap();
        w.store.add_viewed(&path(&w, id)).unwrap();
    }
    let request = Request { shared: Some(Shared::Rename), ..w.request(&["cat.jpg", "cat.mp4"], Some("a"), true) };
    let op = w.run(&request);
    let state = |w: &mut World| {
        // As after a restart.
        w.store.mark(&mut w.library).unwrap();
        w.library.rows(0, 3).iter().map(|r| (r.bookmarked, r.moved)).collect::<Vec<_>>()
    };
    assert!(path(&w, 0).contains("done"));
    assert_eq!(state(&mut w), [(true, true), (true, true), (false, false)]);
    assert_eq!(w.library.count(mark::SEEN), 2);
    w.undo(op);
    assert_eq!(state(&mut w), [(true, false), (true, false), (false, false)]);
    assert_eq!(w.library.count(mark::SEEN), 2);
}

#[test]
fn text_files_are_never_read_or_written_as_tags() {
    let mut w = World::new(&["readme.txt=dog,park"]);
    let plan = w.plan(&w.request(&["readme.txt"], Some("x"), false));
    assert_eq!((plan.units.len(), plan.untaggable), (0, 1));
    w.run(&w.request(&["readme.txt"], None, true));
    w.expect(&["done/readme.txt=dog,park"]);
}

#[test]
fn moving_takes_only_the_file_and_its_own_tags() {
    let mut w = World::new(&["cat.jpg", "dog.jpg", "dog.txt=a"]);
    let op = w.run(&w.request(&["cat.jpg", "dog.jpg"], Some("b"), true));
    w.expect(&["done/cat.jpg=cat.jpg", "done/cat.txt=b", "done/dog.jpg=dog.jpg", "done/dog.txt=b"]);
    assert!(w.library.rows(0, 2).iter().all(|r| r.moved && r.tagged));
    w.undo(op);
    w.expect(&["cat.jpg", "dog.jpg", "dog.txt=a"]);
    assert!(w.library.rows(0, 2).iter().all(|r| !r.moved));
}

#[test]
fn moving_one_of_two_files_leaves_the_other_with_its_tags() {
    let mut w = World::new(&["cat.jpg", "cat.psd", "cat.txt=dog", "done/cat.psd=older work"]);
    // done/ already has a cat, so the photo asks, and nothing of the other project is replaced.
    let mut request = w.request(&["cat.jpg"], None, true);
    let q = w.plan(&request).questions;
    assert_eq!((q.clash_count, q.replaceable, q.clashes[0].keep_both.as_str()), (1, 0, "cat (2).jpg"));
    request.clash = Some(Clash::Replace);
    w.run(&request);
    w.expect(&["cat.psd", "cat.txt=dog", "done/cat.psd=older work", "done/cat (2).jpg=cat.jpg", "done/cat (2).txt=dog"]);
}

#[test]
fn a_name_clash_asks_and_never_overwrites() {
    let start = ["cat.jpg=new", "cat.txt=n", "done/cat.jpg=old", "done/cat.txt=o"];
    let mut w = World::new(&start);
    let mut request = w.request(&["cat.jpg"], Some("m"), true);
    let q = w.plan(&request).questions;
    assert_eq!((q.clash_count, q.replaceable), (1, 1));

    request.clash = Some(Clash::Skip);
    let op = w.run(&request);
    w.expect(&["cat.jpg=new", "cat.txt=m", start[2], start[3]]);
    w.undo(op);

    request.clash = Some(Clash::KeepBoth);
    let op = w.run(&request);
    w.expect(&["done/cat.jpg=old", "done/cat.txt=o", "done/cat (2).jpg=new", "done/cat (2).txt=m"]);
    w.undo(op);
    w.expect(&start);
}

#[test]
fn files_with_the_same_name_in_one_move_do_not_collide() {
    let mut w = World::new(&["a.jpg", "done/a (2).png=x", "done/a.gif=y"]);
    w.run(&Request { clash: Some(Clash::KeepBoth), ..w.request(&["a.jpg"], None, true) });
    w.expect(&["done/a (2).png=x", "done/a (3).jpg=a.jpg", "done/a.gif=y"]);
}

#[test]
fn a_file_that_was_deleted_meanwhile_gets_no_tags() {
    let mut w = World::new(&["gone.jpg", "there.jpg"]);
    let plan = w.plan(&w.request(&["gone.jpg", "there.jpg"], Some("猫"), false));
    fs::remove_file(w.root.join("gone.jpg")).unwrap();
    let outcome = ops::run(&plan.units, &AtomicBool::new(false), |_| {});
    assert_eq!((outcome.done, outcome.failed.len()), (1, 1));
    assert!(outcome.failed[&0].contains("gone.jpg is no longer in the folder"), "{:?}", outcome.failed);
    w.expect(&["there.jpg", "there.txt=猫"]);
    let after = w.request(&["gone.jpg"], None, true);
    w.done(&plan.units[..0]);
    assert_eq!(ops::run(&w.plan(&after).units, &AtomicBool::new(false), |_| {}).done, 0);
}

#[test]
fn the_longest_names_still_get_a_number() {
    // 255 bytes for Linux, 255 characters for Windows.
    for stem in ["長".repeat(83) + "ab", "a".repeat(251)] {
        let name = format!("{stem}.jpg");
        let mut w = World::new(&[&name, "done/x"]);
        fs::write(w.root.join("done").join(&name), "other").unwrap();
        let request = Request { clash: Some(Clash::KeepBoth), ..w.request(&[&name], Some("旅行"), true) };
        w.run(&request);
        let mut there: Vec<_> = fs::read_dir(w.root.join("done")).unwrap().map(|e| e.unwrap().file_name()).collect();
        there.sort();
        let numbered = there.iter().filter(|n| n.to_string_lossy().contains(" (2).")).count();
        assert_eq!((there.len(), numbered), (4, 2), "{there:?}");
    }
}

#[test]
fn a_failure_halfway_puts_the_file_back() {
    let mut w = World::new(&["cat.jpg", "cat.txt=a"]);
    let plan = w.plan(&w.request(&["cat.jpg"], Some("b"), true));
    // Another program puts a file in the way after planning.
    fs::write(w.root.join("done/cat.txt"), "in the way").unwrap();
    let id = w.store.begin_operation("test", &plan.units).unwrap();
    let outcome = ops::run(&plan.units, &AtomicBool::new(false), |_| {});
    assert_eq!((outcome.done, outcome.failed.len()), (0, 1));
    w.expect(&["cat.jpg", "cat.txt=a", "done/cat.txt=in the way"]);
    w.store.finish_operation(id, [0]).unwrap();
    assert!(w.store.last_operation().unwrap().is_none());
}

#[test]
fn undo_leaves_files_alone_that_changed_since() {
    let mut w = World::new(&["cat.jpg", "dog.jpg"]);
    let op = w.run(&w.request(&["cat.jpg", "dog.jpg"], Some("a"), false));
    fs::write(w.root.join("cat.txt"), "edited elsewhere").unwrap();
    let steps = w.store.operation(op).unwrap();
    let failed = ops::undo(&steps, &AtomicBool::new(false), |_| {}).failed;
    assert!(failed.len() == 1 && failed[0].contains("changed by another program"), "{failed:?}");
    w.expect(&["cat.jpg", "cat.txt=edited elsewhere", "dog.jpg"]);
}

#[test]
fn what_could_not_be_undone_can_be_tried_again() {
    let mut w = World::new(&["cat.jpg", "dog.jpg"]);
    let tag = w.root.join("cat.txt");
    let undo = |w: &mut World| {
        let last = w.store.last_operation().unwrap().expect("something to undo");
        let units = w.store.operation(last.id).unwrap();
        w.store.finish_undo(&last, units.len(), &ops::undo(&units, &AtomicBool::new(false), |_| {})).unwrap();
    };
    w.run(&w.request(&["cat.jpg", "dog.jpg"], Some("a"), false));
    fs::write(&tag, "edited elsewhere").unwrap();
    undo(&mut w);
    w.expect(&["cat.jpg", "cat.txt=edited elsewhere", "dog.jpg"]);
    fs::write(&tag, "a").unwrap();
    undo(&mut w);
    w.expect(&["cat.jpg", "dog.jpg"]);
    assert!(w.store.last_operation().unwrap().is_none());

    // Something that can never be undone does not stand in the way of older changes for good.
    w.run(&w.request(&["dog.jpg"], Some("old"), false));
    w.run(&w.request(&["cat.jpg"], Some("a"), false));
    fs::write(&tag, "edited elsewhere").unwrap();
    undo(&mut w);
    undo(&mut w);
    undo(&mut w);
    w.expect(&["cat.jpg", "cat.txt=edited elsewhere", "dog.jpg"]);
}

#[test]
fn undo_can_be_cancelled_and_goes_on_with_the_rest() {
    let mut w = World::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let op = w.run(&w.request(&["a.jpg", "b.jpg", "c.jpg"], Some("x"), false));
    // It counts as often as one likes, also at once, and never as a try that failed.
    for (stop_after, left) in [(1, 2), (0, 2), (0, 2)] {
        let last = w.store.last_operation().unwrap().unwrap();
        let units = w.store.operation(last.id).unwrap();
        let cancel = AtomicBool::new(stop_after == 0);
        let undone = ops::undo(&units, &cancel, |done| cancel.store(done == stop_after, Relaxed));
        assert!(undone.cancelled && undone.failed.is_empty() && undone.left.len() == left);
        w.store.finish_undo(&last, units.len(), &undone).unwrap();
        w.expect(&["a.jpg", "b.jpg", "b.txt=x", "c.jpg", "c.txt=x"]);
    }
    w.undo(op);
    w.expect(&["a.jpg", "b.jpg", "c.jpg"]);
}

#[test]
fn a_crash_at_any_step_can_be_undone() {
    let start = ["cat.jpg", "cat.mp4", "cat.txt=dog"];
    for crash_after in 0..=6 {
        let mut w = World::new(&start);
        let request = Request { shared: Some(Shared::Rename), ..w.request(&["cat.mp4"], Some("dog,park"), true) };
        let plan = w.plan(&request);
        let id = w.store.begin_operation("test", &plan.units).unwrap();
        let steps = &plan.units[0].steps;
        assert_eq!(steps.len(), 6, "{steps:?}");
        for step in steps.iter().take(crash_after) {
            match step {
                Step::Write { path, after, .. } => fs::write(path, after).unwrap(),
                Step::Move { from, to } => fs::rename(from, to).unwrap(),
                Step::Recycle { path } => fs::remove_file(path).unwrap(),
                Step::Create { .. } | Step::Folder { .. } => unreachable!("nothing is made here"),
            }
        }
        // Files it was still writing, in both folders, and similar ones that are none of its business.
        let own = std::process::id();
        for name in [format!(".tag-appender-{own}-7.tmp"), format!("done/.tag-appender-{own}-8.tmp")] {
            fs::write(w.root.join(name), "half").unwrap();
        }
        let foreign = [format!(".tag-appender-{}-7.tmp", own + 1), format!(".tag-appender-{own}-notes.tmp")];
        foreign.iter().for_each(|name| fs::write(w.root.join(name), "").unwrap());
        // Next start: work out what happened, then undo it.
        let cut_short = w.store.interrupted().unwrap();
        assert_eq!(cut_short.iter().map(|o| o.id).collect::<Vec<_>>(), [id]);
        let left = ops::recover(w.store.operation(id).unwrap(), cut_short[0].process);
        w.store.replace_steps(id, &left).unwrap();
        w.undo(id);
        for name in foreign {
            fs::remove_file(w.root.join(name)).expect("files of others stay");
        }
        w.expect(&start);
        assert!(w.store.interrupted().unwrap().is_empty());
    }
}

#[test]
fn undoing_a_move_keeps_the_tags() {
    let mut w = World::new(&["cat.jpg", "cat.txt=a"]);
    w.run(&w.request(&["cat.jpg"], Some("b"), true));
    let id = 0;
    let now = w.library.path(id).unwrap();
    let from = w.store.moved_from(now.to_str().unwrap()).unwrap().unwrap();
    let unit = ops::plan_return(&w.library, id, Path::new(&from)).unwrap();
    assert_eq!(ops::run(std::slice::from_ref(&unit), &AtomicBool::new(false), |_| {}).failed, BTreeMap::new());
    assert!(w.library.row(id).unwrap().moved);
    w.done(&[unit]);
    assert!(!w.library.row(id).unwrap().moved);
    w.expect(&["cat.jpg", "cat.txt=b"]);
    assert_eq!(w.library.find(&w.root.join("cat.jpg")), Some(0));
}

#[test]
fn renames_a_tag_in_every_file() {
    let mut w = World::new(&["a.jpg", "a.txt=x,z", "b.jpg", "b.txt=y", "c.jpg", "c.txt=notes\nhere"]);
    let request = Request {
        ids: vec![0, 1, 2],
        edit: Some(Edit::Replace { from: "x".into(), to: Some("y".into()) }),
        ..Default::default()
    };
    w.run(&request);
    w.expect(&["a.jpg", "a.txt=y,z", "b.jpg", "b.txt=y", "c.jpg", "c.txt=notes\nhere"]);
}

#[test]
fn counts_tags_over_many_files() {
    let w = World::new(&["a.jpg", "a.txt=x,y", "b.jpg", "b.txt=y", "c.jpg", "d.jpg", "d.txt=notes\nhere", "readme.txt=y"]);
    let counts = ops::count_tags(&w.library, &[0, 1, 2, 3, 4], || false).unwrap();
    assert_eq!((counts.total, counts.without_tag_file), (5, 2));
    assert_eq!(counts.tags, [("x".to_string(), 1), ("y".to_string(), 2)]);
    assert_eq!(ops::count_tags(&w.library, &[0, 1], || true), None);
    let none = AtomicBool::new(false);
    assert_eq!(ops::files_with_tag(&w.library, "y", &none, |_, _| {}), [0, 1]);
}

/// Needs a second drive, which most Linux systems have at /dev/shm.
#[cfg(target_os = "linux")]
#[test]
fn moves_to_another_drive() {
    use std::os::unix::fs::MetadataExt;
    let Ok(other) = tempfile::tempdir_in("/dev/shm") else { return };
    let mut w = World::new(&["cat.jpg", "cat.txt=a"]);
    if fs::metadata(other.path()).unwrap().dev() == fs::metadata(&w.root).unwrap().dev() {
        return;
    }
    let modified = fs::metadata(w.root.join("cat.jpg")).unwrap().modified().unwrap();
    let op = w.run(&Request { move_to: Some(other.path().to_owned()), ..w.request(&["cat.jpg"], None, false) });
    assert_eq!(fs::read_to_string(other.path().join("cat.jpg")).unwrap(), "cat.jpg");
    assert_eq!(fs::metadata(other.path().join("cat.jpg")).unwrap().modified().unwrap(), modified);
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 2, "no temporary files are left");
    w.expect(&[]);
    w.undo(op);
    w.expect(&["cat.jpg", "cat.txt=a"]);
}

/// Uses the real Recycle Bin, so it runs where that is safe: on the build machines.
#[test]
#[ignore = "touches the Recycle Bin"]
fn replacing_sends_the_old_file_to_the_recycle_bin() {
    let start = ["cat.jpg=new", "done/cat.jpg=old", "done/cat.txt=o"];
    let mut w = World::new(&start);
    let op = w.run(&Request { clash: Some(Clash::Replace), ..w.request(&["cat.jpg"], Some("m"), true) });
    w.expect(&["done/cat.jpg=new", "done/cat.txt=m"]);
    w.undo(op);
    w.expect(&start);
}

/// Another way to write the path of the same folder.
fn other_name(root: PathBuf) -> PathBuf {
    #[cfg(windows)]
    return root.to_str().unwrap().to_uppercase().into();
    #[cfg(unix)]
    {
        let link = root.with_file_name("link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        link
    }
}

#[test]
fn moving_to_the_same_folder_by_another_name_leaves_files_where_they_are() {
    for answer in [None, Some(Clash::KeepBoth), Some(Clash::Replace)] {
        let mut w = World::new(&["cat.jpg"]);
        let same = other_name(w.root.clone());
        w.run(&Request { clash: answer, move_to: Some(same), ..w.request(&["cat.jpg"], Some("a"), false) });
        w.expect(&["cat.jpg", "cat.txt=a"]);
    }
}

/// The Recycle Bin remembers the real path, which may be written differently from the one the folder was opened by.
#[test]
#[ignore = "touches the Recycle Bin"]
fn files_come_back_from_the_recycle_bin_whatever_the_folder_is_called() {
    let start = ["cat.jpg=new", "done/cat.jpg=old", "done/cat.txt=o"];
    let mut w = World::reached_by(&start, other_name);
    let op = w.run(&Request { clash: Some(Clash::Replace), ..w.request(&["cat.jpg"], Some("m"), true) });
    w.undo(op);
    w.expect(&start);
}

#[test]
#[ignore = "touches the Recycle Bin"]
fn a_new_file_has_its_own_name_and_the_tags_of_the_original() {
    let mut w = World::new(&["夏の夜.psd", "夏の夜.txt=海, ポスター", "z.jpg"]);
    let first = w.save("夏の夜.psd", &[("Луна", "png"), ("قمر", "png")]);
    let second = w.save("夏の夜.psd", &[("Луна", "png")]);
    let after = [
        "夏の夜.psd",
        "夏の夜.txt=海, ポスター",
        "夏の夜 - Луна.png",
        "夏の夜 - Луна.txt=海, ポスター",
        "夏の夜 - قمر.png",
        "夏の夜 - قمر.txt=海, ポスター",
        "z.jpg",
    ];
    w.expect(&[after.as_slice(), &["夏の夜 - Луна (2).png", "夏の夜 - Луна (2).txt=海, ポスター"]].concat());
    assert_eq!(w.listed(), ["z.jpg", "夏の夜.psd", "夏の夜 - Луна (2).png", "夏の夜 - Луна.png", "夏の夜 - قمر.png"]);
    let row = w.library.row(2).unwrap();
    assert!(row.new && row.tagged && !row.seen);
    w.library.set(2, SEEN, true);
    assert!(!w.library.row(2).unwrap().new);

    w.undo(second);
    w.expect(&after);
    w.undo(first);
    w.expect(&["夏の夜.psd", "夏の夜.txt=海, ポスター", "z.jpg"]);
}

#[test]
fn a_new_file_never_shares_a_tag_file_or_replaces_anything() {
    let taken = ["cat.jpg", "cat - copy.gif", "cat - copy (2).txt=notes\nhere", "cat - copy (3).png=mine"];
    let mut w = World::new(&taken);
    w.save("cat.jpg", &[("copy", "png"), ("copy", "png")]);
    w.expect(&[taken.as_slice(), &["cat - copy (4).png", "cat - copy (5).png"]].concat());

    // Notes are not tags, and the tags of a text file have no place.
    let start = ["a.jpg", "a.txt=notes\nhere", "b.txt=x,y", "c.jpg", "c.txt= "];
    let mut w = World::new(&start);
    w.save("a.jpg", &[("1", "png")]);
    w.save("b.txt", &[("1", "png")]);
    w.save("c.jpg", &[("1", "png")]);
    w.expect(&[start.as_slice(), &["a - 1.png", "b - 1.png", "c - 1.png"]].concat());
}

#[test]
fn any_name_of_a_layer_makes_a_name_of_a_file() {
    let long = format!("{}.psd", "あ".repeat(if cfg!(windows) { 250 } else { 80 }));
    let mut w = World::new(&["a.psd", &long]);
    let names = ["Front/Back", "12:30 \\ \"Big\"?", " two\rlines\t", "end...", "<>*", "\0", "🌙 Ay", "v1.5"];
    w.save("a.psd", &names.map(|n| (n, "png")));
    w.save(&long, &[(&"ж".repeat(300), "png"), (&"ж".repeat(300), "png")]);
    let made: Vec<String> = w.files().into_keys().filter(|n| n.starts_with("a - ")).collect();
    let expected = ["12-30 - Big", "Front-Back", "copy (2)", "copy", "end", "two lines", "v1.5", "🌙 Ay"];
    assert_eq!(made, expected.map(|n| format!("a - {n}.png")));
    let long: Vec<String> = w.files().into_keys().filter(|n| n.starts_with('あ') && n.ends_with(".png")).collect();
    assert_eq!(long.len(), 2, "{long:?}");
    assert!(long.iter().all(|n| n.contains("ああ - жж")), "both parts can still be seen: {long:?}");
}

#[test]
#[ignore = "touches the Recycle Bin"]
fn undo_leaves_a_new_file_alone_that_was_changed_since() {
    let start = ["cat.jpg", "cat.txt=a"];
    let mut w = World::new(&start);
    let saved = w.save("cat.jpg", &[("copy", "png")]);
    let new = w.root.join("cat - copy.png");
    fs::write(&new, "painted over").unwrap();
    let undone = ops::undo(&w.store.operation(saved).unwrap(), &AtomicBool::new(false), |_| {});
    assert_eq!(undone.failed, ["cat - copy.png was changed by another program in the meantime"]);
    w.expect(&[start.as_slice(), &["cat - copy.png=painted over", "cat - copy.txt=a"]].concat());

    // One that is gone already is no problem.
    fs::remove_file(new).unwrap();
    w.undo(saved);
    w.expect(&start);
}

#[test]
#[ignore = "touches the Recycle Bin"]
fn a_crash_while_saving_can_be_undone() {
    let start = ["cat.jpg", "cat.txt=a"];
    for crash_after in 0..=4 {
        let mut w = World::new(&start);
        let mut units = create::plan(&w.library, &[w.new_file("cat.jpg", "1", "png")], None).unwrap();
        let id = w.store.begin_operation("test", &units).unwrap();
        let done = |step| crash_after >= step;
        let (new, half) = (w.root.join("cat - 1.png"), w.root.join(format!(".tag-appender-{}-9.tmp", std::process::id())));
        if done(1) {
            fs::write(&half, "all").unwrap();
        }
        if done(2) {
            units[0].steps[0] = Step::Create { path: new.clone(), stamp: Some(Stamp::of(&half).unwrap()) };
            w.store.note_step(id, 0, 0, &units[0].steps[0]).unwrap();
        }
        if done(3) {
            fs::rename(&half, &new).unwrap();
        }
        if done(4) {
            fs::write(w.root.join("cat - 1.txt"), "a").unwrap();
        }
        let left = ops::recover(w.store.operation(id).unwrap(), std::process::id());
        w.store.replace_steps(id, &left).unwrap();
        w.undo(id);
        w.expect(&start);
    }
}

#[test]
fn what_goes_wrong_while_saving_leaves_nothing_behind() {
    let w = World::new(&["cat.jpg", "cat.txt=a"]);
    let new = [w.new_file("cat.jpg", "1", "png"), w.new_file("cat.jpg", "2", "png")];
    let plan = || create::plan(&w.library, &new, None).unwrap();
    let write = |at: usize, to: &Path| {
        fs::write(to, "half")?;
        anyhow::ensure!(at > 0, "the disk is full");
        Ok(())
    };
    let outcome = create::run(&mut plan(), 1, &AtomicBool::new(false), write, |_, _, _| Ok(()));
    assert_eq!((outcome.done, outcome.failed), (1, BTreeMap::from([(0, "Could not save cat - 1.png: the disk is full".into())])));
    w.expect(&["cat.jpg", "cat.txt=a", "cat - 2.png=half", "cat - 2.txt=a"]);

    let cancel = AtomicBool::new(false);
    let write = |_: usize, to: &Path| {
        fs::write(to, "half")?;
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        anyhow::bail!("stopped")
    };
    let outcome = create::run(&mut plan(), 2, &cancel, write, |_, _, _| Ok(()));
    assert!(outcome.cancelled && outcome.done == 0 && outcome.failed.values().all(|e| e == "cancelled"));
    w.expect(&["cat.jpg", "cat.txt=a", "cat - 2.png=half", "cat - 2.txt=a"]);
}

#[test]
fn files_come_and_go_in_a_filtered_list() {
    let mut w = World::new(&["a.jpg", "b.jpg", "c.gif", "d.jpg"]);
    w.library.set_filter(Filter { text: "jpg".into(), only: Some([0, 2, 3].into()), ..Default::default() });
    assert_eq!(w.listed(), ["a.jpg", "d.jpg"]);
    let at = |name: &str| w.root.join(name);
    let new = [(3, at("e.jpg")), (0, at("f.jpg")), (0, at("g.png")), (1, at("h.jpg"))];
    let shift = w.library.insert(&new);
    assert_eq!([0, 1, 2, 3].map(|id| shift.now(id)), [Some(0), Some(3), Some(5), Some(6)]);
    assert_eq!(w.listed(), ["a.jpg", "f.jpg", "d.jpg", "e.jpg"], "h.jpg was made from one without the tag");
    let shift = w.library.remove(&[1, 2, 7]);
    assert_eq!([0, 1, 2, 3, 6, 7].map(|id| shift.now(id)), [Some(0), None, None, Some(1), Some(4), None]);
    assert_eq!(w.listed(), ["a.jpg", "d.jpg"]);
    w.library.insert(&[(1, at("i.jpg")), (3, at("j.jpg"))]);
    assert_eq!(w.listed(), ["a.jpg", "j.jpg", "d.jpg"], "j.jpg was made from c.gif, which has the tag");

    // What gets tags stays in a list of untagged files, until the list is made again.
    w.library.set_filter(Filter { tagged: Some(false), ..Default::default() });
    w.library.set(6, mark::TAGGED, true);
    w.library.insert(&[(0, at("犬.png"))]);
    assert_eq!(w.listed(), ["a.jpg", "犬.png", "b.jpg", "i.jpg", "h.jpg", "c.gif", "j.jpg", "d.jpg"]);
    let shift = w.library.remove(&[1]);
    assert_eq!(shift.now(7), Some(6));
    w.library.set_filter(Filter::default());
    let listed = w.listed();
    assert_eq!(listed, ["a.jpg", "b.jpg", "i.jpg", "h.jpg", "c.gif", "j.jpg", "d.jpg"]);
    for (id, name) in listed.iter().enumerate() {
        assert_eq!(w.library.sharing(&at(name)), [id as u32]);
    }
}

#[test]
fn a_new_file_gets_the_name_that_was_typed() {
    let mut w = World::new(&["cat.jpg", "cat.txt=a", "dog.gif"]);
    let whole = |name: &str| New { original: w.root.join("cat.jpg"), name: Name::Whole(name.into()), extension: "png" };
    let long = "я".repeat(300);
    let typed = ["夏の夜", "two.PNG", "v1.5", "..hidden", "a/b", "  ", "cat", "dog", &long, "夏の夜"];
    w.save_in(None, &typed.map(whole));
    let mut made: Vec<String> = w.files().into_keys().filter(|n| n.ends_with(".png")).collect();
    let long = made.iter().position(|n| n.starts_with("яяя")).map(|at| made.remove(at)).unwrap();
    assert!(long.len() > 200, "{long}");
    let expected = ["a-b", "cat (2)", "dog (2)", "hidden", "picture", "two", "v1.5", "夏の夜 (2)", "夏の夜"];
    assert_eq!(made, expected.map(|n| format!("{n}.png")));
}

#[test]
fn new_files_do_not_share_tags_with_files_that_are_not_listed() {
    // Files that were moved are listed at their new place, but not the others there.
    let w = World::new(&["cat.jpg", "cat.txt=猫", "done/cat.webp", "done/犬.webp"]);
    let elsewhere = tempfile::tempdir().unwrap();
    fs::write(elsewhere.path().join("cat.gif"), "").unwrap();
    let name = |library: &Library, folder: &Path| {
        name_of(&create::plan(library, &[w.new_file("cat.jpg", "", "png")], Some(folder)).unwrap()[0].made.as_ref().unwrap().1)
    };
    let mut library = w.library.clone();
    for folder in [w.root.join("done"), elsewhere.path().to_owned()] {
        assert_eq!(name(&library, &folder), "cat (2).png");
    }
    library.relocate(&[(0, elsewhere.path().join("bird.jpg"))]);
    assert_eq!(name(&library, elsewhere.path()), "cat (2).png");
}

#[test]
#[ignore = "touches the Recycle Bin"]
fn new_files_can_go_to_another_folder_which_undo_removes_if_it_is_empty() {
    let start = ["cat.jpg", "cat.txt=猫", "dog.jpg", "done/cat.jpg"];
    let mut w = World::new(&start);
    let exports = w.root.join("Exports");
    let new = |w: &World| ["cat.jpg", "dog.jpg", "done/cat.jpg"].map(|name| w.new_file(name, "", "png"));
    let first = w.save_in(Some(&exports), &new(&w));
    // The names of the originals are free there.
    let made = ["Exports/cat.png=cat.png", "Exports/cat.txt=猫", "Exports/dog.png=dog.png", "Exports/cat (2).png=cat (2).png"];
    w.expect(&[start.as_slice(), &made].concat());
    let second = w.save_in(Some(&exports), &[w.new_file("dog.jpg", "", "png")]);
    w.undo(second);
    w.expect(&[start.as_slice(), &made].concat());
    w.undo(first);
    w.expect(&start);
    assert!(!exports.exists());

    let third = w.save_in(Some(&exports), &new(&w));
    fs::write(exports.join("mine.txt"), "x").unwrap();
    w.undo(third);
    w.expect(&[start.as_slice(), &["Exports/mine.txt=x"]].concat());
}

#[test]
fn a_folder_that_cannot_be_used_is_a_problem_of_its_own() {
    let w = World::new(&["cat.jpg", "taken"]);
    let run = |folder: &Path, fail: bool| {
        let mut units = create::plan(&w.library, &[w.new_file("cat.jpg", "", "png")], Some(folder)).unwrap();
        let write = |_: usize, to: &Path| {
            anyhow::ensure!(!fail, "the disk is full");
            Ok(fs::write(to, "x")?)
        };
        let outcome = create::run(&mut units, 1, &AtomicBool::new(false), write, |_, _, _| Ok(()));
        outcome.failed.into_values().next()
    };
    let gone = w.root.join("gone/deeper");
    assert!(run(&gone, false).unwrap().starts_with(&format!("Could not make the folder {}", gone.display())));
    assert!(run(&w.root.join("taken"), false).is_some(), "it is a file");
    let new = w.root.join("Exports");
    assert_eq!(run(&new, true).unwrap(), "Could not save cat.png: the disk is full");
    assert!(!new.exists());
}

#[test]
fn many_files_are_saved_at_once() {
    let names: Vec<String> = (0..60).map(|n| format!("{n:02}.jpg")).collect();
    let mut w = World::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let new: Vec<_> = names.iter().map(|n| w.new_file(n, "", "webp")).collect();
    w.save_in(None, &new);
    let made = w.files().into_iter().filter(|(n, _)| n.ends_with(".webp")).collect::<Vec<_>>();
    assert_eq!(made.len(), 60);
    assert!(made.iter().all(|(name, content)| name == content && name.ends_with(" - copy.webp")));
    assert_eq!(w.listed()[..4], ["00.jpg", "00 - copy.webp", "01.jpg", "01 - copy.webp"]);
}
