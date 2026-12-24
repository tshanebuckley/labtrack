//! Graphs, modules and templates on GitHub: the settings, the bar above a graph (where it goes, Automatic,
//! Push now) and the dialog for entries of two computers that don't go together. The network is used in the
//! background; what is taken in or pushed is decided in `labtrack_core::sync`.

use crate::form::{menu, text_input, value};
use crate::look::{faint, labelled};
use crate::shell::Shell;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labdomain::data;
use labdomain::github::{Error, Info, Repo, Role, token_page};
use labtrack_core::event::When;
use labtrack_core::module;
use labtrack_core::state::Track;
use labtrack_core::sync::{self, Clash, Keep, Known, Share};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How often a repository is looked at for what others pushed, where a graph is on automatic.
const EVERY: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_secs(4);
/// GitHub allows other addresses: LABTRACK_GITHUB_API for an Enterprise server (or a stand-in on this computer).
const OTHER: &str = "LABTRACK_GITHUB_API";

/// Tokens by repository, in the system's keychain. Where there is none, only until labtrack is closed.
#[derive(Default)]
pub struct Tokens {
    here: HashMap<String, String>,
    /// Not the keychain (tests).
    pub only_here: bool,
}
impl Tokens {
    fn entry(&self, repo: &str) -> Option<keyring::Entry> {
        (!self.only_here).then(|| keyring::Entry::new("labtrack GitHub", &repo.to_lowercase()).ok()).flatten()
    }
    fn get(&mut self, repo: &str) -> Option<String> {
        let key = repo.to_lowercase();
        if !self.here.contains_key(&key) {
            let kept = self.entry(repo)?.get_password().ok()?;
            self.here.insert(key.clone(), kept);
        }
        self.here.get(&key).cloned()
    }
    /// Whether it is kept for the next time.
    fn set(&mut self, repo: &str, token: &str) -> bool {
        self.here.insert(repo.to_lowercase(), token.into());
        self.entry(repo).is_some_and(|e| e.set_password(token).is_ok())
    }
    fn forget(&mut self, repo: &str) {
        self.here.remove(&repo.to_lowercase());
        if let Some(e) = self.entry(repo) {
            let _ = e.delete_credential();
        }
    }
}

#[derive(Default)]
pub struct GitHub {
    pub tokens: Tokens,
    pub api: Option<String>,
    /// The repository being talked to.
    busy: Option<String>,
    /// How it went the last time, by repository, and when.
    last: HashMap<String, (Instant, String, Result<String, String>)>,
    pub clashes: Vec<Clash>,
    /// Files changed on both sides, by repository.
    both: HashMap<String, Vec<String>>,
    /// Analyses whose repository has moved on since they were installed.
    pub newer: Vec<labtrack_core::module::Newer>,
    /// How the last look for newer analyses went, and when it was looked.
    pub checked: Option<String>,
    looked: Option<Instant>,
}

/// The three things needed to put an analysis in from a repository.
pub struct Adding {
    pub repo: Entity<InputState>,
    pub path: Entity<InputState>,
    pub commit: Entity<InputState>,
}

impl Adding {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            repo: crate::form::text_input("", "owner/name", window, cx),
            path: crate::form::text_input("", "the folder in it, e.g. plugins/qpcr", window, cx),
            commit: crate::form::text_input("", "a commit; empty for the newest", window, cx),
        }
    }
}

impl GitHub {
    pub fn new() -> Self {
        Self {
            api: std::env::var(OTHER).ok().filter(|a| a.starts_with("https://") || a.starts_with("http://127.0.0.1:")),
            ..Default::default()
        }
    }
}

type Said<T> = Result<T, String>;
fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn many(n: usize, one: &str) -> String {
    let more = one.strip_suffix('y').map_or(format!("{one}s"), |s| format!("{s}ies"));
    format!("{n} {}", if n == 1 { one } else { &more })
}

impl Shell {
    fn repo(&mut self, name: &str) -> Said<Repo> {
        let token = self.github.tokens.get(name);
        self.repo_with(name, token.as_deref())
    }
    fn repo_with(&self, name: &str, token: Option<&str>) -> Said<Repo> {
        let repo = Repo::new(name, token).map_err(words)?.cached(&self.folder.join("github"));
        Ok(match &self.github.api {
            Some(api) => repo.at(api),
            None => repo,
        })
    }

