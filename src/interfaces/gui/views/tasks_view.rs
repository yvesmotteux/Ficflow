use chrono::Utc;
use egui::{Align, Layout, RichText, ScrollArea, Ui};

use super::super::format::relative_time;
use super::super::tasks::{ImportSource, TaskExecutor, TaskKind, TaskState, TaskStatus};
use super::super::theme;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskFilter {
    #[default]
    All,
    Running,
    Completed,
    Failed,
}

pub struct TasksViewState<'a> {
    pub executor: &'a TaskExecutor,
    pub filter: &'a mut TaskFilter,
}

pub fn draw(ui: &mut Ui, state: TasksViewState<'_>) {
    let TasksViewState { executor, filter } = state;
    let tasks = executor.snapshot();
    let (mut running, mut done, mut failed) = (0, 0, 0);
    for task in &tasks {
        match task.status {
            TaskStatus::Running | TaskStatus::NeedsConfirmation(_) => running += 1,
            TaskStatus::Done | TaskStatus::Cancelled => done += 1,
            TaskStatus::Failed(_) => failed += 1,
        }
    }

    ui.horizontal(|ui| {
        filter_tab(ui, filter, TaskFilter::All, "All", tasks.len());
        filter_tab(ui, filter, TaskFilter::Running, "Running", running);
        filter_tab(ui, filter, TaskFilter::Completed, "Completed", done);
        filter_tab(ui, filter, TaskFilter::Failed, "Failed", failed);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Clear completed").clicked() {
                executor.clear_completed();
            }
            if ui
                .add_enabled(failed > 0, egui::Button::new("Retry all"))
                .clicked()
            {
                executor.retry_all_failed();
            }
        });
    });
    ui.separator();

    let visible: Vec<&TaskState> = tasks
        .iter()
        .filter(|t| matches_filter(t, *filter))
        .collect();

    if visible.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new("No tasks to show.").italics().weak());
        return;
    }

    let now = Utc::now();
    ScrollArea::vertical()
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            for task in &visible {
                // Header row: kind, display, then age + status (and Retry on failed)
                // pinned to the right. Long status/error text used to grow leftward
                // and overlap the display text — error messages now live on the
                // line below where they can wrap freely.
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format_kind(&task.kind)).strong());
                    ui.separator();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(relative_time(task.started_at, now)).weak());
                        match &task.status {
                            TaskStatus::Running => {
                                if matches!(task.kind, TaskKind::Import { .. })
                                    && ui.button("Cancel").clicked()
                                {
                                    executor.cancel_import(task.id);
                                }
                                ui.spinner();
                                ui.label("Running");
                            }
                            TaskStatus::Cancelled => {
                                ui.label(RichText::new("Cancelled").weak());
                            }
                            TaskStatus::NeedsConfirmation(_)
                                if is_first_subscription_check(task) =>
                            {
                                if ui.button("Import all").clicked() {
                                    executor.confirm_import(task.id);
                                }
                                if ui.button("Only new works from now on").clicked() {
                                    executor.only_new_from_now(task.id);
                                }
                                ui.label(RichText::new("Waiting for you").color(warning(ui)));
                            }
                            TaskStatus::NeedsConfirmation(_) => {
                                if ui.button("Cancel").clicked() {
                                    executor.cancel_import(task.id);
                                }
                                if ui.button("Add anyway").clicked() {
                                    executor.confirm_import(task.id);
                                }
                                ui.label(RichText::new("Waiting for you").color(warning(ui)));
                            }
                            TaskStatus::Done => {
                                ui.label(RichText::new("Done").color(theme::pick(
                                    ui.visuals(),
                                    egui::Color32::from_rgb(120, 200, 120),
                                    egui::Color32::from_rgb(30, 130, 60),
                                )));
                            }
                            TaskStatus::Failed(_) => {
                                if ui.button("Retry").clicked() {
                                    executor.retry(task.id);
                                }
                                ui.label(RichText::new("Failed").color(theme::error(ui.visuals())));
                            }
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(&task.display).truncate().selectable(false));
                        });
                    });
                });
                // Second line, only for failed tasks: the actual error message,
                // wrapped to the panel width.
                let detail = match &task.status {
                    TaskStatus::Failed(msg) => Some((msg, theme::error(ui.visuals()))),
                    TaskStatus::NeedsConfirmation(msg) => Some((msg, warning(ui))),
                    _ => None,
                };
                if let Some((msg, color)) = detail {
                    ui.add(
                        egui::Label::new(RichText::new(msg).color(color))
                            .wrap()
                            .selectable(true),
                    );
                }
                ui.separator();
            }
        });
}

fn is_first_subscription_check(task: &TaskState) -> bool {
    matches!(
        task.kind,
        TaskKind::Import {
            source: ImportSource::Subscription { first: true, .. }
        }
    )
}

fn warning(ui: &Ui) -> egui::Color32 {
    theme::pick(
        ui.visuals(),
        egui::Color32::from_rgb(230, 180, 80),
        egui::Color32::from_rgb(170, 110, 0),
    )
}

fn filter_tab(
    ui: &mut Ui,
    current: &mut TaskFilter,
    target: TaskFilter,
    label: &str,
    count: usize,
) {
    let label = format!("{} ({})", label, count);
    if ui.selectable_label(*current == target, label).clicked() {
        *current = target;
    }
}

fn matches_filter(task: &TaskState, filter: TaskFilter) -> bool {
    match filter {
        TaskFilter::All => true,
        TaskFilter::Running => matches!(
            task.status,
            TaskStatus::Running | TaskStatus::NeedsConfirmation(_)
        ),
        TaskFilter::Completed => matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled),
        TaskFilter::Failed => matches!(task.status, TaskStatus::Failed(_)),
    }
}

fn format_kind(kind: &TaskKind) -> &'static str {
    match kind {
        TaskKind::Add { .. } => "Add",
        TaskKind::Import { .. } => "Import",
        TaskKind::Refresh { .. } => "Refresh",
        TaskKind::RefreshSeries { .. } => "Refresh series",
        TaskKind::BackgroundCheck => "Update check",
        TaskKind::EpubBackup { .. } => "EPUB backup",
    }
}
