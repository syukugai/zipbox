use super::*;

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the running drag was started with the right mouse button.
/// Windows Explorer asks Copy here / Move here after such a drop.
static RIGHT_DRAG: AtomicBool = AtomicBool::new(false);

/// Whether a menu action ran while the context menu was open, and whether
/// Escape closed it.  The popover consumes outside pointer presses and
/// reports them as `closed`; these flags tell a real outside press from a
/// chosen item or Escape.
static CONTEXT_MENU_ACTION: AtomicBool = AtomicBool::new(false);
static CONTEXT_MENU_ESCAPED: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// One cell of the icon views: the icon with the name under it when the
/// buttons are large, beside it when they are small.
/// The model row position of the first cell widget in `widget`'s parent
/// chain, if any.  `wire_row` stores a weak handle to the cell's list
/// item on the cell widget so a pick after a popover closes can find the
/// row under the pointer.
fn row_position_at(widget: &gtk::Widget) -> Option<u32> {
    let mut current = Some(widget.clone());
    while let Some(widget) = current {
        // SAFETY: only `wire_row` stores this key, always with the same
        // `glib::WeakRef<gtk::ListItem>` type, and the pointer stays
        // valid while the widget does.
        if let Some(value) =
            unsafe { widget.data::<gtk4::glib::WeakRef<gtk::ListItem>>("zipbox-row") }
        {
            let weak = unsafe { value.as_ref() };
            if let Some(item) = weak.upgrade() {
                let position = item.position();
                if position != u32::MAX {
                    return Some(position);
                }
            }
        }
        current = widget.parent();
    }
    None
}

/// The right-click menu and the drag of one row.  `target` is the cell
/// widget of the row: the child inside hugs its words, the cell covers
/// the column, and a press beside the words must grab the row too - so
/// the row under the pointer is dragged even before the list has
/// selected it.
pub(super) fn wire_row(item: &gtk::ListItem, target: &gtk::Widget, drag: &RowDrag) {
    // Remember the row behind this cell for click-through after a
    // context menu closes.
    // SAFETY: the key is private to this module and always holds the
    // same weak list-item type.
    unsafe {
        target.set_data("zipbox-row", item.downgrade());
    }
    // Remember the row under the pointer and select it as soon as the
    // right button goes down, like the file managers do.  The menu itself
    // opens on release, after the row is already selected.
    let row = item.clone();
    let hit = drag.hit.clone();
    let selection_for_press = drag.selection.clone();
    let click = gtk::GestureClick::new();
    click.set_button(3);
    click.connect_pressed(move |_, _, _, _| {
        let position = row.position();
        if position == u32::MAX {
            hit.set(None);
            return;
        }
        let Some(entry) = selection_for_press
            .item(position)
            .and_downcast::<FileItem>()
        else {
            hit.set(None);
            return;
        };
        if entry.is_parent() {
            // ".." navigates; it is not an entry the menu acts on.
            hit.set(None);
            selection_for_press.unselect_all();
            return;
        }
        if !selection_for_press.is_selected(position) {
            // A right press on a row outside the selection acts on that
            // row alone; a row already part of a multi-selection keeps
            // the other selected rows.
            selection_for_press.unselect_all();
            selection_for_press.select_item(position, false);
        }
        hit.set(Some(position));
    });
    target.add_controller(click);

    // Left drag copies, and moves when Shift is held at the drop.  A
    // right drag answers the same question when it lands: the drop target
    // then asks Copy here / Move here before anything is written.
    for (button, right_drag) in [(1u32, false), (3u32, true)] {
        let row = item.clone();
        let selection = drag.selection.clone();
        let origin = drag.origin.clone();
        let password = drag.password.clone();
        let engine = drag.engine.clone();
        let source = gtk::DragSource::new();
        source.set_button(button);
        source.set_actions(gtk4::gdk::DragAction::COPY);
        source.connect_prepare(move |source, _, _| {
            RIGHT_DRAG.store(right_drag, Ordering::SeqCst);
            let position = row.position();
            let known = (position != u32::MAX).then_some(position);
            if let Some(position) = known {
                // A drag of one row that is not part of the selection acts
                // on that row.
                if !selection.is_selected(position) {
                    // The row under the pointer becomes the selection: the
                    // rows selected before are not dragged along.
                    selection.unselect_all();
                    selection.select_item(position, false);
                }
            }
            // Real local paths can be moved as well as copied; an entry of
            // an archive is unpacked, so offering a move would be a lie.
            source.set_actions(if origin.borrow().is_some() {
                gtk4::gdk::DragAction::COPY
            } else {
                gtk4::gdk::DragAction::COPY | gtk4::gdk::DragAction::MOVE
            });
            let payload = drag_payload(
                &selection,
                &origin.borrow(),
                known,
                engine.as_ref(),
                &password.borrow(),
            );
            if payload.is_none() {
                // No drag starts (for example the ".." row has nothing to
                // carry), so no drag-end will clear the flag below.
                RIGHT_DRAG.store(false, Ordering::SeqCst);
            }
            payload
        });

        // Without an icon of its own a drag is only a bare cursor: the
        // snapshot GTK falls back on is a tiny unreadable cell.  This one
        // shows what is being dragged - the name, or the number of rows.
        let row = item.clone();
        let selection = drag.selection.clone();
        source.connect_drag_begin(move |_, drag_object| {
            let position = row.position();
            let mut positions: Vec<u32> = Vec::new();
            let bitset = selection.selection();
            if let Some((mut iter, first)) = gtk::BitsetIter::init_first(&bitset) {
                positions.push(first);
                positions.extend(iter.by_ref());
            }
            if positions.is_empty() && position != u32::MAX {
                positions.push(position);
            }
            let mut caption = String::new();
            let mut icon = "text-x-generic-symbolic";
            let mut count = 0usize;
            for position in positions {
                let Some(entry) = selection.item(position).and_downcast::<FileItem>() else {
                    continue;
                };
                if entry.is_parent() {
                    continue;
                }
                count += 1;
                if count == 1 {
                    caption = entry.name();
                    if let Some(name) = crate::file_item::icon_name(&caption, entry.is_dir(), false)
                    {
                        icon = name;
                    }
                }
            }
            if count == 0 {
                return;
            }
            if count > 1 {
                caption = tr_format("%1 item(s)", &[&count.to_string()]);
            }

            let content = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
            content.set_margin_top(4);
            content.set_margin_bottom(4);
            content.set_margin_start(8);
            content.set_margin_end(8);
            let image = gtk::Image::from_icon_name(icon);
            image.set_pixel_size(32);
            let label = gtk::Label::new(Some(&caption));
            content.append(&image);
            content.append(&label);
            gtk::DragIcon::for_drag(drag_object).set_child(Some(&content));
        });

        // The drop target performs copies and moves itself, including a
        // drop into another zipbox window.  Do not delete the source here:
        // GTK asks for that whenever the negotiated action is MOVE, and
        // deleting before the target's background job runs would race it
        // (or race another instance's job of the same program).
        source.connect_drag_end(move |_, _drag, _delete_data| {
            RIGHT_DRAG.store(false, Ordering::SeqCst);
        });

        target.add_controller(source);
    }

    // A folder row is a drop target of its own: dropping a file onto
    // the folder icon in the other panel copies it into that folder,
    // not merely into the folder the panel is showing.
    let drop = gtk::DropTarget::new(
        gtk4::gdk::FileList::static_type(),
        gtk4::gdk::DragAction::COPY | gtk4::gdk::DragAction::MOVE,
    );
    drop.set_types(&[
        gtk::StringList::static_type(),
        gtk4::gdk::FileList::static_type(),
    ]);
    let row = item.clone();
    let side = drag.side;
    let sender = drag.sender.clone();
    drop.connect_drop(move |target, value, _, _| {
        let internal = value.get::<gtk::StringList>().is_ok();
        let Some(items) = dropped_items(value) else {
            return false;
        };
        let onto = row.item().and_downcast::<FileItem>().and_then(|entry| {
            let name = entry.name();
            if entry.is_dir() {
                Some(DropOnto::Folder(name))
            } else if is_archive_name(&name) {
                Some(DropOnto::Archive(PathBuf::from(entry.full_path())))
            } else {
                None
            }
        });
        sender.input(Msg::Dropped {
            side,
            items,
            onto,
            mode: drop_mode(target, internal),
        });
        true
    });
    target.add_controller(drop);
}

/// The action a drop asks for: a right-button drag inside this program
/// asks the user, Shift moves, everything else copies.
fn drop_mode(target: &gtk::DropTarget, internal: bool) -> DropMode {
    if internal && RIGHT_DRAG.load(Ordering::SeqCst) {
        return DropMode::Ask;
    }
    if drop_moves(target) {
        DropMode::Move
    } else {
        DropMode::Copy
    }
}

/// Whether a drop should move rather than copy: Shift is held at the
/// drop.  The move itself is always performed by the drop handler, never
/// by GTK's DELETE request to the source window.
fn drop_moves(target: &gtk::DropTarget) -> bool {
    let held = target
        .current_drop()
        .map(|drop| {
            drop.device()
                .modifier_state()
                .contains(gtk4::gdk::ModifierType::SHIFT_MASK)
        })
        .unwrap_or(false);
    held || shift_held()
}

/// Notes the row under the pointer and wires its cell (see
/// [`wire_row`]).  The cell widget around the child exists only once
/// the list has placed it, which is at the first map.
pub(super) fn remember_row(item: &gtk::ListItem, widget: &impl IsA<gtk::Widget>, drag: &RowDrag) {
    let child = widget.upcast_ref::<gtk::Widget>().clone();
    let wired = std::rc::Rc::new(std::cell::Cell::new(false));
    let item = item.clone();
    let drag = drag.clone();
    child.connect_map(move |child| {
        if wired.get() {
            return;
        }
        // The cell around the child covers the whole column; the child
        // alone is only as wide as its content.
        let target = child.parent().unwrap_or_else(|| child.clone());
        wired.set(true);
        wire_row(&item, &target, &drag);
    });
}

