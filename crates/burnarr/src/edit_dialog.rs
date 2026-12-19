//! What the dialogs that edit the project share (Project properties, Track
//! details): text fields that show why their text can't be used, and Cancel
//! and Apply over the modal.

use burnarr_project::TypedTextError;
use burnarr_ui::{Button, Dialog, Field, ModalOverlay, Submit, TextInput, TextInputEvent};
use gpui::{
    App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, SharedString, Subscription,
    Window, div, prelude::*,
};

/// A dialog that edits a copy of something in text fields, and changes
/// nothing until Apply.
pub trait EditDialog: Sized + 'static {
    /// Each text field, with its error while that shows.
    fn fields(&self, cx: &App) -> [(&TextField, Option<TypedTextError>); 2];

    /// Apply and Enter: applies, unless a field is in error, which then
    /// shows.
    fn apply(&mut self, cx: &mut Context<Self>);

    /// Cancel and Escape: nothing changes.
    fn cancel(&mut self, cx: &mut Context<Self>);

    /// Redraws the fields and their errors after a text, or whether its
    /// error may show, changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        for (field, error) in self.fields(cx) {
            field
                .input
                .update(cx, |input, cx| input.set_invalid(error.is_some(), cx));
        }
        cx.notify();
    }
}

/// A labelled text input, and whether its error may show: once the user has
/// left the field or tried to apply, never while they're typing for the
/// first time.
pub struct TextField {
    label: &'static str,
    selector: &'static str,
    input: Entity<TextInput>,
    show_error: bool,
    /// Keep the error up to date.
    _subscriptions: [Subscription; 2],
}

impl TextField {
    /// A field holding `text`. `selector` names its input for tests, and
    /// with "-error" or "-hint" after it, what shows under that. `find`
    /// finds the field in its dialog.
    pub fn new<D: EditDialog>(
        text: &str,
        label: &'static str,
        selector: &'static str,
        find: fn(&mut D) -> &mut TextField,
        window: &mut Window,
        cx: &mut Context<D>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextInput::new(text, cx)
                .aria_label(label)
                .selector(selector)
        });
        let changed = cx.subscribe(&input, |this, _, _: &TextInputEvent, cx| this.refresh(cx));
        // GPUI says focus moved while drawing a frame, too late to redraw
        // that one, so the error shows from the next.
        let left = cx.on_blur(&input.focus_handle(cx), window, move |_, window, cx| {
            cx.defer_in(window, move |this, _, cx| {
                find(this).show_error();
                this.refresh(cx);
            });
        });
        Self {
            label,
            selector,
            input,
            show_error: false,
            _subscriptions: [changed, left],
        }
    }

    pub fn text<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).text()
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }

    pub fn set_placeholder(&self, placeholder: &str, cx: &mut App) {
        self.input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
    }

    /// Lets the field's error show from now on.
    pub fn show_error(&mut self) {
        self.show_error = true;
    }

    /// The error in what the field's text `parsed` to, while it shows.
    pub fn shown_error<T>(&self, parsed: Result<T, TypedTextError>) -> Option<TypedTextError> {
        parsed.err().filter(|_| self.show_error)
    }

    /// The field as drawn, with `error` under it.
    pub fn field(&self, error: Option<TypedTextError>) -> Field {
        Field::new(self.label, self.input.clone())
            .error(error.map(|error| error.to_string()))
            .error_selector(format!("{}-error", self.selector))
            .hint_selector(format!("{}-hint", self.selector))
    }
}

/// An edit dialog's Cancel and Apply.
pub struct ApplyFooter {
    /// Names the dialog and, with "-cancel" and "-apply" after it, the
    /// buttons.
    id: &'static str,
    cancel_focus: FocusHandle,
    apply_focus: FocusHandle,
}

impl ApplyFooter {
    pub fn new(id: &'static str, cx: &mut App) -> Self {
        Self {
            id,
            cancel_focus: cx.focus_handle(),
            apply_focus: cx.focus_handle(),
        }
    }

    /// `dialog` with Cancel and Apply, in a modal over the window. Tab goes
    /// through `focus_order`, then Cancel, then Apply unless it's off.
    pub fn modal<D: EditDialog>(
        &self,
        dialog: Dialog,
        mut focus_order: Vec<FocusHandle>,
        apply_off: bool,
        cx: &mut Context<D>,
    ) -> Div {
        let id = self.id;
        focus_order.push(self.cancel_focus.clone());
        if !apply_off {
            focus_order.push(self.apply_focus.clone());
        }
        let cancel = Button::secondary(SharedString::from(format!("{id}-cancel")), "Cancel")
            .focus(&self.cancel_focus)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.cancel(cx);
                cx.stop_propagation();
            }));
        let apply = Button::primary(SharedString::from(format!("{id}-apply")), "Apply")
            .focus(&self.apply_focus)
            .disabled(apply_off)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.apply(cx);
                cx.stop_propagation();
            }));
        let dialog = dialog
            .action(
                div()
                    .debug_selector(move || format!("{id}-cancel"))
                    .child(cancel),
            )
            .action(
                div().debug_selector(move || format!("{id}-apply")).child(
                    div()
                        .when(apply_off, |el| {
                            el.debug_selector(move || format!("{id}-apply-off"))
                        })
                        .child(apply),
                ),
            );
        let view = cx.entity().downgrade();
        div()
            .debug_selector(move || format!("{id}-dialog"))
            .absolute()
            .inset_0()
            // Enter in a field.
            .on_action(cx.listener(|this, _: &Submit, _, cx| this.apply(cx)))
            .child(
                ModalOverlay::new(id)
                    .focus_order(focus_order)
                    .on_dismiss(move |_, cx| {
                        view.update(cx, |this, cx| this.cancel(cx)).ok();
                    })
                    .child(dialog),
            )
    }
}
