//! `VillagerTradeManager` and `VillagerDataManager`: marked trades, and doing them all at once.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use crate::canvas::Canvas;
use crate::item::{self, ItemType};
use crate::json::{self, Json};
use crate::{clicker, config, log, mc, native, timers};
use mod_api::{MerchantOffer, Tag};

const WANDERING: &str = "___+++___ wandering ___+++___";
const PROFESSIONS: [&str; 15] = [
    "armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd",
    "toolsmith", "weaponsmith", "nitwit", "none",
];
const KEYS: [[&str; 2]; 3] = [["globalBookmarks", "localBookmarks"], ["globalBookmarks1", "localBookmarks1"], ["globalBookmarks2", "localBookmarks2"]];

/// Item id and its components of result, first price and second price
#[derive(Clone, Debug, PartialEq)]
struct Trade {
    result: (String, Option<String>),
    price1: (String, Option<String>),
    price2: Option<(String, Option<String>)>,
}
type Book = Vec<(String, Vec<Trade>)>;
#[derive(Default)]
struct Data {
    /// By group, then of all villagers of a profession or of one villager
    books: [[Book; 2]; 3],
    dirty: bool,
    folder: PathBuf,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Villager {
    pub uuid: String,
    /// `None` for a wandering trader or another kind
    pub profession: Option<String>,
    pub wandering: bool,
}
impl Villager {
    fn book(&self) -> Option<String> {
        if self.wandering { Some(WANDERING.into()) } else { self.profession.clone() }
    }
    pub fn local_available(&self) -> bool {
        self.profession.is_some()
    }
    pub fn only_local(&self) -> bool {
        self.profession.is_none() && !self.wandering
    }
}
thread_local! {
    static DATA: RefCell<Data> = RefCell::default();
    static CURRENT: RefCell<Option<Villager>> = const { RefCell::new(None) };
    static SAVING: Cell<bool> = const { Cell::new(false) };
    /// Trade under the mouse a moment ago
    static SELECTED: Cell<i32> = const { Cell::new(0) };
}

// ---- the file ----

fn read_trade(j: &Json) -> Option<Trade> {
    let text = |k: &str| j.get(k).filter(|v| **v != Json::Null).and_then(Json::content);
    Some(Trade {
        result: (text("resultItem")?, text("resultItemNBT")),
        price1: (text("priceItem1")?, text("priceItem1NBT")),
        price2: text("priceItem2").map(|i| (i, text("priceItem2NBT"))),
    })
}
fn write_trade(t: &Trade) -> Json {
    let mut out = vec![("resultItem", Some(t.result.0.clone())), ("priceItem1", Some(t.price1.0.clone()))];
    out.push(("priceItem2", t.price2.as_ref().map(|p| p.0.clone())));
    out.push(("resultItemNBT", t.result.1.clone()));
    out.push(("priceItem1NBT", t.price1.1.clone()));
    out.push(("priceItem2NBT", t.price2.as_ref().and_then(|p| p.1.clone())));
    Json::Object(out.into_iter().filter_map(|(k, v)| Some((k.to_owned(), Json::Text(v?)))).collect())
}
fn read(text: &str) -> Option<[[Book; 2]; 3]> {
    let all = json::Json::parse(text).ok()?;
    let mut books: [[Book; 2]; 3] = Default::default();
    for (group, keys) in KEYS.iter().enumerate() {
        for (local, key) in keys.iter().enumerate() {
            for (id, trades) in all.get(key).and_then(Json::object).unwrap_or_default() {
                books[group][local].push((id.clone(), trades.array()?.iter().map(read_trade).collect::<Option<_>>()?));
            }
        }
    }
    Some(books)
}
const FILE: &str = "villager-trading-config-v2.json";
pub fn load(folder: &Path, from_user: bool) {
    let file = folder.join(FILE);
    let mut data = Data { folder: folder.to_owned(), ..Data::default() };
    let mut found = false;
    if let Ok(text) = std::fs::read_to_string(&file) {
        if let Some(books) = read(&text) {
            data.books = books;
            found = true;
        } else {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let name = format!("{now}-BAD-{FILE}");
            let _ = std::fs::rename(&file, folder.join(&name));
            if from_user {
                mc::chat("Error while loading villager trading settings.");
                mc::chat(&format!("Moving offending file to {name} and creating clean one."));
            }
        }
    }
    if !found {
        for group in &mut data.books {
            group[0] = PROFESSIONS.iter().map(|p| ((*p).to_owned(), Vec::new())).collect();
        }
        data.dirty = true;
    }
    DATA.set(data);
    save_if_dirty();
    if folder.join("villager-trading-config.json").exists() {
        log::error(format_args!("Found incompatible villager trading config at:"));
        log::error(format_args!("\t\t{}", folder.join("villager-trading-config.json").display()));
    }
}
/// Changes are written a moment later, all at once.
pub fn save_if_dirty() {
    if !config::VILLAGER_TRADING_ENABLE.bool() || !DATA.with_borrow(|d| d.dirty) || SAVING.replace(true) {
        return;
    }
    let mut idle = 0;
    timers::every(100, 250, move || {
        let dirty = DATA.with_borrow_mut(|d| std::mem::take(&mut d.dirty));
        if dirty {
            write();
        } else {
            idle += 1;
        }
        let on = config::VILLAGER_TRADING_ENABLE.bool() && idle <= 15;
        SAVING.set(on);
        on
    });
}
pub fn write() {
    DATA.with_borrow(|d| {
        let file = d.folder.join(FILE);
        if file.exists() && std::fs::rename(&file, d.folder.join(format!("prev-{FILE}"))).is_err() {
            log::error(format_args!("Backup of villagers data failed! This not a real problem but it will be very helpful if you can report it."));
        }
        let mut out = Vec::new();
        for (keys, group) in KEYS.iter().zip(&d.books) {
            for (local, (key, book)) in keys.iter().zip(group).enumerate() {
                let kept = book.iter().filter(|(_, t)| local == 0 || !t.is_empty());
                let entries: Vec<_> = kept.map(|(id, t)| (id.clone(), Json::Array(t.iter().map(write_trade).collect()))).collect();
                // what equals the default is left out
                if !entries.is_empty() {
                    out.push(((*key).to_owned(), Json::Object(entries)));
                }
            }
        }
        if let Err(e) = std::fs::write(&file, Json::Object(out).pretty("    ")) {
            log::error(format_args!("Failed to write file {}: {e}", file.display()));
        }
    });
}
fn list(group: usize, local: bool, id: &str) -> Vec<Trade> {
    DATA.with_borrow(|d| d.books[group][usize::from(local)].iter().find(|(k, _)| k == id).map(|(_, t)| t.clone())).unwrap_or_default()
}
fn change(group: usize, local: bool, id: &str, f: impl FnOnce(&mut Vec<Trade>)) {
    DATA.with_borrow_mut(|d| {
        let book = &mut d.books[group][usize::from(local)];
        let at = book.iter().position(|(k, _)| k == id).unwrap_or_else(|| {
            book.push((id.to_owned(), Vec::new()));
            book.len() - 1
        });
        f(&mut book[at].1);
        d.dirty = true;
    });
}

// ---- the villager ----

/// The villager the player clicked on
pub fn set_current(villager: Option<Villager>) {
    if !config::VILLAGER_TRADING_ENABLE.bool() {
        return;
    }
    if let Some(v) = &villager {
        // asking for a list makes it, which counts as a change
        for group in 0..3 {
            let books = [(true, Some(v.uuid.clone())), (false, v.book())];
            for (local, id) in books.into_iter().filter_map(|(l, id)| Some((l, id?))) {
                if DATA.with_borrow(|d| !d.books[group][usize::from(local)].iter().any(|(k, _)| *k == id)) {
                    change(group, local, &id, |_| {});
                }
            }
        }
    }
    CURRENT.set(villager);
}
pub fn current() -> Option<Villager> {
    CURRENT.with_borrow(Clone::clone)
}
fn bookmarks(group: usize, local: bool) -> Vec<Trade> {
    let id = CURRENT.with_borrow(|c| c.as_ref().and_then(|v| if local { Some(v.uuid.clone()) } else { v.book() }));
    id.map(|id| list(group, local, &id)).unwrap_or_default()
}
pub fn offers() -> Vec<MerchantOffer> {
    let Some(menu) = mc::container().filter(|m| m.kind == "merchant") else { return Vec::new() };
    mc::host(|h| menu.handle.merchant_offers(h).ok()).flatten().flatten().unwrap_or_default()
}
fn components(item: &ItemType) -> Option<Tag> {
    let changes = item.patch().filter(|c| !c.is_empty())?.clone();
    let mut out = mod_api::Compound::new();
    out.insert("components".into(), Tag::Compound(changes));
    Some(Tag::Compound(out))
}
fn parsed(text: Option<&String>) -> Option<Tag> {
    native::parse_snbt(text?).filter(|t| !matches!(t, Tag::Compound(c) if c.is_empty()))
}
fn parts(offer: &MerchantOffer) -> (ItemType, Option<ItemType>, ItemType) {
    let ty = |s: &mod_api::ItemStack| ItemType::from_host(s);
    (ty(&offer.base_cost_a.stack), offer.cost_b.as_ref().map(|c| ty(&c.stack)).filter(|i| !i.is_empty()), ty(&offer.result))
}
fn has(trades: &[Trade], offer: &MerchantOffer) -> bool {
    if trades.is_empty() {
        return false;
    }
    let (cost1, cost2, result) = parts(offer);
    trades.iter().any(|t| {
        let same = t.price1.0 == cost1.id() && t.result.0 == result.id() && parsed(t.price1.1.as_ref()) == components(&cost1) && parsed(t.result.1.as_ref()) == components(&result);
        let air = t.price2.as_ref().is_none_or(|p| p.0 == "minecraft:air");
        same && match (&t.price2, &cost2) {
            (_, None) => air,
            // the first price's components, as the original compares
            (Some(p), Some(c)) => !air && p.0 == c.id() && parsed(t.price1.1.as_ref()) == components(c),
            (None, Some(_)) => false,
        }
    })
}
pub fn toggle(group: usize, local: bool, index: usize) {
    let (Some(villager), Some(offer)) = (current(), offers().get(index).cloned()) else { return };
    let id = if local { villager.uuid.clone() } else { villager.book().unwrap_or_else(|| villager.uuid.clone()) };
    let (cost1, cost2, result) = parts(&offer);
    let pair = |i: &ItemType| (i.id().to_owned(), components(i).map(|t| item::as_string(&t)));
    let trade = Trade { result: pair(&result), price1: pair(&cost1), price2: cost2.as_ref().map(pair) };
    let same = |a: &(String, Option<String>), b: &(String, Option<String>)| a.0 == b.0 && parsed(a.1.as_ref()) == parsed(b.1.as_ref());
    change(group, local, &id, |trades| {
        let found = trades.iter().position(|t| {
            let second = match (&t.price2, &trade.price2) {
                (Some(a), Some(b)) => same(a, b),
                (a, b) => a.is_none() == b.is_none(),
            };
            same(&t.price1, &trade.price1) && same(&t.result, &trade.result) && second
        });
        match found {
            Some(i) => drop(trades.remove(i)),
            None => trades.push(trade),
        }
    });
}

/// `doTrades`
pub fn trade_all(group: usize, local: bool) -> bool {
    let trades = bookmarks(group, local);
    if trades.is_empty() {
        return false;
    }
    let screen = mc::screen().serial;
    timers::after(0, move || {
        if mc::screen().serial != screen {
            return;
        }
        let wanted: Vec<_> = offers().iter().enumerate().filter(|(_, o)| o.uses < o.max_uses && has(&trades, o)).map(|(i, _)| i).collect();
        let result = || mc::container().and_then(|m| m.slots.get(2).map(mc::Slot::item));
        for index in wanted {
            native::select_trade(index as i32);
            let first = result().map(|s| s.item.id().to_owned());
            let more = || result().is_some_and(|s| !s.is_empty() && Some(s.item.id()) == first.as_deref());
            let mut clicks = 0;
            loop {
                loop {
                    clicker::shift(2);
                    clicks += 1;
                    if clicks > 200 || !more() {
                        break;
                    }
                }
                native::select_trade(index as i32);
                if clicks > 400 || !more() {
                    break;
                }
            }
        }
    });
    true
}
/// The trade in the list under the mouse
pub fn hovered() -> Option<usize> {
    native::hovered_trade().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < offers().len())
}
pub fn selected() -> i32 {
    SELECTED.get()
}
pub fn set_selected(index: usize) {
    SELECTED.set(index as i32);
}
pub fn on_input() -> bool {
    if !config::VILLAGER_TRADING_ENABLE.bool() || !mc::in_game() || !mc::screen().is_container() || mc::container().is_none_or(|m| m.kind != "merchant") {
        return false;
    }
    let Some(villager) = current() else { return false };
    let local = villager.local_available();
    let marks = [
        (config::LOCAL_BOOKMARK_TRADE, config::GLOBAL_BOOKMARK_TRADE),
        (config::LOCAL_BOOKMARK_TRADE1, config::GLOBAL_BOOKMARK_TRADE1),
        (config::LOCAL_BOOKMARK_TRADE2, config::GLOBAL_BOOKMARK_TRADE2),
    ];
    for (group, (own, all)) in marks.iter().enumerate() {
        let all = all.activated();
        if all || (local && own.activated()) {
            let Some(index) = hovered() else { return false };
            toggle(group, !all, index);
            return true;
        }
    }
    let trades = [
        (config::DO_GLOBAL_TRADE, config::DO_LOCAL_TRADE),
        (config::DO_GLOBAL_TRADE1, config::DO_LOCAL_TRADE1),
        (config::DO_GLOBAL_TRADE2, config::DO_LOCAL_TRADE2),
    ];
    for (group, (all, own)) in trades.iter().enumerate() {
        if all.activated() {
            return trade_all(group, false);
        }
        if local && own.activated() {
            return trade_all(group, true);
        }
    }
    false
}
/// `drawingButton`: the colours of a marked trade; `x` is where its first item is, `y` the top of its row
pub fn draw_offer(c: &mut Canvas, index: usize, x: i32, y: i32) {
    if !config::VILLAGER_TRADING_ENABLE.bool() {
        return;
    }
    let Some(offer) = offers().get(index).cloned() else { return };
    let groups = [
        (true, config::VILLAGER_TRADING_GLOBAL_COLOR, config::VILLAGER_TRADING_LOCAL_COLOR),
        (config::VILLAGER_TRADING_GROUP_1.bool(), config::VILLAGER_TRADING_GLOBAL_COLOR1, config::VILLAGER_TRADING_LOCAL_COLOR1),
        (config::VILLAGER_TRADING_GROUP_2.bool(), config::VILLAGER_TRADING_GLOBAL_COLOR2, config::VILLAGER_TRADING_LOCAL_COLOR2),
    ];
    let marked = |group: usize, local: bool, color: config::options::Opt| has(&bookmarks(group, local), &offer).then(|| color.color());
    let colors = groups.iter().enumerate().filter(|(_, g)| g.0).map(|(i, g)| (marked(i, false, g.1), marked(i, true, g.2)));
    let colors: Vec<_> = colors.filter(|(a, b)| a.is_some() || b.is_some()).collect();
    let Some(part) = 86_i32.checked_div(colors.len() as i32) else { return };
    let mut left = x - 4;
    for (i, pair) in colors.iter().enumerate() {
        let width = if i == 0 { 86 - part * (colors.len() as i32 - 1) } else { part };
        match pair {
            (Some(a), Some(b)) => c.gradient(left, y + 2, width, 18, *a, *b),
            (a, b) => c.fill(left, y + 2, left + width, y + 20, a.or(*b).unwrap_or(0)),
        }
        left += width;
    }
}
