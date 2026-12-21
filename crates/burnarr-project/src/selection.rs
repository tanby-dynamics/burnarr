//! Which tracks are selected, by the rules of a Windows listbox.

use std::collections::HashSet;

use crate::TrackId;

/// The selected tracks, plus the two rows a listbox remembers: the focused
/// row (the keyboard cursor) and the anchor (where a Shift range starts).
///
/// Methods that need the list's order take it as `order`, the track ids
/// top to bottom.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    selected: HashSet<TrackId>,
    anchor: Option<TrackId>,
    focus: Option<TrackId>,
}

/// Where a keyboard move takes the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Up.
    Previous,
    /// Down.
    Next,
    /// Home.
    First,
    /// End.
    Last,
}

/// What a keyboard move does to the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Plain arrows: select only the newly focused row.
    Select,
    /// Shift: select the range from the anchor to the newly focused row.
    Extend,
    /// Ctrl: move the focus and leave the selection alone.
    FocusOnly,
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_selected(&self, id: TrackId) -> bool {
        self.selected.contains(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// The focused row: where the keyboard acts.
    pub fn focus(&self) -> Option<TrackId> {
        self.focus
    }

    /// The selected ids among `order`, in list order.
    pub fn in_order(&self, order: &[TrackId]) -> Vec<TrackId> {
        order
            .iter()
            .copied()
            .filter(|id| self.is_selected(*id))
            .collect()
    }

    /// Selects exactly `ids`, focusing (and anchoring at) the first.
    pub fn set(&mut self, ids: Vec<TrackId>) {
        self.anchor = ids.first().copied();
        self.focus = self.anchor;
        self.selected = ids.into_iter().collect();
    }

    /// A plain click: select only this row.
    pub fn click(&mut self, id: TrackId) {
        self.set(vec![id]);
    }

    /// Ctrl+click: toggle this row, keeping the others.
    pub fn toggle(&mut self, id: TrackId) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        self.anchor = Some(id);
        self.focus = Some(id);
    }

    /// Ctrl+Space: toggle the focused row.
    pub fn toggle_focused(&mut self) {
        if let Some(id) = self.focus {
            self.toggle(id);
        }
    }

    /// Shift+click: select the range from the anchor to this row, replacing
    /// the selection. Without an anchor it is a plain click.
    pub fn extend_to(&mut self, order: &[TrackId], id: TrackId) {
        let anchor = self.anchor.and_then(|a| order.iter().position(|&x| x == a));
        let (Some(anchor), Some(to)) = (anchor, order.iter().position(|&x| x == id)) else {
            self.click(id);
            return;
        };
        let range = anchor.min(to)..=anchor.max(to);
        self.selected = order[range].iter().copied().collect();
        self.focus = Some(id);
    }

    /// A row starts being dragged: the selection becomes what the drag
    /// carries. A selected row carries the whole selection, as one block.
    /// An unselected row is selected alone, and so is any row while every
    /// row is selected (as after adding to a new project), since the whole
    /// list moved as one block would land where it was.
    pub fn grab(&mut self, order: &[TrackId], id: TrackId) {
        let every_row = order.iter().all(|id| self.is_selected(*id));
        if !self.is_selected(id) || every_row {
            self.click(id);
        }
    }

    /// Ctrl+A.
    pub fn select_all(&mut self, order: &[TrackId]) {
        self.selected = order.iter().copied().collect();
    }

    /// Up, Down, Home and End, with or without Shift or Ctrl.
    pub fn navigate(&mut self, order: &[TrackId], nav: Nav, mode: Mode) {
        let Some(last) = order.len().checked_sub(1) else {
            return;
        };
        let current = self.focus.and_then(|f| order.iter().position(|&x| x == f));
        let to = match (nav, current) {
            (Nav::First, _) | (Nav::Next, None) => 0,
            (Nav::Last, _) | (Nav::Previous, None) => last,
            (Nav::Previous, Some(ix)) => ix.saturating_sub(1),
            (Nav::Next, Some(ix)) => (ix + 1).min(last),
        };
        let id = order[to];
        match mode {
            Mode::Select => self.click(id),
            Mode::Extend => self.extend_to(order, id),
            Mode::FocusOnly => self.focus = Some(id),
        }
    }

    /// After a remove: selects the row now at `first_removed` (the one that
    /// took the first removed row's place), or the new last row, or nothing
    /// if the list is empty.
    pub fn select_after_remove(&mut self, order: &[TrackId], first_removed: usize) {
        match order.get(first_removed).or(order.last()) {
            Some(&id) => self.click(id),
            None => *self = Self::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ids 0..n stand in for a track list's order.
    fn list(n: u64) -> Vec<TrackId> {
        (0..n).map(TrackId).collect()
    }

    fn picked(selection: &Selection, order: &[TrackId]) -> Vec<u64> {
        selection
            .in_order(order)
            .iter()
            .map(|id| id.get())
            .collect()
    }

    #[test]
    fn grabbing_a_selected_row_keeps_the_selection_to_drag_as_one_block() {
        let order = list(5);
        let mut s = Selection::new();
        s.set(vec![order[1], order[3]]);
        s.grab(&order, order[3]);
        assert_eq!(picked(&s, &order), [1, 3]);
    }

    #[test]
    fn grabbing_an_unselected_row_selects_only_it() {
        let order = list(5);
        let mut s = Selection::new();
        s.set(vec![order[1], order[3]]);
        s.grab(&order, order[2]);
        assert_eq!(picked(&s, &order), [2]);
    }

    #[test]
    fn grabbing_any_row_while_every_row_is_selected_selects_only_it() {
        let order = list(3);
        let mut s = Selection::new();
        s.set(order.clone());
        s.grab(&order, order[2]);
        assert_eq!(picked(&s, &order), [2]);
        assert_eq!(s.focus(), Some(order[2]));

        let one = list(1);
        s.set(one.clone());
        s.grab(&one, one[0]);
        assert_eq!(picked(&s, &one), [0]);
    }

    #[test]
    fn a_click_selects_only_that_row() {
        let order = list(5);
        let mut s = Selection::new();
        s.set(vec![order[0], order[1]]);
        s.click(order[3]);
        assert_eq!(picked(&s, &order), [3]);
        assert_eq!(s.focus(), Some(order[3]));
    }

    #[test]
    fn ctrl_click_toggles_one_row_and_keeps_the_rest() {
        let order = list(5);
        let mut s = Selection::new();
        s.click(order[1]);
        s.toggle(order[3]);
        assert_eq!(picked(&s, &order), [1, 3]);
        s.toggle(order[1]);
        assert_eq!(picked(&s, &order), [3]);
        assert_eq!(s.focus(), Some(order[1]));
    }

    #[test]
    fn shift_click_selects_the_range_from_the_last_plain_or_ctrl_click() {
        let order = list(8);
        let mut s = Selection::new();
        s.click(order[5]);
        s.extend_to(&order, order[2]);
        assert_eq!(picked(&s, &order), [2, 3, 4, 5]);
        // The anchor stays put: a second shift-click replaces the range.
        s.extend_to(&order, order[6]);
        assert_eq!(picked(&s, &order), [5, 6]);
        s.toggle(order[0]);
        s.extend_to(&order, order[2]);
        assert_eq!(picked(&s, &order), [0, 1, 2]);
    }

    #[test]
    fn shift_click_with_nothing_clicked_yet_acts_as_a_click() {
        let order = list(4);
        let mut s = Selection::new();
        s.extend_to(&order, order[2]);
        assert_eq!(picked(&s, &order), [2]);
    }

    #[test]
    fn select_all_takes_every_row() {
        let order = list(4);
        let mut s = Selection::new();
        s.select_all(&order);
        assert_eq!(picked(&s, &order), [0, 1, 2, 3]);
    }

    #[test]
    fn arrows_move_the_selection_and_stop_at_the_ends() {
        let order = list(3);
        let mut s = Selection::new();
        s.navigate(&order, Nav::Next, Mode::Select);
        assert_eq!(
            picked(&s, &order),
            [0],
            "Down with no focus starts at the top"
        );
        s.navigate(&order, Nav::Next, Mode::Select);
        s.navigate(&order, Nav::Next, Mode::Select);
        s.navigate(&order, Nav::Next, Mode::Select);
        assert_eq!(picked(&s, &order), [2]);
        s.navigate(&order, Nav::Previous, Mode::Select);
        assert_eq!(picked(&s, &order), [1]);
        s.navigate(&order, Nav::First, Mode::Select);
        assert_eq!(picked(&s, &order), [0]);
        s.navigate(&order, Nav::Previous, Mode::Select);
        assert_eq!(picked(&s, &order), [0]);
        s.navigate(&order, Nav::Last, Mode::Select);
        assert_eq!(picked(&s, &order), [2]);
        assert_eq!(s.focus(), Some(order[2]));
    }

    #[test]
    fn up_with_no_focus_starts_at_the_bottom() {
        let order = list(3);
        let mut s = Selection::new();
        s.navigate(&order, Nav::Previous, Mode::Select);
        assert_eq!(picked(&s, &order), [2]);
    }

    #[test]
    fn shift_arrows_extend_from_the_anchor() {
        let order = list(6);
        let mut s = Selection::new();
        s.click(order[2]);
        s.navigate(&order, Nav::Next, Mode::Extend);
        s.navigate(&order, Nav::Next, Mode::Extend);
        assert_eq!(picked(&s, &order), [2, 3, 4]);
        s.navigate(&order, Nav::Previous, Mode::Extend);
        s.navigate(&order, Nav::Previous, Mode::Extend);
        s.navigate(&order, Nav::Previous, Mode::Extend);
        assert_eq!(picked(&s, &order), [1, 2]);
    }

    #[test]
    fn ctrl_arrows_move_focus_only_and_ctrl_space_toggles_the_focused_row() {
        let order = list(5);
        let mut s = Selection::new();
        s.click(order[0]);
        s.navigate(&order, Nav::Next, Mode::FocusOnly);
        s.navigate(&order, Nav::Next, Mode::FocusOnly);
        assert_eq!(picked(&s, &order), [0]);
        assert_eq!(s.focus(), Some(order[2]));
        s.toggle_focused();
        assert_eq!(picked(&s, &order), [0, 2]);
        s.toggle_focused();
        assert_eq!(picked(&s, &order), [0]);
    }

    #[test]
    fn navigating_an_empty_list_does_nothing() {
        let mut s = Selection::new();
        s.navigate(&[], Nav::Next, Mode::Select);
        s.toggle_focused();
        assert!(s.is_empty());
        assert_eq!(s.focus(), None);
    }

    #[test]
    fn set_selects_the_given_rows_and_focuses_the_first() {
        let order = list(5);
        let mut s = Selection::new();
        s.click(order[0]);
        s.set(vec![order[3], order[4]]);
        assert_eq!(picked(&s, &order), [3, 4]);
        assert_eq!(s.focus(), Some(order[3]));
        s.navigate(&order, Nav::Previous, Mode::Extend);
        assert_eq!(picked(&s, &order), [2, 3]);
    }

    #[test]
    fn after_a_remove_the_row_in_the_first_removed_rows_place_is_selected() {
        // Rows 1 and 3 of 0..5 were removed; 2 took row 1's place.
        let order = vec![TrackId(0), TrackId(2), TrackId(4)];
        let mut s = Selection::new();
        s.select_after_remove(&order, 1);
        assert_eq!(picked(&s, &order), [2]);
        assert_eq!(s.focus(), Some(TrackId(2)));
    }

    #[test]
    fn after_removing_the_last_rows_the_new_last_row_is_selected() {
        let order = vec![TrackId(0), TrackId(1)];
        let mut s = Selection::new();
        s.select_after_remove(&order, 2);
        assert_eq!(picked(&s, &order), [1]);
    }

    #[test]
    fn after_removing_every_row_nothing_is_selected() {
        let mut s = Selection::new();
        s.click(TrackId(0));
        s.select_after_remove(&[], 0);
        assert!(s.is_empty());
        assert_eq!(s.focus(), None);
    }
}
