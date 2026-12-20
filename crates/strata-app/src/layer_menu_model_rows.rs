//! Row builders and submenu helpers split out of `layer_menu_model.rs` (`MainWindowContextMenus.cpp`).

use crate::layer_menu_label::field_title;
use crate::layer_menu_model::{LayerMenuInput, MenuEntry, MenuRow};

pub(super) fn row(id: &'static str, text: impl Into<String>, reason: &str, help: &str) -> MenuRow {
    let enabled = reason.is_empty();
    MenuRow {
        id,
        text: text.into(),
        enabled,
        tooltip: if enabled { help } else { reason }.to_owned(),
        checked: None,
        value: String::new(),
        submenu: None,
    }
}

pub(super) fn checkable(mut r: MenuRow, on: bool, value: impl Into<String>) -> MenuRow {
    r.checked = Some(on);
    r.value = value.into();
    r
}

pub(super) fn submenu(
    id: &'static str,
    text: &str,
    reason: &str,
    help: &str,
    items: Vec<MenuEntry>,
) -> MenuRow {
    let mut r = row(id, text, reason, help);
    r.submenu = Some(items);
    r
}

/// Qt QMenu(separatorsCollapsible) — collapses duplicate and leading/trailing separators.
pub(crate) fn collapse_separators(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = Vec::new();
    for e in entries {
        match e {
            MenuEntry::Separator if out.is_empty() || matches!(out.last(), Some(MenuEntry::Separator)) => {}
            MenuEntry::Row(mut r) => {
                r.submenu = r.submenu.map(collapse_separators);
                out.push(MenuEntry::Row(r));
            }
            sep => out.push(sep),
        }
    }
    while matches!(out.last(), Some(MenuEntry::Separator)) {
        out.pop();
    }
    out
}

/// 「표시할 항목」 — groups by 10 when > 10 fields and nests every 90 under 「다음 항목…」(:311-325).
pub(super) fn field_rows(m: &LayerMenuInput) -> Vec<MenuEntry> {
    let n = m.fields.len();
    let value = |f: &String| {
        MenuEntry::Row(checkable(
            row("layer.labelFieldValue", field_title(f), "", ""),
            *f == m.current_label_field,
            f.clone(),
        ))
    };
    if n <= 10 {
        return m.fields.iter().map(value).collect();
    }
    let groups: Vec<MenuEntry> = m
        .fields
        .chunks(10)
        .enumerate()
        .map(|(g, chunk)| {
            MenuEntry::Row(submenu(
                "layer.labelFields",
                &format!("항목 {}–{}", g * 10 + 1, (g * 10 + 10).min(n)),
                "",
                "",
                chunk.iter().map(value).collect(),
            ))
        })
        .collect();
    let mut pages = groups.chunks(9).rev();
    let mut tail: Option<Vec<MenuEntry>> = None;
    for page in pages.by_ref() {
        let mut items = page.to_vec();
        if let Some(rest) = tail.take() {
            items.push(MenuEntry::Row(submenu("layer.labelFieldsNext", "다음 항목…", "", "", rest)));
        }
        tail = Some(items);
    }
    tail.unwrap_or_default()
}

/// 「라벨·명칭 속성」 ▸ (`MainWindowContextMenus.cpp:288-345`).
pub(super) fn label_menu(m: &LayerMenuInput) -> MenuRow {
    if !m.vector {
        return submenu(
            "layer.labels",
            "라벨·명칭 속성",
            "영상에 포함된 글자는 별도로 크기를 바꿀 수 없습니다.",
            "",
            Vec::new(),
        );
    }
    let labelable = m.valid && m.label.supported;
    let reason = if labelable { "" } else { "표시할 이름이나 번호 항목이 없습니다." };
    let on = m.labels_visible;
    let mut items = vec![MenuEntry::Row(row(
        "layer.labelsVisible",
        format!("{} {}", m.label.caption, if on { "숨기기" } else { "보이기" }),
        reason,
        "",
    ))];
    let mut fields = submenu("layer.labelField", "표시할 항목", "", "", field_rows(m));
    fields.enabled = m.label.field_editable;
    items.push(MenuEntry::Row(fields));
    if m.label.area_editable {
        items.push(MenuEntry::Row(checkable(
            row("layer.labelArea", "면적(㎡) 함께 표시", reason, ""),
            m.show_area,
            "",
        )));
    }
    let sizes = [3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 12.0, 14.0]
        .iter()
        .map(|s: &f64| {
            MenuEntry::Row(checkable(
                row("layer.labelSizeValue", format!("{s} pt"), reason, ""),
                (s - m.label_size_pt).abs() < 1e-9,
                s.to_string(),
            ))
        })
        .collect();
    let mut size_menu = submenu("layer.labelSize", "글자 크기", "", "", sizes);
    size_menu.enabled = m.has_labeling;
    items.push(MenuEntry::Row(size_menu));
    submenu("layer.labels", "라벨·명칭 속성", reason, "", items)
}

/// Non-layer rows (blank space or group header, `MainWindowContextMenus.cpp:195-213`).
pub(crate) fn blank_menu_entries(removable: bool, group: bool) -> Vec<MenuEntry> {
    let mut out = Vec::new();
    if removable || group {
        let help = if group {
            "이 묶음과 안의 레이어를 목록과 지도에서 뺍니다. 원본 파일은 보존하며 Ctrl+Z로 복원할 수 있습니다."
        } else {
            "목록에서 제거합니다. 원본 파일은 보존하며 Ctrl+Z로 복원할 수 있습니다."
        };
        out.push(MenuEntry::Row(row("layer.remove", "레이어 삭제", "", help)));
    }
    out.push(MenuEntry::Row(row("layer.import", "참고 자료 불러오기…", "", "")));
    out
}
