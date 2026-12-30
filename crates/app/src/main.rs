//! labtrack: tracks organoids and cell cultures from seeding to stained slides, lysates and vials.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::*;
use labtrack_core::{demo, library::Library, store::Store};
use std::path::{Path, PathBuf};

mod analysis;
mod chart;
mod detail;
mod form;
mod github;
mod labels;
mod look;
mod plates;
mod samples;
mod search;
mod server_commands;
mod settings;
mod sheet;
mod shell;
mod staining;
#[cfg(test)]
mod tests;
mod tracking;

use shell::Shell;

const HELP: &str = "labtrack: tracks organoids and cell cultures.

  labtrack                 open the lab's data
  labtrack --data FOLDER   open (or start) the data in FOLDER
  labtrack --demo          open made-up example data (kept apart from the lab's)
  labtrack server          set up and look after the lab's shared database";

/// Write to the terminal that launched us, on Windows, where otherwise nothing would be seen.
///
/// A release build on Windows is a windows-subsystem binary, so that opening labtrack does not put
/// a console window behind it. The cost is that it starts with no console at all: every line
/// `labtrack server …` prints would go nowhere, and an administrator would watch it say nothing and
/// conclude it had hung. So borrow the console of whatever launched us, and point the standard
/// handles at it, since attaching alone does not reliably set them.
///
/// None of this applies when the output is already going to a file or a pipe: those handles are
/// inherited and work without any of it, which is why attaching is allowed to fail quietly.
#[cfg(windows)]
fn borrow_the_terminal() {
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(which: u32) -> *mut core::ffi::c_void;
        fn SetStdHandle(which: u32, handle: *mut core::ffi::c_void) -> i32;
        fn CreateFileA(
            name: *const u8,
            access: u32,
            share: u32,
            security: *mut core::ffi::c_void,
            disposition: u32,
            flags: u32,
            template: *mut core::ffi::c_void,
        ) -> *mut core::ffi::c_void;
    }
    const THE_ONE_THAT_LAUNCHED_US: u32 = u32::MAX;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const SHARE_READ_WRITE: u32 = 0x0000_0003;
    const OPEN_EXISTING: u32 = 3;
    const INVALID: isize = -1;

    unsafe {
        if AttachConsole(THE_ONE_THAT_LAUNCHED_US) == 0 {
            return; // Launched from somewhere with no console, or redirected. Nothing to borrow.
        }
        for which in [-11i32 as u32, -12i32 as u32] {
            // Only where there is no handle already: a redirected stream must be left alone, or
            // `labtrack server back-up > notes.txt` would write to the screen instead of the file.
            if !GetStdHandle(which).is_null() && GetStdHandle(which) as isize != INVALID {
                continue;
            }
            let to = CreateFileA(
                c"CONOUT$".as_ptr() as *const u8,
                GENERIC_WRITE,
                SHARE_READ_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if to as isize != INVALID {
                SetStdHandle(which, to);
            }
        }
    }
}

#[cfg(not(windows))]
fn borrow_the_terminal() {}

actions!(labtrack, [Quit, TakeBack]);

/// Where the lab's data is, unless --data says otherwise.
fn default_folder() -> PathBuf {
    let var = |v: &str| std::env::var_os(v).filter(|s| !s.is_empty()).map(PathBuf::from);
    let home = var("USERPROFILE").or(var("HOME")).unwrap_or_default();
    if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or(home.join("AppData/Local")).join("labtrack")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/labtrack")
    } else {
        var("XDG_DATA_HOME").unwrap_or(home.join(".local/share")).join("labtrack")
    }
}

fn open(folder: &Path, demo: bool) -> labtrack_core::Result<(Store, Library)> {
    Library::prepare(&folder.join("library"))?;
    let mut lib = Library::load(&folder.join("library"));
    let mut store = Store::open(&folder.join("labtrack.db"))?;
    store.settle(&mut lib)?;
    if demo && store.tracks().is_empty() {
        for unit in demo::units() {
            lib.save_unit(&folder.join("library"), unit)?;
        }
        demo::fill(&mut store, &mut lib, &folder.join("library"))?;
        store.set("initials", "SB")?;
    }
    Ok((store, lib))
}

/// Shown instead of the app when the data can't be opened: what is wrong, in words.
struct Problem(String);
impl Render for Problem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_8().flex().flex_col().gap_4().child(div().text_xl().child("labtrack can't open its data")).child(self.0.clone())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Setting the lab's database up happens at a terminal, with no window and no store.
    if args.first().is_some_and(|a| a == "server") {
        borrow_the_terminal();
        std::process::exit(server_commands::run(&args[1..]));
    }
    let (mut folder, mut demo) = (None, false);
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        match (a.as_str(), a == "--data") {
            ("--demo", _) => demo = true,
            (_, true) => folder = rest.next().map(PathBuf::from),
            _ => {
                println!("{HELP}");
                return;
            }
        }
    }
    let folder = folder.unwrap_or_else(|| default_folder().join(if demo { "demo" } else { "" }));

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        look::theme(cx);
        // Cmd on a Mac, Ctrl everywhere else, for the two shortcuts people expect to work.
        let (quit, undo) = if cfg!(target_os = "macos") { ("cmd-q", "cmd-z") } else { ("ctrl-q", "ctrl-z") };
        cx.bind_keys([KeyBinding::new(quit, Quit, None), KeyBinding::new(undo, TakeBack, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1440.), px(900.)), cx)),
            window_min_size: Some(size(px(1000.), px(640.))),
            titlebar: Some(TitlebarOptions { title: Some("labtrack".into()), ..Default::default() }),
            app_id: Some("labtrack".into()),
            ..Default::default()
        };
        match open(&folder, demo) {
            Ok((store, lib)) => {
                gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Shell::new(store, lib, folder, window, cx))).detach()
            }
            Err(e) => gpui_kit::open_window(options, cx, move |_, cx| cx.new(|_| Problem(e.to_string()))).detach(),
        }
        cx.activate(true);
    });
}
