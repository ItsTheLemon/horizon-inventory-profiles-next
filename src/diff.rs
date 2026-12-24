//! `ContainerSandbox`, `ItemPlanner` and the diff calculators: the clicks that turn the slots into the wanted ones.

use std::collections::{BTreeMap, HashSet};

use crate::config;
use crate::item::{ItemStack, ItemType};
use crate::log;

/// `MutableItemBucket`, in the order things were added
#[derive(Clone, Default, Debug)]
pub struct Bucket(pub Vec<(ItemType, i32)>);
impl Bucket {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn count(&self, item: &ItemType) -> i32 {
        self.0.iter().find(|(i, _)| i.same_key(item)).map_or(0, |(_, n)| *n)
    }
    pub fn add(&mut self, item: &ItemType, count: i32) {
        if item.is_empty() || count <= 0 {
            return;
        }
        match self.0.iter_mut().find(|(i, _)| i.same_key(item)) {
            Some((_, n)) => *n += count,
            None => self.0.push((item.clone(), count)),
        }
    }
    pub fn remove(&mut self, item: &ItemType, count: i32) {
        if item.is_empty() || count <= 0 {
            return;
        }
        if let Some(at) = self.0.iter().position(|(i, _)| i.same_key(item)) {
            self.0[at].1 -= count;
            if self.0[at].1 <= 0 {
                self.0.remove(at);
            }
        }
    }
    pub fn contains(&self, item: &ItemType, count: i32) -> bool {
        item.is_empty() || self.count(item) >= count
    }
    pub fn contains_all(&self, other: &Bucket) -> bool {
        other.0.iter().all(|(i, n)| self.contains(i, *n))
    }
    pub fn collect<'a>(stacks: impl IntoIterator<Item = &'a ItemStack>) -> Bucket {
        let mut out = Bucket::default();
        for s in stacks {
            out.add(&s.item, s.count);
        }
        out
    }
    /// `accumulateCount`
    pub fn accumulate(&self, item: &ItemType) -> i32 {
        let most = self.0.iter().map(|(i, _)| i.max_count()).max().unwrap_or(1);
        let full = config::TREAT_NON_STACKABLE_AS_FULL_STACKS.bool();
        self.0.iter().filter(|(i, _)| item == i).map(|(i, n)| if full && i.max_count() == 1 { n * most } else { *n }).sum()
    }
}
impl PartialEq for Bucket {
    fn eq(&self, other: &Bucket) -> bool {
        self.0.len() == other.0.len() && self.0.iter().all(|(i, n)| other.0.iter().any(|(j, m)| i.same_key(j) && n == m))
    }
}

/// `MutableItemTracker`
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tracker {
    pub cursor: ItemStack,
    pub slots: Vec<ItemStack>,
    pub thrown: Bucket,
}
impl Tracker {
    fn collect(&self) -> Bucket {
        let mut out = self.thrown.clone();
        for s in std::iter::once(&self.cursor).chain(&self.slots) {
            out.add(&s.item, s.count);
        }
        out
    }
    /// `slots[from].transferNTo(slots[to], n)`
    pub fn transfer(&mut self, from: usize, to: usize, n: Option<i32>) {
        if from == to {
            return;
        }
        let mut stack = std::mem::take(&mut self.slots[from]);
        let n = n.unwrap_or(stack.count);
        stack.transfer_n_to(&mut self.slots[to], n);
        self.slots[from] = stack;
    }
}

