//! The window: the screens on the left, one of them in the middle, and what is selected on the right.
//! It holds the store, the library and what is selected; the screens (`tracking`, `plates`,
//! `samples`, `staining`, `settings`) and the panel (`detail`) are `impl Shell` in files of their own.

use crate::form::{text_input, value};
use crate::look::{self, faint};
use chrono::NaiveDate;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme, WindowExt, input::Input, input::InputState, notification::Notification};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::event::Target;
use labtrack_core::library::Library;
use labtrack_core::state::{Body, Node, Track};
use labtrack_core::store::Store;
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Tracking,
    Plates,
    Samples,
    Staining,
    Settings,
}
const SCREENS: [(Screen, &str, &str); 5] = [
    (Screen::Tracking, "nav-tracking", "Tracking"),
    (Screen::Plates, "nav-plates", "Plates"),
    (Screen::Samples, "nav-samples", "Fixed & samples"),
    (Screen::Staining, "nav-staining", "Staining"),
    (Screen::Settings, "nav-settings", "Settings"),
];

pub struct Shell {
    pub store: Store,
    pub lib: Rc<Library>,
    pub folder: PathBuf,
    pub screen: Screen,
    pub track: Option<Uuid>,
    pub node: Option<Uuid>,
    /// The wells chosen on the selected plate.
    pub wells: BTreeSet<String>,
    pub initials: Entity<InputState>,
    pub find_track: Entity<InputState>,
    pub find_sample: Entity<InputState>,
    /// Samples screen: the kind shown (none: all), and whether those used up are.
    pub kind: Option<String>,
    pub gone: bool,
    /// Staining screen: the stained ones, not those to stain; and the ones ticked.
    pub stained: bool,
    pub ticked: BTreeSet<Uuid>,
    /// Groups of like samples opened in the graph: what they came from, their kind and day.
    pub opened: HashSet<(Uuid, String, NaiveDate)>,
    /// Entries of the selected node's history shown in full.
    pub all_history: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(store: Store, lib: Library, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initials = text_input(&store.get("initials").unwrap_or_default(), "e.g. SB", window, cx);
        let find_track = text_input("", "Find", window, cx);
        let find_sample = text_input("", "Find a code, condition, place…", window, cx);
        let subscriptions = vec![
            cx.observe(&initials, |this, state, cx| {
                let now = value(&state, cx);
                if this.store.get("initials").unwrap_or_default() != now {
                    let _ = this.store.set("initials", &now); // (a convenience: each entry has its own)
                }
            }),
            cx.observe(&find_track, |_, _, cx| cx.notify()),
            cx.observe(&find_sample, |_, _, cx| cx.notify()),
        ];
        let track = store.tracks().first().map(|t| t.id);
        let node = store.tracks().first().and_then(|t| t.nodes.first()).map(|n| n.id);
        Self {
            store,
            lib: Rc::new(lib),
            folder,
            screen: Screen::Tracking,
            track,
            node,
            wells: BTreeSet::new(),
            initials,
            find_track,
            find_sample,
            kind: None,
            gone: false,
            stained: false,
            ticked: BTreeSet::new(),
            opened: HashSet::new(),
            all_history: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        let plate = |n: &&Node| matches!(n.body, Body::Wells(_));
        if screen == Screen::Plates && !self.selected().is_some_and(|(_, n)| plate(&n)) {
            // The plate of this graph, else the latest one.
            let here = self.track.and_then(|t| self.store.track(t));
            let found = here.into_iter().chain(self.store.tracks()).find_map(|t| Some((t.id, t.nodes.iter().rfind(plate)?.id)));
            if let Some((t, n)) = found {
                self.select(t, Some(n), cx);
            }
        }
        cx.notify();
    }

    pub fn selected(&self) -> Option<(&Track, &Node)> {
        let t = self.store.track(self.track?)?;
        Some((t, t.node(self.node?)?))
    }

    pub fn select(&mut self, track: Uuid, node: Option<Uuid>, cx: &mut Context<Self>) {
        if self.node != node {
            self.wells.clear();
            self.all_history = false;
        }
        (self.track, self.node) = (Some(track), node);
        cx.notify();
    }

    /// What an action is done to: the selected dish or sample, or the wells chosen on a plate.
    pub fn targets(&self) -> Vec<Target> {
        let Some((_, n)) = self.selected() else { return vec![] };
        match &n.body {
            Body::One(_) => n.targets(),
            Body::Wells(_) => n.targets().into_iter().filter(|t| t.well.as_ref().is_some_and(|w| self.wells.contains(w))).collect(),
        }
    }

    pub fn say(&self, message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        window.push_notification(Notification::success(message), cx);
    }
    pub fn warn(&self, message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        window.push_notification(Notification::error(message).autohide(false), cx);
    }

    /// Write a file into the data folder's `exports` and show where it is.
    pub fn export(&self, name: &str, text: &str, window: &mut Window, cx: &mut App) {
        let folder = self.folder.join("exports");
        let file = folder.join(format!("{name}_{}", chrono::Local::now().format("%Y-%m-%d_%H%M%S")));
        let file = file.with_extension(match name {
            "graphs" => "json",
            "recap_metadata" => "yaml",
            _ => "csv",
        });
        match std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&file, text)) {
            Ok(()) => {
                self.say(format!("Saved {}", file.display()), window, cx);
                cx.reveal_path(&file);
            }
            Err(e) => self.warn(format!("Could not save {}: {e}", file.display()), window, cx),
        }
    }

    fn nav(&self, cx: &mut Context<Self>) -> Div {
        let item = |(screen, id, name): (Screen, &'static str, &'static str)| {
            let on = self.screen == screen;
            div()
                .id(id)
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(look::TEAL_PALE)).text_color(rgb(look::TEAL)).font_semibold())
                .when(!on, |d| d.hover(|s| s.bg(cx.theme().muted)))
                .child(name)
                .test_support()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open(screen, cx);
                }))
        };
        div()
            .w(px(176.))
            .flex_none()
            .h_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(div().px_3().pt_1().pb_4().text_xl().font_bold().text_color(rgb(look::TEAL)).child("labtrack"))
            .children(SCREENS.map(item))
            .child(div().flex_1())
            .child(faint(cx).px_1().child("Your initials"))
            .child(Input::new(&self.initials).id("initials"))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = match self.screen {
            Screen::Tracking => self.tracking(cx),
            Screen::Plates => self.plates(window, cx),
            Screen::Samples => self.samples(cx),
            Screen::Staining => self.staining(window, cx),
            Screen::Settings => self.settings(cx),
        };
        div()
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.nav(cx))
            .child(div().flex_1().min_w_0().h_full().child(screen))
            .when(!matches!(self.screen, Screen::Settings), |d| d.child(self.detail(cx)))
    }
}
