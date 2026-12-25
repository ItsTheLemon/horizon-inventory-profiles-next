<img src="icon.png" width="96" align="right" alt="">

# Inventory Profiles Next for Horizon

**Sorts and moves items, locks slots and refills your hand when something runs out or breaks.**

A port of the Fabric mod [Inventory Profiles Next](https://modrinth.com/mod/inventory-profiles-next) by **blackd and jsnimda** to [Horizon](https://playhorizon.dev), the Rust rewrite of Minecraft: Java Edition.

**This is a 1:1 port, not a lookalike.** It is translated from the original mod's own source code, not a new mod inspired by it. The goal is that you get the same mod people play on Fabric: the same features, the same screens and the same settings. Anything that still differs is listed under [Differences from the Fabric mod](#differences-from-the-fabric-mod).

![One key sorts the chest](screenshots/sort.gif)

## Download

| Minecraft | Made for | Release | File |
| --- | --- | --- | --- |
| **26.4.1** | Horizon Nightly 2026-12-25 (`0342a42`) | [2.3.8-h2](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/releases/tag/v2.3.8-h2) | [inventoryprofilesnext-2.3.8-h2.hmod](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/releases/download/v2.3.8-h2/inventoryprofilesnext-2.3.8-h2.hmod) |
| **26.4.1** | Horizon Nightly 2026-12-24 (`ee172b7`) | [2.3.8-h1](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/releases/tag/v2.3.8-h1) | [inventoryprofilesnext-2.3.8-h1.hmod](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/releases/download/v2.3.8-h1/inventoryprofilesnext-2.3.8-h1.hmod) |
| **26.3** | Horizon Nightly 2026-12-20 (`c666da0`) | [2.3.8-26.3-h1](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/releases/tag/v2.3.8-26.3-h1) | [inventoryprofilesnext-2.3.8-26.3-h1.hmod](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/releases/download/v2.3.8-26.3-h1/inventoryprofilesnext-2.3.8-26.3-h1.hmod) |

Pick the file for the Horizon build you play on. Each file works only on the build it names.

**About the 26.3 file:** Horizon's launcher builds native mods only for the newest Nightlies, which are all Minecraft 26.4.1 (checked on 24 December 2026). The 26.3 file is for people who run their own developer build of Nightly 2026-12-20. With the normal launcher, take the 26.4.1 file.

## About

Sorting chests by hand takes a long time. A pickaxe breaks in the middle of mining. You shift click the wrong item out of your hotbar.

Inventory Profiles Next handles these chores. Press R to sort what is under your mouse. Scroll to move items. Lock the slots you never want touched. If you turn on auto refill, a new stack or tool is put in your hand when one runs out or is about to break.

## Features

- **Sorting.** Press R or click the sort buttons. Sort normally, in columns or in rows, by name, id or amount, or with your own rule files.
- **Moving and throwing.** Move all matching items between inventory and chest, or throw them out. Scroll the mouse wheel to move single items or stacks. Hold Shift and left click to swipe items across.
- **Locked slots.** Hold Left Alt and click a slot to lock it. Locked slots are left alone by sorting, moving and throwing.
- **Auto refill.** When your stack is used up, a tool is near breaking, armor is near breaking or food runs out, a replacement moves into place. It starts off.
- **Profiles.** Save sets of gear and switch between them with a key or the bar in the inventory.
- **Villager trading.** Bookmark trades, then run all bookmarked trades with one key.
- **Crafting helpers.** A checkbox keeps the crafting grid filled while you craft. Also works with the stonecutter and anvil bulk renaming.
- **Move the buttons.** An editor lets you place every button where you want it.
- **Your Fabric files.** Settings, profiles, locked slots and bookmarks in `config/inventoryprofilesnext/` are read and written.

## Getting started

1. Install the mod and join a world.
2. Open your inventory or a chest.
3. Point at it and press **R** to sort.
4. Hold **Left Alt** and click a slot to lock it.
5. Press **R + C** to open all settings. Turn on **Enable Auto Refill** there if you want it.

## Screenshots

Taken in game with this port, on Minecraft 26.4.1.

![The same chest before and after pressing R](screenshots/before-after.jpg)
*The same chest before and after pressing R*

![The settings screen](screenshots/config.jpg)
*The settings screen*

## Keys

| Action | Default | What it does |
| --- | --- | --- |
| Sort Inventory | `R` | Sorts the part under the mouse. |
| Move All Items | `R + T` | Moves matching items to the other side. |
| Throw All Items | `R + M` | Throws matching items out. |
| Scroll Items From Player to Chest | `Mouse wheel up` | Moves items with the wheel. |
| Scroll Items From Chest to Player | `Mouse wheel down` | Moves them back. |
| Open Config Menu | `R + C` | Opens the settings. |
| Show GUI overlay Config | `R + G` | Lets you move the buttons. |
| Toggle Auto Refill for the Active Hotbar Slot | `Left Ctrl + R` | Turns refill off or on for one slot. |
| Add Global Bookmark | `B` | Bookmarks a villager trade. |
| Do Global Trades | `T` | Runs the bookmarked trades. |
| Select and Apply Next Profile | `R + Z` | Switches to the next profile. |
| Save the current state as "Saved" Profile | `R + P` | Saves your current gear. |

## Settings

<details>
<summary><b>Features</b> (7)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| Enable Item Sorting and Moving | On | Sorting, moving and throwing. |
| Enable Locked Slots | On | Slot locking. |
| Enable Auto Refill | Off | Replaces used up or nearly broken items. |
| Enable Equipment Profiles Support | On | Profiles. |
| Enable Villager Trading | On | Trade bookmarks. |
| Enable Item Scrolling | On | Move items with the wheel. |
| Enable Items Highlight | On | Highlights items like the one under your mouse. |

</details>

<details>
<summary><b>Sorting and moving</b> (6)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| Sort Order | Default | Or by name, item id, amount or a custom rule. |
| Restock Hotbar When Sorting | Off | Fills hotbar stacks while sorting. |
| Sort Under the Cursor | Yes | Sorts the side your mouse is on. |
| Always Move All | No | Move All takes everything, not only matching items. |
| Add Interval Between Clicks | Off | Slows down the clicks, for servers that need it. |
| Interval Between Clicks (in Milliseconds) | 10 | Used when the interval is on. |

</details>

<details>
<summary><b>Auto Refill</b> (6)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| Refill Armor Before It Breaks | On | Swaps in other armor. |
| Replace Tools Before They Break | On | Swaps in another tool. |
| Damage Threshold | 10 | How little durability is left when the swap happens. |
| Don't Replace Loyalty Gear | Yes | Leaves loyalty tridents alone. |
| Refill with smallest available stack | No | Uses small stacks first. |
| Use Items From Locked Slots | Yes | Locked slots can supply refills. |

</details>

<details>
<summary><b>Lock Slots and Tweaks</b> (4)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| Disable Shift+Click and Ctrl+Q and Q | Yes | Protects locked slots from these. |
| Enable Picking Items into Empty Locked Slots | Off | Lets pickups land in empty locked slots. |
| Enable Swipe Moving Items From the Container | On | Shift and left drag. |
| Prevent Dropping the Held Item | Off | Closing a screen does not drop the item on your mouse. |

</details>

<details>
<summary><b>GUI (all other options are in the R + C screen)</b> (2)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| Show Continuous Crafting Checkbox | On | The checkbox in crafting screens. Its saved state starts ticked. |
| Enable Inventory Buttons | On | The sort and move buttons. |

</details>

## Differences from the Fabric mod

- A used totem of undying is only replaced in singleplayer, not on servers. Horizon's mod registry requires this.
- *Enable Auto Refill* and the continuous crafting checkbox start off, because some servers don't allow them. In the Fabric mod they start on.
- *Enable Update Checks* is in the settings but does nothing. The mod does not contact the author's server.
- The three debug screens and libIPN's demo screen are left out. There are no Controlify snap points.
- In your own singleplayer world, items returned from a closing crafting grid can land in an empty locked slot.

## Multiplayer

It moves items for you, and some servers don't allow that. Refilling your hand starts off. Some servers may not allow some of these features, and an anticheat may flag them. Check the server's rules before you use it there.

## Questions

**Is anything moved without me pressing a key?**  
Not at first. Auto refill and the continuous crafting checkbox start off. Once you turn them on, they move items for you.

**Can I use it on servers?**  
It works from your side by clicking slots for you. Some servers do not allow that. Check their rules, and add an interval between clicks if moves go wrong.

## Install

1. Download the file for your Horizon build from the table at the top.
2. Put it in the `horizon-native-mods` folder of your instance and turn it on in the Horizon launcher.
3. Start the game. The launcher builds the mod and asks you to allow native code. Native mods run with your user rights, so only allow ones you trust. All the source is here to read.

**Build it yourself:** `horizon-launcher native-build path/to/horizon-inventory-profiles-next`. The `main` branch is for Minecraft 26.4.1, and the [`mc-26.3`](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/tree/mc-26.3) branch is for 26.3.

## Credits

The idea, the design and the original code of Inventory Profiles Next belong to **blackd and jsnimda**. They don't make, endorse or support this port, so please report its problems [here](https://github.com/ItsTheLemon/horizon-inventory-profiles-next/issues) and not to them.

- Original mod: [Modrinth](https://modrinth.com/mod/inventory-profiles-next), [source code](https://codeberg.org/Inventory-Profiles-Next-Mod/IPN), AGPL-3.0
- libIPN: by blackd and jsnimda, [AGPL-3.0](https://codeberg.org/Inventory-Profiles-Next-Mod/libIPN), ported along with it
- Horizon port: [ItsTheLemon](https://github.com/ItsTheLemon), written with the help of AI (Claude)

## Licence

AGPL-3.0, the same as the original: [LICENSE](LICENSE). Bundled libraries keep their own: [LICENSE-libipn](LICENSE-libipn). The icon is cut from a screenshot of this port and isn't the original's logo.

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