pub(super) fn grid_factory(large: bool, drag: &RowDrag) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let drag = drag.clone();
    factory.connect_setup(move |_, item| {
        let icon_size = if large { 48 } else { 24 };
        let image = gtk::Image::new();
        image.set_pixel_size(icon_size);
        image.set_size_request(icon_size, icon_size);

        // The ".." row is a folder that walks up: the same folder icon
        // with a small upward badge says where it goes.  A Fixed gives
        // the badge one exact corner in both icon sizes; an Overlay let
        // the theme move it around between the large and small grids.
        let badge_size = if large { 18 } else { 12 };
        let badge = gtk::DrawingArea::new();
        badge.add_css_class("parent-badge");
        badge.set_content_width(badge_size);
        badge.set_content_height(badge_size);
        badge.set_size_request(badge_size, badge_size);
        badge.set_halign(gtk::Align::Start);
        badge.set_valign(gtk::Align::Start);
        badge.set_visible(false);
        badge.set_draw_func(move |_, cr, width, height| {
            let w = f64::from(width);
            let h = f64::from(height);
            let cx = w / 2.0;
            let cy = h / 2.0;
            let radius = (w.min(h) / 2.0 - 0.5).max(1.0);
            let ring = if large { 1.6 } else { 1.1 };
            let inner = (radius - ring).max(1.0);
            // Soft drop shadow, a white rim so the badge stays clear of
            // the blue folder, then the accent circle and the white ^.
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.20);
            cr.arc(cx, cy + 0.6, radius, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_source_rgb(0.11, 0.44, 0.85);
            cr.arc(cx, cy, inner, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(if large { 1.9 } else { 1.3 });
            cr.set_line_cap(gtk4::cairo::LineCap::Round);
            cr.set_line_join(gtk4::cairo::LineJoin::Round);
            cr.move_to(cx - inner * 0.42, cy + inner * 0.18);
            cr.line_to(cx, cy - inner * 0.30);
            cr.line_to(cx + inner * 0.42, cy + inner * 0.18);
            let _ = cr.stroke();
        });
        let icon = gtk::Fixed::new();
        icon.set_size_request(icon_size, icon_size);
        // The Fixed is a child of a box that stretches across the whole
        // cell; centre it, otherwise its image stays at the cell's left
        // edge while the label under it is centred.
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon.put(&image, 0.0, 0.0);
        let inset = if large { 1 } else { 0 };
        icon.put(
            &badge,
            f64::from(icon_size - badge_size - inset),
            f64::from(icon_size - badge_size - inset),
        );

        let label = gtk::Label::new(None);
        label.set_ellipsize(pango::EllipsizeMode::End);
        if large {
            label.set_lines(2);
            label.set_wrap(true);
            label.set_xalign(0.5);
        } else {
            // Small icons put the name beside the icon: start it right
            // after the icon instead of centring short names in the
            // fixed-width label.
            label.set_xalign(0.0);
        }
        // The cells of a grid share one size, the largest of them all:
        // a name that asks for more would widen every cell.  A fixed
        // width in characters keeps the grid packed and the names
        // inside their cell, readable instead of cut to "a...".
        label.set_width_chars(if large { 9 } else { 13 });
        label.set_max_width_chars(if large { 9 } else { 13 });

        let inner = gtk::Box::new(
            if large {
                gtk4::Orientation::Vertical
            } else {
                gtk4::Orientation::Horizontal
            },
            if large { 4 } else { 6 },
        );
        if large {
            inner.set_halign(gtk4::Align::Center);
        }
        inner.set_margin_top(6);
        inner.set_margin_bottom(6);
        inner.set_margin_start(6);
        inner.set_margin_end(6);
        inner.append(&icon);
        inner.append(&label);

        // The cell itself has no margins and fills the grid cell, so a
        // drag starts anywhere in the cell and not only on the icon or
        // the name.
        let cell = gtk::Box::new(gtk4::Orientation::Vertical, 0);
        cell.append(&inner);
        cell.add_css_class("file-cell");
        if !large {
            // One row of the small-icon grid: the icon and the name
            // beside it.  The grid fills the panel with as many of
            // these as fit.
            inner.set_valign(gtk4::Align::Center);
        }

        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&cell));
            remember_row(item, &cell, &drag);
        }
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(entry), Some(cell)) = (
            item.item().and_downcast::<FileItem>(),
            item.child().and_downcast::<gtk::Box>(),
        ) else {
            return;
        };
        let Some(inner) = cell.first_child().and_downcast::<gtk::Box>() else {
            return;
        };
        let (Some(icon), Some(label)) = (
            inner.first_child().and_downcast::<gtk::Fixed>(),
            inner.last_child().and_downcast::<gtk::Label>(),
        ) else {
            return;
        };
        let Some(image) = icon.first_child().and_downcast::<gtk::Image>() else {
            return;
        };
        let badge = {
            let children = icon.observe_children();
            (0..children.n_items())
                .filter_map(|index| children.item(index).and_downcast::<gtk::Widget>())
                .find(|widget| widget.has_css_class("parent-badge"))
        };
        image.set_icon_name(crate::file_item::icon_name(
            &entry.name(),
            entry.is_dir(),
            entry.is_parent(),
        ));
        if let Some(badge) = badge {
            badge.set_visible(entry.is_parent());
        }
        label.set_text(&entry.name());
        // A truncated name is still readable on hover.  The grid's
        // pick lands on the cell wrapper, so the wrapper gets the text
        // as well as the label.
        label.set_tooltip_text(Some(&entry.name()));
    });
    factory
}

/// The sort of one column: folders first, then the key, and the name as
/// the tie-breaker of every key - the order 7zFM keeps.
pub(super) fn column_sorter(key: u8) -> gtk::CustomSorter {
    use std::cmp::Ordering;

    gtk::CustomSorter::new(move |a, b| {
        let (Some(a), Some(b)) = (a.downcast_ref::<FileItem>(), b.downcast_ref::<FileItem>())
        else {
            return gtk4::Ordering::Equal;
        };
        if a.is_parent() || b.is_parent() {
            return match (a.is_parent(), b.is_parent()) {
                (true, true) => gtk4::Ordering::Equal,
                (true, false) => gtk4::Ordering::Smaller,
                _ => gtk4::Ordering::Larger,
            };
        }
        let names = || natural_cmp(&a.name().to_lowercase(), &b.name().to_lowercase());
        let order = match (a.is_dir(), b.is_dir()) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => match key {
                0 => names(),
                1 => natural_cmp(&a.extension(), &b.extension()).then_with(names),
                2 => a.modified_raw().cmp(&b.modified_raw()).then_with(names),
                _ => a.size().cmp(&b.size()).then_with(names),
            },
        };
        match order {
            Ordering::Less => gtk4::Ordering::Smaller,
            Ordering::Equal => gtk4::Ordering::Equal,
            Ordering::Greater => gtk4::Ordering::Larger,
        }
    })
}

/// Switches between the list and the icon views.  The list mode shows
/// only the name column; the icon modes swap the factory to change the
/// icon size.
pub(super) fn apply_view_mode(widgets: &PanelWidgets, mode: u8) {
    if widgets.applied_view.get() == mode {
        return;
    }
    widgets.applied_view.set(mode);
    let icons = mode < 2;
    let visible = if icons { "icons" } else { "details" };
    if widgets.stack.visible_child_name().as_deref() != Some(visible) {
        widgets.stack.set_visible_child_name(visible);
    }
    if icons {
        // The factory owns the cell layout; a new one is cheap and keeps
        // the size decision in one place.
        widgets
            .grid
            .set_factory(Some(&grid_factory(mode == 0, &widgets.drag)));
    }
    widgets.name_column.set_visible(true);
    widgets.size_column.set_visible(!icons && mode == 3);
    widgets.extension_column.set_visible(!icons && mode == 3);
    widgets.time_column.set_visible(!icons && mode == 3);
}

/// Applies the sort of the model to the view once.
pub(super) fn apply_sort(widgets: &PanelWidgets, key: u8, ascending: bool) {
    if widgets.applied_sort.get() == (key, ascending) {
        return;
    }
    widgets.applied_sort.set((key, ascending));
    let direction = if ascending {
        gtk::SortType::Ascending
    } else {
        gtk::SortType::Descending
    };
    let column = match key {
        0 => Some(&widgets.name_column),
        1 => Some(&widgets.extension_column),
        2 => Some(&widgets.time_column),
        3 => Some(&widgets.size_column),
        _ => None,
    };
    widgets.view.sort_by_column(column, direction);
}

/// Runs one Edit menu selection command against the list.
pub(super) fn apply_select_op(widgets: &PanelWidgets, op: &SelectOp, focused_extension: &str) {
    let items = widgets.store.n_items();
    let row = |position: u32| widgets.store.item(position).and_downcast::<FileItem>();
    let set = |position: u32, select: bool| {
        if select {
            widgets.selection.select_item(position, false);
        } else {
            widgets.selection.unselect_item(position);
        }
    };

    match op {
        SelectOp::All => {
            widgets.selection.select_all();
        }
        SelectOp::None => {
            widgets.selection.unselect_all();
        }
        SelectOp::Invert => {
            for position in 0..items {
                let selected = widgets.selection.is_selected(position);
                set(position, !selected);
            }
        }
        SelectOp::Mask(pattern, add) => {
            for position in 0..items {
                if let Some(item) = row(position) {
                    if !item.is_parent() && wildcard_match(pattern, &item.name()) {
                        set(position, *add);
                    }
                }
            }
        }
        SelectOp::ByType(add) => {
            for position in 0..items {
                if let Some(item) = row(position) {
                    if !item.is_parent() && item.extension() == focused_extension {
                        set(position, *add);
                    }
                }
            }
        }
    }
}

/// The DOS mask of Select / Deselect: `*` runs, `?` single characters,
/// case-insensitive.  `*.*` is the classic "everything".
pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    fn matches(pattern: &[u8], text: &[u8]) -> bool {
        match pattern.first() {
            None => text.is_empty(),
            Some(b'*') => (0..=text.len()).any(|skip| matches(&pattern[1..], &text[skip..])),
            Some(b'?') => !text.is_empty() && matches(&pattern[1..], &text[1..]),
            Some(first) => {
                !text.is_empty() && *first == text[0] && matches(&pattern[1..], &text[1..])
            }
        }
    }

    if pattern == "*.*" {
        return true;
    }
    matches(
        pattern.to_ascii_lowercase().as_bytes(),
        text.to_ascii_lowercase().as_bytes(),
    )
}