    /// Look at GitHub by itself: soon after an entry in a graph that is on automatic, and now and then for those of others.
    pub fn watch_github(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let gone = this.update_in(cx, |this, window, cx| {
                    if let Some(repo) = this.due() {
                        this.exchange(&repo, &[], false, window, cx);
                    }
                    // Now and then, whether any analysis has moved on. This only reads: nothing is ever
                    // installed, or run, without being asked for.
                    if this.due_a_look() {
                        this.github.looked = Some(Instant::now());
                        this.check_plugins(window, cx);
                    }
                });
                if gone.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
    /// Whether to look for newer analyses: only where something is on automatic, and not oftener than this.
    fn due_a_look(&self) -> bool {
        const HOW_OFTEN: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);
        if self.github.busy.is_some() || !sync::shares(&self.store).values().any(|s| s.automatic) {
            return false;
        }
        if sync::repos(&self.store).iter().all(|r| r.role != Role::Modules) {
            return false;
        }
        self.github.looked.is_none_or(|at| at.elapsed() > HOW_OFTEN)
    }

    fn due(&self) -> Option<String> {
        if self.github.busy.is_some() {
            return None;
        }
        let shares = sync::shares(&self.store);
        shares.iter().filter(|(_, s)| s.automatic).find_map(|(track, s)| {
            let since = self.github.last.get(&s.repo).map(|(at, ..)| at.elapsed());
            let failed = self.github.last.get(&s.repo).is_some_and(|(.., r)| r.is_err());
            let clash = self.github.clashes.iter().any(|c| c.track == *track);
            let mine = !failed && !clash && sync::waiting(&self.store, &s.repo, *track) > 0;
            (mine || since.is_none_or(|t| t > EVERY)).then(|| s.repo.clone())
        })
    }

    /// Take in what a data repository has and this computer hasn't; push the graphs on automatic, and `also` these.
    pub fn exchange(&mut self, name: &str, also: &[Uuid], say: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.github.busy.is_some() {
            return;
        }
        let repo = match self.repo(name) {
            Ok(r) => r,
            Err(e) => return self.warn(e, window, cx),
        };
        self.github.busy = Some(name.into());
        cx.notify();
        let (name, also) = (name.to_string(), also.to_vec());
        cx.spawn_in(window, async move |this, cx| {
            let mut done: Said<(usize, usize, usize)> = Err("Others keep pushing at the same time. Try again".into());
            let mut taken = (0, 0);
            for _ in 0..6 {
                let r = repo.clone();
                let there = match cx.background_executor().spawn(async move { data::fetch(&r) }).await {
                    Ok(d) => d,
                    Err(e) => {
                        done = Err(words(e));
                        break;
                    }
                };
                let next = this.update_in(cx, |this, _, cx| {
                    let next = this.take_in(&name, &there, &also);
                    cx.notify();
                    next
                });
                let (took, push, message) = match next {
                    Ok(Ok(n)) => n,
                    Ok(Err(e)) => {
                        done = Err(e);
                        break;
                    }
                    Err(_) => return, // (the window was closed)
                };
                taken = (taken.0 + took.0, taken.1 + took.1);
                if !repo.has_token() {
                    done = Ok((taken.0, taken.1, 0));
                    break;
                }
                let (r, p) = (repo.clone(), push.clone());
                match cx.background_executor().spawn(async move { data::push(&r, &there, &p, &message).map(|x| x.0) }).await {
                    Ok(n) => {
                        let kept = this.update_in(cx, |this, _, _| sync::pushed(&mut this.store, &name, &push).map_err(words));
                        done = match kept {
                            Ok(Err(e)) => Err(e),
                            _ => Ok((taken.0, taken.1, n)),
                        };
                        break;
                    }
                    Err(Error::Moved) => continue,
                    Err(e) => {
                        done = Err(words(e));
                        break;
                    }
                }
            }
            let _ = this.update_in(cx, |this, window, cx| this.exchanged(&name, done, say, window, cx));
        })
        .detach();
    }

