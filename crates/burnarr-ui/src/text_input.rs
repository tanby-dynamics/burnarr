use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    KeyBindingContextPredicate, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, Rgba, ShapedLine, SharedString, Style, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative,
    size,
};

use crate::focus_visible::focus_ring;
use crate::tokens::{color, radius, size as sizes, space, typography};

actions!(
    burnarr_text_input,
    [
        /// Backspace: deletes the selection, or the character before the
        /// caret.
        Backspace,
        /// Delete: deletes the selection, or the character after the caret.
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        Home,
        End,
        SelectToHome,
        SelectToEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        /// Enter in a [`TextInput`]: the input leaves it to the dialog it
        /// sits in, which handles it as its primary action.
        Submit,
    ]
);

/// The key context a [`TextInput`] sets. Its keys are bound here only.
pub const TEXT_INPUT_CONTEXT: &str = "TextInput";

/// The editing keys of a [`TextInput`]. [`crate::init`] calls this. Ctrl
/// is Cmd on macOS.
pub fn bind_text_input_keys(cx: &mut App) {
    let context = Some(TEXT_INPUT_CONTEXT);
    let secondary = |keys: &str, action: Box<dyn gpui::Action>, cx: &App| {
        let predicate = Rc::new(
            KeyBindingContextPredicate::parse(TEXT_INPUT_CONTEXT).expect("a valid context"),
        );
        KeyBinding::load(keys, action, Some(predicate), false, None, cx).expect("a valid shortcut")
    };
    let bindings = [
        KeyBinding::new("backspace", Backspace, context),
        // Shift is often still down from typing a capital.
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectToHome, context),
        KeyBinding::new("shift-end", SelectToEnd, context),
        KeyBinding::new("enter", Submit, context),
        secondary("secondary-a", Box::new(SelectAll), cx),
        secondary("secondary-c", Box::new(Copy), cx),
        secondary("secondary-x", Box::new(Cut), cx),
        secondary("secondary-v", Box::new(Paste), cx),
    ];
    cx.bind_keys(bindings);
}

/// What a [`TextInput`] tells its owner.
pub enum TextInputEvent {
    /// The text changed.
    Changed,
}

/// `.input`: a one-line text box, 44px tall, with a cyan border while it has
/// focus and a red one while [`TextInput::set_invalid`]. Put it in a
/// [`crate::Field`] for its label and error. Enter dispatches [`Submit`] for
/// the dialog around it to handle. See "Form controls" in
/// `docs/design/components.md`.
pub struct TextInput {
    focus: FocusHandle,
    text: String,
    /// In bytes, always on character boundaries.
    selected: Range<usize>,
    /// The caret is at the start of the selection, not its end.
    reversed: bool,
    /// Text an input method is still composing.
    marked: Option<Range<usize>>,
    invalid: bool,
    selector: Option<SharedString>,
    label: Option<SharedString>,
    /// What shows, dim, while the text is empty.
    placeholder: Option<SharedString>,
    selecting: bool,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
}

impl TextInput {
    /// An input holding `text`, put on one line and all of it selected, so
    /// typing replaces it.
    pub fn new(text: impl AsRef<str>, cx: &mut Context<Self>) -> Self {
        let text = one_line(text.as_ref());
        Self {
            focus: cx.focus_handle(),
            selected: 0..text.len(),
            text,
            reversed: false,
            marked: None,
            invalid: false,
            selector: None,
            label: None,
            placeholder: None,
            selecting: false,
            last_layout: None,
            last_bounds: None,
        }
    }

