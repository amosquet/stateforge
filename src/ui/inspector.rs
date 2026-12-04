use gpui::{Context, Entity, div, prelude::*, px};

use crate::lang::{parse_state_actions, parse_transition_label};
use crate::model::{
    AlignMode, Chart, DataType, Decomposition, JunctionKind, SymbolScope, Value,
};
use crate::sim::SimState;
use crate::ui::canvas_view::Selection;
use crate::ui::text_input::TextInput;
use crate::ui::theme;

pub struct InspectorInputs {
    pub state_name: Entity<TextInput>,
    pub state_actions: Entity<TextInput>,
    pub transition_label: Entity<TextInput>,
    pub chart_name: Entity<TextInput>,
    pub note_text: Entity<TextInput>,
    pub new_event_name: Entity<TextInput>,
    pub new_symbol_name: Entity<TextInput>,
    pub new_symbol_scope: SymbolScope,
    pub new_symbol_type: DataType,
}

pub trait InspectorActions: Sized + 'static {
    fn set_chart_decomp(&mut self, decomp: Decomposition, cx: &mut Context<Self>);
    fn set_state_decomp(&mut self, id: u64, decomp: Decomposition, cx: &mut Context<Self>);
    fn nudge_state_order(&mut self, id: u64, delta: i32, cx: &mut Context<Self>);
    fn toggle_state_breakpoint(&mut self, id: u64, cx: &mut Context<Self>);
    fn toggle_state_exit_breakpoint(&mut self, id: u64, cx: &mut Context<Self>);
    fn toggle_state_subchart(&mut self, id: u64, cx: &mut Context<Self>);
    fn enter_subchart(&mut self, id: u64, cx: &mut Context<Self>);
    fn duplicate_state(&mut self, id: u64, cx: &mut Context<Self>);
    fn delete_selection(&mut self, cx: &mut Context<Self>);
    fn nudge_transition_prio(&mut self, id: u64, delta: i32, cx: &mut Context<Self>);
    fn reset_transition_curve(&mut self, id: u64, cx: &mut Context<Self>);
    fn toggle_transition_inner(&mut self, id: u64, cx: &mut Context<Self>);
    fn toggle_transition_breakpoint(&mut self, id: u64, cx: &mut Context<Self>);
    fn set_junction_kind(&mut self, id: u64, kind: JunctionKind, cx: &mut Context<Self>);
    fn align_selected_states(&mut self, mode: AlignMode, cx: &mut Context<Self>);
    fn fire_event(&mut self, name: String, cx: &mut Context<Self>);
    fn add_event(&mut self, cx: &mut Context<Self>);
    fn delete_event(&mut self, name: String, cx: &mut Context<Self>);
    fn nudge_symbol_val(&mut self, name: String, delta: f64, cx: &mut Context<Self>);
    fn toggle_symbol_bool(&mut self, name: String, cx: &mut Context<Self>);
    fn set_symbol_val_fraction(&mut self, name: String, frac: f64, cx: &mut Context<Self>);
    fn delete_symbol(&mut self, name: String, cx: &mut Context<Self>);
    fn cycle_new_symbol_scope(&mut self, cx: &mut Context<Self>);
    fn cycle_new_symbol_type(&mut self, cx: &mut Context<Self>);
    fn add_symbol(&mut self, cx: &mut Context<Self>);
    fn add_function(&mut self, cx: &mut Context<Self>);
    fn delete_function(&mut self, id: crate::model::FunctionId, cx: &mut Context<Self>);
    fn add_message(&mut self, cx: &mut Context<Self>);
    fn delete_message(&mut self, name: String, cx: &mut Context<Self>);
    fn add_enum(&mut self, cx: &mut Context<Self>);
    fn delete_enum(&mut self, name: String, cx: &mut Context<Self>);
    fn add_struct(&mut self, cx: &mut Context<Self>);
    fn delete_struct(&mut self, name: String, cx: &mut Context<Self>);
    fn cycle_symbol_array_len(&mut self, name: String, cx: &mut Context<Self>);
    fn cycle_symbol_struct_type(&mut self, name: String, cx: &mut Context<Self>);
}

fn section_title(label: &str) -> gpui::Div {
    let p = theme::palette();
    div()
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::c(p.text_secondary))
        .child(label.to_string())
}

