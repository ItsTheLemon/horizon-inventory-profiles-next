//! `Log`: warnings and errors go to the game's log; while `TellPlayer.listenLog` listens, to the chat too.

use std::cell::RefCell;
use std::fmt::Arguments;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}
thread_local! {
    static LISTENING: RefCell<Option<Level>> = const { RefCell::new(None) };
}

/// `TellPlayer.listenLog`: what is logged in `f` at `level` or above is shown in the chat.
pub fn listen<R>(level: Level, f: impl FnOnce() -> R) -> R {
    let before = LISTENING.replace(Some(level));
    let out = f();
    LISTENING.set(before);
    out
}
fn show(level: Level, line: &Arguments<'_>) {
    if LISTENING.with_borrow(|l| l.is_some_and(|l| level >= l)) {
        crate::mc::chat(&line.to_string());
    }
}
pub fn error(line: Arguments<'_>) {
    log::error!("{line}");
    show(Level::Error, &line);
}
pub fn warn(line: Arguments<'_>) {
    log::warn!("{line}");
    show(Level::Warn, &line);
}
pub fn info(line: Arguments<'_>) {
    log::info!("{line}");
    show(Level::Info, &line);
}
/// Written only with the option Debug on.
pub fn debug(line: Arguments<'_>) {
    if crate::config::DEBUG.bool() {
        log::info!("[debug] {line}");
    }
    show(Level::Debug, &line);
}
/// Shown only with the option Trace logs, as the original's `trace`
pub fn trace(line: Arguments<'_>) {
    if crate::config::DEBUG.bool() && crate::config::TRACE_LOGS.bool() {
        log::info!("[trace] {line}");
    }
}
