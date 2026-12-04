use gpui::{
    Context, CursorStyle, Div, ElementId, Entity, FontWeight, Stateful, Window, div, prelude::*,
    px,
};
use stateforge::settings::{
    AppSettings, DefaultCodeLang, KeymapPreset, ShortcutAction, ThemeMode, display_keystroke,
    primary_mod_label,
};

use crate::ui::text_input::TextInput;
use crate::ui::theme::{self, ThemePalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    Appearance,
    Editor,
    Simulation,
    Files,
    Shortcuts,
}

pub struct SettingsInputs {
    pub export_dir: Entity<TextInput>,
    pub chart_file_path: Entity<TextInput>,
    pub auto_snapshot_mins: Entity<TextInput>,
}

pub trait SettingsActions: Sized + 'static {
    fn save_settings(&mut self, cx: &mut Context<Self>);
    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn set_settings_category(&mut self, cat: SettingsCategory, cx: &mut Context<Self>);
    fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>);
    fn toggle_more_themes(&mut self, cx: &mut Context<Self>);
    fn set_keymap_preset(&mut self, preset: KeymapPreset, cx: &mut Context<Self>);
    fn start_capture_shortcut(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    fn seed_custom_keymap(&mut self, from: KeymapPreset, cx: &mut Context<Self>);
    fn toggle_custom_space_pan(&mut self, cx: &mut Context<Self>);
    fn toggle_custom_right_drag_dup(&mut self, cx: &mut Context<Self>);
    fn toggle_custom_esc_subchart(&mut self, cx: &mut Context<Self>);
    fn toggle_show_grid(&mut self, cx: &mut Context<Self>);
    fn toggle_show_minimap(&mut self, cx: &mut Context<Self>);
    fn set_grid_size(&mut self, size: f32, cx: &mut Context<Self>);
    fn toggle_snap_to_grid(&mut self, cx: &mut Context<Self>);
    fn toggle_show_priorities(&mut self, cx: &mut Context<Self>);
    fn toggle_show_state_actions(&mut self, cx: &mut Context<Self>);
    fn toggle_animate_active(&mut self, cx: &mut Context<Self>);
    fn set_dt_sec(&mut self, dt: f64, cx: &mut Context<Self>);
    fn nudge_max_broadcasts(&mut self, delta: i32, cx: &mut Context<Self>);
    fn set_max_trace(&mut self, max: usize, cx: &mut Context<Self>);
    fn set_max_scope(&mut self, max: usize, cx: &mut Context<Self>);
    fn toggle_auto_reset(&mut self, cx: &mut Context<Self>);
    fn toggle_autosave(&mut self, cx: &mut Context<Self>);
    fn set_auto_snapshot_interval(&mut self, mins: u32, cx: &mut Context<Self>);
    fn set_default_code_lang(&mut self, lang: DefaultCodeLang, cx: &mut Context<Self>);
    fn reset_settings_defaults(&mut self, cx: &mut Context<Self>);
    fn export_settings_json(&mut self, cx: &mut Context<Self>);
    fn import_settings_json(&mut self, cx: &mut Context<Self>);
}

fn section_heading(title: &str, p: ThemePalette) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::c(p.text_muted))
        .pb_1()
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .child(title.to_string())
}

fn setting_row(label: &str, description: &str, control: Div, p: ThemePalette) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::c(p.text_primary))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_secondary))
                        .child(description.to_string()),
                ),
        )
        .child(control.flex_shrink_0())
}

fn seg_btn(id: impl Into<ElementId>, label: &str, active: bool, p: ThemePalette) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py(px(5.0))
        .rounded_md()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor(CursorStyle::PointingHand)
        .bg(if active {
            theme::c(p.accent_blue)
        } else {
            theme::c(p.bg_elevated)
        })
        .text_color(if active {
            theme::c(p.bg_app)
        } else {
            theme::c(p.text_primary)
        })
        .border_1()
        .border_color(if active {
            theme::c(p.accent_blue)
        } else {
            theme::c(p.border_subtle)
        })
        .child(label.to_string())
}

fn toggle_btn(id: impl Into<ElementId>, on: bool, p: ThemePalette) -> Stateful<Div> {
    seg_btn(id, if on { "On" } else { "Off" }, on, p)
}

