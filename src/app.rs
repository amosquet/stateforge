use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

#[cfg(target_os = "macos")]
use gpui::SystemMenuType;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Menu, MenuItem,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions,
    ScrollWheelEvent, Task, Window, actions, div, prelude::*, px,
};
use stateforge::export::{
    export_mermaid, export_scxml, export_slx_all_file, export_svg, import_slx_all_file,
};
use stateforge::harness::{ScenarioReport, run_all_scenarios, run_scenario};
use stateforge::history::{
    ChartDiff, DiffKind, SESSION_VERSION, SavedTabState, SessionState, SnapshotEntry, diff_charts,
    format_snapshot_time, list_snapshots, load_session, load_snapshot,
    maybe_record_periodic_snapshot, now_unix_secs, record_snapshot, save_session,
};
use stateforge::params::{
    apply_companion_m_files_for_slx, apply_params_to_chart, parse_matlab_params_file,
};
use stateforge::settings::{
    AppSettings, CustomKeymap, DefaultCodeLang, KeymapPreset, ShortcutAction, ThemeMode,
    canonicalize_binding, display_keystroke, primary_mod_label,
};
use stateforge::sim::BreakpointHit;

use crate::diagnostics::{DiagTarget, Diagnostic, Severity, analyze_chart};
use crate::model::{
    AlignMode, Chart, ChartClipboard, ChartEvent, ChartFunction, ChartMessage, DataType,
    Decomposition, Endpoint, EnumDef, FunctionId, JunctionKind, JunctionNode, NoteNode, Rect,
    StateId, StateNode, StimulusStep, StructDef, Symbol, SymbolScope, TestAssertion, TestScenario,
    Transition, TransitionId, TruthTable, TruthTableId, TtAction, TtCell, TtCondition, TtDecision,
    Value, Vec2,
};
use crate::presets::all_presets;
use crate::sim::{SimState, TraceKind};
use crate::ui::canvas_view::{
    CanvasController, ContextMenuState, DragOp, ResizeHandle, Selection, ToolMode,
    compute_transition_geom, render_chart_canvas,
};
use crate::ui::codegen_view::{CodeLang, render_codegen_view};
use crate::ui::harness_view::{HarnessActions, HarnessInputs, render_harness_view};
use crate::ui::inspector::{InspectorActions, InspectorInputs, render_inspector};
use crate::ui::onboarding::{
    ONBOARDING_TOTAL_STEPS, OnboardingActions, OnboardingStartChoice, OnboardingState,
    render_onboarding_overlay,
};
use crate::ui::scope::render_scope;
use crate::ui::settings_modal::{
    SettingsActions, SettingsCategory, SettingsInputs, render_settings_window_content,
};
use crate::ui::tables::{
    TableActions, TruthTableInputs, render_transition_table, render_truth_tables,
};
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme;

actions!(
    stateforge_menu,
    [
        OpenSettings,
        QuitApp,
        NewBlankChart,
        SaveChart,
        SaveAsChart,
        SaveSnapshot,
        OpenVersionHistory,
        LoadChart,
        ClearRecentFiles,
        NoRecentFiles,
        ImportSlx,
        ImportParams,
        ExportSlx,
        ExportScxml,
        ExportSvg,
        ExportMermaid,
        ExportCode,
        UndoAction,
        RedoAction,
        CopySelection,
        PasteSelection,
        DuplicateSelection,
        DeleteSelectionAction,
        AlignLeftAction,
        AlignTopAction,
        FindAction,
        AutoLayoutAction,
        ResetSim,
        StepSim,
        StepBackSim,
        ToggleRunSim,
        ToggleCoverage,
        FitView,
        ZoomIn,
        ZoomOut,
        ToggleMinimap,
        ToggleLeftPane,
        ToggleRightPane,
        ToggleDrawer,
        OpenOnboarding,
    ]
);

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = stateforge_menu, no_json)]
pub struct OpenRecentFile {
    pub path: String,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = stateforge_menu, no_json)]
pub struct LoadExample {
    pub index: usize,
}

const EXAMPLE_PRESETS: &[(&str, usize)] = &[
    ("HVAC Thermostat", 0),
    ("Automatic Transmission", 1),
    ("Traffic Intersection", 2),
    ("EV BMS Supervisor", 3),
];

fn recent_file_label(path: &str, all_paths: &[String]) -> String {
    let p = std::path::Path::new(path);
    let file_name = p.file_name().and_then(|s| s.to_str()).unwrap_or(path);
    let duplicate_name = all_paths
        .iter()
        .filter(|other| {
            std::path::Path::new(other.as_str())
                .file_name()
                .and_then(|s| s.to_str())
                == Some(file_name)
        })
        .count()
        > 1;
    if duplicate_name {
        if let Some(parent) = p
            .parent()
            .and_then(|par| par.file_name())
            .and_then(|s| s.to_str())
        {
            return format!("{} — {}", file_name, parent);
        }
    }
    file_name.to_string()
}

