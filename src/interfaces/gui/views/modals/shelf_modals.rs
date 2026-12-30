use egui::{
    Align, Align2, ComboBox, Context, Id, Key, Order, Popup, Response, RichText, ScrollArea,
};

use super::{ModalOutcome, action_row, modal_window, show_modal, show_modal_in};

use crate::domain::fanfiction::ReadingStatus;
use crate::domain::shelf::{AutoShelfCriteria, Clause, ClauseLogic, Shelf, ShelfKind};
use crate::interfaces::gui::auto_shelf::{DistinctValues, ShelfOption};
use crate::interfaces::gui::format::format_status;
use crate::interfaces::gui::theme;
use crate::interfaces::gui::widgets::autocomplete_input;

/// Which field a query-builder clause row matches against. Distinct
/// from `domain::shelf::Clause` — this is the UI's picker state, only
/// converted into a `Clause` (with its value parsed/typed) on submit.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ClauseFieldKind {
    #[default]
    Tag,
    Fandom,
    Relationship,
    Character,
    Author,
    Status,
    Shelf,
}

impl ClauseFieldKind {
    pub const ALL: [ClauseFieldKind; 7] = [
        ClauseFieldKind::Tag,
        ClauseFieldKind::Fandom,
        ClauseFieldKind::Relationship,
        ClauseFieldKind::Character,
        ClauseFieldKind::Author,
        ClauseFieldKind::Status,
        ClauseFieldKind::Shelf,
    ];

    fn label(&self) -> &'static str {
        match self {
            ClauseFieldKind::Tag => "Tag",
            ClauseFieldKind::Fandom => "Fandom",
            ClauseFieldKind::Relationship => "Relationship",
            ClauseFieldKind::Character => "Character",
            ClauseFieldKind::Author => "Author",
            ClauseFieldKind::Status => "Status",
            ClauseFieldKind::Shelf => "Shelf",
        }
    }

    fn offers_name_match(&self) -> bool {
        matches!(self, ClauseFieldKind::Fandom | ClauseFieldKind::Character)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum NameMatch {
    #[default]
    Contains,
    Exact,
}

impl NameMatch {
    fn label(&self) -> &'static str {
        match self {
            NameMatch::Contains => "contains",
            NameMatch::Exact => "is exactly",
        }
    }
}

pub struct ClauseRow {
    pub field: ClauseFieldKind,
    pub name_match: NameMatch,
    pub value: String,
    pub status: ReadingStatus,
    pub shelf_id: Option<u64>,
}

impl ClauseRow {
    fn new(field: ClauseFieldKind, value: String) -> Self {
        Self {
            field,
            name_match: NameMatch::default(),
            value,
            status: ReadingStatus::PlanToRead,
            shelf_id: None,
        }
    }

    fn empty() -> Self {
        Self::new(ClauseFieldKind::default(), String::new())
    }

    fn exact(field: ClauseFieldKind, value: String) -> Self {
        Self {
            name_match: NameMatch::Exact,
            ..Self::new(field, value)
        }
    }

    fn to_clause(&self) -> Option<Clause> {
        let value = self.value.trim();
        let text = |make: fn(String) -> Clause| (!value.is_empty()).then(|| make(value.into()));
        match self.field {
            ClauseFieldKind::Status => Some(Clause::Status(self.status)),
            ClauseFieldKind::Shelf => self.shelf_id.map(Clause::Shelf),
            ClauseFieldKind::Tag => text(Clause::Tag),
            ClauseFieldKind::Fandom => text(match self.name_match {
                NameMatch::Contains => Clause::Fandom,
                NameMatch::Exact => Clause::FandomExact,
            }),
            ClauseFieldKind::Relationship => text(Clause::Relationship),
            ClauseFieldKind::Character => text(match self.name_match {
                NameMatch::Contains => Clause::Character,
                NameMatch::Exact => Clause::CharacterExact,
            }),
            ClauseFieldKind::Author => text(Clause::Author),
        }
    }