/// Fills one panel: the path bar, the history popover, the list and the
/// four status fields.
pub(super) fn fill_panel(
    panel: &Panel,
    history: &[String],
    widgets: &PanelWidgets,
    show_parent: bool,
) {
    // A drag from this panel carries entries of this archive, unpacked
    // with the password it was opened with.
    *widgets.drag_origin.borrow_mut() = panel.archive.clone();
    *widgets.drag.password.borrow_mut() = panel.password.clone();

    let text = panel.path_text();
    if !widgets.editing.get() && widgets.path_edit.text() != text {
        widgets.writing.set(true);
        widgets.path_edit.set_text(&text);
        widgets.writing.set(false);
    }

    // History, newest first.
    while let Some(row) = widgets.history_list.row_at_index(0) {
        widgets.history_list.remove(&row);
    }
    for entry in history.iter().take(15) {
        let label = gtk::Label::new(Some(entry));
        label.set_xalign(0.0);
        label.set_ellipsize(pango::EllipsizeMode::Middle);
        label.set_margin_top(4);
        label.set_margin_bottom(4);
        label.set_margin_start(8);
        label.set_margin_end(8);
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&label));
        widgets.history_list.append(&row);
    }

    // Rebuild the store only when the rows changed: rebuilding moves the
    // list cursor back to the first row, which would make Enter open the
    // wrong item after every message.
    if widgets.shown.get() != panel.version {
        widgets.shown.set(panel.version);
        // One splice, not one append per row: every append announces a
        // change to the sorting and selection models behind the view,
        // and a flat view has a hundred thousand rows to announce.
        let mut rows: Vec<FileItem> = Vec::with_capacity(panel.rows.len() + 1);
        if show_parent {
            rows.push(FileItem::parent_row());
        }
        rows.extend(panel.rows.iter().map(|entry| entry.to_item()));
        widgets.store.splice(0, widgets.store.n_items(), &rows);

        // The splice drops what was selected: put the rows the panel
        // still has selected back, by name.  One `set_selection` call
        // keeps this to a single change notification even when a big
        // extraction left thousands of rows selected.
        let wanted: std::collections::HashSet<&str> =
            panel.selected.iter().map(String::as_str).collect();
        let selected = gtk4::Bitset::new_empty();
        let n_items = widgets.selection.n_items();
        for position in 0..n_items {
            if let Some(item) = widgets.selection.item(position).and_downcast::<FileItem>() {
                if !item.is_parent() && wanted.contains(item.name().as_str()) {
                    selected.add(position);
                }
            }
        }
        widgets
            .selection
            .set_selection(&selected, &gtk4::Bitset::new_range(0, n_items));
    } else if panel.appended.get() > 0 {
        // A streaming archive listing added rows: append them instead of
        // rebuilding the whole store, so the cursor and selection stay.
        let added = panel.appended.replace(0);
        let start = widgets.store.n_items();
        let skip = panel.rows.len().saturating_sub(added);
        let rows: Vec<FileItem> = panel
            .rows
            .iter()
            .skip(skip)
            .map(|entry| entry.to_item())
            .collect();
        widgets.store.splice(start, 0, &rows);
    }

    // Status bar: selected count, selected size, focused size and time.
    widgets.count.set_text(&tr_format(
        "%1 / %2 object(s) selected",
        &[
            &panel.selected.len().to_string(),
            &panel.rows.len().to_string(),
        ],
    ));

    let selected: Vec<&LocalEntry> = {
        // A selection can be as large as the folder: look the names up
        // in a set instead of scanning the list once per row.
        let chosen: std::collections::HashSet<&str> =
            panel.selected.iter().map(String::as_str).collect();
        panel
            .rows
            .iter()
            .filter(|row| chosen.contains(row.name.as_str()))
            .collect()
    };
    widgets.selected_size.set_text(&if selected.is_empty() {
        String::new()
    } else {
        format_size(selected.iter().map(|row| row.size).sum())
    });

    match panel
        .focused
        .as_ref()
        .and_then(|name| panel.rows.iter().find(|row| &row.name == name))
    {
        Some(row) => {
            widgets.item_size.set_text(&if row.is_dir {
                String::new()
            } else {
                format_size(row.size)
            });
            widgets
                .item_time
                .set_text(&crate::file_item::format_timestamp(row.modified_raw));
        }
        None => {
            widgets.item_size.set_text("");
            widgets.item_time.set_text("");
        }
    }
}

pub(super) fn archive_entry_row(entry: ArchiveEntry, inner: &str) -> LocalEntry {
    // Inside a subfolder the row shows the name relative to it, while
    // `path` stays the full entry path the engine uses.
    let name = if inner.is_empty() {
        entry.path.clone()
    } else {
        entry
            .path
            .strip_prefix(&format!("{inner}/"))
            .unwrap_or(&entry.path)
            .to_string()
    };
    LocalEntry {
        name,
        path: PathBuf::from(&entry.path),
        size: entry.size,
        is_dir: entry.is_dir,
        is_parent: false,
        kind: if entry.is_dir {
            t("Folder")
        } else if entry.is_sym_link {
            t("Link")
        } else {
            entry
                .path
                .rsplit_once('.')
                .map(|(_, e)| tr_format("%1 file", &[&e.to_uppercase()]))
                .unwrap_or_else(|| t("File"))
        },
        modified_raw: entry.modified_nanos(),
        method: entry.method.clone(),
        crc: entry.crc.clone(),
        encrypted: entry.encrypted,
        comment: entry.comment.clone(),
    }
}

/// Adds the direct children of `inner` from one streaming chunk of an
/// archive listing.  Nested paths are represented by a folder row, even
/// when the archive stores no separate directory entry for it; `seen`
/// maps the names already in `rows` to their index so later chunks merge
/// into the same folder.  Returns how many rows were added.
pub(super) fn add_archive_chunk(
    rows: &mut Vec<LocalEntry>,
    seen: &mut std::collections::HashMap<String, usize>,
    entries: impl IntoIterator<Item = ArchiveEntry>,
    inner: &str,
    show_hidden: bool,
) -> usize {
    let before = rows.len();
    let prefix = if inner.is_empty() {
        String::new()
    } else {
        format!("{inner}/")
    };
    for entry in entries {
        if entry.path.is_empty() || entry.path == inner {
            continue;
        }
        let rest = if prefix.is_empty() {
            entry.path.clone()
        } else {
            match entry.path.strip_prefix(&prefix) {
                Some(rest) => rest.to_string(),
                None => continue,
            }
        };
        if rest.is_empty() {
            continue;
        }
        let (child, nested) = match rest.split_once('/') {
            Some((child, _)) => (child.to_string(), true),
            None => (rest, false),
        };
        if child.is_empty()
            || (!show_hidden && (child.starts_with('.') || jobs::hidden_path(&entry.path)))
        {
            continue;
        }
        if nested {
            if !seen.contains_key(&child) {
                let path = if inner.is_empty() {
                    child.clone()
                } else {
                    format!("{inner}/{child}")
                };
                let index = rows.len();
                seen.insert(child.clone(), index);
                rows.push(LocalEntry {
                    name: child,
                    path: PathBuf::from(path),
                    size: 0,
                    is_dir: true,
                    is_parent: false,
                    kind: t("Folder"),
                    modified_raw: 0,
                    method: String::new(),
                    crc: String::new(),
                    encrypted: false,
                    comment: String::new(),
                });
            }
        } else {
            let row = archive_entry_row(entry, inner);
            if let Some(&index) = seen.get(&row.name) {
                rows[index] = row;
            } else {
                let name = row.name.clone();
                let index = rows.len();
                seen.insert(name, index);
                rows.push(row);
            }
        }
    }
    rows.len() - before
}

pub(super) fn is_archive_name(name: &str) -> bool {
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    if matches!(
        extension.as_str(),
        "7z" | "zip" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "cab" | "iso" | "wim"
    ) {
        return true;
    }
    // Any numbered volume: name.001, name.z01, name.r00.
    extension.len() == 3 && extension.bytes().all(|b| b.is_ascii_digit())
        || (extension.len() == 3
            && (extension.starts_with('z') || extension.starts_with('r'))
            && extension[1..].bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn describe(what: &PasswordRequest) -> String {
    match what {
        PasswordRequest::Open { path, .. }
        | PasswordRequest::List { path, .. }
        | PasswordRequest::Test { path } => {
            tr_format("Enter the password for %1", &[&path.display().to_string()])
        }
        PasswordRequest::Extract { target, .. } => tr_format(
            "Enter the password to extract to %1",
            &[&target.display().to_string()],
        ),
        PasswordRequest::Nested { entry } => tr_format("Enter the password for %1", &[entry]),
        PasswordRequest::Compress { .. } => t("Enter the password"),
    }
}

/// The password prompt; the answer is sent back as [`Msg::PasswordAnswered`].
pub(super) fn show_password_dialog(
    parent: &gtk::ApplicationWindow,
    what: PasswordRequest,
    sender: ComponentSender<AppModel>,
) {
    let dialog = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(t("Password required"))
        .default_width(380)
        .build();

    let outer = gtk::Box::new(gtk4::Orientation::Vertical, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);

    let label = gtk::Label::new(Some(&describe(&what)));
    label.set_xalign(0.0);
    label.set_wrap(true);
    outer.append(&label);

    let entry = gtk::PasswordEntry::new();
    entry.set_hexpand(true);
    entry.set_show_peek_icon(true);
    // Enter presses the default button (OK).
    entry.set_activates_default(true);
    outer.append(&entry);

    // Reuse this password for the rest of the session, so a batch of
    // archives with the same password asks only once.
    let remember = gtk::CheckButton::with_label(&t("Remember this password"));
    remember.set_active(true);
    outer.append(&remember);

    let buttons = gtk::Box::new(gtk4::Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk::Button::with_label(&t("Cancel"));
    let ok = gtk::Button::with_label(&t("OK"));
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));

    // Whether one of the buttons answered.  Closing the window with the
    // title-bar button also has to answer, otherwise `password_open`
    // stays set and the waiting queue never runs again.
    let answered = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        let entry = entry.clone();
        let remember = remember.clone();
        let answered = answered.clone();
        ok.connect_clicked(move |_| {
            answered.set(true);
            sender.input(Msg::PasswordAnswered(PasswordResponse {
                password: entry.text().to_string(),
                accepted: true,
                remember: remember.is_active(),
            }));
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        let sender = sender.clone();
        let answered = answered.clone();
        cancel.connect_clicked(move |_| {
            answered.set(true);
            sender.input(Msg::PasswordAnswered(PasswordResponse {
                password: String::new(),
                accepted: false,
                remember: false,
            }));
            dialog.close();
        });
    }
    {
        let sender = sender.clone();
        let answered = answered.clone();
        dialog.connect_close_request(move |_| {
            if !answered.replace(true) {
                sender.input(Msg::PasswordAnswered(PasswordResponse {
                    password: String::new(),
                    accepted: false,
                    remember: false,
                }));
            }
            gtk4::glib::Propagation::Proceed
        });
    }

    // One handler for both keys: Enter submits (like clicking OK),
    // Escape cancels.  The handler sits on the window, so it works no
    // matter which widget has focus - the entry, a button, or nothing.
    {
        let dialog_for_cb = dialog.clone();
        let sender = sender.clone();
        let entry_for_cb = entry.clone();
        let remember_for_cb = remember.clone();
        let answered = answered.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _code, _state| match key {
            gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                answered.set(true);
                sender.input(Msg::PasswordAnswered(PasswordResponse {
                    password: entry_for_cb.text().to_string(),
                    accepted: true,
                    remember: remember_for_cb.is_active(),
                }));
                dialog_for_cb.close();
                gtk4::glib::Propagation::Stop
            }
            gtk4::gdk::Key::Escape => {
                answered.set(true);
                sender.input(Msg::PasswordAnswered(PasswordResponse {
                    password: String::new(),
                    accepted: false,
                    remember: false,
                }));
                dialog_for_cb.close();
                gtk4::glib::Propagation::Stop
            }
            _ => gtk4::glib::Propagation::Proceed,
        });
        dialog.add_controller(keys);
    }

    // Enter in the entry also submits, for typing without any key
    // controller on the entry itself.
    {
        let dialog_for_cb = dialog.clone();
        let sender = sender.clone();
        let entry_for_cb = entry.clone();
        let remember_for_cb = remember.clone();
        let answered = answered.clone();
        entry.connect_activate(move |_| {
            answered.set(true);
            sender.input(Msg::PasswordAnswered(PasswordResponse {
                password: entry_for_cb.text().to_string(),
                accepted: true,
                remember: remember_for_cb.is_active(),
            }));
            dialog_for_cb.close();
        });
    }

    // Enter on a focused button presses OK.
    dialog.set_default_widget(Some(&ok));

    entry.grab_focus();
    dialog.present();
}