pub fn build_app_menus(recent_files: &[String]) -> Vec<Menu> {
    let recent_items: Vec<MenuItem> = if recent_files.is_empty() {
        vec![MenuItem::action("No Recent Files", NoRecentFiles)]
    } else {
        let mut items: Vec<MenuItem> = recent_files
            .iter()
            .map(|rpath| {
                MenuItem::action(
                    recent_file_label(rpath, recent_files),
                    OpenRecentFile {
                        path: rpath.clone(),
                    },
                )
            })
            .collect();
        items.push(MenuItem::separator());
        items.push(MenuItem::action("Clear Recent", ClearRecentFiles));
        items
    };

    let example_items: Vec<MenuItem> = EXAMPLE_PRESETS
        .iter()
        .map(|(name, idx)| MenuItem::action(*name, LoadExample { index: *idx }))
        .collect();

    #[allow(unused_mut)]
    let mut file_items = vec![
        MenuItem::action("New Blank Chart", NewBlankChart),
        MenuItem::separator(),
        MenuItem::action("Open Chart...", LoadChart),
        MenuItem::submenu(Menu {
            name: "Open Recent".into(),
            items: recent_items,
        }),
        MenuItem::submenu(Menu {
            name: "Examples".into(),
            items: example_items,
        }),
        MenuItem::action("Save Chart", SaveChart),
        MenuItem::action("Save Chart As...", SaveAsChart),
        MenuItem::action("Save Snapshot", SaveSnapshot),
        MenuItem::action("Version History...", OpenVersionHistory),
        MenuItem::separator(),
        MenuItem::action("Import Simulink .slx...", ImportSlx),
        MenuItem::action("Import Parameters (.m)...", ImportParams),
        MenuItem::action("Export Simulink .slx...", ExportSlx),
        MenuItem::action("Export SCXML...", ExportScxml),
        MenuItem::action("Export SVG Diagram...", ExportSvg),
        MenuItem::action("Export Mermaid...", ExportMermaid),
        MenuItem::action("Export Generated Code", ExportCode),
    ];
    #[cfg(not(target_os = "macos"))]
    {
        file_items.push(MenuItem::separator());
        file_items.push(MenuItem::action("Settings...", OpenSettings));
        file_items.push(MenuItem::action("Quit StateForge", QuitApp));
    }

    let mut menus = Vec::new();
    #[cfg(target_os = "macos")]
    menus.push(Menu {
        name: "StateForge".into(),
        items: vec![
            MenuItem::action("Settings...", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit StateForge", QuitApp),
        ],
    });
    menus.push(Menu {
        name: "File".into(),
        items: file_items,
    });
    menus.push(Menu {
        name: "Edit".into(),
        items: vec![
            MenuItem::action("Undo", UndoAction),
            MenuItem::action("Redo", RedoAction),
            MenuItem::separator(),
            MenuItem::action("Copy", CopySelection),
            MenuItem::action("Paste", PasteSelection),
            MenuItem::action("Duplicate State", DuplicateSelection),
            MenuItem::action("Delete Selection", DeleteSelectionAction),
            MenuItem::separator(),
            MenuItem::action("Align Selected Left", AlignLeftAction),
            MenuItem::action("Align Selected Top", AlignTopAction),
            MenuItem::separator(),
            MenuItem::action("Find / Quick-Jump...", FindAction),
            MenuItem::action("Auto-Layout Chart", AutoLayoutAction),
        ],
    });
    menus.push(Menu {
        name: "Simulation".into(),
        items: vec![
            MenuItem::action("Run / Pause", ToggleRunSim),
            MenuItem::action("Step Forward", StepSim),
            MenuItem::action("Step Back", StepBackSim),
            MenuItem::action("Reset", ResetSim),
            MenuItem::separator(),
            MenuItem::action("Toggle Coverage Highlighting", ToggleCoverage),
        ],
    });
    menus.push(Menu {
        name: "View".into(),
        items: vec![
            MenuItem::action("Fit Chart to View", FitView),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::separator(),
            MenuItem::action("Toggle Minimap", ToggleMinimap),
            MenuItem::action("Toggle Left Palette", ToggleLeftPane),
            MenuItem::action("Toggle Right Inspector", ToggleRightPane),
            MenuItem::action("Toggle Bottom Drawer", ToggleDrawer),
            MenuItem::separator(),
            MenuItem::action("Welcome & Setup Guide...", OpenOnboarding),
        ],
    });
    menus
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlineEditTarget {
    StateName(StateId),
    TransitionLabel(TransitionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceTab {
    Chart,
    TransitionTable,
    TruthTables,
    TestHarness,
    CodeGen,
    Scope,
}

impl WorkspaceTab {
    fn title(self) -> &'static str {
        match self {
            WorkspaceTab::Chart => "Chart",
            WorkspaceTab::TransitionTable => "Transition Table",
            WorkspaceTab::TruthTables => "Truth Tables",
            WorkspaceTab::TestHarness => "Test Harness",
            WorkspaceTab::CodeGen => "Code Gen",
            WorkspaceTab::Scope => "Scope",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    Trace,
    Diagnostics,
    MiniScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimSpeed {
    Hz1,
    Hz2,
    Hz5,
}

impl SimSpeed {
    fn ms(self) -> u64 {
        match self {
            SimSpeed::Hz1 => 1000,
            SimSpeed::Hz2 => 500,
            SimSpeed::Hz5 => 200,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SimSpeed::Hz1 => "1 Hz",
            SimSpeed::Hz2 => "2 Hz",
            SimSpeed::Hz5 => "5 Hz",
        }
    }

    fn next(self) -> Self {
        match self {
            SimSpeed::Hz1 => SimSpeed::Hz2,
            SimSpeed::Hz2 => SimSpeed::Hz5,
            SimSpeed::Hz5 => SimSpeed::Hz1,
        }
    }
}

struct ChartDocument {
    chart: Chart,
    sim: SimState,
    canvas: CanvasController,
    undo_stack: Vec<Chart>,
    redo_stack: Vec<Chart>,
    chart_rev: u64,
    saved_chart_rev: u64,
    file_path: Option<PathBuf>,
    selected_tt: Option<TruthTableId>,
    selected_scenario: Option<u64>,
    scenario_reports: HashMap<u64, ScenarioReport>,
    active_tab: WorkspaceTab,
    hidden_signals: HashSet<String>,
}

struct ChartDocSlot {
    id: u64,
    /// `None` for the currently active tab (whose live state lives on `StateForgeApp`),
    /// `Some(...)` for every inactive tab.
    inactive: Option<Box<ChartDocument>>,
}

pub struct StateForgeApp {
    docs: Vec<ChartDocSlot>,
    active_doc_idx: usize,
    next_doc_id: u64,
    current_file_path: Option<PathBuf>,
    chart: Chart,
    sim: SimState,
    settings: AppSettings,
    settings_window: Option<gpui::WindowHandle<SettingsWindow>>,
    popout_windows: HashMap<WorkspaceTab, gpui::WindowHandle<PopoutViewWindow>>,
    open_menu: Option<&'static str>,
    open_submenu: Option<&'static str>,
    canvas: CanvasController,
    root_focus: FocusHandle,
    canvas_focus: FocusHandle,
    active_tab: WorkspaceTab,
    drawer_tab: DrawerTab,
    drawer_open: bool,
    left_pane_open: bool,
    right_pane_open: bool,
    sim_running: bool,
    sim_speed: SimSpeed,
    sim_task: Option<Task<()>>,
    undo_stack: Vec<Chart>,
    redo_stack: Vec<Chart>,
    chart_rev: u64,
    saved_chart_rev: u64,
    pending_close_tab: Option<u64>,
    cached_code: (u64, CodeLang, String),
    clipboard: ChartClipboard,
    diagnostics: Vec<Diagnostic>,
    selected_tt: Option<TruthTableId>,
    tt_inputs: TruthTableInputs,
    selected_scenario: Option<u64>,
    scenario_reports: HashMap<u64, ScenarioReport>,
    harness_inputs: HarnessInputs,
    code_lang: CodeLang,
    status_banner: Option<String>,
    hidden_signals: HashSet<String>,
    inputs: InspectorInputs,
    inline_edit: Option<InlineEditTarget>,
    inline_input: Entity<TextInput>,
    find_open: bool,
    find_input: Entity<TextInput>,
    history_open: bool,
    history_entries: Vec<SnapshotEntry>,
    history_diff: Option<(String, String, ChartDiff)>,
    slx_export_picker: Option<HashSet<u64>>,
    onboarding: OnboardingState,
    autosave_dirty: bool,
    autosave_task: Option<Task<()>>,
    pending_focus_canvas: bool,
    pending_focus_find: bool,
}

impl Focusable for StateForgeApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

#[allow(dead_code)]
enum WindowMenuItem {
    Action(&'static str, String, usize),
    Submenu(&'static str, &'static str),
    Separator,
}

impl StateForgeApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root_focus = cx.focus_handle();
        window.focus(&root_focus);
        let settings = AppSettings::load();
        theme::set_system_appearance(window.appearance());
        theme::set_mode(settings.theme);

        cx.observe_window_appearance(window, |this, window, cx| {
            theme::set_system_appearance(window.appearance());
            if this.settings.theme == ThemeMode::System {
                cx.notify();
            }
        })
        .detach();

        let weak_self = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_window, cx| {
            let _ = weak_self.update(cx, |this, _cx| {
                this.persist_session_now(true);
            });
            true
        });

        let (
            docs,
            active_doc_idx,
            next_doc_id,
            current_file_path,
            chart,
            sim,
            canvas,
            chart_rev,
            saved_chart_rev,
            status_banner,
        ) = if let Some(session) = load_session() {
            let mut slots = Vec::with_capacity(session.tabs.len());
            let mut active_doc: Option<ChartDocument> = None;
            let active_idx = session.active_tab_idx.min(session.tabs.len() - 1);
            let mut any_recovered_dirty = false;

            for (idx, saved) in session.tabs.into_iter().enumerate() {
                let file_path = saved.file_path.map(PathBuf::from);
                let mut tab_chart = if !saved.dirty {
                    if let Some(ref p) = file_path {
                        std::fs::read_to_string(p)
                            .ok()
                            .and_then(|raw| serde_json::from_str::<Chart>(&raw).ok())
                            .map(|mut c| {
                                c.sanitize_loaded();
                                c
                            })
                            .unwrap_or(saved.chart)
                    } else {
                        saved.chart
                    }
                } else {
                    any_recovered_dirty = true;
                    saved.chart
                };
                tab_chart.sanitize_loaded();

                let mut tab_sim = SimState::default();
                tab_sim.apply_settings(&settings);
                tab_sim.init(&tab_chart);

                let mut tab_canvas = CanvasController::default();
                tab_canvas.snap_to_grid = settings.snap_to_grid;
                tab_canvas.pan = saved.pan;
                tab_canvas.zoom = saved.zoom;

                let rev = if saved.dirty { 2 } else { 1 };
                let selected_tt = tab_chart.truth_tables.first().map(|t| t.id);
                let selected_scenario = tab_chart.scenarios.first().map(|s| s.id);
                let doc = ChartDocument {
                    chart: tab_chart,
                    sim: tab_sim,
                    canvas: tab_canvas,
                    undo_stack: Vec::new(),
                    redo_stack: Vec::new(),
                    chart_rev: rev,
                    saved_chart_rev: 1,
                    file_path,
                    selected_tt,
                    selected_scenario,
                    scenario_reports: HashMap::new(),
                    active_tab: WorkspaceTab::Chart,
                    hidden_signals: HashSet::new(),
                };
                let slot_id = (idx + 1) as u64;
                if idx == active_idx {
                    active_doc = Some(doc);
                    slots.push(ChartDocSlot {
                        id: slot_id,
                        inactive: None,
                    });
                } else {
                    slots.push(ChartDocSlot {
                        id: slot_id,
                        inactive: Some(Box::new(doc)),
                    });
                }
            }

            let active = active_doc.unwrap();
            let next_id = (slots.len() + 1) as u64;
            let banner = if !session.clean_shutdown && any_recovered_dirty {
                Some("Recovered unsaved workspace from previous session".to_string())
            } else {
                None
            };
            (
                slots,
                active_idx,
                next_id,
                active.file_path,
                active.chart,
                active.sim,
                active.canvas,
                active.chart_rev,
                active.saved_chart_rev,
                banner,
            )
        } else {
            let chart = Chart::blank();
            let mut sim = SimState::default();
            sim.apply_settings(&settings);
            sim.init(&chart);
            let mut canvas = CanvasController::default();
            canvas.snap_to_grid = settings.snap_to_grid;
            (
                vec![ChartDocSlot {
                    id: 1,
                    inactive: None,
                }],
                0,
                2,
                None,
                chart,
                sim,
                canvas,
                1,
                1,
                None,
            )
        };
        let diagnostics = analyze_chart(&chart);

        let state_name = cx.new(|cx| TextInput::new(cx, "State name", false, false));
        let state_actions = cx.new(|cx| {
            TextInput::new(cx, "entry: ...\nduring: ...\nexit: ...", true, true)
        });
        let transition_label = cx.new(|cx| TextInput::new(cx, "event [cond] {c} / {t}", false, true));
        let chart_name = cx.new(|cx| TextInput::new(cx, "Chart name", false, false));
        let note_text = cx.new(|cx| TextInput::new(cx, "Annotation note...", true, false));
        let new_event_name = cx.new(|cx| TextInput::new(cx, "EVENT_NAME", false, true));
        let new_symbol_name = cx.new(|cx| TextInput::new(cx, "symbol_name", false, true));
        let inline_input = cx.new(|cx| TextInput::new(cx, "Edit...", false, false));
        let find_input = cx.new(|cx| TextInput::new(cx, "Find state, transition, event, symbol...", false, false));

        let tt_name = cx.new(|cx| TextInput::new(cx, "Truth table name", false, true));
        let tt_desc = cx.new(|cx| TextInput::new(cx, "Description", false, false));
        let cond_desc = cx.new(|cx| TextInput::new(cx, "Condition description", false, false));
        let cond_expr = cx.new(|cx| TextInput::new(cx, "Condition expression", false, true));
        let act_desc = cx.new(|cx| TextInput::new(cx, "Action description", false, false));
        let act_stmts = cx.new(|cx| TextInput::new(cx, "Action statements", false, true));
        if let Some(tt) = chart.truth_tables.first() {
            tt_name.update(cx, |i, cx| i.set_text_silent(tt.name.clone(), cx));
            tt_desc.update(cx, |i, cx| i.set_text_silent(tt.description.clone(), cx));
        }

        let scenario_name = cx.new(|cx| TextInput::new(cx, "Scenario name", false, false));
        let step_tick = cx.new(|cx| TextInput::new(cx, "1", false, true));
        let step_var = cx.new(|cx| TextInput::new(cx, "var", false, true));
        let step_val = cx.new(|cx| TextInput::new(cx, "val", false, true));
        let step_event = cx.new(|cx| TextInput::new(cx, "EVENT", false, true));
        let assert_tick = cx.new(|cx| TextInput::new(cx, "2", false, true));
        let assert_desc = cx.new(|cx| TextInput::new(cx, "Description", false, false));
        let assert_expr = cx.new(|cx| TextInput::new(cx, "in(State)", false, true));
        if let Some(sc) = chart.scenarios.first() {
            scenario_name.update(cx, |i, cx| i.set_text_silent(sc.name.clone(), cx));
        }

        chart_name.update(cx, |inp, cx| inp.set_text_silent(chart.name.clone(), cx));

        cx.subscribe(&state_name, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Selection::State(sid) = this.canvas.selection {
                    if let Some(st) = this.chart.state_mut(sid) {
                        st.name = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&state_actions, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Selection::State(sid) = this.canvas.selection {
                    if let Some(st) = this.chart.state_mut(sid) {
                        st.actions_text = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&transition_label, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Selection::Transition(tid) = this.canvas.selection {
                    if let Some(tr) = this.chart.transition_mut(tid) {
                        tr.label = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&chart_name, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                this.chart.name = txt.clone();
                this.chart_rev += 1;
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&note_text, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Selection::Note(nid) = this.canvas.selection {
                    if let Some(n) = this.chart.note_mut(nid) {
                        n.text = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&new_event_name, |this, _, ev, cx| {
            if let TextInputEvent::Submitted = ev {
                this.add_event(cx);
            }
        })
        .detach();

        cx.subscribe(&new_symbol_name, |this, _, ev, cx| {
            if let TextInputEvent::Submitted = ev {
                this.add_symbol(cx);
            }
        })
        .detach();

        cx.subscribe(&inline_input, |this, _, ev, cx| {
            if let TextInputEvent::Submitted = ev {
                this.commit_inline_edit(cx);
            }
        })
        .detach();

        cx.subscribe(&find_input, |this, _, ev, cx| {
            match ev {
                TextInputEvent::Changed(_) => {
                    cx.notify();
                }
                TextInputEvent::Submitted => {
                    this.jump_to_first_find_match(cx);
                }
            }
        })
        .detach();

        cx.subscribe(&tt_name, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Some(tt_id) = this.active_tt_id() {
                    if let Some(tt) = this.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
                        tt.name = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&tt_desc, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Some(tt_id) = this.active_tt_id() {
                    if let Some(tt) = this.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
                        tt.description = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&cond_desc, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let (Some(tt_id), Some(idx)) = (this.active_tt_id(), this.tt_inputs.selected_cond) {
                    if let Some(tt) = this.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
                        if let Some(cond) = tt.conditions.get_mut(idx) {
                            cond.description = txt.clone();
                            this.on_chart_mutated();
                            cx.notify();
                        }
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&cond_expr, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let (Some(tt_id), Some(idx)) = (this.active_tt_id(), this.tt_inputs.selected_cond) {
                    if let Some(tt) = this.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
                        if let Some(cond) = tt.conditions.get_mut(idx) {
                            cond.expression = txt.clone();
                            this.on_chart_mutated();
                            cx.notify();
                        }
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&act_desc, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let (Some(tt_id), Some(idx)) = (this.active_tt_id(), this.tt_inputs.selected_action) {
                    if let Some(tt) = this.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
                        if let Some(act) = tt.actions.get_mut(idx) {
                            act.description = txt.clone();
                            this.on_chart_mutated();
                            cx.notify();
                        }
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&act_stmts, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let (Some(tt_id), Some(idx)) = (this.active_tt_id(), this.tt_inputs.selected_action) {
                    if let Some(tt) = this.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
                        if let Some(act) = tt.actions.get_mut(idx) {
                            act.statements = txt.clone();
                            this.on_chart_mutated();
                            cx.notify();
                        }
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&scenario_name, |this, _, ev, cx| {
            if let TextInputEvent::Changed(txt) = ev {
                if let Some(sid) = this.active_scenario_id() {
                    if let Some(sc) = this.chart.scenarios.iter_mut().find(|s| s.id == sid) {
                        sc.name = txt.clone();
                        this.on_chart_mutated();
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        let code_lang = match settings.default_code_lang {
            DefaultCodeLang::C99 => CodeLang::C99,
            DefaultCodeLang::Rust => CodeLang::Rust,
        };
        let selected_tt = chart.truth_tables.first().map(|t| t.id);
        let selected_scenario = chart.scenarios.first().map(|s| s.id);
        let initial_code = match code_lang {
            CodeLang::C99 => crate::codegen::generate_c(&chart),
            CodeLang::Rust => crate::codegen::generate_rust(&chart),
        };

        let onboarding = if !settings.onboarding_completed {
            OnboardingState::open_with(&settings)
        } else {
            OnboardingState::closed(&settings)
        };

        let app = Self {
            docs,
            active_doc_idx,
            next_doc_id,
            current_file_path,
            chart,
            sim,
            settings,
            settings_window: None,
            popout_windows: HashMap::new(),
            open_menu: None,
            open_submenu: None,
            canvas,
            root_focus,
            canvas_focus: cx.focus_handle(),
            active_tab: WorkspaceTab::Chart,
            drawer_tab: DrawerTab::Trace,
            drawer_open: true,
            left_pane_open: true,
            right_pane_open: true,
            sim_running: false,
            sim_speed: SimSpeed::Hz2,
            sim_task: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            chart_rev,
            saved_chart_rev,
            pending_close_tab: None,
            cached_code: (chart_rev, code_lang, initial_code),
            clipboard: ChartClipboard::default(),
            diagnostics,
            selected_tt,
            tt_inputs: TruthTableInputs {
                selected_cond: None,
                selected_action: None,
                tt_name,
                tt_desc,
                cond_desc,
                cond_expr,
                act_desc,
                act_stmts,
            },
            selected_scenario,
            scenario_reports: HashMap::new(),
            harness_inputs: HarnessInputs {
                scenario_name,
                step_tick,
                step_var,
                step_val,
                step_event,
                assert_tick,
                assert_desc,
                assert_expr,
            },
            code_lang,
            status_banner,
            hidden_signals: HashSet::new(),
            inputs: InspectorInputs {
                state_name,
                state_actions,
                transition_label,
                chart_name,
                note_text,
                new_event_name,
                new_symbol_name,
                new_symbol_scope: SymbolScope::Input,
                new_symbol_type: DataType::Float,
            },
            inline_edit: None,
            inline_input,
            find_open: false,
            find_input,
            history_open: false,
            history_entries: Vec::new(),
            history_diff: None,
            slx_export_picker: None,
            onboarding,
            autosave_dirty: false,
            autosave_task: None,
            pending_focus_canvas: false,
            pending_focus_find: false,
        };
        app.persist_session_now(false);
        app
    }

    fn active_tt_id(&self) -> Option<TruthTableId> {
        self.selected_tt
            .or_else(|| self.chart.truth_tables.first().map(|t| t.id))
    }

    fn active_scenario_id(&self) -> Option<u64> {
        self.selected_scenario
            .or_else(|| self.chart.scenarios.first().map(|s| s.id))
    }

    fn apply_and_save_settings(&mut self) {
        theme::set_mode(self.settings.theme);
        self.canvas.snap_to_grid = self.settings.snap_to_grid;
        self.sim.apply_settings(&self.settings);
        let _ = self.settings.save();
    }

    fn sync_system_menus(&self, cx: &mut Context<Self>) {
        cx.set_menus(build_app_menus(&self.settings.recent_files));
    }

    fn clear_recent_files(&mut self, cx: &mut Context<Self>) {
        self.settings.clear_recent_files();
        let _ = self.settings.save();
        self.sync_system_menus(cx);
        self.status_banner = Some("Cleared recent files".into());
        cx.notify();
    }

    fn on_chart_mutated(&mut self) {
        self.chart_rev += 1;
        self.pending_close_tab = None;
        self.autosave_dirty = true;
        self.refresh_diagnostics();
        if self.settings.auto_reset_on_edit {
            self.stop_sim();
            self.sim.init(&self.chart);
        }
    }

    fn build_session_state(&self, clean_shutdown: bool) -> SessionState {
        let mut tabs = Vec::with_capacity(self.docs.len());
        for (idx, slot) in self.docs.iter().enumerate() {
            if idx == self.active_doc_idx {
                tabs.push(SavedTabState {
                    chart: self.chart.clone(),
                    file_path: self
                        .current_file_path
                        .as_ref()
                        .map(|p| p.display().to_string()),
                    dirty: self.chart_rev != self.saved_chart_rev,
                    pan: self.canvas.pan,
                    zoom: self.canvas.zoom,
                });
            } else if let Some(doc) = slot.inactive.as_deref() {
                tabs.push(SavedTabState {
                    chart: doc.chart.clone(),
                    file_path: doc.file_path.as_ref().map(|p| p.display().to_string()),
                    dirty: doc.chart_rev != doc.saved_chart_rev,
                    pan: doc.canvas.pan,
                    zoom: doc.canvas.zoom,
                });
            }
        }
        SessionState {
            version: SESSION_VERSION,
            saved_at_unix: now_unix_secs(),
            clean_shutdown,
            active_tab_idx: self.active_doc_idx.min(tabs.len().saturating_sub(1)),
            tabs,
        }
    }

    fn persist_session_now(&self, clean_shutdown: bool) {
        if !clean_shutdown && !self.settings.autosave_enabled {
            return;
        }
        let session = self.build_session_state(clean_shutdown);
        let _ = save_session(&session);
    }

    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        if !self.settings.autosave_enabled {
            self.autosave_task = None;
            return;
        }
        self.autosave_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |app, cx| {
                app.persist_session_now(false);
                if app.settings.autosave_enabled && app.settings.auto_snapshot_interval_mins > 0 {
                    let interval_secs = u64::from(app.settings.auto_snapshot_interval_mins) * 60;
                    if let Ok(Some(_)) = maybe_record_periodic_snapshot(
                        app.current_file_path.as_deref(),
                        &app.chart,
                        interval_secs,
                    ) {
                        if app.history_open {
                            app.refresh_history_entries();
                            cx.notify();
                        }
                    }
                }
                app.autosave_task = None;
            });
        }));
    }

    fn refresh_history_entries(&mut self) {
        self.history_entries =
            list_snapshots(self.current_file_path.as_deref(), &self.chart.name);
    }

    fn open_version_history(&mut self, cx: &mut Context<Self>) {
        self.refresh_history_entries();
        self.history_diff = None;
        self.history_open = true;
        self.find_open = false;
        cx.notify();
    }

    fn inspect_snapshot_diff(&mut self, snapshot_id: &str, cx: &mut Context<Self>) {
        if self
            .history_diff
            .as_ref()
            .is_some_and(|(id, _, _)| id == snapshot_id)
        {
            self.history_diff = None;
            cx.notify();
            return;
        }
        match load_snapshot(
            self.current_file_path.as_deref(),
            &self.chart.name,
            snapshot_id,
        ) {
            Ok(snap) => {
                let diff = diff_charts(&snap.chart, &self.chart);
                let label = format!(
                    "{} ({})",
                    snap.meta.reason,
                    format_snapshot_time(snap.meta.timestamp_unix, now_unix_secs())
                );
                self.history_diff = Some((snapshot_id.to_string(), label, diff));
            }
            Err(e) => {
                self.status_banner = Some(format!("Diff failed: {}", e));
            }
        }
        cx.notify();
    }

    fn save_manual_snapshot(&mut self, cx: &mut Context<Self>) {
        match record_snapshot(
            self.current_file_path.as_deref(),
            &self.chart,
            "Manual snapshot",
            true,
        ) {
            Ok(_) => {
                self.refresh_history_entries();
                self.status_banner = Some(format!("Saved snapshot of '{}'", self.chart.name));
            }
            Err(e) => {
                self.status_banner = Some(format!("Snapshot failed: {}", e));
            }
        }
        cx.notify();
    }

    fn restore_snapshot(&mut self, snapshot_id: &str, cx: &mut Context<Self>) {
        match load_snapshot(
            self.current_file_path.as_deref(),
            &self.chart.name,
            snapshot_id,
        ) {
            Ok(snap) => {
                let _ = record_snapshot(
                    self.current_file_path.as_deref(),
                    &self.chart,
                    "Before restore",
                    false,
                );
                self.stop_sim();
                self.push_undo();
                self.chart = snap.chart;
                self.canvas.selection = Selection::None;
                self.canvas.multi_selected.clear();
                self.canvas.view_root = None;
                self.selected_tt = self.chart.truth_tables.first().map(|t| t.id);
                self.selected_scenario = self.chart.scenarios.first().map(|s| s.id);
                self.scenario_reports.clear();
                self.sim.init(&self.chart);
                self.canvas.fit_to_chart(&self.chart);
                self.sync_inspector_inputs(cx);
                self.sync_tt_inputs(cx);
                self.on_chart_mutated();
                self.persist_session_now(false);
                self.refresh_history_entries();
                self.history_open = false;
                self.status_banner = Some(format!(
                    "Restored snapshot ({}) — Ctrl+Z to undo",
                    snap.meta.reason
                ));
            }
            Err(e) => {
                self.status_banner = Some(format!("Restore failed: {}", e));
            }
        }
        cx.notify();
    }

    fn open_snapshot_in_tab(&mut self, snapshot_id: &str, cx: &mut Context<Self>) {
        match load_snapshot(
            self.current_file_path.as_deref(),
            &self.chart.name,
            snapshot_id,
        ) {
            Ok(snap) => {
                let mut chart = snap.chart;
                chart.name = format!("{}_snapshot", chart.name);
                self.history_open = false;
                self.open_chart_in_tab(
                    chart,
                    None,
                    format!("Opened snapshot ({}) in new tab", snap.meta.reason),
                    cx,
                );
            }
            Err(e) => {
                self.status_banner = Some(format!("Open snapshot failed: {}", e));
                cx.notify();
            }
        }
    }

    fn pan_to_world(&mut self, world: Vec2) {
        let b = self.canvas.last_bounds.get();
        let vw = theme::px_f(b.size.width).max(200.0);
        let vh = theme::px_f(b.size.height).max(200.0);
        self.canvas.pan = Vec2::new(
            vw * 0.5 - world.x * self.canvas.zoom,
            vh * 0.5 - world.y * self.canvas.zoom,
        );
    }

    fn alloc_doc_id(&mut self) -> u64 {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        id
    }

    fn tab_title(&self, idx: usize) -> String {
        let name = if idx == self.active_doc_idx {
            self.chart.name.as_str()
        } else if let Some(doc) = self.docs.get(idx).and_then(|s| s.inactive.as_deref()) {
            doc.chart.name.as_str()
        } else {
            ""
        };
        if name.trim().is_empty() {
            "Untitled".to_string()
        } else {
            name.to_string()
        }
    }

    fn tab_is_dirty(&self, idx: usize) -> bool {
        if idx == self.active_doc_idx {
            self.chart_rev != self.saved_chart_rev
        } else if let Some(doc) = self.docs.get(idx).and_then(|s| s.inactive.as_deref()) {
            doc.chart_rev != doc.saved_chart_rev
        } else {
            false
        }
    }

    fn is_untouched_blank_tab(&self) -> bool {
        self.chart_rev == self.saved_chart_rev
            && self.current_file_path.is_none()
            && self.chart.states.is_empty()
            && self.chart.transitions.is_empty()
            && self.chart.junctions.is_empty()
            && self.chart.notes.is_empty()
            && self.chart.truth_tables.is_empty()
            && self.chart.scenarios.is_empty()
    }

    fn next_untitled_name(&self) -> String {
        let used: HashSet<String> = (0..self.docs.len()).map(|i| self.tab_title(i)).collect();
        if !used.contains("Untitled_Chart") {
            return "Untitled_Chart".to_string();
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("Untitled_Chart_{}", n);
            if !used.contains(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    fn make_fresh_document(&self, chart: Chart, file_path: Option<PathBuf>) -> ChartDocument {
        let mut sim = SimState::default();
        sim.apply_settings(&self.settings);
        sim.init(&chart);
        let mut canvas = CanvasController::default();
        canvas.snap_to_grid = self.settings.snap_to_grid;
        canvas.last_bounds.set(self.canvas.last_bounds.get());
        canvas.fit_to_chart(&chart);
        let selected_tt = chart.truth_tables.first().map(|t| t.id);
        let selected_scenario = chart.scenarios.first().map(|s| s.id);
        ChartDocument {
            chart,
            sim,
            canvas,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            chart_rev: 1,
            saved_chart_rev: 1,
            file_path,
            selected_tt,
            selected_scenario,
            scenario_reports: HashMap::new(),
            active_tab: WorkspaceTab::Chart,
            hidden_signals: HashSet::new(),
        }
    }

    fn park_active_doc(&mut self) {
        let mut parked_canvas = std::mem::take(&mut self.canvas);
        parked_canvas.drag = DragOp::None;
        parked_canvas.context_menu = None;
        let doc = ChartDocument {
            chart: std::mem::take(&mut self.chart),
            sim: std::mem::take(&mut self.sim),
            canvas: parked_canvas,
            undo_stack: std::mem::take(&mut self.undo_stack),
            redo_stack: std::mem::take(&mut self.redo_stack),
            chart_rev: self.chart_rev,
            saved_chart_rev: self.saved_chart_rev,
            file_path: self.current_file_path.take(),
            selected_tt: self.selected_tt.take(),
            selected_scenario: self.selected_scenario.take(),
            scenario_reports: std::mem::take(&mut self.scenario_reports),
            active_tab: self.active_tab,
            hidden_signals: std::mem::take(&mut self.hidden_signals),
        };
        if let Some(slot) = self.docs.get_mut(self.active_doc_idx) {
            slot.inactive = Some(Box::new(doc));
        }
    }

    fn install_doc(&mut self, mut doc: ChartDocument, cx: &mut Context<Self>) {
        doc.canvas.snap_to_grid = self.settings.snap_to_grid;
        doc.canvas.drag = DragOp::None;
        doc.canvas.context_menu = None;
        self.chart = doc.chart;
        self.sim = doc.sim;
        self.canvas = doc.canvas;
        self.undo_stack = doc.undo_stack;
        self.redo_stack = doc.redo_stack;
        self.chart_rev = doc.chart_rev;
        self.saved_chart_rev = doc.saved_chart_rev;
        self.current_file_path = doc.file_path;
        self.selected_tt = doc.selected_tt;
        self.selected_scenario = doc.selected_scenario;
        self.scenario_reports = doc.scenario_reports;
        self.active_tab = doc.active_tab;
        self.hidden_signals = doc.hidden_signals;
        self.pending_close_tab = None;
        self.cached_code.0 = 0;
        self.sync_inspector_inputs(cx);
        self.sync_tt_inputs(cx);
        self.refresh_diagnostics();
    }

    fn switch_to_tab(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx == self.active_doc_idx || idx >= self.docs.len() {
            return;
        }
        if self.inline_edit.is_some() {
            self.commit_inline_edit(cx);
        }
        self.stop_sim();
        self.park_active_doc();
        self.active_doc_idx = idx;
        if let Some(doc) = self.docs[idx].inactive.take() {
            self.install_doc(*doc, cx);
        }
        if self.history_open {
            self.refresh_history_entries();
            self.history_diff = None;
        }
        self.persist_session_now(false);
        cx.notify();
    }

    fn open_chart_in_tab(
        &mut self,
        chart: Chart,
        file_path: Option<PathBuf>,
        status: String,
        cx: &mut Context<Self>,
    ) {
        if self.inline_edit.is_some() {
            self.commit_inline_edit(cx);
        }
        // If this file is already open in a tab, switch to it instead of duplicating.
        if let Some(ref target_path) = file_path {
            if self.current_file_path.as_ref() == Some(target_path) {
                self.status_banner = Some(status);
                cx.notify();
                return;
            }
            if let Some(existing_idx) = self.docs.iter().enumerate().find_map(|(i, slot)| {
                slot.inactive
                    .as_deref()
                    .and_then(|d| d.file_path.as_ref())
                    .filter(|p| *p == target_path)
                    .map(|_| i)
            }) {
                self.switch_to_tab(existing_idx, cx);
                self.status_banner = Some(format!("Switched to {}", target_path.display()));
                cx.notify();
                return;
            }
        }

        self.stop_sim();
        let doc = self.make_fresh_document(chart, file_path);
        if self.is_untouched_blank_tab() {
            self.install_doc(doc, cx);
        } else {
            self.park_active_doc();
            let id = self.alloc_doc_id();
            self.docs.push(ChartDocSlot { id, inactive: None });
            self.active_doc_idx = self.docs.len() - 1;
            self.install_doc(doc, cx);
        }
        self.status_banner = Some(status);
        self.persist_session_now(false);
        cx.notify();
    }

    fn close_tab(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.docs.len() {
            return;
        }
        let slot_id = self.docs[idx].id;
        if self.tab_is_dirty(idx) {
            self.pending_close_tab = Some(slot_id);
            cx.notify();
            return;
        }
        self.force_close_tab_by_id(slot_id, cx);
    }

    fn force_close_tab_by_id(&mut self, slot_id: u64, cx: &mut Context<Self>) {
        self.pending_close_tab = None;
        let Some(idx) = self.docs.iter().position(|s| s.id == slot_id) else {
            return;
        };

        if self.docs.len() == 1 {
            if self.inline_edit.is_some() {
                self.commit_inline_edit(cx);
            }
            self.stop_sim();
            let doc = self.make_fresh_document(Chart::blank(), None);
            self.install_doc(doc, cx);
            self.status_banner = Some("Reset to blank chart".to_string());
            self.persist_session_now(false);
            cx.notify();
            return;
        }

        if idx == self.active_doc_idx {
            if self.inline_edit.is_some() {
                self.commit_inline_edit(cx);
            }
            self.stop_sim();
            self.docs.remove(idx);
            let next_idx = idx.min(self.docs.len() - 1);
            self.active_doc_idx = next_idx;
            if let Some(doc) = self.docs[next_idx].inactive.take() {
                self.install_doc(*doc, cx);
            }
        } else {
            self.docs.remove(idx);
            if idx < self.active_doc_idx {
                self.active_doc_idx -= 1;
            }
        }
        self.persist_session_now(false);
        cx.notify();
    }

    fn save_and_close_tab(&mut self, slot_id: u64, cx: &mut Context<Self>) {
        self.pending_close_tab = None;
        let Some(idx) = self.docs.iter().position(|s| s.id == slot_id) else {
            return;
        };
        if idx != self.active_doc_idx {
            self.switch_to_tab(idx, cx);
        }
        if let Some(path) = self.current_file_path.clone() {
            self.save_chart_to_path(path, cx);
            if self.chart_rev == self.saved_chart_rev {
                self.force_close_tab_by_id(slot_id, cx);
            }
        } else {
            let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let suggested =
                format!("{}.sf.json", crate::codegen::sanitize_filename(&self.chart.name));
            let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(path))) = rx.await {
                    let _ = this.update(cx, |app, cx| {
                        app.save_chart_to_path(path, cx);
                        if app.chart_rev == app.saved_chart_rev {
                            app.force_close_tab_by_id(slot_id, cx);
                        }
                    });
                }
            })
            .detach();
        }
    }

    fn commit_inline_edit(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.inline_edit.take() else {
            return;
        };
        let txt = self.inline_input.read(cx).text().to_string();
        match target {
            InlineEditTarget::StateName(sid) => {
                let trimmed = txt.trim().to_string();
                if !trimmed.is_empty() {
                    self.push_undo();
                    if let Some(st) = self.chart.state_mut(sid) {
                        st.name = trimmed;
                    }
                    self.sync_inspector_inputs(cx);
                    self.on_chart_mutated();
                }
            }
            InlineEditTarget::TransitionLabel(tid) => {
                self.push_undo();
                if let Some(tr) = self.chart.transition_mut(tid) {
                    tr.label = txt.trim().to_string();
                }
                self.sync_inspector_inputs(cx);
                self.on_chart_mutated();
            }
        }
        self.pending_focus_canvas = true;
        cx.notify();
    }

    fn auto_layout_chart(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.auto_layout();
        self.canvas.fit_to_chart(&self.chart);
        self.on_chart_mutated();
        self.status_banner = Some("Auto-arranged chart layout".to_string());
        cx.notify();
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(self.chart.clone());
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.chart.clone());
            self.chart = prev;
            if let Some(vr) = self.canvas.view_root {
                if self.chart.state(vr).is_none() {
                    self.canvas.view_root = None;
                }
            }
            self.canvas.selection = Selection::None;
            self.canvas.multi_selected.clear();
            self.canvas.context_menu = None;
            self.sync_inspector_inputs(cx);
            self.sync_tt_inputs(cx);
            self.on_chart_mutated();
            cx.notify();
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.chart.clone());
            self.chart = next;
            if let Some(vr) = self.canvas.view_root {
                if self.chart.state(vr).is_none() {
                    self.canvas.view_root = None;
                }
            }
            self.canvas.selection = Selection::None;
            self.canvas.multi_selected.clear();
            self.canvas.context_menu = None;
            self.sync_inspector_inputs(cx);
            self.sync_tt_inputs(cx);
            self.on_chart_mutated();
            cx.notify();
        }
    }

    fn sync_tt_inputs(&mut self, cx: &mut Context<Self>) {
        self.tt_inputs.selected_cond = None;
        self.tt_inputs.selected_action = None;
        let active_id = self.active_tt_id();
        self.selected_tt = active_id;
        if let Some(tt) = active_id.and_then(|id| self.chart.truth_tables.iter().find(|t| t.id == id)) {
            let n = tt.name.clone();
            let d = tt.description.clone();
            self.tt_inputs.tt_name.update(cx, |i, cx| i.set_text_silent(n, cx));
            self.tt_inputs.tt_desc.update(cx, |i, cx| i.set_text_silent(d, cx));
        } else {
            self.tt_inputs.tt_name.update(cx, |i, cx| i.set_text_silent("", cx));
            self.tt_inputs.tt_desc.update(cx, |i, cx| i.set_text_silent("", cx));
        }
    }

    fn refresh_diagnostics(&mut self) {
        self.diagnostics = analyze_chart(&self.chart);
    }

    fn trace_line(entry: &crate::sim::TraceEntry) -> String {
        format!("T{:03} ({:.1}s)  {}", entry.tick, entry.time, entry.message)
    }

    fn diag_line(d: &Diagnostic) -> String {
        format!("[{:?}] {}", d.severity, d.message)
    }

    fn copy_text_to_clipboard(&mut self, text: String, what: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.status_banner = Some(format!("Copied {what} to clipboard"));
        cx.notify();
    }

    fn copy_drawer_contents(&mut self, cx: &mut Context<Self>) {
        match self.drawer_tab {
            DrawerTab::Trace => {
                let text = self
                    .sim
                    .trace
                    .iter()
                    .map(Self::trace_line)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.copy_text_to_clipboard(text, "execution trace", cx);
            }
            DrawerTab::Diagnostics => {
                let text = if self.diagnostics.is_empty() {
                    "No errors or warnings detected in chart.".to_string()
                } else {
                    self.diagnostics
                        .iter()
                        .map(Self::diag_line)
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                self.copy_text_to_clipboard(text, "diagnostics", cx);
            }
            DrawerTab::MiniScope => {}
        }
    }

    fn sync_inspector_inputs(&mut self, cx: &mut Context<Self>) {
        match self.canvas.selection {
            Selection::State(sid) => {
                if let Some(st) = self.chart.state(sid) {
                    let n = st.name.clone();
                    let a = st.actions_text.clone();
                    self.inputs.state_name.update(cx, |i, cx| i.set_text_silent(n, cx));
                    self.inputs.state_actions.update(cx, |i, cx| i.set_text_silent(a, cx));
                }
            }
            Selection::Transition(tid) => {
                if let Some(tr) = self.chart.transition(tid) {
                    let l = tr.label.clone();
                    self.inputs
                        .transition_label
                        .update(cx, |i, cx| i.set_text_silent(l, cx));
                }
            }
            Selection::Note(nid) => {
                if let Some(n) = self.chart.note(nid) {
                    let txt = n.text.clone();
                    self.inputs.note_text.update(cx, |i, cx| i.set_text_silent(txt, cx));
                }
            }
            Selection::None | Selection::Junction(_) => {
                let cn = self.chart.name.clone();
                self.inputs.chart_name.update(cx, |i, cx| i.set_text_silent(cn, cx));
            }
        }
    }

    fn select(&mut self, sel: Selection, cx: &mut Context<Self>) {
        self.canvas.selection = sel;
        self.canvas.context_menu = None;
        if let Selection::State(sid) = sel {
            if !self.canvas.multi_selected.contains(&sid) {
                self.canvas.multi_selected.clear();
                self.canvas.multi_selected.insert(sid);
            }
        } else {
            self.canvas.multi_selected.clear();
        }
        self.sync_inspector_inputs(cx);
        cx.notify();
    }

    fn new_blank_chart(&mut self, cx: &mut Context<Self>) {
        if self.inline_edit.is_some() {
            self.commit_inline_edit(cx);
        }
        self.stop_sim();
        let mut chart = Chart::blank();
        chart.name = self.next_untitled_name();
        let doc = self.make_fresh_document(chart, None);
        self.park_active_doc();
        let id = self.alloc_doc_id();
        self.docs.push(ChartDocSlot { id, inactive: None });
        self.active_doc_idx = self.docs.len() - 1;
        self.install_doc(doc, cx);
        self.status_banner = Some(format!("Created new tab '{}'", self.chart.name));
        self.persist_session_now(false);
        cx.notify();
    }

    fn load_preset(&mut self, idx: usize, cx: &mut Context<Self>) {
        let presets = all_presets();
        if let Some(chart) = presets.into_iter().nth(idx) {
            let name = chart.name.clone();
            self.open_chart_in_tab(chart, None, format!("Opened example '{}'", name), cx);
        }
    }

    fn save_chart_to_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        match serde_json::to_string_pretty(&self.chart) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    self.status_banner = Some(format!("Save failed: {}", e));
                } else {
                    self.current_file_path = Some(path.clone());
                    self.settings.chart_file_path = path.display().to_string();
                    self.settings.record_recent_file(path.display().to_string());
                    let _ = self.settings.save();
                    self.sync_system_menus(cx);
                    self.saved_chart_rev = self.chart_rev;
                    self.pending_close_tab = None;
                    let _ = record_snapshot(Some(&path), &self.chart, "Saved", false);
                    if self.history_open {
                        self.refresh_history_entries();
                    }
                    self.persist_session_now(false);
                    self.status_banner = Some(format!("Saved {}", path.display()));
                }
            }
            Err(e) => self.status_banner = Some(format!("Serialize error: {}", e)),
        }
        cx.notify();
    }

    fn save_chart_json(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.current_file_path.clone() {
            self.save_chart_to_path(path, cx);
        } else {
            self.prompt_save_as(cx);
        }
    }

    fn prompt_save_as(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = format!("{}.sf.json", crate::codegen::sanitize_filename(&self.chart.name));
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    app.save_chart_to_path(path, cx);
                });
            }
        })
        .detach();
    }

    fn load_chart_from_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<Chart>(&json) {
                Ok(mut chart) => {
                    chart.sanitize_loaded();
                    let status = format!("Loaded {}", path.display());
                    self.open_chart_in_tab(chart, Some(path.clone()), status, cx);
                    self.settings.chart_file_path = path.display().to_string();
                    self.settings.record_recent_file(path.display().to_string());
                    let _ = self.settings.save();
                    self.sync_system_menus(cx);
                }
                Err(e) => self.status_banner = Some(format!("Invalid JSON: {}", e)),
            },
            Err(e) => self.status_banner = Some(format!("Load failed: {}", e)),
        }
        cx.notify();
    }

    fn prompt_open_chart(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open StateForge Chart (.sf.json)".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |app, cx| {
                        app.load_chart_from_path(path, cx);
                    });
                }
            }
        })
        .detach();
    }

    fn prompt_import_slx(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import Simulink .slx Chart".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |app, cx| {
                        match import_slx_all_file(&path) {
                            Ok(charts) => {
                                let count = charts.len();
                                let mut total_params = 0usize;
                                let mut param_sources: Vec<String> = Vec::new();
                                for mut chart in charts {
                                    let param_report =
                                        apply_companion_m_files_for_slx(&path, &mut chart);
                                    total_params += param_report.updated;
                                    for src in param_report.source_files {
                                        if !param_sources.contains(&src) {
                                            param_sources.push(src);
                                        }
                                    }
                                    let status = if count > 1 {
                                        format!(
                                            "Imported {} ({} charts)",
                                            path.display(),
                                            count
                                        )
                                    } else {
                                        format!("Imported {}", path.display())
                                    };
                                    app.open_chart_in_tab(chart, None, status, cx);
                                }
                                if total_params > 0 {
                                    app.status_banner = Some(format!(
                                        "Imported {} ({} chart{}, +{} params from {})",
                                        path.display(),
                                        count,
                                        if count == 1 { "" } else { "s" },
                                        total_params,
                                        param_sources.join(", ")
                                    ));
                                    cx.notify();
                                }
                            }
                            Err(e) => {
                                app.status_banner = Some(format!("SLX import error: {}", e));
                                cx.notify();
                            }
                        }
                    });
                }
            }
        })
        .detach();
    }

    fn prompt_import_params(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import MATLAB Parameter Script (.m)".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |app, cx| {
                        match parse_matlab_params_file(&path) {
                            Ok(params) if params.is_empty() => {
                                app.status_banner = Some(format!(
                                    "No scalar parameters found in {}",
                                    path.display()
                                ));
                            }
                            Ok(params) => {
                                app.push_undo();
                                let label = path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .map(String::from);
                                let report = apply_params_to_chart(
                                    &mut app.chart,
                                    &params,
                                    true,
                                    label,
                                );
                                app.on_chart_mutated();
                                app.sync_inspector_inputs(cx);
                                app.status_banner = Some(format!(
                                    "Imported {} ({} updated, {} added)",
                                    path.display(),
                                    report.updated,
                                    report.added
                                ));
                            }
                            Err(e) => {
                                app.status_banner = Some(e);
                            }
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn prompt_export_svg(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = format!("{}.svg", crate::codegen::sanitize_filename(&self.chart.name));
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    let svg = export_svg(&app.chart, &app.sim);
                    match std::fs::write(&path, svg) {
                        Ok(_) => app.status_banner = Some(format!("Exported {}", path.display())),
                        Err(e) => app.status_banner = Some(format!("SVG error: {}", e)),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn prompt_export_mermaid(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = format!("{}.mmd", crate::codegen::sanitize_filename(&self.chart.name));
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    let mmd = export_mermaid(&app.chart);
                    match std::fs::write(&path, mmd) {
                        Ok(_) => app.status_banner = Some(format!("Exported {}", path.display())),
                        Err(e) => app.status_banner = Some(format!("Mermaid error: {}", e)),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn prompt_export_slx(&mut self, cx: &mut Context<Self>) {
        if self.docs.len() <= 1 {
            let ids: HashSet<u64> = self.docs.iter().map(|s| s.id).collect();
            self.prompt_export_slx_for_slots(ids, cx);
            return;
        }
        // Default selection: all non-empty tabs, or the active tab if all are empty.
        let mut selected: HashSet<u64> = self
            .docs
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| {
                let c = if i == self.active_doc_idx {
                    &self.chart
                } else {
                    &slot.inactive.as_deref()?.chart
                };
                (!c.states.is_empty() || !c.transitions.is_empty() || !c.symbols.is_empty())
                    .then_some(slot.id)
            })
            .collect();
        if selected.is_empty() {
            if let Some(slot) = self.docs.get(self.active_doc_idx) {
                selected.insert(slot.id);
            }
        }
        self.slx_export_picker = Some(selected);
        cx.notify();
    }

    fn prompt_export_slx_for_slots(&mut self, selected_ids: HashSet<u64>, cx: &mut Context<Self>) {
        let selected_charts: Vec<Chart> = self
            .docs
            .iter()
            .enumerate()
            .filter(|(_, slot)| selected_ids.contains(&slot.id))
            .filter_map(|(i, slot)| {
                if i == self.active_doc_idx {
                    Some(self.chart.clone())
                } else {
                    slot.inactive.as_deref().map(|d| d.chart.clone())
                }
            })
            .collect();
        if selected_charts.is_empty() {
            self.status_banner = Some("Select at least one chart to export".to_string());
            cx.notify();
            return;
        }
        self.slx_export_picker = None;
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = if selected_charts.len() == 1 {
            format!(
                "{}.slx",
                crate::codegen::sanitize_filename(&selected_charts[0].name)
            )
        } else {
            "stateforge_charts.slx".to_string()
        };
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    let refs: Vec<&Chart> = selected_charts.iter().collect();
                    match export_slx_all_file(&refs, &path) {
                        Ok(_) => {
                            let n = refs.len();
                            app.status_banner = Some(if n == 1 {
                                format!("Exported {}", path.display())
                            } else {
                                format!("Exported {} charts to {}", n, path.display())
                            });
                        }
                        Err(e) => app.status_banner = Some(format!("SLX export error: {}", e)),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn prompt_export_scxml(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = format!("{}.scxml", crate::codegen::sanitize_filename(&self.chart.name));
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    let scxml = export_scxml(&app.chart);
                    match std::fs::write(&path, scxml) {
                        Ok(_) => app.status_banner = Some(format!("Exported {}", path.display())),
                        Err(e) => app.status_banner = Some(format!("SCXML export error: {}", e)),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn export_generated_code(&mut self, lang: CodeLang, cx: &mut Context<Self>) {
        let dir = self.settings.export_dir.trim();
        let dir = if dir.is_empty() { "generated" } else { dir };
        let _ = std::fs::create_dir_all(dir);
        let slug = crate::codegen::sanitize_filename(&self.chart.name);
        let (filename, code) = match lang {
            CodeLang::C99 => (
                format!("{}.c", slug),
                crate::codegen::generate_c(&self.chart),
            ),
            CodeLang::Rust => (
                format!("{}.rs", slug),
                crate::codegen::generate_rust(&self.chart),
            ),
        };
        let path = PathBuf::from(dir).join(filename);
        match std::fs::write(&path, code) {
            Ok(_) => self.status_banner = Some(format!("Exported {}", path.display())),
            Err(e) => self.status_banner = Some(format!("Export error: {}", e)),
        }
        cx.notify();
    }

    fn export_scope_csv(&mut self, cx: &mut Context<Self>) {
        let dir = self.settings.export_dir.trim();
        let dir = if dir.is_empty() { "generated" } else { dir };
        let _ = std::fs::create_dir_all(dir);
        let slug = crate::codegen::sanitize_filename(&self.chart.name);
        let path = PathBuf::from(dir).join(format!("{}_signals.csv", slug));
        let csv = self.sim.export_signals_csv(&self.chart);
        match std::fs::write(&path, csv) {
            Ok(_) => self.status_banner = Some(format!("Exported {}", path.display())),
            Err(e) => self.status_banner = Some(format!("CSV export error: {}", e)),
        }
        cx.notify();
    }

    fn handle_breakpoint_banner(&mut self) {
        if let Some(hit) = self.sim.hit_breakpoint {
            self.stop_sim();
            let msg = match hit {
                BreakpointHit::StateEntry(sid) => {
                    let name = self.chart.state(sid).map(|s| s.name.as_str()).unwrap_or("State");
                    format!("⏸ Entry breakpoint hit: {}", name)
                }
                BreakpointHit::StateExit(sid) => {
                    let name = self.chart.state(sid).map(|s| s.name.as_str()).unwrap_or("State");
                    format!("⏸ Exit breakpoint hit: {}", name)
                }
                BreakpointHit::Transition(tid) => {
                    let lbl = self.chart.transition(tid).map(|t| t.label.as_str()).unwrap_or("Transition");
                    format!("⏸ Transition breakpoint hit: {}", lbl)
                }
            };
            self.status_banner = Some(msg);
        }
    }

    fn stop_sim(&mut self) {
        self.sim_running = false;
        self.sim_task = None;
    }

    fn toggle_run(&mut self, cx: &mut Context<Self>) {
        if self.sim_running {
            self.stop_sim();
            cx.notify();
            return;
        }
        self.sim_running = true;
        let ms = self.sim_speed.ms();
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let res = this.update(cx, |app, cx| {
                    if !app.sim_running {
                        return false;
                    }
                    app.sim.step(&app.chart, None);
                    if app.sim.hit_breakpoint.is_some() {
                        app.handle_breakpoint_banner();
                        cx.notify();
                        return false;
                    }
                    cx.notify();
                    true
                });
                match res {
                    Ok(true) => {}
                    _ => break,
                }
            }
        });
        self.sim_task = Some(task);
        cx.notify();
    }

    fn step_once(&mut self, cx: &mut Context<Self>) {
        self.sim.step(&self.chart, None);
        self.handle_breakpoint_banner();
        cx.notify();
    }

    fn step_back(&mut self, cx: &mut Context<Self>) {
        self.stop_sim();
        if self.sim.step_back() {
            self.status_banner = Some(format!("Stepped back to T{}", self.sim.tick));
        }
        cx.notify();
    }

    fn reset_sim(&mut self, cx: &mut Context<Self>) {
        self.stop_sim();
        self.sim.init(&self.chart);
        cx.notify();
    }

    fn copy_selected(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<StateId> = if !self.canvas.multi_selected.is_empty() {
            self.canvas.multi_selected.iter().copied().collect()
        } else if let Selection::State(sid) = self.canvas.selection {
            vec![sid]
        } else {
            return;
        };
        self.clipboard = self.chart.clone_states_to_clipboard(&ids);
        if !self.clipboard.states.is_empty() {
            self.status_banner = Some(format!("Copied {} state(s)", self.clipboard.states.len()));
            cx.notify();
        }
    }

    fn paste_copied(&mut self, cx: &mut Context<Self>) {
        if self.clipboard.states.is_empty() {
            return;
        }
        self.push_undo();
        let pasted = self.chart.paste_clipboard(&self.clipboard, Vec2::new(36.0, 36.0));
        self.canvas.multi_selected.clear();
        for &id in &pasted {
            self.canvas.multi_selected.insert(id);
        }
        if let Some(&first) = pasted.first() {
            self.canvas.selection = Selection::State(first);
            self.sync_inspector_inputs(cx);
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn normalize_keystroke(ev: &KeyDownEvent) -> Option<String> {
        let raw_key = ev.keystroke.key.as_str();
        let k = if raw_key == " " {
            "space".to_string()
        } else {
            raw_key.to_lowercase()
        };
        if matches!(
            k.as_str(),
            "shift" | "control" | "alt" | "platform" | "meta" | "super" | "cmd"
        ) {
            return None;
        }
        let mut parts = Vec::new();
        if ev.keystroke.modifiers.shift {
            parts.push("shift");
        }
        if ev.keystroke.modifiers.secondary() {
            parts.push("primary");
        } else {
            if ev.keystroke.modifiers.control {
                parts.push("ctrl");
            }
            if ev.keystroke.modifiers.platform {
                parts.push("super");
            }
        }
        if ev.keystroke.modifiers.alt {
            parts.push("alt");
        }
        parts.push(k.as_str());
        Some(parts.join("-"))
    }

    fn dispatch_custom_shortcut(
        &mut self,
        ks: &str,
        include_tools: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let km = &self.settings.custom_keymap;
        let matches_binding = |raw: &str| -> bool {
            let norm = canonicalize_binding(raw);
            !norm.is_empty() && norm == ks
        };
        if matches_binding(&km.run_sim) {
            self.toggle_run(cx);
            return true;
        }
        if matches_binding(&km.reset_sim) {
            self.reset_sim(cx);
            return true;
        }
        if matches_binding(&km.step_sim) {
            self.step_once(cx);
            return true;
        }
        if matches_binding(&km.step_back_sim) {
            self.step_back(cx);
            return true;
        }
        if matches_binding(&km.fit_view) {
            self.canvas.fit_to_chart(&self.chart);
            return true;
        }
        if include_tools {
            if matches_binding(&km.select_tool) {
                self.canvas.tool = ToolMode::Select;
                return true;
            }
            if matches_binding(&km.add_state) {
                self.canvas.tool = ToolMode::AddState;
                return true;
            }
            if matches_binding(&km.add_parallel) {
                self.canvas.tool = ToolMode::AddParallelState;
                return true;
            }
            if matches_binding(&km.add_transition) {
                self.canvas.tool = ToolMode::AddTransition;
                return true;
            }
            if matches_binding(&km.add_default_transition) {
                self.canvas.tool = ToolMode::AddDefaultTransition;
                return true;
            }
            if matches_binding(&km.add_junction) {
                self.canvas.tool = ToolMode::AddJunction;
                return true;
            }
            if matches_binding(&km.add_history) {
                self.canvas.tool = ToolMode::AddHistory;
                return true;
            }
            if matches_binding(&km.add_note) {
                self.canvas.tool = ToolMode::AddNote;
                return true;
            }
        }
        false
    }

    fn on_canvas_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            self.open_menu = None;
            self.open_submenu = None;
            if self.canvas.context_menu.is_some() {
                self.canvas.context_menu = None;
                cx.notify();
                return;
            }
            if self.settings.effective_esc_exits_subchart() {
                if let Some(vr) = self.canvas.view_root {
                    self.canvas.view_root = self.chart.state(vr).and_then(|s| s.parent);
                    self.canvas.fit_to_chart(&self.chart);
                    cx.notify();
                    return;
                }
            }
            self.canvas.tool = ToolMode::Select;
            self.select(Selection::None, cx);
            cx.notify();
            return;
        }
        if ev.keystroke.key == " " && self.settings.effective_space_pan() {
            if !self.canvas.space_held {
                self.canvas.space_held = true;
                self.canvas.space_panned = false;
                cx.notify();
            }
            return;
        }
        if self.settings.keymap == KeymapPreset::Custom {
            if let Some(ks) = Self::normalize_keystroke(ev) {
                if self.dispatch_custom_shortcut(&ks, true, cx) {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
            }
            if !ev.keystroke.modifiers.platform
                && !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.alt
                && matches!(ev.keystroke.key.as_str(), "backspace" | "delete")
            {
                self.delete_selection(cx);
            }
            return;
        }
        if ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control {
            return;
        }
        if ev.keystroke.modifiers.alt {
            return;
        }
        match ev.keystroke.key.as_str() {
            "backspace" | "delete" => {
                self.delete_selection(cx);
                return;
            }
            " " => {
                if self.settings.keymap == KeymapPreset::Default {
                    self.step_once(cx);
                }
                return;
            }
            k if self.settings.keymap == KeymapPreset::Default => match k {
                "v" => self.canvas.tool = ToolMode::Select,
                "s" => self.canvas.tool = ToolMode::AddState,
                "p" => self.canvas.tool = ToolMode::AddParallelState,
                "t" => self.canvas.tool = ToolMode::AddTransition,
                "d" => self.canvas.tool = ToolMode::AddDefaultTransition,
                "j" => self.canvas.tool = ToolMode::AddJunction,
                "h" => self.canvas.tool = ToolMode::AddHistory,
                "n" => self.canvas.tool = ToolMode::AddNote,
                "f" => self.canvas.fit_to_chart(&self.chart),
                _ => return,
            },
            _ => return,
        }
        cx.notify();
    }

    fn on_canvas_key_up(&mut self, ev: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == " " && self.canvas.space_held {
            let was_panned = self.canvas.space_panned;
            self.canvas.space_held = false;
            self.canvas.space_panned = false;
            if !was_panned && self.settings.effective_space_pan() {
                self.canvas.fit_to_chart(&self.chart);
            }
            cx.notify();
        }
    }

    fn on_canvas_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.canvas_focus);
        if self.inline_edit.is_some() {
            self.commit_inline_edit(cx);
        }
        self.open_menu = None;
        self.open_submenu = None;
        self.find_open = false;
        self.canvas.context_menu = None;
        let world = self.canvas.screen_to_world(ev.position);
        let local = self.canvas.screen_local(ev.position);
        let g = self.settings.grid_size;

        if ev.button == MouseButton::Middle
            || (ev.button == MouseButton::Left
                && self.settings.effective_space_pan()
                && self.canvas.space_held)
        {
            if self.canvas.space_held {
                self.canvas.space_panned = true;
            }
            self.canvas.drag = DragOp::Pan {
                start_screen: local,
                start_pan: self.canvas.pan,
            };
            cx.notify();
            return;
        }
        if ev.button == MouseButton::Right {
            let dup_state = if self.settings.effective_right_drag_duplicate() {
                self.canvas
                    .deepest_visible_state_containing(&self.chart, world)
            } else {
                None
            };
            self.canvas.drag = DragOp::RightClickPending {
                start_screen: local,
                start_pan: self.canvas.pan,
                moved: false,
                dup_state,
            };
            cx.notify();
            return;
        }

        if self.settings.show_minimap
            && self.canvas.minimap_rect().is_some_and(|r| r.contains(local))
        {
            if let Some(w) = self.canvas.minimap_local_to_world(&self.chart, local) {
                self.pan_to_world(w);
            }
            self.canvas.drag = DragOp::MinimapPan;
            cx.notify();
            return;
        }

        match self.canvas.tool {
            ToolMode::Select => {
                if let Some((nid, handle)) = self.canvas.hit_test_note_resize_handle(&self.chart, world) {
                    if let Some(note) = self.chart.note(nid) {
                        self.canvas.drag = DragOp::ResizeNote {
                            id: nid,
                            handle,
                            orig_rect: note.rect,
                            start_world: world,
                            snapshot_taken: false,
                        };
                        return;
                    }
                }
                if let Some((sid, handle)) = self.canvas.hit_test_resize_handle(&self.chart, world) {
                    if let Some(st) = self.chart.state(sid) {
                        self.canvas.drag = DragOp::ResizeState {
                            id: sid,
                            handle,
                            orig_rect: st.rect,
                            start_world: world,
                            snapshot_taken: false,
                        };
                        return;
                    }
                }
                if let Some(tid) = self.canvas.hit_test_transition_ctrl(&self.chart, world) {
                    if let Some(tr) = self.chart.transition(tid) {
                        self.canvas.drag = DragOp::MoveTransitionCtrl {
                            id: tid,
                            start_world: world,
                            orig_offset: tr.ctrl_offset,
                            snapshot_taken: false,
                        };
                        return;
                    }
                }
                if let Some((tid, is_source)) =
                    self.canvas.hit_test_transition_endpoint_handle(&self.chart, world)
                {
                    self.canvas.drag = DragOp::ReconnectTransition {
                        id: tid,
                        is_source,
                        current_world: world,
                    };
                    cx.notify();
                    return;
                }
                if let Some(tid) = self.canvas.hit_test_transition_label(&self.chart, world) {
                    self.select(Selection::Transition(tid), cx);
                    if ev.click_count >= 2 {
                        if let Some(tr) = self.chart.transition(tid) {
                            let label = tr.label.clone();
                            self.inline_edit = Some(InlineEditTarget::TransitionLabel(tid));
                            self.inline_input.update(cx, |i, cx| i.set_text_silent(label, cx));
                            let fh = self.inline_input.read(cx).focus_handle.clone();
                            window.focus(&fh);
                            cx.notify();
                            return;
                        }
                    }
                    if let Some(tr) = self.chart.transition(tid) {
                        self.canvas.drag = DragOp::MoveTransitionLabel {
                            id: tid,
                            start_world: world,
                            orig_offset: tr.label_offset,
                            snapshot_taken: false,
                        };
                        return;
                    }
                }
                if let Some(nid) = self.canvas.hit_test_note(&self.chart, world) {
                    self.select(Selection::Note(nid), cx);
                    self.canvas.drag = DragOp::MoveNote {
                        id: nid,
                        last_world: world,
                        snapshot_taken: false,
                    };
                    return;
                }
                if let Some(jid) = self.canvas.hit_test_junction(&self.chart, world) {
                    self.select(Selection::Junction(jid), cx);
                    self.canvas.drag = DragOp::MoveJunction {
                        id: jid,
                        last_world: world,
                        snapshot_taken: false,
                    };
                    return;
                }
                if let Some(tid) = self.canvas.hit_test_transition(&self.chart, world) {
                    self.select(Selection::Transition(tid), cx);
                    return;
                }
                if !ev.modifiers.shift && ev.click_count < 2 {
                    if let Some(sid) = self.canvas.hit_test_state_border(&self.chart, world) {
                        self.canvas.hovered_border = None;
                        self.canvas.drag = DragOp::DrawTransition {
                            source: Endpoint::State(sid),
                            start_world: world,
                            current_world: world,
                            from_border: true,
                        };
                        cx.notify();
                        return;
                    }
                }
                if let Some(sid) = self.canvas.deepest_visible_state_containing(&self.chart, world) {
                    let is_composite = self.chart.state(sid).is_some_and(|s| s.is_subchart)
                        || !self.chart.children_of(Some(sid)).is_empty();
                    if ev.click_count >= 2 {
                        if is_composite && !ev.modifiers.shift {
                            self.enter_subchart(sid, cx);
                            return;
                        }
                        if let Some(st) = self.chart.state(sid) {
                            let name = st.name.clone();
                            self.select(Selection::State(sid), cx);
                            self.inline_edit = Some(InlineEditTarget::StateName(sid));
                            self.inline_input.update(cx, |i, cx| i.set_text_silent(name, cx));
                            let fh = self.inline_input.read(cx).focus_handle.clone();
                            window.focus(&fh);
                            cx.notify();
                            return;
                        }
                    }
                    if ev.modifiers.shift {
                        if self.canvas.multi_selected.contains(&sid) {
                            self.canvas.multi_selected.remove(&sid);
                        } else {
                            self.canvas.multi_selected.insert(sid);
                        }
                        self.canvas.selection = Selection::State(sid);
                        self.sync_inspector_inputs(cx);
                        cx.notify();
                        return;
                    }
                    if self.canvas.multi_selected.len() > 1 && self.canvas.multi_selected.contains(&sid) {
                        let ids: Vec<StateId> = self.canvas.multi_selected.iter().copied().collect();
                        self.canvas.drag = DragOp::MoveMultiStates {
                            ids,
                            last_world: world,
                            snapshot_taken: false,
                        };
                        return;
                    }
                    self.select(Selection::State(sid), cx);
                    self.canvas.drag = DragOp::MoveState {
                        id: sid,
                        last_world: world,
                        snapshot_taken: false,
                    };
                    return;
                }
                if ev.modifiers.shift {
                    self.canvas.drag = DragOp::Marquee {
                        start_world: world,
                        current_world: world,
                    };
                    return;
                }
                self.select(Selection::None, cx);
                self.canvas.drag = DragOp::Pan {
                    start_screen: local,
                    start_pan: self.canvas.pan,
                };
            }
            ToolMode::AddState | ToolMode::AddParallelState => {
                let sw = Vec2::new(self.canvas.snap(world.x, g), self.canvas.snap(world.y, g));
                self.canvas.drag = DragOp::DrawState {
                    start_world: sw,
                    current_world: sw,
                    parallel: self.canvas.tool == ToolMode::AddParallelState,
                };
            }
            ToolMode::AddTransition => {
                if let Some(ep) = self.canvas.hit_test_endpoint(&self.chart, world) {
                    self.canvas.drag = DragOp::DrawTransition {
                        source: ep,
                        start_world: world,
                        current_world: world,
                        from_border: false,
                    };
                }
            }
            ToolMode::AddDefaultTransition => {
                if let Some(ep) = self.canvas.hit_test_endpoint(&self.chart, world) {
                    self.push_undo();
                    let id = self.chart.alloc_id();
                    self.chart.transitions.push(Transition {
                        id,
                        source: None,
                        target: ep,
                        label: String::new(),
                        priority: 1,
                        ctrl_offset: Vec2::ZERO,
                        label_offset: Vec2::ZERO,
                        is_inner: false,
                        breakpoint: false,
                    });
                    self.canvas.tool = ToolMode::Select;
                    self.select(Selection::Transition(id), cx);
                    self.on_chart_mutated();
                }
            }
            ToolMode::AddJunction | ToolMode::AddHistory => {
                self.push_undo();
                let pos = Vec2::new(self.canvas.snap(world.x, g), self.canvas.snap(world.y, g));
                let parent = self
                    .chart
                    .deepest_state_containing(pos, None)
                    .or(self.canvas.view_root);
                let id = self.chart.alloc_id();
                let kind = if self.canvas.tool == ToolMode::AddHistory {
                    JunctionKind::History
                } else {
                    JunctionKind::Connective
                };
                self.chart.junctions.push(JunctionNode {
                    id,
                    parent,
                    pos,
                    kind,
                });
                self.canvas.tool = ToolMode::Select;
                self.select(Selection::Junction(id), cx);
                self.on_chart_mutated();
            }
            ToolMode::AddNote => {
                self.push_undo();
                let pos = Vec2::new(self.canvas.snap(world.x, g), self.canvas.snap(world.y, g));
                let parent = self
                    .chart
                    .deepest_state_containing(pos, None)
                    .or(self.canvas.view_root);
                let id = self.chart.alloc_id();
                self.chart.notes.push(NoteNode {
                    id,
                    parent,
                    rect: Rect::new(pos.x, pos.y, 190.0, 76.0),
                    text: "Annotation note".to_string(),
                    color: 0x2a2518ff,
                });
                self.canvas.tool = ToolMode::Select;
                self.select(Selection::Note(id), cx);
            }
        }
        cx.notify();
    }

    fn on_canvas_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let world = self.canvas.screen_to_world(ev.position);
        let local = self.canvas.screen_local(ev.position);
        let g = self.settings.grid_size;
        let snapped_world = Vec2::new(self.canvas.snap(world.x, g), self.canvas.snap(world.y, g));

        let prev_chart = self.chart.clone();
        let mut need_undo = false;
        let mut quick_dup: Option<StateId> = None;
        match &mut self.canvas.drag {
            DragOp::None => {
                let new_hover = if self.canvas.tool == ToolMode::Select && !self.canvas.space_held {
                    let over_priority_handle =
                        self.canvas.hit_test_resize_handle(&self.chart, world).is_some()
                            || self
                                .canvas
                                .hit_test_note_resize_handle(&self.chart, world)
                                .is_some()
                            || self
                                .canvas
                                .hit_test_transition_ctrl(&self.chart, world)
                                .is_some()
                            || self
                                .canvas
                                .hit_test_transition_label(&self.chart, world)
                                .is_some()
                            || self.canvas.hit_test_note(&self.chart, world).is_some()
                            || self.canvas.hit_test_junction(&self.chart, world).is_some();
                    if over_priority_handle {
                        None
                    } else {
                        self.canvas
                            .hit_test_state_border(&self.chart, world)
                            .map(|sid| (sid, world))
                    }
                } else {
                    None
                };
                if new_hover != self.canvas.hovered_border {
                    self.canvas.hovered_border = new_hover;
                    cx.notify();
                }
                return;
            }
            DragOp::Pan {
                start_screen,
                start_pan,
            } => {
                self.canvas.pan = start_pan.add(local.sub(*start_screen));
            }
            DragOp::RightClickPending {
                start_screen,
                start_pan,
                moved,
                dup_state,
            } => {
                let d = local.sub(*start_screen);
                if d.len() > 4.0 {
                    if let Some(orig_sid) = *dup_state {
                        quick_dup = Some(orig_sid);
                    } else {
                        *moved = true;
                    }
                }
                if *moved {
                    self.canvas.pan = start_pan.add(d);
                }
            }
            DragOp::MoveState {
                id,
                last_world,
                snapshot_taken,
            } => {
                let sid = *id;
                let dx = world.x - last_world.x;
                let dy = world.y - last_world.y;
                if dx.abs() > 0.1 || dy.abs() > 0.1 {
                    if !*snapshot_taken {
                        *snapshot_taken = true;
                        need_undo = true;
                    }
                    *last_world = world;
                    self.chart.move_state_with_subtree(sid, dx, dy);
                }
            }
            DragOp::MoveMultiStates {
                ids,
                last_world,
                snapshot_taken,
            } => {
                let dx = world.x - last_world.x;
                let dy = world.y - last_world.y;
                if dx.abs() > 0.1 || dy.abs() > 0.1 {
                    if !*snapshot_taken {
                        *snapshot_taken = true;
                        need_undo = true;
                    }
                    *last_world = world;
                    let roots: Vec<StateId> = ids
                        .iter()
                        .copied()
                        .filter(|&sid| {
                            !ids.iter()
                                .any(|&other| other != sid && self.chart.is_ancestor(other, sid))
                        })
                        .collect();
                    for sid in roots {
                        self.chart.move_state_with_subtree(sid, dx, dy);
                    }
                }
            }
            DragOp::ResizeState {
                id,
                handle,
                orig_rect,
                start_world,
                snapshot_taken,
            } => {
                let sid = *id;
                let h = *handle;
                let orig = *orig_rect;
                let dx = world.x - start_world.x;
                let dy = world.y - start_world.y;
                if !*snapshot_taken && (dx.abs() > 1.0 || dy.abs() > 1.0) {
                    *snapshot_taken = true;
                    need_undo = true;
                }
                let mut min_w = 110.0f32;
                let mut min_h = 64.0f32;
                let mut child_min_x = f32::INFINITY;
                let mut child_min_y = f32::INFINITY;
                let mut child_max_x = f32::NEG_INFINITY;
                let mut child_max_y = f32::NEG_INFINITY;
                for c in &self.chart.states {
                    if c.parent == Some(sid) {
                        child_min_x = child_min_x.min(c.rect.x - 16.0);
                        child_min_y = child_min_y.min(c.rect.y - 32.0);
                        child_max_x = child_max_x.max(c.rect.right() + 16.0);
                        child_max_y = child_max_y.max(c.rect.bottom() + 16.0);
                    }
                }
                for j in &self.chart.junctions {
                    if j.parent == Some(sid) {
                        child_min_x = child_min_x.min(j.pos.x - 24.0);
                        child_min_y = child_min_y.min(j.pos.y - 24.0);
                        child_max_x = child_max_x.max(j.pos.x + 24.0);
                        child_max_y = child_max_y.max(j.pos.y + 24.0);
                    }
                }
                if child_min_x.is_finite() {
                    min_w = min_w.max(child_max_x - child_min_x);
                    min_h = min_h.max(child_max_y - child_min_y);
                }
                let snap_val = |v: f32| -> f32 {
                    if self.canvas.snap_to_grid {
                        self.canvas.snap(v, g)
                    } else {
                        v
                    }
                };
                let mut r = orig;
                match h {
                    ResizeHandle::Nw => {
                        let nx = snap_val(orig.x + dx).min(orig.right() - min_w);
                        let ny = snap_val(orig.y + dy).min(orig.bottom() - min_h);
                        r.w = orig.right() - nx;
                        r.h = orig.bottom() - ny;
                        r.x = nx;
                        r.y = ny;
                    }
                    ResizeHandle::N => {
                        let ny = snap_val(orig.y + dy).min(orig.bottom() - min_h);
                        r.h = orig.bottom() - ny;
                        r.y = ny;
                    }
                    ResizeHandle::Ne => {
                        let ny = snap_val(orig.y + dy).min(orig.bottom() - min_h);
                        let rx = snap_val(orig.right() + dx);
                        r.w = (rx - orig.x).max(min_w);
                        r.h = orig.bottom() - ny;
                        r.y = ny;
                    }
                    ResizeHandle::E => {
                        let rx = snap_val(orig.right() + dx);
                        r.w = (rx - orig.x).max(min_w);
                    }
                    ResizeHandle::Se => {
                        let rx = snap_val(orig.right() + dx);
                        let by = snap_val(orig.bottom() + dy);
                        r.w = (rx - orig.x).max(min_w);
                        r.h = (by - orig.y).max(min_h);
                    }
                    ResizeHandle::S => {
                        let by = snap_val(orig.bottom() + dy);
                        r.h = (by - orig.y).max(min_h);
                    }
                    ResizeHandle::Sw => {
                        let nx = snap_val(orig.x + dx).min(orig.right() - min_w);
                        let by = snap_val(orig.bottom() + dy);
                        r.w = orig.right() - nx;
                        r.x = nx;
                        r.h = (by - orig.y).max(min_h);
                    }
                    ResizeHandle::W => {
                        let nx = snap_val(orig.x + dx).min(orig.right() - min_w);
                        r.w = orig.right() - nx;
                        r.x = nx;
                    }
                }
                if child_min_x.is_finite() {
                    r.x = r.x.min(child_min_x);
                    r.y = r.y.min(child_min_y);
                    r.w = r.w.max(child_max_x - r.x);
                    r.h = r.h.max(child_max_y - r.y);
                }
                if let Some(st) = self.chart.state_mut(sid) {
                    st.rect = r;
                }
            }
            DragOp::MoveNote {
                id,
                last_world,
                snapshot_taken,
            } => {
                let nid = *id;
                let dx = world.x - last_world.x;
                let dy = world.y - last_world.y;
                if dx.abs() > 0.1 || dy.abs() > 0.1 {
                    if !*snapshot_taken {
                        *snapshot_taken = true;
                        need_undo = true;
                    }
                    *last_world = world;
                    if let Some(n) = self.chart.note_mut(nid) {
                        n.rect.x += dx;
                        n.rect.y += dy;
                    }
                }
            }
            DragOp::ResizeNote {
                id,
                handle,
                orig_rect,
                start_world,
                snapshot_taken,
            } => {
                let nid = *id;
                let h = *handle;
                let orig = *orig_rect;
                let dx = world.x - start_world.x;
                let dy = world.y - start_world.y;
                if !*snapshot_taken && (dx.abs() > 1.0 || dy.abs() > 1.0) {
                    *snapshot_taken = true;
                    need_undo = true;
                }
                let mut r = orig;
                match h {
                    ResizeHandle::E | ResizeHandle::Se | ResizeHandle::Ne => {
                        r.w = (orig.w + dx).max(100.0);
                    }
                    ResizeHandle::W | ResizeHandle::Sw | ResizeHandle::Nw => {
                        let nx = (orig.x + dx).min(orig.right() - 100.0);
                        r.w = orig.right() - nx;
                        r.x = nx;
                    }
                    _ => {}
                }
                match h {
                    ResizeHandle::S | ResizeHandle::Se | ResizeHandle::Sw => {
                        r.h = (orig.h + dy).max(48.0);
                    }
                    ResizeHandle::N | ResizeHandle::Ne | ResizeHandle::Nw => {
                        let ny = (orig.y + dy).min(orig.bottom() - 48.0);
                        r.h = orig.bottom() - ny;
                        r.y = ny;
                    }
                    _ => {}
                }
                if let Some(n) = self.chart.note_mut(nid) {
                    n.rect = r;
                }
            }
            DragOp::MoveJunction {
                id,
                last_world,
                snapshot_taken,
            } => {
                let jid = *id;
                let dx = world.x - last_world.x;
                let dy = world.y - last_world.y;
                if dx.abs() > 0.1 || dy.abs() > 0.1 {
                    if !*snapshot_taken {
                        *snapshot_taken = true;
                        need_undo = true;
                    }
                    *last_world = world;
                    if let Some(j) = self.chart.junction_mut(jid) {
                        j.pos.x += dx;
                        j.pos.y += dy;
                    }
                }
            }
            DragOp::MoveTransitionCtrl {
                id,
                start_world,
                orig_offset,
                snapshot_taken,
            } => {
                let tid = *id;
                let delta = world.sub(*start_world);
                if !*snapshot_taken && delta.len() > 1.0 {
                    *snapshot_taken = true;
                    need_undo = true;
                }
                let next_off = orig_offset.add(delta);
                if let Some(tr) = self.chart.transition_mut(tid) {
                    tr.ctrl_offset = next_off;
                }
            }
            DragOp::MoveTransitionLabel {
                id,
                start_world,
                orig_offset,
                snapshot_taken,
            } => {
                let tid = *id;
                let delta = world.sub(*start_world);
                if !*snapshot_taken && delta.len() > 1.0 {
                    *snapshot_taken = true;
                    need_undo = true;
                }
                let next_off = orig_offset.add(delta);
                if let Some(tr) = self.chart.transition_mut(tid) {
                    tr.label_offset = next_off;
                }
            }
            DragOp::DrawTransition { current_world, .. } => {
                *current_world = world;
            }
            DragOp::DrawState { current_world, .. } => {
                *current_world = snapped_world;
            }
            DragOp::Marquee { current_world, .. } => {
                *current_world = world;
            }
            DragOp::ReconnectTransition { current_world, .. } => {
                *current_world = world;
            }
            DragOp::MinimapPan => {
                if let Some(w) = self.canvas.minimap_local_to_world_clamped(&self.chart, local) {
                    self.pan_to_world(w);
                }
            }
        }
        if let Some(orig_sid) = quick_dup {
            let clip = self.chart.clone_states_to_clipboard(&[orig_sid]);
            let pasted = self.chart.paste_clipboard(&clip, Vec2::ZERO);
            if let Some(&new_sid) = pasted.first() {
                need_undo = true;
                self.canvas.drag = DragOp::MoveState {
                    id: new_sid,
                    last_world: world,
                    snapshot_taken: true,
                };
                self.select(Selection::State(new_sid), cx);
                self.on_chart_mutated();
            }
        }
        if need_undo {
            self.undo_stack.push(prev_chart);
            if self.undo_stack.len() > 50 {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
        cx.notify();
    }

    fn on_canvas_mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let world = self.canvas.screen_to_world(ev.position);
        let local = self.canvas.screen_local(ev.position);
        let drag = std::mem::replace(&mut self.canvas.drag, DragOp::None);
        let g = self.settings.grid_size;

        match drag {
            DragOp::RightClickPending { moved, .. } => {
                if !moved {
                    let target = if let Some(nid) = self.canvas.hit_test_note(&self.chart, world) {
                        Selection::Note(nid)
                    } else if let Some(jid) = self.canvas.hit_test_junction(&self.chart, world) {
                        Selection::Junction(jid)
                    } else if let Some(tid) = self.canvas.hit_test_transition(&self.chart, world) {
                        Selection::Transition(tid)
                    } else if let Some(sid) = self.canvas.deepest_visible_state_containing(&self.chart, world) {
                        Selection::State(sid)
                    } else {
                        Selection::None
                    };
                    self.select(target, cx);
                    self.canvas.context_menu = Some(ContextMenuState {
                        screen_pos: local,
                        world_pos: world,
                        target,
                    });
                }
            }
            DragOp::MoveState { id, snapshot_taken, .. } => {
                if snapshot_taken {
                    if self.canvas.snap_to_grid {
                        if let Some(st) = self.chart.state(id) {
                            let sx = self.canvas.snap(st.rect.x, g) - st.rect.x;
                            let sy = self.canvas.snap(st.rect.y, g) - st.rect.y;
                            self.chart.move_state_with_subtree(id, sx, sy);
                        }
                    }
                    self.chart.reparent_state_by_center(id);
                    self.on_chart_mutated();
                }
            }
            DragOp::MoveMultiStates { ids, snapshot_taken, .. } => {
                if snapshot_taken {
                    for sid in ids {
                        self.chart.reparent_state_by_center(sid);
                    }
                    self.on_chart_mutated();
                }
            }
            DragOp::ResizeState { id, snapshot_taken, .. } => {
                if snapshot_taken {
                    self.chart.reparent_state_by_center(id);
                    self.on_chart_mutated();
                }
            }
            DragOp::MoveNote { id, snapshot_taken, .. } => {
                if snapshot_taken {
                    self.chart.reparent_note_by_center(id);
                    self.on_chart_mutated();
                }
            }
            DragOp::ResizeNote { snapshot_taken, .. }
            | DragOp::MoveTransitionCtrl { snapshot_taken, .. }
            | DragOp::MoveTransitionLabel { snapshot_taken, .. } => {
                if snapshot_taken {
                    self.on_chart_mutated();
                }
            }
            DragOp::MoveJunction { id, snapshot_taken, .. } => {
                if snapshot_taken {
                    self.chart.reparent_junction_by_pos(id);
                    self.on_chart_mutated();
                }
            }
            DragOp::Marquee { start_world, current_world } => {
                let x = start_world.x.min(current_world.x);
                let y = start_world.y.min(current_world.y);
                let w = (start_world.x - current_world.x).abs();
                let h = (start_world.y - current_world.y).abs();
                let found = self.canvas.states_in_world_rect(&self.chart, Rect::new(x, y, w, h));
                self.canvas.multi_selected.clear();
                for &sid in &found {
                    self.canvas.multi_selected.insert(sid);
                }
                if let Some(&first) = found.first() {
                    self.canvas.selection = Selection::State(first);
                    self.sync_inspector_inputs(cx);
                }
            }
            DragOp::DrawState {
                start_world,
                current_world,
                parallel,
            } => {
                self.push_undo();
                let x = start_world.x.min(current_world.x);
                let y = start_world.y.min(current_world.y);
                let w = (start_world.x - current_world.x).abs();
                let h = (start_world.y - current_world.y).abs();
                let rect = if w < 30.0 || h < 20.0 {
                    Rect::new(start_world.x, start_world.y, 180.0, 110.0)
                } else {
                    Rect::new(x, y, w.max(120.0), h.max(70.0))
                };
                let parent = self
                    .chart
                    .deepest_state_containing(rect.center(), None)
                    .or(self.canvas.view_root);
                let id = self.chart.alloc_id();
                let order = (self.chart.children_of(parent).len() + 1) as u32;
                self.chart.states.push(StateNode {
                    id,
                    name: format!("State_{}", id),
                    parent,
                    rect,
                    decomposition: if parallel {
                        Decomposition::Parallel
                    } else {
                        Decomposition::Exclusive
                    },
                    execution_order: order,
                    actions_text: String::new(),
                    breakpoint: false,
                    exit_breakpoint: false,
                    is_subchart: false,
                });
                self.canvas.tool = ToolMode::Select;
                self.select(Selection::State(id), cx);
                self.on_chart_mutated();
            }
            DragOp::DrawTransition {
                source,
                start_world,
                from_border,
                ..
            } => {
                let drag_px = world.sub(start_world).len() * self.canvas.zoom;
                if from_border && drag_px < 12.0 {
                    if let Endpoint::State(sid) = source {
                        self.select(Selection::State(sid), cx);
                    }
                } else if let Some(target) = self.canvas.hit_test_endpoint(&self.chart, world) {
                    self.push_undo();
                    let prio = (self.chart.outgoing_transitions(source).len() + 1) as u32;
                    let id = self.chart.alloc_id();
                    let is_inner = matches!((source, target), (Endpoint::State(s), Endpoint::State(d)) if s != d && self.chart.is_ancestor(s, d));
                    self.chart.transitions.push(Transition {
                        id,
                        source: Some(source),
                        target,
                        label: String::new(),
                        priority: prio,
                        ctrl_offset: Vec2::ZERO,
                        label_offset: Vec2::ZERO,
                        is_inner,
                        breakpoint: false,
                    });
                    self.canvas.tool = ToolMode::Select;
                    self.select(Selection::Transition(id), cx);
                    self.on_chart_mutated();
                }
            }
            DragOp::ReconnectTransition { id, is_source, .. } => {
                if let Some(ep) = self.canvas.hit_test_endpoint(&self.chart, world) {
                    self.push_undo();
                    if let Some(tr) = self.chart.transition_mut(id) {
                        if is_source {
                            tr.source = Some(ep);
                        } else {
                            tr.target = ep;
                        }
                    }
                    let is_inner = self.chart.transition(id).is_some_and(|tr| {
                        matches!(
                            (tr.source, tr.target),
                            (Some(Endpoint::State(s)), Endpoint::State(d))
                                if s != d && self.chart.is_ancestor(s, d)
                        )
                    });
                    if let Some(tr) = self.chart.transition_mut(id) {
                        tr.is_inner = is_inner;
                    }
                    self.on_chart_mutated();
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn on_canvas_scroll(&mut self, ev: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = ev.delta.pixel_delta(px(20.0));
        let local = self.canvas.screen_local(ev.position);
        let old_zoom = self.canvas.zoom;
        let factor = if theme::px_f(delta.y) > 0.0 { 1.08 } else { 0.92 };
        let new_zoom = (old_zoom * factor).clamp(0.25, 2.5);
        let world_at_cursor = Vec2::new(
            (local.x - self.canvas.pan.x) / old_zoom,
            (local.y - self.canvas.pan.y) / old_zoom,
        );
        self.canvas.zoom = new_zoom;
        self.canvas.pan = Vec2::new(
            local.x - world_at_cursor.x * new_zoom,
            local.y - world_at_cursor.y * new_zoom,
        );
        cx.notify();
    }
}

impl StateForgeApp {
    fn open_or_focus_settings(&mut self, cx: &mut Context<Self>) {
        let existing = self.settings_window;
        let initial_settings = self.settings.clone();
        let app_entity = cx.entity();
        cx.spawn(async move |this, cx| {
            if let Some(handle) = existing {
                if handle.update(cx, |_, win, _| win.activate_window()).is_ok() {
                    return;
                }
                let _ = this.update(cx, |app, _| {
                    app.settings_window = None;
                });
            }
            let Ok(bounds) = cx.update(|cx| {
                gpui::Bounds::centered(None, gpui::size(px(780.0), px(540.0)), cx)
            }) else {
                return;
            };
            if let Ok(handle) = cx.open_window(
                gpui::WindowOptions {
                    window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("StateForge Settings".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    is_movable: true,
                    is_resizable: true,
                    window_min_size: Some(gpui::size(px(720.0), px(440.0))),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| SettingsWindow::new(app_entity, initial_settings, window, cx))
                },
            ) {
                let _ = this.update(cx, |app, cx| {
                    app.settings_window = Some(handle);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn popout_workspace_tab(&mut self, tab: WorkspaceTab, cx: &mut Context<Self>) {
        if tab == WorkspaceTab::Chart {
            return;
        }
        if self.inline_edit.is_some() {
            self.commit_inline_edit(cx);
        }
        if self.active_tab == tab {
            self.active_tab = WorkspaceTab::Chart;
        }
        let existing = self.popout_windows.get(&tab).copied();
        let app_entity = cx.entity();
        let title = format!("StateForge — {}", tab.title());
        cx.spawn(async move |this, cx| {
            if let Some(handle) = existing {
                if handle.update(cx, |_, win, _| win.activate_window()).is_ok() {
                    return;
                }
                let _ = this.update(cx, |app, cx| {
                    app.popout_windows.remove(&tab);
                    cx.notify();
                });
            }
            let Ok(bounds) = cx.update(|cx| {
                gpui::Bounds::centered(None, gpui::size(px(980.0), px(680.0)), cx)
            }) else {
                return;
            };
            if let Ok(handle) = cx.open_window(
                gpui::WindowOptions {
                    window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some(title.into()),
                        ..Default::default()
                    }),
                    focus: true,
                    is_movable: true,
                    is_resizable: true,
                    window_min_size: Some(gpui::size(px(640.0), px(420.0))),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| PopoutViewWindow::new(app_entity, tab, window, cx)),
            ) {
                let _ = this.update(cx, |app, cx| {
                    app.popout_windows.insert(tab, handle);
                    if app.active_tab == tab {
                        app.active_tab = WorkspaceTab::Chart;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

struct PopoutViewWindow {
    app: gpui::WeakEntity<StateForgeApp>,
    tab: WorkspaceTab,
    focus_handle: FocusHandle,
}

impl gpui::Focusable for PopoutViewWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PopoutViewWindow {
    fn new(
        app_entity: gpui::Entity<StateForgeApp>,
        tab: WorkspaceTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        let weak_app = app_entity.downgrade();
        let weak_close = weak_app.clone();
        window.on_window_should_close(cx, move |_window, cx| {
            let _ = weak_close.update(cx, |app, cx| {
                app.popout_windows.remove(&tab);
                cx.notify();
            });
            true
        });

        cx.observe(&app_entity, |_this, _app, cx| {
            cx.notify();
        })
        .detach();

        cx.observe_window_appearance(window, |_this, window, cx| {
            theme::set_system_appearance(window.appearance());
            cx.notify();
        })
        .detach();

        Self {
            app: weak_app,
            tab,
            focus_handle,
        }
    }

    fn dock_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab;
        let _ = self.app.update(cx, |app, cx| {
            app.popout_windows.remove(&tab);
            app.active_tab = tab;
            cx.notify();
        });
        window.remove_window();
    }
}

impl TableActions for PopoutViewWindow {
    fn jump_to_state(&mut self, id: StateId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.jump_to_state(id, cx));
    }
    fn jump_to_transition(&mut self, id: TransitionId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.jump_to_transition(id, cx));
    }
    fn select_truth_table(&mut self, id: TruthTableId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.select_truth_table(id, cx));
    }
    fn create_truth_table(&mut self, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.create_truth_table(cx));
    }
    fn delete_truth_table(&mut self, id: TruthTableId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.delete_truth_table(id, cx));
    }
    fn cycle_tt_cell(
        &mut self,
        tt_id: TruthTableId,
        dec_idx: usize,
        cond_idx: usize,
        cx: &mut Context<Self>,
    ) {
        let _ = self
            .app
            .update(cx, |app, cx| app.cycle_tt_cell(tt_id, dec_idx, cond_idx, cx));
    }
    fn cycle_tt_decision_action(
        &mut self,
        tt_id: TruthTableId,
        dec_idx: usize,
        cx: &mut Context<Self>,
    ) {
        let _ = self
            .app
            .update(cx, |app, cx| app.cycle_tt_decision_action(tt_id, dec_idx, cx));
    }
    fn evaluate_tt_now(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.evaluate_tt_now(tt_id, cx));
    }
    fn add_tt_decision(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.add_tt_decision(tt_id, cx));
    }
    fn delete_tt_decision(&mut self, tt_id: TruthTableId, dec_idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.delete_tt_decision(tt_id, dec_idx, cx));
    }
    fn add_tt_condition(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.add_tt_condition(tt_id, cx));
    }
    fn delete_tt_condition(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.delete_tt_condition(tt_id, idx, cx));
    }
    fn select_tt_condition(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.select_tt_condition(tt_id, idx, cx));
    }
    fn add_tt_action(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.add_tt_action(tt_id, cx));
    }
    fn delete_tt_action(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.delete_tt_action(tt_id, idx, cx));
    }
    fn select_tt_action(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.select_tt_action(tt_id, idx, cx));
    }
}

impl HarnessActions for PopoutViewWindow {
    fn select_scenario(&mut self, id: u64, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.select_scenario(id, cx));
    }
    fn create_scenario(&mut self, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.create_scenario(cx));
    }
    fn delete_scenario(&mut self, id: u64, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.delete_scenario(id, cx));
    }
    fn run_selected_scenario(&mut self, id: u64, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.run_selected_scenario(id, cx));
    }
    fn run_all_scenarios(&mut self, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.run_all_scenarios(cx));
    }
    fn add_stimulus_step(&mut self, id: u64, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.add_stimulus_step(id, cx));
    }
    fn delete_stimulus_step(&mut self, id: u64, idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.delete_stimulus_step(id, idx, cx));
    }
    fn add_assertion(&mut self, id: u64, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.add_assertion(id, cx));
    }
    fn delete_assertion(&mut self, id: u64, idx: usize, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.delete_assertion(id, idx, cx));
    }
}

