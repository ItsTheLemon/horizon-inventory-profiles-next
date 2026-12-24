//! `SubTrackerActions`, `PostActions`, `ItemStat` and the ways to share items out.

use crate::config;
use crate::diff::{Bucket, Tracker};
use crate::item::{ItemStack, ItemType};
use crate::rules::Rule;
use crate::mc;

type Slots = [usize];

fn move_to(t: &mut Tracker, from: usize, to: &Slots) {
    for skip_empty in [true, false] {
        if t.slots[from].is_empty() {
            return;
        }
        for i in to {
            if skip_empty && t.slots[*i].is_empty() {
                continue;
            }
            t.transfer(from, *i, None);
            if t.slots[from].is_empty() {
                return;
            }
        }
    }
}
pub fn restock_from(t: &mut Tracker, to: &Slots, from: &Slots) {
    for i in to {
        if t.slots[*i].is_empty() || t.slots[*i].is_full() {
            continue;
        }
        for source in from {
            t.transfer(*source, *i, None);
            if t.slots[*i].is_full() {
                break;
            }
        }
    }
}
pub fn move_all(t: &mut Tracker, from: &Slots, to: &Slots) {
    from.iter().for_each(|i| move_to(t, *i, to));
}
pub fn move_match(t: &mut Tracker, from: &Slots, to: &Slots) {
    let ignore = config::IGNORE_DURABILITY.bool();
    let types: Vec<ItemType> = to.iter().map(|i| &t.slots[*i]).filter(|s| !s.is_empty()).map(|s| s.item.clone()).collect();
    types.iter().for_each(|i| i.set_ignore_durability(ignore));
    for i in from {
        let own = t.slots[*i].item.clone();
        let own = if ignore { own.ignoring_durability() } else { own };
        if types.iter().any(|x| x.same_key(&own)) {
            move_to(t, *i, to);
        }
    }
}
pub fn move_focus_match(t: &mut Tracker, from: &Slots, to: &Slots) {
    let focused = mc::focused_slot().map(|s| s.item()).filter(|s| !s.item.is_empty());
    let item = focused.unwrap_or_else(mc::cursor_stack).item;
    let item = if config::IGNORE_DURABILITY.bool() { item.ignoring_durability() } else { item };
    for i in from {
        if item == t.slots[*i].item {
            move_to(t, *i, to);
        }
    }
}
pub fn refill_stacks(t: &mut Tracker, from: &Slots, to: &Slots) {
    // `!isEmpty || !isFull` holds for every slot
    let types: Vec<ItemType> = to.iter().map(|i| t.slots[*i].item.clone()).collect();
    for i in from {
        let item = t.slots[*i].item.clone();
        if !types.iter().any(|x| x.same_key(&item)) {
            continue;
        }
        let targets: Vec<usize> = to.iter().copied().filter(|j| t.slots[*j].item == item && !t.slots[*j].is_empty() && !t.slots[*j].is_full()).collect();
        for j in targets {
            let needs = t.slots[j].room();
            t.transfer(*i, j, Some(needs));
        }
    }
}
pub fn move_match_crafting(t: &mut Tracker, from: &Slots, crafting: &Slots) {
    let filled: Vec<usize> = crafting.iter().copied().filter(|i| !t.slots[*i].is_empty()).collect();
    move_match(t, from, &filled);
    let shared = distribute_monotonic_all(&take(t, &filled));
    write(t, &filled, &shared);
}
fn take(t: &Tracker, slots: &Slots) -> Vec<ItemStack> {
    slots.iter().map(|i| t.slots[*i].clone()).collect()
}
fn write(t: &mut Tracker, slots: &Slots, stacks: &[ItemStack]) {
    for (n, i) in slots.iter().enumerate() {
        t.slots[*i] = stacks.get(n).cloned().unwrap_or_default();
    }
}

/// `sort`; `area`: width and height of a rectangle
pub fn sort(t: &mut Tracker, slots: &Slots, rule: &Rule, post: &str, area: Option<(usize, usize)>) -> Result<(), String> {
    let sorted = sort_items(&take(t, slots), rule);
    if let (true, Some((w, h))) = (post.starts_with("GROUP") && !sorted.is_empty(), area)
        && w * h != sorted.len()
    {
        return Err("java.lang.IllegalStateException: Area is not rectangular!".into());
    }
    let done = post_action(sorted, post, area);
    write(t, slots, &done);
    Ok(())
}
fn sort_items(items: &[ItemStack], rule: &Rule) -> Vec<ItemStack> {
    let over: Vec<(usize, ItemStack)> = items.iter().cloned().enumerate().filter(|(_, s)| s.overstacked()).collect();
    let bucket = Bucket::collect(items.iter().filter(|s| !over.iter().any(|(_, o)| o == *s)));
    let mut types = bucket.0.clone();
    types.sort_by(|(a, _), (b, _)| rule.compare(a, b, &|i| bucket.accumulate(i)));
    let mut out: Vec<ItemStack> = types.iter().flat_map(|(item, n)| pack(*n, item.max_count()).into_iter().map(|c| ItemStack::new(item.clone(), c))).collect();
    out.resize(items.len().max(out.len()), ItemStack::EMPTY());
    for (i, stack) in over {
        out.insert(i, stack);
    }
    out
}
fn post_action(items: Vec<ItemStack>, action: &str, area: Option<(usize, usize)>) -> Vec<ItemStack> {
    match (action, area) {
        ("GROUP_IN_ROWS", Some((w, h))) => group(items, w, h, true),
        ("GROUP_IN_COLUMNS", Some((w, h))) => group(items, w, h, false),
        ("DISTRIBUTE_EVENLY", _) => spread_slots(&items),
        ("SHUFFLE", _) => {
            let mut items = spread_counts(&spread_slots(&items));
            for i in (1..items.len()).rev() {
                items.swap(i, random(0, i as i32) as usize);
            }
            items
        }
        ("FILL_ONE", _) => {
            let spread = spread_slots(&items);
            each_type(&spread, |s| fill_one(s.count, s.item.max_count(), s.slots.len() as i32))
        }
        ("REVERSE", _) => items.into_iter().rev().collect(),
        _ => items,
    }
}