    /// The part between reading and pushing: ((new graphs, new entries), what to push, the line for the history).
    #[allow(clippy::type_complexity)]
    fn take_in(&mut self, name: &str, there: &data::Data, also: &[Uuid]) -> Said<((usize, usize), data::Push, String)> {
        let took = sync::take_in(&mut self.store, name, there).map_err(words)?;
        if took.entries > 0 {
            self.reload_library().map_err(words)?;
        }
        self.github.clashes.retain(|c| c.repo != name);
        self.github.clashes.extend(took.clashes);
        let shares = sync::shares(&self.store);
        let tracks: Vec<Uuid> = shares
            .iter()
            .filter(|(t, s)| s.repo == name && (s.automatic || also.contains(t)) && !self.github.clashes.iter().any(|c| c.track == **t))
            .map(|(t, _)| *t)
            .collect();
        let lib = self.lib.clone();
        let computer = std::env::var("COMPUTERNAME").or(std::env::var("HOSTNAME")).unwrap_or_default();
        let push = sync::outgoing(&mut self.store, &lib, there, &tracks, &computer).map_err(words)?;
        let by = self.store.get("initials").unwrap_or_default();
        let message = sync::message(&self.store, &push, &by);
        if let Some(problem) = took.problems.first() {
            // What can be read was taken in; the rest is said, and nothing is pushed over it.
            let more = took.problems.len() - 1;
            return Err(if more > 0 { format!("{problem} (and {more} more)") } else { problem.clone() });
        }
        Ok(((took.graphs, took.entries), push, message))
    }

    fn exchanged(&mut self, name: &str, done: Said<(usize, usize, usize)>, say: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.github.busy = None;
        let clashes = self.github.clashes.iter().filter(|c| c.repo == name).count();
        let text = done.map(|(graphs, entries, pushed)| {
            let mut parts = vec![];
            if entries > 0 {
                let new = if graphs > 0 { format!(" ({})", many(graphs, "new graph")) } else { String::new() };
                parts.push(format!("{} taken in{new}", many(entries, "entry")));
            }
            if pushed > 0 {
                parts.push(format!("{} pushed", many(pushed, "entry")));
            }
            if clashes > 0 {
                parts.push(format!("{} to decide", many(clashes, "graph")));
            }
            if parts.is_empty() { "Nothing new".to_string() } else { parts.join(", ") }
        });
        match &text {
            Ok(t) if say && clashes == 0 => self.say(format!("{name}: {t}"), window, cx),
            Ok(_) => {}
            Err(e) if say => self.warn(format!("{name}: {e}"), window, cx),
            Err(_) => {} // (shown where the graph is)
        }
        let first_graph = self.track.is_none();
        self.github.last.insert(name.into(), (Instant::now(), chrono::Local::now().format("%H:%M").to_string(), text));
        if first_graph && let Some(t) = self.store.tracks().iter().find(|t| t.completed.is_none()) {
            (self.track, self.node) = (Some(t.id), t.nodes.first().map(|n| n.id));
        }
        cx.notify();
    }

