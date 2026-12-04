use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels,
    Point, ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window,
    actions, div, fill, point, prelude::*, px, relative, rgba, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::ui::theme;

actions!(
    sf_text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Enter,
    ]
);

pub fn register_text_input_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("SfTextInput")),
        KeyBinding::new("delete", Delete, Some("SfTextInput")),
        KeyBinding::new("left", Left, Some("SfTextInput")),
        KeyBinding::new("right", Right, Some("SfTextInput")),
        KeyBinding::new("up", Up, Some("SfTextInput")),
        KeyBinding::new("down", Down, Some("SfTextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("SfTextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("SfTextInput")),
        KeyBinding::new("cmd-a", SelectAll, Some("SfTextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("SfTextInput")),
        KeyBinding::new("home", Home, Some("SfTextInput")),
        KeyBinding::new("end", End, Some("SfTextInput")),
        KeyBinding::new("cmd-v", Paste, Some("SfTextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("SfTextInput")),
        KeyBinding::new("cmd-x", Cut, Some("SfTextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("SfTextInput")),
        KeyBinding::new("cmd-c", Copy, Some("SfTextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("SfTextInput")),
        KeyBinding::new("enter", Enter, Some("SfTextInput")),
    ]);
}

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submitted,
}

pub struct TextInput {
    pub focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    multiline: bool,
    monospace: bool,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_lines: Vec<ShapedLine>,
    last_line_ranges: Vec<Range<usize>>,
    last_bounds: Option<Bounds<Pixels>>,
    line_height: Pixels,
    is_selecting: bool,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn floor_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn utf16_offset_to_utf8(s: &str, utf16_off: usize) -> usize {
    let mut utf8_offset = 0;
    let mut utf16_count = 0;
    for ch in s.chars() {
        if utf16_count >= utf16_off {
            break;
        }
        utf16_count += ch.len_utf16();
        utf8_offset += ch.len_utf8();
    }
    utf8_offset
}

impl TextInput {
    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        multiline: bool,
        monospace: bool,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            multiline,
            monospace,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_lines: Vec::new(),
            last_line_ranges: Vec::new(),
            last_bounds: None,
            line_height: px(18.0),
            is_selecting: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text_silent(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let s = text.into();
        if self.content == s {
            return;
        }
        self.content = s;
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_lines.clear();
        self.last_line_ranges.clear();
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let clamped = floor_char_boundary(&self.content, offset);
        self.selected_range = clamped..clamped;
        self.selection_reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = floor_char_boundary(&self.content, offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(bounds) = self.last_bounds else {
            return 0;
        };
        if self.last_lines.is_empty() {
            return 0;
        }
        let rel_y = (position.y - bounds.top()).max(px(0.0));
        let line_idx = ((theme::px_f(rel_y) / theme::px_f(self.line_height)).floor() as usize)
            .min(self.last_lines.len().saturating_sub(1));
        let line = &self.last_lines[line_idx];
        let range = &self.last_line_ranges[line_idx];
        let rel_x = position.x - bounds.left();
        let in_line_idx = line.closest_index_for_x(rel_x);
        (range.start + in_line_idx).min(self.content.len())
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline || self.last_lines.is_empty() || self.last_line_ranges.is_empty() {
            return;
        }
        let cur = self.cursor_offset();
        let line_idx = self
            .last_line_ranges
            .iter()
            .position(|r| cur >= r.start && cur <= r.end)
            .unwrap_or(0)
            .min(self.last_lines.len().saturating_sub(1));
        if line_idx > 0 {
            let target_idx = line_idx - 1;
            let cur_x = self.last_lines[line_idx]
                .x_for_index(cur.saturating_sub(self.last_line_ranges[line_idx].start));
            let in_target = self.last_lines[target_idx].closest_index_for_x(cur_x);
            let target = floor_char_boundary(
                &self.content,
                self.last_line_ranges[target_idx].start + in_target,
            );
            self.move_to(target, cx);
        } else {
            self.move_to(0, cx);
        }
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline || self.last_lines.is_empty() || self.last_line_ranges.is_empty() {
            return;
        }
        let cur = self.cursor_offset();
        let line_idx = self
            .last_line_ranges
            .iter()
            .position(|r| cur >= r.start && cur <= r.end)
            .unwrap_or(0)
            .min(self.last_lines.len().saturating_sub(1));
        if line_idx + 1 < self.last_line_ranges.len().min(self.last_lines.len()) {
            let target_idx = line_idx + 1;
            let cur_x = self.last_lines[line_idx]
                .x_for_index(cur.saturating_sub(self.last_line_ranges[line_idx].start));
            let in_target = self.last_lines[target_idx].closest_index_for_x(cur_x);
            let target = floor_char_boundary(
                &self.content,
                self.last_line_ranges[target_idx].start + in_target,
            );
            self.move_to(target, cx);
        } else {
            self.move_to(self.content.len(), cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            cx.emit(TextInputEvent::Submitted);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            let clean = if self.multiline {
                normalized
            } else {
                normalized.replace('\n', " ")
            };
            self.replace_text_in_range(None, &clean, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        self.is_selecting = true;
        let idx = self.index_for_mouse_position(ev.position);
        if ev.modifiers.shift {
            self.select_to(idx, cx);
        } else {
            self.move_to(idx, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let idx = self.index_for_mouse_position(ev.position);
            self.select_to(idx, cx);
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let mut range = self.range_from_utf16(&range_utf16);
        range.start = floor_char_boundary(&self.content, range.start);
        range.end = floor_char_boundary(&self.content, range.end).max(range.start);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        range.start = floor_char_boundary(&self.content, range.start);
        range.end = floor_char_boundary(&self.content, range.end).max(range.start);

        self.content = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        );
        let new_pos = floor_char_boundary(&self.content, range.start + new_text.len());
        self.selected_range = new_pos..new_pos;
        self.selection_reversed = false;
        self.marked_range.take();
        cx.emit(TextInputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        range.start = floor_char_boundary(&self.content, range.start);
        range.end = floor_char_boundary(&self.content, range.end).max(range.start);

        self.content = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        );
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| {
                let s = floor_char_boundary(
                    &self.content,
                    range.start + utf16_offset_to_utf8(new_text, r.start),
                );
                let e = floor_char_boundary(
                    &self.content,
                    range.start + utf16_offset_to_utf8(new_text, r.end),
                )
                .max(s);
                s..e
            })
            .unwrap_or_else(|| {
                let p = floor_char_boundary(&self.content, range.start + new_text.len());
                p..p
            });
        cx.emit(TextInputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.index_for_mouse_position(point)))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    lines: Vec<ShapedLine>,
    line_ranges: Vec<Range<usize>>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    line_height: Pixels,
}

impl IntoElement for TextElement {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let line_count = if input.multiline {
            input.content.split('\n').count().max(3)
        } else {
            1
        };
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(line_count as f32 * 18.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let selected_range = input.selected_range.clone();
        let cursor_idx = input.cursor_offset();
        let marked_range = input.marked_range.clone();
        let placeholder = input.placeholder.clone();
        let mut style = window.text_style();
        if input.monospace {
            style.font_family = crate::ui::theme::MONO_FONT.into();
        }
        let font_size = px(12.5);
        let line_height = px(18.0);

        let p = theme::palette();
        let is_empty = content.is_empty();
        let text_color = if is_empty {
            theme::c(p.text_muted)
        } else {
            theme::c(p.text_primary)
        };

        let mut lines = Vec::new();
        let mut line_ranges = Vec::new();

        if is_empty {
            for part in placeholder.split('\n') {
                let part = part.trim_end_matches('\r');
                let run = TextRun {
                    len: part.len(),
                    font: style.font(),
                    color: text_color.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let runs = if part.is_empty() { vec![] } else { vec![run] };
                lines.push(window.text_system().shape_line(
                    SharedString::from(part.to_string()),
                    font_size,
                    &runs,
                    None,
                ));
            }
            line_ranges.push(0..0);
        } else {
            let mut offset = 0usize;
            for part in content.split('\n') {
                let start = offset;
                let end = start + part.len();
                line_ranges.push(start..end);
                offset = end + 1;

                let display_part = part.replace('\r', "");
                let run = TextRun {
                    len: display_part.len(),
                    font: style.font(),
                    color: text_color.into(),
                    background_color: None,
                    underline: if marked_range.as_ref().is_some_and(|mr| mr.start < end && mr.end > start) {
                        Some(UnderlineStyle {
                            color: Some(theme::c(p.accent_blue).into()),
                            thickness: px(1.0),
                            wavy: false,
                        })
                    } else {
                        None
                    },
                    strikethrough: None,
                };
                let runs = if display_part.is_empty() { vec![] } else { vec![run] };
                lines.push(window.text_system().shape_line(
                    SharedString::from(display_part),
                    font_size,
                    &runs,
                    None,
                ));
            }
        }

        let mut selections = Vec::new();
        let mut cursor = None;

        if selected_range.is_empty() {
            for (i, r) in line_ranges.iter().enumerate() {
                if cursor_idx >= r.start && cursor_idx <= r.end {
                    let local_idx = cursor_idx - r.start;
                    let x = lines[i].x_for_index(local_idx);
                    let y = bounds.top() + px(i as f32 * theme::px_f(line_height));
                    cursor = Some(fill(
                        Bounds::new(point(bounds.left() + x, y), size(px(1.5), line_height)),
                        theme::c(p.accent_blue),
                    ));
                    break;
                }
            }
        } else {
            for (i, r) in line_ranges.iter().enumerate() {
                let s = selected_range.start.max(r.start);
                let e = selected_range.end.min(r.end);
                if s < e {
                    let x0 = lines[i].x_for_index(s - r.start);
                    let x1 = lines[i].x_for_index(e - r.start);
                    let y = bounds.top() + px(i as f32 * theme::px_f(line_height));
                    selections.push(fill(
                        Bounds::from_corners(
                            point(bounds.left() + x0, y),
                            point(bounds.left() + x1, y + line_height),
                        ),
                        rgba(0x38bdf844),
                    ));
                }
            }
        }

        PrepaintState {
            lines,
            line_ranges,
            selections,
            cursor,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, multiline, cursor_idx) = {
            let input = self.input.read(cx);
            (
                input.focus_handle.clone(),
                input.multiline,
                input.cursor_offset(),
            )
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let scroll_x = if !multiline {
            if let (Some(line), Some(range)) = (prepaint.lines.first(), prepaint.line_ranges.first())
            {
                if cursor_idx >= range.start && cursor_idx <= range.end {
                    let cursor_x = line.x_for_index(cursor_idx - range.start);
                    let max_w = (bounds.size.width - px(4.0)).max(px(0.0));
                    if cursor_x > max_w {
                        cursor_x - max_w
                    } else {
                        px(0.0)
                    }
                } else {
                    px(0.0)
                }
            } else {
                px(0.0)
            }
        } else {
            px(0.0)
        };

        let lh = prepaint.line_height;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for mut sel in prepaint.selections.drain(..) {
                sel.bounds.origin.x -= scroll_x;
                window.paint_quad(sel);
            }
            for (i, line) in prepaint.lines.iter().enumerate() {
                let origin = point(
                    bounds.left() - scroll_x,
                    bounds.top() + px(i as f32 * theme::px_f(lh)),
                );
                let _ = line.paint(origin, lh, window, cx);
            }
            if focus_handle.is_focused(window) {
                if let Some(mut cursor) = prepaint.cursor.take() {
                    cursor.bounds.origin.x -= scroll_x;
                    window.paint_quad(cursor);
                }
            }
        });
        let lines = std::mem::take(&mut prepaint.lines);
        let ranges = std::mem::take(&mut prepaint.line_ranges);
        self.input.update(cx, |input, _| {
            input.last_lines = lines;
            input.last_line_ranges = ranges;
            input.last_bounds = Some(bounds);
            input.line_height = lh;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let p = theme::palette();
        div()
            .key_context("SfTextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::enter))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(theme::c(p.bg_input))
            .border_1()
            .border_color(if focused {
                theme::c(p.accent_blue)
            } else {
                theme::c(p.border_subtle)
            })
            .child(TextElement { input: cx.entity() })
    }
}
