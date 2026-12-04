use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::lang::{
    EvalContext, ParsedTransitionLabel, eval_expr, exec_stmts, exec_stmts_with_return, parse_expr,
    parse_state_actions, parse_stmts, parse_transition_label,
};
use crate::model::{
    Chart, ChartFunction, DataType, Decomposition, Endpoint, JunctionId, JunctionKind, StateId,
    TransitionId, TruthTable, TruthTableId, Value,
};
use crate::settings::AppSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    Init,
    Enter,
    Exit,
    During,
    Transition,
    Event,
    TruthTable,
    Warning,
}

#[derive(Debug, Clone)]
pub struct TraceEntry {
    pub tick: u64,
    pub time: f64,
    pub kind: TraceKind,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct SignalSample {
    pub tick: u64,
    pub time: f64,
    pub values: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakpointHit {
    StateEntry(StateId),
    StateExit(StateId),
    Transition(TransitionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageReport {
    pub visited_states: usize,
    pub total_states: usize,
    pub fired_transitions: usize,
    pub total_transitions: usize,
}

impl CoverageReport {
    pub fn state_pct(&self) -> f32 {
        if self.total_states == 0 {
            100.0
        } else {
            (self.visited_states as f32 / self.total_states as f32) * 100.0
        }
    }

    pub fn transition_pct(&self) -> f32 {
        if self.total_transitions == 0 {
            100.0
        } else {
            (self.fired_transitions as f32 / self.total_transitions as f32) * 100.0
        }
    }
}

#[derive(Debug, Clone)]
pub struct QueuedEvent {
    pub name: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone)]
struct SimSnapshot {
    initialized: bool,
    tick: u64,
    sim_time: f64,
    active_states: HashSet<StateId>,
    state_ticks: HashMap<StateId, u64>,
    state_enter_time: HashMap<StateId, f64>,
    state_event_counts: HashMap<(StateId, String), u64>,
    entered_this_step: HashSet<String>,
    exited_this_step: HashSet<String>,
    visited_states: HashSet<StateId>,
    fired_transitions_all: HashSet<TransitionId>,
    history: HashMap<StateId, StateId>,
    deep_history: HashMap<StateId, Vec<StateId>>,
    vars: HashMap<String, Value>,
    prev_vars: HashMap<String, Value>,
    arrays: HashMap<String, Vec<Value>>,
    message_queues: HashMap<String, VecDeque<Value>>,
    event_queue: VecDeque<QueuedEvent>,
    last_fired_transitions: Vec<TransitionId>,
    last_visited_junctions: Vec<JunctionId>,
    last_tt_decisions: HashMap<TruthTableId, Option<usize>>,
    hit_breakpoint: Option<BreakpointHit>,
    trace: Vec<TraceEntry>,
    signal_history: Vec<SignalSample>,
}

impl SimSnapshot {
    fn capture(sim: &SimState) -> Self {
        Self {
            initialized: sim.initialized,
            tick: sim.tick,
            sim_time: sim.sim_time,
            active_states: sim.active_states.clone(),
            state_ticks: sim.state_ticks.clone(),
            state_enter_time: sim.state_enter_time.clone(),
            state_event_counts: sim.state_event_counts.clone(),
            entered_this_step: sim.entered_this_step.clone(),
            exited_this_step: sim.exited_this_step.clone(),
            visited_states: sim.visited_states.clone(),
            fired_transitions_all: sim.fired_transitions_all.clone(),
            history: sim.history.clone(),
            deep_history: sim.deep_history.clone(),
            vars: sim.vars.clone(),
            prev_vars: sim.prev_vars.clone(),
            arrays: sim.arrays.clone(),
            message_queues: sim.message_queues.clone(),
            event_queue: sim.event_queue.clone(),
            last_fired_transitions: sim.last_fired_transitions.clone(),
            last_visited_junctions: sim.last_visited_junctions.clone(),
            last_tt_decisions: sim.last_tt_decisions.clone(),
            hit_breakpoint: sim.hit_breakpoint,
            trace: sim.trace.clone(),
            signal_history: sim.signal_history.clone(),
        }
    }

    fn restore_into(self, sim: &mut SimState) {
        sim.initialized = self.initialized;
        sim.tick = self.tick;
        sim.sim_time = self.sim_time;
        sim.active_states = self.active_states;
        sim.state_ticks = self.state_ticks;
        sim.state_enter_time = self.state_enter_time;
        sim.state_event_counts = self.state_event_counts;
        sim.entered_this_step = self.entered_this_step;
        sim.exited_this_step = self.exited_this_step;
        sim.visited_states = self.visited_states;
        sim.fired_transitions_all = self.fired_transitions_all;
        sim.history = self.history;
        sim.deep_history = self.deep_history;
        sim.vars = self.vars;
        sim.prev_vars = self.prev_vars;
        sim.arrays = self.arrays;
        sim.message_queues = self.message_queues;
        sim.event_queue = self.event_queue;
        sim.last_fired_transitions = self.last_fired_transitions;
        sim.last_visited_junctions = self.last_visited_junctions;
        sim.last_tt_decisions = self.last_tt_decisions;
        sim.hit_breakpoint = self.hit_breakpoint;
        sim.trace = self.trace;
        sim.signal_history = self.signal_history;
    }
}

#[derive(Debug, Clone)]
pub struct SimState {
    pub initialized: bool,
    pub tick: u64,
    pub sim_time: f64,
    pub dt: f64,
    pub max_event_broadcasts: usize,
    pub max_trace_entries: usize,
    pub max_scope_samples: usize,
    pub active_states: HashSet<StateId>,
    pub state_ticks: HashMap<StateId, u64>,
    pub state_enter_time: HashMap<StateId, f64>,
    pub state_event_counts: HashMap<(StateId, String), u64>,
    pub entered_this_step: HashSet<String>,
    pub exited_this_step: HashSet<String>,
    pub visited_states: HashSet<StateId>,
    pub fired_transitions_all: HashSet<TransitionId>,
    pub history: HashMap<StateId, StateId>,
    pub deep_history: HashMap<StateId, Vec<StateId>>,
    pub vars: HashMap<String, Value>,
    pub prev_vars: HashMap<String, Value>,
    pub arrays: HashMap<String, Vec<Value>>,
    pub message_queues: HashMap<String, VecDeque<Value>>,
    pub event_queue: VecDeque<QueuedEvent>,
    pub last_fired_transitions: Vec<TransitionId>,
    pub last_visited_junctions: Vec<JunctionId>,
    pub last_tt_decisions: HashMap<TruthTableId, Option<usize>>,
    pub hit_breakpoint: Option<BreakpointHit>,
    pub trace: Vec<TraceEntry>,
    pub signal_history: Vec<SignalSample>,
    snapshots: Vec<SimSnapshot>,
    pending_warnings: RefCell<Vec<String>>,
}

impl Default for SimState {
    fn default() -> Self {
        Self {
            initialized: false,
            tick: 0,
            sim_time: 0.0,
            dt: 0.5,
            max_event_broadcasts: 8,
            max_trace_entries: 500,
            max_scope_samples: 400,
            active_states: HashSet::new(),
            state_ticks: HashMap::new(),
            state_enter_time: HashMap::new(),
            state_event_counts: HashMap::new(),
            entered_this_step: HashSet::new(),
            exited_this_step: HashSet::new(),
            visited_states: HashSet::new(),
            fired_transitions_all: HashSet::new(),
            history: HashMap::new(),
            deep_history: HashMap::new(),
            vars: HashMap::new(),
            prev_vars: HashMap::new(),
            arrays: HashMap::new(),
            message_queues: HashMap::new(),
            event_queue: VecDeque::new(),
            last_fired_transitions: Vec::new(),
            last_visited_junctions: Vec::new(),
            last_tt_decisions: HashMap::new(),
            hit_breakpoint: None,
            trace: Vec::new(),
            signal_history: Vec::new(),
            snapshots: Vec::new(),
            pending_warnings: RefCell::new(Vec::new()),
        }
    }
}

struct SimEvalCtx<'a> {
    chart: &'a Chart,
    sim: &'a mut SimState,
    context_state: Option<StateId>,
    current_event: Option<&'a str>,
}

impl<'a> EvalContext for SimEvalCtx<'a> {
    fn get_var(&self, name: &str) -> Option<Value> {
        self.sim.vars.get(name).copied()
    }

    fn set_var(&mut self, name: &str, val: Value) {
        let coerced = if let Some(sym) = self.chart.symbols.iter().find(|s| s.name == name) {
            val.coerce_to(sym.data_type)
        } else {
            val
        };
        self.sim.vars.insert(name.to_string(), coerced);
    }

    fn has_changed(&self, name: &str) -> bool {
        self.sim.vars.get(name) != self.sim.prev_vars.get(name)
    }

    fn is_state_active(&self, state_name: &str) -> bool {
        self.chart
            .states
            .iter()
            .any(|s| s.name == state_name && self.sim.active_states.contains(&s.id))
    }

    fn current_state_ticks(&self) -> u64 {
        self.context_state
            .and_then(|id| self.sim.state_ticks.get(&id).copied())
            .unwrap_or(self.sim.tick)
    }

    fn current_state_elapsed_sec(&self) -> f64 {
        self.context_state
            .and_then(|id| self.sim.state_enter_time.get(&id).copied())
            .map(|t0| (self.sim.sim_time - t0).max(0.0))
            .unwrap_or(self.sim.sim_time)
    }

    fn dt_sec(&self) -> f64 {
        self.sim.dt
    }

    fn broadcast_event(&mut self, event_name: &str) {
        self.sim.event_queue.push_back(QueuedEvent {
            name: event_name.to_string(),
            target: None,
        });
    }

    fn call_truth_table(&mut self, name: &str) -> Option<Value> {
        let tt = self.chart.truth_tables.iter().find(|t| t.name == name)?.clone();
        let matched = self.sim.evaluate_truth_table(&tt, self.chart, self.context_state);
        Some(Value::Int(matched.map(|i| i as i64).unwrap_or(-1)))
    }

    fn current_state_event_count(&self, event_name: &str) -> u64 {
        self.context_state
            .and_then(|id| {
                self.sim
                    .state_event_counts
                    .get(&(id, event_name.to_string()))
                    .copied()
            })
            .unwrap_or(0)
    }

    fn broadcast_directed_event(&mut self, event_name: &str, target_state: &str) {
        self.sim.event_queue.push_back(QueuedEvent {
            name: event_name.to_string(),
            target: Some(target_state.to_string()),
        });
    }

    fn was_state_entered(&self, state_name: &str) -> bool {
        self.sim.entered_this_step.contains(state_name)
    }

    fn was_state_exited(&self, state_name: &str) -> bool {
        self.sim.exited_this_step.contains(state_name)
    }

    fn current_event(&self) -> Option<&str> {
        self.current_event
    }

    fn get_array_elem(&self, name: &str, idx: i64) -> Result<Value, String> {
        read_array_elem(self.sim, name, idx)
    }

    fn set_array_elem(&mut self, name: &str, idx: i64, val: Value) -> Result<(), String> {
        let coerced = if let Some(sym) = self.chart.symbols.iter().find(|s| s.name == name) {
            val.coerce_to(sym.data_type)
        } else {
            val
        };
        let len = {
            let arr = self
                .sim
                .arrays
                .get(name)
                .ok_or_else(|| format!("Undefined array '{}'", name))?;
            if arr.is_empty() {
                return Err(format!("Array '{}' is empty", name));
            }
            arr.len()
        };
        let clamped = idx.clamp(0, (len - 1) as i64) as usize;
        if clamped as i64 != idx {
            self.sim.log(
                TraceKind::Warning,
                format!(
                    "Array index {} out of bounds for '{}' (len {}); clamped to {}",
                    idx, name, len, clamped
                ),
            );
        }
        if let Some(arr) = self.sim.arrays.get_mut(name) {
            arr[clamped] = coerced;
        }
        Ok(())
    }

    fn get_struct_field(&self, target: &str, field: &str) -> Result<Value, String> {
        read_struct_field(self.sim, target, field)
    }

    fn set_struct_field(&mut self, target: &str, field: &str, val: Value) -> Result<(), String> {
        let coerced = if let Some(sym) = self.chart.symbols.iter().find(|s| s.name == target) {
            if let Some(ref sname) = sym.struct_type {
                if let Some(sdef) = self.chart.structs.iter().find(|st| st.name == *sname) {
                    if let Some((_, fdt)) = sdef.fields.iter().find(|(fnm, _)| fnm == field) {
                        val.coerce_to(*fdt)
                    } else {
                        return Err(format!("Struct '{}' has no field '{}'", sname, field));
                    }
                } else {
                    val
                }
            } else {
                val
            }
        } else {
            val
        };
        let key = format!("{}.{}", target, field);
        if !self.sim.vars.contains_key(&key) {
            return Err(format!("Undefined struct field '{}'", key));
        }
        self.sim.vars.insert(key, coerced);
        Ok(())
    }

    fn resolve_enum(&self, enum_name: &str, variant: &str) -> Option<i64> {
        resolve_chart_enum(self.chart, enum_name, variant)
    }

    fn call_function(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let functions = self.chart.functions.clone();
        call_chart_function(&functions, self, name, args, 1)
    }

    fn send_message(&mut self, msg: &str, val: Value) -> bool {
        let Some(mdef) = self.chart.messages.iter().find(|m| m.name == msg) else {
            return false;
        };
        let coerced = val.coerce_to(mdef.data_type);
        let q = self.sim.message_queues.entry(msg.to_string()).or_default();
        if mdef.queue_capacity > 0 && q.len() >= mdef.queue_capacity {
            q.pop_front();
        }
        q.push_back(coerced);
        true
    }

    fn receive_message(&mut self, msg: &str) -> Option<Value> {
        self.sim.message_queues.get_mut(msg)?.pop_front()
    }

    fn peek_message(&self, msg: &str) -> Option<Value> {
        self.sim.message_queues.get(msg)?.front().copied()
    }

    fn discard_message(&mut self, msg: &str) -> bool {
        self.sim
            .message_queues
            .get_mut(msg)
            .and_then(|q| q.pop_front())
            .is_some()
    }

    fn message_len(&self, msg: &str) -> Option<i64> {
        self.sim.message_queues.get(msg).map(|q| q.len() as i64)
    }

    fn has_message(&self, msg: &str) -> Option<bool> {
        self.sim.message_queues.get(msg).map(|q| !q.is_empty())
    }
}

struct ReadOnlyEvalCtx<'a> {
    chart: &'a Chart,
    sim: &'a SimState,
    context_state: Option<StateId>,
    current_event: Option<&'a str>,
}

impl<'a> EvalContext for ReadOnlyEvalCtx<'a> {
    fn get_var(&self, name: &str) -> Option<Value> {
        self.sim.vars.get(name).copied()
    }

