//! For people who write code: who holds a port, folders that can be built again, work that is only on this laptop, and
//! which program the command line really starts. Only decisions, no looking.

/// A program that waits for others at a port.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Port {
    pub number: u16,
    pub pid: u32,
    /// When the program started, in ten-millionths of a second since 1601. With the number it names it for ever.
    pub begun: u64,
    /// The plain name.
    pub app: String,
    /// The folder it works in or lies in.
    pub place: String,
    /// Others in the network can ask it too, not only this laptop.
    pub open: bool,
    /// Seconds since it started.
    pub age: f64,
    pub memory: u64,
    pub window: bool,
    /// The program that started it is not there any more.
    pub alone: bool,
    /// Part of Windows, a service, or of another user.
    pub windows: bool,
}

impl Port {
    /// A server that somebody started and most likely forgot.
    pub fn forgotten(&self) -> bool {
        !self.windows && !self.window && self.alone && self.age > 8.0 * 3600.0
    }
}

/// A folder that a tool makes and can make again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Again {
    pub folder: &'static str,
    /// One of these must lie beside it. A name that begins with "*" is an ending, one with "/" lies inside.
    pub proof: &'static [&'static str],
    pub command: &'static str,
    /// What must be known before it is thrown away. Empty if there is nothing.
    pub note: &'static str,
}

/// Where a tool keeps what it has downloaded once, for all projects together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cache {
    pub tool: &'static str,
    /// Below the folder of the person, or below the local folder for apps.
    pub at_home: bool,
    pub folder: &'static str,
    /// The tool's own way to empty it. Empty if the tool tidies up by itself.
    pub command: &'static str,
}

const fn cache(
    tool: &'static str,
    at_home: bool,
    folder: &'static str,
    command: &'static str,
) -> Cache {
    Cache {
        tool,
        at_home,
        folder,
        command,
    }
}

/// Only the places that the makers name themselves. Headroom never empties one: a tool that is at work could break.
pub const CACHES: &[Cache] = &[
    cache("npm", false, "npm-cache", "npm cache clean --force"),
    cache("Yarn", false, r"Yarn\Cache", "yarn cache clean"),
    cache("pnpm", false, r"pnpm\store", "pnpm store prune"),
    cache("Bun", true, r".bun\install\cache", "bun pm cache rm"),
    cache("pip", false, r"pip\cache", "pip cache purge"),
    cache("uv", false, r"uv\cache", "uv cache clean"),
    cache(
        "NuGet",
        true,
        r".nuget\packages",
        "dotnet nuget locals all --clear",
    ),
    cache("Go, packages", true, r"go\pkg\mod", "go clean -modcache"),
    cache("Go, built parts", false, "go-build", "go clean -cache"),
    cache("Cargo", true, r".cargo\registry", ""),
    cache("Gradle", true, r".gradle\caches", ""),
];

const NODE: &[&str] = &["package.json"];

