//! The reconciler: from the surfaces a shell wants (resolved to what the
//! compositor is told) and the ones that are live, the operations that make
//! the screen match. Pure, so it is tested without a compositor.

use std::collections::BTreeMap;

use iced::{Padding, Rectangle, Size};

use super::output::{Output, OutputId};
use super::surface::{Edges, Extent, Keyboard, Kind, Layer, Placement, Surface, SurfaceId, Zone};

/// A layer surface's settings, in whole logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayerProps {
    pub layer: Layer,
    /// With the edges a `Fill` axis needs added.
    pub edges: Edges,
    /// `None` = the compositor's (fill).
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// What `set_exclusive_zone` gets: > 0 reserved, 0 respect, -1 ignore.
    pub zone: i32,
    /// top, right, bottom, left.
    pub margin: [i32; 4],
    pub keyboard: Keyboard,
}

/// A popup's settings, in whole logical pixels of its parent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PopupProps {
    pub parent: SurfaceId,
    /// The anchor widget's bounds in the parent: x, y, width, height.
    pub anchor: [i32; 4],
    pub size: (u32, u32),
    pub placement: Placement,
    /// Between the anchor and the popup, whole pixels.
    pub gap: i32,
    /// Whether `NewPopUp` requests an `xdg_popup` grab (skipped when
    /// `hyprland-focus-grab-v1` manages `close_on_outside_click` instead).
    pub grab: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Role {
    Layer(LayerProps),
    Popup(PopupProps),
}

/// What the compositor is told about one surface.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Resolved {
    pub role: Role,
    pub output: Option<OutputId>,
    pub namespace: String,
    pub click_through: bool,
}

/// One change to the screen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Op {
    Open(SurfaceId),
    Close(SurfaceId),
    /// Edges and size (`set_anchor` + `set_size` together).
    Layout(SurfaceId),
    Layer(SurfaceId),
    Margin(SurfaceId),
    Zone(SurfaceId),
    Keyboard(SurfaceId),
    /// A popup's anchor, size or placement.
    Reposition(SurfaceId),
}

/// A surface the runtime opened, as far as the plan cares.
#[derive(Debug, Clone)]
pub(crate) struct Live {
    pub applied: Resolved,
    /// Asked to close (left out, or changed in a way that needs a new one);
    /// it is opened again, if still wanted, once it has closed.
    pub closing: bool,
}

/// How a content axis is measured: the most it may take.
pub(crate) fn measure_limits<M>(spec: &Surface<M>, output: Option<&Output>) -> Size {
    let screen = output.map(|o| o.size).filter(|s| s.width > 0.0 && s.height > 0.0).unwrap_or(FALLBACK_SCREEN);
    let m = spec.margin;
    let room = Size::new((screen.width - m.left - m.right).max(1.0), (screen.height - m.top - m.bottom).max(1.0));
    let room = match spec.max {
        Some(max) => Size::new(room.width.min(max.width), room.height.min(max.height)),
        None => room,
    };
    let fixed = |e: Extent, room: f32| match e {
        Extent::Px(px) => px.min(room),
        _ => room,
    };
    Size::new(fixed(spec.width, room.width), fixed(spec.height, room.height))
}

/// The size an output-less measurement assumes (the compositor has not said
/// yet which output a surface lands on): a 1080p screen.
const FALLBACK_SCREEN: Size = Size { width: 1920.0, height: 1080.0 };

/// Turn a surface into what the compositor is told. `content` is its
/// view's measured size (needed when an axis is `Content`), `anchor` the
/// bounds of a popup's anchor widget in its parent. `None` when it cannot
/// open now: its output is gone, or a popup's anchor has not been drawn.
pub(crate) fn resolve<M>(
    spec: &Surface<M>,
    outputs: &[Output],
    content: Option<Size>,
    anchor: Option<Rectangle>,
) -> Option<Resolved> {
    if let Some(o) = spec.output
        && !outputs.iter().any(|out| out.id == o)
    {
        return None;
    }
    let content = content.unwrap_or(Size::ZERO);
    let px = |e: Extent, measured: f32| -> Option<u32> {
        match e {
            Extent::Fill => None,
            Extent::Px(p) => Some(whole(p)),
            Extent::Content => Some(whole(measured)),
        }
    };
    let (w, h) = (px(spec.width, content.width), px(spec.height, content.height));
    let role = if spec.kind == Kind::Popup {
        let parent = spec.parent.clone()?;
        let a = anchor?;
        Role::Popup(PopupProps {
            parent,
            anchor: [a.x.round() as i32, a.y.round() as i32, whole(a.width) as i32, whole(a.height) as i32],
            size: (w.unwrap_or(1), h.unwrap_or(1)),
            placement: spec.placement,
            gap: spec.gap.unwrap_or_else(|| crate::theme::tokens().size.space_xs).round() as i32,
            grab: !spec.close_on_outside_click,
        })
    } else {
        let mut edges = spec.edges;
        if w.is_none() {
            edges = edges | Edges::LEFT | Edges::RIGHT;
        }
        if h.is_none() {
            edges = edges | Edges::TOP | Edges::BOTTOM;
        }
        let zone = match spec.zone {
            Zone::Respect => 0,
            Zone::Ignore => -1,
            Zone::Px(p) => p.round() as i32,
            // the compositor adds the margin on that edge itself
            Zone::Auto => match edges.strip_edge() {
                Some(e) if e == Edges::TOP || e == Edges::BOTTOM => h.map(|h| h as i32).unwrap_or(0),
                Some(_) => w.map(|w| w as i32).unwrap_or(0),
                None => 0,
            },
        };
        Role::Layer(LayerProps {
            layer: spec.layer,
            edges,
            width: w,
            height: h,
            zone,
            margin: margin_px(spec.margin),
            keyboard: spec.keyboard,
        })
    };
    Some(Resolved { role, output: spec.output, namespace: spec.namespace.clone(), click_through: spec.click_through })
}