    fn set_var(&mut self, _name: &str, _val: Value) {}

    fn has_changed(&self, name: &str) -> bool {
        self.sim.vars.get(name) != self.sim.prev_vars.get(name)
    }

    fn is_state_active(&self, state_name: &str) -> bool {
        self.chart
            .states
            .iter()
            .any(|s| s.name == state_name && self.sim.active_states.contains(&s.id))
    }

    fn current_state_ticks(&self) -> u64 {
        self.context_state
            .and_then(|id| self.sim.state_ticks.get(&id).copied())
            .unwrap_or(self.sim.tick)
    }

    fn current_state_elapsed_sec(&self) -> f64 {
        self.context_state
            .and_then(|id| self.sim.state_enter_time.get(&id).copied())
            .map(|t0| (self.sim.sim_time - t0).max(0.0))
            .unwrap_or(self.sim.sim_time)
    }

    fn dt_sec(&self) -> f64 {
        self.sim.dt
    }

    fn broadcast_event(&mut self, _event_name: &str) {}

    fn call_truth_table(&mut self, _name: &str) -> Option<Value> {
        None
    }

    fn current_state_event_count(&self, event_name: &str) -> u64 {
        self.context_state
            .and_then(|id| {
                self.sim
                    .state_event_counts
                    .get(&(id, event_name.to_string()))
                    .copied()
            })
            .unwrap_or(0)
    }