// ---------------------------------------------------------------------------
// window construction
// ---------------------------------------------------------------------------

/// Symbolic icon for a toolbar button.
pub(super) fn toolbar_icon(action: &str) -> &'static str {
    match action {
        "add" => "document-new-symbolic",
        "extract" => "document-open-symbolic",
        "test" => "emblem-ok-symbolic",
        "refresh" => "view-refresh-symbolic",
        "copy-to" => "edit-copy-symbolic",
        "move-to" => "mail-send-symbolic",
        "delete" => "edit-delete-symbolic",
        "properties" => "dialog-information-symbolic",
        "two-panels" => "view-dual-symbolic",
        _ => "dialog-information-symbolic",
    }
}

pub(super) fn toolbar_button(
    action: &'static str,
    label: &str,
    sender: &ComponentSender<AppModel>,
) -> ToolbarButton {
    let image = gtk::Image::from_icon_name(toolbar_icon(action));
    image.set_pixel_size(24);

    let text = gtk::Label::new(Some(label));
    text.set_visible(true);

    let content = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    content.set_margin_top(3);
    content.set_margin_bottom(3);
    content.append(&image);
    content.append(&text);

    // The panel switch is a toggle that shows its state.  Its action
    // takes a value - the state to set - so a button cannot activate it
    // by name with no value and have it mean "flip": the button sends
    // the command, and the view below keeps its face in step with the
    // model.
    let button: gtk::Button = match action {
        "two-panels" => {
            let toggle = gtk::ToggleButton::new();
            {
                let sender = sender.clone();
                let command = menu::command_of(action);
                toggle.connect_clicked(move |_| sender.input(Msg::Command(command)));
            }
            toggle.upcast()
        }
        _ => {
            let button = gtk::Button::new();
            button.set_action_name(Some(&format!("win.{action}")));
            button
        }
    };
    button.set_child(Some(&content));
    // The visible word follows 7zFM's toolbar ("Copy", "Move", "Info");
    // the tooltip names the menu entry the button runs, so the dialog
    // behind Copy/Move and the Properties window are not mistaken for
    // clipboard verbs.
    let tip = match action {
        "copy-to" => t("Copy To..."),
        "move-to" => t("Move To..."),
        "properties" => t("Properties"),
        _ => label.to_string(),
    };
    button.set_tooltip_text(Some(&tip));
    button.add_css_class("flat");
    button.add_css_class("toolbar-button");

    ToolbarButton {
        action,
        button,
        image,
        label: text,
    }
}

/// Starts the program again, with the same arguments.  The interface
/// language is baked into the windows as they are built, so a change
/// shows itself only in fresh windows - which is what this brings up.
pub(crate) fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if std::process::Command::new(exe).args(&args).spawn().is_ok() {
            std::process::exit(0);
        }
    }
}

/// Creates one `win.<name>` action and binds it to a message.
///
/// `key_twin` makes the parameterless copy of a stateful command: the
/// menu action carries state and shows the check mark, but GTK refuses to
/// activate such an action from a keyboard shortcut, so the key is bound
/// to the twin.
pub(super) fn add_action(
    window: &gtk::ApplicationWindow,
    sender: &ComponentSender<AppModel>,
    name: &'static str,
    command: Command,
    key_twin: bool,
) -> gio::SimpleAction {
    use gtk4::glib::variant::ToVariant;

    let stateful = !key_twin
        && matches!(
            command,
            Command::TwoPanels
                | Command::ToolbarArchive
                | Command::ToolbarStandard
                | Command::ToolbarLarge
                | Command::ToolbarButtonsText
                | Command::PathBar
                | Command::ViewMode(_)
                | Command::Sort(_)
                | Command::Flat
                | Command::ShowHidden
                | Command::AutoRefresh
                | Command::Timestamp(_)
                | Command::TimestampUtc
        );

    let action = if stateful {
        let initial = match command {
            Command::ViewMode(_) => 3u8.to_variant(),
            Command::Sort(_) => 0u8.to_variant(),
            Command::Timestamp(_) => 1u8.to_variant(),
            Command::Flat | Command::ShowHidden | Command::AutoRefresh | Command::TimestampUtc => {
                false.to_variant()
            }
            _ => true.to_variant(),
        };
        let kind = initial.type_();
        gio::SimpleAction::new_stateful(name, Some(kind), &initial)
    } else {
        gio::SimpleAction::new(name, None)
    };

    let sender = sender.clone();
    action.connect_activate(move |_action, _parameter| {
        CONTEXT_MENU_ACTION.store(true, Ordering::SeqCst);
        // The model owns the state: a check command flips what the model
        // holds and `update_view` copies the result back onto the action,
        // so the menu check mark, the panel and the key twin all follow
        // one truth.  A menu item passes its target here and a key passes
        // nothing; either way the command just runs.
        //
        // Delete is the one command whose meaning depends on Shift, and
        // the activation is the only moment that knows: read the modifier
        // here, synchronously, before the key can be released and before
        // the queued message reaches `update`.
        if command == Command::Delete {
            sender.input(Msg::DeleteSelected(shift_held()));
        } else {
            sender.input(Msg::Command(command));
        }
    });

    action.set_enabled(command.implemented());
    window.add_action(&action);
    action
}

