//! The mod's settings.
pub mod enums;
pub mod keys;
pub mod options;
pub mod table;
pub use table::*;

use crate::json;

fn file() -> std::path::PathBuf {
    crate::loader::folder().join("inventoryprofiles.json")
}
/// `ConfigSaveLoadManager.load`
pub fn load_file() {
    let file = file();
    let Ok(text) = std::fs::read_to_string(&file) else { return };
    match json::Json::parse(&text) {
        Ok(json) => options::load(&json),
        Err(e) => crate::log::error(format_args!("Failed to parse config file {} as JSON: {e:?}", file.display())),
    }
}
/// `ConfigSaveLoadManager.save`
pub fn save_file() {
    let file = file();
    let _ = std::fs::create_dir_all(crate::loader::folder());
    if let Err(e) = std::fs::write(&file, options::save().pretty("    ")) {
        crate::log::error(format_args!("I/O error while writing config file {}: {e}", file.display()));
    }
}
