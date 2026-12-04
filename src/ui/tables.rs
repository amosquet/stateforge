use gpui::{Context, Entity, div, prelude::*, px};

use crate::model::{Chart, Endpoint, StateId, Transition, TransitionId, TruthTableId, TtCell};
use crate::sim::SimState;
use crate::ui::text_input::TextInput;
use crate::ui::theme;

#[derive(Clone)]
pub struct TruthTableInputs {
    pub selected_cond: Option<usize>,
    pub selected_action: Option<usize>,
    pub tt_name: Entity<TextInput>,
    pub tt_desc: Entity<TextInput>,
    pub cond_desc: Entity<TextInput>,
    pub cond_expr: Entity<TextInput>,
    pub act_desc: Entity<TextInput>,
    pub act_stmts: Entity<TextInput>,
}

pub trait TableActions: Sized + 'static {
    fn jump_to_state(&mut self, id: StateId, cx: &mut Context<Self>);
    fn jump_to_transition(&mut self, id: TransitionId, cx: &mut Context<Self>);
    fn select_truth_table(&mut self, id: TruthTableId, cx: &mut Context<Self>);
    fn create_truth_table(&mut self, cx: &mut Context<Self>);
    fn delete_truth_table(&mut self, id: TruthTableId, cx: &mut Context<Self>);
    fn cycle_tt_cell(&mut self, tt_id: TruthTableId, dec_idx: usize, cond_idx: usize, cx: &mut Context<Self>);
    fn cycle_tt_decision_action(&mut self, tt_id: TruthTableId, dec_idx: usize, cx: &mut Context<Self>);
    fn evaluate_tt_now(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>);
    fn add_tt_decision(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>);
    fn delete_tt_decision(&mut self, tt_id: TruthTableId, dec_idx: usize, cx: &mut Context<Self>);
    fn add_tt_condition(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>);
    fn delete_tt_condition(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>);
    fn select_tt_condition(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>);
    fn add_tt_action(&mut self, tt_id: TruthTableId, cx: &mut Context<Self>);
    fn delete_tt_action(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>);
    fn select_tt_action(&mut self, tt_id: TruthTableId, idx: usize, cx: &mut Context<Self>);
}

fn render_transition_row<V: TableActions>(
    chart: &Chart,
    sim: &SimState,
    row_idx: usize,
    depth: usize,
    icon: &'static str,
    source_name: String,
    is_active: bool,
    tr: &Transition,
    cx: &mut Context<V>,
) -> gpui::Stateful<gpui::Div> {
    let p = theme::palette();
    let tid = tr.id;
    let (ev, cond, c_act, t_act) = crate::lang::split_transition_label_parts(&tr.label);
    let ev_str = ev
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("-")
        .to_string();
    let cond_str = cond
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("-")
        .to_string();
    let act_str = match (
        c_act.as_deref().filter(|s| !s.is_empty()),
        t_act.as_deref().filter(|s| !s.is_empty()),
    ) {
        (Some(c), Some(t)) => format!("{{{}}} / {}", c, t),
        (Some(c), None) => format!("{{{}}}", c),
        (None, Some(t)) => format!("/ {}", t),
        (None, None) => "-".to_string(),
    };
    let dst = chart.endpoint_name(tr.target);
    let fired = sim.last_fired_transitions.contains(&tid);

    div()
        .id(("stt-row", row_idx))
        .flex()
        .items_center()
        .px_4()
        .py_2()
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .bg(if fired {
            theme::hsla_alpha(p.accent_fired, 0.16)
        } else if is_active {
            theme::hsla_alpha(p.accent_active, 0.08)
        } else {
            theme::c(p.bg_app).into()
        })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| this.jump_to_transition(tid, cx)))
        .child(
            div()
                .w(px(220.0))
                .pl(px(depth as f32 * 14.0))
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(theme::c(p.text_primary))
                .child(icon)
                .child(source_name),
        )
        .child(
            div()
                .w(px(60.0))
                .text_xs()
                .text_color(theme::c(p.text_secondary))
                .child(format!("{}", tr.priority)),
        )
        .child(
            div()
                .w(px(130.0))
                .text_xs()
                .font_family(theme::MONO_FONT)
                .text_color(theme::c(p.accent_fired))
                .child(ev_str),
        )
        .child(
            div()
                .w(px(230.0))
                .text_xs()
                .font_family(theme::MONO_FONT)
                .text_color(theme::c(p.accent_blue))
                .child(cond_str),
        )
        .child(
            div()
                .flex_1()
                .text_xs()
                .font_family(theme::MONO_FONT)
                .text_color(theme::c(p.text_secondary))
                .child(act_str),
        )
        .child(
            div()
                .w(px(160.0))
                .text_xs()
                .text_color(theme::c(p.accent_success))
                .child(format!("→ {}", dst)),
        )
}