    fn from_clause(clause: &Clause) -> Self {
        match clause {
            Clause::Tag(v) => Self::new(ClauseFieldKind::Tag, v.clone()),
            Clause::Fandom(v) => Self::new(ClauseFieldKind::Fandom, v.clone()),
            Clause::FandomExact(v) => Self::exact(ClauseFieldKind::Fandom, v.clone()),
            Clause::Relationship(v) => Self::new(ClauseFieldKind::Relationship, v.clone()),
            Clause::Character(v) => Self::new(ClauseFieldKind::Character, v.clone()),
            Clause::CharacterExact(v) => Self::exact(ClauseFieldKind::Character, v.clone()),
            Clause::Author(v) => Self::new(ClauseFieldKind::Author, v.clone()),
            Clause::Status(status) => {
                let mut row = Self::new(ClauseFieldKind::Status, String::new());
                row.status = *status;
                row
            }
            Clause::Shelf(id) => {
                let mut row = Self::new(ClauseFieldKind::Shelf, String::new());
                row.shelf_id = Some(*id);
                row
            }
        }
    }
}

const FORM_WIDTH: f32 = 540.0;
const FORM_MARGIN: f32 = 24.0;
const ONE_LINE_RULE_WIDTH: f32 = 380.0;
const REMOVE_BUTTON_WIDTH: f32 = 28.0;
const SCROLL_BAR_WIDTH: f32 = 10.0;

fn draw_caught_names(ui: &mut egui::Ui, clause: &Clause, known_names: &[String]) {
    const SHOWN: usize = 3;
    let caught: Vec<&str> = known_names
        .iter()
        .map(String::as_str)
        .filter(|name| clause.catches_name(name))
        .collect();
    if caught.is_empty() {
        ui.label(RichText::new("Catches no name in your library yet").weak());
        return;
    }
    let mut text = format!(
        "Catches {} {} in your library: {}",
        caught.len(),
        if caught.len() == 1 { "name" } else { "names" },
        caught[..caught.len().min(SHOWN)].join(", ")
    );
    if caught.len() > SHOWN {
        text.push_str(&format!(" +{} more", caught.len() - SHOWN));
    }
    let label = ui.label(RichText::new(text).weak());
    if caught.len() > SHOWN {
        label.on_hover_text(caught.join("\n"));
    }
}

fn draw_shelf_picker(ui: &mut egui::Ui, shelf_id: &mut Option<u64>, shelf_options: &[ShelfOption]) {
    let selected_text = match shelf_id {
        None => "Choose a shelf",
        Some(id) => shelf_options
            .iter()
            .find(|option| option.id == *id)
            .map_or("Deleted shelf", |option| &option.label),
    };
    ComboBox::from_id_salt("auto-shelf-source")
        .selected_text(selected_text)
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, |ui| {
            let mut choices = shelf_options.iter().filter(|o| !o.would_loop).peekable();
            if choices.peek().is_none() {
                ui.label(RichText::new("No other shelf to choose").weak());
            }
            for option in choices {
                ui.selectable_value(shelf_id, Some(option.id), &option.label);
            }
        });
}

fn draw_shelf_preview(ui: &mut egui::Ui, shelf_id: u64, shelf_options: &[ShelfOption]) {
    let problem = match shelf_options.iter().find(|option| option.id == shelf_id) {
        None => "This shelf was deleted, so this rule matches nothing",
        Some(option) if option.would_loop => {
            "This shelf is based on the one you are editing, so this rule matches nothing"
        }
        Some(option) => {
            let noun = if option.fic_count == 1 {
                "fanfiction"
            } else {
                "fanfictions"
            };
            let text = format!("{} {noun} in this shelf", option.fic_count);
            ui.label(RichText::new(text).weak());
            return;
        }
    };
    ui.colored_label(theme::error(ui.visuals()), problem);
}

fn draw_rule_value(
    ui: &mut egui::Ui,
    row: &mut ClauseRow,
    distinct_values: &DistinctValues,
    shelf_options: &[ShelfOption],
) -> Option<Response> {
    let options = match row.field {
        ClauseFieldKind::Status => {
            ComboBox::from_id_salt("auto-shelf-status")
                .selected_text(format_status(&row.status))
                .show_ui(ui, |ui| {
                    for status in ReadingStatus::ALL {
                        ui.selectable_value(&mut row.status, status, format_status(&status));
                    }
                });
            return None;
        }
        ClauseFieldKind::Shelf => {
            draw_shelf_picker(ui, &mut row.shelf_id, shelf_options);
            return None;
        }
        ClauseFieldKind::Tag => &distinct_values.tags,
        ClauseFieldKind::Fandom => &distinct_values.fandoms,
        ClauseFieldKind::Relationship => &distinct_values.relationships,
        ClauseFieldKind::Character => &distinct_values.characters,
        ClauseFieldKind::Author => &distinct_values.authors,
    };
    Some(autocomplete_input::draw(
        ui,
        "auto-shelf-value",
        &mut row.value,
        options,
    ))
}

