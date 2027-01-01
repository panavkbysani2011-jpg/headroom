//! What people who write code look for: ports, projects and PATH. Everything is read after a click, and nothing in a
//! project is changed.

use crate::{
    process, registry,
    space::{ELSEWHERE, below},
};
use headroom_core::develop::{Again, CACHES, Cache, Entry, Port, TOOLS, Work, again, path, places};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::SystemTime,
};
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP_STATE_ESTAB, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_CLASS, TCP_TABLE_OWNER_PID_CONNECTIONS, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    System::{
        Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        Threading::CREATE_NO_WINDOW,
    },
    UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
        SHFileOperationW,
    },
};

/// One table of Windows as bytes: a number of rows, then the rows. `kind` says which connections are wanted.
pub(crate) fn table(family: u32, kind: TCP_TABLE_CLASS) -> Vec<u8> {
    let mut size = 0;
    for _ in 0..5 {
        let mut data = vec![0u8; size as usize];
        // SAFETY: `size` is that of `data`.
        let result =
            unsafe { GetExtendedTcpTable(data.as_mut_ptr().cast(), &mut size, 0, family, kind, 0) };
        match result {
            0 => return data,
            // New ones may come between two questions.
            ERROR_INSUFFICIENT_BUFFER => size += 512,
            _ => break,
        }
    }
    Vec::new()
}

pub(crate) fn rows<T: Copy>(data: &[u8]) -> Vec<T> {
    let Some((count, rest)) = data.split_first_chunk::<4>() else {
        return Vec::new();
    };
    let count = (u32::from_ne_bytes(*count) as usize).min(rest.len() / size_of::<T>().max(1));
    (0..count)
        // SAFETY: the row lies inside the data, as counted above, and is made only of numbers.
        .map(|i| unsafe { rest.as_ptr().cast::<T>().add(i).read_unaligned() })
        .collect()
}

