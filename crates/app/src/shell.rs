//! The window: the screens on the left, one of them in the middle, and what is selected on the right.
//! It holds the store, the library and what is selected; the screens (`tracking`, `plates`,
//! `samples`, `staining`, `settings`) and the panel (`detail`) are `impl Shell` in files of their own.

use crate::form::{text_input, value};
use crate::github::GitHub;
use crate::look::{self, faint};
use crate::search::{GraphFilter, Search};
use chrono::NaiveDate;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Selectable, Sizable, WindowExt, button::Button, input::Input, input::InputEvent as TextEvent, input::InputState,
    notification::Notification,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::event::Target;
use labtrack_core::library::{Library, StorageUnit};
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
    Search,
    Analysis,
    Settings,
}
const SCREENS: [(Screen, &str, &str); 7] = [
    (Screen::Tracking, "nav-tracking", "Tracking"),
    (Screen::Plates, "nav-plates", "Plates"),
    (Screen::Samples, "nav-samples", "Fixed & samples"),
    (Screen::Staining, "nav-staining", "Staining"),
    (Screen::Search, "nav-search", "Search"),
    (Screen::Analysis, "nav-analysis", "Analyses"),
    (Screen::Settings, "nav-settings", "Settings"),
];

/// The staining screen's three lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stains {
    ToDo,
    Planned,
    Done,
}

/// Which studies are shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Studies {
    Active,
    Completed,
    All,
}

impl Studies {
    pub fn has(self, completed: bool) -> bool {
        match self {
            Studies::Active => !completed,
            Studies::Completed => completed,
            Studies::All => true,
        }
    }
}