pub const OUTSIDE: i32 = -999;
/// `ContainerSandbox`: slot index and button of each click
pub struct Sandbox {
    pub items: Tracker,
    pub clicks: Vec<(i32, i32)>,
}
impl Sandbox {
    pub fn left(&mut self, slot: usize) {
        let Tracker { cursor, slots, .. } = &mut self.items;
        let target = &mut slots[slot];
        if cursor.is_empty() || target.is_empty() || !cursor.stackable_with(target) {
            std::mem::swap(cursor, target);
        } else {
            cursor.transfer_to(target);
        }
        let metal = |s: &ItemStack| s.item.id().starts_with("metalbundles:");
        let (has, holds) = (!cursor.is_empty(), !target.is_empty());
        let bundles = !config::INVERT_BUNDLES_CLICKS.bool() && ((has && target.item.is_bundle()) || (cursor.item.is_bundle() && holds));
        let shulkers = config::INVERT_SHULKER_CLICKS.bool() && ((has && target.item.is_shulker()) || (cursor.item.is_shulker() && holds));
        let right = !metal(target) && !metal(cursor) && (bundles || shulkers);
        self.clicks.push((slot as i32, i32::from(right)));
    }
    pub fn right(&mut self, slot: usize) {
        let Tracker { cursor, slots, .. } = &mut self.items;
        let target = &mut slots[slot];
        if cursor.is_empty() {
            target.split_half_to(cursor);
        } else if cursor.stackable_with(target) {
            cursor.transfer_n_to(target, 1);
        } else {
            std::mem::swap(cursor, target);
        }
        self.clicks.push((slot as i32, 1));
    }
    fn left_outside(&mut self) {
        let cursor = std::mem::take(&mut self.items.cursor);
        self.items.thrown.add(&cursor.item, cursor.count);
        self.clicks.push((OUTSIDE, 0));
    }
    fn right_outside(&mut self) {
        let mut one = ItemStack::EMPTY();
        self.items.cursor.transfer_n_to(&mut one, 1);
        self.items.thrown.add(&one.item, one.count);
        self.clicks.push((OUTSIDE, 1));
    }
}

/// What the chat gets when it can't be done
pub type Failure = String;
fn state<T>(message: &str) -> Result<T, Failure> {
    Err(format!("java.lang.IllegalStateException: {message}"))
}

/// `ItemPlanner`
pub struct Planner {
    sandbox: Sandbox,
    wanted: Option<Tracker>,
}
impl Planner {
    pub fn new(items: Tracker) -> Planner {
        Planner { sandbox: Sandbox { items, clicks: Vec::new() }, wanted: None }
    }
    fn sync(&mut self) -> Result<(), Failure> {
        let Some(wanted) = self.wanted.clone() else { return Ok(()) };
        let start = std::time::Instant::now();
        let done = apply(&mut self.sandbox, &wanted);
        log::debug(format_args!("diff brain costs {} ms", start.elapsed().as_secs_f64() * 1000.0));
        done?;
        if self.sandbox.items != wanted {
            return state("ContainerSandbox actual result not same as goal");
        }
        self.wanted = None;
        Ok(())
    }
    pub fn sandbox(&mut self, action: impl FnOnce(&mut Sandbox)) -> Result<(), Failure> {
        self.sync()?;
        action(&mut self.sandbox);
        Ok(())
    }
    pub fn tracker(&mut self, action: impl FnOnce(&mut Tracker)) -> Result<(), Failure> {
        let before = self.wanted.as_ref().unwrap_or(&self.sandbox.items);
        let mut after = before.clone();
        action(&mut after);
        if before.collect() != after.collect() {
            return state("Unequal before and after item counts");
        }
        self.wanted = Some(after);
        Ok(())
    }
    pub fn clicks(&mut self) -> Result<Vec<(i32, i32)>, Failure> {
        self.sync()?;
        Ok(self.sandbox.clicks.clone())
    }
}

// ---- DiffCalculatorUtil ----

fn rank(n: i32, g: i32) -> i32 {
    match () {
        () if n == g => 0,
        () if n + 1 == g => 10,
        () if g == 0 => 11,
        () if n / 2 == g => 12,
        () if n < g => 20,
        () if g == 1 => 30,
        () if n / 2 + 1 == g => 31,
        () if n / 4 == g => 32,
        () => 40,
    }
}
fn lower_bound(n: i32, g: i32) -> i32 {
    [0, 1, 1, 2, 2][(rank(n, g) / 10) as usize]
}
fn upper_bound(n: i32, g: i32) -> i32 {
    match rank(n, g) / 10 {
        0 => 0,
        1 => 1,
        2 => g - n,
        3 => 2,
        _ => 1 + upper_bound(0, g).min(upper_bound(n / 2, g)),
    }
}
/// With `from >= to`
fn clicks_to_less(from: i32, to: i32) -> i32 {
    let r = from / 2;
    if from == to { 0 } else { 1 + if r <= to { to - r } else { to } }
}
fn can_right(from: i32, to: i32) -> bool {
    from / 2 <= to
}
fn first_max<T: Copy>(items: &[T], key: impl Fn(T) -> i32) -> Option<T> {
    items.iter().copied().min_by_key(|i| -key(*i))
}