struct DrawnRule {
    value: Option<Response>,
    removed: bool,
}

fn draw_rule(
    ui: &mut egui::Ui,
    row: &mut ClauseRow,
    distinct_values: &DistinctValues,
    shelf_options: &[ShelfOption],
) -> DrawnRule {
    let one_line = ui.available_width() >= ONE_LINE_RULE_WIDTH;
    let mut value = None;
    let removed = ui
        .horizontal(|ui| {
            ComboBox::from_id_salt("auto-shelf-field")
                .selected_text(row.field.label())
                .show_ui(ui, |ui| {
                    for field in ClauseFieldKind::ALL {
                        ui.selectable_value(&mut row.field, field, field.label());
                    }
                });
            if row.field.offers_name_match() {
                ComboBox::from_id_salt("auto-shelf-name-match")
                    .selected_text(row.name_match.label())
                    .show_ui(ui, |ui| {
                        for name_match in [NameMatch::Contains, NameMatch::Exact] {
                            ui.selectable_value(
                                &mut row.name_match,
                                name_match,
                                name_match.label(),
                            );
                        }
                    });
            }
            if one_line {
                let width =
                    ui.available_width() - REMOVE_BUTTON_WIDTH - ui.spacing().item_spacing.x;
                value = ui
                    .scope(|ui| {
                        ui.set_width(width);
                        draw_rule_value(ui, row, distinct_values, shelf_options)
                    })
                    .inner;
            }
            let size = egui::vec2(REMOVE_BUTTON_WIDTH, 0.0);
            ui.add(egui::Button::new("\u{2715}").min_size(size))
                .on_hover_text("Remove this rule")
                .clicked()
        })
        .inner;
    if !one_line {
        value = draw_rule_value(ui, row, distinct_values, shelf_options);
    }

    let known_names = match row.field {
        ClauseFieldKind::Fandom => Some(&distinct_values.fandoms),
        ClauseFieldKind::Character => Some(&distinct_values.characters),
        _ => None,
    };
    if let Some(known_names) = known_names
        && let Some(clause) = row.to_clause()
    {
        draw_caught_names(ui, &clause, known_names);
    }
    if row.field == ClauseFieldKind::Shelf
        && let Some(shelf_id) = row.shelf_id
    {
        draw_shelf_preview(ui, shelf_id, shelf_options);
    }
    DrawnRule { value, removed }
}

fn draw_rules(
    ui: &mut egui::Ui,
    state: &mut ShelfFormState,
    distinct_values: &DistinctValues,
    shelf_options: &[ShelfOption],
) -> Vec<Response> {
    ui.horizontal(|ui| {
        ui.label("Match");
        ComboBox::from_id_salt("auto-shelf-logic")
            .selected_text(match state.logic {
                ClauseLogic::And => "ALL of",
                ClauseLogic::Or => "ANY of",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.logic, ClauseLogic::And, "ALL of");
                ui.selectable_value(&mut state.logic, ClauseLogic::Or, "ANY of");
            });
        ui.label("these:");
    });
    ui.add_space(4.0);

    let last = state.clauses.len() - 1;
    let mut values = Vec::new();
    let mut remove_index = None;
    for (i, row) in state.clauses.iter_mut().enumerate() {
        let rule = ui
            .push_id(("auto-shelf-rule", i), |ui| {
                draw_rule(ui, row, distinct_values, shelf_options)
            })
            .inner;
        if rule.removed {
            remove_index = Some(i);
        }
        if let Some(value) = rule.value {
            if i == last && state.pending_focus == Some(FormField::LastRule) {
                value.request_focus();
                value.scroll_to_me(Some(Align::Center));
                state.pending_focus = None;
            }
            values.push(value);
        }
    }
    if let Some(i) = remove_index {
        state.clauses.remove(i);
        if state.clauses.is_empty() {
            state.clauses.push(ClauseRow::empty());
        }
    }

    if ui.button("+ Add rule").clicked() {
        state.clauses.push(ClauseRow::empty());
        state.pending_focus = Some(FormField::LastRule);
    }
    values
}

