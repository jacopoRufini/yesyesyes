//! The settings of the mode "Ask a local LLM" (Ollama): model, prompt and timings, the status of
//! the model with its Load and Unload, and a field to try a request. Calls to Ollama run on their
//! own thread.

use super::{ASK, ERROR, MATCH, confirm, pill};
use crate::core::gate::{self, Decision};
use crate::core::llm::{self, LlmSettings, LlmState};
use crate::llm_bridge::{self, Answer};
use crate::llm_server;
use crate::memory;
use crate::state::State;
use eframe::egui::{self, RichText};
use std::sync::{Arc, Mutex};

enum Fetch<T> {
    Idle,
    Running,
    Done(Result<T, String>),
}

type Shared<T> = Arc<Mutex<Fetch<T>>>;

/// Half seconds to wait for a server just started.
const STARTING_TRIES: u32 = 60;

pub struct LlmPanel {
    url: String,
    prompt: String,
    /// The window asking whether to put the default prompt back is open.
    confirm_reset: bool,
    model: String,
    try_text: String,
    models: Shared<Vec<String>>,
    /// The server the model list was read from.
    listed: Option<String>,
    /// Whether Ollama was running at the last look: the list is read again once it starts.
    was_running: Option<bool>,
    answer: Shared<Answer>,
}

