//! The buttons of the pages Debug and Modpacks, and `BlocksWithScreensUtils`.

use std::collections::BTreeMap;
use std::fmt::Write;

use mod_api::Identifier;

use crate::{config, hints, loader, log, mc, rules};

fn write(name: &str, text: &str) {
    let file = loader::folder().join(name);
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Err(e) = std::fs::write(&file, text) {
        log::error(format_args!("Failed to write file {}: {e}", file.display()));
    }
}
/// `GenerateRuleListButtonInfoDelegate`
pub fn rule_list() {
    write("native_rules.txt", &rules::describe());
}
/// `GenerateTagVanillaTxtButtonInfoDelegate`
pub fn tags() {
    mc::chat("Generating tags.combined.txt ...");
    if !mc::own_world() {
        return mc::chat("This works best in single player game... Giving up!");
    }
    let short = |id: &Identifier| id.to_string().trim_start_matches("minecraft:").to_owned();
    let text = mc::host(|h| {
        let mut names = h.tags().item_tag_names()?;
        names.sort_by_key(order);
        let mut out = String::new();
        for name in names {
            let _ = writeln!(out, "#{}", short(&name));
            let tag = h.tags().key(&name)?;
            let mut items: Vec<_> = h.tags().items(tag)?.into_iter().filter_map(|i| Identifier::parse(&i.id(h)).ok()).collect();
            items.sort_by_key(order);
            for id in items {
                let _ = writeln!(out, "    {}", short(&id));
            }
        }
        Some(out)
    });
    if let Some(text) = text.flatten() {
        write("tags.combined.txt", &text);
    }
}
/// `Identifier.compareTo`: the path first
fn order(id: &Identifier) -> (String, String) {
    (id.path().to_owned(), id.namespace().to_owned())
}
pub fn export_hints(integrated: bool) {
    if integrated {
        mc::chat("Generating ModIntegrationExport.json");
    }
    hints::export(!integrated, config::DIFF_CALCULATOR_PRIORITY.bool());
}

