//! Settings: where the data is, the library, and tracking graphs in and out.

use crate::look::faint;
use crate::shell::Shell;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme, Sizable, button::Button, scroll::ScrollableElement};
use gpui_kit::*;
use labtrack_core::library::Library;
use labtrack_core::store::Bundle;
use std::rc::Rc;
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
                match read.and_then(|b| this.store.bring_in(b)) {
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
                        part("Library: what can be tracked and recorded")
                            .child(line("Conditions", names(lib.applicable().into_iter().map(|c| &c.name).collect())))
                            .child(line("Vessels", names(lib.vessels.iter().map(|v| &v.name).collect())))
                            .child(line("Samples", names(lib.samples.iter().map(|s| &s.name).collect())))
                            .children(problems)
                            .child(faint(cx).child("Add or change them with JSON files in the library folder (README.txt there says how). LabelForge's condition files work as they are."))
                            .child(
                                div().flex().gap_2()
                                    .child(Button::new("open-library").small().outline().label("Open the library folder").on_click(cx.listener({
                                        let library = library.clone();
                                        move |_, _, _, cx| cx.open_with_system(&library)
                                    })))
                                    .child(Button::new("reload-library").small().outline().label("Reload the library").on_click(cx.listener(move |this, _, window, cx| {
                                        this.lib = Rc::new(Library::load(&library));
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
                    .child(part("About").child(line("labtrack", env!("CARGO_PKG_VERSION").into()))),
            )
            .into_any_element()
    }
}