impl Render for PopoutViewWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app_entity) = self.app.upgrade() else {
            return div().size_full();
        };

        // Ensure cached code is up to date when rendering CodeGen.
        if self.tab == WorkspaceTab::CodeGen {
            app_entity.update(cx, |app, _cx| {
                if app.cached_code.0 != app.chart_rev || app.cached_code.1 != app.code_lang {
                    let generated = match app.code_lang {
                        CodeLang::C99 => crate::codegen::generate_c(&app.chart),
                        CodeLang::Rust => crate::codegen::generate_rust(&app.chart),
                    };
                    app.cached_code = (app.chart_rev, app.code_lang, generated);
                }
            });
        }

        let (
            theme_mode,
            chart,
            sim,
            selected_tt,
            tt_inputs,
            selected_scenario,
            scenario_reports,
            harness_inputs,
            code_lang,
            cached_code_str,
            status_banner,
            hidden_signals,
        ) = {
            let app = app_entity.read(cx);
            (
                app.settings.theme,
                app.chart.clone(),
                app.sim.clone(),
                app.selected_tt,
                app.tt_inputs.clone(),
                app.selected_scenario,
                app.scenario_reports.clone(),
                app.harness_inputs.clone(),
                app.code_lang,
                app.cached_code.2.clone(),
                app.status_banner.clone(),
                app.hidden_signals.clone(),
            )
        };

        theme::set_system_appearance(window.appearance());
        theme::set_mode(theme_mode);
        let p = theme::palette();

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .py(px(6.0))
            .bg(theme::c(p.bg_panel))
            .border_b_1()
            .border_color(theme::c(p.border_subtle))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::c(p.text_primary))
                            .child(self.tab.title()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::c(p.text_muted))
                            .child(format!("— {}", chart.name)),
                    ),
            )
            .child(
                div()
                    .id("popout-dock-btn")
                    .px_2()
                    .py(px(3.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .bg(theme::c(p.bg_elevated))
                    .border_1()
                    .border_color(theme::c(p.border_subtle))
                    .text_color(theme::c(p.text_primary))
                    .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.16)))
                    .on_click(cx.listener(|this, _, window, cx| this.dock_back(window, cx)))
                    .child("↙ Dock"),
            );

        let body: gpui::AnyElement = match self.tab {
            WorkspaceTab::TransitionTable => div()
                .flex_1()
                .min_h(px(0.0))
                .h_full()
                .child(render_transition_table(&chart, &sim, cx))
                .into_any_element(),
            WorkspaceTab::TruthTables => div()
                .flex_1()
                .min_h(px(0.0))
                .h_full()
                .child(render_truth_tables(&chart, &sim, selected_tt, &tt_inputs, cx))
                .into_any_element(),
            WorkspaceTab::TestHarness => div()
                .flex_1()
                .min_h(px(0.0))
                .h_full()
                .child(render_harness_view(
                    &chart,
                    selected_scenario,
                    &scenario_reports,
                    &harness_inputs,
                    cx,
                ))
                .into_any_element(),
            WorkspaceTab::CodeGen => div()
                .flex_1()
                .min_h(px(0.0))
                .h_full()
                .child(render_codegen_view(
                    &cached_code_str,
                    code_lang,
                    status_banner.as_deref(),
                    cx,
                    |this, lang, cx| {
                        let _ = this.app.update(cx, |app, cx| {
                            app.code_lang = lang;
                            cx.notify();
                        });
                    },
                    |this, cx| {
                        let _ = this.app.update(cx, |app, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                app.cached_code.2.clone(),
                            ));
                            app.status_banner = Some("Copied code to clipboard".to_string());
                            cx.notify();
                        });
                    },
                    |this, lang, cx| {
                        let _ = this.app.update(cx, |app, cx| {
                            app.export_generated_code(lang, cx);
                        });
                    },
                ))
                .into_any_element(),
            WorkspaceTab::Scope => {
                let export_btn = div()
                    .id("popout-btn-export-csv")
                    .px_3()
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .bg(theme::c(p.accent_active))
                    .text_color(theme::c(p.bg_app))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let _ = this.app.update(cx, |app, cx| app.export_scope_csv(cx));
                    }))
                    .child("Export CSV")
                    .into_any_element();
                let scope_view = render_scope(
                    &chart,
                    &sim,
                    &hidden_signals,
                    false,
                    |name| {
                        let n = name.clone();
                        div()
                            .id(gpui::SharedString::from(format!("popout-tog-{}", name)))
                            .text_xs()
                            .cursor_pointer()
                            .text_color(theme::c(p.text_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let name_inner = n.clone();
                                let _ = this.app.update(cx, |app, cx| {
                                    if !app.hidden_signals.remove(&name_inner) {
                                        app.hidden_signals.insert(name_inner);
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(name)
                            .into_any_element()
                    },
                    Some(export_btn),
                );
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .h_full()
                    .child(scope_view)
                    .into_any_element()
            }
            WorkspaceTab::Chart => div().flex_1().into_any_element(),
        };

        div()
            .size_full()
            .bg(theme::c(p.bg_app))
            .text_color(theme::c(p.text_primary))
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.modifiers.secondary() && ev.keystroke.key == "w" {
                    this.dock_back(window, cx);
                }
            }))
            .child(header)
            .child(body)
    }
}

