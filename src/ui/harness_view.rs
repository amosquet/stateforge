use std::collections::HashMap;

use gpui::{Context, Entity, div, prelude::*, px};
use stateforge::harness::ScenarioReport;

use crate::model::Chart;
use crate::ui::text_input::TextInput;
use crate::ui::theme;

#[derive(Clone)]
pub struct HarnessInputs {
    pub scenario_name: Entity<TextInput>,
    pub step_tick: Entity<TextInput>,
    pub step_var: Entity<TextInput>,
    pub step_val: Entity<TextInput>,
    pub step_event: Entity<TextInput>,
    pub assert_tick: Entity<TextInput>,
    pub assert_desc: Entity<TextInput>,
    pub assert_expr: Entity<TextInput>,
}

pub trait HarnessActions: Sized + 'static {
    fn select_scenario(&mut self, id: u64, cx: &mut Context<Self>);
    fn create_scenario(&mut self, cx: &mut Context<Self>);
    fn delete_scenario(&mut self, id: u64, cx: &mut Context<Self>);
    fn run_selected_scenario(&mut self, id: u64, cx: &mut Context<Self>);
    fn run_all_scenarios(&mut self, cx: &mut Context<Self>);
    fn add_stimulus_step(&mut self, id: u64, cx: &mut Context<Self>);
    fn delete_stimulus_step(&mut self, id: u64, idx: usize, cx: &mut Context<Self>);
    fn add_assertion(&mut self, id: u64, cx: &mut Context<Self>);
    fn delete_assertion(&mut self, id: u64, idx: usize, cx: &mut Context<Self>);
}

fn action_btn(
    id: impl Into<gpui::ElementId>,
    label: &str,
    primary: bool,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    let p = theme::palette();
    let bg = if danger {
        theme::hsla_alpha(p.accent_danger, 0.16)
    } else if primary {
        theme::c(p.accent_blue).into()
    } else {
        theme::c(p.bg_elevated).into()
    };
    let fg = if danger {
        theme::c(p.accent_danger)
    } else if primary {
        theme::c(p.bg_app)
    } else {
        theme::c(p.text_primary)
    };
    let border = if danger {
        theme::c(p.accent_danger)
    } else if primary {
        theme::c(p.accent_blue)
    } else {
        theme::c(p.border_subtle)
    };
    div()
        .id(id)
        .px_2()
        .py(px(4.0))
        .rounded_md()
        .text_xs()
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor_pointer()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .child(label.to_string())
}

fn section_header(title: &str) -> gpui::Div {
    let p = theme::palette();
    div()
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::c(p.text_secondary))
        .child(title.to_string())
}