pub(super) fn build(
    root: &gtk::ApplicationWindow,
    sender: &ComponentSender<AppModel>,
    engine: Option<Engine>,
) -> AppWidgets {
    root.set_title(Some("zipbox"));
    root.set_default_size(1180, 720);

    let outer = gtk::Box::new(gtk4::Orientation::Vertical, 0);

    // ---- title bar -----------------------------------------------------
    // The window buttons stay in a modern header bar; the menus sit below
    // it in the content area, the way the classic 7zFM window is laid out.
    let header = gtk::HeaderBar::new();
    let theme = gtk::Button::from_icon_name("weather-clear-night-symbolic");
    theme.set_action_name(Some("win.theme"));
    theme.set_tooltip_text(Some(&t("Theme")));
    header.pack_end(&theme);
    root.set_titlebar(Some(&header));

    // ---- actions -------------------------------------------------------
    let mut actions = Vec::new();
    for (name, command) in menu::ACTIONS {
        actions.push((*name, add_action(root, sender, name, *command, false)));
    }
    for (name, command) in menu::KEY_ACTIONS {
        actions.push((*name, add_action(root, sender, name, *command, true)));
    }

    // Context-menu Paste into the folder row under the pointer.  The row
    // name is the action's string parameter; its enabled state follows
    // the ordinary Paste command.
    let paste_into_action = {
        let action = gio::SimpleAction::new("clip-paste-into", Some(gtk4::glib::VariantTy::STRING));
        let sender = sender.clone();
        action.connect_activate(move |_, parameter| {
            CONTEXT_MENU_ACTION.store(true, Ordering::SeqCst);
            if let Some(name) = parameter.and_then(|value| value.get::<String>()) {
                sender.input(Msg::ClipPaste { into: Some(name) });
            }
        });
        action.set_enabled(false);
        root.add_action(&action);
        action
    };

    // ---- bookmark keys -------------------------------------------------
    // Alt+0..9 opens a Favorites slot, Alt+Shift+0..9 sets one.  These
    // are matched on the physical key: a shortcut matches the symbol of
    // the key, and Shift+1 is '!', so no spelling of "Alt+Shift+1" works
    // on every layout.  On the X11 keymap 10..18 are the keys '1'..'9'
    // and 19 is '0', the way 7zFM sees VK_1..VK_9.
    {
        let sender = sender.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, _key, keycode, state| {
            use gtk4::gdk::ModifierType;
            use gtk4::glib::Propagation;

            let alt = state.contains(ModifierType::ALT_MASK);
            let shift = state.contains(ModifierType::SHIFT_MASK);
            if !alt || state.contains(ModifierType::CONTROL_MASK) {
                return Propagation::Proceed;
            }
            let slot = match keycode {
                10..=18 => keycode - 9,
                19 => 0,
                _ => return Propagation::Proceed,
            } as u8;
            let command = if shift {
                Command::SetBookmark(slot)
            } else {
                Command::Bookmark(slot)
            };
            sender.input(Msg::Command(command));
            Propagation::Stop
        });
        root.add_controller(keys);
    }

    // Shortcuts go to the application's accel map, which is name based
    // and may be filled in before the actions exist.  `RelmApp` keeps its
    // window in the one global `gtk::Application`.
    let application = relm4::main_application();
    for (action, keys) in menu::ACCELS {
        application.set_accels_for_action(action, keys);
    }

    // A soft highlight under the pointer: the cells of the lists are
    // plain boxes and labels, and the theme gives those no hover state
    // of their own.
    let css = gtk::CssProvider::new();
    css.load_from_string(
        ".file-cell.hovered { background-color: alpha(currentColor, 0.08); border-radius: 6px; }\n\
         .view-switch button {\n\
             min-width: 18px;\n\
             min-height: 18px;\n\
             padding: 1px;\n\
             border: none;\n\
             box-shadow: none;\n\
             background: none;\n\
             border-radius: 6px;\n\
             opacity: 0.6;\n\
         }\n\
         .view-switch button:hover { background-color: alpha(currentColor, 0.10); opacity: 1; }\n\
         .view-switch button:checked { background-color: alpha(currentColor, 0.20); opacity: 1; }\n\
         .menubar-button {\n\
             padding: 2px;\n\
             min-width: 0;\n\
             min-height: 0;\n\
             border: none;\n\
             box-shadow: none;\n\
             background: none;\n\
             border-radius: 4px;\n\
         }\n\
         .menubar-button:hover { background-color: alpha(currentColor, 0.10); }",
    );
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // ---- menu bar ------------------------------------------------------
    // A row of menu buttons: the label carries the access key of the bar
    // ("文件(F)") and the popover holds the menu itself.  A plain row on
    // purpose - the widget of GtkPopoverMenuBar keeps its popovers to
    // itself, and Alt+letter has to open them from the keyboard.
    let menubar = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
    menubar.set_margin_top(2);
    menubar.set_margin_bottom(2);
    menubar.set_margin_start(4);
    let bars = menu::menus();
    let view_menu = menu::bar_index_of('V');
    let favorites_menu = menu::bar_index_of('A');
    let mut favorites_button = None;
    for (index, (label, menu)) in bars.bar.iter().enumerate() {
        let text = gtk::Label::new(Some(label));
        text.set_margin_start(3);
        text.set_margin_end(3);
        let button = gtk::MenuButton::new();
        button.set_child(Some(&text));
        button.set_popover(Some(&gtk::PopoverMenu::from_model(Some(menu))));
        button.set_has_frame(false);
        button.add_css_class("flat");
        button.add_css_class("menubar-button");
        // The date submenu shows the current time: rebuild it every time
        // the View menu opens, the way 7zFM rebuilds its menu.
        if Some(index) == view_menu {
            let dates = bars.dates.clone();
            let group = bars.date_group.clone();
            let position = bars.date_position;
            button.connect_active_notify(move |button| {
                if button.is_active() {
                    menu::refresh_dates(&group, position, &dates);
                }
            });
        }
        if Some(index) == favorites_menu {
            favorites_button = Some(button.clone());
        }
        menubar.append(&button);
    }
    let favorites_button = favorites_button.expect("the Favorites menu button exists");
    outer.append(&menubar);

    // Alt+letter opens the menu whose label shows the letter - the "(F)"
    // of the bar - the way the menu bar of Windows works.
    {
        let menubar = menubar.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, state| {
            use gtk4::gdk::ModifierType;
            use gtk4::glib::Propagation;

            if !state.contains(ModifierType::ALT_MASK) || state.contains(ModifierType::CONTROL_MASK)
            {
                return Propagation::Proceed;
            }
            let Some(letter) = key.to_unicode() else {
                return Propagation::Proceed;
            };
            let Some(index) = menu::bar_index_of(letter) else {
                return Propagation::Proceed;
            };
            popup_menu(&menubar, index);
            Propagation::Stop
        });
        root.add_controller(keys);
    }

    // ---- toolbar -------------------------------------------------------
    let toolbar = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    toolbar.add_css_class("toolbar");
    toolbar.set_margin_start(6);
    toolbar.set_margin_end(6);
    toolbar.set_margin_top(2);
    toolbar.set_margin_bottom(2);

    let archive_group = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    let file_group = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    let view_group = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    let mut toolbar_buttons = Vec::new();
    for (action, label) in menu::ARCHIVE_BUTTONS {
        let button = toolbar_button(action, &t(label), sender);
        archive_group.append(&button.button);
        toolbar_buttons.push(button);
    }
    for (action, label) in menu::FILE_BUTTONS {
        let button = toolbar_button(action, &t(label), sender);
        file_group.append(&button.button);
        toolbar_buttons.push(button);
    }
    for (action, label) in menu::VIEW_BUTTONS {
        let button = toolbar_button(action, &t(label), sender);
        view_group.append(&button.button);
        toolbar_buttons.push(button);
    }
    toolbar.append(&archive_group);
    // The archive, file and view groups read as separate blocks.
    let toolbar_separator = gtk::Separator::new(gtk4::Orientation::Vertical);
    toolbar.append(&toolbar_separator);
    toolbar.append(&file_group);
    let file_view_separator = gtk::Separator::new(gtk4::Orientation::Vertical);
    toolbar.append(&file_view_separator);
    toolbar.append(&view_group);
    outer.append(&toolbar);

    // A right click on the toolbar opens the switches of View > Toolbars:
    // the same menu, at the pointer.  The popover hangs on the toolbar
    // itself and the controller keeps only a weak handle on it, so the
    // window disposal does not walk in circles as it did for the panel
    // context menu.
    let toolbar_menu = gtk::PopoverMenu::from_model(Some(&menu::toolbars_menu()));
    toolbar_menu.set_has_arrow(false);
    toolbar_menu.set_parent(&toolbar);
    {
        let toolbar_menu = toolbar_menu.downgrade();
        let click = gtk::GestureClick::new();
        click.set_button(3);
        click.connect_pressed(move |_, _, x, y| {
            let Some(toolbar_menu) = toolbar_menu.upgrade() else {
                return;
            };
            toolbar_menu
                .set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x as i32, y as i32, 0, 0)));
            toolbar_menu.popup();
        });
        toolbar.add_controller(click);
    }

    // ---- two panels ----------------------------------------------------
    let split = gtk::Paned::new(gtk4::Orientation::Horizontal);
    split.set_vexpand(true);

    let left = build_panel(sender, Side::Left, engine.clone());
    let right = build_panel(sender, Side::Right, engine);
    split.set_start_child(Some(&left.container));
    split.set_end_child(Some(&right.container));
    split.set_position(590);
    // `pspec` has no default for this on older GTK; keep both halves equal.
    split.set_resize_start_child(true);
    split.set_resize_end_child(true);
    outer.append(&split);

    // ---- message and progress line -------------------------------------
    let status_box = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    status_box.set_margin_start(8);
    status_box.set_margin_end(8);
    status_box.set_margin_top(4);
    status_box.set_margin_bottom(4);

    let status = gtk::Label::new(Some("Ready"));
    status.set_xalign(0.0);
    status.set_hexpand(true);
    status.set_ellipsize(pango::EllipsizeMode::End);

    let progress = gtk::ProgressBar::new();
    progress.set_show_text(true);
    progress.set_width_request(220);
    progress.set_visible(false);

    status_box.append(&status);
    status_box.append(&progress);
    outer.append(&status_box);

    root.set_child(Some(&outer));

    // ---- the progress window ------------------------------------------
    // 7zFM runs long operations in their own window; the bar in the main
    // window stays as a hint when this one is closed.
    let progress_window = gtk4::Window::builder()
        .transient_for(root)
        .title(t("Working..."))
        .default_width(520)
        .default_height(300)
        .build();
    let progress_outer = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    progress_outer.set_margin_top(12);
    progress_outer.set_margin_bottom(12);
    progress_outer.set_margin_start(12);
    progress_outer.set_margin_end(12);

    let progress_op = gtk4::Label::new(None);
    progress_op.set_xalign(0.0);
    progress_op.set_hexpand(true);
    progress_op.set_ellipsize(pango::EllipsizeMode::End);
    progress_outer.append(&progress_op);

    let progress_bar = gtk4::ProgressBar::new();
    progress_bar.set_show_text(true);
    progress_outer.append(&progress_bar);

    let progress_file = gtk4::Label::new(None);
    progress_file.set_xalign(0.0);
    progress_file.set_ellipsize(pango::EllipsizeMode::Middle);
    progress_outer.append(&progress_file);

    let progress_log = gtk::TextView::new();
    progress_log.set_editable(false);
    progress_log.set_cursor_visible(false);
    progress_log.set_monospace(true);
    let progress_log_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .min_content_height(80)
        .max_content_height(140)
        .build();
    progress_log_scroll.set_child(Some(&progress_log));
    progress_outer.append(&progress_log_scroll);

    let progress_queue = gtk::Label::new(None);
    progress_queue.set_xalign(0.0);
    progress_queue.set_wrap(true);
    progress_queue.set_visible(false);
    progress_outer.append(&progress_queue);

    let progress_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let progress_time = gtk4::Label::new(None);
    progress_time.set_xalign(0.0);
    progress_time.set_hexpand(true);
    let progress_pause = gtk4::Button::with_label(&t("Pause"));
    let progress_cancel = gtk4::Button::with_label(&t("Cancel"));
    progress_row.append(&progress_time);
    progress_row.append(&progress_pause);
    progress_row.append(&progress_cancel);
    progress_outer.append(&progress_row);

    progress_window.set_child(Some(&progress_outer));
    progress_window.set_visible(false);
    {
        let sender = sender.clone();
        progress_pause.connect_clicked(move |_| sender.input(Msg::PauseJob));
    }
    {
        let sender = sender.clone();
        progress_cancel.connect_clicked(move |_| sender.input(Msg::CancelJob));
    }

    // The settings are written when the window goes away; the Quit
    // command closes the window, so both paths end up here.
    {
        let sender = sender.clone();
        root.connect_close_request(move |_| {
            sender.input(Msg::SaveConfig);
            gtk4::glib::Propagation::Proceed
        });
    }

    let progress_active = std::rc::Rc::new(std::cell::Cell::new(false));

    AppWidgets {
        left,
        right,
        archive_group,
        file_group,
        view_group,
        toolbar_separator,
        file_view_separator,
        toolbar,
        toolbar_buttons,
        actions,
        paste_into_action,
        recent: bars.recent,
        recent_section: bars.recent_section,
        recent_rendered: String::new(),
        recent_visible: false,
        favorites: bars.favorites,
        favorites_rendered: String::new(),
        favorites_add: bars.favorites_add,
        favorites_add_visible: true,
        favorites_button,
        crc_section: bars.crc_section,
        crc_visible: true,
        dates: bars.dates,
        date_group: bars.date_group,
        date_position: bars.date_position,
        date_utc: crate::file_item::timestamp_utc(),
        status,
        progress,
        progress_window,
        progress_op,
        progress_file,
        progress_bar,
        progress_time,
        progress_log,
        progress_log_text: String::new(),
        progress_queue,
        progress_pause,
        progress_active,
        progress_timer_armed: std::cell::Cell::new(false),
    }
}

