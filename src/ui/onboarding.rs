use gpui::{
    Context, CursorStyle, Div, ElementId, FontWeight, KeyDownEvent, MouseButton, Stateful, div,
    prelude::*, px,
};
use stateforge::settings::{AppSettings, DefaultCodeLang, KeymapPreset, ThemeMode};

use crate::ui::theme::{self, ThemePalette};

pub const ONBOARDING_TOTAL_STEPS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingStartChoice {
    Blank,
    Example(usize),
}

pub struct OnboardingState {
    pub open: bool,
    pub step: usize,
    pub draft: AppSettings,
    pub start_choice: OnboardingStartChoice,
}

impl OnboardingState {
    pub fn closed(settings: &AppSettings) -> Self {
        Self {
            open: false,
            step: 0,
            draft: settings.clone(),
            start_choice: OnboardingStartChoice::Blank,
        }
    }

    pub fn open_with(settings: &AppSettings) -> Self {
        Self {
            open: true,
            step: 0,
            draft: settings.clone(),
            start_choice: OnboardingStartChoice::Blank,
        }
    }
}

pub trait OnboardingActions: Sized + 'static {
    fn onboarding_set_step(&mut self, step: usize, cx: &mut Context<Self>);
    fn onboarding_set_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>);
    fn onboarding_set_keymap(&mut self, preset: KeymapPreset, cx: &mut Context<Self>);
    fn onboarding_toggle_snap(&mut self, cx: &mut Context<Self>);
    fn onboarding_toggle_minimap(&mut self, cx: &mut Context<Self>);
    fn onboarding_set_code_lang(&mut self, lang: DefaultCodeLang, cx: &mut Context<Self>);
    fn onboarding_toggle_autosave(&mut self, cx: &mut Context<Self>);
    fn onboarding_set_snapshot_mins(&mut self, mins: u32, cx: &mut Context<Self>);
    fn onboarding_set_start_choice(&mut self, choice: OnboardingStartChoice, cx: &mut Context<Self>);
    fn onboarding_skip(&mut self, cx: &mut Context<Self>);
    fn onboarding_finish(&mut self, cx: &mut Context<Self>);
}

fn choice_card(
    id: impl Into<ElementId>,
    title: &str,
    subtitle: &str,
    selected: bool,
    p: ThemePalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .p_3()
        .rounded_md()
        .cursor(CursorStyle::PointingHand)
        .bg(if selected {
            theme::hsla_alpha(p.accent_blue, 0.16)
        } else {
            theme::c(p.bg_elevated)
        })
        .border_1()
        .border_color(if selected {
            theme::c(p.accent_blue)
        } else {
            theme::c(p.border_subtle)
        })
        .hover(|s| {
            if selected {
                s
            } else {
                s.bg(theme::hsla_alpha(p.accent_blue, 0.08))
            }
        })
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if selected {
                    theme::c(p.accent_blue)
                } else {
                    theme::c(p.text_primary)
                })
                .child(title.to_string()),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::c(p.text_secondary))
                .child(subtitle.to_string()),
        )
}

fn pill_btn(id: impl Into<ElementId>, label: &str, active: bool, p: ThemePalette) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py(px(5.0))
        .rounded_md()
        .cursor(CursorStyle::PointingHand)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .bg(if active {
            theme::c(p.accent_blue)
        } else {
            theme::c(p.bg_elevated)
        })
        .border_1()
        .border_color(if active {
            theme::c(p.accent_blue)
        } else {
            theme::c(p.border_subtle)
        })
        .text_color(if active {
            theme::c(p.bg_app)
        } else {
            theme::c(p.text_primary)
        })
        .child(label.to_string())
}

fn toggle_row<V: OnboardingActions>(
    id: &'static str,
    title: &str,
    desc: &str,
    enabled: bool,
    p: ThemePalette,
    on_toggle: impl Fn(&mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .p_2()
        .rounded_md()
        .bg(theme::c(p.bg_elevated))
        .border_1()
        .border_color(theme::c(p.border_subtle))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::c(p.text_primary))
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_secondary))
                        .child(desc.to_string()),
                ),
        )
        .child(
            pill_btn(id, if enabled { "On" } else { "Off" }, enabled, p)
                .on_click(cx.listener(move |this, _, _, cx| on_toggle(this, cx))),
        )
}