pub fn render_harness_view<V: HarnessActions>(
    chart: &Chart,
    selected_id: Option<u64>,
    reports: &HashMap<u64, ScenarioReport>,
    inputs: &HarnessInputs,
    cx: &mut Context<V>,
) -> gpui::Div {
    let p = theme::palette();

    // Left Sidebar: Scenario List
    let mut scenario_list = div()
        .id("harness-scenario-list")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1()
        .p_2();

    for sc in &chart.scenarios {
        let sid = sc.id;
        let is_selected = selected_id == Some(sid);
        let rep = reports.get(&sid);
        scenario_list = scenario_list.child(
            div()
                .id(("sc-item", sid))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py(px(6.0))
                .rounded_md()
                .cursor_pointer()
                .bg(if is_selected {
                    theme::hsla_alpha(p.accent_blue, 0.16)
                } else {
                    theme::c(p.bg_elevated).into()
                })
                .border_1()
                .border_color(if is_selected {
                    theme::c(p.accent_blue)
                } else {
                    theme::c(p.border_subtle)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_scenario(sid, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::c(p.text_primary))
                                .child(sc.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.text_muted))
                                .child(format!(
                                    "{}t · {} steps · {} asserts",
                                    sc.duration_ticks,
                                    sc.steps.len(),
                                    sc.assertions.len()
                                )),
                        ),
                )
                .when_some(rep, |d, r| {
                    d.child(
                        div()
                            .px(px(5.0))
                            .py(px(2.0))
                            .rounded_sm()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .bg(if r.passed {
                                theme::hsla_alpha(p.accent_success, 0.18)
                            } else {
                                theme::hsla_alpha(p.accent_danger, 0.18)
                            })
                            .text_color(if r.passed {
                                theme::c(p.accent_success)
                            } else {
                                theme::c(p.accent_danger)
                            })
                            .child(if r.passed { "PASS" } else { "FAIL" }),
                    )
                })
                .child(
                    div()
                        .id(("del-sc-side", sid))
                        .px_1()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::c(p.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_scenario(sid, cx);
                        }))
                        .child("×"),
                ),
        );
    }

    let sidebar = div()
        .w(px(270.0))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme::c(p.bg_panel))
        .border_r_1()
        .border_color(theme::c(p.border_subtle))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme::c(p.border_subtle))
                .child(section_header("TEST SCENARIOS"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            action_btn("btn-new-sc", "+ New", false, false).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.create_scenario(cx);
                                },
                            )),
                        )
                        .child(
                            action_btn("btn-run-all-sc", "Run All", true, false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.run_all_scenarios(cx);
                                }),
                            ),
                        ),
                ),
        )
        .child(scenario_list);

    // Right Main Panel
    let selected_sc = selected_id.and_then(|id| chart.scenarios.iter().find(|s| s.id == id));

    let main_panel = if let Some(sc) = selected_sc {
        let sid = sc.id;
        let report = reports.get(&sid);

        // Top Bar
        let top_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme::c(p.border_subtle))
            .bg(theme::c(p.bg_panel))
            .child(div().flex_1().max_w(px(320.0)).child(inputs.scenario_name.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .px_2()
                            .py(px(3.0))
                            .rounded_sm()
                            .bg(theme::c(p.bg_elevated))
                            .text_xs()
                            .font_family(theme::MONO_FONT)
                            .text_color(theme::c(p.text_secondary))
                            .child(format!("Duration: {} ticks", sc.duration_ticks)),
                    )
                    .child(
                        action_btn("btn-run-sc", "▶ Run Scenario", true, false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.run_selected_scenario(sid, cx);
                            }),
                        ),
                    )
                    .child(
                        action_btn("btn-del-sc", "Delete", false, true).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.delete_scenario(sid, cx);
                            },
                        )),
                    ),
            );

        // Report Summary Banner (if run)
        let report_banner = report.map(|rep| {
            let passed_count = rep.assertions.iter().filter(|a| a.passed).count();
            let total_asserts = rep.assertions.len();
            let tr_pct = if rep.coverage.total_transitions == 0 {
                100.0
            } else {
                (rep.coverage.fired_transitions as f32 / rep.coverage.total_transitions as f32)
                    * 100.0
            };

            div()
                .flex()
                .items_center()
                .justify_between()
                .px_4()
                .py_2()
                .rounded_md()
                .bg(if rep.passed {
                    theme::hsla_alpha(p.accent_success, 0.12)
                } else {
                    theme::hsla_alpha(p.accent_danger, 0.12)
                })
                .border_1()
                .border_color(if rep.passed {
                    theme::c(p.accent_success)
                } else {
                    theme::c(p.accent_danger)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(if rep.passed {
                                    theme::c(p.accent_success)
                                } else {
                                    theme::c(p.accent_danger)
                                })
                                .child(if rep.passed { "✓ PASSED" } else { "✗ FAILED" }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::c(p.text_primary))
                                .child(format!(
                                    "{}/{} assertions passed · {} ticks",
                                    passed_count, total_asserts, rep.total_ticks
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .text_xs()
                        .font_family(theme::MONO_FONT)
                        .text_color(theme::c(p.text_secondary))
                        .child(format!(
                            "States: {}/{} ({:.0}%)",
                            rep.coverage.visited_states,
                            rep.coverage.total_states,
                            rep.coverage.state_pct()
                        ))
                        .child(format!(
                            "Transitions: {}/{} ({:.0}%)",
                            rep.coverage.fired_transitions,
                            rep.coverage.total_transitions,
                            tr_pct
                        )),
                )
        });

        // Stimulus Steps Table
        let mut steps_table = div()
            .flex()
            .flex_col()
            .rounded_md()
            .border_1()
            .border_color(theme::c(p.border_subtle))
            .bg(theme::c(p.bg_panel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_3()
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme::c(p.border_subtle))
                    .bg(theme::c(p.bg_elevated))
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::c(p.text_secondary))
                    .child(div().w(px(70.0)).child("Tick"))
                    .child(div().flex_1().child("Set Variables"))
                    .child(div().w(px(160.0)).child("Fire Event"))
                    .child(div().w(px(40.0)).child("")),
            );

        if sc.steps.is_empty() {
            steps_table = steps_table.child(
                div()
                    .px_3()
                    .py_2()
                    .text_xs()
                    .text_color(theme::c(p.text_muted))
                    .child("No stimulus steps yet. Add one below."),
            );
        } else {
            for (idx, step) in sc.steps.iter().enumerate() {
                let vars_str = if step.set_vars.is_empty() {
                    "-".to_string()
                } else {
                    step.set_vars
                        .iter()
                        .map(|(k, v)| format!("{} = {}", k, v.fmt_short()))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let ev_str = step
                    .fire_event
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("-")
                    .to_string();

                steps_table = steps_table.child(
                    div()
                        .flex()
                        .items_center()
                        .px_3()
                        .py(px(5.0))
                        .border_b_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_xs()
                        .child(
                            div()
                                .w(px(70.0))
                                .font_family(theme::MONO_FONT)
                                .text_color(theme::c(p.accent_blue))
                                .child(format!("t={}", step.tick)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .font_family(theme::MONO_FONT)
                                .text_color(theme::c(p.text_primary))
                                .child(vars_str),
                        )
                        .child(
                            div()
                                .w(px(160.0))
                                .font_family(theme::MONO_FONT)
                                .text_color(theme::c(p.accent_fired))
                                .child(ev_str),
                        )
                        .child(
                            div()
                                .w(px(40.0))
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(("del-step", idx))
                                        .px_1()
                                        .cursor_pointer()
                                        .text_color(theme::c(p.accent_danger))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_stimulus_step(sid, idx, cx);
                                        }))
                                        .child("×"),
                                ),
                        ),
                );
            }
        }

        let add_step_form = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(70.0)).child(inputs.step_tick.clone()))
            .child(div().w(px(140.0)).child(inputs.step_var.clone()))
            .child(div().w(px(110.0)).child(inputs.step_val.clone()))
            .child(div().flex_1().child(inputs.step_event.clone()))
            .child(
                action_btn("btn-add-step", "+ Add Step", false, false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.add_stimulus_step(sid, cx);
                    },
                )),
            );

        // Assertions Table
        let mut asserts_table = div()
            .flex()
            .flex_col()
            .rounded_md()
            .border_1()
            .border_color(theme::c(p.border_subtle))
            .bg(theme::c(p.bg_panel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_3()
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme::c(p.border_subtle))
                    .bg(theme::c(p.bg_elevated))
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::c(p.text_secondary))
                    .child(div().w(px(70.0)).child("Tick"))
                    .child(div().w(px(180.0)).child("Description"))
                    .child(div().flex_1().child("Expression"))
                    .child(div().w(px(140.0)).child("Result"))
                    .child(div().w(px(40.0)).child("")),
            );

        if sc.assertions.is_empty() {
            asserts_table = asserts_table.child(
                div()
                    .px_3()
                    .py_2()
                    .text_xs()
                    .text_color(theme::c(p.text_muted))
                    .child("No assertions yet. Add one below."),
            );
        } else {
            for (idx, a) in sc.assertions.iter().enumerate() {
                let res_opt = report.and_then(|r| {
                    r.assertions
                        .iter()
                        .find(|ar| ar.tick == a.tick && ar.expression == a.expression)
                });
                let (status_txt, status_col) = match res_opt {
                    Some(ar) if ar.passed => ("✓ PASS".to_string(), theme::c(p.accent_success)),
                    Some(ar) => (format!("✗ {}", ar.detail), theme::c(p.accent_danger)),
                    None => ("Pending".to_string(), theme::c(p.text_muted)),
                };

                asserts_table = asserts_table.child(
                    div()
                        .flex()
                        .items_center()
                        .px_3()
                        .py(px(5.0))
                        .border_b_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_xs()
                        .child(
                            div()
                                .w(px(70.0))
                                .font_family(theme::MONO_FONT)
                                .text_color(theme::c(p.accent_blue))
                                .child(format!("t={}", a.tick)),
                        )
                        .child(
                            div()
                                .w(px(180.0))
                                .text_color(theme::c(p.text_primary))
                                .child(a.description.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .font_family(theme::MONO_FONT)
                                .text_color(theme::c(p.text_secondary))
                                .child(a.expression.clone()),
                        )
                        .child(
                            div()
                                .w(px(140.0))
                                .text_color(status_col)
                                .child(status_txt),
                        )
                        .child(
                            div()
                                .w(px(40.0))
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(("del-assert", idx))
                                        .px_1()
                                        .cursor_pointer()
                                        .text_color(theme::c(p.accent_danger))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_assertion(sid, idx, cx);
                                        }))
                                        .child("×"),
                                ),
                        ),
                );
            }
        }

        let add_assert_form = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(70.0)).child(inputs.assert_tick.clone()))
            .child(div().w(px(180.0)).child(inputs.assert_desc.clone()))
            .child(div().flex_1().child(inputs.assert_expr.clone()))
            .child(
                action_btn("btn-add-assert", "+ Add Assert", false, false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.add_assertion(sid, cx);
                    },
                )),
            );

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .child(top_bar)
            .child(
                div()
                    .id("harness-body-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .when_some(report_banner, |d, b| d.child(b))
                    .child(section_header("STIMULUS STEPS"))
                    .child(steps_table)
                    .child(add_step_form)
                    .child(section_header("ASSERTIONS"))
                    .child(asserts_table)
                    .child(add_assert_form),
            )
    } else {
        div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(theme::c(p.text_muted))
            .child("Select or create a test scenario on the left.")
    };

    div()
        .flex()
        .size_full()
        .bg(theme::c(p.bg_app))
        .child(sidebar)
        .child(main_panel)
}
