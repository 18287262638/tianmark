//! Scroll the pane that owns a text drag, including frames without mouse events.
use egui::{scroll_area::ScrollAreaOutput, Context, CursorIcon, Id, Rect};

fn step(view: Rect, y: f32, dt: f32) -> f32 {
    // Logical points, independent of monitor scale. Ease in near the edge,
    // then cap both speed and elapsed time after a slow layout or resize.
    let band = (view.height() * 0.15).min(32.);
    let above = (view.top() + band - y).max(0.);
    let below = (y - view.bottom() + band).max(0.);
    let distance = (below - above).clamp(-80., 80.);
    distance * (6. + 0.22 * distance.abs()) * dt.min(0.05)
}

pub fn follow(ctx: &Context, area: ScrollAreaOutput<()>, id: Id, bounded: bool) {
    if !ctx.is_being_dragged(id) {
        return;
    }
    let view = area.inner_rect;
    let Some(mut dy) = ctx.input(|i| {
        if !i.focused || !i.pointer.primary_down() {
            return None;
        }
        Some(step(view, i.pointer.interact_pos()?.y, i.stable_dt))
    }) else {
        return;
    };
    ctx.set_cursor_icon(CursorIcon::Text);
    if dy == 0. {
        return;
    }
    if bounded {
        // A table cell or a size-limited long-document section must remain
        // visible. Otherwise eviction discards the selection and its anchor.
        let Some(response) = ctx.read_response(id) else {
            return;
        };
        let rect = response.rect;
        dy = dy.clamp(
            (rect.top() - view.top() - 36.).min(0.),
            (rect.bottom() - view.bottom() + 36.).max(0.),
        );
    }
    // Apply directly after layout so a release never leaves a pending animation.
    let mut state = area.state;
    let limit = (area.content_size.y - view.height()).max(0.);
    let next = (state.offset.y + dy).clamp(0., limit);
    if next != state.offset.y {
        state.offset.y = next;
        state.store(ctx, area.id);
        // egui subtracts one predicted frame from delayed requests. Leave
        // a small wait on the non-vsync renderer while the mouse is still.
        ctx.request_repaint_after_secs(ctx.input(|i| i.predicted_dt) + 0.012);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn edge_speed_is_symmetric_bounded_and_time_based() {
        let view = Rect::from_min_max(pos2(10., 50.), pos2(700., 550.));
        let delta = |y| step(view, y, 1. / 60.);
        assert_eq!(delta(300.), 0.);
        assert!(delta(530.) > 0. && delta(530.) < delta(550.));
        assert_eq!(delta(10.), -delta(590.));
        assert_eq!(delta(610.), delta(5000.));
        assert_eq!(step(view, 550., 1. / 30.), 2. * delta(550.));
        assert!(step(view, 5000., 2.) < 100.);
    }
}