fn nav_item(
    id: impl Into<ElementId>,
    label: &str,
    active: bool,
    p: ThemePalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .px_3()
        .py(px(7.0))
        .rounded_md()
        .text_sm()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .cursor(CursorStyle::PointingHand)
        .bg(if active {
            theme::hsla_alpha(p.accent_blue, 0.16)
        } else {
            theme::hsla_alpha(p.bg_panel, 0.0)
        })
        .text_color(if active {
            theme::c(p.accent_blue)
        } else {
            theme::c(p.text_secondary)
        })
        .child(label.to_string())
}

fn render_appearance_pane<V: SettingsActions>(
    settings: &AppSettings,
    more_themes_open: bool,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Div {
    let is_extra_theme = !matches!(
        settings.theme,
        ThemeMode::System | ThemeMode::Dark | ThemeMode::Light
    );
    let more_label = if is_extra_theme {
        format!(
            "{} {}",
            settings.theme.label(),
            if more_themes_open { "▴" } else { "▾" }
        )
    } else if more_themes_open {
        "More ▴".to_string()
    } else {
        "More ▾".to_string()
    };

    let theme_ctrl = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            seg_btn(
                "set-theme-system",
                "System",
                settings.theme == ThemeMode::System,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| this.set_theme_mode(ThemeMode::System, cx))),
        )
        .child(
            seg_btn("set-theme-dark", "Dark", settings.theme == ThemeMode::Dark, p)
                .on_click(cx.listener(|this, _, _, cx| this.set_theme_mode(ThemeMode::Dark, cx))),
        )
        .child(
            seg_btn(
                "set-theme-light",
                "Light",
                settings.theme == ThemeMode::Light,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| this.set_theme_mode(ThemeMode::Light, cx))),
        )
        .child(
            seg_btn(
                "set-theme-more",
                &more_label,
                is_extra_theme || more_themes_open,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_more_themes(cx))),
        );

    let extra_themes_tray = more_themes_open.then(|| {
        let mut list = div()
            .p_2()
            .rounded_md()
            .bg(theme::c(p.bg_app))
            .border_1()
            .border_color(theme::c(p.border_subtle))
            .flex()
            .flex_wrap()
            .gap_2();

        for (idx, &mode) in ThemeMode::ALL.iter().enumerate() {
            if matches!(mode, ThemeMode::System | ThemeMode::Dark | ThemeMode::Light) {
                continue;
            }
            let active = settings.theme == mode;
            let sw = theme::palette_for(mode);
            list = list.child(
                div()
                    .id(("set-theme-extra", idx))
                    .px_2()
                    .py(px(5.0))
                    .rounded_md()
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(if active {
                        theme::hsla_alpha(p.accent_blue, 0.18)
                    } else {
                        theme::c(p.bg_elevated)
                    })
                    .border_1()
                    .border_color(if active {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.border_subtle)
                    })
                    .hover(|s| {
                        if active {
                            s
                        } else {
                            s.bg(theme::hsla_alpha(p.accent_blue, 0.08))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_theme_mode(mode, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .p(px(3.0))
                            .rounded_sm()
                            .bg(theme::c(sw.bg_canvas))
                            .border_1()
                            .border_color(theme::c(sw.border_strong))
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(theme::c(sw.accent_blue)),
                            )
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(theme::c(sw.accent_parallel)),
                            )
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(theme::c(sw.accent_success)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active {
                                theme::c(p.accent_blue)
                            } else {
                                theme::c(p.text_primary)
                            })
                            .child(mode.label()),
                    ),
            );
        }
        list
    });

    let animate_ctrl = div().child(
        toggle_btn("set-animate-active", settings.animate_active_states, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_animate_active(cx))),
    );

    let actions_ctrl = div().child(
        toggle_btn("set-show-actions", settings.show_state_actions, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_show_state_actions(cx))),
    );

    let prio_ctrl = div().child(
        toggle_btn("set-show-priorities", settings.show_transition_priorities, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_show_priorities(cx))),
    );

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_heading("Theme & Visuals", p))
        .child(setting_row(
            "Color Theme",
            "Follow system default, dark/light, or choose a preset palette",
            theme_ctrl,
            p,
        ))
        .children(extra_themes_tray)
        .child(setting_row(
            "Animate Active States",
            "Highlight active states during simulation playback",
            animate_ctrl,
            p,
        ))
        .child(setting_row(
            "Show State Actions",
            "Display entry, during, and exit actions inside state boxes",
            actions_ctrl,
            p,
        ))
        .child(setting_row(
            "Show Transition Priorities",
            "Render numeric priority badges on outgoing transitions",
            prio_ctrl,
            p,
        ))
}

