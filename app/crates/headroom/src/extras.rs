//! The apps that came with Windows, on the page with the settings of Windows. Closed until somebody wants to see them.
//! Windows answers slowly here, so it is always asked on a thread of its own.

use crate::{
    app::Controller,
    kit::model,
    ui::{Choices, ExtraRow, Main},
};
use headroom_core::extras::{Extra, extra};
use headroom_win::Edge;
use slint::{ComponentHandle, Weak};

fn rows(all: &[(Extra, bool)], here: bool) -> Vec<ExtraRow> {
    { all.iter() }
        .filter(|(_, there)| *there == here)
        .map(|(one, _)| ExtraRow {
            key: one.family.into(),
            title: one.name.into(),
            detail: one.detail.into(),
        })
        .collect()
}

fn about_edge(edge: Edge) -> &'static str {
    match edge {
        Edge { there: false, .. } => "",
        Edge { may_go: true, .. } => {
            "On this laptop Windows lets you remove it. It stands in the list of installed apps."
        }
        _ => {
            "Windows does not let anybody remove it on this laptop, and Headroom does not force it: parts of it show pages inside other apps, and the next update would bring it back. You can use another browser and stop it from starting by itself."
        }
    }
}

pub fn show(window: &Main, all: Option<&[(Extra, bool)]>, edge: Edge) {
    let ui = window.global::<Choices>();
    ui.set_extras_busy("".into());
    ui.set_extras_silent(all.is_none());
    let all = all.unwrap_or_default();
    ui.set_extras(model(rows(all, true)));
    ui.set_extras_away(model(rows(all, false)));
    ui.set_edge(about_edge(edge).into());
    ui.set_edge_starts(edge.starts_itself);
}

fn look(weak: Weak<Main>, told: Option<String>) {
    std::thread::spawn(move || {
        let (all, edge) = (headroom_win::extras_here(), headroom_win::edge());
        // Fails only if the app is closing.
        let _ = weak.upgrade_in_event_loop(move |window| {
            show(&window, all.as_deref(), edge);
            if let Some(told) = told {
                window.global::<Choices>().invoke_extra_told(told.into());
            }
        });
    });
}

impl Controller {
    pub fn connect_extras(&self, window: &Main) {
        let ui = window.global::<Choices>();
        let weak = window.as_weak();
        ui.on_open_extras(move || {
            if let Some(window) = weak.upgrade() {
                let ui = window.global::<Choices>();
                ui.set_extras_busy("Asking Windows which ones are here".into());
                look(window.as_weak(), None);
            }
        });
        let weak = window.as_weak();
        ui.on_remove_extra(move |key| {
            let Some((window, one)) = weak.upgrade().zip(extra(&key)) else {
                return;
            };
            let ui = window.global::<Choices>();
            // Two at once would only wait for each other.
            if !ui.get_extras_busy().is_empty() {
                return;
            }
            ui.set_extras_busy(format!("Removing {}", one.name).into());
            let weak = window.as_weak();
            std::thread::spawn(move || {
                let told = match headroom_win::remove_extra(one.family) {
                    Ok(()) => format!("{} is removed. The Store can bring it back.", one.name),
                    Err(error) => format!("{} is still there. Windows said: {error}", one.name),
                };
                look(weak, Some(told));
            });
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_get_extra(move |key| {
            if let Some(window) = weak.upgrade()
                && !headroom_win::extra_in_store(&key)
            {
                this.toast(&window, "The Microsoft Store did not open.", "");
            }
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_extra_told(move |text| {
            if let Some(window) = weak.upgrade() {
                this.toast(&window, &text, "");
            }
        });
        let (this, weak) = (self.clone(), window.as_weak());
        ui.on_other_browser(move || {
            if let Some(window) = weak.upgrade()
                && !headroom_win::open_page("defaultapps")
            {
                this.toast(&window, "Windows did not open its settings.", "");
            }
        });
    }
}