pub fn render_transition_table<V: TableActions>(
    chart: &Chart,
    sim: &SimState,
    cx: &mut Context<V>,
) -> gpui::Div {
    let p = theme::palette();
    let header = div()
        .flex()
        .items_center()
        .px_4()
        .py_2()
        .bg(theme::c(p.bg_panel))
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::c(p.text_secondary))
        .child(div().w(px(220.0)).child("STATE"))
        .child(div().w(px(60.0)).child("PRIO"))
        .child(div().w(px(130.0)).child("EVENT"))
        .child(div().w(px(230.0)).child("CONDITION"))
        .child(div().flex_1().child("ACTIONS"))
        .child(div().w(px(160.0)).child("TARGET"));

    let mut rows = div()
        .id("stt-scroll")
        .flex_1()
        .overflow_y_scroll()
        .flex()
        .flex_col();

    let mut row_idx = 0usize;
    for st in chart.states_sorted_by_depth() {
        let depth = chart.depth_of(st.id);
        let is_active = sim.active_states.contains(&st.id);
        let outgoing = chart.outgoing_transitions(crate::model::Endpoint::State(st.id));
        let sid = st.id;

        if outgoing.is_empty() {
            rows = rows.child(
                div()
                    .id(("stt-row", row_idx))
                    .flex()
                    .items_center()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme::c(p.border_subtle))
                    .bg(if is_active {
                        theme::hsla_alpha(p.accent_active, 0.14)
                    } else {
                        theme::c(p.bg_app).into()
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.jump_to_state(sid, cx)))
                    .child(
                        div()
                            .w(px(220.0))
                            .pl(px(depth as f32 * 14.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(theme::c(p.text_primary))
                            .child(if is_active { "●" } else { "○" })
                            .child(st.name.clone()),
                    )
                    .child(div().w(px(60.0)).text_xs().text_color(theme::c(p.text_muted)).child("-"))
                    .child(div().w(px(130.0)).text_xs().text_color(theme::c(p.text_muted)).child("-"))
                    .child(div().w(px(230.0)).text_xs().text_color(theme::c(p.text_muted)).child("-"))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_family(theme::MONO_FONT)
                            .text_color(theme::c(p.text_secondary))
                            .child(st.actions_text.replace('\n', " ")),
                    )
                    .child(div().w(px(160.0)).text_xs().text_color(theme::c(p.text_muted)).child("(no outgoing)")),
            );
            row_idx += 1;
        } else {
            for tr in outgoing {
                rows = rows.child(render_transition_row(
                    chart,
                    sim,
                    row_idx,
                    depth,
                    if is_active { "●" } else { "○" },
                    st.name.clone(),
                    is_active,
                    tr,
                    cx,
                ));
                row_idx += 1;
            }
        }
    }

    let mut default_trs: Vec<&Transition> = chart
        .transitions
        .iter()
        .filter(|t| t.source.is_none())
        .collect();
    default_trs.sort_by_key(|t| (t.priority, t.id));
    if !default_trs.is_empty() {
        rows = rows.child(
            div()
                .px_4()
                .py_1()
                .bg(theme::c(p.bg_panel))
                .border_b_1()
                .border_color(theme::c(p.border_subtle))
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::c(p.text_secondary))
                .child("DEFAULT TRANSITIONS"),
        );
        for tr in default_trs {
            let parent = chart.endpoint_parent(tr.target);
            let depth = parent.map(|pid| chart.depth_of(pid) + 1).unwrap_or(0);
            let label = match parent.and_then(|pid| chart.state(pid)) {
                Some(pst) => format!("Default ({})", pst.name),
                None => "Default".to_string(),
            };
            rows = rows.child(render_transition_row(
                chart,
                sim,
                row_idx,
                depth,
                "●",
                label,
                false,
                tr,
                cx,
            ));
            row_idx += 1;
        }
    }

    let mut junction_rows: Vec<(usize, String, &Transition)> = Vec::new();
    for j in &chart.junctions {
        let outgoing = chart.outgoing_transitions(Endpoint::Junction(j.id));
        if outgoing.is_empty() {
            continue;
        }
        let depth = j.parent.map(|pid| chart.depth_of(pid) + 1).unwrap_or(0);
        let jname = chart.endpoint_name(Endpoint::Junction(j.id));
        for tr in outgoing {
            junction_rows.push((depth, jname.clone(), tr));
        }
    }
    if !junction_rows.is_empty() {
        rows = rows.child(
            div()
                .px_4()
                .py_1()
                .bg(theme::c(p.bg_panel))
                .border_b_1()
                .border_color(theme::c(p.border_subtle))
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::c(p.text_secondary))
                .child("JUNCTION TRANSITIONS"),
        );
        for (depth, jname, tr) in junction_rows {
            rows = rows.child(render_transition_row(
                chart,
                sim,
                row_idx,
                depth,
                "◆",
                jname,
                false,
                tr,
                cx,
            ));
            row_idx += 1;
        }
    }

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme::c(p.bg_app))
        .child(header)
        .child(rows)
}