type Spaces = Vec<(String, Vec<String>)>;
fn put(all: &mut Spaces, id: &Identifier) {
    let (space, path) = (id.namespace().to_owned(), id.path().to_owned());
    match all.iter_mut().find(|(s, _)| *s == space) {
        Some((_, paths)) => paths.push(path),
        None => all.push((space, vec![path])),
    }
}
#[derive(Default)]
struct Blocks {
    namespaces: Vec<String>,
    blocks: Spaces,
    items: Spaces,
    block_entities: Spaces,
    unknown: Spaces,
    multi: Vec<String>,
}
fn ids(registry: &str) -> Vec<Identifier> {
    mc::host(|h| h.registry_entries(registry)).flatten().unwrap_or_default()
}
/// `extractBlockInfo`
fn extract() -> Blocks {
    let [blocks, items, entities] = ["minecraft:block", "minecraft:item", "minecraft:block_entity_type"].map(ids);
    let mut out = Blocks::default();
    for id in ids("minecraft:menu").iter().filter(|i| i.namespace() != "minecraft") {
        if !out.namespaces.iter().any(|n| n == id.namespace()) {
            out.namespaces.push(id.namespace().to_owned());
        }
        let [in_blocks, in_items, in_entities] = [&blocks, &items, &entities].map(|all| all.contains(id));
        if in_blocks {
            put(&mut out.blocks, id);
        }
        if in_items && !in_blocks && !in_entities {
            put(&mut out.items, id);
        }
        if in_entities && !in_items && !in_blocks {
            put(&mut out.block_entities, id);
        }
        match [in_blocks, in_items, in_entities].iter().filter(|b| **b).count() {
            0 => put(&mut out.unknown, id),
            1 => {}
            _ => {
                let says = |b: bool, s: &'static str| if b { s } else { "" };
                let (block, item, entity) = (says(in_blocks, "block, "), says(in_items, "items, "), says(in_entities, "blockEntities"));
                out.multi.push(format!("{id}  ->  {block}{item}{entity}"));
            }
        }
    }
    out
}
fn listed(all: &Spaces) -> String {
    let mut out = String::new();
    for (space, paths) in all {
        let _ = write!(out, "\n# {space}\n");
        for path in paths {
            let _ = writeln!(out, "\t{space}:{path}");
        }
    }
    out
}
fn lines(all: &[String]) -> String {
    all.iter().map(|l| format!("{l}\n")).collect()
}
/// `GenerateTagsAsJson`
pub fn screens() {
    mc::chat("Generating...");
    let found = extract();
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut spaces: Spaces = Vec::new();
    for id in ids("minecraft:item") {
        put(&mut spaces, &id);
    }
    for (space, mut paths) in spaces.iter().cloned() {
        paths.sort();
        all.insert(space, paths);
    }
    for (space, paths) in &mut spaces {
        paths.clone_from(&all[space]);
    }
    let files = [
        ("items-with-screens.txt", "auto-screens/item-with-screens.txt", &found.items),
        ("blocks-with-screens.txt", "auto-screens/blocks-with-screens.txt", &found.blocks),
        ("blocks-entities-with-screens.txt", "auto-screens/blocks-entities-with-screens.txt", &found.block_entities),
        ("unknown-screens.txt", "auto-screens/unknown-screens.txt", &found.unknown),
        ("all-items.txt", "all-items.txt", &spaces),
    ];
    for (name, file, content) in files {
        mc::chat(&format!("Generating {name}"));
        write(file, &listed(content));
    }
    write("auto-screens/multi-screens.txt", &lines(&found.multi));
    write("auto-screens/namespaces.txt", &lines(&found.namespaces));
    write("auto-screens/script.txt", &lines(&commands(&found, false)));
}
/// `ModpackInputHandler`
pub fn arena() {
    mc::chat("Generating...");
    for line in commands(&extract(), true) {
        mc::host_mut(|h| h.send_chat(&line));
    }
}
/// `generateCommands`
fn commands(found: &Blocks, give: bool) -> Vec<String> {
    let longest = |all: &Spaces| all.iter().map(|(_, p)| p.len()).max().unwrap_or(0) as i64;
    let width = longest(&found.blocks).max(longest(&found.items)).max(longest(&found.block_entities)) * 2;
    let at = mc::player().and_then(|p| mc::host(|h| Some((p.entity().position(h)?, crate::native::own_name()?))).flatten());
    let Some((at, player)) = at else { return Vec::new() };
    let [px, py, pz] = at.map(|v| v as i64);
    const DARK: &str = "minecraft:black_stained_glass";
    const GLASS: &str = "minecraft:glass";
    fn fill(a: [i64; 3], b: [i64; 3], block: &str) -> String {
        format!("/fill {} {} {} {} {} {} {block}", a[0], a[1], a[2], b[0], b[1], b[2])
    }
    let row = |out: &mut Vec<String>, z: i64| {
        out.extend([
            fill([px - 4, py - 1, z], [px - 4, py + 1, z - 3], DARK),
            fill([px - 3, py - 1, z], [px - 1, py - 1, z - 3], GLASS),
            fill([px, py - 1, z], [px + width, py - 1, z - 3], "minecraft:smooth_stone"),
            fill([px + width, py - 1, z], [px + width + 2, py - 1, z - 3], GLASS),
            fill([px + width + 3, py - 1, z], [px + width + 3, py + 1, z - 3], DARK),
        ]);
    };
    let mut out = vec![
        format!("/tp {player} ~ ~ ~ 180 0"),
        fill([px - 3, py - 1, pz + 4], [px + width + 2, py - 1, pz], GLASS),
        fill([px - 4, py - 1, pz + 4], [px + width + 2, py + 1, pz + 4], DARK),
        fill([px - 4, py - 1, pz + 4], [px - 4, py + 1, pz - 1], DARK),
        fill([px + width + 3, py - 1, pz + 4], [px + width + 3, py + 1, pz - 1], DARK),
    ];
    row(&mut out, pz);
    let mut pos = 1;
    for (space, blocks) in &found.blocks {
        let z = pz - pos;
        out.push(format!(
            "/setblock {} {py} {z} minecraft:oak_sign[rotation=12,waterlogged=false]{{Text1:\"{{\\\"text\\\":\\\"{space}\\\"}}\"}} destroy",
            px - 2
        ));
        row(&mut out, z);
        for (i, block) in blocks.iter().enumerate() {
            out.push(format!("/setblock {} {py} {z} {space}:{block} destroy", px + 2 * i as i64));
        }
        pos += 4;
    }
    let z = pz - pos;
    out.extend([
        fill([px - 3, py - 1, z - 3], [px + width + 2, py - 1, z], GLASS),
        fill([px - 4, py - 1, z - 3], [px + width + 2, py + 1, z - 3], DARK),
        fill([px - 4, py - 1, z - 3], [px - 4, py + 1, z], DARK),
        fill([px + width + 3, py - 1, z - 3], [px + width + 3, py + 1, z], DARK),
    ]);
    if give {
        out.extend(found.items.iter().flat_map(|(space, paths)| paths.iter().map(move |p| format!("/give @a {space}:{p}"))));
    }
    out
}