/// Which programs talk to each other over a connection that stays inside this laptop, by their numbers.
pub fn talks() -> Vec<(u32, u32)> {
    const TALKING: u32 = MIB_TCP_STATE_ESTAB as u32;
    let kind = TCP_TABLE_OWNER_PID_CONNECTIONS;
    // Both ends are in the list, each with its own port and that of the other.
    let old = rows::<MIB_TCPROW_OWNER_PID>(&table(u32::from(AF_INET), kind));
    let old = old.iter().filter(|r| r.dwState == TALKING);
    let old = old.filter(|r| r.dwLocalAddr.to_ne_bytes()[0] == 127);
    let mut ends: HashMap<(u32, u32), u32> = old
        .map(|r| ((r.dwLocalPort, r.dwRemotePort), r.dwOwningPid))
        .collect();
    let new = rows::<MIB_TCP6ROW_OWNER_PID>(&table(u32::from(AF_INET6), kind));
    let new = new.iter().filter(|r| r.dwState == TALKING);
    let new = new.filter(|r| std::net::Ipv6Addr::from(r.ucLocalAddr).is_loopback());
    ends.extend(new.map(|r| ((r.dwLocalPort, r.dwRemotePort), r.dwOwningPid)));
    let mut pairs: Vec<(u32, u32)> = { ends.iter() }
        .filter_map(|((here, there), pid)| Some((*pid, *ends.get(&(*there, *here))?)))
        .filter(|(a, b)| a < b)
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// Port, process, and whether others in the network can reach it.
fn listeners() -> Vec<(u16, u32, bool)> {
    let port = |raw: u32| u16::from_be(raw as u16);
    let mut all: Vec<(u16, u32, bool)> =
        rows::<MIB_TCPROW_OWNER_PID>(&table(u32::from(AF_INET), TCP_TABLE_OWNER_PID_LISTENER))
            .iter()
            .map(|r| {
                (
                    port(r.dwLocalPort),
                    r.dwOwningPid,
                    r.dwLocalAddr.to_ne_bytes()[0] != 127,
                )
            })
            .collect();
    for r in
        rows::<MIB_TCP6ROW_OWNER_PID>(&table(u32::from(AF_INET6), TCP_TABLE_OWNER_PID_LISTENER))
    {
        let own = std::net::Ipv6Addr::from(r.ucLocalAddr).is_loopback();
        all.push((port(r.dwLocalPort), r.dwOwningPid, !own));
    }
    // The same port for both kinds of address is one line. Reachable wins.
    let mut one: BTreeMap<(u16, u32), bool> = BTreeMap::new();
    for (port, pid, open) in all {
        *one.entry((port, pid)).or_default() |= open;
    }
    one.into_iter()
        .map(|((port, pid), open)| (port, pid, open))
        .collect()
}

/// Every program that waits at a port, by port.
pub fn ports() -> Vec<Port> {
    let seen = process::everything().unwrap_or_default();
    let by: HashMap<u32, &headroom_core::aware::Seen> = seen.iter().map(|s| (s.pid, s)).collect();
    let windows = crate::system::windows_folder()
        .map(|w| w.display().to_string().to_lowercase())
        .unwrap_or_default();
    let shown = crate::look::pids_with_windows();
    let all = listeners().into_iter().filter_map(|(number, pid, open)| {
        let one = by.get(&pid)?;
        let file = process::file_of_pid(pid);
        let inside = |file: &String| file.to_lowercase().starts_with(&windows);
        let parent = by.get(&one.parent);
        Some(Port {
            number,
            pid,
            begun: one.started,
            app: one.app.clone(),
            place: process::says(pid).or(file.clone()).unwrap_or_default(),
            open,
            age: process::age(pid).unwrap_or_default(),
            memory: one.memory,
            window: shown.contains(&pid),
            // A number is used again after its program ended, so a parent that is younger is another program.
            alone: parent.is_none_or(|p| p.started > one.started),
            // Those of other users say nothing about their file.
            windows: file.as_ref().is_none_or(inside),
        })
    });
    all.collect()
}

/// Ends the program that holds a port, if it still is the same one. Never a part of Windows.
pub fn end_port(port: &Port) -> io::Result<()> {
    if port.windows {
        return Err(io::Error::other("It is part of Windows"));
    }
    process::end_same(port.pid, port.begun)
}

/// Moves a folder that can be built again to the Recycle Bin. Looks once more whether that is still true. Windows shows
/// its own window for this, and asks when the folder is too large for the bin.
pub fn to_the_bin(folder: &Path, owner: isize) -> io::Result<()> {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
    let beside: Vec<String> = fs::read_dir(folder.parent().unwrap_or(folder))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if name.is_none_or(|n| again(&n, &beside).is_none())
        || fs::symlink_metadata(folder)?.file_attributes() & ELSEWHERE != 0
    {
        return Err(io::Error::other("What is needed to build it again is gone"));
    }
    bin(folder, owner)
}

/// To the Recycle Bin. Whoever calls this has made sure that it is the right thing and that the person wants it.
pub(crate) fn bin(what: &Path, owner: isize) -> io::Result<()> {
    // A list of names, each with a zero behind it, and one more zero.
    let mut from = crate::system::wide(&what.display().to_string());
    from.push(0);
    let mut order = SHFILEOPSTRUCTW {
        hwnd: owner as _,
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        // To the bin, already asked by Headroom, and Windows asks when it would be for good.
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as u16,
        ..Default::default()
    };
    // SAFETY: the list of names ends with two zeros and outlives the call.
    let result = unsafe { SHFileOperationW(&mut order) };
    if result != 0 {
        return Err(io::Error::other(
            "A program is using something in it, or Windows refused",
        ));
    }
    if order.fAnyOperationsAborted != 0 {
        return Err(io::Error::other("It was stopped"));
    }
    Ok(())
}

const HIDDEN: u32 = 2;
const DEEPEST: usize = 7;

/// A folder that can be built again.
#[derive(Clone, Debug)]
pub struct Built {
    pub path: PathBuf,
    pub kind: &'static Again,
    pub size: u64,
    /// Days since something in it was written.
    pub days: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Projects {
    pub built: Vec<Built>,
    /// Projects with Git. None if Git gave no answer.
    pub git: Vec<(PathBuf, Option<Work>)>,
    /// What tools keep for all projects together, with its size. The largest first.
    pub caches: Vec<(&'static Cache, PathBuf, u64)>,
}

/// What the tools keep below these two folders. Small ones are not worth a line.
fn caches(
    home: &Path,
    local: &Path,
    stop: &AtomicBool,
    seen: &AtomicUsize,
) -> Vec<(&'static Cache, PathBuf, u64)> {
    let mut all: Vec<_> = { CACHES.iter() }
        .map(|c| (c, if c.at_home { home } else { local }.join(c.folder)))
        .filter(|(_, path)| path.is_dir())
        .map(|(c, path)| {
            let size = measure(&path, stop, seen).0;
            (c, path, size)
        })
        .filter(|(.., size)| *size >= 5 << 20)
        .collect();
    all.sort_by_key(|(.., size)| std::cmp::Reverse(*size));
    all
}

/// Size, and when something in it was last written.
fn measure(folder: &Path, stop: &AtomicBool, seen: &AtomicUsize) -> (u64, Option<SystemTime>) {
    let (mut size, mut last) = (0, None);
    below(folder, stop, |one| {
        if let Ok((_, facts)) = one {
            seen.fetch_add(1, Ordering::Relaxed);
            size += facts.len();
            last = last.max(facts.modified().ok());
        }
    });
    (size, last)
}

/// Looks for projects below the first folder, and for what tools keep below both. None if it was stopped.
pub fn projects(
    home: &Path,
    local: &Path,
    stop: &AtomicBool,
    seen: &AtomicUsize,
) -> Option<Projects> {
    let mut found = Projects::default();
    let mut git = Vec::new();
    let mut todo = vec![(home.to_path_buf(), 0)];
    while let Some((folder, deep)) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let list: Vec<fs::DirEntry> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        let names: Vec<String> = list
            .iter()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        seen.fetch_add(list.len(), Ordering::Relaxed);
        if names.iter().any(|n| n == ".git") {
            git.push(folder.clone());
        }
        for (entry, name) in list.iter().zip(&names) {
            let Ok(facts) = entry.metadata() else {
                continue;
            };
            let kind = facts.file_attributes();
            if !facts.is_dir() || kind & ELSEWHERE != 0 {
                continue;
            }
            let path = entry.path();
            if let Some(kind) = again(name, &names) {
                let (size, last) = measure(&path, stop, seen);
                let days = last
                    .and_then(|l| SystemTime::now().duration_since(l).ok())
                    .map_or(0, |d| d.as_secs() / 86_400);
                // A small one is not worth a line.
                if size >= 5 << 20 {
                    found.built.push(Built {
                        path,
                        kind,
                        size,
                        days,
                    });
                }
            } else if deep < DEEPEST
                && kind & HIDDEN == 0
                && !name.starts_with('.')
                && name != "AppData"
            {
                todo.push((path, deep + 1));
            }
        }
    }
    found.built.sort_by_key(|b| std::cmp::Reverse(b.size));
    found.caches = caches(home, local, stop, seen);
    if let Some(program) = git_program() {
        for folder in git {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let work = work(&program, &folder);
            found.git.push((folder, work));
        }
        // What is only here comes first.
        found
            .git
            .sort_by_key(|(path, w)| (!w.is_some_and(|w| w.only_here()), path.clone()));
    }
    Some(found)
}

/// Where the command line would find Git. Never one that lies in a project.
fn git_program() -> Option<PathBuf> {
    let list = path_entries();
    let all = places("git", &list, |f| Path::new(f).is_file());
    all.into_iter()
        .find(|f| f.ends_with(".exe"))
        .map(Into::into)
}

/// What is only on this laptop. Git writes nothing for these questions and starts no helper of the project.
fn work(program: &Path, folder: &Path) -> Option<Work> {
    let ask = |words: &[&str]| {
        let out = Command::new(program)
            .args([
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=NUL",
                "--no-pager",
            ])
            .args(words)
            .current_dir(folder)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        out.status
            .success()
            .then(|| text.lines().filter(|l| !l.trim().is_empty()).count())
    };
    let nowhere = ask(&["remote"])? == 0;
    Some(Work {
        files: ask(&["status", "--porcelain"])?,
        commits: if nowhere {
            0
        } else {
            ask(&["log", "--branches", "--not", "--remotes", "--format=%h"]).unwrap_or(0)
        },
        stashes: ask(&["stash", "list"]).unwrap_or(0),
        nowhere,
    })
}

/// PATH as the command line will see it.
pub fn path_entries() -> Vec<Entry> {
    const MACHINE: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    let machine = registry::text(HKEY_LOCAL_MACHINE, MACHINE, "Path").unwrap_or_default();
    let own = registry::text(HKEY_CURRENT_USER, "Environment", "Path").unwrap_or_default();
    // A place in the network could take long to answer, so it counts as there.
    path(&machine, &own, |f| {
        f.starts_with(r"\\") || Path::new(f).is_dir()
    })
}

/// Tools that are here, each with every place, the one that wins first.
pub fn tools(list: &[Entry]) -> Vec<(&'static str, Vec<String>)> {
    let all = TOOLS
        .iter()
        .map(|name| (*name, places(name, list, |f| Path::new(f).is_file())));
    all.filter(|(_, places)| !places.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_port_is_found_and_never_ends_windows() {
        let own = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let number = own.local_addr().expect("known").port();
        let all = ports();
        println!("{} ports", all.len());
        let mine = all.iter().find(|p| p.number == number).expect("found");
        assert_eq!(mine.pid, std::process::id());
        assert!(!mine.open && !mine.windows && !mine.forgotten());
        let windows = all.iter().find(|p| p.windows).expect("Windows listens too");
        assert!(end_port(windows).is_err());
        let changed = Port {
            begun: 1,
            ..mine.clone()
        };
        assert!(
            end_port(&changed).is_err(),
            "another program with the same number"
        );
    }

    #[test]
    fn projects_are_found_with_what_can_be_built_again() {
        let home = std::env::temp_dir().join(format!("headroom-projects-{}", std::process::id()));
        let make = |path: &str, size: usize| {
            let file = home.join(path);
            fs::create_dir_all(file.parent().expect("a folder")).expect("made");
            fs::write(file, vec![7u8; size]).expect("written");
        };
        make(r"shop\package.json", 2);
        make(r"shop\node_modules\big\a.bin", 6 << 20);
        make(r"holiday\target\photo.jpg", 6 << 20);
        make(r"AppData\Local\pip\cache\http\a", 6 << 20);
        make(r"AppData\Local\npm-cache\small", 9);
        make(r".cargo\registry\cache\b.crate", 7 << 20);
        let local = home.join(r"AppData\Local");
        let (stop, seen) = (AtomicBool::new(false), AtomicUsize::new(0));
        if let Some(git) = git_program() {
            let made = Command::new(git)
                .arg("init")
                .arg(home.join("shop"))
                .output();
            assert!(made.expect("git").status.success());
        }
        let found = projects(&home, &local, &stop, &seen).expect("not stopped");
        let names: Vec<_> = found.built.iter().map(|b| b.path.clone()).collect();
        assert_eq!(names, [home.join(r"shop\node_modules")]);
        let kept: Vec<_> = found.caches.iter().map(|(c, _, s)| (c.tool, *s)).collect();
        assert_eq!(kept, [("Cargo", 7 << 20), ("pip", 6 << 20)]);
        if let Some((_, work)) = found.git.first() {
            let work = work.expect("an answer");
            assert!(work.nowhere && work.files == 2, "{work:?}");
        }
        assert!(
            to_the_bin(&home.join(r"holiday\target"), 0).is_err(),
            "no proof beside it"
        );
        assert!(home.join(r"holiday\target\photo.jpg").is_file());
        stop.store(true, Ordering::Relaxed);
        assert!(projects(&home, &local, &stop, &seen).is_none());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn path_is_read() {
        let list = path_entries();
        assert!(list.iter().any(|e| e.there && !e.own));
        println!(
            "{} entries, tools {:?}",
            list.len(),
            tools(&list)
                .iter()
                .map(|t| (t.0, t.1.len()))
                .collect::<Vec<_>>()
        );
    }
}
