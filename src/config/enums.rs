//! `ConfigEnums.kt` and `MergePriority`: the names in the file, and the key of the text shown.

pub struct Names {
    /// The language key without the value; none: the name itself is shown
    pub lang: Option<&'static str>,
    pub names: &'static [&'static str],
}
macro_rules! names {
    ($($id:ident = $lang:expr, [$($n:literal),*];)*) => { $(pub static $id: Names = Names { lang: $lang, names: &[$($n),*] };)* };
}
names! {
    SORTINGMETHOD = Some("sorting_method"), ["DEFAULT", "ITEM_NAME", "ITEM_ID", "RAW_ID", "ACCUMULATED_COUNT_DESCENDING", "ACCUMULATED_COUNT_ASCENDING", "CUSTOM"];
    SORTINGMETHODINDIVIDUAL = Some("sorting_method"), ["GLOBAL", "DEFAULT", "ITEM_NAME", "ITEM_ID", "RAW_ID", "CUSTOM"];
    POSTACTION = Some("post_action"), ["NONE", "GROUP_IN_ROWS", "GROUP_IN_COLUMNS", "DISTRIBUTE_EVENLY", "SHUFFLE", "FILL_ONE", "REVERSE"];
    TOOLREPLACEVISUALNOTIFICATION = Some("tool_replace_visual_notification"), ["SUBTITLE", "HOTBAR", "CHAT"];
    THRESHOLDUNIT = Some("threshold_unit"), ["ABSOLUTE", "PERCENTAGE"];
    CONTINUOUSCRAFTINGCHECKBOXVALUE = Some("continuous_crafting_checkbox_value"), ["REMEMBER", "CHECKED", "UNCHECKED"];
    SWITCHTYPE = Some("switch_type"), ["TOGGLE", "HOLD"];
    DIFFCALCULATORTYPE = None, ["SIMPLE", "SCORE_BASED_SINGLE", "SCORE_BASED_DUAL"];
    AUTOREFILLNBTMATCHTYPE = Some("auto_refill_nbt_match_type"), ["EXACT", "CAN_HAVE_EXTRA"];
    CREATIVEMENUSORTORDER = Some("creative_menu_sort_order"), ["SEARCH_TAB", "CATEGORY_PRIORITY_LIST"];
    MERGEPRIORITY = Some("merge_priority"), ["INTERNAL", "EXTERNAL"];
}
impl Names {
    /// The language key of a value (`inventoryprofiles.enum.<enum>.<value>`)
    pub fn key(&self, value: usize) -> Option<String> {
        self.lang.map(|l| format!("inventoryprofiles.enum.{l}.{}", self.names[value].to_lowercase()))
    }
}