    fn broadcast_directed_event(&mut self, _event_name: &str, _target_state: &str) {}

    fn was_state_entered(&self, state_name: &str) -> bool {
        self.sim.entered_this_step.contains(state_name)
    }

    fn was_state_exited(&self, state_name: &str) -> bool {
        self.sim.exited_this_step.contains(state_name)
    }

    fn current_event(&self) -> Option<&str> {
        self.current_event
    }

    fn get_array_elem(&self, name: &str, idx: i64) -> Result<Value, String> {
        read_array_elem(self.sim, name, idx)
    }

    fn get_struct_field(&self, target: &str, field: &str) -> Result<Value, String> {
        read_struct_field(self.sim, target, field)
    }

    fn resolve_enum(&self, enum_name: &str, variant: &str) -> Option<i64> {
        resolve_chart_enum(self.chart, enum_name, variant)
    }

    fn call_function(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let functions = self.chart.functions.clone();
        call_chart_function(&functions, self, name, args, 1)
    }

    fn peek_message(&self, msg: &str) -> Option<Value> {
        self.sim.message_queues.get(msg)?.front().copied()
    }

    fn message_len(&self, msg: &str) -> Option<i64> {
        self.sim.message_queues.get(msg).map(|q| q.len() as i64)
    }

    fn has_message(&self, msg: &str) -> Option<bool> {
        self.sim.message_queues.get(msg).map(|q| !q.is_empty())
    }
}

fn read_array_elem(sim: &SimState, name: &str, idx: i64) -> Result<Value, String> {
    let arr = sim
        .arrays
        .get(name)
        .ok_or_else(|| format!("Undefined array '{}'", name))?;
    if arr.is_empty() {
        return Err(format!("Array '{}' is empty", name));
    }
    let clamped = idx.clamp(0, (arr.len() - 1) as i64) as usize;
    if clamped as i64 != idx {
        sim.pending_warnings.borrow_mut().push(format!(
            "Array index {} out of bounds for '{}' (len {}); clamped to {}",
            idx,
            name,
            arr.len(),
            clamped
        ));
    }
    Ok(arr[clamped])
}

fn read_struct_field(sim: &SimState, target: &str, field: &str) -> Result<Value, String> {
    let key = format!("{}.{}", target, field);
    sim.vars
        .get(&key)
        .copied()
        .ok_or_else(|| format!("Undefined struct field '{}'", key))
}

fn resolve_chart_enum(chart: &Chart, enum_name: &str, variant: &str) -> Option<i64> {
    chart
        .enums
        .iter()
        .find(|e| e.name == enum_name)
        .and_then(|e| e.variants.iter().find(|(v, _)| v == variant))
        .map(|(_, val)| *val)
}

struct FnEvalCtx<'a> {
    functions: &'a [ChartFunction],
    parent: &'a mut dyn EvalContext,
    locals: HashMap<String, Value>,
    local_types: HashMap<String, DataType>,
    depth: usize,
}

impl<'a> EvalContext for FnEvalCtx<'a> {
    fn get_var(&self, name: &str) -> Option<Value> {
        self.locals
            .get(name)
            .copied()
            .or_else(|| self.parent.get_var(name))
    }

    fn set_var(&mut self, name: &str, val: Value) {
        if let Some(&dt) = self.local_types.get(name) {
            self.locals.insert(name.to_string(), val.coerce_to(dt));
        } else if self.locals.contains_key(name) {
            self.locals.insert(name.to_string(), val);
        } else {
            self.parent.set_var(name, val);
        }
    }

    fn has_changed(&self, name: &str) -> bool {
        self.parent.has_changed(name)
    }

    fn is_state_active(&self, state_name: &str) -> bool {
        self.parent.is_state_active(state_name)
    }

    fn current_state_ticks(&self) -> u64 {
        self.parent.current_state_ticks()
    }

    fn current_state_elapsed_sec(&self) -> f64 {
        self.parent.current_state_elapsed_sec()
    }

    fn dt_sec(&self) -> f64 {
        self.parent.dt_sec()
    }

    fn broadcast_event(&mut self, event_name: &str) {
        self.parent.broadcast_event(event_name);
    }

    fn call_truth_table(&mut self, name: &str) -> Option<Value> {
        self.parent.call_truth_table(name)
    }

