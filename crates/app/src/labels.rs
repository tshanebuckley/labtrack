//! Labels: slides or tubes as QR codes on the screen, for LabelForge to scan and print.

use crate::look::faint;
use crate::shell::Shell;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Sizable, WindowExt,
    button::Button,
    dialog::{DialogClose, DialogFooter},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::event::Class;
use labtrack_core::state::{Node, Track};
use labtrack_core::{Error, share};
use qrcodegen::{QrCode, QrCodeEcc};
use uuid::Uuid;

/// The codes of one job, one on the screen at a time.
struct Labels {
    codes: Vec<QrCode>,
    at: usize,
    names: String,
}

impl Shell {
    /// Show the codes for these samples' labels.
    pub fn labels(&mut self, nodes: &[(Uuid, Uuid)], window: &mut Window, cx: &mut Context<Self>) {
        let mut samples: Vec<(&Track, &Node)> = nodes
            .iter()
            .filter_map(|(t, n)| {
                let t = self.store.track(*t)?;
                Some((t, t.node(*n)?))
            })
            .collect();
        samples.sort_by(|a, b| a.1.code.cmp(&b.1.code));
        let made = share::labels(&samples, &self.lib).and_then(|doc| {
            let texts = doc.codes().map_err(|e| Error::Rule(e.to_string()))?;
            // (Every character is in the alphanumeric set, which the encoder sees by itself.)
            let codes: Result<Vec<_>, _> = texts.iter().map(|t| QrCode::encode_text(t, QrCodeEcc::Low)).collect();
            codes.map_err(|_| Error::Rule("This is too much for a QR code: choose fewer".into()))
        });
        let codes = match made {
            Ok(codes) => codes,
            Err(e) => return self.warn(e.to_string(), window, cx),
        };
        let names: Vec<&str> = samples.iter().map(|(_, n)| n.code.as_str()).collect();
        let names = match names.as_slice() {
            [first, .., last] if names.len() > 8 => format!("{} labels: {first} … {last}", names.len()),
            _ => names.join(", "),
        };
        let view = cx.new(|_| Labels { codes, at: 0, names });
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title("Labels")
                .w(px(700.))
                .margin_top(px(20.))
                .child(view.clone())
                .footer(DialogFooter::new().child(DialogClose::new().child(Button::new("ok").outline().label("Done"))))
        });
    }

    /// Whether the selected sample is something that has a label.
    pub fn has_label(&self, n: &Node) -> bool {
        n.class == Class::Sample && share::has_label(&self.lib, n)
    }
}

impl Render for Labels {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let code = self.codes[self.at].clone();
        let cells = code.size() + 8; // four cells of white all around
        // Whole screen pixels per cell: a cell a fraction wider than its neighbor is what makes a code hard to read.
        let scale = window.scale_factor();
        let room = (f32::from(window.viewport_size().height) - 270.).clamp(260., 620.) * scale;
        let cell = (room / cells as f32).floor().max(1.) / scale;
        let side = cell * cells as f32;
        let picture = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let snap = |p: Pixels| px((f32::from(p) * scale).round() / scale);
                let origin = point(snap(bounds.origin.x), snap(bounds.origin.y));
                for y in 0..code.size() {
                    let mut x = 0;
                    while x < code.size() {
                        let from = x;
                        while x < code.size() && code.get_module(x, y) {
                            x += 1;
                        }
                        if x > from {
                            let at = origin + point(px((from + 4) as f32 * cell), px((y + 4) as f32 * cell));
                            window.paint_quad(fill(Bounds::new(at, size(px((x - from) as f32 * cell), px(cell))), rgb(0x000000)));
                        }
                        x += 1;
                    }
                }
            },
        )
        .size_full();
        let (n, of) = (self.at + 1, self.codes.len());
        let turn = |id: &'static str, label: &str, on: bool, by: isize| {
            Button::new(id).outline().small().label(label.to_string()).disabled(!on).on_click(cx.listener(move |this, _, _, cx| {
                this.at = this.at.saturating_add_signed(by).min(this.codes.len() - 1);
                cx.notify();
            }))
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(div().text_sm().child("In LabelForge, tap Scan and point the camera at this code. It opens the labels, ready to print."))
            .child(div().id("qr").test_support().size(px(side)).bg(rgb(0xFFFFFF)).child(picture))
            .when(of > 1, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(turn("qr-back", "Back", self.at > 0, -1))
                        .child(div().text_sm().font_semibold().child(format!("Code {n} of {of}")))
                        .child(turn("qr-next", "Next", n < of, 1)),
                )
                .child(faint(cx).child("Scan every one, in any order: LabelForge puts them together."))
            })
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(self.names.clone()))
    }
}