fn keymap_preset_ctrl<V: SettingsActions>(
    settings: &AppSettings,
    id_prefix: &'static str,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            seg_btn(
                (id_prefix, 0usize),
                "Default",
                settings.keymap == KeymapPreset::Default,
                p,
            )
            .on_click(
                cx.listener(|this, _, _, cx| this.set_keymap_preset(KeymapPreset::Default, cx)),
            ),
        )
        .child(
            seg_btn(
                (id_prefix, 1usize),
                "MathWorks Stateflow",
                settings.keymap == KeymapPreset::MathWorks,
                p,
            )
            .on_click(
                cx.listener(|this, _, _, cx| this.set_keymap_preset(KeymapPreset::MathWorks, cx)),
            ),
        )
        .child(
            seg_btn(
                (id_prefix, 2usize),
                "Custom",
                settings.keymap == KeymapPreset::Custom,
                p,
            )
            .on_click(
                cx.listener(|this, _, _, cx| this.set_keymap_preset(KeymapPreset::Custom, cx)),
            ),
        )
}

fn render_editor_pane<V: SettingsActions>(
    settings: &AppSettings,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Div {
    let keymap_ctrl = keymap_preset_ctrl(settings, "set-editor-keymap", p, cx);

    let show_grid_ctrl = div().child(
        toggle_btn("set-show-grid", settings.show_grid, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_show_grid(cx))),
    );

    let mut grid_spacing_ctrl = div().flex().items_center().gap_1();
    for (idx, &size) in [10.0_f32, 20.0, 40.0].iter().enumerate() {
        let active = (settings.grid_size - size).abs() < 0.1;
        let label = format!("{} px", size as i32);
        grid_spacing_ctrl = grid_spacing_ctrl.child(
            seg_btn(("set-grid-size", idx), &label, active, p)
                .on_click(cx.listener(move |this, _, _, cx| this.set_grid_size(size, cx))),
        );
    }

    let snap_ctrl = div().child(
        toggle_btn("set-snap-grid", settings.snap_to_grid, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_snap_to_grid(cx))),
    );

    let show_minimap_ctrl = div().child(
        toggle_btn("set-show-minimap", settings.show_minimap, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_show_minimap(cx))),
    );

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_heading("Editor & Canvas", p))
        .child(setting_row(
            "Shortcuts & Interactions",
            "Choose MathWorks Stateflow defaults or Custom single-key canvas tools",
            keymap_ctrl,
            p,
        ))
        .child(setting_row(
            "Show Grid",
            "Render alignment grid lines on the chart canvas",
            show_grid_ctrl,
            p,
        ))
        .child(setting_row(
            "Grid Spacing",
            "Distance between major grid lines in canvas pixels",
            grid_spacing_ctrl,
            p,
        ))
        .child(setting_row(
            "Snap to Grid",
            "Align dragged states and junctions to grid intersections",
            snap_ctrl,
            p,
        ))
        .child(setting_row(
            "Show Minimap",
            "Display a bird's-eye navigation minimap in the bottom-right corner",
            show_minimap_ctrl,
            p,
        ))
}

