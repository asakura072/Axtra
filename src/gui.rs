pub(crate) fn component_kind(name: &str) -> bool {
    matches!(name,
        "window" | "dialog" | "label" | "button" | "textbox" | "textarea" |
        "checkbox" | "radio" | "combobox" | "panel" | "group" | "list" |
        "slider" | "progressbar" | "separator" | "canvas")
}