impl LlmPanel {
    pub fn new(settings: &LlmSettings) -> Self {
        LlmPanel {
            url: settings.url.clone(),
            prompt: settings.prompt().to_string(),
            confirm_reset: false,
            model: settings.model.clone(),
            try_text: String::new(),
            models: Arc::new(Mutex::new(Fetch::Idle)),
            listed: None,
            was_running: None,
            answer: Arc::new(Mutex::new(Fetch::Idle)),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &State) {
        let (settings, status, memory, running) = {
            let shared = state.lock();
            (shared.config.gate.llm.clone(), shared.llm.clone(), shared.llm_memory, shared.ollama_running)
        };
        ui.label("This mode requires Ollama (ollama.com) on this computer: see README.md for more information.");
        let server = settings.url().ok();
        let started = running == Some(true) && self.was_running == Some(false);
        self.was_running = running.or(self.was_running);
        if server.is_some() && (self.listed != server || started) {
            self.listed = server.clone();
            refresh_models(&self.models, &settings, ui.ctx());
        }
        egui::Grid::new("llm").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            self.ollama_row(ui, &settings, running);
            self.model_row(ui, state, &settings, &status, memory, running == Some(true));
            self.prompt_row(ui, state);
            self.try_rows(ui, &settings, status.is_ready());
        });
        ui.add_space(8.0);
        egui::CollapsingHeader::new("Advanced config").id_salt("llm-advanced").show(ui, |ui| {
            egui::Grid::new("llm-advanced-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                self.address_rows(ui, state, &settings);
                timing_rows(ui, state, &settings);
            });
        });
    }

    fn address_rows(&mut self, ui: &mut egui::Ui, state: &State, settings: &LlmSettings) {
        ui.label("Address");
        ui.vertical(|ui| {
            let field = egui::TextEdit::singleline(&mut self.url).hint_text(llm::DEFAULT_URL).desired_width(320.0);
            if ui.add(field).lost_focus() {
                let url = self.url.trim().to_string();
                state.update(|c| c.gate.llm.url = url);
            }
            if let Err(e) = settings.url() {
                ui.label(RichText::new(e).color(ERROR).small());
            }
        });
        ui.end_row();
    }

    /// Whether Ollama is running, with Start Ollama when it is not.
    fn ollama_row(&mut self, ui: &mut egui::Ui, settings: &LlmSettings, running: Option<bool>) {
        ui.label("Ollama");
        ui.horizontal(|ui| {
            let starting = matches!(&*self.models.lock().unwrap_or_else(|e| e.into_inner()), Fetch::Running);
            match running {
                None => {
                    ui.spinner();
                    ui.label(RichText::new("checking…").weak());
                }
                Some(true) => pill(ui, "Running", MATCH),
                Some(false) => {
                    pill(ui, "Not running", ERROR);
                    let button = ui.add_enabled(!starting && settings.url().is_ok(), egui::Button::new("Start Ollama"));
                    if button.on_hover_text("Start it on this computer").clicked() {
                        start_server(&self.models, settings, ui.ctx());
                    }
                    if starting {
                        ui.spinner();
                    }
                }
            }
        });
        ui.end_row();
    }

    /// The model and the refresh of the list on one line; right under it whether it is loaded,
    /// with Load or Unload; problems under them.
    fn model_row(&mut self, ui: &mut egui::Ui, state: &State, settings: &LlmSettings, status: &LlmState, memory: Option<u64>, running: bool) {
        ui.label("Model");
        ui.vertical(|ui| {
            let (listed, fetching, list_error) = match &*self.models.lock().unwrap_or_else(|e| e.into_inner()) {
                Fetch::Done(Ok(names)) if !names.is_empty() => (Some(names.clone()), false, None),
                Fetch::Done(Err(e)) => (None, false, Some(e.clone())),
                Fetch::Running => (None, true, None),
                _ => (None, false, None),
            };
            ui.horizontal(|ui| {
                match listed {
                    Some(names) => {
                        let mut chosen = settings.model.clone();
                        let shown = if chosen.is_empty() { "Pick a model" } else { chosen.as_str() }.to_string();
                        egui::ComboBox::from_id_salt("llm-model").width(260.0).selected_text(shown).show_ui(ui, |ui| {
                            for name in &names {
                                ui.selectable_value(&mut chosen, name.clone(), name);
                            }
                        });
                        if chosen != settings.model {
                            self.model = chosen.clone();
                            state.update(|c| c.gate.llm.model = chosen);
                        }
                    }
                    None => {
                        let field = egui::TextEdit::singleline(&mut self.model).hint_text("qwen3.5:4b").desired_width(260.0);
                        if ui.add(field).lost_focus() {
                            let model = self.model.trim().to_string();
                            state.update(|c| c.gate.llm.model = model);
                        }
                    }
                }
                if fetching {
                    ui.spinner();
                } else if refresh_button(ui).on_hover_text("Refresh the list of models").clicked() {
                    refresh_models(&self.models, settings, ui.ctx());
                }
            });
            ui.horizontal(|ui| load_controls(ui, state, settings, status, memory, running));
            if let Some(e) = list_error {
                ui.label(RichText::new(format!("Cannot read the models: {e}")).color(ERROR).small());
            }
            match status {
                LlmState::Failed(e) => {
                    ui.label(RichText::new(e).color(ERROR).small());
                }
                LlmState::Blocked(others) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("{} already in memory: one model at a time.", others.join(", "))).small());
                        if ui.small_button(format!("Unload {}", others.join(", "))).clicked() {
                            state.lock().llm_unload_others = true;
                        }
                    });
                }
                _ => {}
            }
        });
        ui.end_row();
    }

    fn prompt_row(&mut self, ui: &mut egui::Ui, state: &State) {
        ui.label("Prompt");
        ui.vertical(|ui| {
            let field = egui::TextEdit::multiline(&mut self.prompt).desired_rows(7).desired_width(f32::INFINITY);
            if ui.add(field).changed() {
                let prompt = if self.prompt.trim() == llm::DEFAULT_PROMPT { String::new() } else { self.prompt.clone() };
                state.update(|c| c.gate.llm.prompt = prompt);
            }
            if ui.add_enabled(self.prompt != llm::DEFAULT_PROMPT, egui::Button::new("Reset to default prompt")).clicked() {
                self.confirm_reset = true;
            }
        });
        ui.end_row();
        if self.confirm_reset {
            self.confirm_reset_dialog(ui.ctx(), state);
        }
    }

    /// Asks before the prompt is replaced: what was written is lost.
    fn confirm_reset_dialog(&mut self, ctx: &egui::Context, state: &State) {
        let text = "The prompt you wrote is replaced by the default one, and cannot be got back.";
        match confirm(ctx, "llm-reset-prompt", "Reset to default prompt?", text, "Reset") {
            Some(true) => {
                self.prompt = llm::DEFAULT_PROMPT.to_string();
                state.update(|c| c.gate.llm.prompt.clear());
                self.confirm_reset = false;
            }
            Some(false) => self.confirm_reset = false,
            None => {}
        }
    }

    fn try_rows(&mut self, ui: &mut egui::Ui, settings: &LlmSettings, ready: bool) {
        let running = matches!(&*self.answer.lock().unwrap_or_else(|e| e.into_inner()), Fetch::Running);
        ui.label("Test with");
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(&mut self.try_text).hint_text("Bash: git status").code_editor().desired_width(ui.available_width() - 170.0);
            let entered = ui.add(field).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let can_ask = ready && !running && !self.try_text.trim().is_empty();
            let button = ui.add_enabled(can_ask, egui::Button::new(if running { "Asking…" } else { "Ask" }));
            let clicked = button.on_disabled_hover_text(if ready { "Type a request" } else { "Load the model first" }).clicked();
            if can_ask && (clicked || entered) {
                ask(&self.answer, settings, &self.try_text, ui.ctx());
            }
            if let Fetch::Done(Ok(answer)) = &*self.answer.lock().unwrap_or_else(|e| e.into_inner()) {
                let (text, color) = if answer.decision == Decision::Allow { ("Allow", MATCH) } else { ("Ask", ASK) };
                pill(ui, text, color);
            }
        });
        ui.end_row();

        let line = match &*self.answer.lock().unwrap_or_else(|e| e.into_inner()) {
            Fetch::Done(Ok(answer)) => {
                let (tool, text) = split(&self.try_text);
                let mut line = format!("{} ({:.1} s)", answer.reason, answer.took.as_secs_f32());
                if tool == "Bash" && gate::chains(text) {
                    line.push_str(". yesyesyes asks this anyway: the command chains or redirects other commands.");
                }
                Some(RichText::new(line))
            }
            Fetch::Done(Err(e)) => Some(RichText::new(format!("No answer: {e}")).color(ERROR).small()),
            _ => None,
        };
        if let Some(line) = line {
            ui.label("");
            ui.add(egui::Label::new(line).wrap());
            ui.end_row();
        }
    }
}

