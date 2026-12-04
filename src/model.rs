use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub type StateId = u64;
pub type TransitionId = u64;
pub type JunctionId = u64;
pub type TruthTableId = u64;
pub type NoteId = u64;
pub type FunctionId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }

    pub fn scale(self, s: f32) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
        }
    }

    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn normalized(self) -> Self {
        let l = self.len();
        if l > 1e-5 {
            Self {
                x: self.x / l,
                y: self.y / l,
            }
        } else {
            Self { x: 1.0, y: 0.0 }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center(self) -> Vec2 {
        Vec2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x <= other.right()
            && self.right() >= other.x
            && self.y <= other.bottom()
            && self.bottom() >= other.y
    }

    /// Returns the point on the border of `self` along the ray from `self.center()` toward `target`.
    pub fn clamp_to_border(self, target: Vec2) -> Vec2 {
        let c = self.center();
        let dx = target.x - c.x;
        let dy = target.y - c.y;
        if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
            return Vec2::new(self.x, c.y);
        }
        let hw = (self.w * 0.5).max(1.0);
        let hh = (self.h * 0.5).max(1.0);
        let tx = if dx.abs() > 1e-5 {
            hw / dx.abs()
        } else {
            f32::INFINITY
        };
        let ty = if dy.abs() > 1e-5 {
            hh / dy.abs()
        } else {
            f32::INFINITY
        };
        let t = tx.min(ty);
        Vec2::new(c.x + dx * t, c.y + dy * t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Decomposition {
    #[default]
    Exclusive,
    Parallel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateNode {
    pub id: StateId,
    pub name: String,
    pub parent: Option<StateId>,
    pub rect: Rect,
    pub decomposition: Decomposition,
    pub execution_order: u32,
    pub actions_text: String,
    #[serde(default)]
    pub breakpoint: bool,
    #[serde(default)]
    pub exit_breakpoint: bool,
    #[serde(default)]
    pub is_subchart: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JunctionKind {
    Connective,
    History,
    DeepHistory,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JunctionNode {
    pub id: JunctionId,
    pub parent: Option<StateId>,
    pub pos: Vec2,
    pub kind: JunctionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Endpoint {
    State(StateId),
    Junction(JunctionId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transition {
    pub id: TransitionId,
    pub source: Option<Endpoint>,
    pub target: Endpoint,
    pub label: String,
    pub priority: u32,
    pub ctrl_offset: Vec2,
    pub label_offset: Vec2,
    #[serde(default)]
    pub is_inner: bool,
    #[serde(default)]
    pub breakpoint: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteNode {
    pub id: NoteId,
    pub parent: Option<StateId>,
    pub rect: Rect,
    pub text: String,
    pub color: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StimulusStep {
    pub tick: u64,
    pub set_vars: Vec<(String, Value)>,
    pub fire_event: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestAssertion {
    pub tick: u64,
    pub description: String,
    pub expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestScenario {
    pub id: u64,
    pub name: String,
    pub duration_ticks: u64,
    pub steps: Vec<StimulusStep>,
    pub assertions: Vec<TestAssertion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignMode {
    Left,
    Top,
    DistributeH,
}

#[derive(Debug, Clone, Default)]
pub struct ChartClipboard {
    pub states: Vec<StateNode>,
    pub junctions: Vec<JunctionNode>,
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolScope {
    Input,
    Output,
    Local,
    Parameter,
}

impl SymbolScope {
    pub fn short_label(self) -> &'static str {
        match self {
            SymbolScope::Input => "IN",
            SymbolScope::Output => "OUT",
            SymbolScope::Local => "LOC",
            SymbolScope::Parameter => "PRM",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SymbolScope::Input => SymbolScope::Output,
            SymbolScope::Output => SymbolScope::Local,
            SymbolScope::Local => SymbolScope::Parameter,
            SymbolScope::Parameter => SymbolScope::Input,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataType {
    Float,
    Int,
    Bool,
}

impl DataType {
    pub fn label(self) -> &'static str {
        match self {
            DataType::Float => "f64",
            DataType::Int => "i64",
            DataType::Bool => "bool",
        }
    }

    pub fn next(self) -> Self {
        match self {
            DataType::Float => DataType::Int,
            DataType::Int => DataType::Bool,
            DataType::Bool => DataType::Float,
        }
    }

    pub fn default_value(self) -> Value {
        match self {
            DataType::Float => Value::Float(0.0),
            DataType::Int => Value::Int(0),
            DataType::Bool => Value::Bool(false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Float(f64),
    Int(i64),
    Bool(bool),
}

impl Value {
    pub fn as_f64(self) -> f64 {
        match self {
            Value::Float(v) => v,
            Value::Int(v) => v as f64,
            Value::Bool(v) => {
                if v {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    pub fn as_i64(self) -> i64 {
        match self {
            Value::Float(v) => v.round() as i64,
            Value::Int(v) => v,
            Value::Bool(v) => {
                if v {
                    1
                } else {
                    0
                }
            }
        }
    }

    pub fn as_bool(self) -> bool {
        match self {
            Value::Float(v) => v != 0.0,
            Value::Int(v) => v != 0,
            Value::Bool(v) => v,
        }
    }

    pub fn coerce_to(self, dt: DataType) -> Self {
        match dt {
            DataType::Float => Value::Float(self.as_f64()),
            DataType::Int => Value::Int(self.as_i64()),
            DataType::Bool => Value::Bool(self.as_bool()),
        }
    }

    pub fn fmt_short(self) -> String {
        match self {
            Value::Float(v) => {
                if (v - v.round()).abs() < 1e-6 && v.abs() < 1e9 {
                    format!("{:.1}", v)
                } else {
                    format!("{:.2}", v)
                }
            }
            Value::Int(v) => format!("{}", v),
            Value::Bool(v) => format!("{}", v),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    pub scope: SymbolScope,
    pub data_type: DataType,
    pub initial_value: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    #[serde(default)]
    pub array_len: Option<usize>,
    #[serde(default)]
    pub struct_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartFunction {
    pub id: FunctionId,
    pub name: String,
    pub params: Vec<(String, DataType)>,
    pub return_type: DataType,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartMessage {
    pub name: String,
    pub data_type: DataType,
    pub queue_capacity: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumDef {
    pub name: String,
    pub variants: Vec<(String, i64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, DataType)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartEvent {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TtCell {
    True,
    False,
    DontCare,
}

impl TtCell {
    pub fn cycle(self) -> Self {
        match self {
            TtCell::True => TtCell::False,
            TtCell::False => TtCell::DontCare,
            TtCell::DontCare => TtCell::True,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TtCell::True => "T",
            TtCell::False => "F",
            TtCell::DontCare => "-",
        }
    }

    pub fn matches(self, val: bool) -> bool {
        match self {
            TtCell::True => val,
            TtCell::False => !val,
            TtCell::DontCare => true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtCondition {
    pub description: String,
    pub expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtDecision {
    pub cells: Vec<TtCell>,
    pub action_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtAction {
    pub description: String,
    pub statements: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TruthTable {
    pub id: TruthTableId,
    pub name: String,
    pub description: String,
    pub conditions: Vec<TtCondition>,
    pub decisions: Vec<TtDecision>,
    pub actions: Vec<TtAction>,
}

impl TruthTable {
    /// Checks how many of the 2^N boolean combinations are covered by at least one decision column.
    /// Returns `None` if there are 0 or >8 conditions.
    pub fn check_completeness(&self) -> Option<(usize, usize)> {
        let n = self.conditions.len();
        if n == 0 || n > 8 {
            return None;
        }
        let total = 1usize << n;
        let mut covered = 0usize;
        for mask in 0..total {
            let matched = self.decisions.iter().any(|dec| {
                (0..n).all(|row| {
                    let actual = ((mask >> row) & 1) == 1;
                    dec.cells
                        .get(row)
                        .copied()
                        .unwrap_or(TtCell::DontCare)
                        .matches(actual)
                })
            });
            if matched {
                covered += 1;
            }
        }
        Some((covered, total))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chart {
    pub name: String,
    pub description: String,
    pub decomposition: Decomposition,
    pub next_id: u64,
    pub states: Vec<StateNode>,
    pub junctions: Vec<JunctionNode>,
    pub transitions: Vec<Transition>,
    pub symbols: Vec<Symbol>,
    pub events: Vec<ChartEvent>,
    pub truth_tables: Vec<TruthTable>,
    #[serde(default)]
    pub notes: Vec<NoteNode>,
    #[serde(default)]
    pub scenarios: Vec<TestScenario>,
    #[serde(default)]
    pub functions: Vec<ChartFunction>,
    #[serde(default)]
    pub messages: Vec<ChartMessage>,
    #[serde(default)]
    pub enums: Vec<EnumDef>,
    #[serde(default)]
    pub structs: Vec<StructDef>,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            name: "UntitledChart".to_string(),
            description: String::new(),
            decomposition: Decomposition::Exclusive,
            next_id: 1,
            states: Vec::new(),
            junctions: Vec::new(),
            transitions: Vec::new(),
            symbols: Vec::new(),
            events: Vec::new(),
            truth_tables: Vec::new(),
            notes: Vec::new(),
            scenarios: Vec::new(),
            functions: Vec::new(),
            messages: Vec::new(),
            enums: Vec::new(),
            structs: Vec::new(),
        }
    }
}

impl Chart {
    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn state(&self, id: StateId) -> Option<&StateNode> {
        self.states.iter().find(|s| s.id == id)
    }

    pub fn state_mut(&mut self, id: StateId) -> Option<&mut StateNode> {
        self.states.iter_mut().find(|s| s.id == id)
    }

    pub fn state_by_name(&self, name: &str) -> Option<&StateNode> {
        self.states.iter().find(|s| s.name == name)
    }

    pub fn junction(&self, id: JunctionId) -> Option<&JunctionNode> {
        self.junctions.iter().find(|j| j.id == id)
    }

    pub fn junction_mut(&mut self, id: JunctionId) -> Option<&mut JunctionNode> {
        self.junctions.iter_mut().find(|j| j.id == id)
    }

    pub fn transition(&self, id: TransitionId) -> Option<&Transition> {
        self.transitions.iter().find(|t| t.id == id)
    }

    pub fn transition_mut(&mut self, id: TransitionId) -> Option<&mut Transition> {
        self.transitions.iter_mut().find(|t| t.id == id)
    }

    pub fn children_of(&self, parent: Option<StateId>) -> Vec<StateId> {
        let mut children: Vec<&StateNode> = self
            .states
            .iter()
            .filter(|s| s.parent == parent)
            .collect();
        children.sort_by_key(|s| (s.execution_order, s.id));
        children.into_iter().map(|s| s.id).collect()
    }

    pub fn depth_of(&self, mut id: StateId) -> usize {
        let mut depth = 0;
        let mut guard = 0;
        while let Some(st) = self.state(id) {
            if let Some(p) = st.parent {
                depth += 1;
                id = p;
                guard += 1;
                if guard > 64 {
                    break;
                }
            } else {
                break;
            }
        }
        depth
    }

    /// Returns ancestors from root down to `id` (inclusive).
    pub fn ancestors_of(&self, mut id: StateId) -> Vec<StateId> {
        let mut chain = Vec::new();
        let mut guard = 0;
        while let Some(st) = self.state(id) {
            chain.push(id);
            if let Some(p) = st.parent {
                id = p;
                guard += 1;
                if guard > 64 {
                    break;
                }
            } else {
                break;
            }
        }
        chain.reverse();
        chain
    }

    pub fn is_ancestor(&self, ancestor: StateId, descendant: StateId) -> bool {
        if ancestor == descendant {
            return true;
        }
        self.ancestors_of(descendant).contains(&ancestor)
    }

    /// Lowest common ancestor of `a` and `b`.
    /// If `b` is an ancestor of `a` (including `a == b`), returns `state(b).parent`
    /// so `b` itself is exited and re-entered.
    pub fn lca(&self, a: StateId, b: StateId) -> Option<StateId> {
        if self.is_ancestor(b, a) {
            return self.state(b).and_then(|s| s.parent);
        }
        let anc_a = self.ancestors_of(a);
        let anc_b = self.ancestors_of(b);
        let mut common = None;
        for (x, y) in anc_a.iter().zip(anc_b.iter()) {
            if x == y {
                common = Some(*x);
            } else {
                break;
            }
        }
        common
    }

    pub fn states_sorted_by_depth(&self) -> Vec<&StateNode> {
        let mut out: Vec<&StateNode> = self.states.iter().collect();
        out.sort_by_key(|s| (self.depth_of(s.id), s.execution_order, s.id));
        out
    }

    pub fn move_state_with_subtree(&mut self, id: StateId, dx: f32, dy: f32) {
        let descendants: Vec<StateId> = self
            .states
            .iter()
            .filter(|s| self.is_ancestor(id, s.id))
            .map(|s| s.id)
            .collect();
        for st in &mut self.states {
            if descendants.contains(&st.id) {
                st.rect.x += dx;
                st.rect.y += dy;
            }
        }
        for j in &mut self.junctions {
            if let Some(p) = j.parent {
                if descendants.contains(&p) {
                    j.pos.x += dx;
                    j.pos.y += dy;
                }
            }
        }
        for n in &mut self.notes {
            if let Some(p) = n.parent {
                if descendants.contains(&p) {
                    n.rect.x += dx;
                    n.rect.y += dy;
                }
            }
        }
    }

    pub fn deepest_state_containing(&self, p: Vec2, exclude_subtree_of: Option<StateId>) -> Option<StateId> {
        let mut best: Option<((usize, u32, StateId), StateId)> = None;
        for st in &self.states {
            if let Some(ex) = exclude_subtree_of {
                if self.is_ancestor(ex, st.id) {
                    continue;
                }
            }
            if st.rect.contains(p) {
                let key = (self.depth_of(st.id), st.execution_order, st.id);
                if best.map_or(true, |(bk, _)| key >= bk) {
                    best = Some((key, st.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    pub fn reparent_state_by_center(&mut self, id: StateId) {
        let Some(center) = self.state(id).map(|s| s.rect.center()) else {
            return;
        };
        let new_parent = self.deepest_state_containing(center, Some(id));
        if let Some(st) = self.state_mut(id) {
            st.parent = new_parent;
        }
    }

    pub fn reparent_junction_by_pos(&mut self, id: JunctionId) {
        let Some(pos) = self.junction(id).map(|j| j.pos) else {
            return;
        };
        let new_parent = self.deepest_state_containing(pos, None);
        if let Some(j) = self.junction_mut(id) {
            j.parent = new_parent;
        }
    }

    pub fn delete_state(&mut self, id: StateId) {
        let doomed_states: Vec<StateId> = self
            .states
            .iter()
            .filter(|s| self.is_ancestor(id, s.id))
            .map(|s| s.id)
            .collect();
        let doomed_junctions: Vec<JunctionId> = self
            .junctions
            .iter()
            .filter(|j| j.parent.is_some_and(|p| doomed_states.contains(&p)))
            .map(|j| j.id)
            .collect();
        self.states.retain(|s| !doomed_states.contains(&s.id));
        self.junctions.retain(|j| !doomed_junctions.contains(&j.id));
        self.notes
            .retain(|n| !n.parent.is_some_and(|p| doomed_states.contains(&p)));
        self.transitions.retain(|t| {
            let src_bad = match t.source {
                Some(Endpoint::State(s)) => doomed_states.contains(&s),
                Some(Endpoint::Junction(j)) => doomed_junctions.contains(&j),
                None => false,
            };
            let dst_bad = match t.target {
                Endpoint::State(s) => doomed_states.contains(&s),
                Endpoint::Junction(j) => doomed_junctions.contains(&j),
            };
            !src_bad && !dst_bad
        });
    }

    pub fn delete_junction(&mut self, id: JunctionId) {
        self.junctions.retain(|j| j.id != id);
        self.transitions.retain(|t| {
            t.source != Some(Endpoint::Junction(id)) && t.target != Endpoint::Junction(id)
        });
    }

    pub fn delete_transition(&mut self, id: TransitionId) {
        self.transitions.retain(|t| t.id != id);
    }

    pub fn outgoing_transitions(&self, ep: Endpoint) -> Vec<&Transition> {
        let mut out: Vec<&Transition> = self
            .transitions
            .iter()
            .filter(|t| t.source == Some(ep))
            .collect();
        out.sort_by_key(|t| (t.priority, t.id));
        out
    }

    pub fn endpoint_parent(&self, ep: Endpoint) -> Option<StateId> {
        match ep {
            Endpoint::State(id) => self.state(id).and_then(|s| s.parent),
            Endpoint::Junction(id) => self.junction(id).and_then(|j| j.parent),
        }
    }

    pub fn endpoint_name(&self, ep: Endpoint) -> String {
        match ep {
            Endpoint::State(id) => self
                .state(id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| format!("State#{}", id)),
            Endpoint::Junction(id) => self
                .junction(id)
                .map(|j| match j.kind {
                    JunctionKind::Connective => format!("J{}", j.id),
                    JunctionKind::History => format!("H{}", j.id),
                    JunctionKind::DeepHistory => format!("H*{}", j.id),
                })
                .unwrap_or_else(|| format!("J#{}", id)),
        }
    }

    pub fn default_transitions_for(&self, parent: Option<StateId>) -> Vec<&Transition> {
        let mut out: Vec<&Transition> = self
            .transitions
            .iter()
            .filter(|t| t.source.is_none() && self.endpoint_parent(t.target) == parent)
            .collect();
        out.sort_by_key(|t| (t.priority, t.id));
        out
    }

    pub fn history_junction_in(&self, state_id: StateId) -> Option<JunctionKind> {
        let mut found: Option<JunctionKind> = None;
        for j in &self.junctions {
            if j.parent == Some(state_id) {
                match j.kind {
                    JunctionKind::DeepHistory => return Some(JunctionKind::DeepHistory),
                    JunctionKind::History => found = Some(JunctionKind::History),
                    JunctionKind::Connective => {}
                }
            }
        }
        found
    }

    pub fn endpoint_pos(&self, ep: Endpoint) -> Option<Vec2> {
        match ep {
            Endpoint::State(id) => self.state(id).map(|s| s.rect.center()),
            Endpoint::Junction(id) => self.junction(id).map(|j| j.pos),
        }
    }

    pub fn blank() -> Self {
        Self {
            name: "Untitled_Chart".to_string(),
            description: "Blank StateForge chart".to_string(),
            decomposition: Decomposition::Exclusive,
            next_id: 1,
            ..Default::default()
        }
    }

    pub fn duplicate_state(&mut self, id: StateId) -> Option<StateId> {
        let orig = self.state(id)?.clone();

        let subtree_states: Vec<StateNode> = self
            .states
            .iter()
            .filter(|s| self.is_ancestor(id, s.id))
            .cloned()
            .collect();
        let subtree_state_ids: HashSet<StateId> = subtree_states.iter().map(|s| s.id).collect();
        let subtree_junctions: Vec<JunctionNode> = self
            .junctions
            .iter()
            .filter(|j| j.parent.is_some_and(|p| subtree_state_ids.contains(&p)))
            .cloned()
            .collect();

        let mut state_map: HashMap<StateId, StateId> = HashMap::new();
        for s in &subtree_states {
            state_map.insert(s.id, self.alloc_id());
        }
        let mut junction_map: HashMap<JunctionId, JunctionId> = HashMap::new();
        for j in &subtree_junctions {
            junction_map.insert(j.id, self.alloc_id());
        }

        let new_root_id = *state_map.get(&id)?;
        let existing_names: HashSet<String> = self.states.iter().map(|s| s.name.clone()).collect();
        let mut root_name = format!("{}_copy", orig.name);
        if existing_names.contains(&root_name) {
            let mut n = 2usize;
            loop {
                let candidate = format!("{}_copy_{}", orig.name, n);
                if !existing_names.contains(&candidate) {
                    root_name = candidate;
                    break;
                }
                n += 1;
            }
        }

        let root_order = (self.children_of(orig.parent).len() + 1) as u32;
        for s in &subtree_states {
            let new_sid = state_map[&s.id];
            let is_root = s.id == id;
            let new_parent = if is_root {
                orig.parent
            } else {
                s.parent.and_then(|p| state_map.get(&p).copied())
            };
            self.states.push(StateNode {
                id: new_sid,
                name: if is_root { root_name.clone() } else { s.name.clone() },
                parent: new_parent,
                rect: Rect::new(s.rect.x + 30.0, s.rect.y + 30.0, s.rect.w, s.rect.h),
                decomposition: s.decomposition,
                execution_order: if is_root { root_order } else { s.execution_order },
                actions_text: s.actions_text.clone(),
                breakpoint: false,
                exit_breakpoint: false,
                is_subchart: s.is_subchart,
            });
        }

        if let Some(orig_parent) = orig.parent {
            let new_center = self.state(new_root_id).map(|s| s.rect.center());
            let still_inside = new_center.is_some_and(|c| {
                self.state(orig_parent)
                    .is_some_and(|p| p.rect.contains(c))
            });
            if !still_inside {
                self.reparent_state_by_center(new_root_id);
            }
        }

        for j in &subtree_junctions {
            let new_jid = junction_map[&j.id];
            self.junctions.push(JunctionNode {
                id: new_jid,
                parent: j.parent.and_then(|p| state_map.get(&p).copied()),
                pos: Vec2::new(j.pos.x + 30.0, j.pos.y + 30.0),
                kind: j.kind,
            });
        }

        let map_ep = |ep: Endpoint| -> Option<Endpoint> {
            match ep {
                Endpoint::State(s) => state_map.get(&s).copied().map(Endpoint::State),
                Endpoint::Junction(j) => junction_map.get(&j).copied().map(Endpoint::Junction),
            }
        };

        let mut cloned_transitions = Vec::new();
        for t in &self.transitions {
            let Some(new_target) = map_ep(t.target) else {
                continue;
            };
            let new_source = match t.source {
                Some(src) => match map_ep(src) {
                    Some(mapped) => Some(mapped),
                    None => continue,
                },
                None => {
                    if t.target == Endpoint::State(id) {
                        continue;
                    }
                    None
                }
            };
            cloned_transitions.push((t.clone(), new_source, new_target));
        }

        for (mut t, new_source, new_target) in cloned_transitions {
            t.id = self.alloc_id();
            t.source = new_source;
            t.target = new_target;
            self.transitions.push(t);
        }

        Some(new_root_id)
    }

    pub fn sanitize_loaded(&mut self) {
        let valid_states: HashSet<StateId> = self.states.iter().map(|s| s.id).collect();
        let parent_map: HashMap<StateId, Option<StateId>> =
            self.states.iter().map(|s| (s.id, s.parent)).collect();

        let mut bad_parents: HashSet<StateId> = HashSet::new();
        for s in &self.states {
            let mut seen = HashSet::new();
            seen.insert(s.id);
            let mut cur = s.parent;
            while let Some(pid) = cur {
                if !valid_states.contains(&pid) || !seen.insert(pid) {
                    bad_parents.insert(s.id);
                    break;
                }
                cur = parent_map.get(&pid).copied().flatten();
            }
        }
        for s in &mut self.states {
            if bad_parents.contains(&s.id) {
                s.parent = None;
            }
        }

        for j in &mut self.junctions {
            if let Some(pid) = j.parent {
                if !valid_states.contains(&pid) {
                    j.parent = None;
                }
            }
        }
        for n in &mut self.notes {
            if let Some(pid) = n.parent {
                if !valid_states.contains(&pid) {
                    n.parent = None;
                }
            }
        }

        let valid_junctions: HashSet<JunctionId> = self.junctions.iter().map(|j| j.id).collect();
        let ep_exists = |ep: Endpoint| -> bool {
            match ep {
                Endpoint::State(s) => valid_states.contains(&s),
                Endpoint::Junction(j) => valid_junctions.contains(&j),
            }
        };
        self.transitions.retain(|t| {
            t.source.map_or(true, ep_exists) && ep_exists(t.target)
        });

        let max_id = self
            .states
            .iter()
            .map(|s| s.id)
            .chain(self.junctions.iter().map(|j| j.id))
            .chain(self.transitions.iter().map(|t| t.id))
            .chain(self.truth_tables.iter().map(|tt| tt.id))
            .chain(self.notes.iter().map(|n| n.id))
            .chain(self.scenarios.iter().map(|sc| sc.id))
            .chain(self.functions.iter().map(|f| f.id))
            .max()
            .unwrap_or(0);
        self.next_id = max_id.saturating_add(1).max(1);
    }

    pub fn note(&self, id: NoteId) -> Option<&NoteNode> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn note_mut(&mut self, id: NoteId) -> Option<&mut NoteNode> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    pub fn delete_note(&mut self, id: NoteId) {
        self.notes.retain(|n| n.id != id);
    }

    pub fn reparent_note_by_center(&mut self, id: NoteId) {
        let Some(center) = self.note(id).map(|n| n.rect.center()) else {
            return;
        };
        let new_parent = self.deepest_state_containing(center, None);
        if let Some(n) = self.note_mut(id) {
            n.parent = new_parent;
        }
    }

    pub fn clone_states_to_clipboard(&self, ids: &[StateId]) -> ChartClipboard {
        let mut included_states: HashSet<StateId> = HashSet::new();
        for &id in ids {
            for s in &self.states {
                if self.is_ancestor(id, s.id) {
                    included_states.insert(s.id);
                }
            }
        }
        let states: Vec<StateNode> = self
            .states
            .iter()
            .filter(|s| included_states.contains(&s.id))
            .cloned()
            .collect();
        let junctions: Vec<JunctionNode> = self
            .junctions
            .iter()
            .filter(|j| j.parent.is_some_and(|p| included_states.contains(&p)))
            .cloned()
            .collect();
        let included_junctions: HashSet<JunctionId> = junctions.iter().map(|j| j.id).collect();
        let ep_in = |ep: Endpoint| -> bool {
            match ep {
                Endpoint::State(s) => included_states.contains(&s),
                Endpoint::Junction(j) => included_junctions.contains(&j),
            }
        };
        let transitions: Vec<Transition> = self
            .transitions
            .iter()
            .filter(|t| t.source.map_or(false, ep_in) && ep_in(t.target))
            .cloned()
            .collect();
        ChartClipboard {
            states,
            junctions,
            transitions,
        }
    }

    pub fn paste_clipboard(&mut self, clip: &ChartClipboard, offset: Vec2) -> Vec<StateId> {
        let mut state_map: HashMap<StateId, StateId> = HashMap::new();
        let mut junc_map: HashMap<JunctionId, JunctionId> = HashMap::new();
        let mut existing_names: HashSet<String> =
            self.states.iter().map(|s| s.name.clone()).collect();
        let orig_state_ids: HashSet<StateId> = clip.states.iter().map(|s| s.id).collect();

        for s in &clip.states {
            state_map.insert(s.id, self.alloc_id());
        }
        for j in &clip.junctions {
            junc_map.insert(j.id, self.alloc_id());
        }

        let mut pasted_roots = Vec::new();
        for s in &clip.states {
            let new_id = state_map[&s.id];
            let new_parent = s.parent.and_then(|p| {
                if orig_state_ids.contains(&p) {
                    state_map.get(&p).copied()
                } else {
                    Some(p).filter(|pid| self.state(*pid).is_some())
                }
            });
            let mut name = s.name.clone();
            if existing_names.contains(&name) {
                let mut suffix = 2usize;
                let base = format!("{}_copy", s.name);
                name = base.clone();
                while existing_names.contains(&name) {
                    name = format!("{}_{}", base, suffix);
                    suffix += 1;
                }
            }
            existing_names.insert(name.clone());

            let is_root = s.parent.is_none_or(|p| !orig_state_ids.contains(&p));
            if is_root {
                pasted_roots.push(new_id);
            }
            self.states.push(StateNode {
                id: new_id,
                name,
                parent: new_parent,
                rect: Rect::new(s.rect.x + offset.x, s.rect.y + offset.y, s.rect.w, s.rect.h),
                decomposition: s.decomposition,
                execution_order: s.execution_order,
                actions_text: s.actions_text.clone(),
                breakpoint: s.breakpoint,
                exit_breakpoint: s.exit_breakpoint,
                is_subchart: s.is_subchart,
            });
        }

        for j in &clip.junctions {
            let new_id = junc_map[&j.id];
            let new_parent = j.parent.and_then(|p| state_map.get(&p).copied());
            self.junctions.push(JunctionNode {
                id: new_id,
                parent: new_parent,
                pos: j.pos.add(offset),
                kind: j.kind,
            });
        }

        let map_ep = |ep: Endpoint| -> Option<Endpoint> {
            match ep {
                Endpoint::State(sid) => state_map.get(&sid).copied().map(Endpoint::State),
                Endpoint::Junction(jid) => junc_map.get(&jid).copied().map(Endpoint::Junction),
            }
        };
        for t in &clip.transitions {
            let Some(new_dst) = map_ep(t.target) else {
                continue;
            };
            let new_src = match t.source {
                Some(src) => match map_ep(src) {
                    Some(m) => Some(m),
                    None => continue,
                },
                None => None,
            };
            let tid = self.alloc_id();
            self.transitions.push(Transition {
                id: tid,
                source: new_src,
                target: new_dst,
                label: t.label.clone(),
                priority: t.priority,
                ctrl_offset: t.ctrl_offset,
                label_offset: t.label_offset,
                is_inner: t.is_inner,
                breakpoint: t.breakpoint,
            });
        }

        pasted_roots
    }

    pub fn align_states(&mut self, ids: &[StateId], mode: AlignMode) {
        let mut all_valid: Vec<StateId> = Vec::new();
        for &id in ids {
            if self.state(id).is_some() && !all_valid.contains(&id) {
                all_valid.push(id);
            }
        }
        let mut valid: Vec<StateId> = all_valid
            .iter()
            .copied()
            .filter(|&id| {
                !all_valid
                    .iter()
                    .any(|&other| other != id && self.is_ancestor(other, id))
            })
            .collect();
        if valid.len() < 2 {
            return;
        }
        match mode {
            AlignMode::Left => {
                let min_x = valid
                    .iter()
                    .filter_map(|id| self.state(*id).map(|s| s.rect.x))
                    .fold(f32::INFINITY, f32::min);
                for id in valid {
                    if let Some(st) = self.state(id) {
                        let dx = min_x - st.rect.x;
                        if dx.abs() > 0.01 {
                            self.move_state_with_subtree(id, dx, 0.0);
                        }
                    }
                }
            }
            AlignMode::Top => {
                let min_y = valid
                    .iter()
                    .filter_map(|id| self.state(*id).map(|s| s.rect.y))
                    .fold(f32::INFINITY, f32::min);
                for id in valid {
                    if let Some(st) = self.state(id) {
                        let dy = min_y - st.rect.y;
                        if dy.abs() > 0.01 {
                            self.move_state_with_subtree(id, 0.0, dy);
                        }
                    }
                }
            }
            AlignMode::DistributeH => {
                if valid.len() < 3 {
                    return;
                }
                valid.sort_by(|a, b| {
                    let xa = self.state(*a).map(|s| s.rect.x).unwrap_or(0.0);
                    let xb = self.state(*b).map(|s| s.rect.x).unwrap_or(0.0);
                    xa.partial_cmp(&xb).unwrap_or(std::cmp::Ordering::Equal)
                });
                let first_x = self.state(valid[0]).map(|s| s.rect.x).unwrap_or(0.0);
                let last_x = self
                    .state(*valid.last().unwrap())
                    .map(|s| s.rect.x)
                    .unwrap_or(first_x);
                let step = (last_x - first_x) / (valid.len() - 1) as f32;
                for (i, id) in valid.into_iter().enumerate() {
                    let target_x = first_x + step * i as f32;
                    if let Some(st) = self.state(id) {
                        let dx = target_x - st.rect.x;
                        if dx.abs() > 0.01 {
                            self.move_state_with_subtree(id, dx, 0.0);
                        }
                    }
                }
            }
        }
    }

    pub fn function(&self, id: FunctionId) -> Option<&ChartFunction> {
        self.functions.iter().find(|f| f.id == id)
    }

    pub fn function_mut(&mut self, id: FunctionId) -> Option<&mut ChartFunction> {
        self.functions.iter_mut().find(|f| f.id == id)
    }

    pub fn function_by_name(&self, name: &str) -> Option<&ChartFunction> {
        self.functions.iter().find(|f| f.name == name)
    }

    pub fn message_by_name(&self, name: &str) -> Option<&ChartMessage> {
        self.messages.iter().find(|m| m.name == name)
    }

    pub fn enum_by_name(&self, name: &str) -> Option<&EnumDef> {
        self.enums.iter().find(|e| e.name == name)
    }

    pub fn struct_by_name(&self, name: &str) -> Option<&StructDef> {
        self.structs.iter().find(|s| s.name == name)
    }

    /// Hierarchical bottom-up auto-layout:
    /// - Arranges child states inside each parent using transition BFS layers + `execution_order`,
    ///   wrapping into clean rows/columns with spacing.
    /// - Computes parent rect bounds with padding and header clearance.
    /// - Repositions junctions inside their parent/root cleanly.
    /// - Resets manual `ctrl_offset` and `label_offset` on transitions.
    pub fn auto_layout(&mut self) {
        use std::collections::VecDeque;

        for t in &mut self.transitions {
            t.ctrl_offset = Vec2::ZERO;
            t.label_offset = Vec2::ZERO;
        }

        // Collect all containers in bottom-up order (deepest states first, then root `None`).
        let mut parent_ids: Vec<(usize, StateId)> = self
            .states
            .iter()
            .map(|s| (self.depth_of(s.id), s.id))
            .collect();
        parent_ids.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

        let mut containers: Vec<Option<StateId>> =
            parent_ids.into_iter().map(|(_, id)| Some(id)).collect();
        containers.push(None);

        const GAP_X: f32 = 64.0;
        const GAP_Y: f32 = 48.0;
        const PAD_X: f32 = 28.0;
        const HEADER_H: f32 = 44.0;
        const PAD_BOTTOM: f32 = 24.0;
        const JUNCTION_RADIUS: f32 = 14.0;

        for parent in containers {
            let child_states = self.children_of(parent);
            let mut child_junctions: Vec<JunctionId> = self
                .junctions
                .iter()
                .filter(|j| j.parent == parent)
                .map(|j| j.id)
                .collect();
            child_junctions.sort();

            if child_states.is_empty() && child_junctions.is_empty() {
                continue;
            }

            let origin = match parent {
                Some(pid) => self
                    .state(pid)
                    .map(|s| Vec2::new(s.rect.x + PAD_X, s.rect.y + HEADER_H))
                    .unwrap_or(Vec2::new(40.0, 40.0)),
                None => Vec2::new(40.0, 40.0),
            };

            if !child_states.is_empty() {
                let child_set: HashSet<StateId> = child_states.iter().copied().collect();
                let junc_set: HashSet<JunctionId> = child_junctions.iter().copied().collect();

                // Build directed adjacency among sibling states (including 1-hop via sibling junctions).
                let mut adj: HashMap<StateId, Vec<StateId>> = HashMap::new();
                let mut junc_out: HashMap<JunctionId, Vec<StateId>> = HashMap::new();
                for t in &self.transitions {
                    if let (Some(Endpoint::Junction(jid)), Endpoint::State(dst)) =
                        (t.source, t.target)
                    {
                        if junc_set.contains(&jid) && child_set.contains(&dst) {
                            junc_out.entry(jid).or_default().push(dst);
                        }
                    }
                }
                for t in &self.transitions {
                    let Some(Endpoint::State(src)) = t.source else {
                        continue;
                    };
                    if !child_set.contains(&src) {
                        continue;
                    }
                    match t.target {
                        Endpoint::State(dst) if dst != src && child_set.contains(&dst) => {
                            adj.entry(src).or_default().push(dst);
                        }
                        Endpoint::Junction(jid) if junc_set.contains(&jid) => {
                            if let Some(targets) = junc_out.get(&jid) {
                                for &dst in targets {
                                    if dst != src {
                                        adj.entry(src).or_default().push(dst);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }

                // Determine BFS layers.
                let is_parallel = parent
                    .and_then(|pid| self.state(pid).map(|s| s.decomposition == Decomposition::Parallel))
                    .unwrap_or(self.decomposition == Decomposition::Parallel && parent.is_none());

                let mut layer_of: HashMap<StateId, usize> = HashMap::new();
                if is_parallel {
                    for &sid in &child_states {
                        layer_of.insert(sid, 0);
                    }
                } else {
                    let mut queue: VecDeque<StateId> = VecDeque::new();
                    // Seed from default transitions targeting a child state.
                    for dt in self.default_transitions_for(parent) {
                        if let Endpoint::State(sid) = dt.target {
                            if child_set.contains(&sid) && !layer_of.contains_key(&sid) {
                                layer_of.insert(sid, 0);
                                queue.push_back(sid);
                            }
                        }
                    }
                    // Also seed from any default transition targeting a junction in this parent.
                    for dt in self.default_transitions_for(parent) {
                        if let Endpoint::Junction(jid) = dt.target {
                            if let Some(targets) = junc_out.get(&jid) {
                                for &sid in targets {
                                    if !layer_of.contains_key(&sid) {
                                        layer_of.insert(sid, 0);
                                        queue.push_back(sid);
                                    }
                                }
                            }
                        }
                    }

                    let mut next_base_layer = 0usize;
                    loop {
                        while let Some(u) = queue.pop_front() {
                            let lu = layer_of[&u];
                            next_base_layer = next_base_layer.max(lu + 1);
                            if let Some(nbrs) = adj.get(&u) {
                                for &v in nbrs {
                                    if !layer_of.contains_key(&v) {
                                        layer_of.insert(v, lu + 1);
                                        queue.push_back(v);
                                    }
                                }
                            }
                        }
                        // Pick first unvisited child state (ordered by execution_order, id).
                        if let Some(&seed) =
                            child_states.iter().find(|sid| !layer_of.contains_key(sid))
                        {
                            layer_of.insert(seed, next_base_layer);
                            queue.push_back(seed);
                        } else {
                            break;
                        }
                    }
                }

                // Group states by layer, preserving (execution_order, id) within each layer.
                let max_layer = layer_of.values().copied().max().unwrap_or(0);
                let mut layers: Vec<Vec<StateId>> = vec![Vec::new(); max_layer + 1];
                for &sid in &child_states {
                    let l = layer_of.get(&sid).copied().unwrap_or(0);
                    layers[l].push(sid);
                }
                layers.retain(|col| !col.is_empty());

                // Build columns: if only 1 layer (e.g. parallel or disconnected), wrap into a balanced grid;
                // otherwise each layer is a column, wrapping tall layers into sub-columns of at most 3 items.
                let mut columns: Vec<Vec<StateId>> = Vec::new();
                if layers.len() == 1 {
                    let items = &layers[0];
                    let cols = (items.len() as f32).sqrt().ceil().max(1.0) as usize;
                    let per_col = (items.len() + cols - 1) / cols;
                    for chunk in items.chunks(per_col.max(1)) {
                        columns.push(chunk.to_vec());
                    }
                } else {
                    const MAX_PER_COL: usize = 3;
                    for layer in layers {
                        for chunk in layer.chunks(MAX_PER_COL) {
                            columns.push(chunk.to_vec());
                        }
                    }
                }

                // Place each column left-to-right.
                let mut cur_x = origin.x;
                for col in columns {
                    let mut col_w = 0.0f32;
                    let mut cur_y = origin.y;
                    for &sid in &col {
                        let Some(old_rect) = self.state(sid).map(|s| s.rect) else {
                            continue;
                        };
                        let dx = cur_x - old_rect.x;
                        let dy = cur_y - old_rect.y;
                        if dx.abs() > 0.01 || dy.abs() > 0.01 {
                            self.move_state_with_subtree(sid, dx, dy);
                        }
                        col_w = col_w.max(old_rect.w);
                        cur_y += old_rect.h + GAP_Y;
                    }
                    cur_x += col_w + GAP_X;
                }
            }

            // Reposition junctions inside this parent/root.
            if !child_junctions.is_empty() {
                let child_set: HashSet<StateId> = child_states.iter().copied().collect();
                // Compute fallback row below child states (or at origin if no child states).
                let (fallback_start_x, fallback_y) = if child_states.is_empty() {
                    (origin.x + JUNCTION_RADIUS, origin.y + JUNCTION_RADIUS)
                } else {
                    let min_x = child_states
                        .iter()
                        .filter_map(|&sid| self.state(sid).map(|s| s.rect.x))
                        .fold(f32::INFINITY, f32::min);
                    let max_y = child_states
                        .iter()
                        .filter_map(|&sid| self.state(sid).map(|s| s.rect.bottom()))
                        .fold(f32::NEG_INFINITY, f32::max);
                    (min_x + JUNCTION_RADIUS, max_y + 32.0)
                };

                let mut placed: Vec<Vec2> = Vec::new();
                let mut fallback_idx = 0usize;
                for jid in child_junctions {
                    let kind = self.junction(jid).map(|j| j.kind);
                    let mut sum = Vec2::ZERO;
                    let mut count = 0usize;
                    for t in &self.transitions {
                        if t.source == Some(Endpoint::Junction(jid)) {
                            if let Endpoint::State(sid) = t.target {
                                if child_set.contains(&sid) {
                                    if let Some(st) = self.state(sid) {
                                        sum = sum.add(st.rect.center());
                                        count += 1;
                                    }
                                }
                            }
                        }
                        if t.target == Endpoint::Junction(jid) {
                            if let Some(Endpoint::State(sid)) = t.source {
                                if child_set.contains(&sid) {
                                    if let Some(st) = self.state(sid) {
                                        sum = sum.add(st.rect.center());
                                        count += 1;
                                    }
                                }
                            }
                        }
                    }

                    let mut pos = if matches!(
                        kind,
                        Some(JunctionKind::History | JunctionKind::DeepHistory)
                    ) {
                        Vec2::new(fallback_start_x + fallback_idx as f32 * 40.0, fallback_y)
                    } else if count > 0 {
                        Vec2::new(sum.x / count as f32, sum.y / count as f32)
                    } else {
                        let p = Vec2::new(fallback_start_x + fallback_idx as f32 * 40.0, fallback_y);
                        fallback_idx += 1;
                        p
                    };

                    // Push junction outside any overlapping sibling state rect or prior junction.
                    for _ in 0..16 {
                        let mut moved = false;
                        for &sid in &child_states {
                            if let Some(r) = self.state(sid).map(|s| s.rect) {
                                let expanded = Rect::new(
                                    r.x - JUNCTION_RADIUS - 8.0,
                                    r.y - JUNCTION_RADIUS - 8.0,
                                    r.w + (JUNCTION_RADIUS + 8.0) * 2.0,
                                    r.h + (JUNCTION_RADIUS + 8.0) * 2.0,
                                );
                                if expanded.contains(pos) {
                                    pos.y = r.bottom() + JUNCTION_RADIUS + 14.0;
                                    moved = true;
                                }
                            }
                        }
                        for prev in &placed {
                            if pos.sub(*prev).len() < 36.0 {
                                pos.x = prev.x + 40.0;
                                moved = true;
                            }
                        }
                        if !moved {
                            break;
                        }
                    }
                    placed.push(pos);

                    if let Some(j) = self.junction_mut(jid) {
                        j.pos = pos;
                    }
                }
            }

            // Compute parent bounding rect from its children.
            if let Some(pid) = parent {
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut max_y = f32::NEG_INFINITY;

                for &sid in &child_states {
                    if let Some(r) = self.state(sid).map(|s| s.rect) {
                        min_x = min_x.min(r.x);
                        min_y = min_y.min(r.y);
                        max_x = max_x.max(r.right());
                        max_y = max_y.max(r.bottom());
                    }
                }
                for j in &self.junctions {
                    if j.parent == Some(pid) {
                        min_x = min_x.min(j.pos.x - JUNCTION_RADIUS);
                        min_y = min_y.min(j.pos.y - JUNCTION_RADIUS);
                        max_x = max_x.max(j.pos.x + JUNCTION_RADIUS);
                        max_y = max_y.max(j.pos.y + JUNCTION_RADIUS);
                    }
                }

                if min_x.is_finite() {
                    let new_rect = Rect::new(
                        min_x - PAD_X,
                        min_y - HEADER_H,
                        (max_x - min_x + PAD_X * 2.0).max(160.0),
                        (max_y - min_y + HEADER_H + PAD_BOTTOM).max(100.0),
                    );
                    if let Some(p) = self.state_mut(pid) {
                        p.rect = new_rect;
                    }
                }
            }
        }
    }
}