pub(super) fn build_panel(
    sender: &ComponentSender<AppModel>,
    side: Side,
    engine: Option<Engine>,
) -> PanelWidgets {
    let container = gtk::Box::new(gtk4::Orientation::Vertical, 0);

    // ---- path bar + history -------------------------------------------
    let header = gtk::Box::new(gtk4::Orientation::Horizontal, 4);
    header.set_margin_top(6);
    header.set_margin_bottom(4);
    header.set_margin_start(6);
    header.set_margin_end(6);

    let path_edit = gtk::Entry::new();
    path_edit.set_hexpand(true);
    path_edit.set_placeholder_text(Some(&t("Path")));

    let editing = std::rc::Rc::new(std::cell::Cell::new(false));
    let writing = std::rc::Rc::new(std::cell::Cell::new(false));

    let history_list = gtk::ListBox::new();
    history_list.set_selection_mode(gtk::SelectionMode::Single);

    let history_scroll = gtk::ScrolledWindow::new();
    history_scroll.set_child(Some(&history_list));
    history_scroll.set_min_content_width(420);
    history_scroll.set_max_content_height(360);
    history_scroll.set_propagate_natural_height(true);

    let history_popover = gtk::Popover::new();
    history_popover.set_child(Some(&history_scroll));
    history_popover.set_has_arrow(true);

    let history_button = gtk::MenuButton::new();
    {
        // The icon and its size are set like the up arrow's, so the two
        // buttons of the row read as one pair.
        let image = gtk::Image::from_icon_name("pan-down-symbolic");
        image.set_pixel_size(16);
        history_button.set_child(Some(&image));
    }
    history_button.set_popover(Some(&history_popover));
    history_button.set_tooltip_text(Some(&t("Folders History")));

    // The up arrow of the file managers: the parent directory is one
    // click away from the bar that shows where the panel is.
    let up_button = gtk::Button::new();
    {
        let image = gtk::Image::from_icon_name("go-up-symbolic");
        image.set_pixel_size(16);
        up_button.set_child(Some(&image));
    }
    up_button.set_tooltip_text(Some(&t("Up One Level")));
    {
        let sender = sender.clone();
        up_button.connect_clicked(move |_| sender.input(Msg::GoUp(side)));
    }

    // Both arrows are the same size, whatever the theme draws around
    // the menu button.
    for button in [
        up_button.clone().upcast::<gtk::Widget>(),
        history_button.clone().upcast::<gtk::Widget>(),
    ] {
        button.set_size_request(28, 28);
    }

    header.append(&up_button);
    header.append(&path_edit);
    header.append(&history_button);
    container.append(&header);

    // ---- file list -----------------------------------------------------
    let hit = RowHit::default();
    let store = gio::ListStore::new::<FileItem>();
    // The view sorts through its own sorter; the model below applies it.
    let sorting = gtk::SortListModel::new(Some(store.clone()), None::<gtk::Sorter>);
    let selection = gtk::MultiSelection::new(Some(sorting.clone()));
    let drag_origin = std::rc::Rc::new(std::cell::RefCell::new(None::<PathBuf>));
    let drag_password = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let drag = RowDrag {
        hit: hit.clone(),
        selection: selection.clone(),
        origin: drag_origin.clone(),
        password: drag_password.clone(),
        engine,
        side,
        sender: sender.clone(),
    };

    let view = gtk::ColumnView::new(Some(selection.clone()));
    view.set_hexpand(true);
    view.set_vexpand(true);

    let name_column = text_column(&t("Name"), 0.0, &drag, |item: &FileItem| {
        let mut name = item.name();
        if item.is_dir() && name != ".." {
            name.push('/');
        }
        name
    });
    name_column.set_sorter(Some(&column_sorter(0)));

    let size_column = text_column(&t("Size"), 1.0, &drag, |item: &FileItem| {
        if item.is_dir() {
            String::new()
        } else {
            format_size(item.size())
        }
    });
    size_column.set_sorter(Some(&column_sorter(3)));

    let extension_column = text_column(&t("Type"), 0.0, &drag, |item: &FileItem| item.kind());
    extension_column.set_sorter(Some(&column_sorter(1)));

    let time_column = text_column(&t("Modified"), 0.0, &drag, |item: &FileItem| {
        item.modified()
    });
    time_column.set_sorter(Some(&column_sorter(2)));
    // The last column reaches to the right edge of the list: a press
    // there is a press on a row, and a drag starts like anywhere else.
    time_column.set_expand(true);

    // A click on a header changes the view's sorter; the model keeps up
    // so the View menu can show the same sort.  GTK sets the column and
    // then the direction, so the state is read on idle: reading it while
    // GTK is halfway through would report the old direction and make
    // the model re-apply the wrong one.
    if let Some(sorter) = view.sorter().and_downcast::<gtk::ColumnViewSorter>() {
        let columns = [
            name_column.clone(),
            extension_column.clone(),
            time_column.clone(),
            size_column.clone(),
        ];
        for connect in [0usize, 1] {
            let sender = sender.clone();
            let columns = columns.clone();
            let for_idle = sorter.clone();
            let report = move || {
                let sender = sender.clone();
                let columns = columns.clone();
                let sorter = for_idle.clone();
                gtk4::glib::idle_add_local_once(move || {
                    let (key, ascending) = match sorter.primary_sort_column() {
                        Some(column) => {
                            let key = columns
                                .iter()
                                .position(|mine| *mine == column)
                                .map(|index| index as u8)
                                .unwrap_or(4);
                            (key, sorter.primary_sort_order() == gtk::SortType::Ascending)
                        }
                        None => (4, true),
                    };
                    sender.input(Msg::ColumnSorted(key, ascending));
                });
            };
            if connect == 0 {
                sorter.connect_primary_sort_column_notify(move |_| report());
            } else {
                sorter.connect_primary_sort_order_notify(move |_| report());
            }
        }
    }

    view.append_column(&icon_column(&drag));
    view.append_column(&name_column);
    view.append_column(&size_column);
    view.append_column(&extension_column);
    view.append_column(&time_column);
    sorting.set_sorter(view.sorter().as_ref());

    // The icon modes share the model and the selection with the list:
    // switching the view keeps what is selected.
    let grid = gtk::GridView::new(Some(selection.clone()), Some(grid_factory(false, &drag)));
    grid.set_min_columns(2);
    grid.set_max_columns(8);

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&view));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);

    let grid_scroll = gtk::ScrolledWindow::new();
    grid_scroll.set_child(Some(&grid));
    grid_scroll.set_hexpand(true);
    grid_scroll.set_vexpand(true);

    let stack = gtk::Stack::new();
    stack.add_named(&scroll, Some("details"));
    stack.add_named(&grid_scroll, Some("icons"));
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    container.append(&stack);

    // The view switch of the file managers sits at the right end of the
    // status bar, one panel each: it switches this panel's view without
    // taking room from the list or covering the rows.
    let view_switch = gtk::Box::new(gtk4::Orientation::Horizontal, 2);
    view_switch.add_css_class("view-switch");
    view_switch.set_valign(gtk::Align::Center);

    let icon_widget = |icon: &str| -> gtk::Widget {
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(16);
        image.upcast()
    };
    let make_view_button = |child: gtk::Widget, tooltip: &str, mode: u8| {
        let button = gtk::ToggleButton::new();
        button.set_child(Some(&child));
        button.set_tooltip_text(Some(tooltip));
        button.add_css_class("flat");
        // A compact target that does not make the status bar taller.
        button.set_size_request(20, 20);
        // A press here changes the view, not where the keyboard works:
        // the arrows keep walking the list after the click.
        button.set_focus_on_click(false);
        let sender = sender.clone();
        button.connect_clicked(move |_| sender.input(Msg::PanelViewMode(side, mode)));
        button
    };
    // The list button draws its own icon: the theme icons square for it
    // have five lines (Yaru) or miss the staggered look, and four lines
    // read better at 16 pixels than a block of five.
    let list_icon = gtk::DrawingArea::new();
    list_icon.set_content_width(16);
    list_icon.set_content_height(16);
    list_icon.set_halign(gtk::Align::Center);
    list_icon.set_valign(gtk::Align::Center);
    list_icon.set_draw_func(|area, cr, _width, _height| {
        let color = area.color();
        cr.set_source_rgba(
            color.red() as f64,
            color.green() as f64,
            color.blue() as f64,
            color.alpha() as f64,
        );
        // Four thin left-aligned lines with tight spacing; the first
        // is a little shorter, the lengths vary.
        for (y, width) in [(3.0, 10.0), (6.0, 13.0), (9.0, 9.0), (12.0, 12.0)] {
            cr.rectangle(1.0, y, width, 1.0);
        }
        let _ = cr.fill();
    });
    // The hidden-files switch belongs to this panel, next to the view
    // buttons, instead of sitting in the shared toolbar and speaking for
    // whichever panel is active.
    let hidden_toggle = gtk::ToggleButton::new();
    hidden_toggle.set_child(Some(&icon_widget("view-reveal-symbolic")));
    hidden_toggle.set_tooltip_text(Some(&t("Show Hidden Files")));
    hidden_toggle.update_property(&[gtk::accessible::Property::Label(&t("Show Hidden Files"))]);
    hidden_toggle.add_css_class("flat");
    hidden_toggle.set_size_request(20, 20);
    hidden_toggle.set_focus_on_click(false);
    {
        let sender = sender.clone();
        hidden_toggle.connect_clicked(move |button| {
            sender.input(Msg::PanelShowHidden(side, button.is_active()));
        });
    }
    let view_large = make_view_button(icon_widget("view-grid-symbolic"), &t("Large Icons"), 0);
    let view_small = make_view_button(icon_widget("view-app-grid-symbolic"), &t("Small Icons"), 1);
    let view_list = make_view_button(list_icon.upcast(), &t("List"), 2);
    let view_details = make_view_button(icon_widget("view-list-symbolic"), &t("Details"), 3);
    view_switch.append(&hidden_toggle);
    view_switch.append(&view_large);
    view_switch.append(&view_small);
    view_switch.append(&view_list);
    view_switch.append(&view_details);

    // ---- status bar (four fields, like 7zFM) ---------------------------
    let status_box = gtk::Box::new(gtk4::Orientation::Horizontal, 8);
    status_box.set_margin_start(8);
    status_box.set_margin_end(8);
    status_box.set_margin_top(3);
    status_box.set_margin_bottom(3);

    // The status fields take their natural width, but with an ellipsis
    // their minimum is small: a narrow panel shrinks the fields instead
    // of forcing the whole panel wider than its half of the window.
    let count = gtk::Label::new(None);
    count.set_xalign(0.0);
    count.set_ellipsize(pango::EllipsizeMode::End);

    let selected_size = gtk::Label::new(None);
    selected_size.set_xalign(0.0);
    selected_size.set_ellipsize(pango::EllipsizeMode::End);

    let item_size = gtk::Label::new(None);
    item_size.set_xalign(0.0);
    item_size.set_ellipsize(pango::EllipsizeMode::End);

    let item_time = gtk::Label::new(None);
    item_time.set_xalign(0.0);
    item_time.set_ellipsize(pango::EllipsizeMode::End);

    status_box.append(&count);
    status_box.append(&gtk::Separator::new(gtk4::Orientation::Vertical));
    status_box.append(&selected_size);
    status_box.append(&gtk::Separator::new(gtk4::Orientation::Vertical));
    status_box.append(&item_size);
    status_box.append(&gtk::Separator::new(gtk4::Orientation::Vertical));
    status_box.append(&item_time);

    // Push the view switch to the right end, where the file managers
    // keep it.
    let spacer = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    status_box.append(&spacer);
    status_box.append(&view_switch);
    container.append(&status_box);

    // ---- signals -------------------------------------------------------
    {
        let sender = sender.clone();
        let editing = editing.clone();
        path_edit.connect_activate(move |entry| {
            editing.set(false);
            sender.input(Msg::NavigatePathBar(side, entry.text().to_string()));
        });
    }
    {
        // Any keystroke in the bar is user editing: the panel state must
        // not overwrite it until the edit ends.
        let editing = editing.clone();
        let writing = writing.clone();
        path_edit.connect_changed(move |_| {
            if !writing.get() {
                editing.set(true);
            }
        });
    }
    {
        // Clicking away ends the edit; the next panel update may write.
        let editing = editing.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| editing.set(false));
        path_edit.add_controller(focus);
    }
    {
        // Escape puts the current folder back in the bar.
        let sender = sender.clone();
        let editing = editing.clone();
        let view = view.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| match key {
            gtk4::gdk::Key::Escape => {
                editing.set(false);
                sender.input(Msg::Refresh(side));
                view.grab_focus();
                gtk4::glib::Propagation::Stop
            }
            _ => gtk4::glib::Propagation::Proceed,
        });
        path_edit.add_controller(keys);
    }
    {
        let sender = sender.clone();
        let button = history_button.clone();
        let editing = editing.clone();
        history_list.connect_row_activated(move |_, row| {
            if let Some(label) = row.child().and_downcast::<gtk::Label>() {
                editing.set(false);
                sender.input(Msg::NavigatePathBar(side, label.text().to_string()));
            }
            button.popdown();
        });
    }
    {
        // The selection drives the model's selected/focused names.  The
        // model's focused row skips "..": Rename, Copy To and Move To
        // must never reach the folder above.
        let sender = sender.clone();
        selection.connect_selection_changed(move |selection, _, _| {
            let mut names = Vec::new();
            let mut focused: Option<(String, bool)> = None;
            let bitset = selection.selection();
            // `init_first` returns the iterator and its first value.
            if let Some((mut iter, first)) = gtk4::BitsetIter::init_first(&bitset) {
                for position in std::iter::once(first).chain(iter.by_ref()) {
                    if let Some(item) = selection.item(position).and_downcast::<FileItem>() {
                        if !item.is_parent() {
                            names.push(item.name());
                        }
                        if focused.is_none() && !item.is_parent() {
                            focused = Some((item.name(), item.is_dir()));
                        }
                    }
                }
            }
            sender.input(Msg::SelectionChanged(
                side,
                names,
                focused.map(|(name, _)| name),
            ));
        });
    }

    {
        // The view's own activation is what GTK fires on a double click
        // or Enter, and it gives the position of the row.  A second
        // release-time gesture here would open the row once per event and
        // can land on the first row of the folder the first one opened.
        let sender = sender.clone();
        let store = store.clone();
        view.connect_activate(move |_, position| {
            if let Some(item) = store.item(position).and_downcast::<FileItem>() {
                sender.input(Msg::ActivateRow(side, item.name(), item.is_dir()));
            }
        });
    }
    {
        // The icon views activate the same way the list does.
        let sender = sender.clone();
        let store = store.clone();
        grid.connect_activate(move |_, position| {
            if let Some(item) = store.item(position).and_downcast::<FileItem>() {
                sender.input(Msg::ActivateRow(side, item.name(), item.is_dir()));
            }
        });
    }
    {
        // List keys.  They live on the list rather than in the application
        // accelerators so that typing in the path bar is never intercepted.
        for view in [
            view.clone().upcast::<gtk::Widget>(),
            grid.clone().upcast::<gtk::Widget>(),
        ] {
            let sender = sender.clone();
            let selection = selection.clone();
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, state| {
                handle_list_key(&sender, side, &selection, key, state)
            });
            view.add_controller(keys);
        }
    }
    // The theme has no hover state for the plain boxes and labels the
    // rows are made of, and `:hover` only reaches the widget right under
    // the pointer: the cell is found by its class from the pick here.
    for widget in [
        view.clone().upcast::<gtk::Widget>(),
        grid.clone().upcast::<gtk::Widget>(),
    ] {
        let hovered: std::rc::Rc<std::cell::RefCell<Option<gtk::Widget>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let motion = gtk::EventControllerMotion::new();
        {
            let hovered = hovered.clone();
            let area = widget.clone();
            motion.connect_motion(move |_, x, y| {
                let cell = area.pick(x, y, gtk::PickFlags::DEFAULT).and_then(|picked| {
                    if picked.has_css_class("file-cell") {
                        return Some(picked);
                    }
                    // The pick of a grid stops at the item wrapper; the
                    // cell is the child inside it.
                    if let Some(child) = picked.first_child() {
                        if child.has_css_class("file-cell") {
                            return Some(child);
                        }
                    }
                    let mut parent = picked.parent();
                    while let Some(candidate) = parent.clone() {
                        if candidate.has_css_class("file-cell") {
                            return Some(candidate);
                        }
                        parent = candidate.parent();
                    }
                    None
                });
                let mut held = hovered.borrow_mut();
                if held.as_ref() != cell.as_ref() {
                    if let Some(old) = held.as_ref() {
                        old.remove_css_class("hovered");
                    }
                    if let Some(found) = cell.as_ref() {
                        found.add_css_class("hovered");
                    }
                    *held = cell;
                }
            });
        }
        {
            let hovered = hovered.clone();
            motion.connect_leave(move |_| {
                if let Some(old) = hovered.borrow_mut().take() {
                    old.remove_css_class("hovered");
                }
            });
        }
        widget.add_controller(motion);
    }

    // ---- drag and drop ------------------------------------------------
    // Rows drag out as file references (see `remember_row`): real paths
    // double as `text/uri-list` for other programs, entries of an open
    // archive go to the other panel.  Files dropped anywhere on the panel
    // join the folder or the archive it shows; the list and the path bar
    // are both part of that panel.  The path entry has a text drop target
    // of its own, so it needs the file drop target attached directly.
    let panel_drop = |capture: bool| {
        let sender = sender.clone();
        let drop = gtk::DropTarget::new(
            gtk4::gdk::FileList::static_type(),
            gtk4::gdk::DragAction::COPY | gtk4::gdk::DragAction::MOVE,
        );
        if capture {
            drop.set_propagation_phase(gtk4::PropagationPhase::Capture);
        }
        drop.set_types(&[
            gtk::StringList::static_type(),
            gtk4::gdk::FileList::static_type(),
        ]);
        drop.connect_drop(move |target, value, _, _| {
            let internal = value.get::<gtk::StringList>().is_ok();
            let Some(items) = dropped_items(value) else {
                return false;
            };
            sender.input(Msg::Dropped {
                side,
                items,
                onto: None,
                mode: drop_mode(target, internal),
            });
            true
        });
        drop
    };
    container.add_controller(panel_drop(false));
    path_edit.add_controller(panel_drop(true));
    header.add_controller(panel_drop(true));
    for widget in [
        view.clone().upcast::<gtk::Widget>(),
        grid.clone().upcast::<gtk::Widget>(),
    ] {
        let drop = gtk::DropTarget::new(
            gtk4::gdk::FileList::static_type(),
            gtk4::gdk::DragAction::COPY | gtk4::gdk::DragAction::MOVE,
        );
        // The rows of this program come first: a drag between the panels
        // keeps its meaning as rows, while a drag from another program
        // only offers files.
        drop.set_types(&[
            gtk::StringList::static_type(),
            gtk4::gdk::FileList::static_type(),
        ]);
        {
            let sender = sender.clone();
            drop.connect_drop(move |target, value, _, _| {
                let internal = value.get::<gtk::StringList>().is_ok();
                let Some(items) = dropped_items(value) else {
                    return false;
                };
                sender.input(Msg::Dropped {
                    side,
                    items,
                    onto: None,
                    mode: drop_mode(target, internal),
                });
                true
            });
        }
        widget.add_controller(drop);
    }
    {
        // Track which panel the user is working in.
        let sender = sender.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(move |_| sender.input(Msg::SetActive(side)));
        path_edit.add_controller(focus);
    }
    for view in [
        view.clone().upcast::<gtk::Widget>(),
        grid.clone().upcast::<gtk::Widget>(),
    ] {
        let sender = sender.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(move |_| sender.input(Msg::SetActive(side)));
        view.add_controller(focus);
    }

    // ---- right-click menu -------------------------------------------
    // The entries act on the selection; a press on a row that is not
    // selected makes that row the selection first, the way the file
    // managers do.  The cells noted the row on the way up.
    // The popover hangs on the panel box, not on the list stack: a
    // popover parented to the GtkStack trips GTK's disposal into an
    // endless walk of the children - closing the window left the
    // process spinning at full CPU instead of exiting.
    let context = gtk::PopoverMenu::from_model(Some(&menu::context_menu(
        None,
        true,
        menu::ContextTarget::Background,
        None,
    )));
    context.set_parent(&container);
    {
        // Escape is handled by the popover itself; note it so `closed`
        // below does not mistake it for an outside click.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk4::gdk::Key::Escape {
                CONTEXT_MENU_ESCAPED.store(true, Ordering::SeqCst);
            }
            gtk4::glib::Propagation::Proceed
        });
        context.add_controller(keys);
    }
    {
        // An outside click closes the popover and is consumed by it.  After
        // it closes, pick the row under the pointer and apply that click to
        // the selection, so one click on another file both dismisses the
        // menu and selects it while clearing the old selection.
        let stack = stack.clone();
        let selection = selection.clone();
        let view = view.downgrade();
        context.connect_closed(move |_| {
            let action = CONTEXT_MENU_ACTION.swap(false, Ordering::SeqCst);
            let escaped = CONTEXT_MENU_ESCAPED.swap(false, Ordering::SeqCst);
            if action || escaped {
                return;
            }
            let Some(display) = gtk4::gdk::Display::default() else {
                return;
            };
            let Some(pointer) = display.default_seat().and_then(|seat| seat.pointer()) else {
                return;
            };
            let (surface, x, y) = pointer.surface_at_position();
            let Some(surface) = surface else {
                return;
            };
            let Some(root) = stack
                .root()
                .and_then(|root| root.downcast::<gtk::Window>().ok())
            else {
                return;
            };
            let Some(main_surface) = root.surface() else {
                return;
            };
            if surface != main_surface {
                return;
            }
            let modifiers = pointer.modifier_state();
            let Some(point) =
                root.compute_point(&stack, &gtk4::graphene::Point::new(x as f32, y as f32))
            else {
                return;
            };
            let (pick_x, pick_y) = (point.x() as f64, point.y() as f64);
            let stack_for_idle = stack.clone();
            let selection_for_idle = selection.clone();
            let view_for_idle = view.clone();
            gtk4::glib::idle_add_local_once(move || {
                let stack = stack_for_idle;
                let selection = selection_for_idle;
                let view = view_for_idle;
                let Some(picked) = stack.pick(pick_x, pick_y, gtk::PickFlags::DEFAULT) else {
                    return;
                };
                if let Some(view) = view.upgrade() {
                    if view.is_mapped() {
                        view.grab_focus();
                    }
                }
                let control = modifiers.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
                let shift = modifiers.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
                let Some(position) = row_position_at(&picked) else {
                    if !control && !shift {
                        selection.unselect_all();
                    }
                    return;
                };
                let Some(entry) = selection.item(position).and_downcast::<FileItem>() else {
                    return;
                };
                if entry.is_parent() {
                    if !control && !shift {
                        selection.unselect_all();
                    }
                    return;
                }
                if control {
                    if selection.is_selected(position) {
                        selection.unselect_item(position);
                    } else {
                        selection.select_item(position, false);
                    }
                } else if shift {
                    let mut selected = Vec::new();
                    let bitset = selection.selection();
                    if let Some((mut iter, first)) = gtk4::BitsetIter::init_first(&bitset) {
                        selected.push(first);
                        selected.extend(iter.by_ref());
                    }
                    let anchor = selected.first().copied().unwrap_or(position);
                    for position in anchor.min(position)..=anchor.max(position) {
                        selection.select_item(position, false);
                    }
                } else {
                    selection.unselect_all();
                    selection.select_item(position, false);
                }
            });
        });
    }
    {
        let sender = sender.clone();
        let hit = hit.clone();
        let selection = selection.clone();
        let origin = drag_origin.clone();
        // A weak handle on purpose: the closure of a controller must
        // not hold the popover strongly - the window disposal then
        // walks in circles and the process spins after the close
        // instead of exiting.
        let context = context.downgrade();
        let for_rect = stack.clone();
        let for_parent = container.clone();
        // Clear the remembered row before the row cells see the press:
        // a right-click on blank space or the ".." row must not reuse
        // the row of an earlier drag or menu.
        {
            let hit = hit.clone();
            let clear = gtk::GestureClick::new();
            clear.set_button(3);
            clear.set_propagation_phase(gtk4::PropagationPhase::Capture);
            clear.connect_pressed(move |_, _, _, _| hit.set(None));
            stack.add_controller(clear);
        }
        let right = gtk::GestureClick::new();
        right.set_button(3);
        // The row cells select on press; a press that did not land on a
        // row is blank space and clears the selection right away.
        {
            let hit = hit.clone();
            let selection = selection.clone();
            right.connect_pressed(move |_, _, _, _| {
                if hit.get().is_none() {
                    selection.unselect_all();
                }
            });
        }
        // Open on release: a right drag claims the sequence first and
        // turns the release into a Copy here / Move here prompt.
        right.connect_released(move |_, _, x, y| {
            let Some(context) = context.upgrade() else {
                return;
            };
            sender.input(Msg::SetActive(side));
            // The quick verbs carry the name of the row the press landed
            // on, so they read like the shell extension's entries.
            let clicked = hit.get();
            hit.set(None);
            let mut name = None;
            let mut target = menu::ContextTarget::Background;
            if let Some(position) = clicked {
                if let Some(item) = selection.item(position).and_downcast::<FileItem>() {
                    if item.is_parent() {
                        // ".." is navigation, not an entry: act like the
                        // blank area and clear the selection.
                        selection.unselect_all();
                    } else {
                        name = Some(item.name());
                        target = if item.is_dir() {
                            menu::ContextTarget::Folder
                        } else {
                            menu::ContextTarget::File
                        };
                    }
                } else {
                    selection.unselect_all();
                }
            } else {
                // Blank space: the press already cleared the selection so
                // Copy/Cut never act on a row from before.
                selection.unselect_all();
            }
            // The quick verbs name a single row; with several selected
            // they act on all of them, so they keep the generic labels.
            let single = selection.selection().size() == 1;
            // A local folder row is the destination of Paste; inside an
            // archive the open archive stays the destination.
            let paste_into = match target {
                menu::ContextTarget::Folder if origin.borrow().is_none() => name.clone(),
                _ => None,
            };
            context.set_menu_model(Some(&menu::context_menu(
                name.as_deref(),
                single,
                target,
                paste_into.as_deref(),
            )));
            // The popover hangs on the panel box; the press point is in
            // the list below it.
            let (x, y) = for_rect
                .compute_point(&for_parent, &gtk4::graphene::Point::new(x as f32, y as f32))
                .map(|point| (point.x() as i32, point.y() as i32))
                .unwrap_or((x as i32, y as i32));
            context.set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x, y, 0, 0)));
            CONTEXT_MENU_ACTION.store(false, Ordering::SeqCst);
            CONTEXT_MENU_ESCAPED.store(false, Ordering::SeqCst);
            context.popup();
        });
        stack.add_controller(right);
    }

    PanelWidgets {
        container,
        path_bar: header.clone(),
        path_edit,
        history_list,
        drag_origin,
        view,
        grid,
        stack,
        hidden_toggle,
        view_large,
        view_small,
        view_list,
        view_details,
        store,
        selection,
        name_column,
        extension_column,
        size_column,
        time_column,
        applied_sort: std::cell::Cell::new((u8::MAX, true)),
        applied_view: std::cell::Cell::new(u8::MAX),
        drag: drag.clone(),
        count,
        selected_size,
        item_size,
        item_time,
        editing,
        writing,
        shown: std::cell::Cell::new(u64::MAX),
    }
}