// ---- ItemStat ----

struct Stat {
    item: ItemType,
    count: i32,
    slots: Vec<usize>,
}
fn stat(items: &[ItemStack]) -> Vec<Stat> {
    let mut out: Vec<Stat> = Vec::new();
    for (i, s) in items.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
        match out.iter_mut().find(|o| o.item.same_key(&s.item)) {
            Some(o) => {
                o.count += s.count;
                o.slots.push(i);
            }
            None => out.push(Stat { item: s.item.clone(), count: s.count, slots: vec![i] }),
        }
    }
    out
}
fn each_type(items: &[ItemStack], counts: impl Fn(&Stat) -> Vec<i32>) -> Vec<ItemStack> {
    let mut out = vec![ItemStack::EMPTY(); items.len()];
    for s in stat(items) {
        for (count, slot) in counts(&s).into_iter().zip(&s.slots) {
            out[*slot] = ItemStack::new(s.item.clone(), count);
        }
    }
    out
}
pub fn distribute_monotonic_all(items: &[ItemStack]) -> Vec<ItemStack> {
    each_type(items, |s| distribute_monotonic(s.count, s.slots.len() as i32))
}
fn spread_slots(items: &[ItemStack]) -> Vec<ItemStack> {
    let stat = stat(items);
    let least = |s: &Stat| s.count.div_ceil_(s.item.max_count());
    let (min, max) = (stat.iter().map(least).sum::<i32>(), stat.iter().map(|s| s.count).sum::<i32>());
    let slots = (items.len() as i32).clamp(min, max.max(min));
    let limits: Vec<_> = stat.iter().map(|s| (least(s), s.count)).collect();
    let counts = random_sum(&limits, slots);
    let mut out: Vec<ItemStack> = stat
        .iter()
        .zip(counts)
        .flat_map(|(s, slots)| distribute_monotonic(s.count, slots).into_iter().map(|c| ItemStack::new(s.item.clone(), c)))
        .collect();
    out.resize(items.len(), ItemStack::EMPTY());
    out
}
fn spread_counts(items: &[ItemStack]) -> Vec<ItemStack> {
    each_type(items, |s| random_sum(&vec![(1, s.item.max_count()); s.slots.len()], s.count))
}
trait DivCeil {
    fn div_ceil_(self, by: i32) -> i32;
}
impl DivCeil for i32 {
    fn div_ceil_(self, by: i32) -> i32 {
        (self + by - 1) / by
    }
}
/// Both ends included
fn random(min: i32, max: i32) -> i32 {
    use std::hash::{BuildHasher, RandomState};
    let bits = RandomState::new().hash_one(0u8);
    min + (bits % (i64::from(max) - i64::from(min) + 1).max(1) as u64) as i32
}
/// Random numbers within their limits, with the given sum
fn random_sum(limits: &[(i32, i32)], sum: i32) -> Vec<i32> {
    match limits.len() {
        0 => return Vec::new(),
        1 => return vec![sum],
        _ => {}
    }
    let (a, b) = limits.split_at(limits.len() / 2);
    let total = |l: &[(i32, i32)]| l.iter().fold((0, 0), |(x, y), (min, max)| (x + min, y + max));
    let ((a_min, a_max), (b_min, b_max)) = (total(a), total(b));
    let first = random((sum - b_max).max(a_min), (sum - b_min).min(a_max));
    let mut out = random_sum(a, first);
    out.extend(random_sum(b, sum - first));
    out
}
pub fn distribute(sum: i32, size: i32) -> Vec<i32> {
    (0..size).map(|i| sum * (i + 1) / size - sum * i / size).collect()
}
fn distribute_monotonic(sum: i32, size: i32) -> Vec<i32> {
    (0..size).map(|i| sum / size + i32::from(i < sum % size)).collect()
}
fn fill_one(sum: i32, max: i32, size: i32) -> Vec<i32> {
    if size * max == sum {
        return vec![max; size as usize];
    }
    let mut out = vec![max; ((sum - size) / (max - 1)) as usize];
    out.push((sum - size) % (max - 1) + 1);
    out.resize(size as usize, 1);
    out
}
fn pack(sum: i32, max: i32) -> Vec<i32> {
    let mut out = vec![max; (sum / max) as usize];
    out.extend((sum % max != 0).then_some(sum % max));
    out
}