    fn current_state_event_count(&self, event_name: &str) -> u64 {
        self.parent.current_state_event_count(event_name)
    }

    fn broadcast_directed_event(&mut self, event_name: &str, target_state: &str) {
        self.parent.broadcast_directed_event(event_name, target_state);
    }

    fn was_state_entered(&self, state_name: &str) -> bool {
        self.parent.was_state_entered(state_name)
    }

    fn was_state_exited(&self, state_name: &str) -> bool {
        self.parent.was_state_exited(state_name)
    }

    fn current_event(&self) -> Option<&str> {
        self.parent.current_event()
    }

    fn get_array_elem(&self, name: &str, idx: i64) -> Result<Value, String> {
        self.parent.get_array_elem(name, idx)
    }

    fn set_array_elem(&mut self, name: &str, idx: i64, val: Value) -> Result<(), String> {
        self.parent.set_array_elem(name, idx, val)
    }

    fn get_struct_field(&self, target: &str, field: &str) -> Result<Value, String> {
        self.parent.get_struct_field(target, field)
    }

    fn set_struct_field(&mut self, target: &str, field: &str, val: Value) -> Result<(), String> {
        self.parent.set_struct_field(target, field, val)
    }

    fn resolve_enum(&self, enum_name: &str, variant: &str) -> Option<i64> {
        self.parent.resolve_enum(enum_name, variant)
    }

    fn call_function(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let functions = self.functions;
        let next_depth = self.depth + 1;
        call_chart_function(functions, self, name, args, next_depth)
    }

    fn send_message(&mut self, msg: &str, val: Value) -> bool {
        self.parent.send_message(msg, val)
    }

    fn receive_message(&mut self, msg: &str) -> Option<Value> {
        self.parent.receive_message(msg)
    }

    fn peek_message(&self, msg: &str) -> Option<Value> {
        self.parent.peek_message(msg)
    }

    fn discard_message(&mut self, msg: &str) -> bool {
        self.parent.discard_message(msg)
    }

    fn message_len(&self, msg: &str) -> Option<i64> {
        self.parent.message_len(msg)
    }

    fn has_message(&self, msg: &str) -> Option<bool> {
        self.parent.has_message(msg)
    }
}

fn call_chart_function(
    functions: &[ChartFunction],
    parent: &mut dyn EvalContext,
    name: &str,
    args: &[Value],
    depth: usize,
) -> Option<Result<Value, String>> {
    let func = functions.iter().find(|f| f.name == name)?;
    if depth > 16 {
        return Some(Err(format!(
            "Max function recursion depth (16) exceeded calling '{}'",
            name
        )));
    }
    if args.len() != func.params.len() {
        return Some(Err(format!(
            "Function '{}' expects {} argument(s), got {}",
            name,
            func.params.len(),
            args.len()
        )));
    }
    let stmts = match parse_stmts(&func.body) {
        Ok(s) => s,
        Err(e) => return Some(Err(format!("Function '{}' parse error: {}", name, e))),
    };
    let mut locals = HashMap::new();
    let mut local_types = HashMap::new();
    locals.insert("result".to_string(), func.return_type.default_value());
    local_types.insert("result".to_string(), func.return_type);
    for ((pname, ptype), val) in func.params.iter().zip(args.iter()) {
        locals.insert(pname.clone(), val.coerce_to(*ptype));
        local_types.insert(pname.clone(), *ptype);
    }
    let mut fn_ctx = FnEvalCtx {
        functions,
        parent,
        locals,
        local_types,
        depth,
    };
    match exec_stmts_with_return(&stmts, &mut fn_ctx) {
        Ok(Some(ret)) => Some(Ok(ret.coerce_to(func.return_type))),
        Ok(None) => {
            let res = fn_ctx
                .locals
                .get("result")
                .copied()
                .unwrap_or_else(|| func.return_type.default_value());
            Some(Ok(res.coerce_to(func.return_type)))
        }
        Err(e) => Some(Err(e)),
    }
}

#[derive(Clone)]
struct TransitionPath {
    transitions: Vec<TransitionId>,
    junctions: Vec<JunctionId>,
    parsed: Vec<ParsedTransitionLabel>,
    target: Endpoint,
}

impl SimState {
    pub fn apply_settings(&mut self, s: &AppSettings) {
        self.dt = s.dt_sec.max(0.01);
        self.max_event_broadcasts = s.max_event_broadcasts.max(1);
        self.max_trace_entries = s.max_trace_entries.max(50);
        self.max_scope_samples = s.max_scope_samples.max(50);
    }

    pub fn clear_trace(&mut self) {
        self.trace.clear();
    }

    pub fn export_signals_csv(&self, chart: &Chart) -> String {
        let mut out = String::from("tick,time");
        for sym in &chart.symbols {
            out.push(',');
            out.push_str(&sym.name);
        }
        out.push('\n');
        for sample in &self.signal_history {
            out.push_str(&format!("{},{:.3}", sample.tick, sample.time));
            for sym in &chart.symbols {
                let v = sample
                    .values
                    .iter()
                    .find(|(k, _)| k == &sym.name)
                    .map(|(_, val)| *val)
                    .unwrap_or(0.0);
                out.push_str(&format!(",{:.6}", v));
            }
            out.push('\n');
        }
        out
    }

    fn flush_warnings(&mut self) {
        let warnings: Vec<String> = self.pending_warnings.borrow_mut().drain(..).collect();
        for w in warnings {
            self.log(TraceKind::Warning, w);
        }
    }

    fn log(&mut self, kind: TraceKind, message: impl Into<String>) {
        self.trace.push(TraceEntry {
            tick: self.tick,
            time: self.sim_time,
            kind,
            message: message.into(),
        });
        let limit = self.max_trace_entries.max(1);
        if self.trace.len() > limit {
            let excess = self.trace.len() - limit;
            self.trace.drain(0..excess);
        }
    }

    fn record_sample(&mut self, chart: &Chart) {
        let values: Vec<(String, f64)> = chart
            .symbols
            .iter()
            .map(|sym| {
                let v = self
                    .vars
                    .get(&sym.name)
                    .copied()
                    .unwrap_or(sym.initial_value)
                    .as_f64();
                (sym.name.clone(), v)
            })
            .collect();
        self.signal_history.push(SignalSample {
            tick: self.tick,
            time: self.sim_time,
            values,
        });
        let limit = self.max_scope_samples.max(1);
        if self.signal_history.len() > limit {
            let excess = self.signal_history.len() - limit;
            self.signal_history.drain(0..excess);
        }
    }

