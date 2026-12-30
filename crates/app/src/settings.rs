//! Settings: where the data is, the library, and tracking graphs in and out.

use crate::form::{pick, text_input, value};
use crate::look::{faint, labelled};
use crate::sheet::Ask;
use crate::shell::{Screen, Shell, Studies};
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labdomain::github::Role;
use labtrack_core::store::Bundle;
use labtrack_core::sync;
use uuid::Uuid;

impl Shell {
    /// One graph (or all), whole, as a file for another labtrack or a server.
    pub fn export_graphs(&mut self, id: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>) {
        let bundle = self.store.bundle(id.as_ref().map(std::slice::from_ref));
        match serde_json::to_string_pretty(&bundle) {
            Ok(text) => self.export("graphs", &text, window, cx),
            Err(e) => self.warn(e.to_string(), window, cx),
        }
    }

    fn import_graphs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked =
            cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let path = match asked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(e)) => {
                    let _ = this.update_in(cx, |this, window, cx| this.warn(format!("The file dialog did not open: {e}"), window, cx));
                    None
                }
                _ => None,
            };
            let Some(path) = path else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let read = std::fs::read_to_string(&path)
                    .map_err(labtrack_core::Error::from)
                    .and_then(|t| Ok(serde_json::from_str::<Bundle>(&t)?));
                let done = read.and_then(|b| this.store.bring_in(b)).and_then(|n| this.reload_library().map(|_| n));
                match done {
                    Ok(0) => this.say("Everything in that file is here already", window, cx),
                    Ok(n) => this.say(format!("Brought in {n} entries"), window, cx),
                    Err(e) => this.warn(format!("Nothing was brought in: {e}"), window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Built first: it reads the library and the repositories, which the rest of this borrows.
        let analyses = self.analyses_settings(cx);
        let part = |name: &str| div().flex().flex_col().gap_2().pb_5().child(div().font_semibold().child(name.to_string()));
        let lib = &self.lib;
        let names = |l: Vec<&String>| l.into_iter().cloned().collect::<Vec<_>>().join(", ");
        let line = |name: &str, v: String| {
            div()
                .flex()
                .gap_3()
                .text_sm()
                .child(div().w(px(130.)).flex_none().text_color(cx.theme().muted_foreground).child(name.to_string()))
                .child(div().flex_1().min_w_0().child(v))
        };
        let events: usize = self.store.tracks().iter().map(|t| t.events.len()).sum();
        let problems: Vec<Div> = lib
            .problems
            .iter()
            .map(|p| div().px_3().py_2().rounded_md().bg(rgb(0xFDECEA)).text_color(rgb(0x9B1C1C)).text_sm().child(p.clone()))
            .collect();
        let units: Vec<Div> = lib
            .storage
            .iter()
            .map(|u| {
                let kept: Vec<_> = self
                    .store
                    .tracks()
                    .iter()
                    .flat_map(|t| &t.nodes)
                    .filter(|n| n.active())
                    .filter_map(|n| n.place.as_ref())
                    .filter(|p| p.unit.eq_ignore_ascii_case(&u.id))
                    .collect();
                let boxes: std::collections::BTreeSet<&str> = kept.iter().map(|p| p.box_name.as_str()).filter(|b| !b.is_empty()).collect();
                let (id, find) = (u.id.clone(), u.id.clone());
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_sm()
                    .child(div().w(px(130.)).flex_none().font_semibold().child(u.id.clone()))
                    .child(div().w(px(80.)).flex_none().child(format!("{} °C", u.temperature)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child([u.name.clone(), u.note.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")),
                    )
                    .child(faint(cx).child({
                        let s = |n: usize| if n == 1 { "" } else { "s" };
                        format!("{} sample{}, {} box{}", kept.len(), s(kept.len()), boxes.len(), if boxes.len() == 1 { "" } else { "es" })
                    }))
                    .child(Button::new(SharedString::from(format!("see-{id}"))).ghost().xsmall().label("See what is in it").on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.find_sample.update(cx, |s, cx| s.set_value(find.clone(), window, cx));
                            (this.kind, this.studies) = (None, Studies::All);
                            this.open(Screen::Samples, cx);
                        }),
                    ))
                    .child(
                        Button::new(SharedString::from(format!("change-{id}")))
                            .ghost()
                            .xsmall()
                            .label("Change")
                            .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Unit(Some(id.clone())), window, cx))),
                    )
            })
            .collect();
        let library = self.folder.join("library");
        div().size_full().overflow_y_scrollbar()
            .child(
                div().p_6().max_w(px(860.)).flex().flex_col()
                    .child(div().text_xl().font_semibold().pb_4().child("Settings"))
                    .child(
                        part("Data")
                            .child(line("File", self.store.path().display().to_string()))
                            .child(line("Holds", format!("{} tracking graphs, {events} entries", self.store.tracks().len())))
                            .child(faint(cx).child("Keep this file on this computer, not on a shared drive: a database on a shared drive can be damaged.")),
                    )
                    .child(
                        part("Storage units")
                            .children(units)
                            .child(div().flex().child(Button::new("add-unit").small().outline().label("Add a storage unit").on_click(cx.listener(|this, _, window, cx| this.ask(Ask::Unit(None), window, cx))))),
                    )
                    .child(
                        part("The lab's server")
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_end()
                                    .child(labelled("Machine", Input::new(&self.server.host).id("server-host"), cx).flex_1().min_w_0())
                                    .child(labelled("Port", Input::new(&self.server.port).id("server-port"), cx).w(px(70.)))
                                    .child(labelled("Database", Input::new(&self.server.database).id("server-db"), cx).w(px(150.)))
                                    .child(labelled("Sign in as", Input::new(&self.server.user).id("server-user"), cx).w(px(150.))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_end()
                                    .child(
                                        Button::new("server-encrypted")
                                            .small()
                                            .when(self.server.encrypted, |b| b.primary())
                                            .when(!self.server.encrypted, |b| b.outline())
                                            .label(match self.server.encrypted {
                                                true => "Encrypted",
                                                false => "Not encrypted",
                                            })
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                this.server.encrypted = !this.server.encrypted;
                                                cx.notify();
                                            })),
                                    )
                                    .when(self.server.encrypted, |d| {
                                        d.child(
                                            labelled("Its certificate", Input::new(&self.server.certificate).id("server-cert"), cx)
                                                .flex_1()
                                                .min_w_0(),
                                        )
                                    })
                                    .when(!self.server.encrypted, |d| {
                                        d.child(faint(cx).child("Only reasonable for a server on this machine."))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .child(Button::new("server-connect").small().primary().label("Connect").on_click(
                                        cx.listener(|this, _, window, cx| this.connect_server(window, cx)),
                                    ))
                                    .child(Button::new("server-send-all").small().outline().label("Send everything up").on_click(
                                        cx.listener(|this, _, window, cx| this.send_everything(window, cx)),
                                    ))
                                    .child(Button::new("server-off").small().outline().label("Work alone").on_click(
                                        cx.listener(|this, _, _window, cx| this.disconnect_server(cx)),
                                    )),
                            )
                            .child(faint(cx).child(
                                "Each person signs in as themselves, since that is how the server knows who is holding an experiment. The certificate is only wanted where a server has its own, as a hosted one does.",
                            ))
                            .children((!self.server_said.is_empty()).then(|| line("Said", self.server_said.clone())))
                            .children(match self.store.waiting().map(|w| w.len()).unwrap_or(0) {
                                0 => None,
                                n => Some(line("Waiting to go up", format!("{n} entries"))),
                            })
                            .child(line("This computer", self.computer_name()))
                            .child(div().pt_2().text_sm().font_weight(FontWeight::MEDIUM).child("How long an experiment stays checked out"))
                            .child(faint(cx).child(
                                "After somebody stops working on it. It renews while they are, so this is how long it survives being left alone: long enough that counting a plate by eye does not lose it, short enough that a laptop shut on Friday does not hold it all weekend.",
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_3()
                                    .items_end()
                                    .children(self.server.quiet.iter().map(|(step, state)| {
                                        // A step is a sample for most of them and a graph of its own for a run.
                                        let name = self
                                            .lib
                                            .sample(step)
                                            .map(|s| s.name.clone())
                                            .or_else(|| self.lib.track(step).map(|t| t.name.clone()))
                                            .unwrap_or_else(|| step.clone());
                                        labelled(name, Input::new(state).id(SharedString::from(format!("quiet-{step}"))), cx).w(px(120.))
                                    }))
                                    .child(
                                        labelled("Anything else", Input::new(&self.server.quiet_otherwise).id("quiet-else"), cx)
                                            .w(px(120.)),
                                    )
                                    .child(Button::new("quiet-keep").small().outline().label("Keep these times").on_click(
                                        cx.listener(|this, _, _window, cx| this.keep_quiet_times(cx)),
                                    )),
                            ),
                    )
                    .child(
                        part("What this lab fills in")
                            .child(faint(cx).child(
                                "The questions labtrack cannot answer and the lab can: which microscope, which reader, the kit you buy. Set once here and everybody has them, so nobody types the same name into every form on every machine. Somebody who works differently can answer on the form itself and theirs wins. Leave one empty to take the lab's away.",
                            ))
                            .child(match self.lab.is_empty() {
                                true => faint(cx).child("Connect to the lab's server to set these.").into_any_element(),
                                false => div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_3()
                                    .items_end()
                                    .children(self.lab.iter().map(|(key, label, state)| {
                                        labelled(label.clone(), Input::new(state).id(SharedString::from(format!("lab-{key}"))), cx)
                                            .w(px(190.))
                                    }))
                                    .child(Button::new("lab-keep").small().outline().label("Keep these for the lab").on_click(
                                        cx.listener(|this, _, _window, cx| this.keep_lab_defaults(cx)),
                                    ))
                                    .into_any_element(),
                            }),
                    )
                    .child(part("GitHub").child(self.github_settings(cx)))
                    .child(
                        part("Library: what can be tracked and recorded")
                            .child(line("Graph templates", lib.tracks.iter().map(|t| format!("{} (version {})", t.name, t.version)).collect::<Vec<_>>().join(", ")))
                            .child(line("Conditions", names(lib.applicable().into_iter().map(|c| &c.name).collect())))
                            .child(line("Vessels", names(lib.vessels.iter().map(|v| &v.name).collect())))
                            .child(line("Samples", names(lib.samples.iter().map(|s| &s.name).collect())))
                            .children(problems)
                            .child(faint(cx).child("These come from the modules below. A lab can add its own alongside them with files in the library folder (README.txt there says how): YAML for graph templates, vessels and samples, JSON for conditions. LabelForge's condition files work as they are."))
                            .child(
                                div().flex().gap_2()
                                    .child(Button::new("open-library").small().outline().label("Open the library folder").on_click(cx.listener({
                                        let library = library.clone();
                                        move |_, _, _, cx| cx.open_with_system(&library)
                                    })))
                                    .child(Button::new("reload-library").small().outline().label("Reload the library").on_click(cx.listener(|this, _, window, cx| {
                                        if let Err(e) = this.reload_library() {
                                            return this.warn(e.to_string(), window, cx);
                                        }
                                        match this.lib.problems.len() {
                                            0 => this.say("Library reloaded", window, cx),
                                            n => this.warn(format!("Library reloaded; {n} to put right"), window, cx),
                                        }
                                        cx.notify();
                                    }))),
                            ),
                    )
                    .child(
                        part("Tracking graphs in and out")
                            .child(faint(cx).child("A file with whole histories, for another labtrack (or, later, a server). One graph: Export graph on the Tracking screen."))
                            .child(
                                div().flex().gap_2()
                                    .child(Button::new("export-all").small().outline().label("Export all graphs").on_click(cx.listener(|this, _, window, cx| this.export_graphs(None, window, cx))))
                                    .child(Button::new("import").small().outline().label("Import a file…").on_click(cx.listener(|this, _, window, cx| this.import_graphs(window, cx)))),
                            ),
                    )
                    .child(part("Modules: what can be tracked, and what works it out").child(analyses))
                    .child(part("About").child(line("labtrack", env!("CARGO_PKG_VERSION").into()))),
            )
            .into_any_element()
    }
}