/// Only with proof: `build` or `out` alone say nothing.
pub const AGAIN: &[Again] = &[
    Again {
        folder: "node_modules",
        proof: NODE,
        command: "npm install",
        note: "Needs the internet. Changes made by hand inside it are lost.",
    },
    Again {
        folder: ".next",
        proof: NODE,
        command: "npm run build",
        note: "",
    },
    Again {
        folder: ".nuxt",
        proof: NODE,
        command: "npm run build",
        note: "",
    },
    Again {
        folder: ".svelte-kit",
        proof: NODE,
        command: "npm run build",
        note: "",
    },
    Again {
        folder: ".turbo",
        proof: NODE,
        command: "npm run build",
        note: "",
    },
    Again {
        folder: ".parcel-cache",
        proof: NODE,
        command: "npm run build",
        note: "",
    },
    Again {
        folder: "target",
        proof: &["Cargo.toml"],
        command: "cargo build",
        note: "Programs that were built lie in it.",
    },
    Again {
        folder: "target",
        proof: &["pom.xml"],
        command: "mvn package",
        note: "Programs that were built lie in it.",
    },
    Again {
        folder: ".venv",
        proof: &["requirements.txt", "pyproject.toml", "uv.lock"],
        command: "python -m venv .venv",
        note: "Then the packages must be installed again.",
    },
    Again {
        folder: "venv",
        proof: &["requirements.txt", "pyproject.toml", "uv.lock"],
        command: "python -m venv venv",
        note: "Then the packages must be installed again.",
    },
    Again {
        folder: "__pycache__",
        proof: &["*.py"],
        command: "By itself",
        note: "",
    },
    Again {
        folder: ".mypy_cache",
        proof: &[],
        command: "By itself",
        note: "",
    },
    Again {
        folder: ".pytest_cache",
        proof: &[],
        command: "By itself",
        note: "",
    },
    Again {
        folder: ".ruff_cache",
        proof: &[],
        command: "By itself",
        note: "",
    },
    Again {
        folder: "build",
        proof: &["build.gradle", "build.gradle.kts"],
        command: "gradlew build",
        note: "Programs that were built lie in it.",
    },
    Again {
        folder: ".gradle",
        proof: &["build.gradle", "build.gradle.kts"],
        command: "gradlew build",
        note: "",
    },
    Again {
        folder: "build",
        proof: &["pubspec.yaml"],
        command: "flutter build",
        note: "Programs that were built lie in it.",
    },
    Again {
        folder: ".dart_tool",
        proof: &["pubspec.yaml"],
        command: "flutter pub get",
        note: "",
    },
    Again {
        folder: "obj",
        proof: &["*.csproj", "*.fsproj", "*.vbproj"],
        command: "dotnet build",
        note: "",
    },
    Again {
        folder: "Library",
        proof: &["ProjectSettings"],
        command: "Open the project in Unity",
        note: "Opening it takes long the first time.",
    },
    Again {
        folder: "Intermediate",
        proof: &["*.uproject"],
        command: "Open the project in Unreal",
        note: "Opening it takes long the first time.",
    },
    Again {
        folder: "DerivedDataCache",
        proof: &["*.uproject"],
        command: "Open the project in Unreal",
        note: "Opening it takes long the first time.",
    },
    Again {
        folder: "_build",
        proof: &["mix.exs"],
        command: "mix compile",
        note: "",
    },
    Again {
        folder: "zig-out",
        proof: &["build.zig"],
        command: "zig build",
        note: "Programs that were built lie in it.",
    },
    Again {
        folder: ".build",
        proof: &["Package.swift"],
        command: "swift build",
        note: "",
    },
    Again {
        folder: ".stack-work",
        proof: &["stack.yaml"],
        command: "stack build",
        note: "",
    },
];

/// Whether this folder can be built again, judged by what lies beside it.
pub fn again(folder: &str, beside: &[String]) -> Option<&'static Again> {
    let there = |proof: &&str| {
        beside.iter().any(|name| match proof.strip_prefix('*') {
            Some(end) => name.len() > end.len() && name.to_lowercase().ends_with(end),
            None => name.eq_ignore_ascii_case(proof),
        })
    };
    AGAIN.iter().find(|a| {
        a.folder.eq_ignore_ascii_case(folder) && (a.proof.is_empty() || a.proof.iter().any(&there))
    })
}

/// What Git says about work that is nowhere else.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Work {
    /// Files that are changed or new.
    pub files: usize,
    /// Commits that no other place has.
    pub commits: usize,
    pub stashes: usize,
    /// There is no other place at all.
    pub nowhere: bool,
}

impl Work {
    pub fn only_here(&self) -> bool {
        *self != Work::default()
    }

    pub fn text(&self) -> String {
        let count = |n: usize, one: &str| match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {one}s")),
        };
        let parts: Vec<String> = [
            count(self.commits, "commit").map(|t| format!("{t} not sent")),
            count(self.files, "file").map(|t| format!("{t} changed")),
            count(self.stashes, "stash").map(|t| t.replace("stashs", "stashes") + " put aside"),
        ]
        .into_iter()
        .flatten()
        .collect();
        match (self.nowhere, parts.is_empty()) {
            (true, true) => "No other copy at all".into(),
            (true, false) => format!("No other copy at all, {}", parts.join(", ")),
            (false, true) => "Everything is sent".into(),
            (false, false) => parts.join(", "),
        }
    }
}

/// An entry of PATH, the list of folders in which the command line looks for programs.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub folder: String,
    /// Of this person, not of the whole laptop.
    pub own: bool,
    pub there: bool,
    /// The same folder stands further up in the list.
    pub twice: bool,
}