pub struct Shell {
    pub store: Store,
    pub lib: Rc<Library>,
    pub folder: PathBuf,
    pub screen: Screen,
    pub track: Option<Uuid>,
    pub node: Option<Uuid>,
    /// The wells chosen on the selected plate.
    pub wells: BTreeSet<String>,
    /// The window's own focus, so a shortcut reaches the shell.
    ///
    /// GPUI sends an action up the focus tree, and a plain div is never in it: without this,
    /// ctrl-Z goes nowhere at all, which is exactly what it did the first time this was tried.
    focus: gpui::FocusHandle,
    focused_once: bool,
    /// The questions the lab answers for itself: (`<condition>.<field>`, what to call it, the box).
    pub lab: Vec<(String, String, Entity<InputState>)>,
    pub initials: Entity<InputState>,
    /// Their name in full, which every entry they write carries.
    pub full_name: Entity<InputState>,
    /// Tracking and Samples: active studies, or completed ones.
    pub studies: Studies,
    pub find_track: Entity<InputState>,
    /// The graph type shown in the list (none: all).
    pub graph_kind: Option<String>,
    /// What is looked for in the graph, and on the Search screen.
    pub filter: GraphFilter,
    pub search: Search,
    pub github: GitHub,
    /// What is typed to put an analysis in from a repository.
    pub adding: crate::github::Adding,
    /// The lab's server, a field at a time, and what it last said.
    pub server: crate::settings::ServerFields,
    pub server_said: String,
    /// The graph last held open, and when, so it is not asked for again every time this draws.
    held: Option<(Uuid, std::time::Instant)>,
    /// Who holds the graph on screen, as last asked. Worked out while holding it, since drawing
    /// cannot ask the server.
    pub holder: Option<labtrack_core::lease::Lease>,
    pub find_sample: Entity<InputState>,
    /// Samples screen: the kind shown (none: all), and whether those used up are.
    pub kind: Option<String>,
    pub gone: bool,
    /// Staining screen: which list. `ticked`: there and on the samples screen.
    pub stains: Stains,
    pub ticked: BTreeSet<Uuid>,
    /// Groups of like samples opened in the graph: what they came from, their kind and day.
    pub opened: HashSet<(Uuid, String, NaiveDate)>,
    /// Entries of the selected node's history shown in full.
    pub all_history: bool,
    /// The Analyses screen: the run being worked on, its readings and its marks.
    pub work: crate::analysis::Work,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(store: Store, lib: Library, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initials = text_input(&store.get("initials").unwrap_or_default(), "e.g. SB", window, cx);
        let full_name = text_input(&store.get("name").unwrap_or_default(), "e.g. Shane Buckley", window, cx);
        let find_track = text_input("", "Find", window, cx);
        let server = crate::settings::ServerFields::new(&store, window, cx);
        // Pick the server up again on opening, so a lab that uses one does not have to be told to.
        let mut store = store;
        let mut server_said = String::new();
        if let Some(at) = crate::settings::saved_address(&store) {
            let computer = crate::settings::computer_name(&store);
            match labtrack_server::Server::open(&at, &computer) {
                Ok(server) => {
                    server_said = format!("Connected as {}, from {computer}.", server.holder);
                    store.serves(Some(Box::new(server)));
                    let _ = store.push();
                }
                // Not reaching it is not a reason to refuse to start: that is what working alone is for.
                Err(e) => server_said = format!("{e} — working from this computer's own file until it is reachable."),
            }
        }
        let find_sample = text_input("", "Find a code, condition, place…", window, cx);
        let (filter, search) = (GraphFilter::new(window, cx), Search::new(window, cx));
        let mut subscriptions = vec![
            cx.observe(&full_name, |this, state, cx| {
                let now = state.read(cx).value().to_string();
                if this.store.get("name").unwrap_or_default() != now {
                    let _ = this.store.set("name", now.trim());
                }
            }),
            cx.observe(&initials, |this, state, cx| {
                let now = value(&state, cx);
                if this.store.get("initials").unwrap_or_default() != now {
                    // Kept in capitals, so every form seeds from something already right and nobody
                    // watches their own initials change under them when the entry is saved.
                    let _ = this.store.set("initials", &labtrack_core::event::initials(&now)); // (a convenience: each entry has its own)
                }
            }),
            cx.observe(&find_track, |_, _, cx| cx.notify()),
            cx.observe(&find_sample, |_, _, cx| cx.notify()),
        ];
        subscriptions.extend(filter.watch(cx));
        subscriptions.extend(search.watch(cx));
        Self::watch_github(window, cx);
        let work = crate::analysis::Work::new(&folder, window, cx);
        // Counting a plate by eye: what is typed goes straight into the well, and Enter moves on to the next.
        let cell = work.cell_box.clone();
        subscriptions.push(cx.subscribe(&cell, |this, state, event: &TextEvent, cx| match event {
            TextEvent::Change => {
                let typed = state.read(cx).value().to_string();
                this.write_cell(&typed, cx);
            }
            TextEvent::PressEnter { shift, .. } => {
                this.work.move_next = Some(*shift);
                cx.notify();
            }
            _ => {}
        }));
        let first = store.tracks().iter().find(|t| t.completed.is_none());
        let track = first.map(|t| t.id);
        let node = first.and_then(|t| t.nodes.first()).map(|n| n.id);
        let mut shell = Self {
            store,
            lib: Rc::new(lib),
            folder,
            screen: Screen::Tracking,
            track,
            node,
            wells: BTreeSet::new(),
            focus: cx.focus_handle(),
            focused_once: false,
            lab: vec![],
            initials,
            full_name,
            studies: Studies::Active,
            find_track,
            graph_kind: None,
            filter,
            search,
            github: GitHub::new(),
            adding: crate::github::Adding::new(window, cx),
            server,
            server_said,
            held: None,
            holder: None,
            find_sample,
            kind: None,
            gone: false,
            stains: Stains::ToDo,
            ticked: BTreeSet::new(),
            opened: HashSet::new(),
            all_history: false,
            work,
            _subscriptions: subscriptions,
        };
        // The questions come from the library, which does not change while the app is open; the
        // answers come from the server, refreshed whenever it is reached.
        shell.lab_questions(window, cx);
        shell
    }