pub fn render_onboarding_overlay<V: OnboardingActions>(
    state: &OnboardingState,
    p: ThemePalette,
    cx: &mut Context<V>,
) -> Option<Stateful<Div>> {
    if !state.open {
        return None;
    }

    let step = state.step.min(ONBOARDING_TOTAL_STEPS - 1);
    let draft = &state.draft;

    // Step indicator dots
    let step_titles = ["Welcome", "Controls", "Workspace", "Get Started"];
    let mut progress = div().flex().items_center().gap_2();
    for (i, label) in step_titles.iter().enumerate() {
        let is_current = i == step;
        let is_done = i < step;
        progress = progress.child(
            div()
                .id(("onb-step-ind", i))
                .cursor(CursorStyle::PointingHand)
                .flex()
                .items_center()
                .gap_1()
                .on_click(cx.listener(move |this, _, _, cx| this.onboarding_set_step(i, cx)))
                .child(
                    div()
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(if is_current {
                            theme::c(p.accent_blue)
                        } else if is_done {
                            theme::hsla_alpha(p.accent_success, 0.22)
                        } else {
                            theme::c(p.bg_elevated)
                        })
                        .text_color(if is_current {
                            theme::c(p.bg_app)
                        } else if is_done {
                            theme::c(p.accent_success)
                        } else {
                            theme::c(p.text_muted)
                        })
                        .child(if is_done {
                            "✓".to_string()
                        } else {
                            format!("{}", i + 1)
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(if is_current {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_current {
                            theme::c(p.text_primary)
                        } else {
                            theme::c(p.text_muted)
                        })
                        .child(*label),
                ),
        );
    }

    let body = match step {
        0 => {
            let mut theme_grid = div().flex().flex_wrap().gap_2();
            for (idx, &mode) in ThemeMode::ALL.iter().enumerate() {
                let active = draft.theme == mode;
                let sw = theme::palette_for(mode);
                theme_grid = theme_grid.child(
                    div()
                        .id(("onb-theme-card", idx))
                        .px_2()
                        .py(px(6.0))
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
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.onboarding_set_theme(mode, cx)
                        }))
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

            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::c(p.text_primary))
                        .child("Welcome to StateForge"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::c(p.text_secondary))
                        .child("Design hierarchical and parallel statecharts, simulate step-by-step with live scope plots, and generate deterministic C99 or Rust code."),
                )
                .child(
                    div()
                        .pt_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::c(p.text_primary))
                        .child("Choose your theme"),
                )
                .child(theme_grid)
        }
        1 => div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(p.text_primary))
                    .child("Controls & Canvas"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::c(p.text_secondary))
                    .child("Pick a keymap preset — you can customize every shortcut later in Settings."),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        choice_card(
                            "onb-keymap-default",
                            "Default",
                            "Standard editor shortcuts and canvas navigation",
                            draft.keymap == KeymapPreset::Default,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_set_keymap(KeymapPreset::Default, cx)
                        })),
                    )
                    .child(
                        choice_card(
                            "onb-keymap-mathworks",
                            "MathWorks / Stateflow",
                            "Space+drag pan, right-drag duplicate, F5/F10 sim",
                            draft.keymap == KeymapPreset::MathWorks,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_set_keymap(KeymapPreset::MathWorks, cx)
                        })),
                    ),
            )
            .child(toggle_row(
                "onb-snap-grid",
                "Snap to Grid",
                "Align states and junctions cleanly to the canvas grid",
                draft.snap_to_grid,
                p,
                |this, cx| this.onboarding_toggle_snap(cx),
                cx,
            ))
            .child(toggle_row(
                "onb-minimap",
                "Show Minimap",
                "Display a quick-navigation overview in the corner of the canvas",
                draft.show_minimap,
                p,
                |this, cx| this.onboarding_toggle_minimap(cx),
                cx,
            )),
        2 => {
            let mut snap_btns = div().flex().items_center().gap_1();
            for (idx, &(mins, label)) in [(0_u32, "Off"), (5, "5m"), (10, "10m"), (15, "15m")]
                .iter()
                .enumerate()
            {
                snap_btns = snap_btns.child(
                    pill_btn(
                        ("onb-snap-mins", idx),
                        label,
                        draft.auto_snapshot_interval_mins == mins,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.onboarding_set_snapshot_mins(mins, cx)
                    })),
                );
            }

            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::c(p.text_primary))
                        .child("Workspace & Code Generation"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            choice_card(
                                "onb-lang-c99",
                                "C99",
                                "Zero-allocation embedded C99 state machine",
                                draft.default_code_lang == DefaultCodeLang::C99,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.onboarding_set_code_lang(DefaultCodeLang::C99, cx)
                            })),
                        )
                        .child(
                            choice_card(
                                "onb-lang-rust",
                                "Rust",
                                "Type-safe, no_std-friendly Rust state machine",
                                draft.default_code_lang == DefaultCodeLang::Rust,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.onboarding_set_code_lang(DefaultCodeLang::Rust, cx)
                            })),
                        ),
                )
                .child(toggle_row(
                    "onb-autosave",
                    "Autosave & Crash Recovery",
                    "Automatically preserve open tabs and unsaved edits between sessions",
                    draft.autosave_enabled,
                    p,
                    |this, cx| this.onboarding_toggle_autosave(cx),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .p_2()
                        .rounded_md()
                        .bg(theme::c(p.bg_elevated))
                        .border_1()
                        .border_color(theme::c(p.border_subtle))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme::c(p.text_primary))
                                        .child("Periodic Auto-Snapshots"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::c(p.text_secondary))
                                        .child("Set any custom interval later in Settings → Files"),
                                ),
                        )
                        .child(snap_btns),
                )
        }
        _ => div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(p.text_primary))
                    .child("Ready to Build"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::c(p.text_secondary))
                    .child("Choose how you'd like to start. Examples are always available under File → Examples."),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        choice_card(
                            "onb-start-blank",
                            "Blank Chart",
                            "Start with a clean empty workspace",
                            state.start_choice == OnboardingStartChoice::Blank,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_set_start_choice(OnboardingStartChoice::Blank, cx)
                        })),
                    )
                    .child(
                        choice_card(
                            "onb-start-hvac",
                            "HVAC Thermostat",
                            "Explore a hierarchical example with truth tables",
                            state.start_choice == OnboardingStartChoice::Example(0),
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_set_start_choice(OnboardingStartChoice::Example(0), cx)
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        choice_card(
                            "onb-start-trans",
                            "Auto Transmission",
                            "Parallel regions & event broadcasts",
                            state.start_choice == OnboardingStartChoice::Example(1),
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_set_start_choice(OnboardingStartChoice::Example(1), cx)
                        })),
                    )
                    .child(
                        choice_card(
                            "onb-start-bms",
                            "EV BMS Supervisor",
                            "Fault-handling parallel statechart",
                            state.start_choice == OnboardingStartChoice::Example(3),
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.onboarding_set_start_choice(OnboardingStartChoice::Example(3), cx)
                        })),
                    ),
            )
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(theme::c(p.bg_elevated))
                    .border_1()
                    .border_color(theme::c(p.border_subtle))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::c(p.text_primary))
                            .child("Quick tips"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::c(p.text_secondary))
                            .child("• Use the left palette to add States, Parallel regions, Junctions, and Transitions."),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::c(p.text_secondary))
                            .child("• Drag from any state border to draw a transition directly to another state."),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::c(p.text_secondary))
                            .child("• Open multiple charts in tabs (+ New) and browse revisions in File → Version History."),
                    ),
            ),
    };

    let is_last = step + 1 >= ONBOARDING_TOTAL_STEPS;
    let footer = div()
        .pt_3()
        .border_t_1()
        .border_color(theme::c(p.border_subtle))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .id("onb-skip-btn")
                .px_2()
                .py(px(5.0))
                .rounded_md()
                .cursor(CursorStyle::PointingHand)
                .text_xs()
                .text_color(theme::c(p.text_muted))
                .hover(|s| s.text_color(theme::c(p.text_primary)))
                .on_click(cx.listener(|this, _, _, cx| this.onboarding_skip(cx)))
                .child("Skip setup"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .children((step > 0).then(|| {
                    pill_btn("onb-back-btn", "Back", false, p)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.onboarding_set_step(step - 1, cx)
                        }))
                }))
                .child(if is_last {
                    pill_btn("onb-finish-btn", "Get Started", true, p)
                        .on_click(cx.listener(|this, _, _, cx| this.onboarding_finish(cx)))
                } else {
                    pill_btn("onb-next-btn", "Next", true, p)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.onboarding_set_step(step + 1, cx)
                        }))
                }),
        );

    Some(
        div()
            .id("sf-onboarding-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(theme::hsla_alpha(0x000000, 0.55))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.onboarding_skip(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("sf-onboarding-modal")
                    .w(px(560.0))
                    .p_5()
                    .rounded_lg()
                    .bg(theme::c(p.bg_panel))
                    .border_1()
                    .border_color(theme::c(p.border_strong))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .pb_2()
                            .border_b_1()
                            .border_color(theme::c(p.border_subtle))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(progress)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::c(p.text_muted))
                                    .child(format!("{}/{}", step + 1, ONBOARDING_TOTAL_STEPS)),
                            ),
                    )
                    .child(body)
                    .child(footer),
            ),
    )
}