    pub fn sync_symbols(&mut self, chart: &Chart) {
        for sym in &chart.symbols {
            if let Some(len) = sym.array_len {
                let arr = self.arrays.entry(sym.name.clone()).or_insert_with(|| {
                    vec![sym.initial_value.coerce_to(sym.data_type); len]
                });
                if arr.len() != len {
                    arr.resize(len, sym.data_type.default_value());
                }
            } else if let Some(ref sname) = sym.struct_type {
                if let Some(sdef) = chart.structs.iter().find(|st| st.name == *sname) {
                    for (fname, fdt) in &sdef.fields {
                        self.vars
                            .entry(format!("{}.{}", sym.name, fname))
                            .or_insert_with(|| fdt.default_value());
                    }
                }
            } else {
                self.vars
                    .entry(sym.name.clone())
                    .or_insert(sym.initial_value.coerce_to(sym.data_type));
            }
        }
        for msg in &chart.messages {
            self.message_queues.entry(msg.name.clone()).or_default();
        }
    }

    pub fn reset(&mut self, chart: &Chart) {
        self.initialized = false;
        self.tick = 0;
        self.sim_time = 0.0;
        self.active_states.clear();
        self.state_ticks.clear();
        self.state_enter_time.clear();
        self.state_event_counts.clear();
        self.entered_this_step.clear();
        self.exited_this_step.clear();
        self.visited_states.clear();
        self.fired_transitions_all.clear();
        self.history.clear();
        self.deep_history.clear();
        self.vars.clear();
        self.prev_vars.clear();
        self.arrays.clear();
        self.message_queues.clear();
        self.event_queue.clear();
        self.last_fired_transitions.clear();
        self.last_visited_junctions.clear();
        self.last_tt_decisions.clear();
        self.hit_breakpoint = None;
        self.trace.clear();
        self.pending_warnings.borrow_mut().clear();
        self.signal_history.clear();
        self.snapshots.clear();
        for sym in &chart.symbols {
            if let Some(len) = sym.array_len {
                self.arrays.insert(
                    sym.name.clone(),
                    vec![sym.initial_value.coerce_to(sym.data_type); len],
                );
            } else if let Some(ref sname) = sym.struct_type {
                if let Some(sdef) = chart.structs.iter().find(|st| st.name == *sname) {
                    for (fname, fdt) in &sdef.fields {
                        self.vars
                            .insert(format!("{}.{}", sym.name, fname), fdt.default_value());
                    }
                }
            } else {
                self.vars
                    .insert(sym.name.clone(), sym.initial_value.coerce_to(sym.data_type));
            }
        }
        for msg in &chart.messages {
            self.message_queues.insert(msg.name.clone(), VecDeque::new());
        }
        self.prev_vars = self.vars.clone();
        self.record_sample(chart);
    }

    pub fn can_step_back(&self) -> bool {
        !self.snapshots.is_empty()
    }

    pub fn step_back(&mut self) -> bool {
        let Some(snap) = self.snapshots.pop() else {
            return false;
        };
        snap.restore_into(self);
        true
    }

    pub fn coverage_report(&self, chart: &Chart) -> CoverageReport {
        let total_states = chart.states.len();
        let visited_states = chart
            .states
            .iter()
            .filter(|s| self.visited_states.contains(&s.id))
            .count();
        let total_transitions = chart.transitions.len();
        let fired_transitions = chart
            .transitions
            .iter()
            .filter(|t| self.fired_transitions_all.contains(&t.id))
            .count();
        CoverageReport {
            visited_states,
            total_states,
            fired_transitions,
            total_transitions,
        }
    }

    pub fn init(&mut self, chart: &Chart) {
        self.reset(chart);
        self.initialized = true;
        self.log(TraceKind::Init, format!("Initialized chart '{}'", chart.name));
        self.enter_container(chart, None, false);
        self.drain_event_queue(chart);
        self.flush_warnings();
        self.prev_vars = self.vars.clone();
        self.signal_history.clear();
        self.record_sample(chart);
    }

    pub fn step(&mut self, chart: &Chart, external_event: Option<&str>) {
        if !self.initialized {
            self.init(chart);
        }
        self.sync_symbols(chart);

        const MAX_SNAPSHOTS: usize = 100;
        if self.snapshots.len() >= MAX_SNAPSHOTS {
            let excess = self.snapshots.len() + 1 - MAX_SNAPSHOTS;
            self.snapshots.drain(0..excess);
        }
        self.snapshots.push(SimSnapshot::capture(self));

        self.entered_this_step.clear();
        self.exited_this_step.clear();
        self.hit_breakpoint = None;
        self.last_fired_transitions.clear();
        self.last_visited_junctions.clear();
        self.tick += 1;
        self.sim_time += self.dt;

        let active_ids: Vec<StateId> = self.active_states.iter().copied().collect();
        for id in active_ids {
            *self.state_ticks.entry(id).or_insert(0) += 1;
        }

        if let Some(ev) = external_event {
            for &id in &self.active_states {
                *self
                    .state_event_counts
                    .entry((id, ev.to_string()))
                    .or_insert(0) += 1;
            }
            self.log(TraceKind::Event, format!("External event '{}'", ev));
        }
        self.execute_chart_pass(chart, external_event);
        self.drain_event_queue(chart);
        self.flush_warnings();

        self.record_sample(chart);
        self.prev_vars = self.vars.clone();
    }

    fn drain_event_queue(&mut self, chart: &Chart) {
        // Drain internally broadcasted events via send(...)
        let mut broadcasts = 0usize;
        let max_b = self.max_event_broadcasts.max(1);
        while let Some(QueuedEvent { name, target }) = self.event_queue.pop_front() {
            broadcasts += 1;
            if broadcasts > max_b {
                self.log(
                    TraceKind::Warning,
                    format!("Stopped event broadcast loop after {} internal events", max_b),
                );
                self.event_queue.clear();
                break;
            }
            if let Some(ref tname) = target {
                self.log(
                    TraceKind::Event,
                    format!("Directed event '{}' -> {}", name, tname),
                );
                let matching_ids: Vec<StateId> = chart
                    .states
                    .iter()
                    .filter(|s| s.name == *tname && self.active_states.contains(&s.id))
                    .map(|s| s.id)
                    .collect();
                for &id in &matching_ids {
                    *self
                        .state_event_counts
                        .entry((id, name.clone()))
                        .or_insert(0) += 1;
                }
                for id in matching_ids {
                    if self.active_states.contains(&id) {
                        self.execute_state(chart, id, Some(&name));
                    }
                }
            } else {
                self.log(TraceKind::Event, format!("Broadcast event '{}'", name));
                for &id in &self.active_states {
                    *self
                        .state_event_counts
                        .entry((id, name.clone()))
                        .or_insert(0) += 1;
                }
                self.execute_chart_pass(chart, Some(&name));
            }
        }
    }

    fn execute_chart_pass(&mut self, chart: &Chart, event: Option<&str>) {
        let active_roots: Vec<StateId> = chart
            .children_of(None)
            .into_iter()
            .filter(|id| self.active_states.contains(id))
            .collect();
        match chart.decomposition {
            Decomposition::Parallel => {
                for root_id in active_roots {
                    if self.active_states.contains(&root_id) {
                        self.execute_state(chart, root_id, event);
                    }
                }
            }
            Decomposition::Exclusive => {
                if let Some(&root_id) = active_roots.first() {
                    self.execute_state(chart, root_id, event);
                }
            }
        }
    }