// ---- PostActions.group ----

fn group(items: Vec<ItemStack>, width: usize, height: usize, in_rows: bool) -> Vec<ItemStack> {
    let mut groups: Vec<(ItemType, Vec<ItemStack>)> = Vec::new();
    for s in items.iter().filter(|s| !s.is_empty()) {
        match groups.iter_mut().find(|(i, _)| i.same_key(&s.item)) {
            Some((_, all)) => all.push(s.clone()),
            None => groups.push((s.item.clone(), vec![s.clone()])),
        }
    }
    let sizes: Vec<usize> = groups.iter().map(|(_, g)| g.len()).collect();
    let (w, h) = if in_rows { (width, height) } else { (height, width) };
    let Some(places) = columns(&sizes, w, h) else { return items };
    let mut out = vec![ItemStack::EMPTY(); width * height];
    for ((_, stacks), places) in groups.into_iter().zip(places) {
        for (stack, at) in stacks.into_iter().zip(places) {
            let at = if in_rows { at } else { (at % w) * h + at / w };
            out[at] = stack;
        }
    }
    out
}
/// `GroupInColumnsCalculator`: the slots of each group
fn columns(sizes: &[usize], width: usize, height: usize) -> Option<Vec<Vec<usize>>> {
    if sizes.is_empty() {
        return None;
    }
    let mut best: Option<Candidate> = None;
    for count in 1..=width {
        if sizes.len() > height * count {
            continue;
        }
        let Some(c) = Candidate::new(sizes, &distribute(width as i32, count as i32), height) else { continue };
        if c.broken == 0 {
            return Some(c.places());
        }
        if best.as_ref().is_none_or(|b| c.broken < b.broken) {
            best = Some(c);
        }
    }
    best.map(|c| c.places())
}
struct Candidate {
    widths: Vec<usize>,
    height: usize,
    broken: usize,
    occupied: Vec<bool>,
    at: usize,
    allow_broken: bool,
    groups: Vec<Vec<usize>>,
}
impl Candidate {
    /// Cells go down the columns, a column being `widths[i]` slots wide.
    fn new(sizes: &[usize], widths: &[i32], height: usize) -> Option<Candidate> {
        let widths: Vec<usize> = widths.iter().map(|w| *w as usize).collect();
        let cells = widths.len() * height;
        let mut c = Candidate { widths, height, broken: 0, occupied: vec![false; cells], at: 0, allow_broken: false, groups: Vec::new() };
        for size in sizes {
            let cells = c.room_for(*size)?;
            cells.iter().for_each(|i| c.occupied[*i] = true);
            c.broken += usize::from(!connected(&cells, height));
            c.groups.push(cells);
        }
        Some(c)
    }
    fn room_for(&mut self, size: usize) -> Option<Vec<usize>> {
        if !self.next_empty() {
            return None;
        }
        if !self.allow_broken {
            let column = self.at / self.height;
            let (mut room, mut needed) = (0, 0);
            for i in self.at..self.occupied.len() {
                room += self.widths[i / self.height];
                needed += 1;
                if room >= size {
                    if needed > self.height || i / self.height == column {
                        return Some((self.at..self.at + needed).collect());
                    }
                    self.at = (column + 1) * self.height;
                    break;
                }
            }
        }
        let mut out = Vec::new();
        let mut left = size as i64;
        while left > 0 {
            if !self.next_empty() {
                return None;
            }
            left -= self.widths[self.at / self.height] as i64;
            out.push(self.at);
            self.occupied[self.at] = true;
        }
        (!out.is_empty()).then_some(out)
    }
    fn next_empty(&mut self) -> bool {
        loop {
            while self.at < self.occupied.len() {
                if !self.occupied[self.at] {
                    return true;
                }
                self.at += 1;
            }
            if self.allow_broken {
                return false;
            }
            self.allow_broken = true;
            self.at = 0;
        }
    }
    fn places(&self) -> Vec<Vec<usize>> {
        let width: usize = self.widths.iter().sum();
        let cell = |i: &usize| {
            let (column, row) = (i / self.height, i % self.height);
            let first = row * width + self.widths[..column].iter().sum::<usize>();
            first..first + self.widths[column]
        };
        self.groups.iter().map(|g| g.iter().flat_map(cell).collect()).collect()
    }
}
fn connected(cells: &[usize], height: usize) -> bool {
    let mut left: Vec<(usize, usize)> = cells.iter().map(|i| (i / height, i % height)).collect();
    let mut queue: Vec<(usize, usize)> = left.first().copied().into_iter().collect();
    while let Some(p) = queue.pop() {
        if let Some(at) = left.iter().position(|q| *q == p) {
            left.swap_remove(at);
            queue.extend([(p.0.wrapping_sub(1), p.1), (p.0 + 1, p.1), (p.0, p.1.wrapping_sub(1)), (p.0, p.1 + 1)]);
        }
    }
    left.is_empty()
}