// ---- GenericDiffCalculatorInstance ----

fn apply(sandbox: &mut Sandbox, goal: &Tracker) -> Result<(), Failure> {
    let now = &sandbox.items;
    if now.slots.len() != goal.slots.len() {
        return state("Unequal sandbox and goal slot size");
    }
    if now.collect() != goal.collect() {
        return state("Unequal sandbox and goal item counts");
    }
    if !goal.thrown.contains_all(&now.thrown) {
        return state("Impossible. Thrown items cannot be reverted");
    }
    if now == goal {
        return Ok(());
    }
    let mut target = goal.clone();
    let mut room = None;
    if !goal.cursor.is_empty() {
        let slot = slot_for_enough_room(now, goal)?;
        let mut cursor = std::mem::take(&mut target.cursor);
        cursor.transfer_to(&mut target.slots[slot]);
        if !cursor.is_empty() {
            return state("goal cursor still not empty");
        }
        room = Some(slot);
    }
    let kind = config::DIFF_CALCULATOR.choice();
    let mut run = Simple::new(sandbox, &target, kind != "SIMPLE");
    run.run()?;
    if kind != "SIMPLE" {
        let left = run.sandbox.clicks.iter().filter(|c| c.1 == 0).count();
        let total = run.sandbox.clicks.len();
        log::debug(format_args!("Stage A click count total {total}. {left} left. {} right.", total - left));
        if kind == "SCORE_BASED_SINGLE" {
            return state("todo"); // so in the original
        }
        run.final_stage()?;
    }
    if sandbox.items != target {
        return state(&format!("ContainerSandbox actual result by {kind} Diff Calculator not same as goal"));
    }
    if let Some(slot) = room {
        let count = |s: &Sandbox| s.items.slots[slot].count;
        let wanted = goal.slots[slot].count;
        if count(sandbox) != wanted {
            if can_right(count(sandbox), wanted) { sandbox.right(slot) } else { sandbox.left(slot) }
            for _ in count(sandbox)..wanted {
                sandbox.right(slot);
            }
        }
    }
    Ok(())
}
fn slot_for_enough_room(now: &Tracker, goal: &Tracker) -> Result<usize, Failure> {
    let c = &goal.cursor;
    let all = 0..now.slots.len();
    let emptied = all.clone().filter(|i| now.slots[*i].item == c.item && goal.slots[*i].is_empty());
    if let Some(slot) = emptied.min_by_key(|i| rank(now.slots[*i].count, c.count)) {
        return Ok(slot);
    }
    let fits = all.filter(|i| goal.slots[*i].item == c.item && goal.slots[*i].count + c.count <= c.item.max_count());
    let slot = fits.min_by_key(|i| clicks_to_less(goal.slots[*i].count + c.count, goal.slots[*i].count));
    slot.ok_or_else(|| "No room to arrange items. You may try to clear cursor.".to_owned())
}

// ---- SimpleDiffCalculatorInstance ----

