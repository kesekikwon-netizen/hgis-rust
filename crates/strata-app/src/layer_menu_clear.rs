//! 「그린 도형 모두 지우기…」 layer context menu action (`layer.clear`).
//! Mirrors `target/cpp-ref/src/app/MainWindowEditing.cpp:1479-1515` (`clearDrawnFeaturesOfCurrentLayer`):
//! always confirms via modal prompt (never silent delete), deletes all features in that single domain
//! layer as one `Ctrl+Z` undo step, and marks `is_dirty = true`.

use eframe::egui::{self, RichText};
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;

use super::ui_state::{with_ui_state, ClearAskState};

/// Requests clearing all drawn features of `key`; opens confirmation modal instead of deleting immediately.
pub(crate) fn request_clear_layer(app: &mut StrataAppState, key: &str) {
    let entry = app.left_layers.entries.iter().find(|e| e.layer_key == key).cloned();
    let is_own_domain = entry
        .as_ref()
        .is_some_and(|e| e.group == LegendGroup::SurveyData && !e.read_only)
        && app.survey_path.is_some()
        && app.survey_tables.iter().any(|t| t.table == key);
    if !is_own_domain {
        app.show_status_message("현재 조사에서 직접 그린 레이어만 도형을 비울 수 있습니다");
        return;
    }
    let Some(entry) = entry else { return };
    let count = app
        .survey_tables
        .iter()
        .find(|t| t.table == key)
        .map_or(0, |t| t.layer.features.len());
    if count == 0 {
        app.show_status_message(format!("{}에 지울 도형이 없습니다", entry.label_ko));
        return;
    }
    with_ui_state(app, |st| {
        st.clear_ask = Some(ClearAskState {
            layer_key: key.to_owned(),
            layer_name: entry.label_ko,
            count,
        });
    });
}

/// Executes the confirmed clear of the single target layer as one `Ctrl+Z` undo step.
pub(crate) fn confirm_clear_layer(app: &mut StrataAppState) {
    let Some(ask) = with_ui_state(app, |st| st.clear_ask.take()) else {
        return;
    };
    let Some(table) = app.survey_tables.iter_mut().find(|t| t.table == ask.layer_key) else {
        return;
    };
    let ids: Vec<i64> = table.layer.features.iter().map(|f| f.fid).collect();
    if ids.is_empty() {
        app.show_status_message(format!("{}에 지울 도형이 없습니다", ask.layer_name));
        return;
    }
    if table.layer.change_add_delete(&[], Vec::new(), &ids).is_none() {
        app.show_status_message(format!("{}: 도형을 지우지 못했습니다.", ask.layer_name));
        return;
    }
    let deleted = ids.len();
    app.redo_tables.clear();
    app.undo_tables.push(UndoStep::Table(ask.layer_key.clone()));
    app.is_dirty = true;
    if app
        .home_map
        .selected_shape
        .as_ref()
        .is_some_and(|(t, _)| *t == ask.layer_key)
    {
        app.home_map.selected_shape = None;
        app.home_map.active_vertex = None;
    }
    app.home_map
        .also_selected
        .retain(|(t, _)| *t != ask.layer_key);
    app.after_layer_edit(&ask.layer_key);
    app.show_status_message(format!(
        "도형 {deleted}개를 지웠습니다. Ctrl+Z로 복원할 수 있습니다."
    ));
}

/// Cancels a pending clear confirmation without modifying any feature.
pub(crate) fn cancel_clear_layer(app: &mut StrataAppState) {
    with_ui_state(app, |st| {
        st.clear_ask = None;
    });
}

/// Renders the confirmation prompt modal for `layer.clear`.
pub(crate) fn render_clear_ask(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(ask) = with_ui_state(app, |st| st.clear_ask.clone()) else {
        return;
    };
    let (mut yes, mut no) = (false, false);
    // target/cpp-ref/src/app/MainWindowEditing.cpp:1491-1497: modal question blocks underlying workspace.
    egui::Modal::new(egui::Id::unique("ka_layer_clear_ask")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.0).min(420.0));
        ui.label(RichText::new("그린 도형 삭제").size(14.0).strong());
        ui.add_space(4.0);
        ui.label(format!(
            "{}의 도형 {}개를 지웁니다. Ctrl+Z로 복원할 수 있습니다.\n계속할까요?",
            ask.layer_name, ask.count
        ));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            yes = ui.button("예").clicked();
            no = ui.button("아니요").clicked();
        });
    });
    no |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if yes {
        confirm_clear_layer(app);
    } else if no {
        cancel_clear_layer(app);
    }
}

#[cfg(test)]
pub(crate) fn clear_ask_state_for_test(app: &StrataAppState) -> Option<ClearAskState> {
    with_ui_state(app, |st| st.clear_ask.clone())
}
