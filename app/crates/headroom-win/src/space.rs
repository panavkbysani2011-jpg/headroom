//! Where space goes. Reads names and sizes of a folder or a whole drive. Opens no file and changes nothing.

use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

/// Files that are elsewhere, such as links and those only in the cloud, take no room here.
pub(crate) const ELSEWHERE: u32 = 0x0000_0400 | 0x0000_1000 | 0x0004_0000 | 0x0040_0000;
const LARGE: u64 = 100 << 20;
const MOST: usize = 60;
/// Smaller things are only counted.
const SMALL: u64 = 1 << 20;
/// Folders in folders. Deeper ones are added up without a list.
const DEEPEST: usize = 60;

/// A folder or a file, with all that is in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub name: String,
    pub size: u64,
    pub files: u64,
    pub folder: bool,
    /// Windows does not let this account look into it.
    pub closed: bool,
    /// Largest first.
    pub inside: Vec<Place>,
    /// How many things here are too small to be listed, and what they hold together.
    pub small: (u32, u64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    pub root: PathBuf,
    pub tree: Place,
    pub large: Vec<(PathBuf, u64)>,
    /// Name, how to empty it, folder and size.
    pub caches: Vec<(&'static str, &'static str, PathBuf, u64)>,
}

/// Folders where well-known apps keep copies they can make again, and the safe way to empty each.
const CACHES: [(&str, &str, &str); 11] = [
    (
        "Chrome",
        r"Google\Chrome\User Data\Default\Cache",
        "In Chrome press Ctrl+Shift+Delete and choose only cached images and files.",
    ),
    (
        "Edge",
        r"Microsoft\Edge\User Data\Default\Cache",
        "In Edge press Ctrl+Shift+Delete and choose only cached images and files.",
    ),
    (
        "Brave",
        r"BraveSoftware\Brave-Browser\User Data\Default\Cache",
        "In Brave press Ctrl+Shift+Delete and choose only cached images and files.",
    ),
    (
        "Firefox",
        r"Mozilla\Firefox\Profiles",
        "In Firefox open Settings, Privacy, Clear data, and choose only cached content.",
    ),
    (
        "Spotify",
        r"Spotify\Storage",
        "In Spotify open Settings, Storage, Clear cache. Downloaded songs stay.",
    ),
    (
        "Teams",
        r"Packages\MSTeams_8wekyb3d8bbwe\LocalCache",
        "In Windows Settings open Apps, Teams, Advanced options, Reset. You sign in again afterwards.",
    ),
    (
        "Windows' store of graphics",
        r"D3DSCache",
        "In Windows Settings open Storage, Temporary files, DirectX Shader Cache.",
    ),
    (
        "NVIDIA's store of graphics",
        r"NVIDIA\DXCache",
        "Games fill it again. In Windows Settings open Storage, Temporary files.",
    ),
    (
        "Python packages",
        r"pip\Cache",
        "For programmers. In a terminal: pip cache purge",
    ),
    (
        "Node packages",
        r"npm-cache",
        "For programmers. In a terminal: npm cache clean --force",
    ),
    (
        "Crash reports",
        r"CrashDumps",
        "Headroom's page Old temporary files moves the old ones.",
    ),
];

/// How much was counted so far. Another thread may look at it at any time.
#[derive(Debug, Default)]
pub struct Counted {
    files: AtomicUsize,
    bytes: AtomicU64,
}

impl Counted {
    fn add(&self, bytes: u64) {
        self.files.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Files and bytes.
    pub fn so_far(&self) -> (usize, u64) {
        (
            self.files.load(Ordering::Relaxed),
            self.bytes.load(Ordering::Relaxed),
        )
    }
}

/// Gives every file below a folder with what the folder's own list says about it, so no file is opened. An error is a
/// folder that stays closed. Ends early when `stop` is set.
pub(crate) fn below(
    folder: &Path,
    stop: &AtomicBool,
    mut each: impl FnMut(io::Result<(&fs::DirEntry, fs::Metadata)>),
) {
    let mut todo = vec![folder.to_path_buf()];
    while let Some(folder) = todo.pop() {
        let list = match fs::read_dir(&folder) {
            Ok(list) => list,
            Err(error) => {
                each(Err(error));
                continue;
            }
        };
        for entry in list.flatten() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let facts = entry.metadata().ok();
            let Some(facts) = facts.filter(|f| f.file_attributes() & ELSEWHERE == 0) else {
                continue;
            };
            if facts.is_dir() {
                todo.push(entry.path());
            } else {
                each(Ok((&entry, facts)));
            }
        }
    }
}

fn walk(folder: &Path, stop: &AtomicBool, seen: &Counted, large: &mut Vec<(PathBuf, u64)>) -> u64 {
    let mut size = 0;
    below(folder, stop, |one| {
        let Ok((entry, facts)) = one else { return };
        seen.add(facts.len());
        size += facts.len();
        if facts.len() >= LARGE {
            large.push((entry.path(), facts.len()));
        }
    });
    size
}