impl Shell {
    /// The modules installed, what each holds and is pinned to, and what can be put in or moved on.
    fn analyses_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let faint_text = |t: String| faint(cx).text_sm().child(t);
        let installed: Vec<Div> = self
            .lib
            .modules
            .all
            .iter()
            .map(|m| {
                let (id, name, holds) = (m.id.clone(), m.name.clone(), m.in_short());
                let core = id == labtrack_core::module::CORE;
                let pin = m.pin.clone().unwrap_or_default();
                let newer = self.github.newer.iter().find(|n| n.id == id).cloned();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(div().w(px(130.)).flex_none().text_sm().child(format!("{name} v{}", m.version)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_xs().child(holds))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(pin.in_short())),
                    )
                    .when_some(newer.clone(), |d, n| {
                        d.child(
                            Button::new(SharedString::from(format!("update-{id}")))
                                .small()
                                .primary()
                                .label(format!("Move up to {}", n.commit.chars().take(7).collect::<String>()))
                                .tooltip("Installs it; what was recorded before keeps the pins it was recorded under")
                                .on_click(cx.listener({
                                    let n = n.clone();
                                    move |this, _, window, cx| this.move_plugin_up(&n, window, cx)
                                })),
                        )
                    })
                    .when(!core, |d| {
                        d.child(
                            Button::new(SharedString::from(format!("remove-{id}")))
                                .small()
                                .ghost()
                                .label("Take out")
                                .on_click(cx.listener(move |this, _, window, cx| this.take_plugin_out(&id, window, cx))),
                        )
                    })
            })
            .collect();
        let offered: Vec<Div> = labtrack_core::module::carried(&self.folder.join("library"))
            .into_iter()
            .filter(|o| o.installed.is_none())
            .map(|o| {
                let id = o.id.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(div().w(px(130.)).flex_none().text_sm().child(format!("{} v{}", o.name, o.version)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_xs().child(o.holds.clone()))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(o.description.clone())),
                    )
                    .child(
                        Button::new(SharedString::from(format!("install-{id}")))
                            .small()
                            .outline()
                            .label("Put it in")
                            .on_click(cx.listener(move |this, _, window, cx| this.put_plugin_in(&id, window, cx))),
                    )
            })
            .collect();
        let modules: Vec<String> = sync::repos(&self.store).into_iter().filter(|r| r.role == Role::Modules).map(|r| r.name).collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(faint_text(
                "A module holds what a graph is made of — conditions, vessels, samples, graph templates — and may hold an \
                 analysis. Each is pinned to one commit, so what was recorded can be traced to exactly what it was recorded \
                 under. A newer one is never installed by itself."
                    .into(),
            ))
            .children(installed)
            .children(
                self.lib
                    .modules
                    .problems
                    .iter()
                    .chain(self.work.plugins.problems.iter())
                    .map(|p| div().px_3().py_2().rounded_md().bg(rgb(0xFDECEA)).text_color(rgb(0x9B1C1C)).text_sm().child(p.clone())),
            )
            .when(!offered.is_empty(), |d| {
                d.child(div().pt_2().text_sm().font_weight(FontWeight::MEDIUM).child("Carried by labtrack, not put in")).children(offered)
            })
            .when(!modules.is_empty(), |d| {
                d.child(div().pt_2().text_sm().font_weight(FontWeight::MEDIUM).child("From a repository")).child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().w(px(190.)).child(pick("add-repo", &self.adding.repo, modules.clone(), false)))
                        .child(div().w(px(220.)).child(Input::new(&self.adding.path).id("add-path")))
                        .child(div().w(px(170.)).child(Input::new(&self.adding.commit).id("add-commit"))),
                )
            })
            .child(
                div()
                    .pt_2()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("check-plugins")
                            .small()
                            .outline()
                            .label("Check for newer")
                            .disabled(modules.is_empty())
                            .tooltip(match modules.is_empty() {
                                true => "Add a module repository under GitHub first",
                                false => "Asks the module repositories; installs nothing",
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.check_plugins(window, cx))),
                    )
                    .child(
                        Button::new("add-plugin")
                            .small()
                            .outline()
                            .label("Add that one")
                            .disabled(modules.is_empty())
                            .tooltip("Takes it at the commit named, or at the newest where none is")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let (repo, path, commit) =
                                    (value(&this.adding.repo, cx), value(&this.adding.path, cx), value(&this.adding.commit, cx));
                                let commit = (!commit.trim().is_empty()).then_some(commit);
                                if repo.trim().is_empty() || path.trim().is_empty() {
                                    return this.warn("Say which repository, and which folder in it", window, cx);
                                }
                                this.add_plugin(repo.trim(), path.trim(), commit.as_deref(), window, cx);
                            })),
                    )
                    .when(modules.is_empty(), |d| {
                        d.child(faint_text(
                            "A repository under GitHub, marked as a module repository, is where other modules come from.".into(),
                        ))
                    })
                    .when_some(self.github.checked.clone(), |d, said| d.child(faint_text(said))),
            )
    }
}