    /// Above a graph: where it is shared, by itself or not, and what still has to go.
    pub fn share_bar(&self, t: &Track, cx: &Context<Self>) -> Option<Div> {
        let repos: Vec<Known> = sync::data_repos(&self.store).into_iter().filter(|r| r.saves).collect();
        if repos.is_empty() {
            return None;
        }
        let id = t.id;
        let share = sync::shares(&self.store).remove(&id);
        let title = |r: &Known| format!("{} ({})", r.name, if r.private { "private" } else { "public" });
        let mut choices = vec![(String::new(), "Not on GitHub".to_string())];
        choices.extend(repos.iter().map(|r| (r.name.clone(), title(r))));
        let now =
            share.as_ref().map_or("Not on GitHub".to_string(), |s| repos.iter().find(|r| r.name == s.repo).map_or(s.repo.clone(), title));
        let me = cx.entity();
        let choose = menu("share-with", &now, choices, move |name, window, cx| {
            me.update(cx, |this, cx| this.share_with(id, name, window, cx));
        });
        let clash = self.github.clashes.iter().position(|c| c.track == id);
        let status = share.as_ref().map(|s| {
            let waiting = sync::waiting(&self.store, &s.repo, id);
            match (self.github.busy.as_deref() == Some(&*s.repo), self.github.last.get(&s.repo)) {
                (true, _) => ("Talking to GitHub…".to_string(), false),
                (_, Some((_, at, Err(e)))) => (format!("{at}: {e}"), true),
                (_, Some((_, at, Ok(_)))) if waiting == 0 => (format!("Up to date, {at}"), false),
                _ if waiting > 0 => (format!("{} to push", many(waiting, "entry")), false),
                _ => (String::new(), false),
            }
        });
        let automatic = share.as_ref().is_some_and(|s| s.automatic);
        let repo = share.as_ref().map(|s| s.repo.clone());
        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .text_sm()
                .child(div().w(px(250.)).flex_none().child(choose))
                .when_some(repo, |d, repo| {
                    let to = repo.clone();
                    d.child(Checkbox::new("automatic").label("Automatic").checked(automatic).on_click(cx.listener(
                        move |this, on: &bool, window, cx| {
                            let share = Share { repo: to.clone(), automatic: *on };
                            if let Err(e) = sync::share(&this.store, id, Some(share)) {
                                return this.warn(e.to_string(), window, cx);
                            }
                            if *on {
                                this.exchange(&to, &[], false, window, cx);
                            }
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::new("push-now")
                            .small()
                            .outline()
                            .label("Push now")
                            .disabled(self.github.busy.is_some())
                            .on_click(cx.listener(move |this, _, window, cx| this.exchange(&repo, &[id], true, window, cx))),
                    )
                })
                .when_some(clash, |d, i| {
                    d.child(
                        Button::new("clash")
                            .small()
                            .primary()
                            .label("Decide what stays…")
                            .on_click(cx.listener(move |this, _, window, cx| this.ask_clash(i, window, cx))),
                    )
                    .child(div().flex_1().min_w_0().truncate().child("Two computers changed the same thing."))
                })
                .when_some(status.filter(|_| clash.is_none()), |d, (text, wrong)| {
                    d.child(
                        div()
                            .id("share-status")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .text_color(if wrong { rgb(0x9B1C1C).into() } else { cx.theme().muted_foreground })
                            .child(text),
                    )
                }),
        )
    }

    fn share_with(&mut self, track: Uuid, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let set = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>, name: String| {
            let to = (!name.is_empty()).then_some(Share { repo: name, automatic: false });
            if let Err(e) = sync::share(&this.store, track, to) {
                this.warn(e.to_string(), window, cx);
            }
            cx.notify();
        };
        let public = sync::repos(&self.store).into_iter().any(|r| r.name == name && !r.private);
        if !public {
            return set(self, window, cx, name);
        }
        let shell = cx.entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let (shell, name) = (shell.clone(), name.clone());
            dialog
                .title("This repository is public")
                .w(px(520.))
                .child(format!(
                    "Anyone can read what is pushed to {name}: conditions, notes, initials, everything in the graph. What was pushed can't be made \
                     unseen by deleting it."
                ))
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().child(Button::new("cancel").outline().label("Cancel")))
                        .child(DialogAction::new().child(Button::new("ok").primary().label("Share it publicly"))),
                )
                .on_ok(move |_, window, cx| {
                    shell.update(cx, |this, cx| set(this, window, cx, name.clone()));
                    true
                })
        });
    }

    fn ask_clash(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clash) = self.github.clashes.get(i).cloned() else { return };
        let by = text_input(&self.store.get("initials").unwrap_or_default(), "Initials", window, cx);
        let shell = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let side = |id: &'static str, title: &str, gone: &[sync::Out], keep: Keep| {
                let (shell, clash, by) = (shell.clone(), clash.clone(), by.clone());
                let shown: Vec<Div> = gone
                    .iter()
                    .map(|o| div().text_sm().pb_2().child(o.text()).child(faint(cx).child(format!("Doesn't fit: {}", o.why))))
                    .collect();
                div()
                    .flex_1()
                    .min_w_0()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_semibold().child(title.to_string()))
                    .child(faint(cx).child("Then these are taken back. They stay readable in the history:"))
                    .child(div().id(id).flex_1().max_h(px(330.)).overflow_y_scroll().children(shown))
                    .child(Button::new(SharedString::from(format!("keep-{id}"))).primary().label(title.to_string()).on_click(
                        move |_, window, cx| {
                            let by = value(&by, cx);
                            let done = shell.update(cx, |this, cx| {
                                let done = sync::settle(&mut this.store, &clash, keep, &by);
                                if done.is_ok() {
                                    this.github.clashes.retain(|c| c.track != clash.track);
                                    if this.selected().is_none() {
                                        this.node = this.store.track(clash.track).and_then(|t| t.nodes.first()).map(|n| n.id);
                                    }
                                }
                                cx.notify();
                                done
                            });
                            match done {
                                Ok(_) => {
                                    window.close_dialog(cx);
                                    // The decision goes to the others.
                                    shell.update(cx, |this, cx| this.exchange(&clash.repo, &[clash.track], true, window, cx));
                                }
                                Err(e) => shell.update(cx, |this, cx| this.warn(e.to_string(), window, cx)),
                            }
                        },
                    ))
            };
            dialog
                .title("Changed on two computers")
                .w(px(900.))
                .margin_top(px(40.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(format!("{}: all other entries of both are kept. These don't go together:", clash.name))
                        .child(div().flex().gap_3().child(side("mine", "Keep this computer's", &clash.theirs_out, Keep::Mine)).child(side(
                            "theirs",
                            "Keep those on GitHub",
                            &clash.mine_out,
                            Keep::Theirs,
                        )))
                        .child(labelled("Your initials *", Input::new(&by).id("clash-by"), cx).w(px(110.))),
                )
                .footer(DialogFooter::new().child(DialogClose::new().child(Button::new("cancel").outline().label("Decide later"))))
        });
    }

    // ---- settings

    pub fn github_settings(&self, cx: &Context<Self>) -> Div {
        let tag = self.store.tag();
        let rows: Vec<Div> = sync::repos(&self.store)
            .into_iter()
            .map(|r| {
                let name = r.name.clone();
                let button =
                    |id: &str, label: String| Button::new(SharedString::from(format!("{id}-{name}"))).ghost().xsmall().label(label);
                let idle = self.github.busy.is_none();
                let status = match (self.github.busy.as_ref() == Some(&r.name), self.github.last.get(&r.name)) {
                    (true, _) => "Talking to GitHub…".to_string(),
                    (_, Some((_, at, Ok(t) | Err(t)))) => format!("{at}: {t}"),
                    _ => String::new(),
                };
                let mut line = div().flex().items_center().gap_2().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().font_semibold().child(r.name.clone()))
                        .child(faint(cx).child(format!(
                            "{} · {}{}",
                            match r.role {
                                Role::Modules => "Modules: conditions, vessels, samples",
                                Role::Templates => "Graph templates",
                                _ => "Data: graphs",
                            },
                            if r.private { "private" } else { "public" },
                            if r.saves { "" } else { " · can only be read" }
                        )))
                        .child(faint(cx).child(status)),
                );
                let repo = r.clone();
                if r.role == Role::Data {
                    line = line.child(
                        button("get", "Look for new entries".into())
                            .disabled(!idle)
                            .on_click(cx.listener(move |this, _, window, cx| this.exchange(&repo.name, &[], true, window, cx))),
                    );
                } else {
                    let to = r.clone();
                    line = line.child(
                        button("get", "Get new files".into())
                            .disabled(!idle)
                            .on_click(cx.listener(move |this, _, window, cx| this.exchange_files(&repo, Files::Get, window, cx))),
                    );
                    if r.saves {
                        line = line.child(
                            button("publish", "Publish the lab's files".into())
                                .disabled(!idle)
                                .on_click(cx.listener(move |this, _, window, cx| this.exchange_files(&to, Files::Publish, window, cx))),
                        );
                    }
                }
                let (again, gone) = (r.name.clone(), r.name.clone());
                line = line
                    .child(
                        button("token", if r.saves { "New token".into() } else { "Add a token".into() })
                            .on_click(cx.listener(move |this, _, window, cx| this.ask_repo(Some(again.clone()), window, cx))),
                    )
                    .child(button("forget", "Remove".into()).on_click(cx.listener(move |this, _, window, cx| {
                        this.github.tokens.forget(&gone);
                        this.github.clashes.retain(|c| c.repo != gone);
                        match sync::forget(&mut this.store, &gone) {
                            Ok(()) => {
                                this.say(format!("{gone} is removed from labtrack. Nothing was deleted on GitHub or here"), window, cx)
                            }
                            Err(e) => this.warn(e.to_string(), window, cx),
                        }
                        cx.notify();
                    })));
                let both = self.github.both.get(&r.name).filter(|b| !b.is_empty()).map(|b| {
                    let (mine, theirs) = (r.clone(), r.clone());
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(0xFFF4E0))
                        .text_sm()
                        .child(div().flex_1().child(format!("Changed here and on GitHub: {}", b.join(", "))))
                        .child(
                            button("use-mine", "Use the lab's".into())
                                .on_click(cx.listener(move |this, _, window, cx| this.exchange_files(&mine, Files::Mine, window, cx))),
                        )
                        .child(
                            button("use-theirs", "Use GitHub's".into())
                                .on_click(cx.listener(move |this, _, window, cx| this.exchange_files(&theirs, Files::Theirs, window, cx))),
                        )
                });
                div().py_2().border_b_1().border_color(cx.theme().border).child(line).children(both)
            })
            .collect();
        let duplicates = self.store.duplicates();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(rows.is_empty(), |d| {
                d.child(faint(cx).child(
                    "Share graphs, modules and templates through repositories on GitHub, private or public. Each repository holds one of these.",
                ))
            })
            .children(rows)
            .when(!tag.is_empty(), |d| d.child(faint(cx).child(format!("This computer's codes have the letter {tag}: SL-{tag}0012."))))
            .when(!duplicates.is_empty(), |d| {
                let list = duplicates.iter().take(12).map(|x| x.0.as_str()).collect::<Vec<_>>().join(", ");
                let more = duplicates.len().saturating_sub(12);
                let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                d.child(div().p_2().rounded_md().bg(rgb(0xFFF4E0)).text_sm().child(format!(
                    "Two samples each have these codes, given before the computers had letters: {list}{more}. Tell them apart by their study."
                )))
            })
            .child(div().flex().child(
                Button::new("add-repo").small().outline().label("Add a repository…").on_click(
                    cx.listener(|this, _, window, cx| this.ask_repo(None, window, cx)),
                ),
            ))
    }

    fn ask_repo(&mut self, name: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let new = name.is_none();
        let shell = cx.entity();
        let form = cx.new(|cx| RepoForm {
            name: text_input(name.as_deref().unwrap_or(""), "owner/name, or its address", window, cx),
            token: cx.new(|cx| InputState::new(window, cx).placeholder("github_pat_…").masked(true)),
            role: Role::Data,
            fixed: !new,
            busy: false,
            error: None,
        });
        window.open_dialog(cx, move |dialog, _, _| {
            let (shell, form) = (shell.clone(), form.clone());
            dialog
                .title(if new { "Add a repository" } else { "A token for this repository" })
                .w(px(640.))
                .margin_top(px(60.))
                .overlay_closable(false)
                .child(form.clone())
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().child(Button::new("cancel").outline().label("Cancel")))
                        .child(DialogAction::new().child(Button::new("ok").primary().label("Connect"))),
                )
                .on_ok(move |_, window, cx| {
                    shell.update(cx, |this, cx| this.connect(form.clone(), window, cx));
                    false // (closed once GitHub said yes)
                })
        });
    }

    fn connect(&mut self, form: Entity<RepoForm>, window: &mut Window, cx: &mut Context<Self>) {
        let (name, token, role, busy) = {
            let f = form.read(cx);
            (value(&f.name, cx), value(&f.token, cx), f.role, f.busy)
        };
        if busy {
            return;
        }
        let fail = |form: &Entity<RepoForm>, e: String, cx: &mut Context<Self>| {
            form.update(cx, |f, cx| {
                (f.busy, f.error) = (false, Some(e));
                cx.notify();
            })
        };
        let repo = match self.repo_with(&name, Some(token.as_str()).filter(|t| !t.is_empty())) {
            Ok(r) => r,
            Err(e) => return fail(&form, e, cx),
        };
        form.update(cx, |f, cx| {
            (f.busy, f.error) = (true, None);
            cx.notify();
        });
        let saves = repo.has_token();
        cx.spawn_in(window, async move |this, cx| {
            let asked = cx.background_executor().spawn(async move { say_what_it_holds(&repo, role) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let done = asked.and_then(|info| sync::remember(&this.store, &info, saves).map_err(words));
                let known = match done {
                    Ok(k) => k,
                    Err(e) => return fail(&form, e, cx),
                };
                let kept = !saves || this.github.tokens.set(&known.name, &token);
                window.close_dialog(cx);
                if !kept {
                    this.warn("This computer has no keychain labtrack can use, so the token is forgotten when labtrack closes", window, cx);
                }
                match known.role {
                    Role::Data => this.exchange(&known.name, &[], true, window, cx),
                    _ => this.exchange_files(&known, Files::Get, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Modules or templates: get what is new there, or publish what is new here.
    fn exchange_files(&mut self, known: &Known, how: Files, window: &mut Window, cx: &mut Context<Self>) {
        if self.github.busy.is_some() {
            return;
        }
        let repo = match self.repo(&known.name) {
            Ok(r) => r,
            Err(e) => return self.warn(e, window, cx),
        };
        let library = self.folder.join("library");
        let (here, last) = (sync::files_for(&self.store, &library, known), sync::last(&self.store, &known.name));
        self.github.busy = Some(known.name.clone());
        cx.notify();
        let (known, by) = (known.clone(), self.store.get("initials").unwrap_or_default());
        cx.spawn_in(window, async move |this, cx| {
            let role = known.role;
            let done = cx.background_executor().spawn(async move { files(&repo, &library, here, last, role, how, &by) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.github.busy = None;
                let done = done.and_then(|d| {
                    sync::set_last(&this.store, &known.name, &d.last).map_err(words)?;
                    this.github.both.insert(known.name.clone(), d.both);
                    this.reload_library().map_err(words)?;
                    Ok(d.says)
                });
                match &done {
                    Ok(t) => this.say(format!("{}: {t}", known.name), window, cx),
                    Err(e) => this.warn(format!("{}: {e}", known.name), window, cx),
                }
                this.github.last.insert(known.name.clone(), (Instant::now(), chrono::Local::now().format("%H:%M").to_string(), done));
                cx.notify();
            });
        })
        .detach();
    }
}

/// What a repository holds; one that doesn't say so yet is marked with the role chosen.
fn say_what_it_holds(repo: &Repo, role: Role) -> Said<Info> {
    let info = repo.info().map_err(words)?;
    if info.role.is_some() {
        if repo.has_token() {
            // (Shows that the token can save, now rather than at the first push.)
            repo.can_save().map_err(words)?;
        }
        return Ok(info);
    }
    if !repo.has_token() {
        return Err(format!("{} doesn't say what it holds. Connect it with a token, and labtrack marks it", info.name));
    }
    repo.mark(role).map_err(words)?;
    repo.info().map_err(words)
}

#[derive(Clone, Copy, PartialEq)]
enum Files {
    Get,
    Publish,
    /// Of those changed on both sides: the lab's go there, or GitHub's come here.
    Mine,
    Theirs,
}
struct Exchanged {
    last: BTreeMap<String, String>,
    both: Vec<String>,
    says: String,
}

fn files(
    repo: &Repo,
    library: &Path,
    mut here: labdomain::files::Files,
    last: BTreeMap<String, String>,
    role: Role,
    how: Files,
    by: &str,
) -> Said<Exchanged> {
    let there = repo.snapshot().map_err(words)?;
    let mut c = sync::compare(&here, &there, &last, role);
    let mut after = there.clone();
    let both = std::mem::take(&mut c.both);
    let (get, publish) = match how {
        Files::Get => (c.pull, vec![]),
        Files::Publish => (vec![], c.push),
        Files::Mine => (vec![], both.clone()),
        Files::Theirs => (both.clone(), vec![]),
    };
    let says = if !get.is_empty() {
        let new = labdomain::files::read(repo, &there, &get).map_err(words)?;
        sync::take_files(library, role, &new).map_err(words)?;
        here.extend(new);
        format!("got {}", get.join(", "))
    } else if !publish.is_empty() {
        let new = here.iter().filter(|(p, _)| publish.contains(p)).map(|(p, t)| (p.clone(), t.clone())).collect();
        after = labdomain::files::save(repo, &there, new, &format!("{by}: {}", publish.join(", "))).map_err(words)?;
        format!("published {}", publish.join(", "))
    } else {
        "nothing new".into()
    };
    let settled = matches!(how, Files::Mine | Files::Theirs);
    Ok(Exchanged { last: labdomain::files::agreed(&last, &here, &after), both: if settled { vec![] } else { both }, says })
}

struct RepoForm {
    name: Entity<InputState>,
    token: Entity<InputState>,
    role: Role,
    fixed: bool,
    busy: bool,
    error: Option<String>,
}

impl Render for RepoForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let roles = [
            (Role::Data, "data", "Data: graphs and their samples"),
            (Role::Modules, "modules", "Modules: conditions, vessels, samples"),
            (Role::Templates, "templates", "Graph templates"),
        ];
        let now = roles.iter().find(|r| r.0 == self.role).map_or("", |r| r.2);
        let me = cx.entity();
        let choose = menu("repo-role", now, roles.map(|r| (r.1.to_string(), r.2.to_string())).to_vec(), move |id, _, cx| {
            me.update(cx, |this, cx| {
                this.role = roles.iter().find(|r| r.1 == id).map_or(Role::Data, |r| r.0);
                cx.notify();
            })
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_2()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(labelled("Repository *", Input::new(&self.name).id("repo-name").disabled(self.fixed), cx).flex_1())
                    .when(!self.fixed, |d| d.child(labelled("If it is new, it is for", choose, cx).w(px(290.)))),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_end()
                    .child(labelled("Token (not needed to read a public one)", Input::new(&self.token).id("repo-token"), cx).flex_1())
                    .child(Button::new("make-token").outline().label("Make a token on GitHub…").on_click(cx.listener(|this, _, _, cx| {
                        match labdomain::github::repo_name(&value(&this.name, cx)) {
                            Some(name) => cx.open_url(&token_page("labtrack", &name)),
                            None => this.error = Some("Write the repository's name first (owner/name)".into()),
                        }
                        cx.notify();
                    }))),
            )
            .child(faint(cx).child(
                "On GitHub's page, under Repository access, choose Only select repositories and this one. Copy the token it shows, and paste it \
                 here. It is kept in this computer's keychain and only ever sent to GitHub.",
            ))
            .when(self.busy, |d| d.child(faint(cx).child("Asking GitHub…")))
            .when_some(self.error.clone(), |d, e| {
                d.child(div().id("error").test_support().px_3().py_2().rounded_md().bg(rgb(0xFDECEA)).text_color(rgb(0x9B1C1C)).child(e))
            })
    }
}

impl Shell {
    /// Put in one of the modules labtrack carries, pinned to the commit labtrack was built from.
    pub fn put_plugin_in(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.folder.join("library");
        match module::install_carried(&library, id, &When::now().date.to_string()) {
            Ok(p) => {
                self.reload_plugins(cx);
                self.say(format!("{} is in", p.name), window, cx);
            }
            Err(e) => self.warn(e.to_string(), window, cx),
        }
    }

    /// Take a module out. What was recorded under it stays recorded, pins and all.
    pub fn take_plugin_out(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.folder.join("library");
        match module::remove(&library, id) {
            Ok(()) => {
                self.reload_plugins(cx);
                self.say("Taken out; what it worked out is still recorded", window, cx);
            }
            Err(e) => self.warn(e.to_string(), window, cx),
        }
    }

    /// Install the newer one a repository has. The analyses already recorded keep the pin they were run with.
    pub fn move_plugin_up(&mut self, newer: &module::Newer, window: &mut Window, cx: &mut Context<Self>) {
        let repo = match self.repo(&newer.pin.repo) {
            Ok(r) => r,
            Err(e) => return self.warn(e, window, cx),
        };
        let library = self.folder.join("library");
        let day = When::now().date.to_string();
        match module::install_from(&library, &repo, &newer.pin.path, Some(&newer.commit), &day) {
            Ok(p) => {
                let id = newer.id.clone();
                self.github.newer.retain(|n| n.id != id);
                self.reload_plugins(cx);
                let was = newer.pin.short();
                self.say(format!("{} is now at {} (was {was})", p.name, &newer.commit[..7.min(newer.commit.len())]), window, cx);
            }
            Err(e) => self.warn(e.to_string(), window, cx),
        }
    }

    /// Install a module from a module repository.
    pub fn add_plugin(&mut self, repo: &str, path: &str, commit: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let got = match self.repo(repo) {
            Ok(r) => module::install_from(&self.folder.join("library"), &r, path, commit, &When::now().date.to_string()),
            Err(e) => return self.warn(e, window, cx),
        };
        match got {
            Ok(p) => {
                self.reload_plugins(cx);
                let pin = p.pin.clone().unwrap_or_default();
                self.say(format!("{} is in, at {}", p.name, pin.short()), window, cx);
            }
            Err(e) => self.warn(e.to_string(), window, cx),
        }
    }

    /// Ask the module repositories whether any installed module has moved on. Reads only; installs nothing.
    pub fn check_plugins(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let modules: Vec<String> = sync::repos(&self.store).into_iter().filter(|r| r.role == Role::Modules).map(|r| r.name).collect();
        let (mut newer, mut problems) = (vec![], vec![]);
        for name in &modules {
            match self.repo(name) {
                Ok(repo) => {
                    let (found, said) = module::look_for_newer(&self.lib.modules, &repo);
                    newer.extend(found);
                    problems.extend(said);
                }
                Err(e) => problems.push(e),
            }
        }
        self.github.checked = Some(match (newer.len(), problems.is_empty()) {
            (0, true) => "Every module is at the newest commit of its repository.".into(),
            (0, false) => problems.join("; "),
            (n, true) => format!("{n} to move up."),
            (n, false) => format!("{n} to move up; {}", problems.join("; ")),
        });
        self.github.newer = newer;
        cx.notify();
    }

    /// Read the library and its analyses again after a module went in or out: a module holds both.
    pub fn reload_plugins(&mut self, cx: &mut Context<Self>) {
        let _ = self.reload_library();
        self.work.plugins = std::rc::Rc::new(labtrack_core::plugin::Plugins::of(&self.lib.modules));
        cx.notify();
    }
}