fn timing_rows(ui: &mut egui::Ui, state: &State, settings: &LlmSettings) {
    ui.label("Keep loaded");
    ui.horizontal(|ui| {
        let mut minutes = settings.keep_minutes;
        if ui.add(egui::DragValue::new(&mut minutes).range(llm::KEEP_MINUTES).suffix(" min")).changed() {
            state.update(|c| c.gate.llm.keep_minutes = minutes);
        }
        let hint = format!(
            "once loaded, refreshed every {} min while yesyesyes is on; unloaded when you press Unload, pick another mode or quit",
            settings.refresh_every().as_secs() / 60
        );
        ui.label(RichText::new(hint).weak().small());
    });
    ui.end_row();

    ui.label("Answer within");
    ui.horizontal(|ui| {
        let mut secs = settings.answer_secs;
        if ui.add(egui::DragValue::new(&mut secs).range(llm::ANSWER_SECS).speed(0.1).fixed_decimals(1).suffix(" s")).changed() {
            state.update(|c| c.gate.llm.answer_secs = secs);
        }
        ui.label(RichText::new("slower answers are asked as usual (Claude Code waits 5 s)").weak().small());
    });
    ui.end_row();

    ui.label("Temperature");
    ui.horizontal(|ui| {
        let mut temperature = settings.temperature;
        if ui.add(egui::Slider::new(&mut temperature, 0.0..=1.0).step_by(0.1)).changed() {
            state.update(|c| c.gate.llm.temperature = temperature);
        }
        ui.label(RichText::new("0 gives the same answer to the same request").weak().small());
    });
    ui.end_row();
}

/// Load when nothing is asked; while loading, waiting or failing a Cancel; once loaded, the
/// memory it takes and Unload. The model is loaded only when asked.
fn load_controls(ui: &mut egui::Ui, state: &State, settings: &LlmSettings, status: &LlmState, memory: Option<u64>, running: bool) {
    let wanted = state.lock().llm_wanted;
    if !wanted {
        let has_model = !settings.model.trim().is_empty();
        let why = if !running { "Start Ollama first" } else { "Pick a model first" };
        let button = ui.add_enabled(running && has_model, egui::Button::new("Load Model"));
        if button.on_hover_text("Load the model into memory").on_disabled_hover_text(why).clicked() {
            state.lock().llm_wanted = true;
        }
        return;
    }
    let action = match status {
        LlmState::Ready(_) => {
            pill(ui, "Loaded", MATCH);
            if let Some(bytes) = memory {
                memory_pill(ui, bytes);
            }
            ("Unload", "Free the memory the model takes")
        }
        LlmState::Failed(_) => {
            pill(ui, "Not loaded", ERROR);
            ("Cancel", "Stop trying to load it")
        }
        LlmState::Blocked(_) => {
            pill(ui, "Waiting", ASK);
            ("Cancel", "Stop trying to load it")
        }
        LlmState::Loading(_) | LlmState::Off => {
            ui.spinner();
            ui.label(RichText::new("Loading…").weak());
            ("Cancel", "Stop loading it")
        }
    };
    if ui.button(action.0).on_hover_text(action.1).clicked() {
        state.lock().llm_wanted = false;
    }
}