    /// Keep a watch alive for as long as the shell is.
    pub fn keep(&mut self, watch: Subscription) {
        self._subscriptions.push(watch);
    }

    pub fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
        if self.screen != screen {
            self.ticked.clear();
        }
        self.screen = screen;
        let plate = |n: &&Node| matches!(n.body, Body::Wells(_));
        if screen == Screen::Plates && !self.selected().is_some_and(|(_, n)| plate(&n)) {
            // The plate of this graph, else the latest one.
            let here = self.track.and_then(|t| self.store.track(t));
            let found = here
                .into_iter()
                .filter(|t| t.completed.is_none())
                .chain(self.active())
                .find_map(|t| Some((t.id, t.nodes.iter().rfind(plate)?.id)));
            if let Some((t, n)) = found {
                self.select(t, Some(n), cx);
            }
        }
        cx.notify();
    }

    /// The studies going on now.
    pub fn active(&self) -> impl Iterator<Item = &Track> {
        self.store.tracks().iter().filter(|t| t.completed.is_none())
    }

    /// Add or change a storage unit; every screen has it at once.
    pub fn save_unit(&mut self, unit: StorageUnit) -> labtrack_core::Result<()> {
        Rc::make_mut(&mut self.lib).save_unit(&self.folder.join("library"), unit)
    }

    /// A study was completed or reopened: keep it in view, in the list it is in now.
    pub fn after_status(&mut self, track: Uuid) {
        if let Some(t) = self.store.track(track) {
            self.studies = if t.completed.is_some() { Studies::Completed } else { Studies::Active };
        }
    }

    pub fn show_studies(&mut self, which: Studies, cx: &mut Context<Self>) {
        self.studies = which;
        self.keep_in_list(cx);
        cx.notify();
    }

    pub fn show_graph_kind(&mut self, kind: Option<String>, cx: &mut Context<Self>) {
        self.graph_kind = kind;
        self.keep_in_list(cx);
        cx.notify();
    }
    /// A new graph: if the list doesn't show its type, show all.
    pub fn show_kind(&mut self, track: Uuid) {
        if self.store.track(track).is_some_and(|t| self.graph_kind.as_ref().is_some_and(|k| *k != t.kind)) {
            self.graph_kind = None;
        }
        self.after_status(track);
    }
    fn listed(&self, t: &Track) -> bool {
        self.studies.has(t.completed.is_some()) && self.graph_kind.as_ref().is_none_or(|k| *k == t.kind)
    }

    /// The graph shown is one of the list's.
    fn keep_in_list(&mut self, cx: &mut Context<Self>) {
        if self.screen == Screen::Tracking && !self.selected().is_some_and(|(t, _)| self.listed(t)) {
            let first = self.store.tracks().iter().find(|t| self.listed(t));
            if let Some((t, n)) = first.map(|t| (t.id, t.nodes.first().map(|n| n.id))) {
                self.select(t, n, cx);
            }
        }
    }

    /// Active, Completed (and All), to choose which studies a screen shows.
    pub fn choose_studies(&self, all: bool, cx: &mut Context<Self>) -> Div {
        let choices = [
            (Studies::Active, "studies-active", "Active"),
            (Studies::Completed, "studies-completed", "Completed"),
            (Studies::All, "studies-all", "All"),
        ];
        div().flex().gap_1().children(choices.into_iter().filter(|c| all || c.0 != Studies::All).map(|(which, id, name)| {
            let on = self.studies == which || (!all && self.studies == Studies::All && which == Studies::Active);
            Button::new(id).small().label(name).selected(on).on_click(cx.listener(move |this, _, _, cx| {
                this.show_studies(which, cx);
            }))
        }))
    }

    /// What is selected. Something planned comes with its graph as it will be then.
    pub fn selected(&self) -> Option<(&Track, &Node)> {
        let t = self.store.track(self.track?)?;
        let id = self.node?;
        t.node(id).map(|n| (t, n)).or_else(|| Some((t.ahead(), t.ahead().node(id)?)))
    }

    /// Read the lab's library again, with the templates its graphs were started with.
    pub fn reload_library(&mut self) -> labtrack_core::Result<()> {
        let mut lib = Library::load(&self.folder.join("library"));
        self.store.settle(&mut lib)?;
        self.lib = Rc::new(lib);
        Ok(())
    }

    pub fn select(&mut self, track: Uuid, node: Option<Uuid>, cx: &mut Context<Self>) {
        if self.track != Some(track) {
            self.filter.conditions.clear();
        }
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
            "metadata" => "yaml",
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
            .child(faint(cx).px_1().pt_1().child("Your name"))
            .child(Input::new(&self.full_name).id("full-name"))
    }
}