const NEVER: &str = "should not reach here";
struct Simple<'a> {
    sandbox: &'a mut Sandbox,
    goal: &'a Tracker,
    types_only: bool,
    to_throw: Bucket,
    open: Vec<usize>,
}
impl<'a> Simple<'a> {
    fn new(sandbox: &'a mut Sandbox, goal: &'a Tracker, types_only: bool) -> Self {
        let mut to_throw = goal.thrown.clone();
        for (item, n) in &sandbox.items.thrown.0 {
            to_throw.remove(item, *n);
        }
        let open = (0..goal.slots.len()).filter(|i| sandbox.items.slots[*i] != goal.slots[*i]).collect();
        Simple { sandbox, goal, types_only, to_throw, open }
    }
    fn now(&self, i: usize) -> &ItemStack {
        &self.sandbox.items.slots[i]
    }
    fn n(&self, i: usize) -> i32 {
        self.now(i).count
    }
    fn g(&self, i: usize) -> i32 {
        self.goal.slots[i].count
    }
    fn equal(&self, i: usize) -> bool {
        *self.now(i) == self.goal.slots[i]
    }
    fn same_type(&self, i: usize) -> bool {
        self.now(i).item == self.goal.slots[i].item
    }
    fn should_stop(&self) -> bool {
        self.types_only && self.to_throw.is_empty() && (0..self.goal.slots.len()).all(|i| self.same_type(i) || self.now(i).is_empty())
    }
    fn run(&mut self) -> Result<(), Failure> {
        const MOST: usize = 100_000;
        let mut loops = 0;
        while !self.open.is_empty() || self.sandbox.items != *self.goal {
            if self.should_stop() {
                return Ok(());
            }
            loops += 1;
            let count = self.sandbox.clicks.len().max(loops);
            if count > MOST {
                return state(&format!("Infinity loop detected. {count} > {MOST}"));
            }
            if self.sandbox.items.cursor.is_empty() {
                self.grab()?;
            } else {
                self.handle_cursor()?;
            }
            let mut open = std::mem::take(&mut self.open);
            open.retain(|i| !self.equal(*i));
            self.open = open;
        }
        Ok(())
    }
    fn some(&self, f: impl Fn(usize) -> bool) -> Vec<usize> {
        self.open.iter().copied().filter(|i| !self.equal(*i) && f(*i)).collect()
    }
    fn half(&self, i: usize) -> i32 {
        self.n(i) - self.n(i) / 2
    }
    fn grab(&mut self) -> Result<(), Failure> {
        if !self.to_throw.is_empty() {
            return self.grab_to_throw();
        }
        if let Some(i) = self.some(|i| !self.now(i).is_empty() && !self.same_type(i)).into_iter().min_by_key(|i| self.n(*i)) {
            self.sandbox.left(i);
            return Ok(());
        }
        if self.types_only {
            return state("until equals type only");
        }
        let more = self.some(|i| !self.now(i).is_empty() && self.same_type(i) && self.n(i) > self.g(i));
        let Some(i) = more.into_iter().min_by_key(|i| clicks_to_less(self.n(*i), self.g(*i))) else { return state(NEVER) };
        if can_right(self.n(i), self.g(i)) { self.sandbox.right(i) } else { self.sandbox.left(i) }
        Ok(())
    }
    fn grab_to_throw(&mut self) -> Result<(), Failure> {
        let all = |i: usize| !self.now(i).is_empty() && self.to_throw.contains(&self.now(i).item, self.n(i));
        let split = |i: usize| !self.now(i).is_empty() && self.half(i) <= self.to_throw.count(&self.now(i).item).min(self.n(i));
        let mut found = self.some(|i| (all(i) || split(i)) && !(self.same_type(i) && self.n(i) <= self.g(i)));
        if found.is_empty() {
            found = self.some(|i| all(i) || split(i));
        }
        if let Some(i) = first_max(&found, |i| if all(i) { self.n(i) } else { self.half(i) }) {
            if all(i) { self.sandbox.left(i) } else { self.sandbox.right(i) }
            return Ok(());
        }
        let typed = self.open.iter().copied().filter(|i| !self.now(*i).is_empty() && self.to_throw.contains(&self.now(*i).item, 1));
        let Some(i) = typed.min_by_key(|i| self.n(*i)) else { return state(NEVER) };
        self.sandbox.right(i);
        Ok(())
    }
    fn handle_cursor(&mut self) -> Result<(), Failure> {
        if !self.to_throw.is_empty() {
            let cursor = self.sandbox.items.cursor.clone();
            if self.to_throw.contains(&cursor.item, cursor.count) {
                self.to_throw.remove(&cursor.item, cursor.count);
                self.sandbox.left_outside();
            } else if self.to_throw.contains(&cursor.item, 1) {
                let count = self.to_throw.count(&cursor.item);
                self.to_throw.remove(&cursor.item, cursor.count);
                for _ in 0..count {
                    self.sandbox.right_outside();
                }
            }
        }
        let cursor = self.sandbox.items.cursor.clone();
        if cursor.is_empty() {
            return Ok(());
        }
        let now_goal = |i: usize| if self.same_type(i) { self.n(i) } else { 0 };
        let missing = |i: usize| self.g(i) - now_goal(i);
        let with_cursor = |i: usize| if cursor.item == self.goal.slots[i].item { (now_goal(i) + cursor.count).min(cursor.item.max_count()) } else { 0 };
        let candidates = self.some(|i| !self.goal.slots[i].is_empty() && cursor.item == self.goal.slots[i].item);
        let least = |f: &dyn Fn(usize) -> bool| candidates.iter().copied().filter(|i| f(*i)).min_by_key(|i| self.g(*i) - with_cursor(*i));
        let fits = least(&|i| with_cursor(i) <= self.g(i));
        if let Some(i) = fits.or_else(|| least(&|i| !self.same_type(i) && !self.now(i).is_empty())) {
            self.sandbox.left(i);
            return Ok(());
        }
        let wanting: Vec<usize> = candidates.iter().copied().filter(|i| missing(*i) > 0).collect();
        if self.types_only {
            let Some(i) = first_max(&wanting, missing) else { return state(NEVER) };
            self.sandbox.left(i);
            return Ok(());
        }
        let Some(i) = wanting.into_iter().min_by_key(|i| missing(*i)) else { return state(NEVER) };
        let times = missing(i);
        if times >= cursor.count {
            return state("Check failed.");
        }
        for _ in 0..times {
            self.sandbox.right(i);
        }
        Ok(())
    }