    /// The accessible name: the field's label.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Names the input for tests (`debug_selector`), and its placeholder,
    /// while that shows: `"{selector}-placeholder: {placeholder}"`.
    pub fn selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.selector = Some(selector.into());
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// `.input::placeholder`: what an empty field stands for, dim, on one
    /// line. It shows only while the text is empty, and is never the text.
    pub fn set_placeholder(&mut self, placeholder: &str, cx: &mut Context<Self>) {
        let placeholder = Some(one_line(placeholder))
            .filter(|text| !text.is_empty())
            .map(SharedString::from);
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            cx.notify();
        }
    }

    /// The placeholder while it shows.
    fn shown_placeholder(&self) -> Option<SharedString> {
        self.placeholder.clone().filter(|_| self.text.is_empty())
    }

    /// Whether the text is in error: a red border (`aria-invalid`).
    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        if self.invalid != invalid {
            self.invalid = invalid;
            cx.notify();
        }
    }

    fn caret(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(ix, _)| ix)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text[offset..]
            .chars()
            .next()
            .map_or(self.text.len(), |c| offset + c.len_utf8())
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify();
    }

    /// Puts `new_text` in place of `range`, leaving the caret after it.
    fn replace(&mut self, range: Range<usize>, new_text: &str, cx: &mut Context<Self>) {
        self.text.replace_range(range.clone(), new_text);
        let caret = range.start + new_text.len();
        self.selected = caret..caret;
        self.reversed = false;
        self.marked = None;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.move_to(self.previous_boundary(self.caret()), cx);
        } else {
            self.move_to(self.selected.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.move_to(self.next_boundary(self.caret()), cx);
        } else {
            self.move_to(self.selected.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.caret()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.caret()), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.text.len(), cx);
    }

    fn select_to_home(&mut self, _: &SelectToHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.text.len(), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let caret = self.caret();
            let previous = self.previous_boundary(caret);
            if previous == caret {
                return;
            }
            self.replace(previous..caret, "", cx);
        } else {
            self.replace(self.selected.clone(), "", cx);
        }
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let caret = self.caret();
            let next = self.next_boundary(caret);
            if next == caret {
                return;
            }
            self.replace(caret..next, "", cx);
        } else {
            self.replace(self.selected.clone(), "", cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            let text = self.text[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            let text = self.text[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.replace(self.selected.clone(), "", cx);
        }
    }

    /// Pastes the clipboard's text on one line: each line break or tab
    /// becomes a space.
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace(self.selected.clone(), &one_line(&text), cx);
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selecting = true;
        window.focus(&self.focus, cx);
        let offset = self.index_for_position(event.position);
        if event.modifiers.shift {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.index_for_position(event.position), cx);
        }
    }

    fn index_for_position(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds, self.last_layout.as_ref()) else {
            return 0;
        };
        if self.text.is_empty() || position.x < bounds.left() {
            return 0;
        }
        line.closest_index_for_x(position.x - bounds.left())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for c in self.text.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += c.len_utf16();
            utf8 += c.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.text[..offset].encode_utf16().count()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

/// `text` as a [`TextInput`] holds it: each line break or tab is a space.
pub fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What the platform's text input (typing, input methods) sees.
impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.replace(range, new_text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), new_text);
        self.marked = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let start = self.offset_to_utf16(range.start);
        let inserted = new_text.encode_utf16().count();
        self.selected = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(start + selected.start.min(inserted)..start + selected.end.min(inserted)),
                )
            })
            .unwrap_or_else(|| {
                let caret = range.start + new_text.len();
                caret..caret
            });
        self.reversed = false;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(range.start), bounds.top()),
            point(bounds.left() + line.x_for_index(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&point)?;
        let line = self.last_layout.as_ref()?;
        Some(self.offset_to_utf16(line.closest_index_for_x(local.x)))
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        // Like a browser's text input, it shows the ring whenever it has
        // focus, however it got it: the caret is where typing goes.
        let ring = focused;
        let border = if self.invalid {
            color::NEON_ERROR
        } else if focused {
            color::NEON_CYAN
        } else {
            color::DENIM_500
        };
        typography::BODY
            .apply(div())
            .when_some(self.selector.clone(), |el, selector| {
                el.debug_selector(move || selector.to_string())
            })
            .id(ElementId::from(&self.focus))
            .role(gpui::Role::TextInput)
            .when_some(self.label.clone(), |el, label| el.aria_label(label))
            .aria_value(SharedString::from(self.text.clone()))
            .when_some(self.placeholder.clone(), |el, text| {
                el.aria_placeholder(text)
            })
            .key_context(TEXT_INPUT_CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(sizes::TARGET_MIN)
            // `.input` padding: 0 12px.
            .px(space::S3)
            .border_1()
            .border_color(border)
            .rounded(radius::MD)
            .bg(color::DENIM_900)
            .text_color(color::TEXT_PRIMARY)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_to_home))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .when_some(
                        self.selector.clone().zip(self.shown_placeholder()),
                        |el, (selector, text)| {
                            el.debug_selector(move || format!("{selector}-placeholder: {text}"))
                        },
                    )
                    .child(TextLine { input: cx.entity() }),
            )
            .when(ring, |el| el.child(focus_ring(radius::MD)))
    }
}