/// Reads one folder and everything in it. Things below [`SMALL`] only count, so the whole map of a drive stays small.
fn map(
    folder: &Path,
    deep: usize,
    (stop, seen): (&AtomicBool, &Counted),
    large: &mut Vec<(PathBuf, u64)>,
) -> Place {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    let mut place = Place {
        name: name.to_string_lossy().into(),
        folder: true,
        ..Default::default()
    };
    if deep >= DEEPEST {
        place.size = walk(folder, stop, seen, large);
        return place;
    }
    let Ok(list) = fs::read_dir(folder) else {
        place.closed = true;
        return place;
    };
    for entry in list.flatten() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // From the folder's own list, so no file is opened.
        let Ok(facts) = entry.metadata() else {
            continue;
        };
        if facts.file_attributes() & ELSEWHERE != 0 {
            continue;
        }
        let one = if facts.is_dir() {
            map(&entry.path(), deep + 1, (stop, seen), large)
        } else {
            seen.add(facts.len());
            if facts.len() >= LARGE {
                large.push((entry.path(), facts.len()));
            }
            Place {
                name: entry.file_name().to_string_lossy().into(),
                size: facts.len(),
                files: 1,
                ..Default::default()
            }
        };
        place.size += one.size;
        place.files += one.files;
        if one.size >= SMALL || one.closed {
            place.inside.push(one);
        } else {
            place.small.0 += 1;
            place.small.1 += one.size;
        }
    }
    place.inside.sort_by_key(|p| std::cmp::Reverse(p.size));
    place.inside.shrink_to_fit();
    place
}

/// Everything under `root`. With `caches`, `root` is the person's own folder. `seen` counts while it works.
/// None if it was stopped or the folder cannot be read. Runs behind everything else, so nobody feels it.
pub fn space(root: &Path, caches: bool, stop: &AtomicBool, seen: &Counted) -> Option<Space> {
    // SAFETY: our own thread, which only does this. If it fails the reading is merely less polite.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    let mut found = Space {
        root: root.to_path_buf(),
        ..Default::default()
    };
    found.tree = map(root, 0, (stop, seen), &mut found.large);
    if caches {
        let local = root.join(r"AppData\Local");
        for (name, place, how) in CACHES {
            let folder = local.join(place);
            let size = walk(&folder, stop, &Counted::default(), &mut Vec::new());
            if size >= 10 << 20 {
                found.caches.push((name, how, folder, size));
            }
        }
    }
    // SAFETY: as above.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    found.large.sort_by_key(|f| std::cmp::Reverse(f.1));
    found.large.truncate(MOST);
    found.caches.sort_by_key(|f| std::cmp::Reverse(f.3));
    (!stop.load(Ordering::Relaxed) && !found.tree.closed).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_added_and_links_are_not_followed() {
        let base = std::env::temp_dir().join(format!("headroom-space-{}", std::process::id()));
        fs::create_dir_all(base.join(r"a\deep")).expect("made");
        fs::create_dir_all(base.join("b")).expect("made");
        fs::write(base.join(r"a\deep\one"), vec![0; 3000]).expect("written");
        fs::write(base.join(r"b\two"), vec![0; 500]).expect("written");
        fs::write(base.join("loose"), vec![0; 7]).expect("written");
        // A file that says it is large without using the space.
        fs::File::create(base.join(r"b\big"))
            .and_then(|f| f.set_len(LARGE))
            .expect("made");
        let done = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([base.join("link"), base.join("a")])
            .output()
            .expect("runs");
        assert!(done.status.success());
        let (stop, seen) = (AtomicBool::new(false), Counted::default());
        let found = space(&base, false, &stop, &seen).expect("not stopped");
        let tree = &found.tree;
        assert_eq!((tree.size, tree.files), (LARGE + 3507, 4));
        assert_eq!(tree.inside.len(), 1, "only what is worth a line");
        let (b, big) = (&tree.inside[0], &tree.inside[0].inside[0]);
        assert_eq!(
            (b.name.as_str(), b.folder, b.size),
            ("b", true, LARGE + 500)
        );
        assert_eq!(
            (big.name.as_str(), big.folder, big.size),
            ("big", false, LARGE)
        );
        assert_eq!((tree.small, b.small), ((2, 3007), (1, 500)));
        assert_eq!(found.large, [(base.join(r"b\big"), LARGE)]);
        assert_eq!(seen.so_far(), (4, LARGE + 3507));
        stop.store(true, Ordering::Relaxed);
        assert!(space(&base, false, &stop, &seen).is_none());
        fs::remove_dir(base.join("link")).expect("link removed");
        fs::remove_dir_all(&base).expect("removed");
    }
}