fn build_criteria(logic: ClauseLogic, clauses: &[ClauseRow]) -> AutoShelfCriteria {
    AutoShelfCriteria {
        logic,
        clauses: clauses.iter().filter_map(ClauseRow::to_clause).collect(),
    }
}

fn short_name(name: &str) -> &str {
    let end = [" (", " - "]
        .iter()
        .filter_map(|separator| name.find(separator))
        .min()
        .unwrap_or(name.len());
    &name[..end]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormField {
    Name,
    LastRule,
}

pub struct ShelfFormState {
    pub shelf_id: Option<u64>,
    pub is_auto: bool,
    pub name: String,
    pub logic: ClauseLogic,
    pub clauses: Vec<ClauseRow>,
    pending_focus: Option<FormField>,
    fields_height: f32,
}

impl Default for ShelfFormState {
    fn default() -> Self {
        Self {
            shelf_id: None,
            is_auto: false,
            name: String::new(),
            logic: ClauseLogic::And,
            clauses: vec![ClauseRow::empty()],
            pending_focus: Some(FormField::Name),
            fields_height: 0.0,
        }
    }
}

impl ShelfFormState {
    /// Pre-filled from a "create auto-shelf from this tag" context-menu
    /// click: one clause already set.
    pub fn prefilled(field: ClauseFieldKind, value: String) -> Self {
        let value = if field.offers_name_match() {
            short_name(&value).to_string()
        } else {
            value
        };
        Self {
            is_auto: true,
            clauses: vec![ClauseRow::new(field, value)],
            ..Self::default()
        }
    }

    /// `None` if `shelf` isn't an auto-shelf.
    pub fn from_shelf(shelf: &Shelf) -> Option<Self> {
        let ShelfKind::Auto(criteria) = &shelf.kind else {
            return None;
        };
        let mut state = Self {
            shelf_id: Some(shelf.id),
            is_auto: true,
            name: shelf.name.clone(),
            logic: criteria.logic,
            ..Self::default()
        };
        if !criteria.clauses.is_empty() {
            state.clauses = criteria
                .clauses
                .iter()
                .map(ClauseRow::from_clause)
                .collect();
        }
        Some(state)
    }

    fn is_missing_name(&self) -> bool {
        self.name.trim().is_empty()
    }

    fn is_missing_rules(&self) -> bool {
        self.is_auto && self.clauses.iter().all(|row| row.to_clause().is_none())
    }

    fn hint(&self) -> &'static str {
        match (self.is_missing_name(), self.is_missing_rules()) {
            (true, true) => "Still needed: a name and at least one complete rule",
            (true, false) => "Still needed: a name",
            (false, true) => "Still needed: at least one complete rule",
            (false, false)
                if self.is_auto && self.clauses.iter().any(|row| row.to_clause().is_none()) =>
            {
                "Unfinished rules will be left out"
            }
            (false, false) => "",
        }
    }
}

pub struct ShelfFormSubmit {
    pub shelf_id: Option<u64>,
    pub name: String,
    pub kind: ShelfKind,
}

fn draw_form_fields(
    ui: &mut egui::Ui,
    state: &mut ShelfFormState,
    distinct_values: &DistinctValues,
    shelf_options: &[ShelfOption],
) -> Vec<Response> {
    if state.shelf_id.is_none() {
        ui.horizontal_wrapped(|ui| {
            for (is_auto, label) in [(false, "Normal shelf"), (true, "Auto-shelf")] {
                if ui
                    .selectable_value(&mut state.is_auto, is_auto, label)
                    .clicked()
                {
                    state.pending_focus = Some(FormField::Name);
                }
            }
        });
        let description = if state.is_auto {
            "Fills itself with every fic that matches your rules."
        } else {
            "You choose which fics go on it."
        };
        ui.label(RichText::new(description).weak());
        ui.add_space(6.0);
    }

    ui.label("Name:");
    let name = ui.add(egui::TextEdit::singleline(&mut state.name).desired_width(f32::INFINITY));
    if state.pending_focus == Some(FormField::Name) {
        name.request_focus();
        state.pending_focus = None;
    }
    let mut text_fields = vec![name];
    if state.is_auto {
        ui.add_space(6.0);
        text_fields.extend(draw_rules(ui, state, distinct_values, shelf_options));
    }
    text_fields
}