    // ---- ScoreBasedDualDiffCalculatorInstance ----

    fn final_stage(&mut self) -> Result<(), Failure> {
        let mut types: Vec<ItemType> = Vec::new();
        for s in self.goal.slots.iter().filter(|s| !s.is_empty()) {
            if !types.iter().any(|t| t.same_key(&s.item)) {
                types.push(s.item.clone());
            }
        }
        let cursor = self.sandbox.items.cursor.clone();
        if !cursor.is_empty() {
            if !types.iter().any(|t| t.same_key(&cursor.item)) {
                return Err("java.util.NoSuchElementException: Key is missing in the map.".into());
            }
            self.solve_type(&cursor.item)?;
        }
        types.iter().try_for_each(|t| self.solve_type(t))
    }
    fn solve_type(&mut self, item: &ItemType) -> Result<(), Failure> {
        let own = |i: &usize| !self.goal.slots[*i].is_empty() && self.goal.slots[*i].item.same_key(item) && !self.equal(*i);
        let indices: Vec<usize> = (0..self.goal.slots.len()).filter(own).collect();
        if indices.is_empty() {
            return Ok(());
        }
        let mut start = Node { max: item.max_count(), cursor: self.sandbox.items.cursor.count, slots: Vec::new(), skip: false, clicks: Vec::new() };
        for i in &indices {
            start.add((self.n(*i), self.g(*i)));
        }
        for (slot, right) in solve(start)? {
            let Some(i) = indices.iter().copied().find(|i| (self.n(*i), self.g(*i)) == slot) else {
                return state(&format!("target slot Slot(n={}, g={}) not found", slot.0, slot.1));
            };
            if right { self.sandbox.right(i) } else { self.sandbox.left(i) }
        }
        Ok(())
    }
}

// ---- SingleType: A* over the slots of one item ----