fn render_simulation_pane<V: SettingsActions>(
    settings: &AppSettings,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Div {
    let mut dt_ctrl = div().flex().items_center().gap_1();
    for (idx, &(dt, label)) in [
        (0.1_f64, "0.1s"),
        (0.25, "0.25s"),
        (0.5, "0.5s"),
        (1.0, "1.0s"),
    ]
    .iter()
    .enumerate()
    {
        let active = (settings.dt_sec - dt).abs() < 1e-6;
        dt_ctrl = dt_ctrl.child(
            seg_btn(("set-dt", idx), label, active, p)
                .on_click(cx.listener(move |this, _, _, cx| this.set_dt_sec(dt, cx))),
        );
    }

    let broadcasts_ctrl = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            seg_btn("set-bcast-dec", "-", false, p)
                .on_click(cx.listener(|this, _, _, cx| this.nudge_max_broadcasts(-1, cx))),
        )
        .child(
            div()
                .min_w(px(36.0))
                .text_center()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::c(p.text_primary))
                .child(settings.max_event_broadcasts.to_string()),
        )
        .child(
            seg_btn("set-bcast-inc", "+", false, p)
                .on_click(cx.listener(|this, _, _, cx| this.nudge_max_broadcasts(1, cx))),
        );

    let mut trace_ctrl = div().flex().items_center().gap_1();
    for (idx, &max) in [200_usize, 500, 1000].iter().enumerate() {
        let active = settings.max_trace_entries == max;
        trace_ctrl = trace_ctrl.child(
            seg_btn(("set-max-trace", idx), &max.to_string(), active, p)
                .on_click(cx.listener(move |this, _, _, cx| this.set_max_trace(max, cx))),
        );
    }

    let mut scope_ctrl = div().flex().items_center().gap_1();
    for (idx, &max) in [200_usize, 400, 800].iter().enumerate() {
        let active = settings.max_scope_samples == max;
        scope_ctrl = scope_ctrl.child(
            seg_btn(("set-max-scope", idx), &max.to_string(), active, p)
                .on_click(cx.listener(move |this, _, _, cx| this.set_max_scope(max, cx))),
        );
    }

    let auto_reset_ctrl = div().child(
        toggle_btn("set-auto-reset", settings.auto_reset_on_edit, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_auto_reset(cx))),
    );

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_heading("Simulation Engine", p))
        .child(setting_row(
            "Fixed Timestep (dt)",
            "Simulation step duration used for temporal logic",
            dt_ctrl,
            p,
        ))
        .child(setting_row(
            "Max Event Broadcasts",
            "Maximum chained event broadcasts allowed per step",
            broadcasts_ctrl,
            p,
        ))
        .child(setting_row(
            "Max Trace Entries",
            "Maximum history rows retained in the execution trace",
            trace_ctrl,
            p,
        ))
        .child(setting_row(
            "Max Scope Samples",
            "Maximum signal samples buffered in the scope plotter",
            scope_ctrl,
            p,
        ))
        .child(setting_row(
            "Auto-Reset on Edit",
            "Reset simulation state whenever the chart is modified",
            auto_reset_ctrl,
            p,
        ))
}

fn render_files_pane<V: SettingsActions>(
    settings: &AppSettings,
    inputs: &SettingsInputs,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Div {
    let lang_ctrl = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            seg_btn(
                "set-lang-c99",
                "C99",
                settings.default_code_lang == DefaultCodeLang::C99,
                p,
            )
            .on_click(
                cx.listener(|this, _, _, cx| this.set_default_code_lang(DefaultCodeLang::C99, cx)),
            ),
        )
        .child(
            seg_btn(
                "set-lang-rust",
                "Rust",
                settings.default_code_lang == DefaultCodeLang::Rust,
                p,
            )
            .on_click(
                cx.listener(|this, _, _, cx| this.set_default_code_lang(DefaultCodeLang::Rust, cx)),
            ),
        );

    let autosave_ctrl = div().child(
        toggle_btn("set-autosave", settings.autosave_enabled, p)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_autosave(cx))),
    );

    let snap_interval_ctrl = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            seg_btn(
                "set-auto-snap-off",
                "Off",
                settings.auto_snapshot_interval_mins == 0,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| this.set_auto_snapshot_interval(0, cx))),
        )
        .child(div().w(px(72.0)).child(inputs.auto_snapshot_mins.clone()))
        .child(
            div()
                .text_xs()
                .text_color(theme::c(p.text_muted))
                .child("min (0 = off)"),
        );

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_heading("Session & Autosave", p))
        .child(setting_row(
            "Autosave & Crash Recovery",
            "Automatically save open tabs and unsaved edits in the background",
            autosave_ctrl,
            p,
        ))
        .child(setting_row(
            "Periodic Auto-Snapshots",
            "Minimum interval between automatic version history checkpoints while editing",
            snap_interval_ctrl,
            p,
        ))
        .child(section_heading("Code Generation & Paths", p))
        .child(setting_row(
            "Default Code Gen Language",
            "Target language selected when opening the code generator",
            lang_ctrl,
            p,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .py_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::c(p.text_primary))
                        .child("Export Directory"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_secondary))
                        .child("Destination folder for generated C99/Rust files"),
                )
                .child(inputs.export_dir.clone()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .py_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::c(p.text_primary))
                        .child("Chart Save / Load Path"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_secondary))
                        .child("Default file path for saving and loading chart JSON"),
                )
                .child(inputs.chart_file_path.clone()),
        )
}

