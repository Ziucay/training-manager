use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};
use std::collections::HashSet;

use super::exercise_tab::truncate_text;
use crate::history::{HistoryEntry, HistoryStore, current_year};

const CARD_DESC_PREVIEW_CHARS: usize = 160;

/// Interactive Training History tab showing cards for all completed sessions
/// in the current year, ordered from most recent to oldest.
pub struct HistoryTab {
    store: HistoryStore,
    year: i32,
    entries: Vec<HistoryEntry>,
    search_query: String,
    expanded_keys: HashSet<String>,
    error: Option<String>,
}

impl HistoryTab {
    /// Creates a new Training History tab backed by the given profile's history store.
    pub fn new(store: HistoryStore) -> Self {
        let mut tab = Self {
            store,
            year: current_year(),
            entries: Vec::new(),
            search_query: String::new(),
            expanded_keys: HashSet::new(),
            error: None,
        };
        tab.reload();
        tab
    }

    /// Reloads all entries for the current year from disk.
    pub fn reload(&mut self) {
        self.year = current_year();
        match self.store.load_year(self.year) {
            Ok(entries) => {
                self.entries = entries;
                self.error = None;
            }
            Err(err) => {
                self.error = Some(err.to_string());
            }
        }
    }

    /// Renders the Training History tab.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading(format!("Training History — {}", self.year));
            ui.separator();

            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Filter by session name, exercise, or date")
                    .desired_width((ui.available_width() - 180.0).clamp(140.0, 340.0)),
            );
            if !self.search_query.is_empty() && ui.button("Clear").clicked() {
                self.search_query.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    self.reload();
                }
            });
        });

        ui.add_space(6.0);

        if let Some(err) = self.error.clone() {
            let color = Color32::from_rgb(200, 70, 70);
            egui::Frame::NONE
                .fill(color.gamma_multiply(0.15))
                .stroke(Stroke::new(1.0_f32, color))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(color, err);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Dismiss").clicked() {
                                self.error = None;
                            }
                        });
                    });
                });
            ui.add_space(6.0);
        }

        ui.separator();
        ui.add_space(6.0);

        let filtered = filter_history(&self.entries, &self.search_query);
        if filtered.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                if self.entries.is_empty() {
                    ui.heading("No training history yet");
                    ui.add_space(6.0);
                    ui.label(format!(
                        "Complete a training session to save it in '{}'.",
                        self.store.file_path_for_year(self.year).display()
                    ));
                } else {
                    ui.heading("No matching sessions");
                    ui.add_space(6.0);
                    ui.label("Try a different search query.");
                }
            });
            return;
        }

        ui.label(
            RichText::new(format!("Showing {} session(s) (most recent first)", filtered.len()))
                .small()
                .weak(),
        );
        ui.add_space(6.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (idx, entry) in filtered.iter().enumerate() {
                let key = format!("{}#{}#{}", entry.timestamp, entry.session_name, idx);
                let expanded = self.expanded_keys.contains(&key);
                if show_history_card(ui, ctx, entry, expanded, &key) {
                    if expanded {
                        self.expanded_keys.remove(&key);
                    } else {
                        self.expanded_keys.insert(key);
                    }
                }
                ui.add_space(10.0);
            }
        });
    }
}

fn show_history_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    entry: &HistoryEntry,
    expanded: bool,
    id_key: &str,
) -> bool {
    let card_bg = ui.visuals().extreme_bg_color;
    let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let display_time = format_display_timestamp(&entry.timestamp);

    let inner = egui::Frame::NONE
        .fill(card_bg)
        .stroke(Stroke::new(1.0_f32, border_color))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(200.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(&entry.session_name).strong().size(15.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(&display_time).small().weak());
                });
            });
            ui.add_space(6.0);

            if expanded {
                ui.label(&entry.description);
                ui.add_space(4.0);
                ui.label(RichText::new("Click to collapse").small().italics().weak());
            } else {
                let preview = truncate_text(&entry.description, CARD_DESC_PREVIEW_CHARS);
                ui.label(RichText::new(preview).small());
                if entry.description.chars().count() > CARD_DESC_PREVIEW_CHARS {
                    ui.add_space(2.0);
                    ui.label(RichText::new("Click to expand").small().italics().weak());
                }
            }
        });

    let response = ui.interact(
        inner.response.rect,
        ui.make_persistent_id(("history_card", id_key)),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.5_f32, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// Formats an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ`) for readable display.
pub fn format_display_timestamp(timestamp: &str) -> String {
    if timestamp.len() >= 19 && timestamp.as_bytes()[10] == b'T' {
        format!("{} {} UTC", &timestamp[..10], &timestamp[11..19])
    } else {
        timestamp.to_string()
    }
}

/// Filters history entries by case-insensitive substring match against session name,
/// description, or timestamp.
pub fn filter_history<'a>(entries: &'a [HistoryEntry], query: &str) -> Vec<&'a HistoryEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return entries.iter().collect();
    }

    entries
        .iter()
        .filter(|e| {
            e.session_name.to_lowercase().contains(&q)
                || e.description.to_lowercase().contains(&q)
                || e.timestamp.to_lowercase().contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, desc: &str, timestamp: &str) -> HistoryEntry {
        HistoryEntry {
            session_name: name.into(),
            description: desc.into(),
            timestamp: timestamp.into(),
        }
    }

    #[test]
    fn filter_history_matches_name_description_and_timestamp() {
        let entries = vec![
            entry("Morning Core", "15x sit-ups", "2026-12-29T08:00:00Z"),
            entry("Leg Day", "5x deadlift, 60 kg", "2026-11-15T18:30:00Z"),
        ];

        assert_eq!(filter_history(&entries, "").len(), 2);
        assert_eq!(filter_history(&entries, "core").len(), 1);
        assert_eq!(filter_history(&entries, "DEADLIFT").len(), 1);
        assert_eq!(filter_history(&entries, "2026-11").len(), 1);
        assert!(filter_history(&entries, "swimming").is_empty());
    }

    #[test]
    fn format_display_timestamp_formats_iso_strings() {
        assert_eq!(
            format_display_timestamp("2026-12-29T16:04:44Z"),
            "2026-12-29 16:04:44 UTC"
        );
        assert_eq!(format_display_timestamp("custom-date"), "custom-date");
    }
}