/// Count now, count wanted
type Pair = (i32, i32);
#[derive(Clone)]
struct Node {
    max: i32,
    cursor: i32,
    slots: Vec<(Pair, i32)>,
    skip: bool,
    clicks: Vec<(Pair, bool)>,
}
impl Node {
    fn add(&mut self, slot: Pair) {
        match self.slots.iter_mut().find(|(s, _)| *s == slot) {
            Some((_, n)) => *n += 1,
            None => self.slots.push((slot, 1)),
        }
    }
    fn total(&self, bound: fn(i32, i32) -> i32) -> i32 {
        self.clicks.len() as i32 + self.slots.iter().map(|((n, g), count)| bound(*n, *g) * count).sum::<i32>()
    }
    fn is_goal(&self) -> bool {
        self.cursor == 0 && self.slots.iter().all(|((n, g), _)| n == g)
    }
    /// What makes two nodes equal
    fn key(&self) -> (i32, Vec<(Pair, i32)>) {
        let mut slots = self.slots.clone();
        slots.sort_unstable();
        (self.cursor, slots)
    }
    fn click(&self, slot: Pair, right: bool) -> Node {
        let (n, g) = slot;
        let (after, cursor) = match (self.cursor, right) {
            (0, false) => (0, n),
            (0, true) => (n / 2, n - n / 2),
            (c, right) => {
                let after = if right { n + 1 } else { (n + c).min(self.max) };
                (after, c - (after - n))
            }
        };
        let mut out = self.clone();
        out.clicks.push((slot, right));
        out.cursor = cursor;
        out.skip = true;
        if let Some(at) = out.slots.iter().position(|(s, _)| *s == slot) {
            out.slots[at].1 -= 1;
            if out.slots[at].1 <= 0 {
                out.slots.remove(at);
            }
        }
        out.add((after, g));
        out
    }
    fn neighbors(&self) -> Vec<Node> {
        let mut out = Vec::new();
        let mut done_10 = false;
        let c = self.cursor;
        for ((n, g), _) in &self.slots {
            let (n, g) = (*n, *g);
            if n == g || (c == 0 && n == 0) || (c != 0 && n == self.max) {
                continue;
            }
            let left = out.len();
            out.push(self.click((n, g), false));
            out.push(self.click((n, g), true));
            let rank = rank(n, g);
            if (rank == 10 && c == 0) || (matches!(rank, 11 | 12 | 30 | 31) && c != 0) {
                continue;
            }
            let ban_right = c == 1 || (c == 0 && n == 1) || (c != 0 && self.max - n == 1);
            // of the slots one short, only the first is tried
            let mut allow = |at: usize| {
                if rank != 10 || !done_10 {
                    done_10 |= rank == 10;
                    out[at].skip = false;
                }
            };
            if rank != 12 && (rank != 10 || ban_right) {
                allow(left);
            }
            if !ban_right && rank != 30 {
                allow(left + 1);
            }
        }
        out
    }
}
fn solve(start: Node) -> Result<Vec<(Pair, bool)>, Failure> {
    const MOST: i32 = 100_000;
    let (mut min_upper, mut min_lower) = (start.total(upper_bound), start.total(lower_bound));
    let mut closed = HashSet::new();
    // sorted by both bounds; the original's tree map takes nodes with the same bounds for one
    let mut open = BTreeMap::from([((min_lower, min_upper), start)]);
    let mut loops = 0;
    while let Some(((lower, upper), x)) = open.pop_first() {
        loops += 1;
        if loops > MOST {
            return state(&format!("Too many loop. {loops} > {MOST}"));
        }
        if x.is_goal() {
            return Ok(x.clicks);
        }
        closed.insert(x.key());
        let hopeless = |lower: i32, upper: i32, min_upper: i32, min_lower: i32| {
            lower > min_upper || (lower == min_upper && (min_upper > min_lower || upper > lower))
        };
        if hopeless(lower, upper, min_upper, min_lower) {
            return state("emm x.lowerTotal > minUpper etc");
        }
        for y in x.neighbors() {
            let key = y.key();
            if closed.contains(&key) {
                continue;
            }
            let at = (y.total(lower_bound), y.total(upper_bound));
            if open.contains_key(&at) {
                continue;
            }
            if y.skip || hopeless(at.0, at.1, min_upper, min_lower) {
                closed.insert(key);
                continue;
            }
            open.insert(at, y);
            if at.1 < min_upper {
                (min_upper, min_lower) = (at.1, at.0);
            } else if at.1 == min_upper && at.0 < min_lower {
                min_lower = at.0;
            }
        }
    }
    state("solve failure")
}