    fn execute_state(&mut self, chart: &Chart, state_id: StateId, event: Option<&str>) {
        if !self.active_states.contains(&state_id) {
            return;
        }

        // 1. Check outgoing outer transitions (!tr.is_inner) in priority order
        let outgoing = chart.outgoing_transitions(Endpoint::State(state_id));
        let outer_tids: Vec<TransitionId> = outgoing
            .iter()
            .filter(|t| !t.is_inner)
            .map(|t| t.id)
            .collect();
        let inner_tids: Vec<TransitionId> = outgoing
            .iter()
            .filter(|t| t.is_inner)
            .map(|t| t.id)
            .collect();

        for tid in outer_tids {
            let mut visited = HashSet::new();
            if let Some(path) = self.try_find_transition_path(chart, tid, state_id, event, &mut visited)
            {
                self.fire_transition_path(chart, state_id, path);
                return;
            }
        }

        // 2. No outer transition fired: execute during, on <event>, and on_temporal actions
        if let Some(st) = chart.state(state_id) {
            match parse_state_actions(&st.actions_text) {
                Ok(parsed) => {
                    if !parsed.during.is_empty() {
                        self.log(TraceKind::During, format!("during {}", st.name));
                        let mut ctx = SimEvalCtx {
                            chart,
                            sim: self,
                            context_state: Some(state_id),
                            current_event: event,
                        };
                        if let Err(e) = exec_stmts(&parsed.during, &mut ctx) {
                            self.log(TraceKind::Warning, format!("{} during error: {}", st.name, e));
                        }
                    }
                    if let Some(ev) = event {
                        for (ev_name, stmts) in &parsed.on_event {
                            if ev_name == ev && !stmts.is_empty() {
                                let mut ctx = SimEvalCtx {
                                    chart,
                                    sim: self,
                                    context_state: Some(state_id),
                                    current_event: event,
                                };
                                if let Err(e) = exec_stmts(stmts, &mut ctx) {
                                    self.log(
                                        TraceKind::Warning,
                                        format!("{} on {} error: {}", st.name, ev, e),
                                    );
                                }
                            }
                        }
                    }
                    for (pred_expr, stmts) in &parsed.on_temporal {
                        let should_run = {
                            let mut ctx = SimEvalCtx {
                                chart,
                                sim: self,
                                context_state: Some(state_id),
                                current_event: event,
                            };
                            match eval_expr(pred_expr, &mut ctx) {
                                Ok(v) => v.as_bool(),
                                Err(e) => {
                                    self.log(
                                        TraceKind::Warning,
                                        format!("{} on-temporal error: {}", st.name, e),
                                    );
                                    false
                                }
                            }
                        };
                        if should_run && !stmts.is_empty() {
                            let mut ctx = SimEvalCtx {
                                chart,
                                sim: self,
                                context_state: Some(state_id),
                                current_event: event,
                            };
                            if let Err(e) = exec_stmts(stmts, &mut ctx) {
                                self.log(
                                    TraceKind::Warning,
                                    format!("{} on-temporal action error: {}", st.name, e),
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    self.log(TraceKind::Warning, format!("{} action parse error: {}", st.name, e));
                }
            }
        }

        // 3. Evaluate outgoing inner transitions (tr.is_inner) in priority order
        for tid in inner_tids {
            let mut visited = HashSet::new();
            if let Some(path) = self.try_find_transition_path(chart, tid, state_id, event, &mut visited)
            {
                if matches!(path.target, Endpoint::State(dst) if chart.is_ancestor(state_id, dst)) {
                    self.fire_inner_transition_path(chart, state_id, path);
                } else {
                    self.fire_transition_path(chart, state_id, path);
                }
                return;
            }
        }

        // 4. Step active child(ren)

        let active_children: Vec<StateId> = chart
            .children_of(Some(state_id))
            .into_iter()
            .filter(|id| self.active_states.contains(id))
            .collect();
        let is_parallel = chart
            .state(state_id)
            .is_some_and(|s| s.decomposition == Decomposition::Parallel);
        if is_parallel {
            for child_id in active_children {
                if self.active_states.contains(&child_id) {
                    self.execute_state(chart, child_id, event);
                }
            }
        } else if let Some(&child_id) = active_children.first() {
            self.execute_state(chart, child_id, event);
        }
    }

    fn try_find_transition_path(
        &mut self,
        chart: &Chart,
        tid: TransitionId,
        context_state: StateId,
        event: Option<&str>,
        visited_junctions: &mut HashSet<JunctionId>,
    ) -> Option<TransitionPath> {
        let tr = chart.transition(tid)?.clone();
        let parsed = match parse_transition_label(&tr.label) {
            Ok(p) => p,
            Err(e) => {
                self.log(
                    TraceKind::Warning,
                    format!("Transition '{}' parse error: {}", tr.label, e),
                );
                return None;
            }
        };

        if let Some(ref req_ev) = parsed.event {
            if event != Some(req_ev.as_str()) {
                return None;
            }
        }

        if let Some(ref cond) = parsed.condition {
            let mut ctx = SimEvalCtx {
                chart,
                sim: self,
                context_state: Some(context_state),
                current_event: event,
            };
            match eval_expr(cond, &mut ctx) {
                Ok(v) if v.as_bool() => {}
                Ok(_) => return None,
                Err(e) => {
                    self.log(
                        TraceKind::Warning,
                        format!("Condition '{}' error: {}", tr.label, e),
                    );
                    return None;
                }
            }
        }

        if !parsed.condition_action.is_empty() {
            let mut ctx = SimEvalCtx {
                chart,
                sim: self,
                context_state: Some(context_state),
                current_event: event,
            };
            if let Err(e) = exec_stmts(&parsed.condition_action, &mut ctx) {
                self.log(TraceKind::Warning, format!("Condition action error: {}", e));
            }
        }

        match tr.target {
            Endpoint::State(_) => Some(TransitionPath {
                transitions: vec![tid],
                junctions: Vec::new(),
                parsed: vec![parsed],
                target: tr.target,
            }),
            Endpoint::Junction(jid) => {
                if let Some(j) = chart.junction(jid) {
                    if matches!(j.kind, JunctionKind::History | JunctionKind::DeepHistory) {
                        let parent_id = j.parent?;
                        return Some(TransitionPath {
                            transitions: vec![tid],
                            junctions: vec![jid],
                            parsed: vec![parsed],
                            target: Endpoint::State(parent_id),
                        });
                    }
                }
                if !visited_junctions.insert(jid) {
                    return None;
                }
                let outgoing: Vec<TransitionId> = chart
                    .outgoing_transitions(Endpoint::Junction(jid))
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                if outgoing.is_empty() {
                    // Terminating junction
                    return Some(TransitionPath {
                        transitions: vec![tid],
                        junctions: vec![jid],
                        parsed: vec![parsed],
                        target: tr.target,
                    });
                }
                for next_tid in outgoing {
                    if let Some(mut sub) = self.try_find_transition_path(
                        chart,
                        next_tid,
                        context_state,
                        event,
                        visited_junctions,
                    ) {
                        let mut transitions = vec![tid];
                        transitions.extend(sub.transitions);
                        let mut junctions = vec![jid];
                        junctions.append(&mut sub.junctions);
                        let mut parsed_vec = vec![parsed];
                        parsed_vec.extend(sub.parsed);
                        return Some(TransitionPath {
                            transitions,
                            junctions,
                            parsed: parsed_vec,
                            target: sub.target,
                        });
                    }
                }
                visited_junctions.remove(&jid);
                None
            }
        }
    }

    fn record_fired_transitions(&mut self, chart: &Chart, tids: &[TransitionId]) {
        for &tid in tids {
            self.last_fired_transitions.push(tid);
            self.fired_transitions_all.insert(tid);
            if let Some(tr) = chart.transition(tid) {
                if tr.breakpoint {
                    self.hit_breakpoint = Some(BreakpointHit::Transition(tid));
                    self.log(
                        TraceKind::Warning,
                        format!("Breakpoint hit: transition '{}'", tr.label),
                    );
                }
            }
        }
    }

    fn exec_transition_actions(
        &mut self,
        chart: &Chart,
        context_state: Option<StateId>,
        parsed: &[ParsedTransitionLabel],
    ) {
        for p in parsed {
            if !p.transition_action.is_empty() {
                let mut ctx = SimEvalCtx {
                    chart,
                    sim: self,
                    context_state,
                    current_event: None,
                };
                if let Err(e) = exec_stmts(&p.transition_action, &mut ctx) {
                    self.log(TraceKind::Warning, format!("Transition action error: {}", e));
                }
            }
        }
    }

    fn complete_transition_to_state(
        &mut self,
        chart: &Chart,
        src_state: StateId,
        dst_state: StateId,
        lca: Option<StateId>,
        parsed: &[ParsedTransitionLabel],
    ) {
        // Transition actions after exit, before entry
        self.exec_transition_actions(chart, Some(src_state), parsed);

        // Enter from LCA down to dst_state
        let dst_ancestors = chart.ancestors_of(dst_state);
        let start_idx = match lca {
            Some(lca_id) => dst_ancestors
                .iter()
                .position(|&id| id == lca_id)
                .map(|i| i + 1)
                .unwrap_or(0),
            None => 0,
        };
        for i in start_idx..dst_ancestors.len() {
            let sid = dst_ancestors[i];
            self.enter_single_state(chart, sid);
            if chart
                .state(sid)
                .is_some_and(|s| s.decomposition == Decomposition::Parallel)
            {
                let next_in_path = dst_ancestors.get(i + 1).copied();
                for child_id in chart.children_of(Some(sid)) {
                    if next_in_path != Some(child_id) {
                        self.enter_single_state(chart, child_id);
                        self.enter_container(chart, Some(child_id), true);
                    }
                }
            }
        }
        // Enter children of dst_state (and any parallel siblings if needed)
        self.enter_container(chart, Some(dst_state), true);
    }

    fn fire_transition_path(&mut self, chart: &Chart, src_state: StateId, path: TransitionPath) {
        self.record_fired_transitions(chart, &path.transitions);
        self.last_visited_junctions.extend(path.junctions.iter().copied());

        match path.target {
            Endpoint::State(dst_state) => {
                let src_name = chart
                    .state(src_state)
                    .map(|s| s.name.as_str())
                    .unwrap_or("?");
                let dst_name = chart
                    .state(dst_state)
                    .map(|s| s.name.as_str())
                    .unwrap_or("?");
                self.log(
                    TraceKind::Transition,
                    format!("{} -> {}", src_name, dst_name),
                );

                let lca = chart.lca(src_state, dst_state);
                self.exit_descendants_of(chart, lca);
                self.complete_transition_to_state(chart, src_state, dst_state, lca, &path.parsed);
            }
            Endpoint::Junction(_) => {
                // Transition actions are skipped on terminating connective junctions per Stateflow semantics.
            }
        }
    }

    fn fire_inner_transition_path(&mut self, chart: &Chart, src_state: StateId, path: TransitionPath) {
        self.record_fired_transitions(chart, &path.transitions);
        self.last_visited_junctions.extend(path.junctions.iter().copied());

        match path.target {
            Endpoint::State(dst_state) => {
                let src_name = chart
                    .state(src_state)
                    .map(|s| s.name.as_str())
                    .unwrap_or("?");
                let dst_name = chart
                    .state(dst_state)
                    .map(|s| s.name.as_str())
                    .unwrap_or("?");
                self.log(
                    TraceKind::Transition,
                    format!("{} -> {} (inner)", src_name, dst_name),
                );

                // Exit only descendants of src_state without exiting src_state itself
                self.exit_descendants_of(chart, Some(src_state));
                self.complete_transition_to_state(
                    chart,
                    src_state,
                    dst_state,
                    Some(src_state),
                    &path.parsed,
                );
            }
            Endpoint::Junction(_) => {
                // Transition actions are skipped on terminating connective junctions per Stateflow semantics.
            }
        }
    }

    fn exit_descendants_of(&mut self, chart: &Chart, parent: Option<StateId>) {
        self.exit_descendants_inner(chart, parent, 0);
    }

    fn exit_descendants_inner(&mut self, chart: &Chart, parent: Option<StateId>, depth: usize) {
        if depth > 64 {
            return;
        }
        if let Some(p) = parent {
            if chart.history_junction_in(p) == Some(JunctionKind::DeepHistory) {
                let active_desc: Vec<StateId> = self
                    .active_states
                    .iter()
                    .copied()
                    .filter(|&id| id != p && chart.is_ancestor(p, id))
                    .collect();
                if !active_desc.is_empty() {
                    self.deep_history.insert(p, active_desc);
                }
            }
        }
        let mut children = chart.children_of(parent);
        children.reverse();
        for child_id in children {
            if self.active_states.contains(&child_id) {
                if let Some(p) = parent {
                    if chart.state(p).is_some_and(|s| s.decomposition == Decomposition::Exclusive) {
                        self.history.insert(p, child_id);
                    }
                }
                self.exit_descendants_inner(chart, Some(child_id), depth + 1);
                self.exit_single_state(chart, child_id);
            }
        }
    }

    fn exit_single_state(&mut self, chart: &Chart, state_id: StateId) {
        if !self.active_states.remove(&state_id) {
            return;
        }
        if let Some(st) = chart.state(state_id) {
            self.exited_this_step.insert(st.name.clone());
            self.log(TraceKind::Exit, format!("exit {}", st.name));
            if st.exit_breakpoint {
                self.hit_breakpoint = Some(BreakpointHit::StateExit(state_id));
                self.log(
                    TraceKind::Warning,
                    format!("Breakpoint hit: exit {}", st.name),
                );
            }
            if let Ok(parsed) = parse_state_actions(&st.actions_text) {
                if !parsed.exit.is_empty() {
                    let mut ctx = SimEvalCtx {
                        chart,
                        sim: self,
                        context_state: Some(state_id),
                        current_event: None,
                    };
                    if let Err(e) = exec_stmts(&parsed.exit, &mut ctx) {
                        self.log(TraceKind::Warning, format!("{} exit error: {}", st.name, e));
                    }
                }
            }
        }
        self.state_ticks.remove(&state_id);
        self.state_enter_time.remove(&state_id);
        self.state_event_counts.retain(|(sid, _), _| *sid != state_id);
    }

    fn enter_single_state(&mut self, chart: &Chart, state_id: StateId) {
        if self.active_states.contains(&state_id) {
            return;
        }
        self.active_states.insert(state_id);
        self.visited_states.insert(state_id);
        self.state_ticks.insert(state_id, 0);
        self.state_enter_time.insert(state_id, self.sim_time);
        if let Some(st) = chart.state(state_id) {
            self.entered_this_step.insert(st.name.clone());
            self.log(TraceKind::Enter, format!("enter {}", st.name));
            if st.breakpoint {
                self.hit_breakpoint = Some(BreakpointHit::StateEntry(state_id));
                self.log(
                    TraceKind::Warning,
                    format!("Breakpoint hit: enter {}", st.name),
                );
            }
            if let Ok(parsed) = parse_state_actions(&st.actions_text) {
                if !parsed.entry.is_empty() {
                    let mut ctx = SimEvalCtx {
                        chart,
                        sim: self,
                        context_state: Some(state_id),
                        current_event: None,
                    };
                    if let Err(e) = exec_stmts(&parsed.entry, &mut ctx) {
                        self.log(TraceKind::Warning, format!("{} entry error: {}", st.name, e));
                    }
                }
            }
        }
    }

    fn enter_container(&mut self, chart: &Chart, parent: Option<StateId>, allow_history: bool) {
        let children = chart.children_of(parent);
        if children.is_empty() {
            return;
        }

        let decomp = match parent {
            Some(pid) => chart
                .state(pid)
                .map(|s| s.decomposition)
                .unwrap_or(Decomposition::Exclusive),
            None => chart.decomposition,
        };

        if decomp == Decomposition::Parallel {
            for cid in children {
                self.enter_single_state(chart, cid);
                self.enter_container(chart, Some(cid), allow_history);
            }
            return;
        }

        // Exclusive container: check history junction first if re-entering
        if allow_history {
            if let Some(pid) = parent {
                match chart.history_junction_in(pid) {
                    Some(JunctionKind::DeepHistory) => {
                        if let Some(saved) = self.deep_history.get(&pid).cloned() {
                            let mut ordered: Vec<StateId> = saved
                                .into_iter()
                                .filter(|&sid| chart.state(sid).is_some() && chart.is_ancestor(pid, sid))
                                .collect();
                            if !ordered.is_empty() {
                                ordered.sort_by_key(|&sid| {
                                    (
                                        chart.depth_of(sid),
                                        chart.state(sid).map(|s| s.execution_order).unwrap_or(0),
                                        sid,
                                    )
                                });
                                for sid in ordered {
                                    self.enter_single_state(chart, sid);
                                }
                                return;
                            }
                        }
                    }
                    Some(JunctionKind::History) => {
                        if let Some(&last_child) = self.history.get(&pid) {
                            if chart.state(last_child).is_some() {
                                self.enter_single_state(chart, last_child);
                                self.enter_container(chart, Some(last_child), true);
                                return;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Evaluate default transitions for this container
        let defaults: Vec<TransitionId> = chart
            .default_transitions_for(parent)
            .into_iter()
            .map(|t| t.id)
            .collect();
        for tid in defaults {
            let mut visited = HashSet::new();
            let ctx_id = parent.unwrap_or(children[0]);
            if let Some(path) = self.try_find_transition_path(chart, tid, ctx_id, None, &mut visited)
            {
                self.record_fired_transitions(chart, &path.transitions);
                self.last_visited_junctions.extend(path.junctions.iter().copied());
                self.exec_transition_actions(chart, parent, &path.parsed);
                if let Endpoint::State(target_id) = path.target {
                    self.enter_single_state(chart, target_id);
                    self.enter_container(chart, Some(target_id), allow_history);
                    return;
                }
            }
        }

        // Fallback: enter first child
        let first = children[0];
        self.enter_single_state(chart, first);
        self.enter_container(chart, Some(first), false);
    }

    pub fn eval_condition_preview(&self, chart: &Chart, expr_str: &str) -> Result<bool, String> {
        let expr = parse_expr(expr_str)?;
        let mut ctx = ReadOnlyEvalCtx {
            chart,
            sim: self,
            context_state: None,
            current_event: None,
        };
        Ok(eval_expr(&expr, &mut ctx)?.as_bool())
    }

    pub fn evaluate_truth_table(
        &mut self,
        tt: &TruthTable,
        chart: &Chart,
        context_state: Option<StateId>,
    ) -> Option<usize> {
        let mut cond_results = Vec::with_capacity(tt.conditions.len());
        for cond in &tt.conditions {
            let val = match parse_expr(&cond.expression) {
                Ok(expr) => {
                    let mut ctx = SimEvalCtx {
                        chart,
                        sim: self,
                        context_state,
                        current_event: None,
                    };
                    eval_expr(&expr, &mut ctx).map(|v| v.as_bool()).unwrap_or(false)
                }
                Err(_) => false,
            };
            cond_results.push(val);
        }

        for (col_idx, dec) in tt.decisions.iter().enumerate() {
            let matches = cond_results
                .iter()
                .enumerate()
                .all(|(row_idx, &actual)| {
                    dec.cells
                        .get(row_idx)
                        .copied()
                        .unwrap_or(crate::model::TtCell::DontCare)
                        .matches(actual)
                });
            if matches {
                self.last_tt_decisions.insert(tt.id, Some(col_idx));
                if let Some(action) = tt.actions.get(dec.action_index) {
                    if let Ok(stmts) = parse_stmts(&action.statements) {
                        let mut ctx = SimEvalCtx {
                            chart,
                            sim: self,
                            context_state,
                            current_event: None,
                        };
                        let _ = exec_stmts(&stmts, &mut ctx);
                    }
                    self.log(
                        TraceKind::TruthTable,
                        format!(
                            "TruthTable '{}' -> D{} (Action {}: {})",
                            tt.name,
                            col_idx + 1,
                            dec.action_index + 1,
                            action.description
                        ),
                    );
                }
                return Some(col_idx);
            }
        }
        self.last_tt_decisions.insert(tt.id, None);
        None
    }
}