fn render_shortcuts_pane<V: SettingsActions>(
    settings: &AppSettings,
    capturing_shortcut: Option<ShortcutAction>,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Div {
    let m = primary_mod_label();
    let common_shortcuts = [
        ("Drag State Border".to_string(), "Draw Transition (Select mode)"),
        (format!("{}+,", m), "Open Settings"),
        (format!("{}+N", m), "New Blank Chart"),
        (format!("{}+S / Shift+{}+S", m, m), "Save / Save Chart As"),
        (format!("{}+O", m), "Load Chart"),
        (format!("{}+E", m), "Export Code"),
        (format!("{}+Z / {}+Shift+Z", m, m), "Undo / Redo"),
        (format!("{}+C / {}+V", m, m), "Copy / Paste State"),
        (format!("{}+D", m), "Duplicate Selected State"),
        (format!("{}+0", m), "Fit Chart to View"),
        (format!("{}+= / {}+-", m, m), "Zoom In / Zoom Out"),
        (format!("{}+J", m), "Toggle Bottom Drawer"),
        (format!("{}+F", m), "Find / Quick-Jump"),
        (format!("Shift+{}+L", m), "Auto-Layout Chart"),
        ("Backspace / Delete".to_string(), "Delete Selection"),
    ];

    let keymap_ctrl = keymap_preset_ctrl(settings, "set-shortcuts-keymap", p, cx);
    let preset_heading = match settings.keymap {
        KeymapPreset::Default => "Default Preset",
        KeymapPreset::MathWorks => "MathWorks Stateflow Preset",
        KeymapPreset::Custom => "Custom Shortcuts (Click badge to rebind)",
    };

    let mut list = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(setting_row(
            "Shortcut Preset",
            "Default tool keys, MathWorks Stateflow, or Custom bindings",
            keymap_ctrl,
            p,
        ));

    if settings.keymap == KeymapPreset::Custom {
        let seed_ctrl = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                seg_btn("seed-custom-default", "Copy Default", false, p)
                    .on_click(cx.listener(|this, _, _, cx| this.seed_custom_keymap(KeymapPreset::Default, cx))),
            )
            .child(
                seg_btn("seed-custom-mw", "Copy MathWorks", false, p)
                    .on_click(cx.listener(|this, _, _, cx| this.seed_custom_keymap(KeymapPreset::MathWorks, cx))),
            );
        list = list
            .child(setting_row(
                "Copy Starting Bindings",
                "Initialize Custom shortcuts from Default or MathWorks",
                seed_ctrl,
                p,
            ))
            .child(setting_row(
                "Space + Drag Pan / Tap Fit",
                "Hold Space to pan canvas, tap Space to fit chart",
                div().child(
                    toggle_btn("custom-space-pan", settings.custom_keymap.space_pan, p)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_custom_space_pan(cx))),
                ),
                p,
            ))
            .child(setting_row(
                "Right-Drag Quick-Duplicate",
                "Right-drag a state to duplicate and place it",
                div().child(
                    toggle_btn("custom-rdrag-dup", settings.custom_keymap.right_drag_duplicate, p)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_custom_right_drag_dup(cx))),
                ),
                p,
            ))
            .child(setting_row(
                "Esc Exits Subchart",
                "Press Esc inside a subchart to step up one level",
                div().child(
                    toggle_btn("custom-esc-subchart", settings.custom_keymap.esc_exits_subchart, p)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_custom_esc_subchart(cx))),
                ),
                p,
            ))
            .child(section_heading(preset_heading, p))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::c(p.text_muted))
                    .child("Click a key badge, then press a new key or combo (Backspace to clear, Esc to cancel)"),
            );

        let custom_rows = [
            (ShortcutAction::SelectTool, "Select Tool"),
            (ShortcutAction::AddState, "Add Exclusive State (OR)"),
            (ShortcutAction::AddParallel, "Add Parallel State (AND)"),
            (ShortcutAction::AddTransition, "Add Transition Tool"),
            (ShortcutAction::AddDefaultTransition, "Add Default Transition Tool"),
            (ShortcutAction::AddJunction, "Add Connective Junction"),
            (ShortcutAction::AddHistory, "Add History Junction"),
            (ShortcutAction::AddNote, "Add Annotation Note"),
            (ShortcutAction::FitView, "Fit Chart to View"),
            (ShortcutAction::StepSim, "Step Simulation Forward"),
            (ShortcutAction::StepBackSim, "Step Simulation Back"),
            (ShortcutAction::RunSim, "Run / Pause Simulation"),
            (ShortcutAction::ResetSim, "Reset Simulation"),
        ];

        for (idx, (action, desc)) in custom_rows.iter().enumerate() {
            let act = *action;
            let is_capturing = capturing_shortcut == Some(act);
            let badge_label = if is_capturing {
                "Press key...".to_string()
            } else {
                display_keystroke(settings.custom_keymap.get(act))
            };
            list = list.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(theme::hsla_alpha(p.border_subtle, 0.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme::c(p.text_secondary))
                            .child(desc.to_string()),
                    )
                    .child(
                        div()
                            .w(px(180.0))
                            .flex_shrink_0()
                            .flex()
                            .justify_end()
                            .child(
                                div()
                                    .id(("rebind-key", idx))
                                    .whitespace_nowrap()
                                    .cursor(CursorStyle::PointingHand)
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded_sm()
                                    .bg(if is_capturing {
                                        theme::c(p.accent_blue)
                                    } else {
                                        theme::c(p.bg_elevated)
                                    })
                                    .border_1()
                                    .border_color(if is_capturing {
                                        theme::c(p.accent_blue)
                                    } else {
                                        theme::c(p.border_subtle)
                                    })
                                    .text_xs()
                                    .font_family(theme::MONO_FONT)
                                    .text_color(if is_capturing {
                                        theme::c(p.bg_app)
                                    } else {
                                        theme::c(p.text_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_capture_shortcut(act, window, cx);
                                    }))
                                    .child(badge_label),
                            ),
                    ),
            );
        }

        list = list.child(section_heading("General & Menu Shortcuts", p));
        for (keys, desc) in &common_shortcuts {
            list = list.child(shortcut_row(keys, desc, p));
        }
        return list;
    }

    list = list.child(section_heading(preset_heading, p));
    let preset_shortcuts: Vec<(String, &'static str)> = match settings.keymap {
        KeymapPreset::Default => vec![
            ("Space".to_string(), "Step Simulation Forward"),
            ("F".to_string(), "Fit Chart to View (Canvas)"),
            ("Esc".to_string(), "Select Tool / Clear Selection"),
            ("V".to_string(), "Select Tool"),
            ("S".to_string(), "Add Exclusive State (OR)"),
            ("P".to_string(), "Add Parallel State (AND)"),
            ("T".to_string(), "Add Transition"),
            ("D".to_string(), "Add Default Transition"),
            ("J".to_string(), "Add Connective Junction"),
            ("H".to_string(), "Add History Junction"),
            ("N".to_string(), "Add Annotation Note"),
        ],
        KeymapPreset::MathWorks => vec![
            ("Space".to_string(), "Fit Chart to View"),
            ("Space + Drag".to_string(), "Pan Canvas"),
            ("Right-Drag State".to_string(), "Quick-Duplicate State"),
            ("Esc".to_string(), "Exit Subchart / Clear Selection"),
            (format!("{}+T / F5", m), "Run / Pause Simulation"),
            (format!("Shift+{}+T", m), "Reset Simulation"),
            ("F10 / F11".to_string(), "Step Simulation Forward"),
            ("Shift+F10".to_string(), "Step Simulation Back"),
        ],
        KeymapPreset::Custom => Vec::new(),
    };

    for (keys, desc) in preset_shortcuts.iter().chain(common_shortcuts.iter()) {
        list = list.child(shortcut_row(keys, desc, p));
    }

    list
}