pub struct SettingsWindow {
    app: gpui::WeakEntity<StateForgeApp>,
    settings: AppSettings,
    saved_settings: AppSettings,
    category: SettingsCategory,
    more_themes_open: bool,
    capturing_shortcut: Option<ShortcutAction>,
    focus_handle: FocusHandle,
    inputs: SettingsInputs,
    status: Option<String>,
}

impl gpui::Focusable for SettingsWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SettingsWindow {
    pub fn new(
        app_entity: gpui::Entity<StateForgeApp>,
        initial_settings: AppSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);
        theme::set_system_appearance(window.appearance());
        theme::set_mode(initial_settings.theme);

        cx.observe_window_appearance(window, |this, window, cx| {
            theme::set_system_appearance(window.appearance());
            if this.settings.theme == ThemeMode::System {
                cx.notify();
            }
        })
        .detach();

        let export_dir = cx.new(|cx| TextInput::new(cx, "generated", false, true));
        let chart_file_path =
            cx.new(|cx| TextInput::new(cx, "stateforge_chart.sf.json", false, true));
        let auto_snapshot_mins = cx.new(|cx| TextInput::new(cx, "0", false, true));
        export_dir.update(cx, |i, cx| {
            i.set_text_silent(initial_settings.export_dir.clone(), cx);
        });
        chart_file_path.update(cx, |i, cx| {
            i.set_text_silent(initial_settings.chart_file_path.clone(), cx);
        });
        auto_snapshot_mins.update(cx, |i, cx| {
            i.set_text_silent(initial_settings.auto_snapshot_interval_mins.to_string(), cx);
        });

        let weak_app = app_entity.downgrade();
        cx.subscribe(&export_dir, move |this, _, ev, cx| match ev {
            TextInputEvent::Changed(txt) => {
                this.settings.export_dir = txt.clone();
                this.status = None;
                cx.notify();
            }
            TextInputEvent::Submitted => {
                this.save_settings(cx);
            }
        })
        .detach();

        cx.subscribe(&chart_file_path, move |this, _, ev, cx| match ev {
            TextInputEvent::Changed(txt) => {
                this.settings.chart_file_path = txt.clone();
                this.status = None;
                cx.notify();
            }
            TextInputEvent::Submitted => {
                this.save_settings(cx);
            }
        })
        .detach();

        cx.subscribe(&auto_snapshot_mins, move |this, _, ev, cx| match ev {
            TextInputEvent::Changed(txt) => {
                let trimmed = txt.trim();
                let parsed = if trimmed.is_empty() {
                    Some(0u32)
                } else {
                    trimmed.parse::<u32>().ok()
                };
                if let Some(mins) = parsed {
                    this.settings.auto_snapshot_interval_mins = mins;
                    this.status = None;
                    cx.notify();
                }
            }
            TextInputEvent::Submitted => {
                this.save_settings(cx);
            }
        })
        .detach();

        let saved_settings = initial_settings.clone();
        Self {
            app: weak_app,
            settings: initial_settings,
            saved_settings,
            category: SettingsCategory::Appearance,
            more_themes_open: false,
            capturing_shortcut: None,
            focus_handle,
            inputs: SettingsInputs {
                export_dir,
                chart_file_path,
                auto_snapshot_mins,
            },
            status: None,
        }
    }

    fn edit_draft(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AppSettings)) {
        f(&mut self.settings);
        self.status = None;
        cx.notify();
    }
}