/// A square button with the usual refresh icon, drawn here: the fonts have no such glyph.
fn refresh_button(ui: &mut egui::Ui) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        ui.painter().rect(rect, visuals.corner_radius, visuals.weak_bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
        let (center, radius) = (rect.center(), side * 0.27);
        let stroke = egui::Stroke::new(1.6, visuals.fg_stroke.color);
        // An arc of about 300 degrees, open at the top right, with the arrow at its end pointing on.
        let (start, end) = (0.38 * std::f32::consts::PI, 2.05 * std::f32::consts::PI);
        let point = |angle: f32| center + radius * egui::vec2(angle.cos(), -angle.sin());
        let arc: Vec<egui::Pos2> = (0..=24).map(|i| point(start + (end - start) * i as f32 / 24.0)).collect();
        ui.painter().add(egui::Shape::line(arc, stroke));
        let tip = point(end);
        let along = egui::vec2(-end.sin(), -end.cos());
        let out = (tip - center).normalized();
        let head = radius * 0.7;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![tip + along * head * 0.6, tip - out * head * 0.55, tip + out * head * 0.55],
            visuals.fg_stroke.color,
            egui::Stroke::NONE,
        ));
    }
    response
}

/// The memory the model takes, green, yellow or red by its share of the computer's memory.
fn memory_pill(ui: &mut egui::Ui, bytes: u64) {
    let Some(total) = memory::total() else {
        pill(ui, &format!("{} memory used", memory::text(bytes)), ui.visuals().text_color());
        return;
    };
    let color = match memory::level(bytes, total) {
        memory::Level::Green => MATCH,
        memory::Level::Yellow => ASK,
        memory::Level::Red => ERROR,
    };
    let hint = format!(
        "{:.0}% of the {} of this computer. Yellow from {:.0}%, red from {:.0}%.",
        bytes as f64 / total as f64 * 100.0,
        memory::text(total),
        memory::YELLOW * 100.0,
        memory::RED * 100.0
    );
    ui.scope(|ui| pill(ui, &format!("{} memory used", memory::text(bytes)), color)).response.on_hover_text(hint);
}

/// `Tool: input` typed in the test field; without a tool, a Bash command.
fn split(typed: &str) -> (&str, &str) {
    match typed.split_once(": ") {
        Some((tool, text)) if !tool.is_empty() && !tool.contains(' ') => (tool, text),
        _ => ("Bash", typed),
    }
}

fn refresh_models(models: &Shared<Vec<String>>, settings: &LlmSettings, ctx: &egui::Context) {
    *models.lock().unwrap_or_else(|e| e.into_inner()) = Fetch::Running;
    let (models, settings, ctx) = (models.clone(), settings.clone(), ctx.clone());
    std::thread::spawn(move || {
        let result = llm_bridge::models(&settings);
        *models.lock().unwrap_or_else(|e| e.into_inner()) = Fetch::Done(result);
        ctx.request_repaint();
    });
}

/// Starts the server, then reads its models once it answers.
fn start_server(models: &Shared<Vec<String>>, settings: &LlmSettings, ctx: &egui::Context) {
    *models.lock().unwrap_or_else(|e| e.into_inner()) = Fetch::Running;
    let (models, settings, ctx) = (models.clone(), settings.clone(), ctx.clone());
    std::thread::spawn(move || {
        let result = llm_server::start(&settings).and_then(|()| {
            let mut last = Err(String::new());
            for _ in 0..STARTING_TRIES {
                std::thread::sleep(std::time::Duration::from_millis(500));
                last = llm_bridge::models(&settings);
                if last.is_ok() {
                    break;
                }
            }
            last
        });
        *models.lock().unwrap_or_else(|e| e.into_inner()) = Fetch::Done(result);
        ctx.request_repaint();
    });
}

fn ask(answer: &Shared<Answer>, settings: &LlmSettings, typed: &str, ctx: &egui::Context) {
    *answer.lock().unwrap_or_else(|e| e.into_inner()) = Fetch::Running;
    let (tool, text) = split(typed.trim());
    let (answer, settings, tool, text, ctx) = (answer.clone(), settings.clone(), tool.to_string(), text.to_string(), ctx.clone());
    std::thread::spawn(move || {
        let result = llm_bridge::ask(&settings, &tool, &text);
        *answer.lock().unwrap_or_else(|e| e.into_inner()) = Fetch::Done(result);
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_typed_request() {
        assert_eq!(split("Bash: git status"), ("Bash", "git status"));
        assert_eq!(split(r#"Read: {"file_path": "a"}"#), ("Read", r#"{"file_path": "a"}"#));
        assert_eq!(split("git status"), ("Bash", "git status"));
        assert_eq!(split("echo a: b"), ("Bash", "echo a: b"), "a command with a colon");
    }
}
