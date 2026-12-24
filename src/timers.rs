//! `kotlin.concurrent.timer` with `Minecraft.execute`: what is due runs on the game thread, once per frame.

use std::cell::RefCell;
use std::time::{Duration, Instant};

struct Task {
    id: u64,
    next: Instant,
    period: Option<Duration>,
    run: Box<dyn FnMut() -> bool>,
}
thread_local! {
    static TASKS: RefCell<(u64, Vec<Task>)> = const { RefCell::new((0, Vec::new())) };
}
fn add(delay: u64, period: Option<u64>, run: Box<dyn FnMut() -> bool>) -> u64 {
    TASKS.with_borrow_mut(|(last, tasks)| {
        *last += 1;
        tasks.push(Task { id: *last, next: Instant::now() + Duration::from_millis(delay), period: period.map(Duration::from_millis), run });
        *last
    })
}
/// Again and again until it answers false
pub fn every(delay_ms: u64, period_ms: u64, run: impl FnMut() -> bool + 'static) -> u64 {
    add(delay_ms, Some(period_ms.max(1)), Box::new(run))
}
pub fn after(delay_ms: u64, run: impl FnOnce() + 'static) -> u64 {
    let mut run = Some(run);
    add(delay_ms, None, Box::new(move || {
        if let Some(run) = run.take() {
            run();
        }
        false
    }))
}
pub fn cancel(id: u64) {
    TASKS.with_borrow_mut(|(_, tasks)| tasks.retain(|t| t.id != id));
}
pub fn frame() {
    let now = Instant::now();
    loop {
        // taken out while it runs: a task may start others
        let due = TASKS.with_borrow_mut(|(_, tasks)| {
            let i = (0..tasks.len()).filter(|i| tasks[*i].next <= now).min_by_key(|i| tasks[*i].next)?;
            Some(tasks.swap_remove(i))
        });
        let Some(mut task) = due else { return };
        if (task.run)()
            && let Some(period) = task.period
        {
            task.next += period;
            TASKS.with_borrow_mut(|(_, tasks)| tasks.push(task));
        }
    }
}