impl SettingsActions for SettingsWindow {
    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.capturing_shortcut = None;
        let next = self.settings.clone();
        if let Ok(saved) = self.app.update(cx, |app, cx| {
            // Preserve live recent_files managed by the main app.
            let recent_files = app.settings.recent_files.clone();
            app.settings = next;
            app.settings.recent_files = recent_files;
            app.code_lang = match app.settings.default_code_lang {
                DefaultCodeLang::C99 => CodeLang::C99,
                DefaultCodeLang::Rust => CodeLang::Rust,
            };
            app.canvas.space_held = false;
            app.canvas.space_panned = false;
            if app.settings.autosave_enabled {
                app.persist_session_now(false);
            } else {
                app.autosave_task = None;
                app.autosave_dirty = false;
            }
            app.apply_and_save_settings();
            app.sync_system_menus(cx);
            let s = app.settings.clone();
            cx.notify();
            s
        }) {
            self.settings = saved.clone();
            self.saved_settings = saved;
            self.status = Some("Settings saved".to_string());
        }
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.capturing_shortcut = None;
        let _ = self.app.update(cx, |app, cx| {
            theme::set_mode(app.settings.theme);
            app.settings_window = None;
            cx.notify();
        });
        window.remove_window();
    }

    fn set_settings_category(&mut self, cat: SettingsCategory, cx: &mut Context<Self>) {
        self.capturing_shortcut = None;
        self.category = cat;
        cx.notify();
    }

    fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        if matches!(mode, ThemeMode::System | ThemeMode::Dark | ThemeMode::Light) {
            self.more_themes_open = false;
        }
        self.edit_draft(cx, |s| s.theme = mode);
    }

    fn toggle_more_themes(&mut self, cx: &mut Context<Self>) {
        self.more_themes_open = !self.more_themes_open;
        cx.notify();
    }

    fn set_keymap_preset(&mut self, preset: KeymapPreset, cx: &mut Context<Self>) {
        self.capturing_shortcut = None;
        self.edit_draft(cx, |s| s.keymap = preset);
    }

    fn start_capture_shortcut(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.capturing_shortcut = Some(action);
        window.focus(&self.focus_handle);
        cx.notify();
    }

    fn seed_custom_keymap(&mut self, from: KeymapPreset, cx: &mut Context<Self>) {
        self.capturing_shortcut = None;
        self.edit_draft(cx, |s| {
            s.custom_keymap = match from {
                KeymapPreset::MathWorks => CustomKeymap::mathworks_preset(),
                KeymapPreset::Default | KeymapPreset::Custom => CustomKeymap::default(),
            };
        });
    }

    fn toggle_custom_space_pan(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.custom_keymap.space_pan = !s.custom_keymap.space_pan);
    }

    fn toggle_custom_right_drag_dup(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| {
            s.custom_keymap.right_drag_duplicate = !s.custom_keymap.right_drag_duplicate;
        });
    }

    fn toggle_custom_esc_subchart(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| {
            s.custom_keymap.esc_exits_subchart = !s.custom_keymap.esc_exits_subchart;
        });
    }

    fn toggle_show_grid(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.show_grid = !s.show_grid);
    }

    fn toggle_show_minimap(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.show_minimap = !s.show_minimap);
    }

    fn set_grid_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.grid_size = size);
    }

    fn toggle_snap_to_grid(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.snap_to_grid = !s.snap_to_grid);
    }

    fn toggle_show_priorities(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| {
            s.show_transition_priorities = !s.show_transition_priorities;
        });
    }

    fn toggle_show_state_actions(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.show_state_actions = !s.show_state_actions);
    }

    fn toggle_animate_active(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.animate_active_states = !s.animate_active_states);
    }

    fn set_dt_sec(&mut self, dt: f64, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.dt_sec = dt);
    }

    fn nudge_max_broadcasts(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| {
            s.max_event_broadcasts = (s.max_event_broadcasts as i32 + delta).clamp(1, 64) as usize;
        });
    }

    fn set_max_trace(&mut self, max: usize, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.max_trace_entries = max);
    }

    fn set_max_scope(&mut self, max: usize, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.max_scope_samples = max);
    }

    fn toggle_auto_reset(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.auto_reset_on_edit = !s.auto_reset_on_edit);
    }

    fn toggle_autosave(&mut self, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.autosave_enabled = !s.autosave_enabled);
    }

    fn set_auto_snapshot_interval(&mut self, mins: u32, cx: &mut Context<Self>) {
        self.inputs.auto_snapshot_mins.update(cx, |i, cx| {
            i.set_text_silent(mins.to_string(), cx);
        });
        self.edit_draft(cx, |s| s.auto_snapshot_interval_mins = mins);
    }

    fn set_default_code_lang(&mut self, lang: DefaultCodeLang, cx: &mut Context<Self>) {
        self.edit_draft(cx, |s| s.default_code_lang = lang);
    }

    fn reset_settings_defaults(&mut self, cx: &mut Context<Self>) {
        self.capturing_shortcut = None;
        let mut def = AppSettings::default();
        def.recent_files = self.saved_settings.recent_files.clone();
        self.settings = def.clone();
        self.inputs.export_dir.update(cx, |i, cx| {
            i.set_text_silent(def.export_dir.clone(), cx);
        });
        self.inputs.chart_file_path.update(cx, |i, cx| {
            i.set_text_silent(def.chart_file_path.clone(), cx);
        });
        self.inputs.auto_snapshot_mins.update(cx, |i, cx| {
            i.set_text_silent(def.auto_snapshot_interval_mins.to_string(), cx);
        });
        self.status = Some("Defaults loaded — click Save to apply".to_string());
        cx.notify();
    }

    fn export_settings_json(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&dir, Some("stateforge_settings.json"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let msg = match settings.save_to(&path) {
                    Ok(()) => format!("Exported {}", path.display()),
                    Err(e) => format!("Export failed: {}", e),
                };
                let _ = this.update(cx, |win, cx| {
                    win.status = Some(msg.clone());
                    let _ = win.app.update(cx, |app, cx| {
                        app.status_banner = Some(msg);
                        cx.notify();
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn import_settings_json(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import StateForge Settings (.json)".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let res = AppSettings::import_from(&path);
                    let _ = this.update(cx, |win, cx| {
                        match res {
                            Ok(mut loaded) => {
                                win.capturing_shortcut = None;
                                loaded.recent_files = win.saved_settings.recent_files.clone();
                                win.settings = loaded.clone();
                                win.inputs.export_dir.update(cx, |i, cx| {
                                    i.set_text_silent(loaded.export_dir.clone(), cx);
                                });
                                win.inputs.chart_file_path.update(cx, |i, cx| {
                                    i.set_text_silent(loaded.chart_file_path.clone(), cx);
                                });
                                win.inputs.auto_snapshot_mins.update(cx, |i, cx| {
                                    i.set_text_silent(
                                        loaded.auto_snapshot_interval_mins.to_string(),
                                        cx,
                                    );
                                });
                                win.status = Some(format!(
                                    "Imported {} — click Save to apply",
                                    path.display()
                                ));
                            }
                            Err(e) => {
                                win.status = Some(e);
                            }
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.clone();
        theme::set_system_appearance(window.appearance());
        theme::set_mode(settings.theme);

        div()
            .size_full()
            .key_context(if self.capturing_shortcut.is_some() {
                "SfCaptureShortcut"
            } else {
                "SfSettingsWindow"
            })
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if let Some(action) = this.capturing_shortcut {
                    if ev.keystroke.key == "escape" {
                        this.capturing_shortcut = None;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if matches!(ev.keystroke.key.as_str(), "backspace" | "delete")
                        && !ev.keystroke.modifiers.platform
                        && !ev.keystroke.modifiers.control
                        && !ev.keystroke.modifiers.alt
                    {
                        this.capturing_shortcut = None;
                        this.edit_draft(cx, |s| {
                            s.custom_keymap.set(action, String::new());
                        });
                        cx.stop_propagation();
                        return;
                    }
                    if let Some(ks) = StateForgeApp::normalize_keystroke(ev) {
                        this.capturing_shortcut = None;
                        this.edit_draft(cx, |s| {
                            s.custom_keymap.set(action, ks);
                        });
                        cx.stop_propagation();
                        return;
                    }
                    return;
                }
                if ev.keystroke.modifiers.secondary() && ev.keystroke.key == "s" {
                    this.save_settings(cx);
                    cx.stop_propagation();
                    return;
                }
                if ev.keystroke.key == "escape"
                    || (ev.keystroke.modifiers.secondary() && ev.keystroke.key == "w")
                {
                    this.close_settings(window, cx);
                }
            }))
            .child(render_settings_window_content(
                &settings,
                self.settings != self.saved_settings,
                self.more_themes_open,
                self.category,
                self.capturing_shortcut,
                &self.inputs,
                self.status.as_deref(),
                cx,
            ))
    }
}

impl OnboardingActions for StateForgeApp {
    fn onboarding_set_step(&mut self, step: usize, cx: &mut Context<Self>) {
        self.onboarding.step = step.min(ONBOARDING_TOTAL_STEPS - 1);
        cx.notify();
    }

    fn onboarding_set_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.onboarding.draft.theme = mode;
        theme::set_mode(mode);
        cx.notify();
    }

    fn onboarding_set_keymap(&mut self, preset: KeymapPreset, cx: &mut Context<Self>) {
        self.onboarding.draft.keymap = preset;
        cx.notify();
    }

    fn onboarding_toggle_snap(&mut self, cx: &mut Context<Self>) {
        self.onboarding.draft.snap_to_grid = !self.onboarding.draft.snap_to_grid;
        cx.notify();
    }

    fn onboarding_toggle_minimap(&mut self, cx: &mut Context<Self>) {
        self.onboarding.draft.show_minimap = !self.onboarding.draft.show_minimap;
        cx.notify();
    }

    fn onboarding_set_code_lang(&mut self, lang: DefaultCodeLang, cx: &mut Context<Self>) {
        self.onboarding.draft.default_code_lang = lang;
        cx.notify();
    }

    fn onboarding_toggle_autosave(&mut self, cx: &mut Context<Self>) {
        self.onboarding.draft.autosave_enabled = !self.onboarding.draft.autosave_enabled;
        cx.notify();
    }

    fn onboarding_set_snapshot_mins(&mut self, mins: u32, cx: &mut Context<Self>) {
        self.onboarding.draft.auto_snapshot_interval_mins = mins;
        cx.notify();
    }

    fn onboarding_set_start_choice(
        &mut self,
        choice: OnboardingStartChoice,
        cx: &mut Context<Self>,
    ) {
        self.onboarding.start_choice = choice;
        cx.notify();
    }

    fn onboarding_skip(&mut self, cx: &mut Context<Self>) {
        self.onboarding.open = false;
        theme::set_mode(self.settings.theme);
        if !self.settings.onboarding_completed {
            self.settings.onboarding_completed = true;
            let _ = self.settings.save();
        }
        cx.notify();
    }

    fn onboarding_finish(&mut self, cx: &mut Context<Self>) {
        let mut next = self.onboarding.draft.clone();
        next.recent_files = self.settings.recent_files.clone();
        next.onboarding_completed = true;
        let start_choice = self.onboarding.start_choice;
        self.onboarding.open = false;

        self.settings = next;
        self.code_lang = match self.settings.default_code_lang {
            DefaultCodeLang::C99 => CodeLang::C99,
            DefaultCodeLang::Rust => CodeLang::Rust,
        };
        self.canvas.space_held = false;
        self.canvas.space_panned = false;
        if !self.settings.autosave_enabled {
            self.autosave_task = None;
            self.autosave_dirty = false;
        }
        self.apply_and_save_settings();

        match start_choice {
            OnboardingStartChoice::Blank => {
                if self.settings.autosave_enabled {
                    self.persist_session_now(false);
                }
                self.status_banner = Some("Setup complete — ready to build!".to_string());
            }
            OnboardingStartChoice::Example(idx) => {
                self.load_preset(idx, cx);
            }
        }
        cx.notify();
    }
}

impl InspectorActions for StateForgeApp {
    fn set_chart_decomp(&mut self, decomp: Decomposition, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.decomposition = decomp;
        self.on_chart_mutated();
        cx.notify();
    }

    fn set_state_decomp(&mut self, id: u64, decomp: Decomposition, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(st) = self.chart.state_mut(id) {
            st.decomposition = decomp;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn nudge_state_order(&mut self, id: u64, delta: i32, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(st) = self.chart.state_mut(id) {
            let next = (st.execution_order as i32 + delta).max(1) as u32;
            st.execution_order = next;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn toggle_state_breakpoint(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(st) = self.chart.state_mut(id) {
            st.breakpoint = !st.breakpoint;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn toggle_state_exit_breakpoint(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(st) = self.chart.state_mut(id) {
            st.exit_breakpoint = !st.exit_breakpoint;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn toggle_state_subchart(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(st) = self.chart.state_mut(id) {
            st.is_subchart = !st.is_subchart;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn enter_subchart(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.chart.state(id).is_some() {
            self.canvas.view_root = Some(id);
            self.canvas.selection = Selection::None;
            self.canvas.multi_selected.clear();
            self.canvas.fit_to_chart(&self.chart);
            self.sync_inspector_inputs(cx);
            cx.notify();
        }
    }

    fn duplicate_state(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(new_id) = self.chart.duplicate_state(id) {
            self.select(Selection::State(new_id), cx);
            self.on_chart_mutated();
        }
    }

    fn delete_selection(&mut self, cx: &mut Context<Self>) {
        self.inline_edit = None;
        if self.canvas.multi_selected.len() > 1 {
            self.push_undo();
            let ids: Vec<StateId> = self.canvas.multi_selected.iter().copied().collect();
            for id in ids {
                self.chart.delete_state(id);
            }
            self.select(Selection::None, cx);
            self.on_chart_mutated();
            return;
        }
        match self.canvas.selection {
            Selection::None => return,
            Selection::State(id) => {
                self.push_undo();
                self.chart.delete_state(id);
            }
            Selection::Transition(id) => {
                self.push_undo();
                self.chart.delete_transition(id);
            }
            Selection::Junction(id) => {
                self.push_undo();
                self.chart.delete_junction(id);
            }
            Selection::Note(id) => {
                self.push_undo();
                self.chart.delete_note(id);
            }
        }
        self.select(Selection::None, cx);
        self.on_chart_mutated();
    }

    fn nudge_transition_prio(&mut self, id: u64, delta: i32, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tr) = self.chart.transition_mut(id) {
            tr.priority = (tr.priority as i32 + delta).max(1) as u32;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn toggle_transition_inner(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tr) = self.chart.transition_mut(id) {
            tr.is_inner = !tr.is_inner;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn toggle_transition_breakpoint(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tr) = self.chart.transition_mut(id) {
            tr.breakpoint = !tr.breakpoint;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn reset_transition_curve(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tr) = self.chart.transition_mut(id) {
            tr.ctrl_offset = Vec2::ZERO;
            tr.label_offset = Vec2::ZERO;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn set_junction_kind(&mut self, id: u64, kind: JunctionKind, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(j) = self.chart.junction_mut(id) {
            j.kind = kind;
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn align_selected_states(&mut self, mode: AlignMode, cx: &mut Context<Self>) {
        let ids: Vec<StateId> = self.canvas.multi_selected.iter().copied().collect();
        if ids.len() >= 2 {
            self.push_undo();
            self.chart.align_states(&ids, mode);
            self.on_chart_mutated();
            cx.notify();
        }
    }

    fn fire_event(&mut self, name: String, cx: &mut Context<Self>) {
        self.sim.step(&self.chart, Some(&name));
        self.handle_breakpoint_banner();
        cx.notify();
    }

    fn add_event(&mut self, cx: &mut Context<Self>) {
        let name = self.inputs.new_event_name.read(cx).text().trim().to_string();
        if name.is_empty() || self.chart.events.iter().any(|e| e.name == name) {
            return;
        }
        self.push_undo();
        self.chart.events.push(ChartEvent {
            name,
            description: String::new(),
        });
        self.inputs
            .new_event_name
            .update(cx, |i, cx| i.set_text_silent("", cx));
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_event(&mut self, name: String, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.events.retain(|e| e.name != name);
        self.on_chart_mutated();
        cx.notify();
    }

    fn nudge_symbol_val(&mut self, name: String, delta: f64, cx: &mut Context<Self>) {
        self.sim.sync_symbols(&self.chart);
        if let Some(sym) = self.chart.symbols.iter().find(|s| s.name == name) {
            let cur = self
                .sim
                .vars
                .get(&name)
                .copied()
                .unwrap_or(sym.initial_value)
                .as_f64();
            let mut next = cur + delta;
            if let Some(lo) = sym.min {
                next = next.max(lo);
            }
            if let Some(hi) = sym.max {
                next = next.min(hi);
            }
            let coerced = Value::Float(next).coerce_to(sym.data_type);
            self.sim.vars.insert(name, coerced);
        }
        cx.notify();
    }

    fn set_symbol_val_fraction(&mut self, name: String, frac: f64, cx: &mut Context<Self>) {
        self.sim.sync_symbols(&self.chart);
        if let Some(sym) = self.chart.symbols.iter().find(|s| s.name == name) {
            if let (Some(lo), Some(hi)) = (sym.min, sym.max) {
                let val = lo + (hi - lo) * frac.clamp(0.0, 1.0);
                let coerced = Value::Float(val).coerce_to(sym.data_type);
                self.sim.vars.insert(name, coerced);
            }
        }
        cx.notify();
    }

    fn toggle_symbol_bool(&mut self, name: String, cx: &mut Context<Self>) {
        self.sim.sync_symbols(&self.chart);
        let cur = self
            .sim
            .vars
            .get(&name)
            .map(|v| v.as_bool())
            .unwrap_or(false);
        self.sim.vars.insert(name, Value::Bool(!cur));
        cx.notify();
    }

    fn cycle_new_symbol_scope(&mut self, cx: &mut Context<Self>) {
        self.inputs.new_symbol_scope = self.inputs.new_symbol_scope.next();
        cx.notify();
    }

    fn cycle_new_symbol_type(&mut self, cx: &mut Context<Self>) {
        self.inputs.new_symbol_type = self.inputs.new_symbol_type.next();
        cx.notify();
    }

    fn add_symbol(&mut self, cx: &mut Context<Self>) {
        let name = self.inputs.new_symbol_name.read(cx).text().trim().to_string();
        if name.is_empty() || self.chart.symbols.iter().any(|s| s.name == name) {
            return;
        }
        self.push_undo();
        let dt = self.inputs.new_symbol_type;
        let val = dt.default_value();
        self.chart.symbols.push(Symbol {
            name: name.clone(),
            scope: self.inputs.new_symbol_scope,
            data_type: dt,
            initial_value: val,
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        self.sim.vars.insert(name, val);
        self.inputs
            .new_symbol_name
            .update(cx, |i, cx| i.set_text_silent("", cx));
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_symbol(&mut self, name: String, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.symbols.retain(|s| s.name != name);
        self.sim.vars.remove(&name);
        self.on_chart_mutated();
        cx.notify();
    }

    fn add_function(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        let id = self.chart.alloc_id();
        self.chart.functions.push(ChartFunction {
            id,
            name: format!("fn_{}", id),
            params: Vec::new(),
            return_type: DataType::Float,
            body: "return 0;".to_string(),
        });
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_function(&mut self, id: FunctionId, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.functions.retain(|f| f.id != id);
        self.on_chart_mutated();
        cx.notify();
    }

    fn add_message(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        let id = self.chart.alloc_id();
        self.chart.messages.push(ChartMessage {
            name: format!("msg_{}", id),
            data_type: DataType::Float,
            queue_capacity: 8,
        });
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_message(&mut self, name: String, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.messages.retain(|m| m.name != name);
        self.on_chart_mutated();
        cx.notify();
    }

    fn add_enum(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        let id = self.chart.alloc_id();
        self.chart.enums.push(EnumDef {
            name: format!("Enum_{}", id),
            variants: vec![("None".to_string(), 0), ("Active".to_string(), 1)],
        });
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_enum(&mut self, name: String, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.enums.retain(|e| e.name != name);
        self.on_chart_mutated();
        cx.notify();
    }

    fn add_struct(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        let id = self.chart.alloc_id();
        self.chart.structs.push(StructDef {
            name: format!("Struct_{}", id),
            fields: vec![
                ("x".to_string(), DataType::Float),
                ("y".to_string(), DataType::Float),
            ],
        });
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_struct(&mut self, name: String, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.structs.retain(|s| s.name != name);
        self.on_chart_mutated();
        cx.notify();
    }

    fn cycle_symbol_array_len(&mut self, name: String, cx: &mut Context<Self>) {
        if let Some(idx) = self.chart.symbols.iter().position(|s| s.name == name) {
            self.push_undo();
            let sym = &mut self.chart.symbols[idx];
            sym.array_len = match sym.array_len {
                None => Some(4),
                Some(4) => Some(8),
                Some(8) => Some(16),
                _ => None,
            };
            self.on_chart_mutated();
            cx.notify();
        }
    }

    fn cycle_symbol_struct_type(&mut self, name: String, cx: &mut Context<Self>) {
        if let Some(idx) = self.chart.symbols.iter().position(|s| s.name == name) {
            self.push_undo();
            let struct_names: Vec<String> = self.chart.structs.iter().map(|s| s.name.clone()).collect();
            let sym = &mut self.chart.symbols[idx];
            sym.struct_type = if struct_names.is_empty() {
                None
            } else {
                match sym.struct_type.as_deref() {
                    None => Some(struct_names[0].clone()),
                    Some(cur) => struct_names
                        .iter()
                        .position(|n| n == cur)
                        .and_then(|pos| struct_names.get(pos + 1).cloned()),
                }
            };
            self.on_chart_mutated();
            cx.notify();
        }
    }
}

impl TableActions for StateForgeApp {
    fn jump_to_state(&mut self, id: StateId, cx: &mut Context<Self>) {
        self.active_tab = WorkspaceTab::Chart;
        self.select(Selection::State(id), cx);
    }

    fn jump_to_transition(&mut self, id: TransitionId, cx: &mut Context<Self>) {
        self.active_tab = WorkspaceTab::Chart;
        self.select(Selection::Transition(id), cx);
    }

    fn select_truth_table(&mut self, id: TruthTableId, cx: &mut Context<Self>) {
        self.selected_tt = Some(id);
        self.sync_tt_inputs(cx);
        cx.notify();
    }

    fn create_truth_table(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        let id = self.chart.alloc_id();
        self.chart.truth_tables.push(TruthTable {
            id,
            name: format!("TruthTable_{}", id),
            description: "Combinatorial decision matrix".to_string(),
            conditions: vec![TtCondition {
                description: "Condition 1".to_string(),
                expression: "true".to_string(),
            }],
            decisions: vec![TtDecision {
                cells: vec![TtCell::True],
                action_index: 0,
            }],
            actions: vec![TtAction {
                description: "Default Action".to_string(),
                statements: "".to_string(),
            }],
        });
        self.selected_tt = Some(id);
        self.sync_tt_inputs(cx);
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_truth_table(&mut self, id: TruthTableId, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.truth_tables.retain(|t| t.id != id);
        if self.selected_tt == Some(id) {
            self.selected_tt = self.chart.truth_tables.first().map(|t| t.id);
        }
        self.sync_tt_inputs(cx);
        self.on_chart_mutated();
        cx.notify();
    }

    fn add_tt_condition(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            let idx = tt.conditions.len();
            tt.conditions.push(TtCondition {
                description: format!("Condition {}", idx + 1),
                expression: "true".to_string(),
            });
            for dec in &mut tt.decisions {
                dec.cells.push(TtCell::DontCare);
            }
            self.tt_inputs.selected_cond = Some(idx);
            self.tt_inputs
                .cond_desc
                .update(cx, |i, cx| i.set_text_silent(format!("Condition {}", idx + 1), cx));
            self.tt_inputs
                .cond_expr
                .update(cx, |i, cx| i.set_text_silent("true", cx));
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_tt_condition(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            if idx < tt.conditions.len() {
                tt.conditions.remove(idx);
                for dec in &mut tt.decisions {
                    if idx < dec.cells.len() {
                        dec.cells.remove(idx);
                    }
                }
            }
        }
        self.tt_inputs.selected_cond = None;
        self.on_chart_mutated();
        cx.notify();
    }

    fn select_tt_condition(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        if let Some(tt) = self.chart.truth_tables.iter().find(|t| t.id == tt_id) {
            if let Some(cond) = tt.conditions.get(idx) {
                self.tt_inputs.selected_cond = Some(idx);
                let d = cond.description.clone();
                let e = cond.expression.clone();
                self.tt_inputs.cond_desc.update(cx, |i, cx| i.set_text_silent(d, cx));
                self.tt_inputs.cond_expr.update(cx, |i, cx| i.set_text_silent(e, cx));
            }
        }
        cx.notify();
    }

    fn add_tt_action(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            let idx = tt.actions.len();
            tt.actions.push(TtAction {
                description: format!("Action {}", idx + 1),
                statements: String::new(),
            });
            self.tt_inputs.selected_action = Some(idx);
            self.tt_inputs
                .act_desc
                .update(cx, |i, cx| i.set_text_silent(format!("Action {}", idx + 1), cx));
            self.tt_inputs
                .act_stmts
                .update(cx, |i, cx| i.set_text_silent("", cx));
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_tt_action(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        let can_delete = self
            .chart
            .truth_tables
            .iter()
            .find(|t| t.id == tt_id)
            .is_some_and(|tt| tt.actions.len() > 1 && idx < tt.actions.len());
        if !can_delete {
            return;
        }
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            tt.actions.remove(idx);
            let max_idx = tt.actions.len().saturating_sub(1);
            for dec in &mut tt.decisions {
                if dec.action_index > idx {
                    dec.action_index -= 1;
                } else if dec.action_index > max_idx {
                    dec.action_index = max_idx;
                }
            }
        }
        self.tt_inputs.selected_action = None;
        self.on_chart_mutated();
        cx.notify();
    }

    fn select_tt_action(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>) {
        if let Some(tt) = self.chart.truth_tables.iter().find(|t| t.id == tt_id) {
            if let Some(act) = tt.actions.get(idx) {
                self.tt_inputs.selected_action = Some(idx);
                let d = act.description.clone();
                let s = act.statements.clone();
                self.tt_inputs.act_desc.update(cx, |i, cx| i.set_text_silent(d, cx));
                self.tt_inputs.act_stmts.update(cx, |i, cx| i.set_text_silent(s, cx));
            }
        }
        cx.notify();
    }

    fn cycle_tt_cell(
        &mut self,
        tt_id: TruthTableId,
        dec_idx: usize,
        cond_idx: usize,
        cx: &mut Context<Self>,
    ) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            if let Some(dec) = tt.decisions.get_mut(dec_idx) {
                while dec.cells.len() <= cond_idx {
                    dec.cells.push(TtCell::DontCare);
                }
                dec.cells[cond_idx] = dec.cells[cond_idx].cycle();
            }
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn cycle_tt_decision_action(
        &mut self,
        tt_id: TruthTableId,
        dec_idx: usize,
        cx: &mut Context<Self>,
    ) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            let n_act = tt.actions.len().max(1);
            if let Some(dec) = tt.decisions.get_mut(dec_idx) {
                dec.action_index = (dec.action_index + 1) % n_act;
            }
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn evaluate_tt_now(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        if let Some(tt) = self.chart.truth_tables.iter().find(|t| t.id == tt_id).cloned() {
            self.sim.sync_symbols(&self.chart);
            self.sim.evaluate_truth_table(&tt, &self.chart, None);
        }
        cx.notify();
    }

    fn add_tt_decision(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            let n_cond = tt.conditions.len();
            tt.decisions.push(TtDecision {
                cells: vec![TtCell::DontCare; n_cond],
                action_index: 0,
            });
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_tt_decision(&mut self, tt_id: TruthTableId, dec_idx: usize, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(tt) = self.chart.truth_tables.iter_mut().find(|t| t.id == tt_id) {
            if dec_idx < tt.decisions.len() {
                tt.decisions.remove(dec_idx);
            }
        }
        self.on_chart_mutated();
        cx.notify();
    }
}

impl HarnessActions for StateForgeApp {
    fn select_scenario(&mut self, id: u64, cx: &mut Context<Self>) {
        self.selected_scenario = Some(id);
        if let Some(sc) = self.chart.scenarios.iter().find(|s| s.id == id) {
            let n = sc.name.clone();
            self.harness_inputs
                .scenario_name
                .update(cx, |i, cx| i.set_text_silent(n, cx));
        }
        cx.notify();
    }

    fn create_scenario(&mut self, cx: &mut Context<Self>) {
        self.push_undo();
        let id = self.chart.alloc_id();
        let name = format!("Scenario_{}", id);
        self.chart.scenarios.push(TestScenario {
            id,
            name: name.clone(),
            duration_ticks: 5,
            steps: Vec::new(),
            assertions: Vec::new(),
        });
        self.selected_scenario = Some(id);
        self.harness_inputs
            .scenario_name
            .update(cx, |i, cx| i.set_text_silent(name, cx));
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_scenario(&mut self, id: u64, cx: &mut Context<Self>) {
        self.push_undo();
        self.chart.scenarios.retain(|s| s.id != id);
        self.scenario_reports.remove(&id);
        if self.selected_scenario == Some(id) {
            self.selected_scenario = self.chart.scenarios.first().map(|s| s.id);
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn run_selected_scenario(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(sc) = self.chart.scenarios.iter().find(|s| s.id == id).cloned() {
            let report = run_scenario(&self.chart, &sc, &self.settings);
            let status = if report.passed {
                format!("✓ '{}' passed", report.scenario_name)
            } else {
                format!("✕ '{}' failed", report.scenario_name)
            };
            self.scenario_reports.insert(id, report);
            self.status_banner = Some(status);
        }
        cx.notify();
    }

    fn run_all_scenarios(&mut self, cx: &mut Context<Self>) {
        let reports = run_all_scenarios(&self.chart, &self.settings);
        let total = reports.len();
        let passed = reports.iter().filter(|r| r.passed).count();
        for r in reports {
            self.scenario_reports.insert(r.scenario_id, r);
        }
        self.status_banner = Some(format!("Test Harness: {}/{} scenarios passed", passed, total));
        cx.notify();
    }

    fn add_stimulus_step(&mut self, id: u64, cx: &mut Context<Self>) {
        let tick: u64 = self
            .harness_inputs
            .step_tick
            .read(cx)
            .text()
            .trim()
            .parse()
            .unwrap_or(1);
        let var_name = self.harness_inputs.step_var.read(cx).text().trim().to_string();
        let val_str = self.harness_inputs.step_val.read(cx).text().trim().to_string();
        let ev_str = self.harness_inputs.step_event.read(cx).text().trim().to_string();
        let mut set_vars = Vec::new();
        if !var_name.is_empty() && !val_str.is_empty() {
            let val = if val_str.eq_ignore_ascii_case("true") {
                Value::Bool(true)
            } else if val_str.eq_ignore_ascii_case("false") {
                Value::Bool(false)
            } else if let Ok(i) = val_str.parse::<i64>() {
                Value::Int(i)
            } else if let Ok(f) = val_str.parse::<f64>() {
                Value::Float(f)
            } else {
                Value::Float(0.0)
            };
            set_vars.push((var_name, val));
        }
        let fire_event = if ev_str.is_empty() { None } else { Some(ev_str) };
        if set_vars.is_empty() && fire_event.is_none() {
            return;
        }
        self.push_undo();
        if let Some(sc) = self.chart.scenarios.iter_mut().find(|s| s.id == id) {
            if tick > sc.duration_ticks {
                sc.duration_ticks = tick;
            }
            sc.steps.push(StimulusStep {
                tick,
                set_vars,
                fire_event,
            });
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_stimulus_step(&mut self, id: u64, idx: usize, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(sc) = self.chart.scenarios.iter_mut().find(|s| s.id == id) {
            if idx < sc.steps.len() {
                sc.steps.remove(idx);
            }
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn add_assertion(&mut self, id: u64, cx: &mut Context<Self>) {
        let tick: u64 = self
            .harness_inputs
            .assert_tick
            .read(cx)
            .text()
            .trim()
            .parse()
            .unwrap_or(1);
        let desc = self.harness_inputs.assert_desc.read(cx).text().trim().to_string();
        let expr = self.harness_inputs.assert_expr.read(cx).text().trim().to_string();
        if expr.is_empty() {
            return;
        }
        self.push_undo();
        if let Some(sc) = self.chart.scenarios.iter_mut().find(|s| s.id == id) {
            if tick > sc.duration_ticks {
                sc.duration_ticks = tick;
            }
            sc.assertions.push(TestAssertion {
                tick,
                description: if desc.is_empty() { expr.clone() } else { desc },
                expression: expr,
            });
        }
        self.on_chart_mutated();
        cx.notify();
    }

    fn delete_assertion(&mut self, id: u64, idx: usize, cx: &mut Context<Self>) {
        self.push_undo();
        if let Some(sc) = self.chart.scenarios.iter_mut().find(|s| s.id == id) {
            if idx < sc.assertions.len() {
                sc.assertions.remove(idx);
            }
        }
        self.on_chart_mutated();
        cx.notify();
    }
}

#[derive(Debug, Clone)]
enum FindItem {
    State(StateId, String),
    Transition(TransitionId, String),
    Event(String),
    Symbol(String),
    Function(String),
    Message(String),
}

impl FindItem {
    fn kind_tag(&self) -> &'static str {
        match self {
            FindItem::State(_, _) => "STATE",
            FindItem::Transition(_, _) => "TRANS",
            FindItem::Event(_) => "EVENT",
            FindItem::Symbol(_) => "SYMBOL",
            FindItem::Function(_) => "FUNC",
            FindItem::Message(_) => "MSG",
        }
    }

    fn label(&self) -> String {
        match self {
            FindItem::State(_, s)
            | FindItem::Transition(_, s)
            | FindItem::Event(s)
            | FindItem::Symbol(s)
            | FindItem::Function(s)
            | FindItem::Message(s) => s.clone(),
        }
    }
}

impl StateForgeApp {
    fn find_matches(&self, query: &str) -> Vec<FindItem> {
        let q = query.trim().to_lowercase();
        let matches_q = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let mut out = Vec::new();
        for st in &self.chart.states {
            if matches_q(&st.name) || matches_q(&st.actions_text) {
                out.push(FindItem::State(st.id, st.name.clone()));
            }
        }
        for tr in &self.chart.transitions {
            let disp = if tr.label.trim().is_empty() {
                format!("Transition #{}", tr.id)
            } else {
                tr.label.clone()
            };
            if matches_q(&disp) {
                out.push(FindItem::Transition(tr.id, disp));
            }
        }
        for ev in &self.chart.events {
            if matches_q(&ev.name) {
                out.push(FindItem::Event(ev.name.clone()));
            }
        }
        for sym in &self.chart.symbols {
            if matches_q(&sym.name) {
                out.push(FindItem::Symbol(sym.name.clone()));
            }
        }
        for func in &self.chart.functions {
            if matches_q(&func.name) {
                out.push(FindItem::Function(func.name.clone()));
            }
        }
        for msg in &self.chart.messages {
            if matches_q(&msg.name) {
                out.push(FindItem::Message(msg.name.clone()));
            }
        }
        out.truncate(24);
        out
    }

    fn jump_to_find_item(&mut self, item: FindItem, cx: &mut Context<Self>) {
        self.active_tab = WorkspaceTab::Chart;
        match item {
            FindItem::State(sid, _) => {
                if let Some(st) = self.chart.state(sid).cloned() {
                    if !self.canvas.is_state_visible(&self.chart, sid) {
                        self.canvas.view_root = st.parent;
                    }
                    self.select(Selection::State(sid), cx);
                    self.pan_to_world(st.rect.center());
                }
            }
            FindItem::Transition(tid, _) => {
                if let Some(tr) = self.chart.transition(tid).cloned() {
                    if !self.canvas.is_transition_visible(&self.chart, &tr) {
                        self.canvas.view_root = tr.source.and_then(|ep| self.chart.endpoint_parent(ep));
                    }
                    self.select(Selection::Transition(tid), cx);
                    if let Some(geom) = compute_transition_geom(&self.chart, &tr) {
                        let mid = Vec2::new(
                            0.25 * geom.p0.x + 0.5 * geom.ctrl.x + 0.25 * geom.p1.x,
                            0.25 * geom.p0.y + 0.5 * geom.ctrl.y + 0.25 * geom.p1.y,
                        );
                        self.pan_to_world(mid);
                    }
                }
            }
            FindItem::Event(name) => {
                self.status_banner = Some(format!("Event: {}", name));
            }
            FindItem::Symbol(name) => {
                self.status_banner = Some(format!("Symbol: {}", name));
            }
            FindItem::Function(name) => {
                self.status_banner = Some(format!("Function: {}", name));
            }
            FindItem::Message(name) => {
                self.status_banner = Some(format!("Message: {}", name));
            }
        }
        self.find_open = false;
        self.pending_focus_canvas = true;
        cx.notify();
    }

    fn jump_to_first_find_match(&mut self, cx: &mut Context<Self>) {
        let q = self.find_input.read(cx).text().to_string();
        if let Some(first) = self.find_matches(&q).into_iter().next() {
            self.jump_to_find_item(first, cx);
        }
    }

    #[allow(dead_code)]
    fn window_menu_defs() -> Vec<(&'static str, Vec<WindowMenuItem>)> {
        let m = primary_mod_label();
        vec![
            (
                "File",
                vec![
                    WindowMenuItem::Action("New Blank Chart", format!("{}+N", m), 0),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Open Chart...", format!("{}+O", m), 1),
                    WindowMenuItem::Submenu("Open Recent", "Open Recent"),
                    WindowMenuItem::Submenu("Examples", "Examples"),
                    WindowMenuItem::Action("Save Chart", format!("{}+S", m), 2),
                    WindowMenuItem::Action("Save Chart As...", format!("Shift+{}+S", m), 3),
                    WindowMenuItem::Action("Save Snapshot", String::new(), 34),
                    WindowMenuItem::Action("Version History...", String::new(), 35),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Import Simulink .slx...", String::new(), 4),
                    WindowMenuItem::Action("Import Parameters (.m)...", String::new(), 37),
                    WindowMenuItem::Action("Export Simulink .slx...", String::new(), 27),
                    WindowMenuItem::Action("Export SCXML...", String::new(), 28),
                    WindowMenuItem::Action("Export SVG Diagram...", String::new(), 5),
                    WindowMenuItem::Action("Export Mermaid...", String::new(), 6),
                    WindowMenuItem::Action("Export Generated Code", format!("{}+E", m), 7),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Settings...", format!("{}+,", m), 8),
                    WindowMenuItem::Action("Quit StateForge", format!("{}+Q", m), 9),
                ],
            ),
            (
                "Edit",
                vec![
                    WindowMenuItem::Action("Undo", format!("{}+Z", m), 10),
                    WindowMenuItem::Action("Redo", format!("{}+Shift+Z", m), 11),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Copy", format!("{}+C", m), 12),
                    WindowMenuItem::Action("Paste", format!("{}+V", m), 13),
                    WindowMenuItem::Action("Duplicate State", format!("{}+D", m), 14),
                    WindowMenuItem::Action("Delete Selection", "Del".to_string(), 15),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Align Selected Left", String::new(), 16),
                    WindowMenuItem::Action("Align Selected Top", String::new(), 17),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Find / Quick-Jump...", format!("{}+F", m), 29),
                    WindowMenuItem::Action("Auto-Layout Chart", format!("Shift+{}+L", m), 30),
                ],
            ),
            (
                "Simulation",
                vec![
                    WindowMenuItem::Action("Run / Pause", "F5".to_string(), 18),
                    WindowMenuItem::Action("Step Forward", "F10".to_string(), 19),
                    WindowMenuItem::Action("Step Back", "Shift+F10".to_string(), 20),
                    WindowMenuItem::Action("Reset", format!("Shift+{}+T", m), 21),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Toggle Coverage Highlighting", String::new(), 22),
                ],
            ),
            (
                "View",
                vec![
                    WindowMenuItem::Action("Fit Chart to View", format!("{}+0", m), 23),
                    WindowMenuItem::Action("Zoom In", format!("{}+=", m), 24),
                    WindowMenuItem::Action("Zoom Out", format!("{}+-", m), 25),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Toggle Minimap", String::new(), 31),
                    WindowMenuItem::Action("Toggle Left Palette", String::new(), 32),
                    WindowMenuItem::Action("Toggle Right Inspector", String::new(), 33),
                    WindowMenuItem::Action("Toggle Bottom Drawer", format!("{}+J", m), 26),
                    WindowMenuItem::Separator,
                    WindowMenuItem::Action("Welcome & Setup Guide...", String::new(), 36),
                ],
            ),
        ]
    }

    #[allow(dead_code)]
    fn render_window_menu_bar(&self, p: theme::ThemePalette, cx: &mut Context<Self>) -> gpui::Div {
        let menus = Self::window_menu_defs();

        let mut bar = div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py(px(3.0))
            .bg(theme::c(p.bg_app))
            .border_b_1()
            .border_color(theme::c(p.border_subtle));

        for (mi, (menu_name, _items)) in menus.iter().enumerate() {
            let name = *menu_name;
            let is_open = self.open_menu == Some(name);

            bar = bar.child(
                div()
                    .id(("win-menu-btn", mi))
                    .px_2()
                    .py(px(3.0))
                    .rounded_sm()
                    .cursor_pointer()
                    .text_xs()
                    .bg(if is_open {
                        theme::hsla_alpha(p.accent_blue, 0.20)
                    } else {
                        theme::hsla_alpha(p.bg_app, 0.0)
                    })
                    .text_color(if is_open {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.text_secondary)
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.open_menu.is_some() && this.open_menu != Some(name) {
                            this.open_menu = Some(name);
                            this.open_submenu = None;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_submenu = None;
                        this.open_menu = if this.open_menu == Some(name) {
                            None
                        } else {
                            Some(name)
                        };
                        cx.notify();
                    }))
                    .child(name),
            );
        }

        bar
    }

    fn render_recent_submenu(
        &self,
        p: theme::ThemePalette,
        panel_id: (&'static str, usize),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let mut sub = div()
            .id(panel_id)
            .occlude()
            .absolute()
            .left(px(226.0))
            .top(px(-4.0))
            .w(px(280.0))
            .py_1()
            .rounded_md()
            .bg(theme::c(p.bg_panel))
            .border_1()
            .border_color(theme::c(p.border_strong))
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        if self.settings.recent_files.is_empty() {
            sub = sub.child(
                div()
                    .px_3()
                    .py(px(5.0))
                    .text_xs()
                    .text_color(theme::c(p.text_muted))
                    .child("No Recent Files"),
            );
        } else {
            for (ri, rpath) in self.settings.recent_files.iter().enumerate() {
                let path_clone = rpath.clone();
                let label = recent_file_label(rpath, &self.settings.recent_files);
                sub = sub.child(
                    div()
                        .id(("recent-file-item", ri))
                        .px_3()
                        .py(px(5.0))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_menu = None;
                            this.open_submenu = None;
                            this.load_chart_from_path(PathBuf::from(&path_clone), cx);
                        }))
                        .child(label),
                );
            }
            sub = sub
                .child(
                    div()
                        .my_1()
                        .mx_2()
                        .h(px(1.0))
                        .bg(theme::c(p.border_subtle)),
                )
                .child(
                    div()
                        .id("recent-files-clear")
                        .px_3()
                        .py(px(5.0))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_secondary))
                        .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_menu = None;
                            this.open_submenu = None;
                            this.clear_recent_files(cx);
                        }))
                        .child("Clear Recent"),
                );
        }
        sub
    }

    fn render_examples_submenu(
        &self,
        p: theme::ThemePalette,
        panel_id: (&'static str, usize),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let mut sub = div()
            .id(panel_id)
            .occlude()
            .absolute()
            .left(px(226.0))
            .top(px(-4.0))
            .w(px(220.0))
            .py_1()
            .rounded_md()
            .bg(theme::c(p.bg_panel))
            .border_1()
            .border_color(theme::c(p.border_strong))
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        for (name, idx) in EXAMPLE_PRESETS {
            let idx = *idx;
            sub = sub.child(
                div()
                    .id(("example-preset-item", idx))
                    .px_3()
                    .py(px(5.0))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme::c(p.text_primary))
                    .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_menu = None;
                        this.open_submenu = None;
                        this.load_preset(idx, cx);
                    }))
                    .child(*name),
            );
        }
        sub
    }

    fn render_open_menu_overlay(
        &self,
        p: theme::ThemePalette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let open = self.open_menu?;
        let menus = Self::window_menu_defs();
        let (mi, (_, items)) = menus
            .iter()
            .enumerate()
            .find(|(_, (name, _))| *name == open)?;
        let left_x = match mi {
            0 => 8.0,
            1 => 48.0,
            2 => 90.0,
            _ => 166.0,
        };
        let mut panel = div()
            .id(("win-menu-drop", mi))
            .occlude()
            .absolute()
            .left(px(left_x))
            .top(px(26.0))
            .w(px(230.0))
            .py_1()
            .rounded_md()
            .bg(theme::c(p.bg_panel))
            .border_1()
            .border_color(theme::c(p.border_strong))
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        for (ii, item) in items.iter().enumerate() {
            match item {
                WindowMenuItem::Separator => {
                    panel = panel.child(
                        div()
                            .my_1()
                            .mx_2()
                            .h(px(1.0))
                            .bg(theme::c(p.border_subtle)),
                    );
                }
                WindowMenuItem::Submenu(label, sub_id) => {
                    let sub_id = *sub_id;
                    let sub_open = self.open_submenu == Some(sub_id);
                    panel = panel.child(
                        div()
                            .id(("win-menu-sub", mi * 100 + ii))
                            .relative()
                            .px_3()
                            .py(px(5.0))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .bg(if sub_open {
                                theme::hsla_alpha(p.accent_blue, 0.18)
                            } else {
                                theme::hsla_alpha(p.bg_panel, 0.0)
                            })
                            .text_color(theme::c(p.text_primary))
                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered && this.open_submenu != Some(sub_id) {
                                    this.open_submenu = Some(sub_id);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_submenu = Some(sub_id);
                                cx.notify();
                            }))
                            .child(*label)
                            .child(div().text_color(theme::c(p.text_muted)).child("▸"))
                            .children(sub_open.then(|| {
                                match sub_id {
                                    "Examples" => self.render_examples_submenu(
                                        p,
                                        ("win-submenu-drop", mi * 100 + ii),
                                        cx,
                                    ),
                                    _ => self.render_recent_submenu(
                                        p,
                                        ("win-submenu-drop", mi * 100 + ii),
                                        cx,
                                    ),
                                }
                            })),
                    );
                }
                WindowMenuItem::Action(label, shortcut, cmd_id) => {
                    let cid = *cmd_id;
                    panel = panel.child(
                        div()
                            .id(("win-menu-item", mi * 100 + ii))
                            .px_3()
                            .py(px(5.0))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(theme::c(p.text_primary))
                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                if *hovered && this.open_submenu.is_some() {
                                    this.open_submenu = None;
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_menu = None;
                                this.open_submenu = None;
                                match cid {
                                    0 => this.new_blank_chart(cx),
                                    1 => this.prompt_open_chart(cx),
                                    2 => this.save_chart_json(cx),
                                    3 => this.prompt_save_as(cx),
                                    4 => this.prompt_import_slx(cx),
                                    5 => this.prompt_export_svg(cx),
                                    6 => this.prompt_export_mermaid(cx),
                                    7 => this.export_generated_code(this.code_lang, cx),
                                    8 => this.open_or_focus_settings(cx),
                                    9 => cx.dispatch_action(&QuitApp),
                                    10 => this.undo(cx),
                                    11 => this.redo(cx),
                                    12 => this.copy_selected(cx),
                                    13 => this.paste_copied(cx),
                                    14 => {
                                        if let Selection::State(sid) = this.canvas.selection {
                                            this.duplicate_state(sid, cx);
                                        }
                                    }
                                    15 => this.delete_selection(cx),
                                    16 => this.align_selected_states(AlignMode::Left, cx),
                                    17 => this.align_selected_states(AlignMode::Top, cx),
                                    18 => this.toggle_run(cx),
                                    19 => this.step_once(cx),
                                    20 => this.step_back(cx),
                                    21 => this.reset_sim(cx),
                                    22 => {
                                        this.canvas.show_coverage = !this.canvas.show_coverage;
                                        cx.notify();
                                    }
                                    23 => {
                                        this.canvas.fit_to_chart(&this.chart);
                                        cx.notify();
                                    }
                                    24 => {
                                        this.canvas.zoom =
                                            (this.canvas.zoom * 1.15).clamp(0.25, 2.5);
                                        cx.notify();
                                    }
                                    25 => {
                                        this.canvas.zoom =
                                            (this.canvas.zoom * 0.85).clamp(0.25, 2.5);
                                        cx.notify();
                                    }
                                    26 => {
                                        this.drawer_open = !this.drawer_open;
                                        cx.notify();
                                    }
                                    27 => this.prompt_export_slx(cx),
                                    28 => this.prompt_export_scxml(cx),
                                    29 => {
                                        this.find_open = true;
                                        this.pending_focus_find = true;
                                        cx.notify();
                                    }
                                    30 => this.auto_layout_chart(cx),
                                    31 => {
                                        this.settings.show_minimap = !this.settings.show_minimap;
                                        this.apply_and_save_settings();
                                        cx.notify();
                                    }
                                    32 => {
                                        this.left_pane_open = !this.left_pane_open;
                                        cx.notify();
                                    }
                                    33 => {
                                        this.right_pane_open = !this.right_pane_open;
                                        cx.notify();
                                    }
                                    34 => this.save_manual_snapshot(cx),
                                    35 => this.open_version_history(cx),
                                    36 => {
                                        this.onboarding =
                                            OnboardingState::open_with(&this.settings);
                                        cx.notify();
                                    }
                                    37 => this.prompt_import_params(cx),
                                    _ => {}
                                }
                            }))
                            .child(label.to_string())
                            .child(
                                div()
                                    .text_color(theme::c(p.text_muted))
                                    .child(shortcut.clone()),
                            ),
                    );
                }
            }
        }

        Some(panel)
    }
}

fn render_collapsed_side_rail(
    id: &'static str,
    is_left: bool,
    arrow: &'static str,
    p: theme::ThemePalette,
) -> gpui::Stateful<gpui::Div> {
    let rail = div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .w(px(24.0))
        .h_full()
        .pt_2()
        .cursor_pointer()
        .bg(theme::c(p.bg_panel))
        .hover(|s| s.bg(theme::c(p.bg_elevated)))
        .child(
            div()
                .text_xs()
                .text_color(theme::c(p.text_secondary))
                .child(arrow),
        );
    if is_left {
        rail.border_r_1().border_color(theme::c(p.border_subtle))
    } else {
        rail.border_l_1().border_color(theme::c(p.border_subtle))
    }
}

impl Render for StateForgeApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.autosave_dirty {
            self.autosave_dirty = false;
            self.schedule_autosave(cx);
        }
        if self.pending_focus_canvas {
            self.pending_focus_canvas = false;
            window.focus(&self.canvas_focus);
        }
        if self.pending_focus_find {
            self.pending_focus_find = false;
            let fh = self.find_input.read(cx).focus_handle.clone();
            window.focus(&fh);
        }
        theme::set_system_appearance(window.appearance());
        theme::set_mode(if self.onboarding.open {
            self.onboarding.draft.theme
        } else {
            self.settings.theme
        });
        let p = theme::palette();
        let err_count = self
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let warn_count = self
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count();
        let cov = self.sim.coverage_report(&self.chart);

        // Document tab bar (placed in its own strip below the menu bar)
        let mut doc_tab_bar = div().flex().items_center().gap_1().flex_shrink_0();
        for idx in 0..self.docs.len() {
            let active = idx == self.active_doc_idx;
            let dirty = self.tab_is_dirty(idx);
            let title = self.tab_title(idx);
            let slot_id = self.docs[idx].id;
            let confirm_close = self.pending_close_tab == Some(slot_id);
            doc_tab_bar = doc_tab_bar.child(
                div()
                    .id(("doc-tab", slot_id as usize))
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr(px(5.0))
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .bg(if active {
                        theme::hsla_alpha(p.accent_blue, 0.22)
                    } else {
                        theme::c(p.bg_elevated)
                    })
                    .border_1()
                    .border_color(if confirm_close {
                        theme::c(p.accent_danger)
                    } else if active {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.border_subtle)
                    })
                    .text_color(if active {
                        theme::c(p.text_primary)
                    } else {
                        theme::c(p.text_secondary)
                    })
                    .hover(|s| {
                        if active {
                            s
                        } else {
                            s.bg(theme::hsla_alpha(p.accent_blue, 0.10))
                                .text_color(theme::c(p.text_primary))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.switch_to_tab(idx, cx)))
                    .child(title)
                    .children(dirty.then(|| {
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::c(p.accent_warning))
                            .child("•")
                    }))
                    .child(
                        div()
                            .id(("doc-tab-close", slot_id as usize))
                            .px(px(3.0))
                            .rounded_sm()
                            .text_xs()
                            .text_color(if confirm_close {
                                theme::c(p.accent_danger)
                            } else {
                                theme::c(p.text_muted)
                            })
                            .hover(|s| {
                                s.bg(theme::hsla_alpha(p.accent_danger, 0.18))
                                    .text_color(theme::c(p.accent_danger))
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_tab(idx, cx);
                            }))
                            .child("×"),
                    ),
            );
        }

        let tabs = [
            (WorkspaceTab::Chart, "Chart"),
            (WorkspaceTab::TransitionTable, "Transition Table"),
            (WorkspaceTab::TruthTables, "Truth Tables"),
            (WorkspaceTab::TestHarness, "Test Harness"),
            (WorkspaceTab::CodeGen, "Code Gen"),
            (WorkspaceTab::Scope, "Scope"),
        ];
        let mut tab_bar = div().flex().items_center().gap_1();
        for (i, (tab, label)) in tabs.iter().enumerate() {
            let active = self.active_tab == *tab;
            let popped = self.popout_windows.contains_key(tab);
            let t = *tab;
            let can_popout = t != WorkspaceTab::Chart;
            tab_bar = tab_bar.child(
                div()
                    .id(("ws-tab", i))
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr(if can_popout { px(5.0) } else { px(8.0) })
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .bg(if active {
                        theme::c(p.accent_blue)
                    } else if popped {
                        theme::hsla_alpha(p.accent_blue, 0.14)
                    } else {
                        theme::c(p.bg_elevated)
                    })
                    .border_1()
                    .border_color(if active || popped {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.border_subtle)
                    })
                    .text_color(if active {
                        theme::c(p.bg_app)
                    } else if popped {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.text_primary)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.inline_edit.is_some() {
                            this.commit_inline_edit(cx);
                        }
                        if this.popout_windows.contains_key(&t) {
                            this.popout_workspace_tab(t, cx);
                        } else {
                            this.active_tab = t;
                            window.focus(&this.root_focus);
                            cx.notify();
                        }
                    }))
                    .child(*label)
                    .children(can_popout.then(|| {
                        div()
                            .id(("ws-tab-popout", i))
                            .px(px(3.0))
                            .rounded_sm()
                            .text_xs()
                            .text_color(if active {
                                theme::c(p.bg_app)
                            } else if popped {
                                theme::c(p.accent_blue)
                            } else {
                                theme::c(p.text_muted)
                            })
                            .hover(|s| {
                                if active {
                                    s.bg(theme::hsla_alpha(0x000000, 0.16))
                                } else {
                                    s.bg(theme::hsla_alpha(p.accent_blue, 0.18))
                                        .text_color(theme::c(p.accent_blue))
                                }
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.popout_workspace_tab(t, cx);
                            }))
                            .child("↗")
                    })),
            );
        }

        let doc_tab_strip = div()
            .id("sf-doc-tab-strip")
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py(px(4.0))
            .bg(theme::c(p.bg_app))
            .border_b_1()
            .border_color(theme::c(p.border_subtle))
            .overflow_x_scroll()
            .child(
                div()
                    .id("btn-new-chart")
                    .flex_shrink_0()
                    .px_2()
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .bg(theme::hsla_alpha(p.accent_blue, 0.14))
                    .border_1()
                    .border_color(theme::c(p.accent_blue))
                    .text_color(theme::c(p.accent_blue))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.new_blank_chart(cx);
                    }))
                    .child("+ New"),
            )
            .child(doc_tab_bar);

        let top_bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .min_h(px(40.0))
            .px_2()
            .py_1()
            .gap_2()
            .bg(theme::c(p.bg_panel))
            .border_b_1()
            .border_color(theme::c(p.border_subtle))
            .child(tab_bar)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("btn-sim-reset")
                            .px_2()
                            .py(px(4.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::c(p.bg_elevated))
                            .border_1()
                            .border_color(theme::c(p.border_subtle))
                            .text_color(theme::c(p.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| this.reset_sim(cx)))
                            .child("Reset"),
                    )
                    .child(
                        div()
                            .id("btn-sim-back")
                            .px_2()
                            .py(px(4.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::c(p.bg_elevated))
                            .border_1()
                            .border_color(theme::c(p.border_subtle))
                            .text_color(if self.sim.can_step_back() {
                                theme::c(p.text_primary)
                            } else {
                                theme::c(p.text_muted)
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.step_back(cx)))
                            .child("◀ Back"),
                    )
                    .child(
                        div()
                            .id("btn-sim-step")
                            .px_2()
                            .py(px(4.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::c(p.bg_elevated))
                            .border_1()
                            .border_color(theme::c(p.accent_blue))
                            .text_color(theme::c(p.accent_blue))
                            .on_click(cx.listener(|this, _, _, cx| this.step_once(cx)))
                            .child("Step"),
                    )
                    .child(
                        div()
                            .id("btn-sim-run")
                            .px_3()
                            .py(px(4.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .bg(if self.sim_running {
                                theme::c(p.accent_warning)
                            } else {
                                theme::c(p.accent_success)
                            })
                            .text_color(theme::c(p.bg_app))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_run(cx)))
                            .child(if self.sim_running { "Pause" } else { "Run" }),
                    )
                    .child(
                        div()
                            .id("btn-sim-speed")
                            .px_2()
                            .py(px(4.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::c(p.bg_elevated))
                            .text_color(theme::c(p.text_secondary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sim_speed = this.sim_speed.next();
                                if this.sim_running {
                                    this.stop_sim();
                                    this.toggle_run(cx);
                                } else {
                                    cx.notify();
                                }
                            }))
                            .child(self.sim_speed.label()),
                    )
                    .child(
                        div()
                            .id("btn-cov-toggle")
                            .px_2()
                            .py(px(4.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .bg(if self.canvas.show_coverage {
                                theme::hsla_alpha(p.accent_success, 0.2)
                            } else {
                                theme::c(p.bg_elevated)
                            })
                            .border_1()
                            .border_color(if self.canvas.show_coverage {
                                theme::c(p.accent_success)
                            } else {
                                theme::c(p.border_subtle)
                            })
                            .text_color(if self.canvas.show_coverage {
                                theme::c(p.accent_success)
                            } else {
                                theme::c(p.text_secondary)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.canvas.show_coverage = !this.canvas.show_coverage;
                                cx.notify();
                            }))
                            .child(format!("Cov {:.0}%", cov.state_pct())),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(4.0))
                            .rounded_md()
                            .bg(theme::c(p.bg_input))
                            .font_family(theme::MONO_FONT)
                            .text_xs()
                            .text_color(theme::c(p.accent_blue))
                            .child(format!("T{} · {:.1}s", self.sim.tick, self.sim.sim_time)),
                    ),
            );

        // Left Tool Palette (shown on Chart tab)
        let tools = [
            ToolMode::Select,
            ToolMode::AddState,
            ToolMode::AddParallelState,
            ToolMode::AddTransition,
            ToolMode::AddDefaultTransition,
            ToolMode::AddJunction,
            ToolMode::AddHistory,
            ToolMode::AddNote,
        ];
        let mut left_palette = div()
            .flex()
            .flex_col()
            .w(px(136.0))
            .h_full()
            .p_2()
            .gap_1()
            .bg(theme::c(p.bg_panel))
            .border_r_1()
            .border_color(theme::c(p.border_subtle))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::c(p.text_muted))
                            .child("PALETTE"),
                    )
                    .child(
                        div()
                            .id("left-pane-toggle")
                            .px_1()
                            .py(px(1.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(theme::c(p.text_secondary))
                            .hover(|s| s.bg(theme::c(p.bg_elevated)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.left_pane_open = false;
                                cx.notify();
                            }))
                            .child("◀"),
                    ),
            );

        for (i, tool) in tools.iter().enumerate() {
            let active = self.canvas.tool == *tool;
            let t = *tool;
            left_palette = left_palette.child(
                div()
                    .id(("tool", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py(px(5.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .bg(if active {
                        theme::hsla_alpha(p.accent_blue, 0.22)
                    } else {
                        theme::c(p.bg_elevated)
                    })
                    .border_1()
                    .border_color(if active {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.border_subtle)
                    })
                    .text_color(theme::c(p.text_primary))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.canvas.tool = t;
                        cx.notify();
                    }))
                    .child(t.label())
                    .children(match self.settings.keymap {
                        KeymapPreset::Default => Some(
                            div()
                                .text_color(theme::c(p.text_muted))
                                .child(t.shortcut()),
                        ),
                        KeymapPreset::MathWorks => None,
                        KeymapPreset::Custom => {
                            let action = match t {
                                ToolMode::Select => ShortcutAction::SelectTool,
                                ToolMode::AddState => ShortcutAction::AddState,
                                ToolMode::AddParallelState => ShortcutAction::AddParallel,
                                ToolMode::AddTransition => ShortcutAction::AddTransition,
                                ToolMode::AddDefaultTransition => {
                                    ShortcutAction::AddDefaultTransition
                                }
                                ToolMode::AddJunction => ShortcutAction::AddJunction,
                                ToolMode::AddHistory => ShortcutAction::AddHistory,
                                ToolMode::AddNote => ShortcutAction::AddNote,
                            };
                            let raw = self.settings.custom_keymap.get(action);
                            if raw.is_empty() {
                                None
                            } else {
                                Some(
                                    div()
                                        .text_color(theme::c(p.text_muted))
                                        .child(display_keystroke(raw)),
                                )
                            }
                        }
                    }),
            );
        }

        left_palette = left_palette
            .child(div().flex_1())
            .child(
                div()
                    .id("btn-fit-view")
                    .px_2()
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_center()
                    .bg(theme::c(p.bg_elevated))
                    .border_1()
                    .border_color(theme::c(p.border_subtle))
                    .text_color(theme::c(p.text_primary))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.canvas.fit_to_chart(&this.chart);
                        cx.notify();
                    }))
                    .child("Fit View (F)"),
            )
            .child(
                div()
                    .id("btn-auto-layout")
                    .px_2()
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_center()
                    .bg(theme::c(p.bg_elevated))
                    .border_1()
                    .border_color(theme::c(p.border_subtle))
                    .text_color(theme::c(p.text_primary))
                    .on_click(cx.listener(|this, _, _, cx| this.auto_layout_chart(cx)))
                    .child("Layout"),
            )
            .child(
                div()
                    .id("btn-grid-snap")
                    .px_2()
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_center()
                    .bg(if self.canvas.snap_to_grid {
                        theme::hsla_alpha(p.accent_blue, 0.16)
                    } else {
                        theme::c(p.bg_elevated)
                    })
                    .border_1()
                    .border_color(theme::c(p.border_subtle))
                    .text_color(theme::c(p.text_primary))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.snap_to_grid = !this.settings.snap_to_grid;
                        this.apply_and_save_settings();
                        cx.notify();
                    }))
                    .child(if self.canvas.snap_to_grid {
                        "Grid Snap: ON"
                    } else {
                        "Grid Snap: OFF"
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .id("btn-zoom-out")
                            .px_2()
                            .py(px(2.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::c(p.bg_elevated))
                            .border_1()
                            .border_color(theme::c(p.border_subtle))
                            .text_color(theme::c(p.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.canvas.zoom = (this.canvas.zoom * 0.85).clamp(0.25, 2.5);
                                cx.notify();
                            }))
                            .child("-"),
                    )
                    .child(
                        div()
                            .id("btn-zoom-reset")
                            .cursor_pointer()
                            .text_xs()
                            .text_color(theme::c(p.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.canvas.zoom = 1.0;
                                cx.notify();
                            }))
                            .child(format!("{:.0}%", self.canvas.zoom * 100.0)),
                    )
                    .child(
                        div()
                            .id("btn-zoom-in")
                            .px_2()
                            .py(px(2.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::c(p.bg_elevated))
                            .border_1()
                            .border_color(theme::c(p.border_subtle))
                            .text_color(theme::c(p.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.canvas.zoom = (this.canvas.zoom * 1.15).clamp(0.25, 2.5);
                                cx.notify();
                            }))
                            .child("+"),
                    ),
            );

        // Subchart breadcrumb bar
        let breadcrumb = self.canvas.view_root.map(|vr_id| {
            let mut chain = self.chart.ancestors_of(vr_id);
            let mut bar = div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(theme::c(p.bg_elevated))
                .border_b_1()
                .border_color(theme::c(p.border_subtle))
                .text_xs()
                .child(
                    div()
                        .id("bc-root")
                        .cursor_pointer()
                        .text_color(theme::c(p.accent_blue))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.canvas.view_root = None;
                            this.canvas.fit_to_chart(&this.chart);
                            cx.notify();
                        }))
                        .child(self.chart.name.clone()),
                );
            for (idx, sid) in chain.drain(..).enumerate() {
                let sname = self
                    .chart
                    .state(sid)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("State#{}", sid));
                bar = bar
                    .child(div().text_color(theme::c(p.text_muted)).child("/"))
                    .child(
                        div()
                            .id(("bc-node", idx))
                            .cursor_pointer()
                            .text_color(if sid == vr_id {
                                theme::c(p.text_primary)
                            } else {
                                theme::c(p.accent_blue)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.canvas.view_root = Some(sid);
                                this.canvas.fit_to_chart(&this.chart);
                                cx.notify();
                            }))
                            .child(sname),
                    );
            }
            bar
        });

        // Floating right-click context menu on canvas
        let ctx_menu_el = self.canvas.context_menu.clone().map(|cm| {
            let bounds_size = self.canvas.last_bounds.get().size;
            let bounds_w = theme::px_f(bounds_size.width);
            let bounds_h = theme::px_f(bounds_size.height);
            let left = if bounds_w > 0.0 {
                cm.screen_pos.x.clamp(4.0, (bounds_w - 205.0).max(4.0))
            } else {
                cm.screen_pos.x.max(4.0)
            };
            let top = if bounds_h > 0.0 {
                cm.screen_pos.y.clamp(4.0, (bounds_h - 180.0).max(4.0))
            } else {
                cm.screen_pos.y.max(4.0)
            };
            let mut menu = div()
                .id("canvas-ctx-menu")
                .occlude()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(195.0))
                .p_1()
                .rounded_md()
                .bg(theme::c(p.bg_panel))
                .border_1()
                .border_color(theme::c(p.border_strong))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .text_xs()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

            let item = |id: (&'static str, usize), label: &'static str, danger: bool| {
                div()
                    .id(id)
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(if danger {
                        theme::c(p.accent_danger)
                    } else {
                        theme::c(p.text_primary)
                    })
                    .hover(|s| s.bg(theme::c(p.bg_elevated)))
                    .child(label)
            };

            match cm.target {
                Selection::State(sid) => {
                    menu = menu
                        .child(item(("cm-bp", 0), "Toggle Entry Breakpoint", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.toggle_state_breakpoint(sid, cx);
                            }),
                        ))
                        .child(item(("cm-ebp", 1), "Toggle Exit Breakpoint", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.toggle_state_exit_breakpoint(sid, cx);
                            }),
                        ))
                        .child(item(("cm-dup", 2), "Duplicate State", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.duplicate_state(sid, cx);
                            }),
                        ))
                        .child(item(("cm-drill", 3), "Drill Into Subchart", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.enter_subchart(sid, cx);
                            }),
                        ))
                        .child(item(("cm-del", 4), "Delete State", true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.delete_selection(cx);
                            }),
                        ));
                }
                Selection::Transition(tid) => {
                    menu = menu
                        .child(item(("cm-tinner", 0), "Toggle Inner / Outer", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.toggle_transition_inner(tid, cx);
                            }),
                        ))
                        .child(item(("cm-tbp", 1), "Toggle Breakpoint", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.toggle_transition_breakpoint(tid, cx);
                            }),
                        ))
                        .child(item(("cm-treset", 2), "Reset Curve", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.reset_transition_curve(tid, cx);
                            }),
                        ))
                        .child(item(("cm-tdel", 3), "Delete Transition", true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.delete_selection(cx);
                            }),
                        ));
                }
                Selection::Junction(_) | Selection::Note(_) => {
                    menu = menu.child(item(("cm-ndel", 0), "Delete Item", true).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.canvas.context_menu = None;
                            this.delete_selection(cx);
                        }),
                    ));
                }
                Selection::None => {
                    let wp = cm.world_pos;
                    menu = menu
                        .child(item(("cm-addst", 0), "Add Exclusive State", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.push_undo();
                                let id = this.chart.alloc_id();
                                let parent = this.chart.deepest_state_containing(wp, None).or(this.canvas.view_root);
                                let order = (this.chart.children_of(parent).len() + 1) as u32;
                                this.chart.states.push(StateNode {
                                    id,
                                    name: format!("State_{}", id),
                                    parent,
                                    rect: Rect::new(wp.x, wp.y, 180.0, 110.0),
                                    decomposition: Decomposition::Exclusive,
                                    execution_order: order,
                                    actions_text: String::new(),
                                    breakpoint: false,
                                    exit_breakpoint: false,
                                    is_subchart: false,
                                });
                                this.select(Selection::State(id), cx);
                                this.on_chart_mutated();
                            }),
                        ))
                        .child(item(("cm-addnote", 1), "Add Annotation Note", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.push_undo();
                                let id = this.chart.alloc_id();
                                let parent = this.chart.deepest_state_containing(wp, None).or(this.canvas.view_root);
                                this.chart.notes.push(NoteNode {
                                    id,
                                    parent,
                                    rect: Rect::new(wp.x, wp.y, 190.0, 76.0),
                                    text: "Annotation note".to_string(),
                                    color: 0x2a2518ff,
                                });
                                this.select(Selection::Note(id), cx);
                            }),
                        ))
                        .child(item(("cm-fit", 2), "Fit Chart to View", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.canvas.context_menu = None;
                                this.canvas.fit_to_chart(&this.chart);
                                cx.notify();
                            }),
                        ));
                }
            }
            menu
        });

        // Central Workspace
        let inline_edit_el = self.inline_edit.and_then(|target| {
            let (left, top, width) = match target {
                InlineEditTarget::StateName(sid) => {
                    let st = self.chart.state(sid)?;
                    let lx = st.rect.x * self.canvas.zoom + self.canvas.pan.x + 6.0;
                    let ly = st.rect.y * self.canvas.zoom + self.canvas.pan.y + 4.0;
                    let w = (st.rect.w * self.canvas.zoom - 12.0).max(120.0);
                    (lx, ly, w)
                }
                InlineEditTarget::TransitionLabel(tid) => {
                    let tr = self.chart.transition(tid)?;
                    let geom = compute_transition_geom(&self.chart, tr)?;
                    let mid = Vec2::new(
                        0.25 * geom.p0.x + 0.5 * geom.ctrl.x + 0.25 * geom.p1.x + tr.label_offset.x,
                        0.25 * geom.p0.y + 0.5 * geom.ctrl.y + 0.25 * geom.p1.y + tr.label_offset.y,
                    );
                    let lx = mid.x * self.canvas.zoom + self.canvas.pan.x - 85.0;
                    let ly = mid.y * self.canvas.zoom + self.canvas.pan.y - 14.0;
                    (lx, ly, 170.0)
                }
            };
            Some(
                div()
                    .id("sf-inline-edit-overlay")
                    .occlude()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .p(px(2.0))
                    .rounded_md()
                    .bg(theme::c(p.bg_panel))
                    .border_1()
                    .border_color(theme::c(p.accent_blue))
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "escape" {
                            this.inline_edit = None;
                            window.focus(&this.canvas_focus);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(self.inline_input.clone()),
            )
        });

        let find_overlay_el = self.find_open.then(|| {
            let query = self.find_input.read(cx).text().to_string();
            let matches = self.find_matches(&query);
            let mut results_col = div()
                .id("find-results-scroll")
                .flex()
                .flex_col()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .gap(px(2.0));
            if matches.is_empty() {
                results_col = results_col.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .child("No matches"),
                );
            } else {
                for (fi, item) in matches.into_iter().enumerate() {
                    let tag = item.kind_tag();
                    let label = item.label();
                    let item_clone = item.clone();
                    results_col = results_col.child(
                        div()
                            .id(("find-result", fi))
                            .px_2()
                            .py(px(4.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .text_xs()
                            .text_color(theme::c(p.text_primary))
                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.jump_to_find_item(item_clone.clone(), cx);
                            }))
                            .child(label)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::c(p.text_muted))
                                    .child(tag),
                            ),
                    );
                }
            }
            div()
                .id("sf-find-overlay")
                .occlude()
                .absolute()
                .top(px(52.0))
                .left(px(120.0))
                .w(px(360.0))
                .p_2()
                .rounded_md()
                .bg(theme::c(p.bg_panel))
                .border_1()
                .border_color(theme::c(p.border_strong))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_1()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        this.find_open = false;
                        window.focus(&this.canvas_focus);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(self.find_input.clone())
                .child(results_col)
        });

        let history_overlay_el = self.history_open.then(|| {
            let now = now_unix_secs();
            let active_diff_id = self.history_diff.as_ref().map(|(id, _, _)| id.as_str());
            let mut list_col = div()
                .id("history-entries-scroll")
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .max_h(px(380.0))
                .overflow_y_scroll()
                .gap_1();

            if self.history_entries.is_empty() {
                list_col = list_col.child(
                    div()
                        .px_3()
                        .py_4()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .child("No snapshots yet for this chart. Save the chart or click \"Save Snapshot\" to record a revision."),
                );
            } else {
                for (hi, entry) in self.history_entries.iter().enumerate() {
                    let snap_id_diff = entry.id.clone();
                    let snap_id_open = entry.id.clone();
                    let snap_id_restore = entry.id.clone();
                    let is_diff_selected = active_diff_id == Some(entry.id.as_str());
                    let time_str = format_snapshot_time(entry.timestamp_unix, now);
                    let stats = format!(
                        "{} states · {} transitions",
                        entry.state_count, entry.transition_count
                    );
                    list_col = list_col.child(
                        div()
                            .id(("history-entry", hi))
                            .px_2()
                            .py(px(6.0))
                            .rounded_md()
                            .bg(if is_diff_selected {
                                theme::hsla_alpha(p.accent_blue, 0.12)
                            } else {
                                theme::c(p.bg_elevated)
                            })
                            .border_1()
                            .border_color(if is_diff_selected {
                                theme::c(p.accent_blue)
                            } else {
                                theme::c(p.border_subtle)
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .px(px(5.0))
                                                    .py(px(1.0))
                                                    .rounded_sm()
                                                    .text_xs()
                                                    .bg(theme::hsla_alpha(p.accent_blue, 0.16))
                                                    .text_color(theme::c(p.accent_blue))
                                                    .child(entry.reason.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::c(p.text_primary))
                                                    .child(time_str),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::c(p.text_muted))
                                            .child(stats),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(("history-diff", hi))
                                            .px_2()
                                            .py(px(3.0))
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(if is_diff_selected {
                                                gpui::FontWeight::SEMIBOLD
                                            } else {
                                                gpui::FontWeight::NORMAL
                                            })
                                            .bg(if is_diff_selected {
                                                theme::c(p.accent_blue)
                                            } else {
                                                theme::c(p.bg_panel)
                                            })
                                            .border_1()
                                            .border_color(if is_diff_selected {
                                                theme::c(p.accent_blue)
                                            } else {
                                                theme::c(p.border_subtle)
                                            })
                                            .text_color(if is_diff_selected {
                                                theme::c(p.bg_app)
                                            } else {
                                                theme::c(p.text_primary)
                                            })
                                            .hover(|s| {
                                                if is_diff_selected {
                                                    s
                                                } else {
                                                    s.bg(theme::hsla_alpha(p.accent_blue, 0.18))
                                                }
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.inspect_snapshot_diff(&snap_id_diff, cx);
                                            }))
                                            .child("Diff"),
                                    )
                                    .child(
                                        div()
                                            .id(("history-open-tab", hi))
                                            .px_2()
                                            .py(px(3.0))
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .text_xs()
                                            .bg(theme::c(p.bg_panel))
                                            .border_1()
                                            .border_color(theme::c(p.border_subtle))
                                            .text_color(theme::c(p.text_primary))
                                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.18)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_snapshot_in_tab(&snap_id_open, cx);
                                            }))
                                            .child("Open in Tab"),
                                    )
                                    .child(
                                        div()
                                            .id(("history-restore", hi))
                                            .px_2()
                                            .py(px(3.0))
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .bg(theme::hsla_alpha(p.accent_blue, 0.20))
                                            .border_1()
                                            .border_color(theme::c(p.accent_blue))
                                            .text_color(theme::c(p.accent_blue))
                                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.32)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.restore_snapshot(&snap_id_restore, cx);
                                            }))
                                            .child("Restore"),
                                    ),
                            ),
                    );
                }
            }

            let diff_pane = self.history_diff.as_ref().map(|(_, label, diff)| {
                let (added, modified, removed) = diff.counts();
                let mut rows = div()
                    .id("history-diff-scroll")
                    .flex()
                    .flex_col()
                    .max_h(px(320.0))
                    .overflow_y_scroll()
                    .gap_1();

                if diff.is_empty() {
                    rows = rows.child(
                        div()
                            .px_2()
                            .py_3()
                            .text_xs()
                            .text_color(theme::c(p.text_muted))
                            .child("No differences — current chart matches this snapshot."),
                    );
                } else {
                    for item in &diff.items {
                        let (badge, col) = match item.kind {
                            DiffKind::Added => ("+", p.accent_success),
                            DiffKind::Modified => ("~", p.accent_warning),
                            DiffKind::Removed => ("-", p.accent_danger),
                        };
                        rows = rows.child(
                            div()
                                .px_2()
                                .py(px(4.0))
                                .rounded_sm()
                                .bg(theme::c(p.bg_app))
                                .border_1()
                                .border_color(theme::c(p.border_subtle))
                                .flex()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .rounded_sm()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .bg(theme::hsla_alpha(col, 0.18))
                                        .text_color(theme::c(col))
                                        .child(badge),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme::c(p.text_muted))
                                                        .child(format!("[{}]", item.category)),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(theme::c(p.text_primary))
                                                        .child(item.title.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::c(p.text_secondary))
                                                .child(item.detail.clone()),
                                        ),
                                ),
                        );
                    }
                }

                div()
                    .w(px(340.0))
                    .flex_shrink_0()
                    .pl_3()
                    .border_l_1()
                    .border_color(theme::c(p.border_subtle))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::c(p.text_primary))
                                    .child("Changes Since Snapshot"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::c(p.text_muted))
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .child(
                                        div()
                                            .text_color(theme::c(p.accent_success))
                                            .child(format!("+{} added", added)),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme::c(p.accent_warning))
                                            .child(format!("~{} modified", modified)),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme::c(p.accent_danger))
                                            .child(format!("-{} removed", removed)),
                                    ),
                            ),
                    )
                    .child(rows)
            });

            let modal_w = if diff_pane.is_some() { 920.0 } else { 580.0 };

            div()
                .id("sf-history-overlay")
                .occlude()
                .absolute()
                .top(px(64.0))
                .left(px(100.0))
                .w(px(modal_w))
                .p_3()
                .rounded_md()
                .bg(theme::c(p.bg_panel))
                .border_1()
                .border_color(theme::c(p.border_strong))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        this.history_open = false;
                        this.history_diff = None;
                        window.focus(&this.canvas_focus);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pb_2()
                        .border_b_1()
                        .border_color(theme::c(p.border_subtle))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::c(p.text_primary))
                                .child(format!("Version History — {}", self.chart.name)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id("btn-save-snapshot")
                                        .px_2()
                                        .py(px(3.0))
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .bg(theme::hsla_alpha(p.accent_blue, 0.16))
                                        .border_1()
                                        .border_color(theme::c(p.accent_blue))
                                        .text_color(theme::c(p.accent_blue))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.save_manual_snapshot(cx);
                                        }))
                                        .child("+ Save Snapshot"),
                                )
                                .child(
                                    div()
                                        .id("btn-close-history")
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(theme::c(p.text_muted))
                                        .hover(|s| {
                                            s.bg(theme::c(p.bg_elevated))
                                                .text_color(theme::c(p.text_primary))
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.history_open = false;
                                            this.history_diff = None;
                                            cx.notify();
                                        }))
                                        .child("×"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .child(list_col)
                        .children(diff_pane),
                )
        });

        let close_confirm_overlay_el = self.pending_close_tab.and_then(|slot_id| {
            let idx = self.docs.iter().position(|s| s.id == slot_id)?;
            let title = self.tab_title(idx);
            Some(
                div()
                    .id("sf-close-confirm-backdrop")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(theme::hsla_alpha(0x000000, 0.45))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.pending_close_tab = None;
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key == "escape" {
                            this.pending_close_tab = None;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .id("sf-close-confirm-modal")
                            .w(px(400.0))
                            .p_4()
                            .rounded_lg()
                            .bg(theme::c(p.bg_panel))
                            .border_1()
                            .border_color(theme::c(p.border_strong))
                            .shadow_lg()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(theme::c(p.accent_warning))
                                            .child("⚠"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::c(p.text_primary))
                                            .child("Unsaved Changes"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::c(p.text_secondary))
                                    .child(format!(
                                        "\"{}\" has unsaved changes. Do you want to save before closing?",
                                        title
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .pt_1()
                                    .child(
                                        div()
                                            .id("btn-close-cancel")
                                            .px_3()
                                            .py(px(5.0))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .text_xs()
                                            .bg(theme::c(p.bg_elevated))
                                            .border_1()
                                            .border_color(theme::c(p.border_subtle))
                                            .text_color(theme::c(p.text_primary))
                                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_blue, 0.12)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pending_close_tab = None;
                                                cx.notify();
                                            }))
                                            .child("Cancel"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-close-discard")
                                            .px_3()
                                            .py(px(5.0))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .bg(theme::hsla_alpha(p.accent_danger, 0.18))
                                            .border_1()
                                            .border_color(theme::c(p.accent_danger))
                                            .text_color(theme::c(p.accent_danger))
                                            .hover(|s| s.bg(theme::hsla_alpha(p.accent_danger, 0.30)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.force_close_tab_by_id(slot_id, cx);
                                            }))
                                            .child("Discard"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-close-save")
                                            .px_3()
                                            .py(px(5.0))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .bg(theme::c(p.accent_blue))
                                            .text_color(theme::c(p.bg_app))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.save_and_close_tab(slot_id, cx);
                                            }))
                                            .child("Save & Close"),
                                    ),
                            ),
                    ),
            )
        });

        let slx_picker_overlay_el = self.slx_export_picker.as_ref().map(|selected| {
            let mut list = div()
                .id("slx-picker-scroll")
                .flex()
                .flex_col()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .gap_1();

            for (idx, slot) in self.docs.iter().enumerate() {
                let slot_id = slot.id;
                let checked = selected.contains(&slot_id);
                let chart_ref = if idx == self.active_doc_idx {
                    Some(&self.chart)
                } else {
                    slot.inactive.as_deref().map(|d| &d.chart)
                };
                let (title, meta) = if let Some(c) = chart_ref {
                    let name = if c.name.trim().is_empty() {
                        "Untitled".to_string()
                    } else {
                        c.name.clone()
                    };
                    (
                        name,
                        format!(
                            "{} states · {} transitions",
                            c.states.len(),
                            c.transitions.len()
                        ),
                    )
                } else {
                    (self.tab_title(idx), String::new())
                };
                let is_active_tab = idx == self.active_doc_idx;
                list = list.child(
                    div()
                        .id(("slx-pick-row", slot_id as usize))
                        .px_2()
                        .py(px(6.0))
                        .rounded_md()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .bg(if checked {
                            theme::hsla_alpha(p.accent_blue, 0.14)
                        } else {
                            theme::c(p.bg_elevated)
                        })
                        .border_1()
                        .border_color(if checked {
                            theme::c(p.accent_blue)
                        } else {
                            theme::c(p.border_subtle)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(ref mut set) = this.slx_export_picker {
                                if !set.remove(&slot_id) {
                                    set.insert(slot_id);
                                }
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(15.0))
                                        .h(px(15.0))
                                        .rounded_sm()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .bg(if checked {
                                            theme::c(p.accent_blue)
                                        } else {
                                            theme::c(p.bg_app)
                                        })
                                        .border_1()
                                        .border_color(if checked {
                                            theme::c(p.accent_blue)
                                        } else {
                                            theme::c(p.border_strong)
                                        })
                                        .text_color(theme::c(p.bg_app))
                                        .child(if checked { "✓" } else { "" }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(theme::c(p.text_primary))
                                        .child(title),
                                )
                                .children(is_active_tab.then(|| {
                                    div()
                                        .px(px(4.0))
                                        .py(px(1.0))
                                        .rounded_sm()
                                        .text_xs()
                                        .bg(theme::hsla_alpha(p.accent_blue, 0.16))
                                        .text_color(theme::c(p.accent_blue))
                                        .child("current")
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.text_muted))
                                .child(meta),
                        ),
                );
            }

            let sel_count = selected.len();
            let selected_clone = selected.clone();
            div()
                .id("sf-slx-picker-backdrop")
                .occlude()
                .absolute()
                .inset_0()
                .bg(theme::hsla_alpha(0x000000, 0.45))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.slx_export_picker = None;
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        this.slx_export_picker = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("sf-slx-picker-modal")
                        .w(px(460.0))
                        .p_4()
                        .rounded_lg()
                        .bg(theme::c(p.bg_panel))
                        .border_1()
                        .border_color(theme::c(p.border_strong))
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::c(p.text_primary))
                                        .child("Export Simulink .slx"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .id("btn-slx-pick-all")
                                                .px_2()
                                                .py(px(2.0))
                                                .rounded_sm()
                                                .cursor_pointer()
                                                .text_xs()
                                                .bg(theme::c(p.bg_elevated))
                                                .border_1()
                                                .border_color(theme::c(p.border_subtle))
                                                .text_color(theme::c(p.text_secondary))
                                                .hover(|s| s.text_color(theme::c(p.text_primary)))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let all: HashSet<u64> =
                                                        this.docs.iter().map(|s| s.id).collect();
                                                    this.slx_export_picker = Some(all);
                                                    cx.notify();
                                                }))
                                                .child("All"),
                                        )
                                        .child(
                                            div()
                                                .id("btn-slx-pick-current")
                                                .px_2()
                                                .py(px(2.0))
                                                .rounded_sm()
                                                .cursor_pointer()
                                                .text_xs()
                                                .bg(theme::c(p.bg_elevated))
                                                .border_1()
                                                .border_color(theme::c(p.border_subtle))
                                                .text_color(theme::c(p.text_secondary))
                                                .hover(|s| s.text_color(theme::c(p.text_primary)))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let mut one = HashSet::new();
                                                    if let Some(slot) =
                                                        this.docs.get(this.active_doc_idx)
                                                    {
                                                        one.insert(slot.id);
                                                    }
                                                    this.slx_export_picker = Some(one);
                                                    cx.notify();
                                                }))
                                                .child("Current Only"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.text_secondary))
                                .child("Select which open charts to bundle into the .slx file:"),
                        )
                        .child(list)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .pt_1()
                                .child(
                                    div()
                                        .id("btn-slx-pick-cancel")
                                        .px_3()
                                        .py(px(5.0))
                                        .rounded_md()
                                        .cursor_pointer()
                                        .text_xs()
                                        .bg(theme::c(p.bg_elevated))
                                        .border_1()
                                        .border_color(theme::c(p.border_subtle))
                                        .text_color(theme::c(p.text_primary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.slx_export_picker = None;
                                            cx.notify();
                                        }))
                                        .child("Cancel"),
                                )
                                .child(
                                    div()
                                        .id("btn-slx-pick-export")
                                        .px_3()
                                        .py(px(5.0))
                                        .rounded_md()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .bg(if sel_count == 0 {
                                            theme::c(p.bg_elevated)
                                        } else {
                                            theme::c(p.accent_blue)
                                        })
                                        .text_color(if sel_count == 0 {
                                            theme::c(p.text_muted)
                                        } else {
                                            theme::c(p.bg_app)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.prompt_export_slx_for_slots(
                                                selected_clone.clone(),
                                                cx,
                                            );
                                        }))
                                        .child(format!(
                                            "Export {} Chart{}...",
                                            sel_count,
                                            if sel_count == 1 { "" } else { "s" }
                                        )),
                                ),
                        ),
                )
        });

        let onboarding_overlay_el = render_onboarding_overlay(&self.onboarding, p, cx);

        let left_pane = if self.left_pane_open {
            left_palette.into_any_element()
        } else {
            render_collapsed_side_rail("left-pane-toggle", true, "▶", p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.left_pane_open = true;
                    cx.notify();
                }))
                .into_any_element()
        };

        let center_content = match self.active_tab {
            WorkspaceTab::Chart => div()
                .flex()
                .flex_1()
                .h_full()
                .child(left_pane)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .h_full()
                        .children(breadcrumb)
                        .child(
                            div()
                                .id("sf-canvas-container")
                                .relative()
                                .flex_1()
                                .w_full()
                                .key_context("SfCanvas")
                                .track_focus(&self.canvas_focus)
                                .on_key_down(cx.listener(Self::on_canvas_key_down))
                                .on_key_up(cx.listener(Self::on_canvas_key_up))
                                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_canvas_mouse_down))
                                .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_down))
                                .on_mouse_down(MouseButton::Right, cx.listener(Self::on_canvas_mouse_down))
                                .on_mouse_move(cx.listener(Self::on_canvas_mouse_move))
                                .on_mouse_up(MouseButton::Left, cx.listener(Self::on_canvas_mouse_up))
                                .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_up))
                                .on_mouse_up(MouseButton::Right, cx.listener(Self::on_canvas_mouse_up))
                                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_canvas_mouse_up))
                                .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_up))
                                .on_mouse_up_out(MouseButton::Right, cx.listener(Self::on_canvas_mouse_up))
                                .on_scroll_wheel(cx.listener(Self::on_canvas_scroll))
                                .child(render_chart_canvas(
                                    &self.chart,
                                    &self.sim,
                                    &self.canvas,
                                    &self.settings,
                                ))
                                .children(ctx_menu_el)
                                .children(inline_edit_el),
                        ),
                ),
            WorkspaceTab::TransitionTable => div()
                .flex_1()
                .h_full()
                .child(render_transition_table(&self.chart, &self.sim, cx)),
            WorkspaceTab::TruthTables => div()
                .flex_1()
                .h_full()
                .child(render_truth_tables(
                    &self.chart,
                    &self.sim,
                    self.selected_tt,
                    &self.tt_inputs,
                    cx,
                )),
            WorkspaceTab::TestHarness => div()
                .flex_1()
                .h_full()
                .child(render_harness_view(
                    &self.chart,
                    self.selected_scenario,
                    &self.scenario_reports,
                    &self.harness_inputs,
                    cx,
                )),
            WorkspaceTab::CodeGen => {
                if self.cached_code.0 != self.chart_rev || self.cached_code.1 != self.code_lang {
                    let generated = match self.code_lang {
                        CodeLang::C99 => crate::codegen::generate_c(&self.chart),
                        CodeLang::Rust => crate::codegen::generate_rust(&self.chart),
                    };
                    self.cached_code = (self.chart_rev, self.code_lang, generated);
                }
                div()
                    .flex_1()
                    .h_full()
                    .child(render_codegen_view(
                        &self.cached_code.2,
                        self.code_lang,
                        self.status_banner.as_deref(),
                        cx,
                        |this, lang, cx| {
                            this.code_lang = lang;
                            cx.notify();
                        },
                        |this, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                this.cached_code.2.clone(),
                            ));
                            this.status_banner = Some("Copied code to clipboard".to_string());
                            cx.notify();
                        },
                        |this, lang, cx| {
                            this.export_generated_code(lang, cx);
                        },
                    ))
            }
            WorkspaceTab::Scope => {
                let export_btn = div()
                    .id("btn-export-csv")
                    .px_3()
                    .py(px(4.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .bg(theme::c(p.accent_active))
                    .text_color(theme::c(p.bg_app))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _, _, cx| this.export_scope_csv(cx)))
                    .child("Export CSV")
                    .into_any_element();
                let scope_view = render_scope(
                    &self.chart,
                    &self.sim,
                    &self.hidden_signals,
                    false,
                    |name| {
                        let n = name.clone();
                        div()
                            .id(gpui::SharedString::from(format!("tog-{}", name)))
                            .text_xs()
                            .cursor_pointer()
                            .text_color(theme::c(p.text_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.hidden_signals.remove(&n) {
                                    this.hidden_signals.insert(n.clone());
                                }
                                cx.notify();
                            }))
                            .child("×")
                            .into_any_element()
                    },
                    Some(export_btn),
                );
                div().flex_1().h_full().child(scope_view)
            }
        };

        // Bottom Collapsible Drawer
        let drawer_header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .h(px(30.0))
            .bg(theme::c(p.bg_panel))
            .border_t_1()
            .border_b_1()
            .border_color(theme::c(p.border_subtle))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("drw-trace")
                            .px_2()
                            .py(px(2.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(if self.drawer_tab == DrawerTab::Trace {
                                theme::hsla_alpha(p.accent_blue, 0.2)
                            } else {
                                theme::c(p.bg_panel)
                            })
                            .text_color(theme::c(p.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drawer_tab = DrawerTab::Trace;
                                this.drawer_open = true;
                                cx.notify();
                            }))
                            .child(format!("Execution Trace ({})", self.sim.trace.len())),
                    )
                    .child(
                        div()
                            .id("drw-diag")
                            .px_2()
                            .py(px(2.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(if self.drawer_tab == DrawerTab::Diagnostics {
                                theme::hsla_alpha(p.accent_blue, 0.2)
                            } else {
                                theme::c(p.bg_panel)
                            })
                            .text_color(if err_count > 0 {
                                theme::c(p.accent_danger)
                            } else if warn_count > 0 {
                                theme::c(p.accent_warning)
                            } else {
                                theme::c(p.accent_success)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drawer_tab = DrawerTab::Diagnostics;
                                this.drawer_open = true;
                                cx.notify();
                            }))
                            .child(format!("Diagnostics ({} err / {} warn)", err_count, warn_count)),
                    )
                    .child(
                        div()
                            .id("drw-scope")
                            .px_2()
                            .py(px(2.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(if self.drawer_tab == DrawerTab::MiniScope {
                                theme::hsla_alpha(p.accent_blue, 0.2)
                            } else {
                                theme::c(p.bg_panel)
                            })
                            .text_color(theme::c(p.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drawer_tab = DrawerTab::MiniScope;
                                this.drawer_open = true;
                                cx.notify();
                            }))
                            .child("Mini Scope"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when_some(self.status_banner.as_deref(), |d, msg| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.accent_blue))
                                .child(msg.to_string()),
                        )
                    })
                    .when(
                        self.drawer_open
                            && matches!(self.drawer_tab, DrawerTab::Trace | DrawerTab::Diagnostics),
                        |d| {
                            d.child(
                                div()
                                    .id("btn-copy-drawer")
                                    .px_2()
                                    .py(px(1.0))
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(theme::c(p.bg_elevated))
                                    .text_color(theme::c(p.text_secondary))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_drawer_contents(cx);
                                    }))
                                    .child("Copy"),
                            )
                        },
                    )
                    .when(self.drawer_open && self.drawer_tab == DrawerTab::Trace, |d| {
                        d.child(
                            div()
                                .id("btn-clear-trace")
                                .px_2()
                                .py(px(1.0))
                                .rounded_sm()
                                .cursor_pointer()
                                .text_xs()
                                .bg(theme::c(p.bg_elevated))
                                .text_color(theme::c(p.text_secondary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sim.clear_trace();
                                    cx.notify();
                                }))
                                .child("Clear"),
                        )
                    })
                    .child(
                        div()
                            .id("drw-toggle")
                            .px_2()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(theme::c(p.text_secondary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drawer_open = !this.drawer_open;
                                cx.notify();
                            }))
                            .child(if self.drawer_open { "▼ Collapse" } else { "▲ Expand" }),
                    ),
            );

        let drawer_body = if self.drawer_open {
            match self.drawer_tab {
                DrawerTab::Trace => {
                    let mut list = div()
                        .id("trace-scroll")
                        .h(px(150.0))
                        .overflow_y_scroll()
                        .p_2()
                        .bg(theme::c(p.bg_app))
                        .font_family(theme::MONO_FONT)
                        .text_xs();
                    for (idx, entry) in self.sim.trace.iter().rev().take(80).enumerate() {
                        let col = match entry.kind {
                            TraceKind::Transition => p.accent_fired,
                            TraceKind::Enter => p.accent_success,
                            TraceKind::Exit => p.accent_danger,
                            TraceKind::Event => p.accent_parallel,
                            TraceKind::TruthTable => p.accent_blue,
                            TraceKind::Warning => p.accent_warning,
                            _ => p.text_secondary,
                        };
                        let line = Self::trace_line(entry);
                        list = list.child(
                            div()
                                .id(("trace-row", idx))
                                .flex()
                                .gap_3()
                                .py(px(1.0))
                                .rounded_sm()
                                .hover(|s| s.bg(theme::c(p.bg_elevated)))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, _, _, cx| {
                                        this.copy_text_to_clipboard(line.clone(), "trace line", cx);
                                    }),
                                )
                                .child(
                                    div()
                                        .w(px(74.0))
                                        .text_color(theme::c(p.text_muted))
                                        .child(format!("T{:03} ({:.1}s)", entry.tick, entry.time)),
                                )
                                .child(div().text_color(theme::c(col)).child(entry.message.clone())),
                        );
                    }
                    Some(list.into_any_element())
                }
                DrawerTab::Diagnostics => {
                    let mut list = div()
                        .id("diag-scroll")
                        .h(px(150.0))
                        .overflow_y_scroll()
                        .p_2()
                        .bg(theme::c(p.bg_app))
                        .text_xs();
                    if self.diagnostics.is_empty() {
                        list = list.child(
                            div()
                                .p_2()
                                .text_color(theme::c(p.accent_success))
                                .child("✓ No errors or warnings detected in chart."),
                        );
                    } else {
                        for (idx, d) in self.diagnostics.iter().enumerate() {
                            let target = d.target;
                            let line = Self::diag_line(d);
                            let col = match d.severity {
                                Severity::Error => p.accent_danger,
                                Severity::Warning => p.accent_warning,
                                Severity::Info => p.accent_blue,
                            };
                            list = list.child(
                                div()
                                    .id(("diag-row", idx))
                                    .flex()
                                    .gap_2()
                                    .py(px(2.0))
                                    .px_2()
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::c(p.bg_elevated)))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, _, _, cx| {
                                            this.copy_text_to_clipboard(
                                                line.clone(),
                                                "diagnostic",
                                                cx,
                                            );
                                        }),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        match target {
                                            DiagTarget::State(sid) => {
                                                this.active_tab = WorkspaceTab::Chart;
                                                this.select(Selection::State(sid), cx);
                                            }
                                            DiagTarget::Transition(tid) => {
                                                this.active_tab = WorkspaceTab::Chart;
                                                this.select(Selection::Transition(tid), cx);
                                            }
                                            DiagTarget::Junction(jid) => {
                                                this.active_tab = WorkspaceTab::Chart;
                                                this.select(Selection::Junction(jid), cx);
                                            }
                                            DiagTarget::TruthTable(tt_id) => {
                                                this.active_tab = WorkspaceTab::TruthTables;
                                                this.selected_tt = Some(tt_id);
                                                cx.notify();
                                            }
                                            DiagTarget::Chart => {
                                                this.active_tab = WorkspaceTab::Chart;
                                                this.select(Selection::None, cx);
                                            }
                                        }
                                    }))
                                    .child(
                                        div()
                                            .text_color(theme::c(col))
                                            .child(format!("[{:?}]", d.severity)),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme::c(p.text_primary))
                                            .child(d.message.clone()),
                                    ),
                            );
                        }
                    }
                    Some(list.into_any_element())
                }
                DrawerTab::MiniScope => {
                    let mini = render_scope(
                        &self.chart,
                        &self.sim,
                        &self.hidden_signals,
                        true,
                        |_| div().into_any_element(),
                        None,
                    );
                    Some(div().h(px(150.0)).w_full().child(mini).into_any_element())
                }
            }
        } else {
            None
        };

        // Right Collapsible Inspector
        let inspector = if self.right_pane_open {
            let body = render_inspector(
                &self.chart,
                &self.sim,
                self.canvas.selection,
                self.canvas.multi_selected.len(),
                &self.inputs,
                cx,
            );
            div()
                .flex()
                .flex_col()
                .w(px(330.0))
                .h_full()
                .bg(theme::c(p.bg_panel))
                .border_l_1()
                .border_color(theme::c(p.border_subtle))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .h(px(30.0))
                        .border_b_1()
                        .border_color(theme::c(p.border_subtle))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::c(p.text_muted))
                                .child("INSPECTOR"),
                        )
                        .child(
                            div()
                                .id("right-pane-toggle")
                                .px_2()
                                .py(px(2.0))
                                .rounded_sm()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme::c(p.text_secondary))
                                .hover(|s| s.bg(theme::c(p.bg_elevated)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.right_pane_open = false;
                                    cx.notify();
                                }))
                                .child("Collapse ▶"),
                        ),
                )
                .child(body)
                .into_any_element()
        } else {
            render_collapsed_side_rail("right-pane-toggle", false, "◀", p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.right_pane_open = true;
                    cx.notify();
                }))
                .into_any_element()
        };

        #[cfg(not(target_os = "macos"))]
        let window_menu_bar = Some(self.render_window_menu_bar(p, cx));
        #[cfg(target_os = "macos")]
        let window_menu_bar: Option<gpui::Div> = None;
        let open_menu_overlay = self.render_open_menu_overlay(p, cx);

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .key_context(match self.settings.keymap {
                KeymapPreset::Default => "SfWorkspace SfKeymapDefault",
                KeymapPreset::MathWorks => "SfWorkspace SfKeymapMathWorks",
                KeymapPreset::Custom => "SfWorkspace SfKeymapCustom",
            })
            .track_focus(&self.root_focus)
            .bg(theme::c(p.bg_app))
            .text_color(theme::c(p.text_primary))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.open_menu.is_some() || this.open_submenu.is_some() {
                    this.open_menu = None;
                    this.open_submenu = None;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.settings.keymap == KeymapPreset::Custom
                    && this.root_focus.is_focused(window)
                {
                    if let Some(ks) = Self::normalize_keystroke(ev) {
                        if this.dispatch_custom_shortcut(&ks, false, cx) {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.open_or_focus_settings(cx);
            }))
            .on_action(cx.listener(|this, _: &NewBlankChart, _, cx| {
                this.new_blank_chart(cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                this.persist_session_now(true);
                cx.quit();
            }))
            .on_action(cx.listener(|this, _: &SaveChart, _, cx| {
                this.save_chart_json(cx);
            }))
            .on_action(cx.listener(|this, _: &SaveAsChart, _, cx| {
                this.prompt_save_as(cx);
            }))
            .on_action(cx.listener(|this, _: &SaveSnapshot, _, cx| {
                this.save_manual_snapshot(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenVersionHistory, _, cx| {
                this.open_version_history(cx);
            }))
            .on_action(cx.listener(|this, _: &LoadChart, _, cx| {
                this.prompt_open_chart(cx);
            }))
            .on_action(cx.listener(|this, act: &OpenRecentFile, _, cx| {
                this.load_chart_from_path(PathBuf::from(&act.path), cx);
            }))
            .on_action(cx.listener(|this, act: &LoadExample, _, cx| {
                this.load_preset(act.index, cx);
            }))
            .on_action(cx.listener(|this, _: &ClearRecentFiles, _, cx| {
                this.clear_recent_files(cx);
            }))
            .on_action(cx.listener(|this, _: &ImportSlx, _, cx| {
                this.prompt_import_slx(cx);
            }))
            .on_action(cx.listener(|this, _: &ImportParams, _, cx| {
                this.prompt_import_params(cx);
            }))
            .on_action(cx.listener(|this, _: &ExportSlx, _, cx| {
                this.prompt_export_slx(cx);
            }))
            .on_action(cx.listener(|this, _: &ExportScxml, _, cx| {
                this.prompt_export_scxml(cx);
            }))
            .on_action(cx.listener(|this, _: &ExportSvg, _, cx| {
                this.prompt_export_svg(cx);
            }))
            .on_action(cx.listener(|this, _: &ExportMermaid, _, cx| {
                this.prompt_export_mermaid(cx);
            }))
            .on_action(cx.listener(|this, _: &ExportCode, _, cx| {
                this.export_generated_code(this.code_lang, cx);
            }))
            .on_action(cx.listener(|this, _: &UndoAction, _, cx| {
                this.undo(cx);
            }))
            .on_action(cx.listener(|this, _: &RedoAction, _, cx| {
                this.redo(cx);
            }))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| {
                this.copy_selected(cx);
            }))
            .on_action(cx.listener(|this, _: &PasteSelection, _, cx| {
                this.paste_copied(cx);
            }))
            .on_action(cx.listener(|this, _: &DuplicateSelection, _, cx| {
                if let Selection::State(sid) = this.canvas.selection {
                    this.duplicate_state(sid, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DeleteSelectionAction, _, cx| {
                this.delete_selection(cx);
            }))
            .on_action(cx.listener(|this, _: &AlignLeftAction, _, cx| {
                this.align_selected_states(AlignMode::Left, cx);
            }))
            .on_action(cx.listener(|this, _: &AlignTopAction, _, cx| {
                this.align_selected_states(AlignMode::Top, cx);
            }))
            .on_action(cx.listener(|this, _: &FindAction, _, cx| {
                this.find_open = true;
                this.pending_focus_find = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &AutoLayoutAction, _, cx| {
                this.auto_layout_chart(cx);
            }))
            .on_action(cx.listener(|this, _: &ResetSim, _, cx| {
                this.reset_sim(cx);
            }))
            .on_action(cx.listener(|this, _: &StepSim, _, cx| {
                this.step_once(cx);
            }))
            .on_action(cx.listener(|this, _: &StepBackSim, _, cx| {
                this.step_back(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleRunSim, _, cx| {
                this.toggle_run(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleCoverage, _, cx| {
                this.canvas.show_coverage = !this.canvas.show_coverage;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FitView, _, cx| {
                this.canvas.fit_to_chart(&this.chart);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.canvas.zoom = (this.canvas.zoom * 1.15).clamp(0.25, 2.5);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.canvas.zoom = (this.canvas.zoom * 0.85).clamp(0.25, 2.5);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleMinimap, _, cx| {
                this.settings.show_minimap = !this.settings.show_minimap;
                this.apply_and_save_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleLeftPane, _, cx| {
                this.left_pane_open = !this.left_pane_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleRightPane, _, cx| {
                this.right_pane_open = !this.right_pane_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleDrawer, _, cx| {
                this.drawer_open = !this.drawer_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenOnboarding, _, cx| {
                this.onboarding = OnboardingState::open_with(&this.settings);
                cx.notify();
            }))
            .children(window_menu_bar)
            .child(top_bar)
            .child(doc_tab_strip)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(div().flex_1().min_h(px(0.0)).flex().child(center_content))
                            .child(drawer_header)
                            .children(drawer_body),
                    )
                    .child(inspector),
            )
            .children(find_overlay_el)
            .children(history_overlay_el)
            .children(close_confirm_overlay_el)
            .children(slx_picker_overlay_el)
            .children(onboarding_overlay_el)
            .children(open_menu_overlay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_file_label_disambiguates_duplicate_filenames() {
        let all = vec![
            "/tmp/alpha/chart.sf.json".to_string(),
            "/tmp/beta/chart.sf.json".to_string(),
            "/tmp/gamma/unique.sf.json".to_string(),
        ];
        assert_eq!(recent_file_label(&all[0], &all), "chart.sf.json — alpha");
        assert_eq!(recent_file_label(&all[1], &all), "chart.sf.json — beta");
        assert_eq!(recent_file_label(&all[2], &all), "unique.sf.json");
    }

    #[test]
    fn build_app_menus_includes_open_recent_submenu() {
        let empty_menus = build_app_menus(&[]);
        let file_menu = empty_menus
            .iter()
            .find(|m| m.name == "File")
            .expect("File menu exists");
        let recent_sub = file_menu.items.iter().find_map(|item| match item {
            MenuItem::Submenu(sub) if sub.name == "Open Recent" => Some(sub),
            _ => None,
        });
        let recent_sub = recent_sub.expect("Open Recent submenu exists when empty");
        assert_eq!(recent_sub.items.len(), 1);
        match &recent_sub.items[0] {
            MenuItem::Action { name, .. } => assert_eq!(name.as_ref(), "No Recent Files"),
            _ => panic!("expected No Recent Files action"),
        }

        let recent = vec![
            "/tmp/proj1/motor.sf.json".to_string(),
            "/tmp/proj2/hvac.sf.json".to_string(),
        ];
        let populated_menus = build_app_menus(&recent);
        let file_menu = populated_menus
            .iter()
            .find(|m| m.name == "File")
            .expect("File menu exists");
        let recent_sub = file_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItem::Submenu(sub) if sub.name == "Open Recent" => Some(sub),
                _ => None,
            })
            .expect("Open Recent submenu exists when populated");
        assert_eq!(recent_sub.items.len(), 4);
        match &recent_sub.items[0] {
            MenuItem::Action { name, .. } => assert_eq!(name.as_ref(), "motor.sf.json"),
            _ => panic!("expected first recent file item"),
        }
        match &recent_sub.items[1] {
            MenuItem::Action { name, .. } => assert_eq!(name.as_ref(), "hvac.sf.json"),
            _ => panic!("expected second recent file item"),
        }
        assert!(matches!(recent_sub.items[2], MenuItem::Separator));
        match &recent_sub.items[3] {
            MenuItem::Action { name, .. } => assert_eq!(name.as_ref(), "Clear Recent"),
            _ => panic!("expected Clear Recent action"),
        }
    }

    #[test]
    fn window_file_menu_contains_open_and_open_recent_submenu() {
        let defs = StateForgeApp::window_menu_defs();
        let (_, file_items) = defs
            .iter()
            .find(|(name, _)| *name == "File")
            .expect("File menu exists");
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Open Chart...", _, 1)
        )));
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Submenu("Open Recent", "Open Recent")
        )));
    }

    #[test]
    fn view_menus_include_left_and_right_pane_toggles() {
        let menus = build_app_menus(&[]);
        let view_menu = menus
            .iter()
            .find(|m| m.name == "View")
            .expect("View menu exists");
        assert!(view_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Toggle Left Palette"
        )));
        assert!(view_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Toggle Right Inspector"
        )));

        let defs = StateForgeApp::window_menu_defs();
        let (_, view_items) = defs
            .iter()
            .find(|(name, _)| *name == "View")
            .expect("View menu exists");
        assert!(view_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Toggle Left Palette", _, 32)
        )));
        assert!(view_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Toggle Right Inspector", _, 33)
        )));
    }

    #[test]
    fn menus_include_settings_entry() {
        let menus = build_app_menus(&[]);
        #[cfg(target_os = "macos")]
        let settings_menu_name = "StateForge";
        #[cfg(not(target_os = "macos"))]
        let settings_menu_name = "File";
        let settings_menu = menus
            .iter()
            .find(|m| m.name == settings_menu_name)
            .expect("settings parent menu exists");
        assert!(settings_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Settings..."
        )));

        let defs = StateForgeApp::window_menu_defs();
        let (_, file_items) = defs
            .iter()
            .find(|(name, _)| *name == "File")
            .expect("File menu exists");
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Settings...", _, 8)
        )));
    }

    #[test]
    fn file_menus_include_examples_submenu() {
        let menus = build_app_menus(&[]);
        let file_menu = menus
            .iter()
            .find(|m| m.name == "File")
            .expect("File menu exists");
        let examples_sub = file_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItem::Submenu(sub) if sub.name == "Examples" => Some(sub),
                _ => None,
            })
            .expect("Examples submenu exists");
        assert_eq!(examples_sub.items.len(), EXAMPLE_PRESETS.len());

        let defs = StateForgeApp::window_menu_defs();
        let (_, file_items) = defs
            .iter()
            .find(|(name, _)| *name == "File")
            .expect("File menu exists");
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Submenu("Examples", "Examples")
        )));
    }

    #[test]
    fn file_menus_include_version_history_and_snapshot() {
        let menus = build_app_menus(&[]);
        let file_menu = menus
            .iter()
            .find(|m| m.name == "File")
            .expect("File menu exists");
        assert!(file_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Save Snapshot"
        )));
        assert!(file_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Version History..."
        )));

        let defs = StateForgeApp::window_menu_defs();
        let (_, file_items) = defs
            .iter()
            .find(|(name, _)| *name == "File")
            .expect("File menu exists");
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Save Snapshot", _, 34)
        )));
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Version History...", _, 35)
        )));
    }

    #[test]
    fn view_menus_include_welcome_setup_guide() {
        let menus = build_app_menus(&[]);
        let view_menu = menus
            .iter()
            .find(|m| m.name == "View")
            .expect("View menu exists");
        assert!(view_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Welcome & Setup Guide..."
        )));

        let defs = StateForgeApp::window_menu_defs();
        let (_, view_items) = defs
            .iter()
            .find(|(name, _)| *name == "View")
            .expect("View menu exists");
        assert!(view_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Welcome & Setup Guide...", _, 36)
        )));
    }

    #[test]
    fn file_menus_include_import_params() {
        let menus = build_app_menus(&[]);
        let file_menu = menus
            .iter()
            .find(|m| m.name == "File")
            .expect("File menu exists");
        assert!(file_menu.items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, .. } if name.as_ref() == "Import Parameters (.m)..."
        )));

        let defs = StateForgeApp::window_menu_defs();
        let (_, file_items) = defs
            .iter()
            .find(|(name, _)| *name == "File")
            .expect("File menu exists");
        assert!(file_items.iter().any(|item| matches!(
            item,
            WindowMenuItem::Action("Import Parameters (.m)...", _, 37)
        )));
    }
}