/// Opens one menu of the bar, the way Alt+its access key does.
pub(super) fn popup_menu(menubar: &gtk::Box, index: usize) {
    let mut buttons = Vec::new();
    collect_menu_buttons(&menubar.clone().upcast::<gtk::Widget>(), &mut buttons);
    if let Some(button) = buttons.get(index) {
        if button.is_visible() {
            button.popup();
        }
    }
}

/// The menu buttons under a widget, in the order they stand.
pub(super) fn collect_menu_buttons(widget: &gtk::Widget, buttons: &mut Vec<gtk::MenuButton>) {
    if let Some(button) = widget.downcast_ref::<gtk::MenuButton>() {
        buttons.push(button.clone());
        return;
    }
    let mut child = widget.first_child();
    while let Some(node) = child {
        collect_menu_buttons(&node, buttons);
        child = node.next_sibling();
    }
}

/// The icon of one row, chosen from the kind of file.
fn row_icon(item: &FileItem) -> &'static str {
    if item.is_dir() {
        return "folder";
    }
    let extension = item
        .name()
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "7z" | "zip" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "cab" | "iso" | "wim" => {
            "package-x-generic"
        }
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "ico" => "image-x-generic",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" => "audio-x-generic",
        "mp4" | "mkv" | "avi" | "mov" | "webm" => "video-x-generic",
        "pdf" => "x-office-document",
        "txt" | "md" | "log" | "ini" | "conf" | "toml" | "json" | "xml" | "rs" | "c" | "h"
        | "py" | "sh" => "text-x-generic",
        _ => "text-x-generic",
    }
}