/// The input's one line of text, its selection and its caret.
struct TextLine {
    input: Entity<TextInput>,
}

struct LinePaint {
    line: ShapedLine,
    /// Drawn in place of an empty line. Kept apart from it, so the mouse and
    /// the caret still work on the text.
    placeholder: Option<ShapedLine>,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    /// How far the line is shifted left to keep the caret in view.
    scroll: Pixels,
}

impl Element for TextLine {
    type RequestLayoutState = ();
    type PrepaintState = Option<LinePaint>;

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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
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
        let style = window.text_style();
        let run = TextRun {
            len: input.text.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match &input.marked {
            Some(marked) => [
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: input.text.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(
            SharedString::from(input.text.clone()),
            font_size,
            &runs,
            None,
        );
        let placeholder = input.shown_placeholder().map(|text| {
            let run = TextRun {
                len: text.len(),
                font: style.font(),
                color: color::TEXT_DIM.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(text, font_size, &[run], None)
        });
        // Keep the caret inside the box when the text is wider than it.
        let caret_x = line.x_for_index(input.caret());
        let scroll = (caret_x + px(2.) - bounds.size.width).max(px(0.));
        let x = |index: usize| bounds.left() + line.x_for_index(index) - scroll;
        let (selection, caret) = if input.selected.is_empty() {
            let caret = fill(
                Bounds::new(
                    point(x(input.caret()), bounds.top()),
                    size(px(2.), bounds.size.height),
                ),
                color::NEON_CYAN,
            );
            (None, Some(caret))
        } else {
            let selection = fill(
                Bounds::from_corners(
                    point(x(input.selected.start), bounds.top()),
                    point(x(input.selected.end), bounds.bottom()),
                ),
                Rgba {
                    a: 0.3,
                    ..color::NEON_CYAN
                },
            );
            (Some(selection), None)
        };
        Some(LinePaint {
            line,
            placeholder,
            caret,
            selection,
            scroll,
        })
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
        let Some(paint) = prepaint.take() else {
            return;
        };
        let focus = self.input.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(selection) = paint.selection {
            window.paint_quad(selection);
        }
        let origin = point(bounds.left() - paint.scroll, bounds.top());
        paint
            .placeholder
            .as_ref()
            .unwrap_or(&paint.line)
            .paint(
                origin,
                window.line_height(),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        if focus.is_focused(window)
            && let Some(caret) = paint.caret
        {
            window.paint_quad(caret);
        }
        let shifted = Bounds::new(origin, bounds.size);
        self.input.update(cx, |input, _| {
            input.last_layout = Some(paint.line);
            input.last_bounds = Some(shifted);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    struct Host {
        input: Entity<TextInput>,
    }

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.input.clone())
        }
    }

    /// A window holding one focused input that starts with `text`, and a
    /// count of its Changed events.
    fn input_with<'a>(
        cx: &'a mut TestAppContext,
        text: &str,
    ) -> (
        Entity<TextInput>,
        Rc<Cell<usize>>,
        &'a mut VisualTestContext,
    ) {
        cx.update(bind_text_input_keys);
        let changes = Rc::new(Cell::new(0));
        let text = text.to_owned();
        let counted = changes.clone();
        let (host, cx) = cx.add_window_view(move |_, cx| {
            let input = cx.new(|cx| TextInput::new(text, cx));
            cx.subscribe(&input, move |_, _, _: &TextInputEvent, _| {
                counted.set(counted.get() + 1)
            })
            .detach();
            Host { input }
        });
        let input = host.read_with(cx, |host, _| host.input.clone());
        cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
        cx.run_until_parked();
        (input, changes, cx)
    }

    fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
        input.read_with(cx, |input, _| input.text().to_owned())
    }

    #[gpui::test]
    fn it_starts_with_its_text_selected_so_typing_replaces_it(cx: &mut TestAppContext) {
        let (input, changes, cx) = input_with(cx, "Summer mix");
        cx.simulate_input("Road trip");
        assert_eq!(text(&input, cx), "Road trip");
        assert!(changes.get() > 0, "typing says the text changed");
    }

    #[gpui::test]
    fn the_editing_keys_move_select_and_delete(cx: &mut TestAppContext) {
        let (input, _, cx) = input_with(cx, "");
        cx.simulate_input("abcd");
        cx.simulate_keystrokes("left left backspace");
        assert_eq!(text(&input, cx), "acd");
        cx.simulate_keystrokes("delete");
        assert_eq!(text(&input, cx), "ad");
        cx.simulate_keystrokes("home");
        cx.simulate_input("[");
        cx.simulate_keystrokes("end");
        cx.simulate_input("]");
        assert_eq!(text(&input, cx), "[ad]");
        cx.simulate_keystrokes("shift-left shift-left backspace");
        assert_eq!(text(&input, cx), "[a");
        cx.simulate_keystrokes("shift-home");
        cx.simulate_input("é");
        assert_eq!(text(&input, cx), "é");
        cx.simulate_keystrokes("left right right backspace");
        assert_eq!(text(&input, cx), "", "steps over whole characters");
    }

    #[gpui::test]
    fn backspace_still_deletes_while_shift_is_held(cx: &mut TestAppContext) {
        let (input, _, cx) = input_with(cx, "");
        cx.simulate_input("ABCD");
        cx.simulate_keystrokes("shift-backspace");
        assert_eq!(text(&input, cx), "ABC");
        cx.simulate_keystrokes("shift-left shift-backspace");
        assert_eq!(text(&input, cx), "AB", "deletes the selection");
    }

    #[gpui::test]
    fn select_all_copy_cut_and_paste(cx: &mut TestAppContext) {
        let (input, _, cx) = input_with(cx, "");
        cx.simulate_input("Side A");
        cx.simulate_keystrokes("ctrl-a ctrl-c end");
        cx.simulate_input(" / ");
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(text(&input, cx), "Side A / Side A");
        cx.simulate_keystrokes("ctrl-a ctrl-x");
        assert_eq!(text(&input, cx), "");
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("Side A / Side A".to_owned())
        );
    }

    #[gpui::test]
    fn pasted_line_breaks_and_tabs_become_spaces(cx: &mut TestAppContext) {
        let (input, _, cx) = input_with(cx, "");
        cx.write_to_clipboard(ClipboardItem::new_string("Side\tA\r\nSide B\n".to_owned()));
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(text(&input, cx), "Side A Side B ");
    }

    #[gpui::test]
    fn the_placeholder_shows_only_while_the_input_is_empty_and_is_never_its_text(
        cx: &mut TestAppContext,
    ) {
        let (input, changes, cx) = input_with(cx, "");
        input.update(cx, |input, cx| {
            input.selector = Some("title".into());
            input.set_placeholder("03 denim\nheart.wav", cx);
        });
        let shown = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.debug_bounds("title-placeholder: 03 denim heart.wav")
                .is_some()
        };
        assert!(shown(cx), "on one line");
        assert_eq!(text(&input, cx), "");
        assert_eq!(changes.get(), 0);

        // Nothing in it can be clicked, selected or copied.
        cx.simulate_click(point(px(60.), px(22.)), gpui::Modifiers::none());
        cx.simulate_keystrokes("ctrl-a ctrl-c end");
        assert!(cx.read_from_clipboard().is_none());

        cx.simulate_input("D");
        assert_eq!(text(&input, cx), "D");
        assert!(!shown(cx));
        cx.simulate_keystrokes("backspace");
        assert!(shown(cx), "back once the text is cleared");
    }

    #[gpui::test]
    fn text_it_starts_with_is_put_on_one_line(cx: &mut TestAppContext) {
        let (input, _, cx) = input_with(cx, "Side\tA\r\nSide B");
        assert_eq!(text(&input, cx), "Side A Side B");
    }
}