/// A size the compositor takes: whole pixels, never 0 (layer-shell reads 0
/// as "you choose").
fn whole(v: f32) -> u32 {
    (v.ceil().max(1.0)) as u32
}

fn margin_px(p: Padding) -> [i32; 4] {
    [p.top.round() as i32, p.right.round() as i32, p.bottom.round() as i32, p.left.round() as i32]
}

/// What has to happen for the live surfaces to be the wanted ones.
pub(crate) fn plan(wanted: &[(SurfaceId, Resolved)], live: &BTreeMap<SurfaceId, Live>) -> Vec<Op> {
    let mut ops = Vec::new();
    for (id, l) in live {
        if !l.closing && !wanted.iter().any(|(w, _)| w == id) {
            ops.push(Op::Close(id.clone()));
        }
    }
    for (id, want) in wanted {
        let Some(l) = live.get(id) else {
            ops.push(Op::Open(id.clone()));
            continue;
        };
        if l.closing {
            continue; // opened again once it has gone
        }
        let have = &l.applied;
        if have.namespace != want.namespace || have.click_through != want.click_through || have.output != want.output {
            ops.push(Op::Close(id.clone()));
            continue;
        }
        match (&have.role, &want.role) {
            (Role::Layer(a), Role::Layer(b)) => {
                if a.edges != b.edges || a.width != b.width || a.height != b.height {
                    ops.push(Op::Layout(id.clone()));
                }
                if a.layer != b.layer {
                    ops.push(Op::Layer(id.clone()));
                }
                if a.margin != b.margin {
                    ops.push(Op::Margin(id.clone()));
                }
                if a.zone != b.zone {
                    ops.push(Op::Zone(id.clone()));
                }
                if a.keyboard != b.keyboard {
                    ops.push(Op::Keyboard(id.clone()));
                }
            }
            (Role::Popup(a), Role::Popup(b)) => {
                if a.parent != b.parent {
                    ops.push(Op::Close(id.clone()));
                } else if a != b {
                    ops.push(Op::Reposition(id.clone()));
                }
            }
            _ => ops.push(Op::Close(id.clone())),
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(id: u32) -> Output {
        Output {
            id: OutputId(id),
            name: format!("OUT-{id}"),
            description: String::new(),
            size: Size::new(1920.0, 1200.0),
            position: iced::Point::ORIGIN,
            scale: 1.0,
        }
    }

    fn live(r: Resolved) -> Live {
        Live { applied: r, closing: false }
    }

    fn layer(r: &Resolved) -> &LayerProps {
        match &r.role {
            Role::Layer(l) => l,
            Role::Popup(_) => panic!("a popup"),
        }
    }

    #[test]
    fn a_bar_fills_its_width_and_reserves_its_height() {
        let outputs = [out(1)];
        let bar = Surface::<()>::bar(OutputId(1));
        let r = resolve(&bar, &outputs, Some(Size::new(1920.0, 39.6)), None).expect("resolves");
        let l = layer(&r);
        assert_eq!(l.width, None);
        assert_eq!(l.height, Some(40));
        assert_eq!(l.zone, 40);
        assert!(l.edges.contains(Edges::TOP | Edges::LEFT | Edges::RIGHT));
        assert_eq!(l.keyboard, Keyboard::None);
        assert_eq!(r.namespace, "ewe:bar");
    }

    #[test]
    fn a_dock_reserves_its_height_and_the_compositor_adds_its_margin() {
        let outputs = [out(1)];
        let dock = Surface::<()>::dock(OutputId(1)).margin(Padding { bottom: 8.0, ..Padding::ZERO });
        let r = resolve(&dock, &outputs, Some(Size::new(400.0, 64.0)), None).expect("resolves");
        let l = layer(&r);
        assert_eq!((l.width, l.height, l.zone), (Some(400), Some(64), 64));
        assert_eq!(l.margin, [0, 0, 8, 0]);
    }

    #[test]
    fn a_surface_on_a_gone_output_is_not_wanted() {
        let bar = Surface::<()>::bar(OutputId(2));
        assert!(resolve(&bar, &[out(1)], Some(Size::new(10.0, 40.0)), None).is_none());
    }

    #[test]
    fn a_popup_waits_for_its_anchor() {
        let p = Surface::<()>::popup("menu", SurfaceId::on("bar", OutputId(1)), "tray");
        assert!(resolve(&p, &[out(1)], Some(Size::new(200.0, 100.0)), None).is_none());
        let r = resolve(
            &p,
            &[out(1)],
            Some(Size::new(200.0, 100.0)),
            Some(Rectangle::new(iced::Point::new(10.4, 4.0), Size::new(28.0, 32.0))),
        )
        .expect("resolves");
        match r.role {
            Role::Popup(p) => {
                assert_eq!(p.anchor, [10, 4, 28, 32]);
                assert_eq!(p.size, (200, 100));
            }
            Role::Layer(_) => panic!("a layer"),
        }
    }

    #[test]
    fn hotplug_opens_new_surfaces_and_closes_gone_ones() {
        let outputs = [out(1), out(2)];
        let r1 = resolve(&Surface::<()>::bar(OutputId(1)), &outputs, Some(Size::new(0.0, 40.0)), None).unwrap();
        let r2 = resolve(&Surface::<()>::bar(OutputId(2)), &outputs, Some(Size::new(0.0, 40.0)), None).unwrap();
        let gone = SurfaceId::on("bar", OutputId(3));
        let mut have = BTreeMap::new();
        have.insert(SurfaceId::on("bar", OutputId(1)), live(r1.clone()));
        have.insert(gone.clone(), live(r1.clone()));
        let wanted = vec![(SurfaceId::on("bar", OutputId(1)), r1), (SurfaceId::on("bar", OutputId(2)), r2)];
        let ops = plan(&wanted, &have);
        assert_eq!(ops, vec![Op::Close(gone), Op::Open(SurfaceId::on("bar", OutputId(2)))]);
    }

    #[test]
    fn the_merged_switch_moves_the_bar_and_closes_the_dock() {
        let outputs = [out(1)];
        let top = resolve(&Surface::<()>::bar(OutputId(1)), &outputs, Some(Size::new(0.0, 40.0)), None).unwrap();
        let dock = resolve(&Surface::<()>::dock(OutputId(1)), &outputs, Some(Size::new(300.0, 64.0)), None).unwrap();
        let bottom = resolve(
            &Surface::<()>::bar(OutputId(1)).anchor(Edges::BOTTOM | Edges::LEFT | Edges::RIGHT),
            &outputs,
            Some(Size::new(0.0, 56.0)),
            None,
        )
        .unwrap();
        let bar = SurfaceId::on("bar", OutputId(1));
        let dock_id = SurfaceId::on("dock", OutputId(1));
        let mut have = BTreeMap::new();
        have.insert(bar.clone(), live(top));
        have.insert(dock_id.clone(), live(dock));
        let ops = plan(&[(bar.clone(), bottom)], &have);
        assert_eq!(ops, vec![Op::Close(dock_id), Op::Layout(bar.clone()), Op::Zone(bar)]);
    }

    #[test]
    fn a_closing_surface_is_not_opened_twice_and_a_new_namespace_reopens() {
        let outputs = [out(1)];
        let p = resolve(&Surface::<()>::panel("qs"), &outputs, Some(Size::new(360.0, 400.0)), None).unwrap();
        let id = SurfaceId::new("qs");
        let mut have = BTreeMap::new();
        have.insert(id.clone(), Live { applied: p.clone(), closing: true });
        assert!(plan(&[(id.clone(), p.clone())], &have).is_empty());
        have.insert(id.clone(), live(p.clone()));
        let renamed = Resolved { namespace: "ewe:other".into(), ..p };
        assert_eq!(plan(&[(id.clone(), renamed)], &have), vec![Op::Close(id)]);
    }

    #[test]
    fn content_is_measured_inside_the_output_less_the_margins() {
        let o = out(1);
        let panel = Surface::<()>::panel("qs").margin(Padding { top: 4.0, right: 8.0, bottom: 0.0, left: 0.0 });
        assert_eq!(measure_limits(&panel, Some(&o)), Size::new(1912.0, 1196.0));
        let capped = panel.max_size(Size::new(360.0, 960.0));
        assert_eq!(measure_limits(&capped, Some(&o)), Size::new(360.0, 960.0));
    }
}
