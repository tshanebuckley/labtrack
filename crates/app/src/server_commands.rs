//! `labtrack server …`: setting a lab up, and the few things an administrator does afterwards.
//!
//! These run without opening a window. They are the only part of labtrack meant to be typed at a
//! terminal, and they exist so that an administrator never has to paste SQL they have not read.

use labtrack_server::admin::{self, LAB};

pub const HELP: &str = "\
labtrack server — setting up the lab's shared database

  labtrack server set-up                 the lab's role, a database it owns, and the tables
  labtrack server add-user <name>        one person, with a password to hand them
  labtrack server remove-user <name>     take somebody out, keeping everything they recorded
  labtrack server back-up                the whole database into a file, with pg_dump

Everywhere, the connection:
  --url <connection>   the administrator's connection: a postgres:// URI, as a managed provider
                       gives it, or host=… user=… dbname=… . Taken from the LABTRACK_PG
                       environment variable when not given, which keeps the password out of the
                       shell's history.
  --lab <name>         the lab's own role (default a_whole_lab)

  set-up      --database <name>   what to call the lab's database (default labtrack)
  remove-user --database <name>   which database their leases are in (default labtrack)
  add-user    --ask               choose the password yourself instead of being given one
  remove-user --suspend           keep the role but stop it signing in, for somebody on leave
  back-up     --to <file>         where to write it (default labtrack-<date>.dump)
";

/// Returns what to exit with: nothing was done by the time this returns but printing.
pub fn run(args: &[String]) -> i32 {
    let mut what = None;
    let mut who = None;
    let (mut url, mut lab, mut database, mut to) = (None, LAB.to_string(), "labtrack".to_string(), None);
    let (mut ask, mut suspend) = (false, false);
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--url" => url = rest.next().cloned(),
            "--lab" => match rest.next() {
                Some(n) => lab = n.clone(),
                None => return wrong("--lab needs a name after it"),
            },
            "--database" => match rest.next() {
                Some(n) => database = n.clone(),
                None => return wrong("--database needs a name after it"),
            },
            "--to" => to = rest.next().cloned(),
            "--ask" => ask = true,
            "--suspend" => suspend = true,
            "--help" | "-h" => {
                println!("{HELP}");
                return 0;
            }
            other if other.starts_with('-') => return wrong(&format!("there is no {other}")),
            other if what.is_none() => what = Some(other.to_string()),
            other if who.is_none() => who = Some(other.to_string()),
            other => return wrong(&format!("too much: {other}")),
        }
    }

    let url = match url.or_else(|| std::env::var("LABTRACK_PG").ok()) {
        Some(u) => u,
        None => return wrong("no connection: pass --url, or put it in LABTRACK_PG"),
    };
    let what = match what.as_deref() {
        Some(w) => w,
        None => {
            println!("{HELP}");
            return 0;
        }
    };

    match what {
        "set-up" => setting_up(&url, &lab, &database),
        "add-user" => match who {
            Some(who) => adding(&url, &who, &lab, ask),
            None => wrong("who? labtrack server add-user <name>"),
        },
        "remove-user" => match who {
            Some(who) => removing(&url, &who, &lab, &database, suspend),
            None => wrong("who? labtrack server remove-user <name>"),
        },
        "back-up" => backing_up(&url, to.as_deref()),
        other => wrong(&format!("there is no 'server {other}'")),
    }
}

fn setting_up(url: &str, lab: &str, database: &str) -> i32 {
    match admin::set_up(url, lab, database) {
        Err(e) => sorry(&format!("{e}")),
        Ok(made) => {
            println!("Set up, as {}.", made.as_whom);
            println!();
            println!("  {:<22} {}", "the lab's role", said(&made.lab, made.lab_was_there));
            let how = match (made.database_was_there, made.database_handed_over) {
                (true, true) => format!("{} (was already there, and is now the lab's)", made.database),
                (true, false) => format!("{} (was already there)", made.database),
                _ => format!("{} (made)", made.database),
            };
            println!("  {:<22} {how}", "its database");
            println!("  {:<22} built, and they belong to {}", "the tables", made.tables_belong_to);
            println!();
            println!("Nobody can sign in yet. Add each person, which prints a password to hand them:");
            println!();
            println!("  labtrack server add-user sb");
            println!();
            println!("Then in labtrack: Settings, the lab's server, Database {}.", made.database);
            0
        }
    }
}