fn shortcut_row(keys: &str, desc: &str, p: ThemePalette) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py_1()
        .border_b_1()
        .border_color(theme::hsla_alpha(p.border_subtle, 0.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(theme::c(p.text_secondary))
                .child(desc.to_string()),
        )
        .child(
            div()
                .w(px(180.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(
                    div()
                        .whitespace_nowrap()
                        .px_2()
                        .py(px(2.0))
                        .rounded_sm()
                        .bg(theme::c(p.bg_elevated))
                        .border_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_xs()
                        .font_family(theme::MONO_FONT)
                        .text_color(theme::c(p.text_primary))
                        .child(keys.to_string()),
                ),
        )
}

pub fn render_settings_window_content<V: SettingsActions>(
    settings: &AppSettings,
    has_unsaved_changes: bool,
    more_themes_open: bool,
    category: SettingsCategory,
    capturing_shortcut: Option<ShortcutAction>,
    inputs: &SettingsInputs,
    status: Option<&str>,
    cx: &mut Context<V>,
) -> Div {
    let p = theme::palette();

    let nav_items = [
        (SettingsCategory::Appearance, "Appearance", "nav-appearance"),
        (SettingsCategory::Editor, "Editor & Canvas", "nav-editor"),
        (SettingsCategory::Simulation, "Simulation", "nav-simulation"),
        (SettingsCategory::Files, "Code Gen & Files", "nav-files"),
        (SettingsCategory::Shortcuts, "Shortcuts", "nav-shortcuts"),
    ];

    let mut left_nav = div()
        .w(px(170.0))
        .flex_shrink_0()
        .p_3()
        .border_r_1()
        .border_color(theme::c(p.border_subtle))
        .bg(theme::c(p.bg_app))
        .flex()
        .flex_col()
        .gap_1();

    for (cat, label, id) in nav_items {
        left_nav = left_nav.child(
            nav_item(id, label, category == cat, p)
                .on_click(cx.listener(move |this, _, _, cx| this.set_settings_category(cat, cx))),
        );
    }

    let right_content = match category {
        SettingsCategory::Appearance => render_appearance_pane(settings, more_themes_open, p, cx),
        SettingsCategory::Editor => render_editor_pane(settings, p, cx),
        SettingsCategory::Simulation => render_simulation_pane(settings, p, cx),
        SettingsCategory::Files => render_files_pane(settings, inputs, p, cx),
        SettingsCategory::Shortcuts => render_shortcuts_pane(settings, capturing_shortcut, p, cx),
    };

    let right_pane = div()
        .id("settings-body-scroll")
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .p_5()
        .child(div().w_full().flex().flex_col().child(right_content));

    let footer = div()
        .px_5()
        .py_3()
        .border_t_1()
        .border_color(theme::c(p.border_subtle))
        .bg(theme::c(p.bg_app))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    seg_btn("settings-import-json", "Import JSON", false, p)
                        .on_click(cx.listener(|this, _, _, cx| this.import_settings_json(cx))),
                )
                .child(
                    seg_btn("settings-export-json", "Export JSON", false, p)
                        .on_click(cx.listener(|this, _, _, cx| this.export_settings_json(cx))),
                )
                .children(status.map(|msg| {
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .child(msg.to_string())
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(has_unsaved_changes.then(|| {
                    div()
                        .text_xs()
                        .text_color(theme::c(p.accent_warning))
                        .child("Unsaved changes")
                }))
                .child(
                    seg_btn("settings-reset-defaults", "Reset Defaults", false, p)
                        .on_click(cx.listener(|this, _, _, cx| this.reset_settings_defaults(cx))),
                )
                .child(
                    seg_btn("settings-done-btn", "Close", false, p)
                        .on_click(cx.listener(|this, _, window, cx| this.close_settings(window, cx))),
                )
                .child(
                    seg_btn(
                        "settings-save-btn",
                        if has_unsaved_changes { "Save *" } else { "Save" },
                        has_unsaved_changes,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.save_settings(cx))),
                ),
        );

    div()
        .size_full()
        .bg(theme::c(p.bg_panel))
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(left_nav)
                .child(right_pane),
        )
        .child(footer)
}