/// A narrow icon column for the list and details views.
fn icon_column(drag: &RowDrag) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    {
        let drag = drag.clone();
        factory.connect_setup(move |_, item| {
            let image = gtk::Image::new();
            image.set_pixel_size(16);
            image.set_halign(gtk4::Align::Center);
            let cell = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
            cell.set_halign(gtk4::Align::Center);
            cell.append(&image);
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(Some(&cell));
                remember_row(item, &cell, &drag);
            }
        });
    }
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(entry), Some(cell)) = (
            item.item().and_downcast::<FileItem>(),
            item.child().and_downcast::<gtk::Box>(),
        ) else {
            return;
        };
        let Some(image) = cell.first_child().and_downcast::<gtk::Image>() else {
            return;
        };
        image.set_icon_name(Some(row_icon(&entry)));
    });
    let column = gtk::ColumnViewColumn::new(Some(""), Some(factory));
    column.set_fixed_width(28);
    column.set_resizable(false);
    column
}

pub(super) fn text_column(
    title: &str,
    xalign: f32,
    drag: &RowDrag,
    text: impl Fn(&FileItem) -> String + 'static,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    {
        let drag = drag.clone();
        factory.connect_setup(move |_, item| {
            let label = gtk::Label::new(None);
            label.set_xalign(xalign);
            label.set_ellipsize(pango::EllipsizeMode::End);
            label.set_hexpand(true);
            // The label inside a box that fills the cell: an empty cell
            // has no words to grab, and a drag of the row must start
            // anywhere in the row.
            let cell = gtk::Box::new(gtk4::Orientation::Horizontal, 0);
            cell.set_hexpand(true);
            cell.set_vexpand(true);
            cell.add_css_class("file-cell");
            cell.append(&label);
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(Some(&cell));
                remember_row(item, &cell, &drag);
            }
        });
    }
    let text = std::rc::Rc::new(text);
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(entry), Some(cell)) = (
            item.item().and_downcast::<FileItem>(),
            item.child().and_downcast::<gtk::Box>(),
        ) else {
            return;
        };
        let Some(label) = cell.first_child().and_downcast::<gtk::Label>() else {
            return;
        };
        label.set_text(&text(&entry));
        // A name cut short by the column is still readable on hover.
        label.set_tooltip_text(Some(&entry.name()));
        cell.set_tooltip_text(Some(&entry.name()));
    });
    gtk::ColumnViewColumn::new(Some(title), Some(factory))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_icons_follow_the_file_kind() {
        let folder = FileItem::new("docs", "/tmp/docs", 0, "Folder", 0, true, false);
        assert_eq!(row_icon(&folder), "folder");
        let archive = FileItem::new("a.7z", "/tmp/a.7z", 1, "7Z file", 0, false, false);
        assert_eq!(row_icon(&archive), "package-x-generic");
        let image = FileItem::new("a.png", "/tmp/a.png", 1, "PNG file", 0, false, false);
        assert_eq!(row_icon(&image), "image-x-generic");
    }

    #[test]
    fn volume_names_are_archives() {
        for name in ["a.7z.001", "a.7z.002", "a.z01", "a.r00", "a.part2.rar"] {
            assert!(is_archive_name(name), "{name}");
        }
        for name in ["notes.txt", "photo.png", "a.01"] {
            assert!(!is_archive_name(name), "{name}");
        }
    }

    #[test]
    fn row_names_are_relative_to_the_current_folder() {
        let entry = ArchiveEntry {
            path: "docs/manual.txt".to_string(),
            size: 3,
            ..ArchiveEntry::default()
        };
        let row = archive_entry_row(entry.clone(), "docs");
        assert_eq!(row.name, "manual.txt");
        assert_eq!(row.path, PathBuf::from("docs/manual.txt"));

        let manual = ArchiveEntry {
            path: "manual.txt".to_string(),
            size: 3,
            ..ArchiveEntry::default()
        };
        let root = archive_entry_row(manual, "");
        assert_eq!(root.name, "manual.txt");
        assert_eq!(root.path, PathBuf::from("manual.txt"));
    }

    #[test]
    fn archive_rows_show_only_the_current_level() {
        let entries = vec![
            ArchiveEntry {
                path: "a.txt".to_string(),
                size: 1,
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "docs".to_string(),
                is_dir: true,
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "docs/manual.txt".to_string(),
                size: 2,
                ..ArchiveEntry::default()
            },
            ArchiveEntry {
                path: "empty/deep/file.txt".to_string(),
                size: 3,
                ..ArchiveEntry::default()
            },
        ];
        let mut rows = Vec::new();
        let mut seen = std::collections::HashMap::new();
        add_archive_chunk(&mut rows, &mut seen, entries.clone(), "", false);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "docs", "empty"]);
        assert!(rows.iter().find(|row| row.name == "docs").unwrap().is_dir);
        assert_eq!(
            rows.iter().find(|row| row.name == "empty").unwrap().path,
            PathBuf::from("empty")
        );

        // Inside docs only its direct child is shown, with the full
        // entry path kept for the engine.
        let mut inner_rows = Vec::new();
        let mut inner_seen = std::collections::HashMap::new();
        add_archive_chunk(&mut inner_rows, &mut inner_seen, entries, "docs", false);
        assert_eq!(inner_rows.len(), 1);
        assert_eq!(inner_rows[0].name, "manual.txt");
        assert_eq!(inner_rows[0].path, PathBuf::from("docs/manual.txt"));
    }

    #[test]
    fn archive_folders_merge_with_explicit_directory_entries() {
        let mut rows = Vec::new();
        let mut seen = std::collections::HashMap::new();
        add_archive_chunk(
            &mut rows,
            &mut seen,
            vec![ArchiveEntry {
                path: "docs/manual.txt".to_string(),
                size: 2,
                ..ArchiveEntry::default()
            }],
            "",
            false,
        );
        add_archive_chunk(
            &mut rows,
            &mut seen,
            vec![ArchiveEntry {
                path: "docs".to_string(),
                name: "docs".to_string(),
                is_dir: true,
                comment: "explicit".to_string(),
                ..ArchiveEntry::default()
            }],
            "",
            false,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "docs");
        assert!(rows[0].is_dir);
        assert_eq!(rows[0].comment, "explicit");
    }
}