fn adding(url: &str, who: &str, lab: &str, ask: bool) -> i32 {
    let password = match ask {
        false => admin::a_password(),
        true => match asked_for_a_password() {
            Ok(p) => p,
            Err(e) => return sorry(&e),
        },
    };
    match admin::add_user(url, who, lab, &password) {
        Err(e) => sorry(&format!("{e}")),
        Ok(()) => {
            println!("{who} is in the lab.");
            println!();
            if !ask {
                println!("  Their password, which is not written down anywhere and is not shown again:");
                println!();
                println!("      {password}");
                println!();
            }
            println!("  In labtrack, Settings, the lab's server: User {who}, and that password.");
            println!("  They can change it themselves afterwards with ALTER ROLE {who} PASSWORD …");
            0
        }
    }
}

fn removing(url: &str, who: &str, lab: &str, database: &str, suspend: bool) -> i32 {
    match admin::remove_user(url, who, lab, database, suspend) {
        Err(e) => sorry(&format!("{e}")),
        Ok(out) if !out.dropped => {
            println!("{} can no longer sign in. The role is still there, so letting them back in is", out.who);
            println!("one line: ALTER ROLE {} LOGIN", out.who);
            0
        }
        Ok(out) => {
            println!("{} is out of the lab.", out.who);
            println!();
            match out.let_go {
                0 => println!("  They were not holding anything."),
                1 => println!("  One experiment they were still holding is free for the rest of the lab."),
                n => println!("  {n} experiments they were still holding are free for the rest of the lab."),
            }
            println!("  Everything they recorded stays, signed with their name, as it has to.");
            0
        }
    }
}

fn backing_up(url: &str, to: Option<&str>) -> i32 {
    let named = to
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(format!("labtrack-{}.dump", chrono::Local::now().format("%Y-%m-%d"))));
    match admin::back_up(url, &named) {
        Err(e) => sorry(&format!("{e}")),
        Ok(bytes) => {
            println!("Backed up to {} ({}).", named.display(), roughly(bytes));
            println!();
            println!("  Put it somewhere that is not the database's own machine.");
            println!("  To read it back:  pg_restore --dbname <connection> {}", named.display());
            0
        }
    }
}

/// Ask for a password without putting it on the screen, where the terminal allows that.
fn asked_for_a_password() -> std::result::Result<String, String> {
    let one = rpassword::prompt_password("A password for them: ").map_err(|e| format!("{e}"))?;
    if one.trim().is_empty() {
        return Err("that was empty".into());
    }
    let two = rpassword::prompt_password("And again: ").map_err(|e| format!("{e}"))?;
    match one == two {
        true => Ok(one),
        false => Err("those two were not the same".into()),
    }
}

fn said(name: &str, was_there: bool) -> String {
    match was_there {
        true => format!("{name} (was already there)"),
        false => format!("{name} (made)"),
    }
}

fn roughly(bytes: u64) -> String {
    match bytes {
        0..=9999 => format!("{bytes} bytes"),
        n if n < 10_000_000 => format!("{} kB", n / 1000),
        n => format!("{} MB", n / 1_000_000),
    }
}

fn wrong(why: &str) -> i32 {
    eprintln!("{why}");
    eprintln!();
    eprintln!("{HELP}");
    2
}

fn sorry(why: &str) -> i32 {
    eprintln!("{why}");
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_the_way_a_person_would_say_them() {
        assert_eq!(roughly(400), "400 bytes");
        assert_eq!(roughly(45_000), "45 kB");
        assert_eq!(roughly(45_000_000), "45 MB");
    }

    #[test]
    fn a_command_with_no_connection_says_so_rather_than_guessing() {
        // Not through run(), which would read the environment this test cannot control.
        assert_eq!(wrong("x"), 2);
        assert_eq!(sorry("x"), 1);
    }

    #[test]
    fn what_was_there_before_is_distinguished_from_what_was_made() {
        assert!(said("labtrack", true).contains("already"));
        assert!(said("labtrack", false).contains("made"));
    }
}