fn small_btn(
    id: impl Into<gpui::ElementId>,
    label: &str,
    active: bool,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    let p = theme::palette();
    let bg = if danger {
        theme::hsla_alpha(p.accent_danger, 0.16)
    } else if active {
        theme::c(p.accent_blue).into()
    } else {
        theme::c(p.bg_elevated).into()
    };
    let fg = if danger {
        theme::c(p.accent_danger)
    } else if active {
        theme::c(p.bg_app)
    } else {
        theme::c(p.text_primary)
    };
    let border = if danger {
        theme::c(p.accent_danger)
    } else if active {
        theme::c(p.accent_blue)
    } else {
        theme::c(p.border_subtle)
    };
    div()
        .id(id)
        .px_2()
        .py(px(3.0))
        .rounded_md()
        .text_xs()
        .cursor_pointer()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .child(label.to_string())
}

pub fn render_inspector<V: InspectorActions>(
    chart: &Chart,
    sim: &SimState,
    selection: Selection,
    multi_selected_count: usize,
    inputs: &InspectorInputs,
    cx: &mut Context<V>,
) -> gpui::Div {
    let p = theme::palette();
    let mut prop_panel = div()
        .id("inspector-prop-scroll")
        .max_h(px(360.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .border_b_1()
        .border_color(theme::c(p.border_subtle));

    if multi_selected_count >= 2 {
        prop_panel = prop_panel
            .child(section_title(&format!("MULTI-SELECT ({} STATES)", multi_selected_count)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        small_btn("align-left", "Align Left", false, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.align_selected_states(AlignMode::Left, cx);
                            }),
                        ),
                    )
                    .child(
                        small_btn("align-top", "Align Top", false, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.align_selected_states(AlignMode::Top, cx);
                            }),
                        ),
                    )
                    .child(
                        small_btn("align-dist-h", "Distribute H", false, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.align_selected_states(AlignMode::DistributeH, cx);
                            }),
                        ),
                    ),
            );
    }

    match selection {
        Selection::State(sid) => {
            if let Some(st) = chart.state(sid) {
                let syntax_ok = parse_state_actions(&st.actions_text);
                prop_panel = prop_panel
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("STATE PROPERTIES"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if sim.active_states.contains(&sid) {
                                        theme::c(p.accent_success)
                                    } else {
                                        theme::c(p.text_muted)
                                    })
                                    .child(if sim.active_states.contains(&sid) {
                                        format!("ACTIVE ({}t)", sim.state_ticks.get(&sid).copied().unwrap_or(0))
                                    } else {
                                        format!("ID #{}", sid)
                                    }),
                            ),
                    )
                    .child(section_title("Name"))
                    .child(inputs.state_name.clone())
                    .child(section_title("Decomposition"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                small_btn("st-decomp-or", "Exclusive (OR)", st.decomposition == Decomposition::Exclusive, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_state_decomp(sid, Decomposition::Exclusive, cx);
                                    })),
                            )
                            .child(
                                small_btn("st-decomp-and", "Parallel (AND)", st.decomposition == Decomposition::Parallel, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_state_decomp(sid, Decomposition::Parallel, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("Execution Order"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(small_btn("ord-dec", "-", false, false).on_click(
                                        cx.listener(move |this, _, _, cx| this.nudge_state_order(sid, -1, cx)),
                                    ))
                                    .child(
                                        div()
                                            .px_2()
                                            .text_xs()
                                            .text_color(theme::c(p.text_primary))
                                            .child(format!("{}", st.execution_order)),
                                    )
                                    .child(small_btn("ord-inc", "+", false, false).on_click(
                                        cx.listener(move |this, _, _, cx| this.nudge_state_order(sid, 1, cx)),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("Actions (entry / during / exit / on)"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if syntax_ok.is_ok() {
                                        theme::c(p.accent_success)
                                    } else {
                                        theme::c(p.accent_danger)
                                    })
                                    .child(if syntax_ok.is_ok() { "Valid" } else { "Syntax Err" }),
                            ),
                    )
                    .child(
                        div()
                            .id("inspector-actions-scroll")
                            .w_full()
                            .max_h(px(150.0))
                            .overflow_y_scroll()
                            .child(inputs.state_actions.clone()),
                    )
                    .when_some(syntax_ok.err(), |d, err| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.accent_danger))
                                .child(err),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .pt_1()
                            .child(
                                div()
                                    .id("btn-bp-state")
                                    .px_2()
                                    .py(px(3.0))
                                    .rounded_md()
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(if st.breakpoint {
                                        theme::hsla_alpha(p.breakpoint_red, 0.20)
                                    } else {
                                        theme::c(p.bg_elevated).into()
                                    })
                                    .border_1()
                                    .border_color(if st.breakpoint {
                                        theme::c(p.breakpoint_red)
                                    } else {
                                        theme::c(p.border_subtle)
                                    })
                                    .text_color(if st.breakpoint {
                                        theme::c(p.breakpoint_red)
                                    } else {
                                        theme::c(p.text_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_state_breakpoint(sid, cx);
                                    }))
                                    .child("● Breakpoint"),
                            )
                            .child(
                                div()
                                    .id("btn-exit-bp-state")
                                    .px_2()
                                    .py(px(3.0))
                                    .rounded_md()
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(if st.exit_breakpoint {
                                        theme::hsla_alpha(p.breakpoint_red, 0.20)
                                    } else {
                                        theme::c(p.bg_elevated).into()
                                    })
                                    .border_1()
                                    .border_color(if st.exit_breakpoint {
                                        theme::c(p.breakpoint_red)
                                    } else {
                                        theme::c(p.border_subtle)
                                    })
                                    .text_color(if st.exit_breakpoint {
                                        theme::c(p.breakpoint_red)
                                    } else {
                                        theme::c(p.text_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_state_exit_breakpoint(sid, cx);
                                    }))
                                    .child("Exit BP"),
                            )
                            .child(
                                small_btn("btn-subchart-state", "Subchart", st.is_subchart, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_state_subchart(sid, cx);
                                    })),
                            )
                            .when(
                                st.is_subchart || !chart.children_of(Some(sid)).is_empty(),
                                |d| {
                                    d.child(
                                        small_btn("btn-drill-in", "Drill In", false, false)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.enter_subchart(sid, cx);
                                            })),
                                    )
                                },
                            )
                            .child(
                                small_btn("btn-dup-state", "Duplicate", false, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.duplicate_state(sid, cx);
                                    })),
                            )
                            .child(
                                small_btn("btn-del-state", "Delete State", false, true)
                                    .on_click(cx.listener(|this, _, _, cx| this.delete_selection(cx))),
                            ),
                    );
            }
        }
        Selection::Transition(tid) => {
            if let Some(tr) = chart.transition(tid) {
                let src_label = tr
                    .source
                    .map(|ep| chart.endpoint_name(ep))
                    .unwrap_or_else(|| "Default (●)".to_string());
                let dst_label = chart.endpoint_name(tr.target);
                let parsed = parse_transition_label(&tr.label);
                prop_panel = prop_panel
                    .child(section_title("TRANSITION PROPERTIES"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::c(p.text_primary))
                            .child(format!("{}  →  {}", src_label, dst_label)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("Label: event [cond] {c} / {t}"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if parsed.is_ok() {
                                        theme::c(p.accent_success)
                                    } else {
                                        theme::c(p.accent_danger)
                                    })
                                    .child(if parsed.is_ok() { "Valid" } else { "Syntax Err" }),
                            ),
                    )
                    .child(inputs.transition_label.clone())
                    .when_some(parsed.err(), |d, err| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.accent_danger))
                                .child(err),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("Evaluation Priority"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(small_btn("prio-dec", "-", false, false).on_click(
                                        cx.listener(move |this, _, _, cx| this.nudge_transition_prio(tid, -1, cx)),
                                    ))
                                    .child(
                                        div()
                                            .px_2()
                                            .text_xs()
                                            .text_color(theme::c(p.text_primary))
                                            .child(format!("{}", tr.priority)),
                                    )
                                    .child(small_btn("prio-inc", "+", false, false).on_click(
                                        cx.listener(move |this, _, _, cx| this.nudge_transition_prio(tid, 1, cx)),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .pt_1()
                            .child(
                                small_btn(
                                    "btn-tr-inner",
                                    if tr.is_inner { "Inner" } else { "Outer" },
                                    tr.is_inner,
                                    false,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_transition_inner(tid, cx);
                                })),
                            )
                            .child(
                                div()
                                    .id("btn-bp-tr")
                                    .px_2()
                                    .py(px(3.0))
                                    .rounded_md()
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(if tr.breakpoint {
                                        theme::hsla_alpha(p.breakpoint_red, 0.20)
                                    } else {
                                        theme::c(p.bg_elevated).into()
                                    })
                                    .border_1()
                                    .border_color(if tr.breakpoint {
                                        theme::c(p.breakpoint_red)
                                    } else {
                                        theme::c(p.border_subtle)
                                    })
                                    .text_color(if tr.breakpoint {
                                        theme::c(p.breakpoint_red)
                                    } else {
                                        theme::c(p.text_primary)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_transition_breakpoint(tid, cx);
                                    }))
                                    .child("● Breakpoint"),
                            )
                            .child(
                                small_btn("btn-reset-curve", "Reset Curve", false, false).on_click(
                                    cx.listener(move |this, _, _, cx| this.reset_transition_curve(tid, cx)),
                                ),
                            )
                            .child(
                                small_btn("btn-del-tr", "Delete Transition", false, true)
                                    .on_click(cx.listener(|this, _, _, cx| this.delete_selection(cx))),
                            ),
                    );
            }
        }
        Selection::Note(nid) => {
            if chart.note(nid).is_some() {
                prop_panel = prop_panel
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("NOTE PROPERTIES"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::c(p.text_muted))
                                    .child(format!("ID #{}", nid)),
                            ),
                    )
                    .child(section_title("Annotation Text"))
                    .child(inputs.note_text.clone())
                    .child(
                        div().pt_1().child(
                            small_btn("btn-del-note", "Delete Note", false, true)
                                .on_click(cx.listener(|this, _, _, cx| this.delete_selection(cx))),
                        ),
                    );
            }
        }
        Selection::Junction(jid) => {
            if let Some(j) = chart.junction(jid) {
                prop_panel = prop_panel
                    .child(section_title("JUNCTION PROPERTIES"))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                small_btn("jk-conn", "Connective", j.kind == JunctionKind::Connective, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_junction_kind(jid, JunctionKind::Connective, cx);
                                    })),
                            )
                            .child(
                                small_btn("jk-hist", "History (H)", j.kind == JunctionKind::History, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_junction_kind(jid, JunctionKind::History, cx);
                                    })),
                            )
                            .child(
                                small_btn("jk-deep", "Deep (H*)", j.kind == JunctionKind::DeepHistory, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_junction_kind(jid, JunctionKind::DeepHistory, cx);
                                    })),
                            ),
                    )
                    .child(
                        div().pt_1().child(
                            small_btn("btn-del-junc", "Delete Junction", false, true)
                                .on_click(cx.listener(|this, _, _, cx| this.delete_selection(cx))),
                        ),
                    );
            }
        }
        Selection::None => {
            prop_panel = prop_panel
                .child(section_title("CHART PROPERTIES"))
                .child(inputs.chart_name.clone())
                .child(section_title("Root Decomposition"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            small_btn(
                                "chart-or",
                                "Exclusive (OR)",
                                chart.decomposition == Decomposition::Exclusive,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_chart_decomp(Decomposition::Exclusive, cx);
                            })),
                        )
                        .child(
                            small_btn(
                                "chart-and",
                                "Parallel (AND)",
                                chart.decomposition == Decomposition::Parallel,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_chart_decomp(Decomposition::Parallel, cx);
                            })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .child(format!(
                            "{} states · {} transitions · {} junctions · {} symbols",
                            chart.states.len(),
                            chart.transitions.len(),
                            chart.junctions.len(),
                            chart.symbols.len()
                        )),
                );
        }
    }

    // Symbols & Live Events Explorer
    let mut events_row = div().flex().flex_wrap().gap_1();
    for (idx, ev) in chart.events.iter().enumerate() {
        let ev_name_fire = ev.name.clone();
        let ev_name_del = ev.name.clone();
        events_row = events_row.child(
            div()
                .flex()
                .items_center()
                .rounded_md()
                .bg(theme::hsla_alpha(p.accent_fired, 0.16))
                .border_1()
                .border_color(theme::c(p.accent_fired))
                .child(
                    div()
                        .id(("fire-ev", idx))
                        .px_2()
                        .py(px(3.0))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.accent_fired))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fire_event(ev_name_fire.clone(), cx);
                        }))
                        .child(format!("⚡ {}", ev.name)),
                )
                .child(
                    div()
                        .id(("del-ev", idx))
                        .px_1()
                        .py(px(3.0))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_event(ev_name_del.clone(), cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let mut symbols_col = div().flex().flex_col().gap_1();
    for (idx, sym) in chart.symbols.iter().enumerate() {
        let cur_val = sim
            .vars
            .get(&sym.name)
            .copied()
            .unwrap_or(sym.initial_value);
        let scope_col = match sym.scope {
            SymbolScope::Input => p.accent_blue,
            SymbolScope::Output => p.accent_success,
            SymbolScope::Local => p.accent_parallel,
            SymbolScope::Parameter => p.accent_warning,
        };
        let sym_name = sym.name.clone();
        let sym_name_arr = sym.name.clone();
        let sym_name_struct = sym.name.clone();
        let sym_name_del = sym.name.clone();
        let arr_label = if let Some(n) = sym.array_len {
            format!("[{}]", n)
        } else {
            "scalar".to_string()
        };
        let is_array = sym.array_len.is_some();
        let is_struct = sym.struct_type.is_some();
        let is_composite_val = is_array || is_struct;
        let is_input = sym.scope == SymbolScope::Input;
        let step_amt = match (sym.min, sym.max) {
            (Some(lo), Some(hi)) if hi - lo > 40.0 => 5.0,
            _ => 1.0,
        };
        let has_structs = !chart.structs.is_empty() || is_struct;
        let struct_badge_label = sym
            .struct_type
            .clone()
            .unwrap_or_else(|| "struct".to_string());

        let mut name_group = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .px_1()
                    .rounded_sm()
                    .text_xs()
                    .bg(theme::hsla_alpha(scope_col, 0.18))
                    .text_color(theme::c(scope_col))
                    .child(sym.scope.short_label()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::c(p.text_primary))
                    .child(sym.name.clone()),
            )
            .child(
                div()
                    .id(("sym-arr", idx))
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .font_family(theme::MONO_FONT)
                    .text_xs()
                    .bg(if is_array {
                        theme::hsla_alpha(p.accent_blue, 0.18)
                    } else {
                        theme::c(p.bg_input).into()
                    })
                    .text_color(if is_array {
                        theme::c(p.accent_blue)
                    } else {
                        theme::c(p.text_muted)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cycle_symbol_array_len(sym_name_arr.clone(), cx);
                    }))
                    .child(arr_label.clone()),
            );

        if has_structs {
            name_group = name_group.child(
                div()
                    .id(("sym-struct", idx))
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .font_family(theme::MONO_FONT)
                    .text_xs()
                    .bg(if is_struct {
                        theme::hsla_alpha(p.accent_parallel, 0.18)
                    } else {
                        theme::c(p.bg_input).into()
                    })
                    .text_color(if is_struct {
                        theme::c(p.accent_parallel)
                    } else {
                        theme::c(p.text_muted)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cycle_symbol_struct_type(sym_name_struct.clone(), cx);
                    }))
                    .child(struct_badge_label.clone()),
            );
        }

        let mut top_row = div()
            .flex()
            .items_center()
            .justify_between()
            .child(name_group);

        let mut right_ctrl = div().flex().items_center().gap_1();

        if is_composite_val {
            let composite_badge = match (&sym.struct_type, sym.array_len) {
                (Some(st), Some(n)) => format!("{}[{}]", st, n),
                (Some(st), None) => st.clone(),
                (None, Some(n)) => format!("[{}]", n),
                (None, None) => String::new(),
            };
            right_ctrl = right_ctrl.child(
                div()
                    .px_1()
                    .rounded_sm()
                    .font_family(theme::MONO_FONT)
                    .text_xs()
                    .bg(theme::c(p.bg_input))
                    .text_color(theme::c(p.text_muted))
                    .child(composite_badge),
            );
        } else if is_input {
            if sym.data_type == DataType::Bool {
                let b = cur_val.as_bool();
                right_ctrl = right_ctrl.child(
                    div()
                        .id(("sym-bool", idx))
                        .px_2()
                        .py(px(2.0))
                        .rounded_sm()
                        .cursor_pointer()
                        .text_xs()
                        .bg(if b {
                            theme::hsla_alpha(p.accent_success, 0.25)
                        } else {
                            theme::c(p.bg_input).into()
                        })
                        .border_1()
                        .border_color(if b {
                            theme::c(p.accent_success)
                        } else {
                            theme::c(p.border_subtle)
                        })
                        .text_color(theme::c(p.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_symbol_bool(sym_name.clone(), cx);
                        }))
                        .child(if b { "true" } else { "false" }),
                );
            } else {
                let sn1 = sym_name.clone();
                let sn2 = sym_name.clone();
                right_ctrl = right_ctrl
                    .child(
                        small_btn(("sym-dec", idx), "-", false, false).on_click(cx.listener(
                            move |this, _, _, cx| this.nudge_symbol_val(sn1.clone(), -step_amt, cx),
                        )),
                    )
                    .child(
                        div()
                            .min_w(px(42.0))
                            .text_center()
                            .font_family(theme::MONO_FONT)
                            .text_xs()
                            .text_color(theme::c(p.accent_blue))
                            .child(cur_val.fmt_short()),
                    )
                    .child(
                        small_btn(("sym-inc", idx), "+", false, false).on_click(cx.listener(
                            move |this, _, _, cx| this.nudge_symbol_val(sn2.clone(), step_amt, cx),
                        )),
                    );
            }
        } else {
            let highlight = match cur_val {
                Value::Bool(true) => theme::c(p.accent_success),
                Value::Int(i) if i != 0 => theme::c(p.accent_blue),
                Value::Float(f) if f.abs() > 1e-6 => theme::c(p.accent_blue),
                _ => theme::c(p.text_secondary),
            };
            right_ctrl = right_ctrl.child(
                div()
                    .font_family(theme::MONO_FONT)
                    .text_xs()
                    .text_color(highlight)
                    .child(cur_val.fmt_short()),
            );
        }

        right_ctrl = right_ctrl.child(
            div()
                .id(("del-sym", idx))
                .px_1()
                .cursor_pointer()
                .text_xs()
                .text_color(theme::c(p.text_muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.delete_symbol(sym_name_del.clone(), cx);
                }))
                .child("×"),
        );

        top_row = top_row.child(right_ctrl);

        let mut sym_card = div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py(px(4.0))
            .rounded_md()
            .bg(theme::c(p.bg_elevated))
            .child(top_row);

        if !is_composite_val && is_input && matches!(sym.data_type, DataType::Float | DataType::Int) {
            if let (Some(lo), Some(hi)) = (sym.min, sym.max) {
                if hi > lo {
                    let cur_frac = ((cur_val.as_f64() - lo) / (hi - lo)).clamp(0.0, 1.0);
                    let mut bar = div().flex().items_center().gap(px(2.0)).pt(px(2.0));
                    for s_idx in 0..5 {
                        let frac = s_idx as f64 / 4.0;
                        let filled = cur_frac >= (s_idx as f64) / 5.0 && cur_frac > 0.0;
                        let sn_scrub = sym.name.clone();
                        bar = bar.child(
                            div()
                                .id(("sym-scrub", idx * 10 + s_idx))
                                .flex_1()
                                .h(px(6.0))
                                .rounded_sm()
                                .cursor_pointer()
                                .bg(if filled {
                                    theme::c(p.accent_blue)
                                } else {
                                    theme::c(p.bg_input)
                                })
                                .border_1()
                                .border_color(if filled {
                                    theme::c(p.accent_blue)
                                } else {
                                    theme::c(p.border_subtle)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_symbol_val_fraction(sn_scrub.clone(), frac, cx);
                                })),
                        );
                    }
                    bar = bar.child(
                        div()
                            .pl_1()
                            .text_xs()
                            .font_family(theme::MONO_FONT)
                            .text_color(theme::c(p.text_muted))
                            .child(format!("{:.0}%", cur_frac * 100.0)),
                    );
                    sym_card = sym_card.child(bar);
                }
            }
        }

        symbols_col = symbols_col.child(sym_card);
    }

    let mut functions_col = div().flex().flex_col().gap_1();
    for (idx, f) in chart.functions.iter().enumerate() {
        let fid = f.id;
        let params_str = f
            .params
            .iter()
            .map(|(n, dt)| format!("{}: {}", n, dt.label()))
            .collect::<Vec<_>>()
            .join(", ");
        functions_col = functions_col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .py(px(3.0))
                .rounded_md()
                .bg(theme::c(p.bg_elevated))
                .child(
                    div()
                        .font_family(theme::MONO_FONT)
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .child(format!("{}({}) -> {}", f.name, params_str, f.return_type.label())),
                )
                .child(
                    div()
                        .id(("del-fn", idx))
                        .px_1()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_function(fid, cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let mut messages_col = div().flex().flex_col().gap_1();
    for (idx, m) in chart.messages.iter().enumerate() {
        let mname = m.name.clone();
        messages_col = messages_col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .py(px(3.0))
                .rounded_md()
                .bg(theme::c(p.bg_elevated))
                .child(
                    div()
                        .font_family(theme::MONO_FONT)
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .child(format!("{}: {} [q:{}]", m.name, m.data_type.label(), m.queue_capacity)),
                )
                .child(
                    div()
                        .id(("del-msg", idx))
                        .px_1()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_message(mname.clone(), cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let mut enums_col = div().flex().flex_col().gap_1();
    for (idx, e) in chart.enums.iter().enumerate() {
        let ename = e.name.clone();
        enums_col = enums_col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .py(px(3.0))
                .rounded_md()
                .bg(theme::c(p.bg_elevated))
                .child(
                    div()
                        .font_family(theme::MONO_FONT)
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .child(format!("{} ({} variants)", e.name, e.variants.len())),
                )
                .child(
                    div()
                        .id(("del-enum", idx))
                        .px_1()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_enum(ename.clone(), cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let mut structs_col = div().flex().flex_col().gap_1();
    for (idx, s) in chart.structs.iter().enumerate() {
        let sname = s.name.clone();
        structs_col = structs_col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .py(px(3.0))
                .rounded_md()
                .bg(theme::c(p.bg_elevated))
                .child(
                    div()
                        .font_family(theme::MONO_FONT)
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .child(format!("{} ({} fields)", s.name, s.fields.len())),
                )
                .child(
                    div()
                        .id(("del-struct", idx))
                        .px_1()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_struct(sname.clone(), cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let io_panel = div()
        .id("inspector-io-scroll")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .child(section_title("EVENTS (CLICK TO TRIGGER STEP)"))
        .child(events_row)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().child(inputs.new_event_name.clone()))
                .child(
                    small_btn("btn-add-ev", "+ Event", false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_event(cx))),
                ),
        )
        .child(section_title("SYMBOLS & LIVE I/O"))
        .child(symbols_col)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .pt_1()
                .child(div().flex_1().child(inputs.new_symbol_name.clone()))
                .child(
                    small_btn("btn-sym-scope", inputs.new_symbol_scope.short_label(), false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_new_symbol_scope(cx))),
                )
                .child(
                    small_btn("btn-sym-type", inputs.new_symbol_type.label(), false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_new_symbol_type(cx))),
                )
                .child(
                    small_btn("btn-add-sym", "+", false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_symbol(cx))),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title("FUNCTIONS"))
                .child(
                    small_btn("btn-add-fn", "+", false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_function(cx))),
                ),
        )
        .child(functions_col)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title("MESSAGES"))
                .child(
                    small_btn("btn-add-msg", "+", false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_message(cx))),
                ),
        )
        .child(messages_col)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title("ENUMS"))
                .child(
                    small_btn("btn-add-enum", "+", false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_enum(cx))),
                ),
        )
        .child(enums_col)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title("STRUCTS"))
                .child(
                    small_btn("btn-add-struct", "+", false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_struct(cx))),
                ),
        )
        .child(structs_col);

    div()
        .flex()
        .flex_col()
        .w(px(330.0))
        .h_full()
        .bg(theme::c(p.bg_panel))
        .border_l_1()
        .border_color(theme::c(p.border_subtle))
        .child(prop_panel)
        .child(io_panel)
}
