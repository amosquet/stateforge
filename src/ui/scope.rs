use std::collections::HashSet;

use gpui::{
    Bounds, ContentMask, PathBuilder, Pixels, Point, SharedString, TextRun, canvas, div, fill,
    point, prelude::*, px, size,
};

use crate::model::Chart;
use crate::sim::SimState;
use crate::ui::theme;

pub fn render_scope(
    chart: &Chart,
    sim: &SimState,
    hidden_signals: &HashSet<String>,
    compact: bool,
    on_toggle_signal: impl Fn(String) -> gpui::AnyElement,
    on_export_csv: Option<gpui::AnyElement>,
) -> gpui::Div {
    let p = theme::palette();
    let scope_pal = theme::scope_palette();
    let mut legend = div().flex().flex_wrap().items_center().gap_2().flex_1();
    for (idx, sym) in chart.symbols.iter().enumerate() {
        let color_hex = scope_pal[idx % scope_pal.len()];
        let visible = !hidden_signals.contains(&sym.name);
        let val_str = sim
            .vars
            .get(&sym.name)
            .copied()
            .unwrap_or(sym.initial_value)
            .fmt_short();
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py(px(2.0))
                .rounded_md()
                .bg(if visible {
                    theme::c(p.bg_elevated)
                } else {
                    theme::c(p.bg_input)
                })
                .border_1()
                .border_color(if visible {
                    theme::c(color_hex)
                } else {
                    theme::c(p.border_subtle)
                })
                .child(div().size(px(8.0)).rounded_full().bg(theme::c(color_hex)))
                .child(
                    div()
                        .text_xs()
                        .text_color(if visible {
                            theme::c(p.text_primary)
                        } else {
                            theme::c(p.text_muted)
                        })
                        .child(format!("{}: {}", sym.name, val_str)),
                )
                .child(on_toggle_signal(sym.name.clone())),
        );
    }

    let mut top_bar = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .child(legend);
    if let Some(btn) = on_export_csv {
        top_bar = top_bar.child(btn);
    }

    let samples = sim.signal_history.clone();
    let symbols = chart.symbols.clone();
    let hidden = hidden_signals.clone();

    let plot = canvas(
        move |_, _, _| {},
        move |bounds, _, window, cx| {
            let p = theme::palette();
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(bounds, theme::c(p.bg_input)));
                let pad_l = px(56.0);
                let pad_r = px(12.0);
                let pad_t = px(10.0);
                let pad_b = px(20.0);
                let plot_w = (bounds.size.width - pad_l - pad_r).max(px(20.0));
                let plot_h = (bounds.size.height - pad_t - pad_b).max(px(20.0));
                let x0 = bounds.left() + pad_l;
                let y0 = bounds.top() + pad_t;

                // Horizontal grid lines
                for i in 0..=4 {
                    let frac = i as f32 / 4.0;
                    let gy = y0 + px(theme::px_f(plot_h) * frac);
                    window.paint_quad(fill(
                        Bounds::new(point(x0, gy), size(plot_w, px(1.0))),
                        theme::hsla_alpha(p.border_subtle, 0.5),
                    ));
                }

                if samples.len() < 2 {
                    let style = window.text_style();
                    let msg = SharedString::from("Step or Run simulation to plot signal waveforms");
                    let run = TextRun {
                        len: msg.len(),
                        font: style.font(),
                        color: theme::c(p.text_muted).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = window.text_system().shape_line(msg, px(11.5), &[run], None);
                    let _ = shaped.paint(
                        point(
                            x0 + (plot_w - shaped.width) * 0.5,
                            y0 + plot_h * 0.5 - px(6.0),
                        ),
                        px(16.0),
                        window,
                        cx,
                    );
                    return;
                }

                // Compute global min/max across visible active channels
                let active_names: HashSet<&str> =
                    symbols.iter().map(|s| s.name.as_str()).collect();
                let mut g_min = f64::INFINITY;
                let mut g_max = f64::NEG_INFINITY;
                for s in &samples {
                    for (name, v) in &s.values {
                        if active_names.contains(name.as_str()) && !hidden.contains(name) {
                            g_min = g_min.min(*v);
                            g_max = g_max.max(*v);
                        }
                    }
                }
                if !g_min.is_finite() || !g_max.is_finite() {
                    g_min = 0.0;
                    g_max = 1.0;
                }
                if (g_max - g_min).abs() < 1e-6 {
                    g_min -= 1.0;
                    g_max += 1.0;
                } else {
                    let margin = (g_max - g_min) * 0.08;
                    g_min -= margin;
                    g_max += margin;
                }

                // Y-axis labels
                let style = window.text_style();
                for (frac, val) in [(0.0, g_max), (0.5, (g_min + g_max) * 0.5), (1.0, g_min)] {
                    let lbl = SharedString::from(format!("{:.1}", val));
                    let run = TextRun {
                        len: lbl.len(),
                        font: style.font(),
                        color: theme::c(p.text_muted).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = window.text_system().shape_line(lbl, px(10.0), &[run], None);
                    let _ = shaped.paint(
                        point(bounds.left() + px(4.0), y0 + px(theme::px_f(plot_h) * frac - 6.0)),
                        px(12.0),
                        window,
                        cx,
                    );
                }

                // Plot each visible signal
                let scope_pal = theme::scope_palette();
                let n = samples.len();
                for (idx, sym) in symbols.iter().enumerate() {
                    if hidden.contains(&sym.name) {
                        continue;
                    }
                    let color_hex = scope_pal[idx % scope_pal.len()];
                    let mut pb = PathBuilder::stroke(px(1.8));
                    let mut started = false;
                    for (si, sample) in samples.iter().enumerate() {
                        let Some((_, val)) = sample.values.iter().find(|(k, _)| k == &sym.name)
                        else {
                            continue;
                        };
                        let tx = si as f32 / (n - 1).max(1) as f32;
                        let ty = 1.0 - ((*val - g_min) / (g_max - g_min)) as f32;
                        let pt: Point<Pixels> = point(
                            x0 + px(theme::px_f(plot_w) * tx),
                            y0 + px(theme::px_f(plot_h) * ty.clamp(0.0, 1.0)),
                        );
                        if !started {
                            pb.move_to(pt);
                            started = true;
                        } else {
                            pb.line_to(pt);
                        }
                    }
                    if started {
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, theme::c(color_hex));
                        }
                    }
                }

                // X-axis tick span
                let t0 = samples.first().map(|s| s.tick).unwrap_or(0);
                let t1 = samples.last().map(|s| s.tick).unwrap_or(0);
                let x_lbl = SharedString::from(format!("Ticks {} .. {}", t0, t1));
                let run = TextRun {
                    len: x_lbl.len(),
                    font: style.font(),
                    color: theme::c(p.text_muted).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(x_lbl, px(10.0), &[run], None);
                let _ = shaped.paint(
                    point(x0 + plot_w - shaped.width, bounds.bottom() - px(16.0)),
                    px(14.0),
                    window,
                    cx,
                );
            });
        },
    )
    .size_full();

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme::c(p.bg_panel))
        .when(!compact, |d| d.child(top_bar))
        .child(div().flex_1().w_full().min_h(px(80.0)).child(plot))
}
