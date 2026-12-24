//! `CustomDataFileLoader`: the files beside the settings, some of them per server.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use crate::collate::logical;
use crate::{autorefill, config, hints, lock, log, mc, profiles, rules, villagers};

pub fn folder() -> PathBuf {
    let path = PathBuf::from("config/inventoryprofilesnext");
    let _ = std::fs::create_dir_all(&path);
    path
}
fn sanitized(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '/' => out += "(slash)",
            '\\' => out += "(bslash)",
            ':' => out += "(colon)",
            '<' => out += "(lt)",
            '>' => out += "(gt)",
            '|' => out += "(pipe)",
            '?' => out += "(qm)",
            '*' => out += "(asterisk)",
            '"' => out += "(dquote)",
            c => out.push(c),
        }
    }
    if out == "." || out == ".." { "-dot_dot".into() } else { out }
}
/// `serverIdentifier`: an own world's name, or the server's address
fn server(per_server: bool) -> String {
    if !per_server {
        return String::new();
    }
    let Some(s) = mc::host(|h| h.client_session().client_server()).flatten() else { return String::new() };
    if s.integrated_local { s.name.unwrap_or_default() } else { s.address.unwrap_or_default().replace('/', "").replace(':', "&") }
}
pub fn server_folder(per_server: bool) -> PathBuf {
    let path = folder().join(sanitized(&server(per_server)));
    let _ = std::fs::create_dir_all(&path);
    path
}

// ---- lists of slots ----

thread_local! {
    static KNOWN: RefCell<[Vec<usize>; 2]> = const { RefCell::new([Vec::new(), Vec::new()]) };
    static ONCE: Cell<bool> = const { Cell::new(false) };
}
const LISTS: [&str; 2] = ["lockSlots.txt", "refillDisabledSlots.txt"];
fn list_file(which: usize) -> PathBuf {
    server_folder(config::ENABLE_LOCK_SLOTS_PER_SERVER.bool()).join(LISTS[which])
}
fn save_list(which: usize, slots: Vec<usize>) {
    if KNOWN.with_borrow(|k| k[which] == slots) {
        return;
    }
    let text = slots.iter().map(usize::to_string).collect::<Vec<_>>().join("\n");
    KNOWN.with_borrow_mut(|k| k[which] = slots);
    let file = list_file(which);
    if std::fs::write(&file, text).is_err() {
        log::error(format_args!("Failed to write file {}", file.display()));
    }
}
pub fn save_locked() {
    save_list(0, lock::stored());
}
pub fn save_refill() {
    save_list(1, autorefill::disabled());
}
fn load_list(which: usize) -> Vec<usize> {
    let file = list_file(which);
    if which == 0 {
        let name = server(config::ENABLE_LOCK_SLOTS_PER_SERVER.bool());
        let dashed = if name.is_empty() { String::new() } else { format!("-{}", sanitized(&name)) };
        let old = folder().join(format!("lockSlots{dashed}.txt"));
        if old.exists() && !file.exists() && std::fs::copy(&old, &file).is_ok() {
            let _ = std::fs::remove_file(old);
        }
    }
    let slots: Vec<usize> = if file.exists() {
        match std::fs::read_to_string(&file) {
            Ok(text) => text.lines().filter_map(|l| l.trim().parse().ok()).collect(),
            Err(_) => {
                log::error(format_args!("Failed to read file {}", file.display()));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    KNOWN.with_borrow_mut(|k| k[which].clone_from(&slots));
    slots
}

pub fn load_rules(from_user: bool) {
    if from_user {
        mc::chat("Loading custom sort rules...");
    }
    let named = |n: &String| n == "rules-v2.txt" || (n.starts_with("rules-v2.") && n.ends_with(".txt"));
    let files = std::fs::read_dir(folder()).into_iter().flatten().flatten();
    let mut names: Vec<String> = files.map(|f| f.file_name().to_string_lossy().into_owned()).filter(named).collect();
    names.sort_by(|a, b| logical(crate::collate::Text::Unicode, a, b));
    let mut all = vec![("<internal rules.txt>".to_owned(), rules::BUILT_IN.to_owned())];
    for name in names {
        match std::fs::read_to_string(folder().join(&name)) {
            Ok(text) => all.push((name, text)),
            Err(_) => log::error(format_args!("Failed to read file {name}")),
        }
    }
    rules::reload(&all, from_user);
    if from_user {
        mc::chat("");
    }
}
/// `load` on each join; the hints are read once
pub fn load() {
    all(false, !ONCE.replace(true));
}
pub fn reload(from_user: bool) {
    if from_user {
        mc::chat("IPN - Reloading configuration...\n");
    }
    all(from_user, true);
}
fn all(from_user: bool, with_hints: bool) {
    let say = |line: &str| {
        if from_user {
            mc::chat(line);
        }
    };
    lock::store(load_list(0));
    autorefill::store(load_list(1));
    profiles::load(from_user);
    load_rules(from_user);
    if with_hints {
        say("Loading Slot Special Settings Hints configs...");
        hints::load(from_user);
        say("");
    }
    say("Loading Villager trading config...");
    villagers::load(&server_folder(true), from_user);
    say("");
    if with_hints {
        say("Loading Slot Hints configs...");
        say("");
    }
}
