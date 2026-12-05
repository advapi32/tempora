use eframe::egui::{self, Align, Context, Id, Key, Order, Rect, Ui, pos2};

use super::{menu, motion, popover};

pub(in crate::dashboard) struct PopupOutput<R> {
    pub inner: R,
    /// Esc, or a press outside the popover, its anchor and the popovers open inside it.
    /// While one is open inside it, Esc closes that one first.
    pub dismissed: bool,
}

/// The anchored popovers being drawn, outermost first, so one opened inside another (a
/// color picker in the theme colors) can tell its parent where it is.
fn stack_id() -> Id {
    Id::new("anchored-popover-stack")
}

/// Rects of the popovers shown inside the popover `id` this frame.
fn children_id(id: Id) -> Id {
    Id::new(("anchored-popover-children", id))
}

/// Shows a popover in the foreground layer under `anchor`, aligned to its left or right
/// edge and kept on screen.
pub(in crate::dashboard) fn anchored_popover<R>(
    ctx: &Context,
    id: Id,
    anchor: Rect,
    align: Align,
    content: impl FnOnce(&mut Ui) -> R,
) -> PopupOutput<R> {
    layer(ctx, id, anchor, align, |ui| popover(ui, content).inner)
}

/// An anchored menu (items height 34, destructive items in the bad color).
pub(in crate::dashboard) fn anchored_menu<R>(
    ctx: &Context,
    id: Id,
    anchor: Rect,
    align: Align,
    content: impl FnOnce(&mut Ui) -> R,
) -> PopupOutput<R> {
    layer(ctx, id, anchor, align, |ui| menu(ui, content).inner)
}

fn layer<R>(
    ctx: &Context,
    id: Id,
    anchor: Rect,
    align: Align,
    content: impl FnOnce(&mut Ui) -> R,
) -> PopupOutput<R> {
    const OFFSET: f32 = 6.0;
    let (pivot, position) = if align == Align::Max {
        (
            egui::Align2::RIGHT_TOP,
            pos2(anchor.right(), anchor.bottom() + OFFSET),
        )
    } else {
        (
            egui::Align2::LEFT_TOP,
            pos2(anchor.left(), anchor.bottom() + OFFSET),
        )
    };
    let parent = ctx.data_mut(|data| {
        let stack = data.get_temp_mut_or_default::<Vec<Id>>(stack_id());
        let parent = stack.last().copied();
        stack.push(id);
        data.remove_temp::<Vec<Rect>>(children_id(id));
        parent
    });
    // Opening, it fades in while dropping the last few points into place under its anchor.
    let entered = motion::enter(ctx, id.with("enter"), motion::POPOVER);
    let position = position - egui::vec2(0.0, (1.0 - entered) * motion::POPOVER_DROP);
    let shown = egui::Area::new(id)
        .order(Order::Foreground)
        .pivot(pivot)
        .fixed_pos(position)
        .constrain(true)
        // Our own fade replaces egui's, which would run on a different clock.
        .fade_in(false)
        .show(ctx, |ui| {
            ui.multiply_opacity(entered);
            content(ui)
        });
    let area = shown.response.rect;
    let children = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<Id>>(stack_id()).pop();
        if let Some(parent) = parent {
            data.get_temp_mut_or_default::<Vec<Rect>>(children_id(parent))
                .push(area);
        }
        data.remove_temp::<Vec<Rect>>(children_id(id))
            .unwrap_or_default()
    });
    let dismissed = ctx.input(|input| {
        (input.key_pressed(Key::Escape) && children.is_empty())
            || (input.pointer.any_pressed()
                && input.pointer.interact_pos().is_some_and(|pos| {
                    !area.contains(pos)
                        && !anchor.contains(pos)
                        && !children.iter().any(|child| child.contains(pos))
                }))
    });
    PopupOutput {
        inner: shown.inner,
        dismissed,
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{RawInput, vec2};

    use super::*;

    /// Draws the popover at `time` seconds and returns where it landed.
    fn popover_at(ctx: &Context, time: f64, anchor: Rect) -> Rect {
        let id = Id::new("test-popover");
        ctx.run_ui(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                ..RawInput::default()
            },
            |ui| {
                anchored_popover(ui.ctx(), id, anchor, Align::Min, |ui| ui.label("Item"));
            },
        )
        .textures_delta
        .clear();
        ctx.memory(|memory| memory.area_rect(id)).expect("shown")
    }

    #[test]
    fn a_popover_drops_into_place_under_its_anchor() {
        let ctx = Context::default();
        let anchor = Rect::from_min_size(pos2(100.0, 100.0), vec2(80.0, 30.0));
        let rest = anchor.bottom() + 6.0;
        let first = popover_at(&ctx, 0.0, anchor);
        assert!(
            (rest - first.top() - motion::POPOVER_DROP).abs() < 0.5,
            "starts a little above its place: {}",
            first.top()
        );
        let partway = popover_at(&ctx, 0.05, anchor);
        assert!(first.top() < partway.top() && partway.top() < rest);
        assert_eq!(popover_at(&ctx, 1.0, anchor).top(), rest, "settles");
    }

    #[test]
    fn without_motion_a_popover_opens_in_place() {
        let ctx = Context::default();
        motion::set_enabled(&ctx, false);
        let anchor = Rect::from_min_size(pos2(100.0, 100.0), vec2(80.0, 30.0));
        assert_eq!(popover_at(&ctx, 0.0, anchor).top(), anchor.bottom() + 6.0);
    }
}