impl Shell {
    /// Take back the last thing recorded here, by button or by ctrl-Z.
    ///
    /// Only what this run of labtrack recorded, and never the start of a graph. What it did is
    /// said out loud afterwards, because an undo that silently removes something from a lab's
    /// record is worse than no undo: the person has to be able to see what went.
    pub fn take_back(&mut self, _: &crate::TakeBack, window: &mut Window, cx: &mut Context<Self>) {
        let Some((track, event)) = self.store.last_of_mine() else {
            self.say("There is nothing left to take back", window, cx);
            return;
        };
        // Read before it goes, so the person is told what left rather than that something did.
        let what = self
            .store
            .track(track)
            .and_then(|t| t.events.iter().find(|e| e.id == event).map(|e| labtrack_core::report::says(t, e)))
            .unwrap_or_default();
        let by = self.store.get("initials").unwrap_or_default();
        match self.store.take_back(&by) {
            Ok(Some(_)) => {
                self.after_status(track);
                self.say(format!("Taken back: {what}"), window, cx);
            }
            Ok(None) => self.say("There is nothing left to take back", window, cx),
            Err(e) => self.warn(format!("{e}"), window, cx),
        }
        cx.notify();
    }

    /// Say to the server, now and then, that the graph on screen is still being worked on.
    ///
    /// Somebody counting a plate by eye writes nothing for an hour, and their lease would lapse
    /// under them. This is drawn through often, so it only speaks every few minutes, and quietly:
    /// a server out of reach is not something to interrupt a person about while they are counting.
    fn keep_holding(&mut self) {
        let Some(track) = self.track else {
            self.holder = None;
            return;
        };
        // Who has it: the store only asks the server now and then, so this is cheap to call here.
        self.holder = self.store.held_by(track);
        let fresh = self.held.is_some_and(|(was, when)| was == track && when.elapsed() < std::time::Duration::from_secs(150));
        if fresh {
            return;
        }
        let step = self.node.and_then(|n| self.store.track(track).and_then(|t| t.node(n).map(|n| n.kind.clone()))).unwrap_or_default();
        let _ = self.store.hold(track, &step);
        self.held = Some((track, std::time::Instant::now()));
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_holding();
        // Once, at the start: something has to hold focus for a shortcut to have anywhere to go,
        // and after that whatever the person clicks into holds it and the action still comes up
        // here on its way out.
        if !self.focused_once {
            self.focused_once = true;
            window.focus(&self.focus, cx);
        }
        let screen = match self.screen {
            Screen::Tracking => self.tracking(cx),
            Screen::Plates => self.plates(window, cx),
            Screen::Samples => self.samples(cx),
            Screen::Staining => self.staining(window, cx),
            Screen::Search => self.search_screen(cx),
            Screen::Analysis => self.analysis_screen(window, cx),
            Screen::Settings => self.settings(cx),
        };
        div()
            .size_full()
            .flex()
            .id("shell")
            .track_focus(&self.focus)
            .key_context("labtrack")
            .on_action(cx.listener(Self::take_back))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.nav(cx))
            .child(div().flex_1().min_w_0().h_full().child(screen))
            .when(!matches!(self.screen, Screen::Settings | Screen::Analysis), |d| d.child(self.detail(cx)))
    }
}