impl Shell {
    /// What this computer is called to the server, so a person's laptop and their desktop are told
    /// apart. The machine's own name, which is what a person would call it anyway.
    pub fn computer_name(&self) -> String {
        computer_name(&self.store)
    }

    /// Point labtrack at the lab's server, or at nothing.
    ///
    /// Opening the connection waits, which is right here: a person who has just typed an address
    /// and pressed a button is waiting to be told whether it worked.
    pub fn connect_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = address_from(&self.server, cx);
        if value(&self.server.host, cx).trim().is_empty() || value(&self.server.database, cx).trim().is_empty() {
            self.disconnect_server(cx);
            return;
        }
        let computer = self.computer_name();
        match labtrack_server::Server::open(&at, &computer) {
            Ok(server) => {
                let who = server.holder.clone();
                self.store.serves(Some(Box::new(server)));
                self.remember_server(cx);
                // What the lab fills in, while the server is there to ask. Kept afterwards, so the
                // fields go on being filled in when it is not.
                let _ = self.store.learn_defaults();
                self.lab_questions(window, cx);
                self.server_said = format!("Connected as {who}, from {computer}.");
                // Anything written while there was no server goes now.
                match self.store.push() {
                    Ok(0) => {}
                    Ok(n) => self.server_said.push_str(&format!(" {n} entries that were waiting have gone up.")),
                    Err(e) => self.warn(e.to_string(), window, cx),
                }
            }
            Err(e) => {
                self.store.serves(None);
                self.server_said = e.to_string();
            }
        }
        cx.notify();
    }

    /// Hand the lab's existing work to a server that has never seen it.
    pub fn send_everything(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.store.send_everything().and_then(|owed| self.store.push().map(|sent| (owed, sent))) {
            Ok((owed, sent)) => {
                self.server_said = match self.store.waiting().map(|w| w.len()).unwrap_or(0) {
                    0 => format!("All {owed} entries are on the server."),
                    left => format!("{sent} of {owed} entries have gone up; {left} are still waiting."),
                }
            }
            Err(e) => self.warn(e.to_string(), window, cx),
        }
        cx.notify();
    }

    /// Keep what was typed, so it is there again tomorrow.
    fn remember_server(&self, cx: &App) {
        let say = |state: &Entity<InputState>| state.read(cx).value().trim().to_string();
        let _ = self.store.set("server", &address_from(&self.server, cx));
        let _ = self.store.set("server_host", &say(&self.server.host));
        let _ = self.store.set("server_port", &say(&self.server.port));
        let _ = self.store.set("server_database", &say(&self.server.database));
        let _ = self.store.set("server_user", &say(&self.server.user));
        let _ = self.store.set("server_certificate", &say(&self.server.certificate));
        let _ = self.store.set("server_encrypted", if self.server.encrypted { "yes" } else { "no" });
    }

    /// Keep the times as typed. Minutes, because that is how a person says them.
    /// Build the boxes for what the lab answers: the questions labtrack has no answer for.
    ///
    /// A field with a default in its module file is one labtrack can answer; what is left is the
    /// lab's own — the microscope on the bench, the kit they buy — and those are the ones worth
    /// asking about. Only text: a dropdown already offers what there is to pick.
    pub fn lab_questions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theirs = self.store.group_defaults();
        let mut asked: Vec<(String, String, String)> = vec![];
        let mut add = |owner: &str, owner_name: &str, fields: &[labtrack_core::condition::Field]| {
            for f in fields.iter().filter(|f| f.kind == labtrack_core::condition::FieldKind::Text && f.default.is_none()) {
                asked.push((
                    format!("{owner}.{}", f.key),
                    format!("{owner_name}: {}", f.label.clone().unwrap_or_else(|| f.key.clone())),
                    String::new(),
                ));
            }
        };
        for s in &self.lib.samples {
            add(&s.id, &s.name, &s.fields);
            add(&s.id, &s.name, &s.data);
        }
        for c in self.lib.applicable() {
            add(&c.id, &c.name, &c.fields);
        }
        asked.sort();
        asked.dedup_by(|a, b| a.0 == b.0);
        self.lab = asked
            .into_iter()
            .map(|(key, label, _)| {
                let now = theirs.get(&key).cloned().unwrap_or_default();
                let state = crate::form::text_input(&now, "", window, cx);
                (key, label, state)
            })
            .collect();
    }

    /// Keep what was typed as the lab's answers, for everybody.
    pub fn keep_lab_defaults(&mut self, cx: &mut Context<Self>) {
        let typed: Vec<(String, String)> =
            self.lab.iter().map(|(key, _, state)| (key.clone(), state.read(cx).value().trim().to_string())).collect();
        let was = self.store.group_defaults();
        let (mut kept, mut failed) = (0, 0);
        for (key, value) in typed {
            if was.get(&key).map(String::as_str).unwrap_or_default() == value {
                continue;
            }
            let (condition, field) = key.split_once('.').unwrap_or((key.as_str(), ""));
            match self.store.set_group_default(condition, field, &value) {
                Ok(true) => kept += 1,
                _ => failed += 1,
            }
        }
        self.server_said = match (kept, failed) {
            (0, 0) => "Nothing changed.".into(),
            (n, 0) => format!("{n} kept for the lab."),
            (_, _) => "The server could not be reached; nothing was changed for the lab.".into(),
        };
        cx.notify();
    }

    pub fn keep_quiet_times(&mut self, cx: &mut Context<Self>) {
        let was = self.store.quiet();
        let now = quiet_from(&self.server, &was, cx);
        match serde_json::to_string(&now) {
            Ok(text) => {
                let _ = self.store.set("quiet", &text);
                self.server_said = "The times are kept.".into();
            }
            Err(e) => self.server_said = e.to_string(),
        }
        cx.notify();
    }

    pub fn disconnect_server(&mut self, cx: &mut Context<Self>) {
        self.store.serves(None);
        let _ = self.store.set("server", "");
        self.server_said = "Not connected: this computer's own file is all there is.".into();
        cx.notify();
    }
}