pub fn draw_shelf_form(
    ctx: &Context,
    state: &mut ShelfFormState,
    distinct_values: &DistinctValues,
    shelf_options: &[ShelfOption],
) -> ModalOutcome<ShelfFormSubmit> {
    let (title, submit_label) = if state.shelf_id.is_some() {
        ("Edit auto-shelf", "Save")
    } else {
        ("Create shelf", "Create")
    };
    let picking_from_list = Popup::is_any_open(ctx);
    let window_id = Id::unique("shelf-form");
    let screen = ctx.content_rect();
    let top_gap = screen.height() * 0.15;
    let max_height = screen.height() * 0.82;
    // Growing downwards from a fixed top edge keeps the kind choice still when switching.
    let window = modal_window(ctx, title)
        .id(window_id)
        .order(Order::Foreground)
        .pivot(Align2::CENTER_TOP)
        .default_pos(screen.center_top() + egui::vec2(0.0, top_gap))
        .default_height(max_height);

    let outcome = show_modal_in(ctx, window, |ui| {
        ui.set_width(FORM_WIDTH.min(screen.width() - FORM_MARGIN));
        let around_fields = ctx
            .memory(|m| m.area_rect(window_id))
            .filter(|_| state.fields_height > 0.0)
            .map_or(FORM_MARGIN, |window| window.height() - state.fields_height);
        ui.spacing_mut().scroll.floating_allocated_width = SCROLL_BAR_WIDTH;
        let fields = ScrollArea::vertical()
            .auto_shrink([false, true])
            .min_scrolled_height(0.0)
            .max_height(max_height - around_fields)
            .show(ui, |ui| {
                draw_form_fields(ui, state, distinct_values, shelf_options)
            });
        state.fields_height = fields.inner_rect.height();

        ui.add_space(6.0);
        ui.label(RichText::new(state.hint()).weak());
        let ready = !state.is_missing_name() && !state.is_missing_rules();
        let enter_from = fields.inner.iter().find(|field| field.lost_focus());
        action_row(ui, submit_label, ready, enter_from, || ShelfFormSubmit {
            shelf_id: state.shelf_id,
            name: state.name.trim().to_string(),
            kind: if state.is_auto {
                ShelfKind::Auto(build_criteria(state.logic, &state.clauses))
            } else {
                ShelfKind::Normal
            },
        })
    });
    if !picking_from_list && ctx.input(|i| i.key_pressed(Key::Escape)) {
        return ModalOutcome::Cancel;
    }
    outcome
}

pub struct RenameState {
    pub shelf_id: u64,
    pub name: String,
    focused_once: bool,
}

impl RenameState {
    pub fn new(shelf: &Shelf) -> Self {
        Self {
            shelf_id: shelf.id,
            name: shelf.name.clone(),
            focused_once: false,
        }
    }
}

pub fn draw_rename(ctx: &Context, state: &mut RenameState) -> ModalOutcome<String> {
    show_modal(ctx, "Rename shelf", |ui| {
        ui.label("Name:");
        let resp = ui.text_edit_singleline(&mut state.name);
        if !state.focused_once {
            resp.request_focus();
            if let Some(mut tes) = egui::TextEdit::load_state(ctx, resp.id) {
                let end = state.name.chars().count();
                tes.cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(end),
                    )));
                tes.store(ctx, resp.id);
            }
            state.focused_once = true;
        }
        ui.add_space(6.0);
        let name = state.name.trim();
        action_row(ui, "Rename", !name.is_empty(), Some(&resp), || {
            name.to_string()
        })
    })
}

pub fn draw_delete_confirm(ctx: &Context, shelf_id: u64, shelves: &[Shelf]) -> ModalOutcome<()> {
    let shelf_name = shelves
        .iter()
        .find(|s| s.id == shelf_id)
        .map_or_else(|| format!("(id {})", shelf_id), |s| s.name.clone());

    show_modal(ctx, "Delete shelf", |ui| {
        ui.label(format!("Delete shelf \u{201C}{}\u{201D}?", shelf_name));
        ui.label(
            RichText::new("Fanfictions in the shelf are not deleted.")
                .weak()
                .italics(),
        );
        if shelves.iter().any(|s| s.parent_shelf_id == Some(shelf_id)) {
            ui.label(
                RichText::new("Sub-shelves move up to the parent level.")
                    .weak()
                    .italics(),
            );
        }
        ui.add_space(6.0);
        action_row(ui, "Delete", true, None, || ())
    })
}