/// PATH as Windows puts it together: first that of the laptop, then that of the person.
pub fn path(machine: &str, own: &str, there: impl Fn(&str) -> bool) -> Vec<Entry> {
    let mut seen: Vec<String> = Vec::new();
    let part = |text: &str, own: bool| {
        let list = text
            .split(';')
            .map(|f| f.trim().trim_matches('"').to_string());
        list.filter(|f| !f.is_empty())
            .map(|folder| (folder, own))
            .collect::<Vec<_>>()
    };
    let all = part(machine, false).into_iter().chain(part(own, true));
    all.map(|(folder, own)| {
        let key = folder.trim_end_matches(['\\', '/']).to_lowercase();
        let twice = seen.contains(&key);
        seen.push(key);
        Entry {
            there: there(&folder),
            folder,
            own,
            twice,
        }
    })
    .collect()
}

/// Tools whose version matters, and which often lie in more than one place.
pub const TOOLS: &[&str] = &[
    "git",
    "python",
    "py",
    "pip",
    "node",
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "java",
    "javac",
    "gradle",
    "mvn",
    "dotnet",
    "cargo",
    "rustc",
    "go",
    "gcc",
    "g++",
    "clang",
    "cmake",
    "make",
    "ninja",
    "php",
    "ruby",
    "perl",
    "docker",
    "kubectl",
    "code",
    "adb",
    "flutter",
    "ffmpeg",
    "sqlite3",
    "ollama",
    "uv",
    "conda",
    "gh",
    "terraform",
];

/// Every place where the command line finds this name, the one that wins first.
pub fn places(name: &str, path: &[Entry], there: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all = Vec::new();
    for entry in path.iter().filter(|e| e.there && !e.twice) {
        let folder = entry.folder.trim_end_matches('\\');
        let found = ["com", "exe", "bat", "cmd"]
            .iter()
            .map(|end| format!(r"{folder}\{name}.{end}"))
            .find(|file| there(file));
        all.extend(found);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_only_named_with_proof() {
        let beside = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            again("target", &beside(&["src", "Cargo.toml"]))
                .expect("rust")
                .command,
            "cargo build"
        );
        assert_eq!(
            again("target", &beside(&["pom.xml"]))
                .expect("java")
                .command,
            "mvn package"
        );
        assert_eq!(
            again("target", &beside(&["holiday.jpg"])),
            None,
            "somebody's own folder"
        );
        assert_eq!(again("build", &beside(&["readme.md"])), None);
        assert!(again("obj", &beside(&["Game.csproj"])).is_some());
        assert!(again("obj", &beside(&[".csproj"])).is_none());
        assert_eq!(
            again("bin", &beside(&["Game.csproj"])),
            None,
            "own tools can lie there"
        );
        assert!(again(".mypy_cache", &[]).is_some());
        for a in AGAIN {
            assert!(!a.folder.is_empty() && !a.command.is_empty());
            assert!(
                !a.proof.is_empty() || a.folder.starts_with('.'),
                "{}",
                a.folder
            );
        }
    }

    #[test]
    fn work_that_is_nowhere_else_is_told() {
        assert_eq!(Work::default().text(), "Everything is sent");
        assert!(!Work::default().only_here());
        let work = Work {
            files: 1,
            commits: 4,
            stashes: 2,
            nowhere: false,
        };
        assert_eq!(
            work.text(),
            "4 commits not sent, 1 file changed, 2 stashes put aside"
        );
        assert!(
            Work {
                nowhere: true,
                ..Work::default()
            }
            .only_here()
        );
    }

    #[test]
    fn a_forgotten_server_has_nobody_left() {
        let server = Port {
            age: 9.0 * 3600.0,
            alone: true,
            ..Port::default()
        };
        assert!(server.forgotten());
        assert!(
            !Port {
                window: true,
                ..server.clone()
            }
            .forgotten()
        );
        assert!(
            !Port {
                windows: true,
                ..server.clone()
            }
            .forgotten()
        );
        assert!(
            !Port {
                alone: false,
                ..server.clone()
            }
            .forgotten()
        );
        assert!(
            !Port {
                age: 60.0,
                ..server
            }
            .forgotten()
        );
    }

    #[test]
    fn the_first_place_wins() {
        let list = path(r"C:\A;C:\Gone;", r#"c:\a\;"C:\B""#, |f| f != r"C:\Gone");
        let short: Vec<_> = list.iter().map(|e| (e.own, e.there, e.twice)).collect();
        assert_eq!(
            short,
            [
                (false, true, false),
                (false, false, false),
                (true, true, true),
                (true, true, false)
            ]
        );
        let found = places("git", &list, |f| {
            [r"C:\A\git.cmd", r"C:\B\git.exe", r"C:\Gone\git.exe"].contains(&f)
        });
        assert_eq!(found, [r"C:\A\git.cmd", r"C:\B\git.exe"]);
    }
}
