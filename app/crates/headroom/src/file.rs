//! "What is this file?": one card that says what Headroom can tell about a file. It never opens the file.

use crate::{
    app::Controller,
    kit::{News, model},
    ui::{Ask, Main, PartFact},
};
use headroom_core::size_text;
use headroom_win::What;
use slint::ComponentHandle;
use std::path::{Path, PathBuf};

fn fact(name: &str, value: impl Into<String>, meaning: impl Into<String>) -> PartFact {
    PartFact {
        name: name.into(),
        value: value.into().into(),
        meaning: meaning.into().into(),
    }
}

/// Everything that is known, in the order in which people ask. What is not known is said too.
fn facts(what: &What) -> Vec<PartFact> {
    let day = |at: Option<u64>| {
        at.map_or("Not known".to_string(), |t| {
            headroom_win::explore::local_text(t as i64)
        })
    };
    let mut rows = Vec::new();
    if let Some((name, maker)) = &what.about {
        let maker = if maker.is_empty() {
            "It does not say who made it. Most honest programs do.".into()
        } else {
            format!("It says it was made by {maker}. Anyone can write a name there.")
        };
        rows.push(fact(
            "Calls itself",
            if name.is_empty() { "Nothing" } else { name },
            maker,
        ));
    }
    rows.push(match &what.from {
        Some(Some(site)) => fact(
            "Came from",
            site,
            "The website that the browser wrote down.",
        ),
        Some(None) => fact(
            "Came from",
            "The internet",
            "It was downloaded, but the website was not written down.",
        ),
        None => fact(
            "Came from",
            "No note",
            "Made on this laptop, copied here, or the note was lost on the way.",
        ),
    });
    rows.push(match &what.opens {
        Some(app) => fact("Opens with", app, "What Windows starts when you open it."),
        None => fact(
            "Opens with",
            "Nothing",
            "No app here has said that it can open this kind.",
        ),
    });
    rows.push(match &what.users {
        Some(all) if all.is_empty() => fact(
            "In use by",
            "Nobody",
            "It can be moved, renamed or deleted now.",
        ),
        Some(all) => fact(
            "In use by",
            all.join(", "),
            "Close it there first if Windows does not let you move or delete the file.",
        ),
        None => fact("In use by", "Not known", "Windows gave no answer."),
    });
    let place = if what.away {
        "Kept in the cloud. It is fetched when you open it."
    } else {
        "On this laptop."
    };
    rows.push(fact("Size", size_text(what.size), place));
    rows.push(fact(
        "Last changed",
        day(what.changed),
        if what.read_only {
            "It is marked as read only, so it cannot be changed by accident."
        } else {
            "When its contents were last written."
        },
    ));
    rows.push(fact(
        "Here since",
        day(what.made),
        "When it was made or copied to this place.",
    ));
    rows
}

impl Controller {
    pub fn connect_file(&self, window: &Main) {
        let page = window.global::<Ask>();
        let this = self.clone();
        page.on_choose(move || {
            let Some(window) = this.window().upgrade() else {
                return;
            };
            let news = this.clone_news();
            this.with_file(
                &window,
                |owner| headroom_win::ask_open(owner, "All files", "*"),
                move |path| {
                    let what = headroom_win::what(&path)?;
                    news(News::File(Ok(Box::new(what))));
                    Ok(String::new())
                },
                |window, _| window.invoke_tool_news(),
            );
        });
        let this = self.clone();
        page.on_show_place(move || {
            if let Some(window) = this.window().upgrade() {
                let path = PathBuf::from(window.global::<Ask>().get_place().as_str());
                this.show_in_windows(&window, &path);
            }
        });
        let this = self.clone();
        page.on_again(move || {
            if let Some(window) = this.window().upgrade() {
                let path = PathBuf::from(window.global::<Ask>().get_place().as_str());
                this.look_at_file(&window, &path);
            }
        });
        let weak = window.as_weak();
        page.on_close(move || {
            if let Some(window) = weak.upgrade() {
                window.global::<Ask>().set_name("".into());
            }
        });
    }

    /// Fills the card for this file.
    pub fn look_at_file(&self, window: &Main, path: &Path) {
        let page = window.global::<Ask>();
        let name = path
            .file_name()
            .map_or("".into(), |n| n.to_string_lossy().to_string());
        page.set_name(name.into());
        page.set_kind("Looking".into());
        page.set_place(path.to_string_lossy().to_string().into());
        page.set_lies("".into());
        page.set_facts(model(Vec::new()));
        let path = path.to_path_buf();
        self.apart(move |tell| {
            let what = headroom_win::what(&path).map(Box::new);
            tell(News::File(what.map_err(|e| e.to_string())));
        });
    }

    pub fn show_file(&self, window: &Main, what: Result<Box<What>, String>) {
        let page = window.global::<Ask>();
        let what = match what {
            Ok(what) => what,
            Err(why) => {
                page.set_kind(format!("It could not be read. Windows said: {why}").into());
                return;
            }
        };
        let name = what.path.file_name().unwrap_or_default();
        page.set_name(name.to_string_lossy().to_string().into());
        page.set_place(what.path.to_string_lossy().to_string().into());
        page.set_kind(format!("{}.", what.kind.text).into());
        page.set_lies(what.kind.lies.clone().unwrap_or_default().into());
        page.set_runs(what.kind.runs);
        page.set_facts(model(facts(&what)));
    }
}
