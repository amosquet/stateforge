use gpui::{ClipboardItem, Context, div, prelude::*, px};

use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLang {
    C99,
    Rust,
}

pub fn render_codegen_view<V: 'static>(
    code: &str,
    lang: CodeLang,
    status_msg: Option<&str>,
    cx: &mut Context<V>,
    on_set_lang: impl Fn(&mut V, CodeLang, &mut Context<V>) + Copy + 'static,
    on_copy: impl Fn(&mut V, &mut Context<V>) + Copy + 'static,
    on_export: impl Fn(&mut V, CodeLang, &mut Context<V>) + Copy + 'static,
) -> gpui::Div {
    let p = theme::palette();
    let code_for_copy = code.to_string();

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .px_4()
        .py_2()
        .border_b_1()
        .border_color(theme::c(p.border_subtle))
        .bg(theme::c(p.bg_panel))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::c(p.text_primary))
                        .child("Embedded Code Generation"),
                )
                .child(
                    div()
                        .id("lang-c99")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .bg(if lang == CodeLang::C99 {
                            theme::c(p.accent_blue)
                        } else {
                            theme::c(p.bg_elevated)
                        })
                        .text_color(if lang == CodeLang::C99 {
                            theme::c(p.bg_app)
                        } else {
                            theme::c(p.text_primary)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| on_set_lang(this, CodeLang::C99, cx)))
                        .child("C99"),
                )
                .child(
                    div()
                        .id("lang-rust")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .bg(if lang == CodeLang::Rust {
                            theme::c(p.accent_blue)
                        } else {
                            theme::c(p.bg_elevated)
                        })
                        .text_color(if lang == CodeLang::Rust {
                            theme::c(p.bg_app)
                        } else {
                            theme::c(p.text_primary)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| on_set_lang(this, CodeLang::Rust, cx)))
                        .child("Rust"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when_some(status_msg, |d, msg| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme::c(p.accent_success))
                            .child(msg.to_string()),
                    )
                })
                .child(
                    div()
                        .id("btn-copy-code")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .bg(theme::c(p.bg_elevated))
                        .border_1()
                        .border_color(theme::c(p.border_subtle))
                        .text_color(theme::c(p.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code_for_copy.clone()));
                            on_copy(this, cx);
                        }))
                        .child("Copy Code"),
                )
                .child(
                    div()
                        .id("btn-export-code")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .text_xs()
                        .cursor_pointer()
                        .bg(theme::c(p.accent_active))
                        .text_color(theme::c(p.bg_app))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .on_click(cx.listener(move |this, _, _, cx| on_export(this, lang, cx)))
                        .child("Export File"),
                ),
        );

    let mut lines_col = div()
        .id("codegen-scroll")
        .flex_1()
        .overflow_y_scroll()
        .overflow_x_scroll()
        .p_3()
        .bg(theme::c(p.bg_input))
        .font_family(theme::MONO_FONT)
        .text_xs();

    for (idx, line) in code.lines().enumerate() {
        lines_col = lines_col.child(
            div()
                .flex()
                .gap_3()
                .py(px(1.0))
                .child(
                    div()
                        .w(px(36.0))
                        .text_right()
                        .text_color(theme::c(p.text_muted))
                        .child(format!("{:>3}", idx + 1)),
                )
                .child(
                    div()
                        .text_color(theme::c(p.text_primary))
                        .child(line.to_string()),
                ),
        );
    }

    div().flex().flex_col().size_full().child(header).child(lines_col)
}