/// What this computer is called to the server, so a person's laptop and their desktop are told
/// apart. The machine's own name, which is what a person would call it anyway.
pub fn computer_name(store: &labtrack_core::store::Store) -> String {
    store.get("computer").filter(|c| !c.trim().is_empty()).or_else(hostname).unwrap_or_else(|| "this computer".into())
}

fn hostname() -> Option<String> {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
}

/// The lab's server, as a person would say it: a machine, a database, and who they are. One long
/// line of `host=… user=…` is how PostgreSQL wants it, not how anybody wants to type it.
pub struct ServerFields {
    pub host: Entity<InputState>,
    pub port: Entity<InputState>,
    pub database: Entity<InputState>,
    pub user: Entity<InputState>,
    pub encrypted: bool,
    pub certificate: Entity<InputState>,
    /// How long a lease lasts untouched, in minutes, per step and then for anything not named.
    pub quiet: Vec<(String, Entity<InputState>)>,
    pub quiet_otherwise: Entity<InputState>,
}

impl ServerFields {
    pub fn new(store: &labtrack_core::store::Store, window: &mut Window, cx: &mut App) -> Self {
        let got = |key: &str, fallback: &str| store.get(key).filter(|v| !v.is_empty()).unwrap_or_else(|| fallback.into());
        let quiet = store.quiet();
        Self {
            host: text_input(&got("server_host", ""), "db.example.org", window, cx),
            port: text_input(&got("server_port", "5432"), "5432", window, cx),
            database: text_input(&got("server_database", ""), "labtrack", window, cx),
            user: text_input(&got("server_user", ""), "your sign-in", window, cx),
            // Encrypted unless this is a socket on the same machine, which is the only place it is
            // reasonable not to be.
            encrypted: store.get("server_encrypted").map(|v| v == "yes").unwrap_or(true),
            certificate: text_input(&got("server_certificate", ""), "the server's certificate, if it has its own", window, cx),
            quiet: quiet.minutes.iter().map(|(step, m)| (step.clone(), text_input(&m.to_string(), "", window, cx))).collect(),
            quiet_otherwise: text_input(&quiet.otherwise.to_string(), "", window, cx),
        }
    }
}

