use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, Corners, Edges, PathBuilder, Pixels, Point, SharedString,
    TextRun, Window, canvas, fill, point, prelude::*, px, quad, size,
};

use stateforge::settings::AppSettings;

use crate::model::{
    Chart, Decomposition, Endpoint, JunctionId, JunctionKind, NoteId, NoteNode, Rect, StateId,
    Transition, TransitionId, Vec2,
};
use crate::sim::SimState;
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    Select,
    AddState,
    AddParallelState,
    AddTransition,
    AddDefaultTransition,
    AddJunction,
    AddHistory,
    AddNote,
}

impl ToolMode {
    pub fn label(self) -> &'static str {
        match self {
            ToolMode::Select => "Select",
            ToolMode::AddState => "State (OR)",
            ToolMode::AddParallelState => "Parallel (AND)",
            ToolMode::AddTransition => "Transition",
            ToolMode::AddDefaultTransition => "Default Trans",
            ToolMode::AddJunction => "Junction",
            ToolMode::AddHistory => "History (H)",
            ToolMode::AddNote => "Note",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            ToolMode::Select => "V",
            ToolMode::AddState => "S",
            ToolMode::AddParallelState => "P",
            ToolMode::AddTransition => "T",
            ToolMode::AddDefaultTransition => "D",
            ToolMode::AddJunction => "J",
            ToolMode::AddHistory => "H",
            ToolMode::AddNote => "N",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    None,
    State(StateId),
    Transition(TransitionId),
    Junction(JunctionId),
    Note(NoteId),
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub screen_pos: Vec2,
    pub world_pos: Vec2,
    pub target: Selection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

#[derive(Debug, Clone)]
pub enum DragOp {
    None,
    Pan {
        start_screen: Vec2,
        start_pan: Vec2,
    },
    MoveState {
        id: StateId,
        last_world: Vec2,
        snapshot_taken: bool,
    },
    MoveMultiStates {
        ids: Vec<StateId>,
        last_world: Vec2,
        snapshot_taken: bool,
    },
    ResizeState {
        id: StateId,
        handle: ResizeHandle,
        orig_rect: Rect,
        start_world: Vec2,
        snapshot_taken: bool,
    },
    MoveJunction {
        id: JunctionId,
        last_world: Vec2,
        snapshot_taken: bool,
    },
    MoveTransitionCtrl {
        id: TransitionId,
        start_world: Vec2,
        orig_offset: Vec2,
        snapshot_taken: bool,
    },
    MoveTransitionLabel {
        id: TransitionId,
        start_world: Vec2,
        orig_offset: Vec2,
        snapshot_taken: bool,
    },
    MoveNote {
        id: NoteId,
        last_world: Vec2,
        snapshot_taken: bool,
    },
    ResizeNote {
        id: NoteId,
        handle: ResizeHandle,
        orig_rect: Rect,
        start_world: Vec2,
        snapshot_taken: bool,
    },
    DrawTransition {
        source: Endpoint,
        start_world: Vec2,
        current_world: Vec2,
        from_border: bool,
    },
    DrawState {
        start_world: Vec2,
        current_world: Vec2,
        parallel: bool,
    },
    Marquee {
        start_world: Vec2,
        current_world: Vec2,
    },
    ReconnectTransition {
        id: TransitionId,
        is_source: bool,
        current_world: Vec2,
    },
    MinimapPan,
    RightClickPending {
        start_screen: Vec2,
        start_pan: Vec2,
        moved: bool,
        dup_state: Option<StateId>,
    },
}

pub struct CanvasController {
    pub pan: Vec2,
    pub zoom: f32,
    pub snap_to_grid: bool,
    pub tool: ToolMode,
    pub selection: Selection,
    pub multi_selected: HashSet<StateId>,
    pub view_root: Option<StateId>,
    pub show_coverage: bool,
    pub context_menu: Option<ContextMenuState>,
    pub hovered_border: Option<(StateId, Vec2)>,
    pub space_held: bool,
    pub space_panned: bool,
    pub drag: DragOp,
    pub last_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for CanvasController {
    fn default() -> Self {
        Self {
            pan: Vec2::new(40.0, 40.0),
            zoom: 1.0,
            snap_to_grid: true,
            tool: ToolMode::Select,
            selection: Selection::None,
            multi_selected: HashSet::new(),
            view_root: None,
            show_coverage: false,
            context_menu: None,
            hovered_border: None,
            space_held: false,
            space_panned: false,
            drag: DragOp::None,
            last_bounds: Rc::new(Cell::new(Bounds::default())),
        }
    }
}

impl CanvasController {
    pub fn screen_to_world(&self, p: Point<Pixels>) -> Vec2 {
        let b = self.last_bounds.get();
        let lx = theme::px_f(p.x) - theme::px_f(b.origin.x);
        let ly = theme::px_f(p.y) - theme::px_f(b.origin.y);
        Vec2::new((lx - self.pan.x) / self.zoom, (ly - self.pan.y) / self.zoom)
    }

    pub fn screen_local(&self, p: Point<Pixels>) -> Vec2 {
        let b = self.last_bounds.get();
        Vec2::new(
            theme::px_f(p.x) - theme::px_f(b.origin.x),
            theme::px_f(p.y) - theme::px_f(b.origin.y),
        )
    }

    pub fn snap(&self, v: f32, grid_size: f32) -> f32 {
        if self.snap_to_grid {
            let g = grid_size.max(5.0);
            (v / g).round() * g
        } else {
            v
        }
    }

    pub fn is_state_visible(&self, chart: &Chart, sid: StateId) -> bool {
        match self.view_root {
            None => true,
            Some(root) => sid != root && chart.is_ancestor(root, sid),
        }
    }

    pub fn is_junction_visible(&self, chart: &Chart, jid: JunctionId) -> bool {
        match self.view_root {
            None => true,
            Some(root) => chart
                .junction(jid)
                .is_some_and(|j| j.parent.is_some_and(|pid| chart.is_ancestor(root, pid))),
        }
    }

    pub fn is_endpoint_visible(&self, chart: &Chart, ep: Endpoint) -> bool {
        match ep {
            Endpoint::State(sid) => self.is_state_visible(chart, sid),
            Endpoint::Junction(jid) => self.is_junction_visible(chart, jid),
        }
    }

    pub fn is_transition_visible(&self, chart: &Chart, tr: &Transition) -> bool {
        let src_ok = tr.source.is_none_or(|ep| self.is_endpoint_visible(chart, ep));
        src_ok && self.is_endpoint_visible(chart, tr.target)
    }

    pub fn deepest_visible_state_containing(&self, chart: &Chart, p: Vec2) -> Option<StateId> {
        let mut best: Option<((usize, u32, StateId), StateId)> = None;
        for st in &chart.states {
            if !self.is_state_visible(chart, st.id) {
                continue;
            }
            if st.rect.contains(p) {
                let key = (chart.depth_of(st.id), st.execution_order, st.id);
                if best.is_none_or(|(bk, _)| key >= bk) {
                    best = Some((key, st.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    pub fn fit_to_chart(&mut self, chart: &Chart) {
        let b = self.last_bounds.get();
        let vw = theme::px_f(b.size.width).max(600.0);
        let vh = theme::px_f(b.size.height).max(400.0);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for s in &chart.states {
            if !self.is_state_visible(chart, s.id) {
                continue;
            }
            min_x = min_x.min(s.rect.x);
            min_y = min_y.min(s.rect.y);
            max_x = max_x.max(s.rect.right());
            max_y = max_y.max(s.rect.bottom());
        }
        for j in &chart.junctions {
            if !self.is_junction_visible(chart, j.id) {
                continue;
            }
            min_x = min_x.min(j.pos.x - 20.0);
            min_y = min_y.min(j.pos.y - 20.0);
            max_x = max_x.max(j.pos.x + 20.0);
            max_y = max_y.max(j.pos.y + 20.0);
        }
        if !min_x.is_finite() {
            self.pan = Vec2::new(40.0, 40.0);
            self.zoom = 1.0;
            return;
        }
        let cw = (max_x - min_x).max(100.0);
        let ch = (max_y - min_y).max(100.0);
        let pad = 60.0;
        let zx = (vw - pad * 2.0) / cw;
        let zy = (vh - pad * 2.0) / ch;
        self.zoom = zx.min(zy).clamp(0.35, 1.35);
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        self.pan = Vec2::new(vw * 0.5 - cx * self.zoom, vh * 0.5 - cy * self.zoom);
    }

    fn hit_test_rect_handles(&self, r: Rect, world: Vec2) -> Option<ResizeHandle> {
        let tol = 8.0 / self.zoom;
        let mx = r.x + r.w * 0.5;
        let my = r.y + r.h * 0.5;
        let handles = [
            (ResizeHandle::Nw, Vec2::new(r.x, r.y)),
            (ResizeHandle::N, Vec2::new(mx, r.y)),
            (ResizeHandle::Ne, Vec2::new(r.right(), r.y)),
            (ResizeHandle::E, Vec2::new(r.right(), my)),
            (ResizeHandle::Se, Vec2::new(r.right(), r.bottom())),
            (ResizeHandle::S, Vec2::new(mx, r.bottom())),
            (ResizeHandle::Sw, Vec2::new(r.x, r.bottom())),
            (ResizeHandle::W, Vec2::new(r.x, my)),
        ];
        for (h, pos) in handles {
            if (world.x - pos.x).abs() <= tol && (world.y - pos.y).abs() <= tol {
                return Some(h);
            }
        }
        None
    }

    pub fn hit_test_resize_handle(&self, chart: &Chart, world: Vec2) -> Option<(StateId, ResizeHandle)> {
        let Selection::State(sid) = self.selection else {
            return None;
        };
        let st = chart.state(sid)?;
        self.hit_test_rect_handles(st.rect, world).map(|h| (sid, h))
    }

    pub fn hit_test_note(&self, chart: &Chart, world: Vec2) -> Option<NoteId> {
        for n in chart.notes.iter().rev() {
            if let Some(root) = self.view_root {
                if !n.parent.is_some_and(|p| chart.is_ancestor(root, p)) {
                    continue;
                }
            }
            if n.rect.contains(world) {
                return Some(n.id);
            }
        }
        None
    }

    pub fn hit_test_note_resize_handle(&self, chart: &Chart, world: Vec2) -> Option<(NoteId, ResizeHandle)> {
        let Selection::Note(nid) = self.selection else {
            return None;
        };
        let note = chart.note(nid)?;
        self.hit_test_rect_handles(note.rect, world).map(|h| (nid, h))
    }

    pub fn hit_test_transition_ctrl(&self, chart: &Chart, world: Vec2) -> Option<TransitionId> {
        let Selection::Transition(tid) = self.selection else {
            return None;
        };
        let tr = chart.transition(tid)?;
        let geom = compute_transition_geom(chart, tr)?;
        let tol = 10.0 / self.zoom;
        if (world.x - geom.ctrl.x).abs() <= tol && (world.y - geom.ctrl.y).abs() <= tol {
            Some(tid)
        } else {
            None
        }
    }

    pub fn hit_test_transition_endpoint_handle(
        &self,
        chart: &Chart,
        world: Vec2,
    ) -> Option<(TransitionId, bool)> {
        let Selection::Transition(tid) = self.selection else {
            return None;
        };
        let tr = chart.transition(tid)?;
        let geom = compute_transition_geom(chart, tr)?;
        let tol = 9.0 / self.zoom;
        if world.sub(geom.p1).len() <= tol {
            return Some((tid, false));
        }
        if tr.source.is_some() && world.sub(geom.p0).len() <= tol {
            return Some((tid, true));
        }
        None
    }

    pub fn minimap_rect(&self) -> Option<Rect> {
        let b = self.last_bounds.get();
        minimap_rect_for_size(theme::px_f(b.size.width), theme::px_f(b.size.height))
    }

    pub fn minimap_local_to_world(&self, chart: &Chart, local: Vec2) -> Option<Vec2> {
        let mm = self.minimap_rect()?;
        if !mm.contains(local) {
            return None;
        }
        let world_bounds = minimap_world_bounds(chart, self.view_root);
        let (scale, ox, oy) = minimap_transform(mm, world_bounds);
        let wx = world_bounds.x + (local.x - ox) / scale;
        let wy = world_bounds.y + (local.y - oy) / scale;
        Some(Vec2::new(wx, wy))
    }

    pub fn minimap_local_to_world_clamped(&self, chart: &Chart, local: Vec2) -> Option<Vec2> {
        let mm = self.minimap_rect()?;
        let clamped = Vec2::new(
            local.x.clamp(mm.x, mm.x + mm.w),
            local.y.clamp(mm.y, mm.y + mm.h),
        );
        let world_bounds = minimap_world_bounds(chart, self.view_root);
        let (scale, ox, oy) = minimap_transform(mm, world_bounds);
        let wx = world_bounds.x + (clamped.x - ox) / scale;
        let wy = world_bounds.y + (clamped.y - oy) / scale;
        Some(Vec2::new(wx, wy))
    }

    pub fn hit_test_transition_label(&self, chart: &Chart, world: Vec2) -> Option<TransitionId> {
        let inv_zoom = 1.0 / self.zoom.max(0.5);
        for tr in chart.transitions.iter().rev() {
            if !self.is_transition_visible(chart, tr) || tr.label.trim().is_empty() {
                continue;
            }
            if let Some(geom) = compute_transition_geom(chart, tr) {
                let mid = eval_quad_bezier(geom.p0, geom.ctrl, geom.p1, 0.5).add(tr.label_offset);
                let half_w = (tr.label.len() as f32 * 3.5 + 12.0).max(24.0) * inv_zoom;
                let half_h = 12.0 * inv_zoom;
                if (world.x - mid.x).abs() <= half_w && (world.y - mid.y).abs() <= half_h {
                    return Some(tr.id);
                }
            }
        }
        None
    }

    pub fn states_in_world_rect(&self, chart: &Chart, rect: Rect) -> Vec<StateId> {
        let norm = Rect::new(
            rect.x.min(rect.x + rect.w),
            rect.y.min(rect.y + rect.h),
            rect.w.abs(),
            rect.h.abs(),
        );
        chart
            .states
            .iter()
            .filter(|st| {
                if let Some(root) = self.view_root {
                    if st.id == root || !chart.is_ancestor(root, st.id) {
                        return false;
                    }
                }
                st.rect.intersects(norm)
            })
            .map(|st| st.id)
            .collect()
    }

    pub fn hit_test_junction(&self, chart: &Chart, world: Vec2) -> Option<JunctionId> {
        let tol = 15.0 / self.zoom.max(0.5);
        for j in chart.junctions.iter().rev() {
            if !self.is_junction_visible(chart, j.id) {
                continue;
            }
            if world.sub(j.pos).len() <= tol {
                return Some(j.id);
            }
        }
        None
    }

    pub fn hit_test_transition(&self, chart: &Chart, world: Vec2) -> Option<TransitionId> {
        let tol = 10.0 / self.zoom.max(0.5);
        for tr in chart.transitions.iter().rev() {
            if !self.is_transition_visible(chart, tr) {
                continue;
            }
            if let Some(geom) = compute_transition_geom(chart, tr) {
                let mut prev = geom.p0;
                for i in 1..=32 {
                    let t = i as f32 / 32.0;
                    let curr = eval_quad_bezier(geom.p0, geom.ctrl, geom.p1, t);
                    if dist_to_segment(world, prev, curr) <= tol {
                        return Some(tr.id);
                    }
                    prev = curr;
                }
                if !tr.label.is_empty() {
                    let mid = eval_quad_bezier(geom.p0, geom.ctrl, geom.p1, 0.5).add(tr.label_offset);
                    let inv_zoom = 1.0 / self.zoom.max(0.5);
                    let half_w = (tr.label.len() as f32 * 3.5 + 12.0).max(24.0) * inv_zoom;
                    let half_h = 12.0 * inv_zoom;
                    if (world.x - mid.x).abs() <= half_w && (world.y - mid.y).abs() <= half_h {
                        return Some(tr.id);
                    }
                }
            }
        }
        None
    }

    pub fn hit_test_endpoint(&self, chart: &Chart, world: Vec2) -> Option<Endpoint> {
        if let Some(jid) = self.hit_test_junction(chart, world) {
            return Some(Endpoint::Junction(jid));
        }
        self.deepest_visible_state_containing(chart, world)
            .map(Endpoint::State)
    }

    pub fn hit_test_state_border(&self, chart: &Chart, world: Vec2) -> Option<StateId> {
        let outer = 6.0 / self.zoom;
        let inner = 8.0 / self.zoom;
        for st in chart.states_sorted_by_depth().into_iter().rev() {
            if !self.is_state_visible(chart, st.id) {
                continue;
            }
            let r = st.rect;
            let in_outer = world.x >= r.x - outer
                && world.x <= r.right() + outer
                && world.y >= r.y - outer
                && world.y <= r.bottom() + outer;
            if !in_outer {
                continue;
            }
            let in_inner = r.w > inner * 2.0
                && r.h > inner * 2.0
                && world.x > r.x + inner
                && world.x < r.right() - inner
                && world.y > r.y + inner
                && world.y < r.bottom() - inner;
            if in_inner {
                return None;
            }
            return Some(st.id);
        }
        None
    }
}

fn nearest_rect_edge_point(r: Rect, p: Vec2) -> Vec2 {
    let x = p.x.clamp(r.x, r.right());
    let y = p.y.clamp(r.y, r.bottom());
    let d_left = (x - r.x).abs();
    let d_right = (r.right() - x).abs();
    let d_top = (y - r.y).abs();
    let d_bottom = (r.bottom() - y).abs();
    let min_d = d_left.min(d_right).min(d_top).min(d_bottom);
    if (min_d - d_left).abs() < 1e-4 {
        Vec2::new(r.x, y)
    } else if (min_d - d_right).abs() < 1e-4 {
        Vec2::new(r.right(), y)
    } else if (min_d - d_top).abs() < 1e-4 {
        Vec2::new(x, r.y)
    } else {
        Vec2::new(x, r.bottom())
    }
}

pub struct TransitionGeom {
    pub p0: Vec2,
    pub ctrl: Vec2,
    pub p1: Vec2,
    pub is_default: bool,
}

fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b.sub(a);
    let len_sq = ab.x * ab.x + ab.y * ab.y;
    if len_sq <= 1e-6 {
        return p.sub(a).len();
    }
    let ap = p.sub(a);
    let t = ((ap.x * ab.x + ap.y * ab.y) / len_sq).clamp(0.0, 1.0);
    let proj = a.add(ab.scale(t));
    p.sub(proj).len()
}

fn eval_quad_bezier(p0: Vec2, ctrl: Vec2, p1: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    Vec2::new(
        u * u * p0.x + 2.0 * u * t * ctrl.x + t * t * p1.x,
        u * u * p0.y + 2.0 * u * t * ctrl.y + t * t * p1.y,
    )
}

fn endpoint_border_point(chart: &Chart, ep: Endpoint, toward: Vec2) -> Option<Vec2> {
    match ep {
        Endpoint::State(sid) => Some(chart.state(sid)?.rect.clamp_to_border(toward)),
        Endpoint::Junction(jid) => {
            let j = chart.junction(jid)?;
            let r = match j.kind {
                JunctionKind::Connective => 10.0,
                JunctionKind::History | JunctionKind::DeepHistory => 12.0,
            };
            let dir = toward.sub(j.pos).normalized();
            Some(j.pos.add(dir.scale(r)))
        }
    }
}

pub fn compute_transition_geom(chart: &Chart, tr: &Transition) -> Option<TransitionGeom> {
    match tr.source {
        None => {
            let dst_anchor = match tr.target {
                Endpoint::State(sid) => {
                    let r = chart.state(sid)?.rect;
                    Vec2::new(r.x + (r.w * 0.25).min(28.0), r.y)
                }
                Endpoint::Junction(jid) => {
                    let j = chart.junction(jid)?;
                    Vec2::new(j.pos.x, j.pos.y - 10.0)
                }
            };
            let p0 = dst_anchor.add(Vec2::new(-26.0, -30.0));
            let mid = p0.add(dst_anchor).scale(0.5);
            let ctrl = mid.add(Vec2::new(-4.0, 12.0)).add(tr.ctrl_offset);
            Some(TransitionGeom {
                p0,
                ctrl,
                p1: dst_anchor,
                is_default: true,
            })
        }
        Some(src) if src == tr.target => {
            // Self-transition loop on right edge
            let (p0, p1, base_ctrl) = match src {
                Endpoint::State(sid) => {
                    let r = chart.state(sid)?.rect;
                    let a = Vec2::new(r.right(), r.y + r.h * 0.28);
                    let b = Vec2::new(r.right(), r.y + r.h * 0.72);
                    let c = Vec2::new(r.right() + 55.0, r.y + r.h * 0.5);
                    (a, b, c)
                }
                Endpoint::Junction(jid) => {
                    let p = chart.junction(jid)?.pos;
                    (
                        Vec2::new(p.x + 10.0, p.y - 4.0),
                        Vec2::new(p.x + 10.0, p.y + 4.0),
                        Vec2::new(p.x + 48.0, p.y),
                    )
                }
            };
            Some(TransitionGeom {
                p0,
                ctrl: base_ctrl.add(tr.ctrl_offset),
                p1,
                is_default: false,
            })
        }
        Some(src) => {
            let c0 = chart.endpoint_pos(src)?;
            let c1 = chart.endpoint_pos(tr.target)?;
            let mid = c0.add(c1).scale(0.5);
            let ctrl = mid.add(tr.ctrl_offset);
            let p0 = endpoint_border_point(chart, src, ctrl)?;
            let p1 = endpoint_border_point(chart, tr.target, ctrl)?;
            Some(TransitionGeom {
                p0,
                ctrl,
                p1,
                is_default: false,
            })
        }
    }
}

pub fn render_chart_canvas(
    chart: &Chart,
    sim: &SimState,
    ctrl: &CanvasController,
    settings: &AppSettings,
) -> impl IntoElement {
    let chart = chart.clone();
    let active_states = sim.active_states.clone();
    let state_ticks = sim.state_ticks.clone();
    let fired_transitions = sim.last_fired_transitions.clone();
    let visited_junctions = sim.last_visited_junctions.clone();
    let visited_states = sim.visited_states.clone();
    let fired_transitions_all = sim.fired_transitions_all.clone();
    let pan = ctrl.pan;
    let zoom = ctrl.zoom;
    let selection = ctrl.selection;
    let multi_selected = ctrl.multi_selected.clone();
    let view_root = ctrl.view_root;
    let show_coverage = ctrl.show_coverage;
    let hovered_border = ctrl.hovered_border;
    let drag = ctrl.drag.clone();
    let bounds_cell = ctrl.last_bounds.clone();
    let settings = settings.clone();

    canvas(
        move |bounds, _, _| {
            bounds_cell.set(bounds);
        },
        move |bounds, _, window, cx| {
            let p = theme::palette();
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let origin = bounds.origin;
                let w2s = |w: Vec2| -> Point<Pixels> {
                    point(
                        origin.x + px(w.x * zoom + pan.x),
                        origin.y + px(w.y * zoom + pan.y),
                    )
                };

                let state_visible = |sid: StateId| -> bool {
                    match view_root {
                        None => true,
                        Some(root) => sid != root && chart.is_ancestor(root, sid),
                    }
                };
                let parent_visible = |parent: Option<StateId>| -> bool {
                    match view_root {
                        None => true,
                        Some(root) => parent.is_some_and(|pid| chart.is_ancestor(root, pid)),
                    }
                };
                let endpoint_visible = |ep: Endpoint| -> bool {
                    match ep {
                        Endpoint::State(sid) => state_visible(sid),
                        Endpoint::Junction(jid) => {
                            chart.junction(jid).is_some_and(|j| parent_visible(j.parent))
                        }
                    }
                };

                // 1. Background & Grid
                window.paint_quad(fill(bounds, theme::c(p.bg_canvas)));
                if settings.show_grid {
                    paint_grid(bounds, pan, zoom, settings.grid_size, window);
                }

                // 2. Hierarchical States (parent before child)
                for st in chart.states_sorted_by_depth() {
                    if !state_visible(st.id) {
                        continue;
                    }
                    let is_active = active_states.contains(&st.id);
                    let is_selected = selection == Selection::State(st.id);
                    let is_multi = multi_selected.contains(&st.id);
                    let coverage = show_coverage.then(|| visited_states.contains(&st.id));
                    let ticks = state_ticks.get(&st.id).copied().unwrap_or(0);
                    paint_state(
                        st,
                        is_active,
                        is_selected,
                        is_multi,
                        coverage,
                        ticks,
                        zoom,
                        settings.animate_active_states,
                        settings.show_state_actions,
                        &w2s,
                        window,
                        cx,
                    );
                }

                // 3. Transitions
                for tr in &chart.transitions {
                    if !tr.source.map_or(true, endpoint_visible) || !endpoint_visible(tr.target) {
                        continue;
                    }
                    let is_fired = fired_transitions.contains(&tr.id);
                    let is_selected = selection == Selection::Transition(tr.id);
                    let coverage = show_coverage.then(|| fired_transitions_all.contains(&tr.id));
                    let sibling_count = tr.source.map_or(0, |src| {
                        chart.transitions.iter().filter(|t| t.source == Some(src)).count()
                    });
                    paint_transition(
                        &chart,
                        tr,
                        is_fired,
                        is_selected,
                        coverage,
                        settings.show_transition_priorities && sibling_count > 1,
                        zoom,
                        &w2s,
                        window,
                        cx,
                    );
                }

                // 4. Junctions
                for j in &chart.junctions {
                    if !parent_visible(j.parent) {
                        continue;
                    }
                    let is_visited = visited_junctions.contains(&j.id);
                    let is_selected = selection == Selection::Junction(j.id);
                    paint_junction(j.pos, j.kind, is_visited, is_selected, zoom, &w2s, window, cx);
                }

                // 5. Annotation Notes
                for note in &chart.notes {
                    if !parent_visible(note.parent) {
                        continue;
                    }
                    let is_selected = selection == Selection::Note(note.id);
                    paint_note(note, is_selected, zoom, &w2s, window, cx);
                }

                // 6. Interactive Creation & Marquee Previews
                match &drag {
                    DragOp::DrawTransition {
                        source,
                        start_world,
                        current_world,
                        from_border,
                    } => {
                        if !from_border || current_world.sub(*start_world).len() * zoom >= 6.0 {
                            if let Some(p0) = endpoint_border_point(&chart, *source, *current_world) {
                                let s0 = w2s(p0);
                                let s1 = w2s(*current_world);
                                let mut pb = PathBuilder::stroke(px(2.0)).dash_array(&[px(6.0), px(4.0)]);
                                pb.move_to(s0);
                                pb.line_to(s1);
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, theme::c(p.accent_blue));
                                }
                                paint_arrowhead(s0, s1, 10.0, theme::c(p.accent_blue).into(), window);
                            }
                        }
                    }
                    DragOp::DrawState {
                        start_world,
                        current_world,
                        parallel,
                    } => {
                        let x = start_world.x.min(current_world.x);
                        let y = start_world.y.min(current_world.y);
                        let w = (start_world.x - current_world.x).abs().max(20.0);
                        let h = (start_world.y - current_world.y).abs().max(20.0);
                        let p0 = w2s(Vec2::new(x, y));
                        let p1 = w2s(Vec2::new(x + w, y + h));
                        let b = Bounds::from_corners(p0, p1);
                        let col = if *parallel {
                            theme::c(p.accent_parallel)
                        } else {
                            theme::c(p.accent_blue)
                        };
                        window.paint_quad(quad(
                            b,
                            Corners::all(px(6.0)),
                            theme::hsla_alpha(p.accent_blue, 0.12),
                            Edges::all(px(1.5)),
                            col,
                            Default::default(),
                        ));
                    }
                    DragOp::Marquee {
                        start_world,
                        current_world,
                    } => {
                        let p0 = w2s(*start_world);
                        let p1 = w2s(*current_world);
                        let b = Bounds::from_corners(p0, p1);
                        window.paint_quad(quad(
                            b,
                            Corners::all(px(2.0)),
                            theme::hsla_alpha(p.accent_blue, 0.12),
                            Edges::all(px(1.5)),
                            theme::c(p.accent_blue),
                            Default::default(),
                        ));
                    }
                    DragOp::ReconnectTransition {
                        id,
                        is_source,
                        current_world,
                    } => {
                        if let Some(tr) = chart.transition(*id) {
                            if let Some(geom) = compute_transition_geom(&chart, tr) {
                                let (s0, s1) = if *is_source {
                                    (w2s(*current_world), w2s(geom.p1))
                                } else {
                                    (w2s(geom.p0), w2s(*current_world))
                                };
                                let mut pb =
                                    PathBuilder::stroke(px(2.0)).dash_array(&[px(6.0), px(4.0)]);
                                pb.move_to(s0);
                                pb.line_to(s1);
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, theme::c(p.accent_blue));
                                }
                                paint_arrowhead(
                                    s0,
                                    s1,
                                    10.0,
                                    theme::c(p.accent_blue).into(),
                                    window,
                                );
                            }
                        }
                    }
                    DragOp::None => {
                        if let Some((sid, wpos)) = hovered_border {
                            if state_visible(sid) {
                                if let Some(st) = chart.state(sid) {
                                    let edge_pt = nearest_rect_edge_point(st.rect, wpos);
                                    let sp = w2s(edge_pt);
                                    let r = px(5.5);
                                    window.paint_quad(quad(
                                        Bounds::new(point(sp.x - r, sp.y - r), size(r * 2.0, r * 2.0)),
                                        Corners::all(r),
                                        theme::c(p.accent_blue),
                                        Edges::all(px(1.5)),
                                        theme::c(p.bg_app),
                                        Default::default(),
                                    ));
                                }
                            }
                        }
                    }
                    _ => {}
                }

                // 7. Canvas Minimap
                if settings.show_minimap {
                    let vw = theme::px_f(bounds.size.width);
                    let vh = theme::px_f(bounds.size.height);
                    if let Some(mm) = minimap_rect_for_size(vw, vh) {
                        paint_minimap(
                            &chart,
                            &active_states,
                            selection,
                            view_root,
                            pan,
                            zoom,
                            bounds,
                            mm,
                            window,
                        );
                    }
                }
            });
        },
    )
    .size_full()
}

fn paint_grid(
    bounds: Bounds<Pixels>,
    pan: Vec2,
    zoom: f32,
    grid_size: f32,
    window: &mut Window,
) {
    let p = theme::palette();
    let minor_world = grid_size.max(5.0);
    let major_world = minor_world * 5.0;
    let step = minor_world * zoom;
    if step < 6.0 {
        return;
    }
    let start_x = (theme::px_f(bounds.left()) + (pan.x % step)) - step;
    let start_y = (theme::px_f(bounds.top()) + (pan.y % step)) - step;
    let major = major_world * zoom;

    let mut x = start_x;
    while x < theme::px_f(bounds.right()) {
        let world_x = ((x - theme::px_f(bounds.left()) - pan.x) / zoom).round();
        let is_major =
            (world_x / major_world - (world_x / major_world).round()).abs() * major_world < 0.5
                && major >= 25.0;
        let col = if is_major {
            theme::hsla_alpha(p.border_subtle, 0.55)
        } else {
            theme::hsla_alpha(p.border_subtle, 0.22)
        };
        window.paint_quad(fill(
            Bounds::new(point(px(x), bounds.top()), size(px(1.0), bounds.size.height)),
            col,
        ));
        x += step;
    }
    let mut y = start_y;
    while y < theme::px_f(bounds.bottom()) {
        let world_y = ((y - theme::px_f(bounds.top()) - pan.y) / zoom).round();
        let is_major =
            (world_y / major_world - (world_y / major_world).round()).abs() * major_world < 0.5
                && major >= 25.0;
        let col = if is_major {
            theme::hsla_alpha(p.border_subtle, 0.55)
        } else {
            theme::hsla_alpha(p.border_subtle, 0.22)
        };
        window.paint_quad(fill(
            Bounds::new(point(bounds.left(), px(y)), size(bounds.size.width, px(1.0))),
            col,
        ));
        y += step;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_state(
    st: &crate::model::StateNode,
    is_active: bool,
    is_selected: bool,
    is_multi_selected: bool,
    coverage: Option<bool>,
    ticks: u64,
    zoom: f32,
    animate_active_states: bool,
    show_state_actions: bool,
    w2s: &impl Fn(Vec2) -> Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let p = theme::palette();
    let tl = w2s(Vec2::new(st.rect.x, st.rect.y));
    let br = w2s(Vec2::new(st.rect.right(), st.rect.bottom()));
    let box_bounds = Bounds::from_corners(tl, br);
    let radius = if st.decomposition == Decomposition::Parallel {
        px(0.0)
    } else {
        px(8.0 * zoom)
    };
    let active_visual = is_active && animate_active_states;

    // Active glow halo
    if active_visual {
        let halo_bounds = Bounds::from_corners(
            point(tl.x - px(4.0), tl.y - px(4.0)),
            point(br.x + px(4.0), br.y + px(4.0)),
        );
        window.paint_quad(quad(
            halo_bounds,
            Corners::all(radius + px(3.0)),
            theme::hsla_alpha(p.accent_active, 0.16),
            Edges::all(px(2.0)),
            theme::hsla_alpha(p.accent_blue, 0.45),
            Default::default(),
        ));
    }

    let bg = if active_visual {
        theme::c(p.state_active_fill)
    } else {
        theme::c(p.state_fill)
    };
    let header_bg = if active_visual {
        theme::c(p.state_active_header)
    } else {
        theme::c(p.state_header_fill)
    };

    // Main state fill
    window.paint_quad(quad(
        box_bounds,
        Corners::all(radius),
        bg,
        Edges::all(px(0.0)),
        gpui::transparent_black(),
        Default::default(),
    ));

    // Header band
    let header_h = px((24.0 * zoom).clamp(16.0, theme::px_f(box_bounds.size.height)));
    let header_bounds = Bounds::new(box_bounds.origin, size(box_bounds.size.width, header_h));
    window.paint_quad(quad(
        header_bounds,
        Corners {
            top_left: radius,
            top_right: radius,
            bottom_left: px(0.0),
            bottom_right: px(0.0),
        },
        header_bg,
        Edges::all(px(0.0)),
        gpui::transparent_black(),
        Default::default(),
    ));

    // Header divider line
    window.paint_quad(fill(
        Bounds::new(
            point(box_bounds.left(), box_bounds.top() + header_h),
            size(box_bounds.size.width, px(1.0)),
        ),
        if active_visual {
            theme::hsla_alpha(p.accent_blue, 0.55)
        } else {
            theme::c(p.border_subtle)
        },
    ));

    // Multi-selection outline
    if is_multi_selected && !is_selected {
        let multi_bounds = Bounds::from_corners(
            point(tl.x - px(3.0), tl.y - px(3.0)),
            point(br.x + px(3.0), br.y + px(3.0)),
        );
        window.paint_quad(quad(
            multi_bounds,
            Corners::all(radius + px(2.0)),
            theme::hsla_alpha(p.accent_blue, 0.08),
            Edges::all(px(1.8)),
            theme::c(p.accent_blue),
            Default::default(),
        ));
    }

    // Border (solid for Exclusive OR, dashed for Parallel AND)
    let border_col: gpui::Hsla = if is_selected || is_multi_selected {
        theme::c(p.accent_blue)
    } else if active_visual {
        theme::c(p.accent_blue)
    } else if let Some(visited) = coverage {
        if visited {
            theme::c(0x10b981)
        } else {
            theme::hsla_alpha(0xf43f5e, 0.55)
        }
    } else if st.decomposition == Decomposition::Parallel {
        theme::c(p.accent_parallel)
    } else {
        theme::c(p.border_strong)
    };
    let border_w = if is_selected || is_multi_selected || active_visual || coverage.is_some() {
        2.2
    } else {
        1.5
    };

    if st.decomposition == Decomposition::Parallel {
        let mut pb = PathBuilder::stroke(px(border_w)).dash_array(&[px(7.0 * zoom), px(4.0 * zoom)]);
        let x0 = box_bounds.left();
        let y0 = box_bounds.top();
        let x1 = box_bounds.right();
        let y1 = box_bounds.bottom();
        pb.move_to(point(x0, y0));
        pb.line_to(point(x1, y0));
        pb.line_to(point(x1, y1));
        pb.line_to(point(x0, y1));
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, border_col);
        }
    } else {
        window.paint_quad(quad(
            box_bounds,
            Corners::all(radius),
            gpui::transparent_black(),
            Edges::all(px(border_w)),
            border_col,
            Default::default(),
        ));
    }

    // State Name + Badges inside clipped box
    window.with_content_mask(Some(ContentMask { bounds: box_bounds }), |window| {
        if st.breakpoint {
            let bp_r = px(4.5 * zoom);
            let bp_cx = box_bounds.left() + px(8.0 * zoom) + bp_r;
            let bp_cy = box_bounds.top() + header_h * 0.5;
            window.paint_quad(quad(
                Bounds::new(point(bp_cx - bp_r, bp_cy - bp_r), size(bp_r * 2.0, bp_r * 2.0)),
                Corners::all(bp_r),
                theme::c(p.breakpoint_red),
                Edges::all(px(0.0)),
                gpui::transparent_black(),
                Default::default(),
            ));
        }

        let style = window.text_style();
        let title_size = px((12.5 * zoom).clamp(9.0, 18.0));
        let title_str = if st.is_subchart {
            format!("⊞ {}", st.name)
        } else {
            st.name.clone()
        }
        .replace(['\r', '\n'], " ");
        let title_text = SharedString::from(title_str);
        let run = TextRun {
            len: title_text.len(),
            font: style.font(),
            color: theme::c(p.text_primary).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window
            .text_system()
            .shape_line(title_text, title_size, &[run], None);
        let title_x_offset = if st.breakpoint {
            20.0 * zoom
        } else {
            8.0 * zoom
        };
        let title_pos = point(
            box_bounds.left() + px(title_x_offset),
            box_bounds.top() + px(4.0 * zoom),
        );
        let _ = shaped.paint(title_pos, header_h, window, cx);

        // Right-side indicators: exit_breakpoint ("E" red dot), coverage badge, active ticks / execution order
        let mut right_cursor = box_bounds.right() - px(8.0 * zoom);
        if st.exit_breakpoint {
            let ebp_r = px(5.5 * zoom);
            let ebp_cx = right_cursor - ebp_r;
            let ebp_cy = box_bounds.top() + header_h * 0.5;
            window.paint_quad(quad(
                Bounds::new(
                    point(ebp_cx - ebp_r, ebp_cy - ebp_r),
                    size(ebp_r * 2.0, ebp_r * 2.0),
                ),
                Corners::all(ebp_r),
                theme::c(p.breakpoint_red),
                Edges::all(px(0.0)),
                gpui::transparent_black(),
                Default::default(),
            ));
            let e_txt = SharedString::from("E");
            let e_size = px((8.5 * zoom).clamp(6.5, 11.5));
            let e_run = TextRun {
                len: e_txt.len(),
                font: style.font(),
                color: theme::c(0xffffff).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let e_shaped = window
                .text_system()
                .shape_line(e_txt, e_size, &[e_run], None);
            let _ = e_shaped.paint(
                point(ebp_cx - e_shaped.width * 0.5, ebp_cy - e_size * 0.65),
                header_h,
                window,
                cx,
            );
            right_cursor = ebp_cx - ebp_r - px(6.0 * zoom);
        }

        if let Some(visited) = coverage {
            let (cov_str, cov_col) = if visited {
                ("✓", theme::c(0x10b981))
            } else {
                ("✗", theme::hsla_alpha(0xf43f5e, 0.85))
            };
            let c_txt = SharedString::from(cov_str);
            let c_size = px((10.0 * zoom).clamp(8.0, 14.0));
            let c_run = TextRun {
                len: c_txt.len(),
                font: style.font(),
                color: cov_col.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let c_shaped = window
                .text_system()
                .shape_line(c_txt, c_size, &[c_run], None);
            let cx_pos = right_cursor - c_shaped.width;
            let cy_pos = box_bounds.top() + px(5.0 * zoom);
            let _ = c_shaped.paint(point(cx_pos, cy_pos), header_h, window, cx);
            right_cursor = cx_pos - px(6.0 * zoom);
        }

        if is_active {
            let badge_txt = SharedString::from(format!("● {}t", ticks));
            let b_size = px((10.0 * zoom).clamp(8.0, 14.0));
            let b_run = TextRun {
                len: badge_txt.len(),
                font: style.font(),
                color: theme::c(p.accent_success).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let b_shaped = window
                .text_system()
                .shape_line(badge_txt, b_size, &[b_run], None);
            let bx = right_cursor - b_shaped.width;
            let by = box_bounds.top() + px(5.0 * zoom);
            let _ = b_shaped.paint(point(bx, by), header_h, window, cx);
        } else if st.decomposition == Decomposition::Parallel || st.parent.is_none() {
            let ord_txt = SharedString::from(format!("#{}", st.execution_order));
            let o_size = px((10.0 * zoom).clamp(8.0, 13.0));
            let o_run = TextRun {
                len: ord_txt.len(),
                font: style.font(),
                color: theme::c(p.text_muted).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let o_shaped = window
                .text_system()
                .shape_line(ord_txt, o_size, &[o_run], None);
            let ox = right_cursor - o_shaped.width;
            let oy = box_bounds.top() + px(5.0 * zoom);
            let _ = o_shaped.paint(point(ox, oy), header_h, window, cx);
        }

        // State Actions body
        if show_state_actions && !st.actions_text.trim().is_empty() && zoom >= 0.45 {
            let act_size = px((10.5 * zoom).clamp(8.0, 14.0));
            let lh = px(14.5 * zoom);
            let mut y_off = box_bounds.top() + header_h + px(5.0 * zoom);
            let mut mono_font = style.font();
            mono_font.family = theme::MONO_FONT.into();

            for line in st.actions_text.lines().take(6) {
                if y_off + lh > box_bounds.bottom() {
                    break;
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let lower = trimmed.to_ascii_lowercase();
                let col = if lower.starts_with("entry:") || lower.starts_with("en:") {
                    theme::c(p.accent_success)
                } else if lower.starts_with("during:") || lower.starts_with("du:") {
                    theme::c(p.accent_blue)
                } else if lower.starts_with("exit:") || lower.starts_with("ex:") {
                    theme::c(p.accent_danger)
                } else if lower.starts_with("on ") {
                    theme::c(p.accent_warning)
                } else {
                    theme::c(p.text_secondary)
                };
                let s = SharedString::from(trimmed.to_string());
                let r = TextRun {
                    len: s.len(),
                    font: mono_font.clone(),
                    color: col.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped_line = window.text_system().shape_line(s, act_size, &[r], None);
                let _ = shaped_line.paint(
                    point(box_bounds.left() + px(8.0 * zoom), y_off),
                    lh,
                    window,
                    cx,
                );
                y_off += lh;
            }
        }
    });

    // Resize handles when selected
    if is_selected {
        paint_resize_handles(box_bounds, window);
    }
}

fn paint_resize_handles(box_bounds: Bounds<Pixels>, window: &mut Window) {
    let p = theme::palette();
    let hs = px(7.0);
    let half = px(3.5);
    let mx = (box_bounds.left() + box_bounds.right()) * 0.5;
    let my = (box_bounds.top() + box_bounds.bottom()) * 0.5;
    let pts = [
        point(box_bounds.left(), box_bounds.top()),
        point(mx, box_bounds.top()),
        point(box_bounds.right(), box_bounds.top()),
        point(box_bounds.right(), my),
        point(box_bounds.right(), box_bounds.bottom()),
        point(mx, box_bounds.bottom()),
        point(box_bounds.left(), box_bounds.bottom()),
        point(box_bounds.left(), my),
    ];
    for pt in pts {
        window.paint_quad(quad(
            Bounds::new(point(pt.x - half, pt.y - half), size(hs, hs)),
            Corners::all(px(1.5)),
            theme::c(p.bg_app),
            Edges::all(px(1.5)),
            theme::c(p.accent_blue),
            Default::default(),
        ));
    }
}

fn paint_note(
    note: &NoteNode,
    is_selected: bool,
    zoom: f32,
    w2s: &impl Fn(Vec2) -> Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let p = theme::palette();
    let tl = w2s(Vec2::new(note.rect.x, note.rect.y));
    let br = w2s(Vec2::new(note.rect.right(), note.rect.bottom()));
    let box_bounds = Bounds::from_corners(tl, br);
    let tint = if note.color != 0 {
        note.color
    } else {
        p.accent_warning
    };
    let border_col: gpui::Hsla = if is_selected {
        theme::c(p.accent_blue)
    } else {
        theme::hsla_alpha(tint, 0.65)
    };
    let radius = px(6.0 * zoom);

    window.paint_quad(quad(
        box_bounds,
        Corners::all(radius),
        theme::hsla_alpha(tint, 0.14),
        Edges::all(px(if is_selected { 2.0 } else { 1.3 })),
        border_col,
        Default::default(),
    ));

    // Top accent strip
    let strip_h = px((4.0 * zoom).clamp(2.0, 6.0));
    window.paint_quad(quad(
        Bounds::new(box_bounds.origin, size(box_bounds.size.width, strip_h)),
        Corners {
            top_left: radius,
            top_right: radius,
            bottom_left: px(0.0),
            bottom_right: px(0.0),
        },
        theme::hsla_alpha(tint, 0.45),
        Edges::all(px(0.0)),
        gpui::transparent_black(),
        Default::default(),
    ));

    if zoom >= 0.4 {
        window.with_content_mask(Some(ContentMask { bounds: box_bounds }), |window| {
            let style = window.text_style();
            let fsize = px((11.0 * zoom).clamp(8.0, 15.0));
            let lh = px(15.0 * zoom);
            let mut y_off = box_bounds.top() + strip_h + px(6.0 * zoom);
            let text_src = if note.text.trim().is_empty() {
                "Note..."
            } else {
                note.text.as_str()
            };
            let text_col = if note.text.trim().is_empty() {
                theme::c(p.text_muted)
            } else {
                theme::c(p.text_primary)
            };

            for line in text_src.lines() {
                if y_off + lh > box_bounds.bottom() {
                    break;
                }
                let s = SharedString::from(line.to_string());
                let r = TextRun {
                    len: s.len(),
                    font: style.font(),
                    color: text_col.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(s, fsize, &[r], None);
                let _ = shaped.paint(
                    point(box_bounds.left() + px(8.0 * zoom), y_off),
                    lh,
                    window,
                    cx,
                );
                y_off += lh;
            }
        });
    }

    if is_selected {
        paint_resize_handles(box_bounds, window);
    }
}

fn paint_junction(
    pos: Vec2,
    kind: JunctionKind,
    is_visited: bool,
    is_selected: bool,
    zoom: f32,
    w2s: &impl Fn(Vec2) -> Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let p = theme::palette();
    let center = w2s(pos);
    let r = match kind {
        JunctionKind::Connective => 10.0 * zoom,
        JunctionKind::History | JunctionKind::DeepHistory => 12.0 * zoom,
    };
    let bounds = Bounds::new(
        point(center.x - px(r), center.y - px(r)),
        size(px(r * 2.0), px(r * 2.0)),
    );
    let fill_col = if is_visited {
        theme::hsla_alpha(p.accent_fired, 0.35)
    } else {
        theme::c(p.bg_elevated).into()
    };
    let border_col = if is_selected {
        theme::c(p.accent_blue)
    } else if is_visited {
        theme::c(p.accent_fired)
    } else if kind == JunctionKind::Connective {
        theme::c(p.text_secondary)
    } else {
        theme::c(p.accent_parallel)
    };
    window.paint_quad(quad(
        bounds,
        Corners::all(px(r)),
        fill_col,
        Edges::all(px(if is_selected || is_visited { 2.2 } else { 1.6 })),
        border_col,
        Default::default(),
    ));

    if kind != JunctionKind::Connective && zoom >= 0.45 {
        let label = SharedString::from(if kind == JunctionKind::DeepHistory {
            "H*"
        } else {
            "H"
        });
        let style = window.text_style();
        let fsize = px((11.0 * zoom).clamp(8.0, 15.0));
        let run = TextRun {
            len: label.len(),
            font: style.font(),
            color: theme::c(p.accent_parallel).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(label, fsize, &[run], None);
        let tx = center.x - shaped.width * 0.5;
        let ty = center.y - fsize * 0.6;
        let _ = shaped.paint(point(tx, ty), fsize, window, cx);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_transition(
    chart: &Chart,
    tr: &Transition,
    is_fired: bool,
    is_selected: bool,
    coverage: Option<bool>,
    show_priority: bool,
    zoom: f32,
    w2s: &impl Fn(Vec2) -> Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let p = theme::palette();
    let Some(geom) = compute_transition_geom(chart, tr) else {
        return;
    };
    let s0 = w2s(geom.p0);
    let sc = w2s(geom.ctrl);
    let s1 = w2s(geom.p1);

    if is_fired {
        let mut glow = PathBuilder::stroke(px(5.5));
        glow.move_to(s0);
        glow.curve_to(s1, sc);
        if let Ok(path) = glow.build() {
            window.paint_path(path, theme::hsla_alpha(p.accent_fired, 0.32));
        }
    } else if coverage == Some(true) {
        let mut glow = PathBuilder::stroke(px(4.5));
        glow.move_to(s0);
        glow.curve_to(s1, sc);
        if let Ok(path) = glow.build() {
            window.paint_path(path, theme::hsla_alpha(0x10b981, 0.22));
        }
    }

    let stroke_col: gpui::Hsla = if is_fired {
        theme::c(p.accent_fired)
    } else if is_selected {
        theme::c(p.accent_blue)
    } else if let Some(fired_ever) = coverage {
        if fired_ever {
            theme::c(0x10b981)
        } else {
            theme::hsla_alpha(0xf43f5e, 0.50)
        }
    } else {
        theme::c(p.text_secondary)
    };
    let stroke_w = if is_fired || is_selected || coverage == Some(true) {
        2.3
    } else {
        1.6
    };

    let mut pb = if tr.is_inner {
        PathBuilder::stroke(px(stroke_w)).dash_array(&[px(6.0 * zoom), px(4.0 * zoom)])
    } else {
        PathBuilder::stroke(px(stroke_w))
    };
    pb.move_to(s0);
    pb.curve_to(s1, sc);
    if let Ok(path) = pb.build() {
        window.paint_path(path, stroke_col);
    }

    // Breakpoint red dot at curve midpoint
    if tr.breakpoint {
        let mid_curve = w2s(eval_quad_bezier(geom.p0, geom.ctrl, geom.p1, 0.5));
        let r = px(5.0 * zoom);
        window.paint_quad(quad(
            Bounds::new(point(mid_curve.x - r, mid_curve.y - r), size(r * 2.0, r * 2.0)),
            Corners::all(r),
            theme::c(p.breakpoint_red),
            Edges::all(px(1.5)),
            theme::c(p.bg_app),
            Default::default(),
        ));
    }

    // Default transition origin dot
    if geom.is_default {
        let r = px(4.5 * zoom);
        window.paint_quad(quad(
            Bounds::new(point(s0.x - r, s0.y - r), size(r * 2.0, r * 2.0)),
            Corners::all(r),
            stroke_col,
            Edges::all(px(0.0)),
            gpui::transparent_black(),
            Default::default(),
        ));
    }

    // Arrowhead aligned with tangent at t=1 (ctrl -> p1)
    paint_arrowhead(sc, s1, (9.5 * zoom).clamp(6.0, 12.0), stroke_col.into(), window);

    // Priority badge near p0
    if show_priority && !geom.is_default && zoom >= 0.55 {
        let p_world = eval_quad_bezier(geom.p0, geom.ctrl, geom.p1, 0.14);
        let p_scr = w2s(p_world);
        let p_txt = SharedString::from(format!("{}", tr.priority));
        let style = window.text_style();
        let fsize = px((9.5 * zoom).clamp(7.5, 12.0));
        let run = TextRun {
            len: p_txt.len(),
            font: style.font(),
            color: theme::c(p.text_muted).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(p_txt, fsize, &[run], None);
        let pill_b = Bounds::new(
            point(p_scr.x - px(6.0), p_scr.y - px(7.0)),
            size(shaped.width + px(6.0), px(14.0)),
        );
        window.paint_quad(quad(
            pill_b,
            Corners::all(px(3.0)),
            theme::c(p.bg_panel),
            Edges::all(px(1.0)),
            theme::c(p.border_subtle),
            Default::default(),
        ));
        let _ = shaped.paint(point(pill_b.left() + px(3.0), pill_b.top() + px(1.0)), fsize, window, cx);
    }

    // Label pill at curve midpoint
    if !tr.label.trim().is_empty() && zoom >= 0.4 {
        let mid_w = eval_quad_bezier(geom.p0, geom.ctrl, geom.p1, 0.5).add(tr.label_offset);
        let mid_s = w2s(mid_w);
        let mut style = window.text_style();
        style.font_family = theme::MONO_FONT.into();
        let fsize = px((10.5 * zoom).clamp(8.0, 13.5));
        let lbl = SharedString::from(tr.label.replace(['\r', '\n'], " "));
        let run = TextRun {
            len: lbl.len(),
            font: style.font(),
            color: if is_fired {
                theme::c(p.accent_fired).into()
            } else {
                theme::c(p.text_primary).into()
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(lbl, fsize, &[run], None);
        let pw = shaped.width + px(10.0);
        let ph = px(16.0 * zoom).max(px(14.0));
        let pill = Bounds::new(
            point(mid_s.x - pw * 0.5, mid_s.y - ph * 0.5),
            size(pw, ph),
        );
        window.paint_quad(quad(
            pill,
            Corners::all(px(4.0)),
            theme::hsla_alpha(p.bg_app, 0.90),
            Edges::all(px(1.0)),
            if is_fired {
                theme::c(p.accent_fired)
            } else if is_selected {
                theme::c(p.accent_blue)
            } else {
                theme::c(p.border_subtle)
            },
            Default::default(),
        ));
        let _ = shaped.paint(
            point(pill.left() + px(5.0), pill.top() + px(2.0)),
            ph,
            window,
            cx,
        );
    }

    // Control handle & endpoint handles when selected
    if is_selected {
        let r = px(5.0);
        window.paint_quad(quad(
            Bounds::new(point(sc.x - r, sc.y - r), size(r * 2.0, r * 2.0)),
            Corners::all(r),
            theme::c(p.accent_blue),
            Edges::all(px(1.5)),
            theme::c(p.bg_app),
            Default::default(),
        ));

        let er = px(4.5);
        if tr.source.is_some() {
            window.paint_quad(quad(
                Bounds::new(point(s0.x - er, s0.y - er), size(er * 2.0, er * 2.0)),
                Corners::all(er),
                theme::c(p.bg_app),
                Edges::all(px(1.8)),
                theme::c(p.accent_blue),
                Default::default(),
            ));
        }
        window.paint_quad(quad(
            Bounds::new(point(s1.x - er, s1.y - er), size(er * 2.0, er * 2.0)),
            Corners::all(er),
            theme::c(p.bg_app),
            Edges::all(px(1.8)),
            theme::c(p.accent_blue),
            Default::default(),
        ));
    }
}

fn minimap_rect_for_size(vw: f32, vh: f32) -> Option<Rect> {
    let w = 164.0;
    let h = 104.0;
    let margin = 14.0;
    if vw < w + margin * 2.0 + 80.0 || vh < h + margin * 2.0 + 60.0 {
        return None;
    }
    Some(Rect::new(vw - w - margin, vh - h - margin, w, h))
}

fn minimap_world_bounds(chart: &Chart, view_root: Option<StateId>) -> Rect {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for s in &chart.states {
        let vis = match view_root {
            None => true,
            Some(root) => s.id != root && chart.is_ancestor(root, s.id),
        };
        if !vis {
            continue;
        }
        min_x = min_x.min(s.rect.x);
        min_y = min_y.min(s.rect.y);
        max_x = max_x.max(s.rect.right());
        max_y = max_y.max(s.rect.bottom());
    }
    for j in &chart.junctions {
        let vis = match view_root {
            None => true,
            Some(root) => j.parent.is_some_and(|pid| chart.is_ancestor(root, pid)),
        };
        if !vis {
            continue;
        }
        min_x = min_x.min(j.pos.x - 16.0);
        min_y = min_y.min(j.pos.y - 16.0);
        max_x = max_x.max(j.pos.x + 16.0);
        max_y = max_y.max(j.pos.y + 16.0);
    }

    if !min_x.is_finite() {
        return Rect::new(0.0, 0.0, 800.0, 600.0);
    }
    let pad = 48.0;
    let w = (max_x - min_x + pad * 2.0).max(200.0);
    let h = (max_y - min_y + pad * 2.0).max(140.0);
    Rect::new(min_x - pad, min_y - pad, w, h)
}

fn minimap_transform(mm: Rect, world: Rect) -> (f32, f32, f32) {
    let pad = 6.0;
    let inner_w = (mm.w - pad * 2.0).max(1.0);
    let inner_h = (mm.h - pad * 2.0).max(1.0);
    let scale = (inner_w / world.w).min(inner_h / world.h);
    let ox = mm.x + (mm.w - world.w * scale) * 0.5;
    let oy = mm.y + (mm.h - world.h * scale) * 0.5;
    (scale, ox, oy)
}

#[allow(clippy::too_many_arguments)]
fn paint_minimap(
    chart: &Chart,
    active_states: &HashSet<StateId>,
    selection: Selection,
    view_root: Option<StateId>,
    pan: Vec2,
    zoom: f32,
    canvas_bounds: Bounds<Pixels>,
    mm: Rect,
    window: &mut Window,
) {
    let p = theme::palette();
    let origin = canvas_bounds.origin;
    let mm_bounds = Bounds::new(
        point(origin.x + px(mm.x), origin.y + px(mm.y)),
        size(px(mm.w), px(mm.h)),
    );

    window.paint_quad(quad(
        mm_bounds,
        Corners::all(px(6.0)),
        theme::hsla_alpha(p.bg_panel, 0.88),
        Edges::all(px(1.0)),
        theme::c(p.border_subtle),
        Default::default(),
    ));

    let world = minimap_world_bounds(chart, view_root);
    let (scale, ox, oy) = minimap_transform(mm, world);
    let w2m = |w: Vec2| -> Point<Pixels> {
        point(
            origin.x + px(ox + (w.x - world.x) * scale),
            origin.y + px(oy + (w.y - world.y) * scale),
        )
    };

    window.with_content_mask(Some(ContentMask { bounds: mm_bounds }), |window| {
        for st in chart.states_sorted_by_depth() {
            let vis = match view_root {
                None => true,
                Some(root) => st.id != root && chart.is_ancestor(root, st.id),
            };
            if !vis {
                continue;
            }
            let tl = w2m(Vec2::new(st.rect.x, st.rect.y));
            let br = w2m(Vec2::new(st.rect.right(), st.rect.bottom()));
            let sb = Bounds::from_corners(tl, br);
            let is_active = active_states.contains(&st.id);
            let is_selected = selection == Selection::State(st.id);
            let (fill_col, border_col) = if is_active {
                (
                    theme::hsla_alpha(p.accent_success, 0.35),
                    theme::c(p.accent_success),
                )
            } else if is_selected {
                (
                    theme::hsla_alpha(p.accent_blue, 0.25),
                    theme::c(p.accent_blue),
                )
            } else {
                (
                    theme::hsla_alpha(p.bg_elevated, 0.85),
                    theme::hsla_alpha(p.border_subtle, 0.9),
                )
            };
            window.paint_quad(quad(
                sb,
                Corners::all(px(1.5)),
                fill_col,
                Edges::all(px(1.0)),
                border_col,
                Default::default(),
            ));
        }

        let vw = theme::px_f(canvas_bounds.size.width);
        let vh = theme::px_f(canvas_bounds.size.height);
        let vp_tl = w2m(Vec2::new(-pan.x / zoom, -pan.y / zoom));
        let vp_br = w2m(Vec2::new((vw - pan.x) / zoom, (vh - pan.y) / zoom));
        let vp_bounds = Bounds::from_corners(vp_tl, vp_br);
        window.paint_quad(quad(
            vp_bounds,
            Corners::all(px(2.0)),
            theme::hsla_alpha(p.accent_blue, 0.12),
            Edges::all(px(1.2)),
            theme::c(p.accent_blue),
            Default::default(),
        ));
    });
}

fn paint_arrowhead(
    from: Point<Pixels>,
    to: Point<Pixels>,
    head_len: f32,
    color: gpui::Hsla,
    window: &mut Window,
) {
    let dx = theme::px_f(to.x) - theme::px_f(from.x);
    let dy = theme::px_f(to.y) - theme::px_f(from.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px_perp = -uy;
    let py_perp = ux;
    let back_x = theme::px_f(to.x) - ux * head_len;
    let back_y = theme::px_f(to.y) - uy * head_len;
    let half_w = head_len * 0.45;
    let p_left = point(px(back_x + px_perp * half_w), px(back_y + py_perp * half_w));
    let p_right = point(px(back_x - px_perp * half_w), px(back_y - py_perp * half_w));

    let mut pb = PathBuilder::fill();
    pb.add_polygon(&[to, p_left, p_right], true);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}