pub fn render_truth_tables<V: TableActions>(
    chart: &Chart,
    sim: &SimState,
    selected_tt: Option<TruthTableId>,
    tt_inputs: &TruthTableInputs,
    cx: &mut Context<V>,
) -> gpui::Div {
    let p = theme::palette();
    let mut sidebar = div()
        .flex()
        .flex_col()
        .w(px(210.0))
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
                .pb_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::c(p.text_secondary))
                        .child("TRUTH TABLES"),
                )
                .child(
                    div()
                        .id("btn-new-tt")
                        .px_2()
                        .py(px(2.0))
                        .rounded_md()
                        .cursor_pointer()
                        .bg(theme::c(p.accent_blue))
                        .text_color(theme::c(p.bg_app))
                        .text_xs()
                        .on_click(cx.listener(|this, _, _, cx| this.create_truth_table(cx)))
                        .child("+ New"),
                ),
        );

    let active_tt_id = selected_tt.or_else(|| chart.truth_tables.first().map(|t| t.id));
    for (idx, tt) in chart.truth_tables.iter().enumerate() {
        let tid = tt.id;
        let sel = active_tt_id == Some(tid);
        sidebar = sidebar.child(
            div()
                .id(("tt-item", idx))
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .bg(if sel {
                    theme::hsla_alpha(p.accent_blue, 0.2)
                } else {
                    theme::c(p.bg_elevated).into()
                })
                .border_1()
                .border_color(if sel {
                    theme::c(p.accent_blue)
                } else {
                    theme::c(p.border_subtle)
                })
                .text_xs()
                .text_color(theme::c(p.text_primary))
                .on_click(cx.listener(move |this, _, _, cx| this.select_truth_table(tid, cx)))
                .child(tt.name.clone()),
        );
    }

    let Some(tt) = active_tt_id.and_then(|id| chart.truth_tables.iter().find(|t| t.id == id)) else {
        return div()
            .flex()
            .size_full()
            .bg(theme::c(p.bg_app))
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(theme::c(p.text_muted))
                    .child("No Truth Tables in this chart. Click '+ New' to create one."),
            );
    };

    let tt_id = tt.id;
    let matched_col = sim.last_tt_decisions.get(&tt_id).copied().flatten();
    let completeness = tt.check_completeness();

    let mut title_row = div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().w(px(200.0)).child(tt_inputs.tt_name.clone()));

    if let Some((covered, total)) = completeness {
        let exhaustive = covered == total;
        let badge_col = if exhaustive {
            p.accent_success
        } else {
            p.accent_warning
        };
        let badge_text = if exhaustive {
            format!("Exhaustive ({}/{})", covered, total)
        } else {
            format!("Incomplete ({}/{})", covered, total)
        };
        title_row = title_row.child(
            div()
                .px_2()
                .py(px(1.0))
                .rounded_sm()
                .bg(theme::hsla_alpha(badge_col, 0.16))
                .border_1()
                .border_color(theme::c(badge_col))
                .text_xs()
                .text_color(theme::c(badge_col))
                .child(badge_text),
        );
    }

    let toolbar = div()
        .flex()
        .items_center()
        .justify_between()
        .px_4()
        .py_2()
        .bg(theme::c(p.bg_panel))
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(title_row)
                .child(div().w(px(340.0)).child(tt_inputs.tt_desc.clone())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("btn-add-tt-cond")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(theme::c(p.bg_elevated))
                        .border_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| this.add_tt_condition(tt_id, cx)))
                        .child("+ Cond"),
                )
                .child(
                    div()
                        .id("btn-add-tt-act")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(theme::c(p.bg_elevated))
                        .border_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| this.add_tt_action(tt_id, cx)))
                        .child("+ Action"),
                )
                .child(
                    div()
                        .id("btn-add-tt-dec")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(theme::c(p.bg_elevated))
                        .border_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_xs()
                        .text_color(theme::c(p.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| this.add_tt_decision(tt_id, cx)))
                        .child("+ Decision"),
                )
                .child(
                    div()
                        .id("btn-eval-tt")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(theme::c(p.accent_success))
                        .text_color(theme::c(p.bg_app))
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .on_click(cx.listener(move |this, _, _, cx| this.evaluate_tt_now(tt_id, cx)))
                        .child("Evaluate Now"),
                )
                .child(
                    div()
                        .id("btn-del-tt")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(theme::hsla_alpha(p.accent_danger, 0.16))
                        .border_1()
                        .border_color(theme::c(p.accent_danger))
                        .text_xs()
                        .text_color(theme::c(p.accent_danger))
                        .on_click(cx.listener(move |this, _, _, cx| this.delete_truth_table(tt_id, cx)))
                        .child("Delete Table"),
                ),
        );

    // Condition Matrix Header
    let mut cond_header = div()
        .flex()
        .items_center()
        .px_3()
        .py_2()
        .bg(theme::c(p.bg_elevated))
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::c(p.text_secondary))
        .child(div().w(px(36.0)).flex_shrink_0().child("#"))
        .child(div().w(px(190.0)).flex_shrink_0().overflow_hidden().child("DESCRIPTION"))
        .child(div().w(px(210.0)).flex_shrink_0().overflow_hidden().child("CONDITION"))
        .child(div().w(px(54.0)).flex_shrink_0().child("LIVE"));

    for d_idx in 0..tt.decisions.len() {
        let is_match = matched_col == Some(d_idx);
        cond_header = cond_header.child(
            div()
                .w(px(46.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(
                    div()
                        .text_color(if is_match {
                            theme::c(p.accent_success)
                        } else {
                            theme::c(p.text_secondary)
                        })
                        .child(format!("D{}", d_idx + 1)),
                )
                .child(
                    div()
                        .id(("del-tt-dec", d_idx))
                        .cursor_pointer()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_tt_decision(tt_id, d_idx, cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let mut matrix = div().flex().flex_col().child(cond_header);
    for (r_idx, cond) in tt.conditions.iter().enumerate() {
        let live_val = sim.eval_condition_preview(chart, &cond.expression).ok();
        let is_sel = tt_inputs.selected_cond == Some(r_idx);
        let mut row = div()
            .flex()
            .items_center()
            .px_3()
            .py(px(6.0))
            .border_b_1()
            .border_color(theme::c(p.border_subtle))
            .bg(if is_sel {
                theme::hsla_alpha(p.accent_blue, 0.12)
            } else {
                theme::c(p.bg_app).into()
            })
            .text_xs()
            .child(
                div()
                    .id(("tt-cond-sel", r_idx))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_tt_condition(tt_id, r_idx, cx);
                    }))
                    .child(div().w(px(36.0)).flex_shrink_0().text_color(theme::c(p.text_muted)).child(format!("C{}", r_idx + 1)))
                    .child(
                        div()
                            .w(px(190.0))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(theme::c(p.text_primary))
                            .child(cond.description.clone()),
                    )
                    .child(
                        div()
                            .w(px(210.0))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .font_family(theme::MONO_FONT)
                            .text_color(theme::c(p.accent_blue))
                            .child(cond.expression.clone()),
                    )
                    .child(
                        div()
                            .w(px(54.0))
                            .flex_shrink_0()
                            .font_family(theme::MONO_FONT)
                            .text_color(match live_val {
                                Some(true) => theme::c(p.accent_success),
                                Some(false) => theme::c(p.accent_danger),
                                None => theme::c(p.text_muted),
                            })
                            .child(match live_val {
                                Some(true) => "T",
                                Some(false) => "F",
                                None => "?",
                            }),
                    ),
            );

        for (d_idx, dec) in tt.decisions.iter().enumerate() {
            let cell = dec.cells.get(r_idx).copied().unwrap_or(TtCell::DontCare);
            let is_match = matched_col == Some(d_idx);
            let col = match cell {
                TtCell::True => theme::c(p.accent_success),
                TtCell::False => theme::c(p.accent_danger),
                TtCell::DontCare => theme::c(p.text_muted),
            };
            row = row.child(
                div()
                    .id(("tt-cell", r_idx * 100 + d_idx))
                    .w(px(46.0))
                    .flex_shrink_0()
                    .py(px(2.0))
                    .rounded_sm()
                    .text_center()
                    .cursor_pointer()
                    .bg(if is_match {
                        theme::hsla_alpha(p.accent_success, 0.16)
                    } else {
                        theme::c(p.bg_elevated).into()
                    })
                    .text_color(col)
                    .font_weight(gpui::FontWeight::BOLD)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cycle_tt_cell(tt_id, d_idx, r_idx, cx);
                    }))
                    .child(cell.label()),
            );
        }

        row = row.child(
            div()
                .id(("del-tt-cond", r_idx))
                .pl_2()
                .cursor_pointer()
                .text_color(theme::c(p.text_muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.delete_tt_condition(tt_id, r_idx, cx);
                }))
                .child("×"),
        );

        matrix = matrix.child(row);
    }

    // Action index row
    let mut act_row = div()
        .flex()
        .items_center()
        .px_3()
        .py(px(6.0))
        .bg(theme::c(p.bg_panel))
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .text_xs()
        .child(div().w(px(490.0)).flex_shrink_0().overflow_hidden().text_color(theme::c(p.text_secondary)).child("Executed Action # (click cell to cycle)"));

    for (d_idx, dec) in tt.decisions.iter().enumerate() {
        let is_match = matched_col == Some(d_idx);
        act_row = act_row.child(
            div()
                .id(("tt-act-idx", d_idx))
                .w(px(46.0))
                .flex_shrink_0()
                .py(px(2.0))
                .rounded_sm()
                .text_center()
                .cursor_pointer()
                .bg(if is_match {
                    theme::c(p.accent_success)
                } else {
                    theme::c(p.bg_elevated)
                })
                .text_color(if is_match {
                    theme::c(p.bg_app)
                } else {
                    theme::c(p.accent_warning)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cycle_tt_decision_action(tt_id, d_idx, cx);
                }))
                .child(format!("A{}", dec.action_index + 1)),
        );
    }
    matrix = matrix.child(act_row);

    if let Some(sel_c) = tt_inputs.selected_cond {
        if sel_c < tt.conditions.len() {
            matrix = matrix.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .bg(theme::c(p.bg_panel))
                    .border_b_1()
                    .border_color(theme::c(p.border_subtle))
                    .text_xs()
                    .child(
                        div()
                            .w(px(36.0))
                            .text_color(theme::c(p.accent_blue))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("C{}", sel_c + 1)),
                    )
                    .child(div().w(px(190.0)).child(tt_inputs.cond_desc.clone()))
                    .child(div().flex_1().child(tt_inputs.cond_expr.clone())),
            );
        }
    }

    // Actions Table
    let mut actions_list = div().flex().flex_col().p_3().gap_2().child(
        div()
            .text_xs()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::c(p.text_secondary))
            .child("ACTIONS"),
    );
    for (a_idx, act) in tt.actions.iter().enumerate() {
        let is_sel = tt_inputs.selected_action == Some(a_idx);
        actions_list = actions_list.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(if is_sel {
                    theme::hsla_alpha(p.accent_blue, 0.14)
                } else {
                    theme::c(p.bg_elevated).into()
                })
                .border_1()
                .border_color(if is_sel {
                    theme::c(p.accent_blue)
                } else {
                    theme::c(p.border_subtle)
                })
                .text_xs()
                .child(
                    div()
                        .id(("tt-act-sel", a_idx))
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap_4()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_tt_action(tt_id, a_idx, cx);
                        }))
                        .child(div().w(px(36.0)).text_color(theme::c(p.accent_warning)).child(format!("A{}", a_idx + 1)))
                        .child(div().w(px(180.0)).text_color(theme::c(p.text_primary)).child(act.description.clone()))
                        .child(div().flex_1().font_family(theme::MONO_FONT).text_color(theme::c(p.accent_blue)).child(act.statements.clone())),
                )
                .child(
                    div()
                        .id(("del-tt-act", a_idx))
                        .pl_2()
                        .cursor_pointer()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_tt_action(tt_id, a_idx, cx);
                        }))
                        .child("×"),
                ),
        );
    }

    if let Some(sel_a) = tt_inputs.selected_action {
        if sel_a < tt.actions.len() {
            actions_list = actions_list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(theme::c(p.bg_panel))
                    .border_1()
                    .border_color(theme::c(p.border_subtle))
                    .text_xs()
                    .child(
                        div()
                            .w(px(36.0))
                            .text_color(theme::c(p.accent_warning))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("A{}", sel_a + 1)),
                    )
                    .child(div().w(px(190.0)).child(tt_inputs.act_desc.clone()))
                    .child(div().flex_1().child(tt_inputs.act_stmts.clone())),
            );
        }
    }

    div()
        .flex()
        .size_full()
        .bg(theme::c(p.bg_app))
        .child(sidebar)
        .child(
            div()
                .id("tt-main-scroll")
                .flex_1()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .child(toolbar)
                .child(
                    div()
                        .id("tt-matrix-scroll")
                        .w_full()
                        .overflow_x_scroll()
                        .child(matrix),
                )
                .child(actions_list),
        )
}