/// The fields written out the way PostgreSQL asks for them.
pub fn address_from(f: &ServerFields, cx: &App) -> String {
    let say = |state: &Entity<InputState>| state.read(cx).value().trim().to_string();
    let mut parts = vec![];
    for (key, value) in [("host", say(&f.host)), ("port", say(&f.port)), ("dbname", say(&f.database)), ("user", say(&f.user))] {
        if !value.is_empty() {
            parts.push(format!("{key}={value}"));
        }
    }
    match f.encrypted {
        true => {
            parts.push("sslmode=require".into());
            let cert = say(&f.certificate);
            if !cert.is_empty() {
                parts.push(format!("sslrootcert={cert}"));
            }
        }
        false => parts.push("sslmode=disable".into()),
    }
    parts.join(" ")
}

/// The times as typed, with anything unreadable left as it was.
pub fn quiet_from(f: &ServerFields, was: &labtrack_core::lease::Quiet, cx: &App) -> labtrack_core::lease::Quiet {
    let minutes = |state: &Entity<InputState>, before: u32| state.read(cx).value().trim().parse::<u32>().unwrap_or(before).max(1);
    labtrack_core::lease::Quiet {
        minutes: f
            .quiet
            .iter()
            .map(|(step, state)| (step.clone(), minutes(state, was.minutes.get(step).copied().unwrap_or(was.otherwise))))
            .collect(),
        otherwise: minutes(&f.quiet_otherwise, was.otherwise),
    }
}

/// The address last connected to, if there is one worth trying.
pub fn saved_address(store: &labtrack_core::store::Store) -> Option<String> {
    store.get("server").filter(|a| !a.trim().is_empty())
}
